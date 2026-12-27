use std::sync::Arc;
use std::time::{Duration, Instant};

use gs_domain::{DeviceFlowStart, DomainError, DomainResult, UserProfile};
use reqwest::Method;
use serde_json::Value;

use crate::forgejo::ForgejoClient;
use crate::http::HttpContext;

pub struct AuthService {
    http: Arc<HttpContext>,
}

/// Scopes pre-selected for the user on GitHub's token creation / authorization pages.
pub const PRE_SCOPED_TOKEN_SCOPES: &str = "repo,read:user,user:email,gist";
pub const PRE_SCOPED_OAUTH_SCOPES: &str = "repo read:user user:email";

impl AuthService {
    pub fn new(http: Arc<HttpContext>) -> Self {
        Self { http }
    }

    /// GitHub Personal Access Token creation page with scopes & description ALREADY pre-selected:
    /// `https://github.com/settings/tokens/new?scopes=...&description=...`
    pub fn pre_scoped_pat_url() -> String {
        let scopes: String =
            url::form_urlencoded::byte_serialize(PRE_SCOPED_TOKEN_SCOPES.as_bytes()).collect();
        let desc: String =
            url::form_urlencoded::byte_serialize("GitHub Store (Rust) API Token".as_bytes())
                .collect();
        format!("https://github.com/settings/tokens/new?scopes={scopes}&description={desc}")
    }

    /// GitHub OAuth web authorize URL with pre-selected scopes (`scope=...`).
    pub fn pre_scoped_oauth_url(client_id: &str) -> String {
        let cid = if client_id.trim().is_empty() {
            gs_domain::DEFAULT_GITHUB_CLIENT_ID
        } else {
            client_id.trim()
        };
        let scope: String =
            url::form_urlencoded::byte_serialize(PRE_SCOPED_OAUTH_SCOPES.as_bytes()).collect();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let state = format!("{:032x}", nanos ^ (std::process::id() as u128));
        format!(
            "https://github.com/login/oauth/authorize?client_id={cid}&scope={scope}&state={state}"
        )
    }

    /// Consumes an OAuth handoff id (or a pasted `githubstore://auth?handoff=...&state=...` redirect URL)
    /// through the official backend's one-time handoff store to obtain the access token.
    pub async fn consume_oauth_handoff(&self, input: &str) -> DomainResult<String> {
        let raw = input.trim();
        if raw.is_empty() {
            return Err(DomainError::InvalidUrl("empty handoff input".into()));
        }
        let handoff_id = if let Ok(u) = url::Url::parse(raw) {
            u.query_pairs()
                .find(|(k, _)| k == "handoff")
                .map(|(_, v)| v.to_string())
                .or_else(|| {
                    if raw.starts_with("http") || raw.starts_with("githubstore") {
                        raw.rsplit('/')
                            .next()
                            .filter(|s| !s.contains('?'))
                            .map(|s| s.to_string())
                    } else {
                        None
                    }
                })
                .unwrap_or_else(|| raw.to_string())
        } else if let Some(idx) = raw.find("handoff=") {
            raw[idx + 8..].split('&').next().unwrap_or("").to_string()
        } else {
            raw.to_string()
        };

        if handoff_id.is_empty() {
            return Err(DomainError::InvalidUrl("missing handoff parameter".into()));
        }

        let safe_id: String = handoff_id
            .chars()
            .filter(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
            .collect();
        let url = format!("{}/v1/oauth/handoff/{}", gs_domain::BACKEND_ORIGIN, safe_id);
        let resp = self
            .http
            .client()
            .post(&url)
            .header("Accept", "application/json")
            .header("User-Agent", "GithubStore/1.0 (WebAuth)")
            .send()
            .await
            .map_err(|e| DomainError::Network(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(DomainError::Api {
                code: format!("http_{}", resp.status().as_u16()),
                message: Some("OAuth handoff expired or already used".into()),
            });
        }
        let val: Value = resp
            .json()
            .await
            .map_err(|e| DomainError::Parse(e.to_string()))?;
        let token = val
            .get("access_token")
            .and_then(|t| t.as_str())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| DomainError::Parse("missing access_token in handoff response".into()))?;
        self.http.set_github_token(Some(token.to_string()));
        Ok(token.to_string())
    }

    /// GitHub OAuth Device Flow start (direct to GitHub, same client id & scope as upstream).
    pub async fn start_device_flow(&self, client_id: &str) -> DomainResult<DeviceFlowStart> {
        match self.start_device_flow_direct(client_id).await {
            Ok(d) => Ok(d),
            Err(direct_err) => {
                log::warn!("Direct GitHub device flow failed ({}), falling back to official backend device flow", direct_err.kind_key());
                self.start_device_flow_backend().await
            }
        }
    }

    async fn start_device_flow_direct(&self, client_id: &str) -> DomainResult<DeviceFlowStart> {
        let client_id = if client_id.trim().is_empty() {
            gs_domain::DEFAULT_GITHUB_CLIENT_ID
        } else {
            client_id.trim()
        };
        let resp = self
            .http
            .client()
            .post("https://github.com/login/device/code")
            .header("Accept", "application/json")
            .header("User-Agent", "GithubStore/1.0 (DeviceFlow)")
            .form(&[("client_id", client_id), ("scope", "repo")])
            .timeout(Duration::from_secs(12))
            .send()
            .await
            .map_err(|e| DomainError::Network(e.to_string()))?;

        if !resp.status().is_success() {
            return Err(DomainError::Api {
                code: format!("http_{}", resp.status().as_u16()),
                message: Some("device flow start failed".into()),
            });
        }
        let val: Value = resp
            .json()
            .await
            .map_err(|e| DomainError::Parse(e.to_string()))?;
        Ok(DeviceFlowStart {
            device_code: val
                .get("device_code")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            user_code: val
                .get("user_code")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            verification_uri: val
                .get("verification_uri")
                .and_then(|v| v.as_str())
                .unwrap_or("https://github.com/login/device")
                .to_string(),
            expires_in: val
                .get("expires_in")
                .and_then(|v| v.as_u64())
                .unwrap_or(900),
            interval: val.get("interval").and_then(|v| v.as_u64()).unwrap_or(5),
            via_backend: false,
        })
    }

    async fn start_device_flow_backend(&self) -> DomainResult<DeviceFlowStart> {
        let url = format!(
            "{}/auth/device/start",
            gs_domain::BACKEND_BASE_URL.trim_end_matches('/')
        );
        let resp = self
            .http
            .client()
            .post(&url)
            .header("Accept", "application/json")
            .header("User-Agent", "GithubStore/1.0 (DeviceFlow)")
            .timeout(Duration::from_secs(12))
            .send()
            .await
            .map_err(|e| DomainError::Network(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(crate::http::status_to_error(resp.status(), resp.headers()));
        }
        let val: Value = resp
            .json()
            .await
            .map_err(|e| DomainError::Parse(e.to_string()))?;
        Ok(DeviceFlowStart {
            device_code: val
                .get("device_code")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            user_code: val
                .get("user_code")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            verification_uri: val
                .get("verification_uri")
                .and_then(|v| v.as_str())
                .unwrap_or("https://github.com/login/device")
                .to_string(),
            expires_in: val
                .get("expires_in")
                .and_then(|v| v.as_u64())
                .unwrap_or(899),
            interval: val.get("interval").and_then(|v| v.as_u64()).unwrap_or(5),
            via_backend: true,
        })
    }

    async fn poll_once(
        &self,
        client_id: &str,
        device_code: &str,
        via_backend: bool,
    ) -> DomainResult<String> {
        if via_backend {
            return self.poll_once_backend(device_code).await;
        }
        let resp = self
            .http
            .client()
            .post("https://github.com/login/oauth/access_token")
            .header("Accept", "application/json")
            .header("User-Agent", "GithubStore/1.0 (DeviceFlow)")
            .form(&[
                ("client_id", client_id),
                ("device_code", device_code),
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ])
            .timeout(Duration::from_secs(15))
            .send()
            .await;
        match resp {
            Ok(r) => {
                let val: Value = r
                    .json()
                    .await
                    .map_err(|e| DomainError::Parse(e.to_string()))?;
                Self::parse_token_or_error(&val)
            }
            Err(_) => {
                // Direct access_token unreachable -> try backend poll endpoint if device code was started via backend-compatible flow
                self.poll_once_backend(device_code).await
            }
        }
    }

    async fn poll_once_backend(&self, device_code: &str) -> DomainResult<String> {
        let url = format!(
            "{}/auth/device/poll",
            gs_domain::BACKEND_BASE_URL.trim_end_matches('/')
        );
        let resp = self
            .http
            .client()
            .post(&url)
            .header("Accept", "application/json")
            .header("User-Agent", "GithubStore/1.0 (DeviceFlow)")
            .form(&[("device_code", device_code)])
            .timeout(Duration::from_secs(20))
            .send()
            .await
            .map_err(|e| DomainError::Network(e.to_string()))?;
        let val: Value = resp
            .json()
            .await
            .map_err(|e| DomainError::Parse(e.to_string()))?;
        Self::parse_token_or_error(&val)
    }

    fn parse_token_or_error(val: &Value) -> DomainResult<String> {
        if let Some(token) = val
            .get("access_token")
            .and_then(|t| t.as_str())
            .filter(|s| !s.is_empty())
        {
            return Ok(token.to_string());
        }
        match val.get("error").and_then(|e| e.as_str()).unwrap_or("") {
            "authorization_pending" => Err(DomainError::AuthorizationPending),
            "slow_down" => Err(DomainError::RateLimited {
                retry_after_secs: Some(5),
            }),
            "expired_token" => Err(DomainError::AuthorizationExpired),
            "access_denied" => Err(DomainError::AccessDenied),
            other => Err(DomainError::Api {
                code: if other.is_empty() {
                    "backend_poll_error".into()
                } else {
                    other.to_string()
                },
                message: val
                    .get("error_description")
                    .and_then(|d| d.as_str())
                    .map(|s| s.to_string()),
            }),
        }
    }

    /// Runs the polling loop until the user authorizes, cancels via `cancel_rx`, or expiry.
    pub async fn poll_device_flow_until_done(
        &self,
        client_id: &str,
        start: &DeviceFlowStart,
        mut cancel_rx: tokio::sync::watch::Receiver<bool>,
    ) -> DomainResult<String> {
        let deadline = Instant::now() + Duration::from_secs(start.expires_in.max(60));
        let mut interval_secs = start.interval.max(3);
        loop {
            if *cancel_rx.borrow() {
                return Err(DomainError::Cancelled);
            }
            if Instant::now() >= deadline {
                return Err(DomainError::AuthorizationExpired);
            }
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(interval_secs)) => {}
                changed = cancel_rx.changed() => {
                    if changed.is_ok() && *cancel_rx.borrow() {
                        return Err(DomainError::Cancelled);
                    }
                }
            }
            if Instant::now() >= deadline {
                return Err(DomainError::AuthorizationExpired);
            }
            match self
                .poll_once(client_id, &start.device_code, start.via_backend)
                .await
            {
                Ok(token) => return Ok(token),
                Err(DomainError::AuthorizationPending) => continue,
                Err(DomainError::RateLimited { retry_after_secs }) => {
                    interval_secs = (interval_secs + retry_after_secs.unwrap_or(5)).min(30);
                    continue;
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// Upstream behaviour (`signInWithPat`): validates against `/user`, and if GitHub is
    /// *unreachable* (network/timeout), still saves the token optimistically.
    pub async fn login_with_pat(&self, token: &str) -> DomainResult<(String, Option<UserProfile>)> {
        let clean = token.trim();
        if clean.is_empty() {
            return Err(DomainError::Unauthorized);
        }
        let (status, _, body) = self
            .http
            .request_text_with_retry(
                Method::GET,
                "https://api.github.com/user",
                &[
                    ("Authorization".into(), format!("token {clean}")),
                    ("Accept".into(), "application/json".into()),
                    ("User-Agent".into(), gs_domain::USER_AGENT.into()),
                ],
                None,
                2,
            )
            .await?;

        if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
            return Err(DomainError::Unauthorized);
        }
        if status.is_success() {
            let val: Value =
                serde_json::from_str(&body).map_err(|e| DomainError::Parse(e.to_string()))?;
            let profile = UserProfile::from_github_json(&val);
            let login = profile.login.clone();
            self.http.set_github_token(Some(clean.to_string()));
            return Ok((login, Some(profile)));
        }
        Err(DomainError::Api {
            code: format!("http_{}", status.as_u16()),
            message: None,
        })
    }

    pub async fn login_with_pat_resilient(
        &self,
        token: &str,
    ) -> DomainResult<(String, Option<UserProfile>)> {
        let clean = token.trim();
        if clean.is_empty() {
            return Err(DomainError::Unauthorized);
        }
        let client = self.http.client();
        let res = client
            .get("https://api.github.com/user")
            .header("Authorization", format!("token {clean}"))
            .header("Accept", "application/json")
            .header("User-Agent", gs_domain::USER_AGENT)
            .timeout(Duration::from_secs(10))
            .send()
            .await;

        match res {
            Ok(resp) if resp.status().is_success() => {
                let val: Value = resp
                    .json()
                    .await
                    .map_err(|e| DomainError::Parse(e.to_string()))?;
                let profile = UserProfile::from_github_json(&val);
                self.http.set_github_token(Some(clean.to_string()));
                Ok((profile.login.clone(), Some(profile)))
            }
            Ok(resp) if resp.status().as_u16() == 401 || resp.status().as_u16() == 403 => {
                Err(DomainError::Unauthorized)
            }
            Ok(_) | Err(_) => {
                // GitHub unreachable -> save optimistically (upstream `signInWithPat`)
                self.http.set_github_token(Some(clean.to_string()));
                Ok(("optimistic-token".to_string(), None))
            }
        }
    }

    pub async fn validate_host_token(&self, host: &str, token: &str) -> DomainResult<String> {
        let clean = token.trim();
        if clean.is_empty() {
            return Err(DomainError::Unauthorized);
        }
        // If host is github.com, validate against GitHub
        if host.eq_ignore_ascii_case("github.com") {
            return self.login_with_pat(clean).await.map(|(l, _)| l);
        }
        let client = ForgejoClient::new(host, self.http.clone());
        let url = client.api_url("/user");
        let resp = self
            .http
            .request(Method::GET, &url, false)
            .header("Authorization", format!("token {clean}"))
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(|e| DomainError::Network(e.to_string()))?;
        if !resp.status().is_success() {
            return Err(DomainError::Unauthorized);
        }
        let val: Value = resp
            .json()
            .await
            .map_err(|e| DomainError::Parse(e.to_string()))?;
        Ok(val
            .get("login")
            .or_else(|| val.get("username"))
            .and_then(|v| v.as_str())
            .unwrap_or("user")
            .to_string())
    }

    pub fn logout(&self) {
        self.http.set_github_token(None);
    }
}
