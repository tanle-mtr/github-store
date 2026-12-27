use std::collections::BTreeMap;
use std::sync::Arc;

use gs_domain::{
    parse_my_review_state, parse_review_summary, DomainError, DomainResult, MyReviewState,
    Platform, Rating, Review, ReviewsPage, BACKEND_ORIGIN, USER_AGENT,
};
use reqwest::Method;
use serde_json::{json, Value};

use crate::http::HttpContext;

/// Client for the official Komi/GitHub Store reviews backend (`docs/agents/reviews.md`).
/// Public reads never send the user's token; personal writes send `X-GitHub-Token`.
pub struct ReviewsService {
    http: Arc<HttpContext>,
}

impl ReviewsService {
    pub fn new(http: Arc<HttpContext>) -> Self {
        Self { http }
    }

    fn base(&self) -> String {
        format!("{BACKEND_ORIGIN}/v1/reviews")
    }

    async fn public_get(&self, url: &str) -> DomainResult<Value> {
        let resp = self
            .http
            .client()
            .get(url)
            .header("User-Agent", USER_AGENT)
            .header("Accept", "application/json")
            .timeout(std::time::Duration::from_secs(12))
            .send()
            .await
            .map_err(|e| DomainError::Network(e.to_string()))?;
        self.handle_response(resp, false).await
    }

    async fn authed_req(
        &self,
        method: Method,
        url: &str,
        body: Option<Value>,
    ) -> DomainResult<(reqwest::StatusCode, Value)> {
        let token = self.http.github_token().ok_or(DomainError::Unauthorized)?;
        let mut req = self
            .http
            .client()
            .request(method, url)
            .header("User-Agent", USER_AGENT)
            .header("Accept", "application/json")
            .header("X-GitHub-Token", token)
            .timeout(std::time::Duration::from_secs(15));
        if let Some(b) = body {
            req = req.json(&b);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| DomainError::Network(e.to_string()))?;
        let status = resp.status();
        if status.as_u16() == 204 {
            return Ok((status, Value::Null));
        }
        let val = self.handle_response_value_only(resp).await?;
        Ok((status, val))
    }

    async fn handle_response_value_only(&self, resp: reqwest::Response) -> DomainResult<Value> {
        let status = resp.status();
        let text = resp
            .text()
            .await
            .map_err(|e| DomainError::Network(e.to_string()))?;
        let val: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        if status.is_success() {
            return Ok(val);
        }
        Err(map_review_error(status, &val))
    }

    async fn handle_response(&self, resp: reqwest::Response, _auth: bool) -> DomainResult<Value> {
        let status = resp.status();
        let text = resp
            .text()
            .await
            .map_err(|e| DomainError::Network(e.to_string()))?;
        let val: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        if status.is_success() {
            return Ok(val);
        }
        Err(map_review_error(status, &val))
    }

    pub async fn list_reviews(
        &self,
        owner: &str,
        name: &str,
        host: &str,
        sort: &str,
        rating: Option<u32>,
        page: u32,
        limit: u32,
        fresh_nonce: Option<&str>,
    ) -> DomainResult<ReviewsPage> {
        let mut url = format!(
            "{}/repo/{owner}/{name}?host={host}&sort={sort}&page={page}&limit={limit}",
            self.base()
        );
        if let Some(r) = rating {
            url.push_str(&format!("&rating={r}"));
        }
        if let Some(nonce) = fresh_nonce {
            url.push_str(&format!("&fresh={nonce}"));
        }
        let val = self.public_get(&url).await?;
        let summary = parse_review_summary(val.get("summary").unwrap_or(&Value::Null));
        let reviews = val
            .get("reviews")
            .and_then(|r| r.as_array())
            .map(|arr| arr.iter().map(Review::from_json).collect())
            .unwrap_or_default();
        Ok(ReviewsPage {
            summary,
            reviews,
            page: val
                .get("page")
                .and_then(|p| p.as_u64())
                .unwrap_or(page as u64) as u32,
            has_more: val
                .get("hasMore")
                .and_then(|b| b.as_bool())
                .unwrap_or(false),
        })
    }

    pub async fn summaries(
        &self,
        full_names: &[String],
        host: &str,
    ) -> DomainResult<BTreeMap<String, Rating>> {
        if full_names.is_empty() {
            return Ok(BTreeMap::new());
        }
        let mut out = BTreeMap::new();
        for chunk in full_names.chunks(50) {
            let qs: Vec<String> = chunk
                .iter()
                .map(|f| {
                    format!(
                        "r={}",
                        url::form_urlencoded::byte_serialize(f.as_bytes()).collect::<String>()
                    )
                })
                .collect();
            let url = format!("{}/summaries?{}&host={}", self.base(), qs.join("&"), host);
            let val = self.public_get(&url).await?;
            if let Some(map) = val.get("summaries").and_then(|s| s.as_object()) {
                for (k, v) in map {
                    out.insert(
                        k.clone(),
                        Rating {
                            average: v.get("average").and_then(|a| a.as_f64()).map(|x| x as f32),
                            count: v.get("count").and_then(|c| c.as_u64()).unwrap_or(0) as u32,
                        },
                    );
                }
            }
        }
        Ok(out)
    }

    pub async fn my_state(
        &self,
        owner: &str,
        name: &str,
        host: &str,
    ) -> DomainResult<MyReviewState> {
        let url = format!(
            "{}/repo/{owner}/{name}/mine?host={}",
            self.base(),
            urlencoding_encode(host)
        );
        let (status, val) = self.authed_req(Method::GET, &url, None).await?;
        if !status.is_success() {
            return Err(map_review_error(status, &val));
        }
        Ok(parse_my_review_state(&val))
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn put_review(
        &self,
        owner: &str,
        name: &str,
        host: &str,
        rating: u32,
        text: Option<&str>,
        version: Option<&str>,
        platform: Platform,
        app_label: Option<&str>,
    ) -> DomainResult<Review> {
        if text.map(|t| t.chars().count() > 2000).unwrap_or(false) {
            return Err(DomainError::Api {
                code: "text_too_long".into(),
                message: None,
            });
        }
        let mut body = json!({
            "rating": rating,
            "platform": platform.key(),
        });
        if let Some(t) = text.map(str::trim).filter(|t| !t.is_empty()) {
            body["text"] = Value::from(t);
        }
        if let Some(v) = version.map(str::trim).filter(|s| !s.is_empty()) {
            body["version"] = Value::from(v.chars().take(128).collect::<String>());
        }
        if let Some(a) = app_label.map(str::trim).filter(|s| !s.is_empty()) {
            body["appLabel"] = Value::from(a.chars().take(128).collect::<String>());
        }
        let url = format!(
            "{}/repo/{owner}/{name}?host={}",
            self.base(),
            urlencoding_encode(host)
        );
        let (status, val) = self.authed_req(Method::PUT, &url, Some(body)).await?;
        if !status.is_success() {
            return Err(map_review_error(status, &val));
        }
        Ok(Review::from_json(&val))
    }

    pub async fn delete_review(&self, owner: &str, name: &str, host: &str) -> DomainResult<()> {
        let url = format!(
            "{}/repo/{owner}/{name}?host={}",
            self.base(),
            urlencoding_encode(host)
        );
        let (status, val) = self.authed_req(Method::DELETE, &url, None).await?;
        if status.is_success() {
            Ok(())
        } else {
            Err(map_review_error(status, &val))
        }
    }

    pub async fn vote(&self, review_id: &str, value: Option<i32>) -> DomainResult<()> {
        let url = format!("{}/item/{review_id}/vote", self.base());
        let (status, val) = match value {
            Some(v @ (1 | -1)) => {
                self.authed_req(Method::PUT, &url, Some(json!({ "value": v })))
                    .await?
            }
            _ => self.authed_req(Method::DELETE, &url, None).await?,
        };
        if status.is_success() {
            Ok(())
        } else {
            Err(map_review_error(status, &val))
        }
    }

    pub async fn report(
        &self,
        review_id: &str,
        reason: &str,
        note: Option<&str>,
    ) -> DomainResult<()> {
        let url = format!("{}/item/{review_id}/report", self.base());
        let mut body = json!({ "reason": reason });
        if let Some(n) = note.map(str::trim).filter(|s| !s.is_empty()) {
            body["note"] = Value::from(n.chars().take(500).collect::<String>());
        }
        let (status, val) = self.authed_req(Method::POST, &url, Some(body)).await?;
        if status.is_success() || status.as_u16() == 202 {
            Ok(())
        } else {
            Err(map_review_error(status, &val))
        }
    }

    pub async fn put_reply(
        &self,
        review_id: &str,
        text: &str,
    ) -> DomainResult<gs_domain::ReviewReply> {
        let url = format!("{}/item/{review_id}/reply", self.base());
        let (status, val) = self
            .authed_req(Method::PUT, &url, Some(json!({ "text": text })))
            .await?;
        if !status.is_success() {
            return Err(map_review_error(status, &val));
        }
        Ok(Review::from_json(&json!({"reply": val}))
            .reply
            .unwrap_or(gs_domain::ReviewReply {
                author: None,
                text: text.to_string(),
                created_at: None,
                updated_at: None,
            }))
    }

    pub async fn delete_reply(&self, review_id: &str) -> DomainResult<()> {
        let url = format!("{}/item/{review_id}/reply", self.base());
        let (status, val) = self.authed_req(Method::DELETE, &url, None).await?;
        if status.is_success() {
            Ok(())
        } else {
            Err(map_review_error(status, &val))
        }
    }
}

fn map_review_error(status: reqwest::StatusCode, body: &Value) -> DomainError {
    let code = body.get("error").and_then(|e| e.as_str()).unwrap_or("");
    if code == "rate_limited" || status.as_u16() == 429 {
        return DomainError::RateLimited {
            retry_after_secs: None,
        };
    }
    match code {
        "account_too_new" | "own_repo" | "own_review" | "banned" | "not_maintainer"
        | "auth_invalid" | "auth_required" => DomainError::Api {
            code: code.to_string(),
            message: None,
        },
        _ => match status.as_u16() {
            401 => DomainError::Unauthorized,
            404 => DomainError::NotFound,
            403 => DomainError::Forbidden,
            400 | 422 => DomainError::Api {
                code: if code.is_empty() {
                    "invalid_request".into()
                } else {
                    code.to_string()
                },
                message: body
                    .get("message")
                    .and_then(|m| m.as_str())
                    .map(|s| s.to_string()),
            },
            _ => DomainError::Network(format!("reviews backend HTTP {}", status.as_u16())),
        },
    }
}

fn urlencoding_encode(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}
