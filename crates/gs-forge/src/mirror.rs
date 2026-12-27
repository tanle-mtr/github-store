use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::stream::{FuturesUnordered, StreamExt};
use gs_domain::utils::mirror_rewriter::{self, bundled_mirrors, mirror_probe_url};
use gs_domain::{MirrorConfig, MirrorType, Tweaks};
use tokio::sync::RwLock;

use crate::http::HttpContext;

pub struct MirrorService {
    http: Arc<HttpContext>,
    custom_mirrors: RwLock<Vec<MirrorConfig>>,
    probed_latencies: RwLock<std::collections::HashMap<String, u64>>,
    remote_health: RwLock<std::collections::HashMap<String, (bool, Option<u64>)>>,
}

impl MirrorService {
    pub fn new(http: Arc<HttpContext>) -> Self {
        Self {
            http,
            custom_mirrors: RwLock::new(Vec::new()),
            probed_latencies: RwLock::new(std::collections::HashMap::new()),
            remote_health: RwLock::new(std::collections::HashMap::new()),
        }
    }

    /// Fetches official live mirror health status from `/v1/mirrors/list`.
    pub async fn refresh_from_backend(&self) -> Vec<MirrorConfig> {
        let url = format!("{}/mirrors/list", crate::BACKEND_BASE);
        if let Ok(val) = self.http.get_json(&url, false).await {
            if let Some(arr) = val.get("mirrors").and_then(|m| m.as_array()) {
                let mut health = self.remote_health.write().await;
                for m in arr {
                    let Some(id) = m.get("id").and_then(|x| x.as_str()) else {
                        continue;
                    };
                    let status_ok = m
                        .get("status")
                        .and_then(|s| s.as_str())
                        .map(|s| s == "ok")
                        .unwrap_or(true);
                    let latency = m.get("latency_ms").and_then(|x| x.as_u64());
                    health.insert(id.to_string(), (status_ok, latency));
                }
            }
        }
        self.all_mirrors().await
    }

    pub async fn sync_from_tweaks(&self, tweaks: &Tweaks) {
        *self.custom_mirrors.write().await = tweaks.custom_mirrors.clone();
    }

    pub async fn all_mirrors(&self) -> Vec<MirrorConfig> {
        let mut list = bundled_mirrors();
        for cm in self.custom_mirrors.read().await.iter() {
            list.push(cm.clone());
        }
        let latencies = self.probed_latencies.read().await;
        let remote = self.remote_health.read().await;
        for m in &mut list {
            if let Some(ms) = latencies.get(&m.id) {
                m.latency_ms = Some(*ms);
            } else if let Some((_, Some(ms))) = remote.get(&m.id) {
                m.latency_ms = Some(*ms);
            }
        }
        list
    }

    pub async fn find_mirror(&self, id: &str) -> Option<MirrorConfig> {
        self.all_mirrors().await.into_iter().find(|m| m.id == id)
    }

    /// Measures latency of all mirrors concurrently (mirrors upstream `MirrorLatencyProbe`).
    pub async fn probe_all(&self) -> Vec<MirrorConfig> {
        let mirrors = self.all_mirrors().await;
        let mut tasks = FuturesUnordered::new();
        for m in mirrors {
            let client = self.http.client();
            tasks.push(async move {
                let url = mirror_probe_url(m.url_template.as_deref());
                let start = Instant::now();
                let res = client
                    .get(&url)
                    .timeout(Duration::from_secs(8))
                    .header("Range", "bytes=0-1023")
                    .send()
                    .await;
                match res {
                    Ok(resp) if resp.status().is_success() || resp.status().as_u16() == 206 => {
                        let ms = start.elapsed().as_millis() as u64;
                        Some((m.id, ms))
                    }
                    _ => None,
                }
            });
        }

        let mut latencies = self.probed_latencies.write().await;
        while let Some(done) = tasks.next().await {
            if let Some((id, ms)) = done {
                latencies.insert(id, ms);
            }
        }
        drop(latencies);
        self.all_mirrors().await
    }

    /// Ordered candidate mirrors for downloading a given URL:
    /// - mirror id "direct" -> only direct
    /// - mirror id "auto" -> fastest probed mirror (if not direct-only), then other community mirrors, direct last
    /// - specific id -> selected mirror first, direct fallback, then other community mirrors
    pub async fn candidate_urls(
        &self,
        url: &str,
        selected_id: &str,
    ) -> Vec<(String, String, bool)> {
        let mirrors = self.all_mirrors().await;
        let by_id = |id: &str| mirrors.iter().find(|m| m.id == id);

        let mut order: Vec<MirrorConfig> = Vec::new();
        match selected_id {
            "direct" => {
                if let Some(d) = by_id("direct") {
                    order.push(d.clone());
                }
            }
            "auto" => {
                let mut community: Vec<MirrorConfig> = mirrors
                    .iter()
                    .filter(|m| m.mirror_type != MirrorType::Official && m.enabled)
                    .cloned()
                    .collect();
                let remote = self.remote_health.read().await;
                community.sort_by_key(|m| {
                    let status_penalty = match remote.get(&m.id) {
                        Some((false, _)) => 10_000_000u64,
                        _ => 0,
                    };
                    status_penalty + m.latency_ms.unwrap_or(5000)
                });
                order.extend(community);
                if let Some(d) = by_id("direct") {
                    order.push(d.clone());
                }
            }
            specific => {
                if let Some(m) = by_id(specific) {
                    order.push(m.clone());
                }
                if let Some(d) = by_id("direct") {
                    order.push(d.clone());
                }
                let others: Vec<MirrorConfig> = mirrors
                    .iter()
                    .filter(|m| m.id != specific && m.id != "direct" && m.enabled)
                    .cloned()
                    .collect();
                order.extend(others);
            }
        }

        let mut out: Vec<(String, String, bool)> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for m in &order {
            let rewritten = mirror_rewriter::rewrite_url(url, Some(m));
            let is_direct = m.id == "direct" || rewritten == url;
            if seen.insert(rewritten.clone()) {
                out.push((m.id.clone(), rewritten, is_direct));
            }
        }
        if out.is_empty() {
            out.push(("direct".into(), url.to_string(), true));
        }
        out
    }

    /// Probes a custom mirror URL template (`{url}` placeholder) and returns measured latency.
    pub async fn test_custom_template(&self, template: &str) -> DomainResultOpt<u64> {
        let probe = mirror_rewriter::apply_template(template, mirror_rewriter::PROBE_URL);
        let Some(url) = probe else { return Ok(None) };
        let start = Instant::now();
        let res = self
            .http
            .client()
            .get(&url)
            .timeout(Duration::from_secs(8))
            .send()
            .await;
        match res {
            Ok(resp) if resp.status().is_success() || resp.status().as_u16() == 206 => {
                Ok(Some(start.elapsed().as_millis() as u64))
            }
            _ => Ok(None),
        }
    }
}

type DomainResultOpt<T> = Result<Option<T>, gs_domain::DomainError>;

#[cfg(test)]
mod tests {
    use super::*;
    use gs_domain::ProxyConfig;

    #[tokio::test]
    async fn candidate_order_direct_and_specific() {
        let http = HttpContext::new(ProxyConfig::default(), None, vec![], false);
        let svc = MirrorService::new(http);
        let url = "https://github.com/o/r/releases/download/v1/a.exe";
        let c = svc.candidate_urls(url, "direct").await;
        assert_eq!(c.len(), 1);
        assert!(c[0].2);

        let c2 = svc.candidate_urls(url, "ghfast_top").await;
        assert!(c2[0].0 == "ghfast_top");
        assert!(c2.iter().any(|(_, u, d)| *d && u == url));
    }
}
