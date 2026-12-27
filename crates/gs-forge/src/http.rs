use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use gs_domain::{DomainError, DomainResult, HostToken, ProxyConfig, USER_AGENT};
use reqwest::header::{HeaderMap, HeaderValue, ACCEPT, AUTHORIZATION, USER_AGENT as UA_HEADER};
use reqwest::{Method, RequestBuilder, Response, StatusCode};
use serde_json::Value;

#[derive(Debug, Clone, Default)]
pub struct RateLimitSnapshot {
    pub limit: u32,
    pub remaining: u32,
    pub reset_epoch: u64,
    pub checked: bool,
}

pub struct HttpContext {
    pub client: RwLock<reqwest::Client>,
    pub proxy: RwLock<ProxyConfig>,
    pub github_token: RwLock<Option<String>>,
    pub host_tokens: RwLock<HashMap<String, String>>,
    pub backend_enabled: AtomicBool,
    pub rate_limit: RwLock<RateLimitSnapshot>,
    pub extra_forge_hosts: RwLock<Vec<String>>,
}

impl HttpContext {
    pub fn new(
        proxy: ProxyConfig,
        github_token: Option<String>,
        host_tokens: Vec<HostToken>,
        backend_enabled: bool,
    ) -> Arc<Self> {
        let client = Self::build_client(&proxy, 60).unwrap_or_else(|_| reqwest::Client::new());
        let token_map = host_tokens
            .into_iter()
            .map(|t| (normalize_host_key(&t.host), t.token))
            .collect();
        Arc::new(Self {
            client: RwLock::new(client),
            proxy: RwLock::new(proxy),
            github_token: RwLock::new(github_token),
            host_tokens: RwLock::new(token_map),
            backend_enabled: AtomicBool::new(backend_enabled),
            rate_limit: RwLock::new(RateLimitSnapshot::default()),
            extra_forge_hosts: RwLock::new(vec!["codeberg.org".into(), "gitea.com".into()]),
        })
    }

    /// Dedicated client for large file streaming: NO total request timeout (only connect timeout),
    /// stall detection is handled per chunk read in the download engine.
    pub fn build_download_client(proxy: &ProxyConfig) -> DomainResult<reqwest::Client> {
        let mut builder = reqwest::Client::builder()
            .no_proxy()
            .user_agent(USER_AGENT)
            .connect_timeout(Duration::from_secs(20))
            .pool_idle_timeout(Duration::from_secs(60))
            .pool_max_idle_per_host(256)
            .tcp_nodelay(true)
            .redirect(reqwest::redirect::Policy::limited(10));

        if proxy.enabled && !proxy.url.trim().is_empty() {
            let url = proxy.url.trim();
            let normalized = if url.contains("://") {
                url.to_string()
            } else {
                format!("http://{url}")
            };
            if let Ok(p) = reqwest::Proxy::all(&normalized) {
                builder = builder.proxy(p);
            }
        }
        builder
            .build()
            .map_err(|e| DomainError::Network(format!("download client init failed: {e}")))
    }

    pub fn build_client(proxy: &ProxyConfig, timeout_secs: u64) -> DomainResult<reqwest::Client> {
        let mut builder = reqwest::Client::builder()
            // Never touch the OS system proxy; only explicit user-configured proxy is used.
            .no_proxy()
            .user_agent(USER_AGENT)
            .connect_timeout(Duration::from_secs(20))
            .timeout(Duration::from_secs(timeout_secs))
            .pool_idle_timeout(Duration::from_secs(60))
            .pool_max_idle_per_host(8)
            .tcp_nodelay(true)
            .gzip(true)
            .brotli(true)
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                if attempt.previous().len() > 8 {
                    return attempt.stop();
                }
                attempt.follow()
            }));

        if proxy.enabled && !proxy.url.trim().is_empty() {
            let url = proxy.url.trim();
            let normalized = if url.contains("://") {
                url.to_string()
            } else {
                format!("http://{url}")
            };
            let p = reqwest::Proxy::all(&normalized)
                .map_err(|e| DomainError::Network(format!("Invalid proxy url: {e}")))?;
            builder = builder.proxy(p);
        }

        builder
            .build()
            .map_err(|e| DomainError::Network(format!("HTTP client init failed: {e}")))
    }

    pub fn refresh_client(&self) -> DomainResult<()> {
        let proxy = self.proxy.read().unwrap().clone();
        let client = Self::build_client(&proxy, 60)?;
        *self.client.write().unwrap() = client;
        Ok(())
    }

    pub fn set_proxy(&self, proxy: ProxyConfig) -> DomainResult<()> {
        *self.proxy.write().unwrap() = proxy;
        self.refresh_client()
    }

    pub fn client(&self) -> reqwest::Client {
        self.client.read().unwrap().clone()
    }

    pub fn set_github_token(&self, token: Option<String>) {
        *self.github_token.write().unwrap() = token;
    }

    pub fn github_token(&self) -> Option<String> {
        self.github_token.read().unwrap().clone()
    }

    pub fn set_host_tokens(&self, tokens: Vec<HostToken>) {
        let mut map = self.host_tokens.write().unwrap();
        map.clear();
        for t in tokens {
            map.insert(normalize_host_key(&t.host), t.token);
        }
    }

    pub fn token_for_host(&self, host: &str) -> Option<String> {
        let key = normalize_host_key(host);
        if key == "github.com"
            || key == "api.github.com"
            || key == "uploads.github.com"
            || key == "raw.githubusercontent.com"
        {
            if let Some(t) = self.github_token() {
                return Some(t);
            }
        }
        self.host_tokens.read().unwrap().get(&key).cloned()
    }

    pub fn backend_enabled(&self) -> bool {
        self.backend_enabled.load(Ordering::Relaxed)
    }

    pub fn set_backend_enabled(&self, enabled: bool) {
        self.backend_enabled.store(enabled, Ordering::Relaxed);
    }

    pub fn rate_limit_snapshot(&self) -> RateLimitSnapshot {
        self.rate_limit.read().unwrap().clone()
    }

    fn record_rate_limit(&self, headers: &HeaderMap) {
        let limit = headers
            .get("x-ratelimit-limit")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse().ok());
        let remaining = headers
            .get("x-ratelimit-remaining")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse().ok());
        let reset = headers
            .get("x-ratelimit-reset")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse().ok());
        if let (Some(limit), Some(remaining)) = (limit, remaining) {
            let mut snap = self.rate_limit.write().unwrap();
            snap.limit = limit;
            snap.remaining = remaining;
            snap.checked = true;
            if let Some(r) = reset {
                snap.reset_epoch = r;
            }
        }
    }

    /// Build a request applying per-host token rules (mirrors upstream `HostTokenInterceptor`):
    /// - explicit Authorization already set always wins;
    /// - tokens are ONLY attached to https requests whose host (with port) matches a saved token;
    /// - `api.github.com` maps to `github.com` token.
    pub fn request(&self, method: Method, url: &str, attach_token: bool) -> RequestBuilder {
        let mut builder = self.client().request(method, url);
        if attach_token {
            if let Ok(parsed) = url::Url::parse(url) {
                if parsed.scheme() == "https" {
                    let host = parsed.host_str().unwrap_or("").to_lowercase();
                    let full_host = match parsed.port() {
                        Some(p) => format!("{host}:{p}"),
                        None => host,
                    };
                    if let Some(tok) = self.token_for_host(&full_host) {
                        if let Ok(val) = HeaderValue::from_str(&format!("token {tok}")) {
                            builder = builder.header(AUTHORIZATION, val);
                        }
                    }
                }
            }
        }
        builder
    }

    pub async fn get_json(&self, url: &str, attach_token: bool) -> DomainResult<Value> {
        self.send_json_with_retry(Method::GET, url, attach_token, None, 3)
            .await
    }

    pub async fn get_json_headers(
        &self,
        url: &str,
        extra_headers: &[(String, String)],
        attach_token: bool,
    ) -> DomainResult<Value> {
        let mut req = self
            .request(Method::GET, url, attach_token)
            .header(ACCEPT, "application/json");
        for (k, v) in extra_headers {
            req = req.header(k.as_str(), v.as_str());
        }
        let resp = req
            .timeout(Duration::from_secs(15))
            .send()
            .await
            .map_err(|e| map_reqwest_err(&e))?;
        let status = resp.status();
        if status.is_success() {
            return resp
                .json::<Value>()
                .await
                .map_err(|e| DomainError::Parse(e.to_string()));
        }
        Err(status_to_error(status, resp.headers()))
    }

    pub async fn send_json_with_retry(
        &self,
        method: Method,
        url: &str,
        attach_token: bool,
        body: Option<Value>,
        max_attempts: u32,
    ) -> DomainResult<Value> {
        let mut attempt = 0;
        let mut delay_ms = 800u64;
        loop {
            attempt += 1;
            let mut req = self
                .request(method.clone(), url, attach_token)
                .header(ACCEPT, "application/json");
            if let Some(b) = &body {
                req = req.json(b);
            }
            let result = req.send().await;
            match result {
                Ok(resp) => {
                    let status = resp.status();
                    if status.is_success() {
                        if url.contains("api.github.com") {
                            self.record_rate_limit(resp.headers());
                        }
                        return resp
                            .json::<Value>()
                            .await
                            .map_err(|e| DomainError::Parse(e.to_string()));
                    }
                    let err = status_to_error(status, resp.headers());
                    if attempt < max_attempts && should_retry(&err) {
                        tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                        delay_ms = (delay_ms * 2).min(15_000);
                        continue;
                    }
                    return Err(err);
                }
                Err(e) => {
                    let err = map_reqwest_err(&e);
                    if attempt < max_attempts && should_retry(&err) {
                        tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                        delay_ms = (delay_ms * 2).min(15_000);
                        continue;
                    }
                    return Err(err);
                }
            }
        }
    }

    pub async fn request_text_with_retry(
        &self,
        method: Method,
        url: &str,
        headers: &[(String, String)],
        body: Option<String>,
        max_attempts: u32,
    ) -> DomainResult<(StatusCode, HeaderMap, String)> {
        let mut attempt = 0;
        let mut delay_ms = 800u64;
        loop {
            attempt += 1;
            let mut req = self.request(method.clone(), url, true);
            for (k, v) in headers {
                req = req.header(k.as_str(), v.as_str());
            }
            if let Some(b) = &body {
                req = req.body(b.clone());
            }
            match req.send().await {
                Ok(resp) => {
                    let status = resp.status();
                    let hdrs = resp.headers().clone();
                    if status.is_success() {
                        if url.contains("api.github.com") {
                            self.record_rate_limit(&hdrs);
                        }
                        let text = resp
                            .text()
                            .await
                            .map_err(|e| DomainError::Network(e.to_string()))?;
                        return Ok((status, hdrs, text));
                    }
                    let err = status_to_error(status, &hdrs);
                    if attempt < max_attempts && should_retry(&err) {
                        tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                        delay_ms = (delay_ms * 2).min(15_000);
                        continue;
                    }
                    return Err(err);
                }
                Err(e) => {
                    let err = map_reqwest_err(&e);
                    if attempt < max_attempts && should_retry(&err) {
                        tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                        delay_ms = (delay_ms * 2).min(15_000);
                        continue;
                    }
                    return Err(err);
                }
            }
        }
    }
}

pub fn map_reqwest_err(e: &reqwest::Error) -> DomainError {
    if e.is_timeout() {
        DomainError::Timeout
    } else {
        DomainError::Network(e.to_string())
    }
}

pub fn should_retry(err: &DomainError) -> bool {
    match err {
        DomainError::Network(_) | DomainError::Timeout | DomainError::MirrorUnavailable => true,
        DomainError::RateLimited { .. } => false,
        _ => false,
    }
}

pub fn status_to_error(status: StatusCode, headers: &HeaderMap) -> DomainError {
    match status {
        StatusCode::UNAUTHORIZED => DomainError::Unauthorized,
        StatusCode::FORBIDDEN => {
            let remaining = headers
                .get("x-ratelimit-remaining")
                .and_then(|v| v.to_str().ok());
            if remaining == Some("0") {
                DomainError::RateLimited {
                    retry_after_secs: None,
                }
            } else {
                DomainError::Forbidden
            }
        }
        StatusCode::NOT_FOUND => DomainError::NotFound,
        StatusCode::TOO_MANY_REQUESTS => {
            let retry = headers
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse::<u64>().ok());
            DomainError::RateLimited {
                retry_after_secs: retry,
            }
        }
        _ => DomainError::Api {
            code: format!("http_{}", status.as_u16()),
            message: None,
        },
    }
}

pub fn decode_base64_clean(raw: &str) -> DomainResult<Vec<u8>> {
    use base64::Engine;
    let clean: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
    base64::engine::general_purpose::STANDARD
        .decode(clean.as_bytes())
        .or_else(|_| base64::engine::general_purpose::STANDARD_NO_PAD.decode(clean.as_bytes()))
        .map_err(|e| DomainError::Parse(format!("base64 decode: {e}")))
}

pub fn default_headers() -> HeaderMap {
    let mut m = HeaderMap::new();
    m.insert(UA_HEADER, HeaderValue::from_static(USER_AGENT));
    m
}

pub fn normalize_host_key(host: &str) -> String {
    let s = host.trim().to_lowercase();
    let without_scheme = s.split_once("://").map(|(_, r)| r).unwrap_or(&s);
    let without_path = without_scheme.split('/').next().unwrap_or(without_scheme);
    without_path.trim_end_matches('/').to_string()
}

pub fn api_base_for_host(host: &str) -> String {
    let h = host.trim().trim_end_matches('/');
    let origin = if h.contains("://") {
        h.to_string()
    } else {
        format!("https://{h}")
    };
    format!("{origin}/api/v1")
}

#[allow(dead_code)]
async fn status_to_error_owned(status: StatusCode, resp: Response) -> DomainError {
    status_to_error(status, resp.headers())
}
