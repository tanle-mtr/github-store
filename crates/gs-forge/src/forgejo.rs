use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use gs_domain::{DomainError, DomainResult, Release, ReleaseAsset, RepoSummary, UserProfile};
use serde_json::Value;

use crate::http::{api_base_for_host, decode_base64_clean, normalize_host_key, HttpContext};

/// Client for Codeberg and any Forgejo / Gitea compatible host.
#[derive(Clone)]
pub struct ForgejoClient {
    pub host: String,
    pub base_url: String,
    pub http: Arc<HttpContext>,
}

impl ForgejoClient {
    pub fn new(host: &str, http: Arc<HttpContext>) -> Self {
        let base_url = api_base_for_host(host);
        Self {
            host: normalize_host_key(host),
            base_url,
            http,
        }
    }

    pub fn api_url(&self, path: &str) -> String {
        format!("{}{}", self.base_url, path)
    }

    pub async fn search_repos(
        &self,
        query: &str,
        page: u32,
        limit: u32,
    ) -> DomainResult<(Vec<RepoSummary>, bool)> {
        let q = urlencoding_encode(query);
        let url = format!(
            "{}/repos/search?q={}&page={page}&limit={limit}",
            self.base_url, q
        );
        let val = self.http.get_json(&url, true).await?;
        let items = extract_forgejo_list(&val);
        let has_more = items.len() as u32 >= limit;
        let repos = items
            .iter()
            .map(|v| RepoSummary::from_github_json(v, &self.host))
            .collect();
        Ok((repos, has_more))
    }

    pub async fn get_repo(&self, owner: &str, repo: &str) -> DomainResult<RepoSummary> {
        let url = self.api_url(&format!("/repos/{owner}/{repo}"));
        let val = self.http.get_json(&url, true).await?;
        Ok(RepoSummary::from_github_json(&val, &self.host))
    }

    pub async fn releases(
        &self,
        owner: &str,
        repo: &str,
        page: u32,
        limit: u32,
    ) -> DomainResult<Vec<Release>> {
        let url = self.api_url(&format!(
            "/repos/{owner}/{repo}/releases?page={page}&limit={limit}"
        ));
        let val = self.http.get_json(&url, true).await?;
        let arr = val
            .as_array()
            .cloned()
            .or_else(|| val.get("data").and_then(|d| d.as_array()).cloned())
            .unwrap_or_default();
        Ok(arr.iter().map(Release::from_json).collect())
    }

    /// Upstream note: Forgejo has no `/readme` endpoint -> `/contents/README.md?ref={branch}`,
    /// falling back to scanning `/contents` for a readme file, then raw download_url.
    pub async fn readme(&self, owner: &str, repo: &str, branch: &str) -> DomainResult<String> {
        let url = self.api_url(&format!(
            "/repos/{owner}/{repo}/contents/README.md?ref={branch}"
        ));
        match self.http.get_json(&url, true).await {
            Ok(val) => {
                if let Some(text) = self.read_content_value(&val).await? {
                    return Ok(text);
                }
            }
            Err(_) => {}
        }

        let list_url = self.api_url(&format!("/repos/{owner}/{repo}/contents?ref={branch}"));
        if let Ok(list_val) = self.http.get_json(&list_url, true).await {
            if let Some(items) = extract_array_opt(&list_val) {
                for entry in &items {
                    let name = entry
                        .get("name")
                        .and_then(|n| n.as_str())
                        .unwrap_or("")
                        .to_lowercase();
                    if name.starts_with("readme") {
                        if let Some(text) = self.read_content_value(entry).await? {
                            return Ok(text);
                        }
                        if let Some(path) = entry.get("path").and_then(|p| p.as_str()) {
                            let sub = self.api_url(&format!(
                                "/repos/{owner}/{repo}/contents/{path}?ref={branch}"
                            ));
                            if let Ok(v) = self.http.get_json(&sub, true).await {
                                if let Some(t) = self.read_content_value(&v).await? {
                                    return Ok(t);
                                }
                            }
                        }
                    }
                }
            }
        }
        Err(DomainError::NotFound)
    }

    async fn read_content_value(&self, val: &Value) -> DomainResult<Option<String>> {
        if let Some(content) = val.get("content").and_then(|c| c.as_str()) {
            let enc = val
                .get("encoding")
                .and_then(|e| e.as_str())
                .unwrap_or("base64");
            if enc.eq_ignore_ascii_case("base64") {
                let bytes = decode_base64_clean(content)?;
                return Ok(Some(String::from_utf8_lossy(&bytes).to_string()));
            }
            return Ok(Some(content.to_string()));
        }
        if let Some(dl) = val.get("download_url").and_then(|u| u.as_str()) {
            let resp = self
                .http
                .request(reqwest::Method::GET, dl, true)
                .send()
                .await
                .map_err(|e| DomainError::Network(e.to_string()))?;
            if resp.status().is_success() {
                let text = resp
                    .text()
                    .await
                    .map_err(|e| DomainError::Network(e.to_string()))?;
                return Ok(Some(text));
            }
        }
        Ok(None)
    }

    pub async fn user_profile(&self, username: &str) -> DomainResult<UserProfile> {
        let url = self.api_url(&format!("/users/{username}"));
        let val = self.http.get_json(&url, true).await?;
        let mut v = val.clone();
        if v.get("public_repos").is_none() {
            let count = v.get("repos_count").and_then(|x| x.as_u64()).unwrap_or(0);
            v["public_repos"] = Value::from(count);
        }
        Ok(UserProfile::from_github_json(&v))
    }

    pub async fn user_repos(
        &self,
        username: &str,
        page: u32,
        limit: u32,
    ) -> DomainResult<Vec<RepoSummary>> {
        let url = self.api_url(&format!(
            "/users/{username}/repos?page={page}&limit={limit}"
        ));
        let val = self.http.get_json(&url, true).await?;
        let items = extract_forgejo_list(&val);
        Ok(items
            .iter()
            .map(|v| RepoSummary::from_github_json(v, &self.host))
            .collect())
    }

    pub async fn validate_token(&self) -> DomainResult<String> {
        let url = self.api_url("/user");
        let val = self.http.get_json(&url, true).await?;
        val.get("login")
            .or_else(|| val.get("username"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .ok_or_else(|| DomainError::Parse("missing login in user response".into()))
    }

    pub fn find_checksum_for_asset(
        &self,
        assets: &[ReleaseAsset],
        target: &ReleaseAsset,
    ) -> Option<ReleaseAsset> {
        let lower = target.name.to_lowercase();
        let sha256_candidates: Vec<&ReleaseAsset> = assets
            .iter()
            .filter(|a| {
                let n = a.name.to_lowercase();
                n == format!("{lower}.sha256")
                    || n == "checksums.txt"
                    || n == "sha256sums.txt"
                    || n == "sha256sums"
            })
            .collect();
        sha256_candidates.into_iter().next().cloned()
    }
}

pub fn extract_array_opt(v: &Value) -> Option<Vec<Value>> {
    if let Some(arr) = v.as_array() {
        return Some(arr.clone());
    }
    if let Some(arr) = v.get("data").and_then(|d| d.as_array()) {
        return Some(arr.clone());
    }
    if let Some(arr) = v.get("items").and_then(|d| d.as_array()) {
        return Some(arr.clone());
    }
    None
}

fn extract_forgejo_list(v: &Value) -> Vec<Value> {
    extract_array_opt(v).unwrap_or_default()
}

pub fn urlencoding_encode(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

/// Caches one `ForgejoClient` per host (mirrors upstream `ForgejoClientRegistry`).
pub struct ForgeRegistry {
    clients: Mutex<HashMap<String, ForgejoClient>>,
    http: Arc<HttpContext>,
}

impl ForgeRegistry {
    pub fn new(http: Arc<HttpContext>) -> Self {
        Self {
            clients: Mutex::new(HashMap::new()),
            http,
        }
    }

    pub fn client_for(&self, host: &str) -> ForgejoClient {
        let key = normalize_host_key(host);
        {
            let map = self.clients.lock().unwrap();
            if let Some(c) = map.get(&key) {
                return c.clone();
            }
        }
        let client = ForgejoClient::new(&key, self.http.clone());
        self.clients.lock().unwrap().insert(key, client.clone());
        client
    }

    pub fn clear_cache(&self) {
        self.clients.lock().unwrap().clear();
    }
}
