use std::sync::Arc;

use gs_domain::utils::repo_url_parser;
use gs_domain::{
    Announcement, DomainError, DomainResult, ExternalMatchCandidate, ExternalMatchEntry, ForgeKind,
    HomeShelf, Platform, Release, RepoSummary, SearchSort, SystemPackage, TopicCategory,
    UserProfile, BACKEND_BASE_URL,
};
use reqwest::Method;
use serde_json::Value;

use crate::forgejo::{urlencoding_encode, ForgeRegistry};
use crate::http::{decode_base64_clean, HttpContext};

pub struct GitHubService {
    pub http: Arc<HttpContext>,
    pub forge: ForgeRegistry,
}

impl GitHubService {
    pub fn new(http: Arc<HttpContext>) -> Self {
        Self {
            forge: ForgeRegistry::new(http.clone()),
            http,
        }
    }

    fn backend_url(&self, path: &str) -> String {
        format!("{}{}", BACKEND_BASE_URL, path)
    }

    pub fn is_forgejo_host(&self, host: &str) -> bool {
        !matches!(ForgeKind::for_host(host), ForgeKind::GitHub)
    }

    /// Home discovery feed: official backend `/v1/feed` first (fast, pre-indexed, includes rating),
    /// transparently falling back to GitHub `/search/repositories` when disabled or unreachable.
    pub async fn home_feed(
        &self,
        platform: Option<Platform>,
        page: u32,
        limit: u32,
        sort_hint: FeedSort,
    ) -> DomainResult<(Vec<RepoSummary>, bool)> {
        if self.http.backend_enabled() {
            let mut url = format!("{}feed?limit={limit}&page={page}", self.backend_url(""));
            if let Some(p) = platform {
                url.push_str(&format!("&platform={}", p.key()));
            }
            if let Ok(val) = self.http.get_json(&url, false).await {
                if let Some(arr) = extract_items(&val) {
                    if !arr.is_empty() {
                        let mut repos: Vec<RepoSummary> =
                            arr.iter().map(RepoSummary::from_backend_json).collect();
                        sort_repos(&mut repos, sort_hint);
                        let has_more = val.get("hasMore").and_then(|b| b.as_bool()).unwrap_or(true);
                        return Ok((repos, has_more));
                    }
                }
            }
        }

        let q = match platform {
            Some(Platform::Android) => "topic:android stars:>300",
            Some(Platform::Windows) => "(topic:windows OR topic:desktop) stars:>500",
            Some(Platform::Macos) => "(topic:macos OR topic:macosx) stars:>500",
            Some(Platform::Linux) => "topic:linux stars:>500",
            _ => "stars:>1000 archived:false",
        };
        let clean_q = q.replace("(topic:windows OR topic:desktop) ", "topic:desktop ");
        let clean_mac = clean_q.replace("topic:macosx", "topic:macos");
        let sort = match sort_hint {
            FeedSort::Trending => "stars",
            FeedSort::MostPopular => "stars",
            FeedSort::RecentlyReleased => "updated",
        };
        self.search_github_direct(&clean_mac, sort, page, limit)
            .await
    }

    pub async fn topic_repos(
        &self,
        category: TopicCategory,
        page: u32,
        limit: u32,
    ) -> DomainResult<(Vec<RepoSummary>, bool)> {
        if self.http.backend_enabled() {
            let url = format!(
                "{}search?q={}&limit={}",
                self.backend_url(""),
                urlencoding_encode(category.search_keywords()),
                limit
            );
            if let Ok(val) = self.http.get_json(&url, false).await {
                if let Some(arr) = extract_items(&val) {
                    if !arr.is_empty() {
                        let mut repos: Vec<RepoSummary> =
                            arr.iter().map(RepoSummary::from_backend_json).collect();
                        repos.retain(|r| category.matches_repo(&r.topics, &r.description, &r.name));
                        if !repos.is_empty() {
                            return Ok((repos, false));
                        }
                    }
                }
            }
        }

        // Direct GitHub topic search for top matching topics
        let top_topics: Vec<&str> = category.match_topics().iter().take(2).copied().collect();
        let q = top_topics
            .iter()
            .map(|t| format!("topic:{t}"))
            .collect::<Vec<_>>()
            .join(" ");
        let (mut repos, more) = self
            .search_github_direct(
                &format!("{q} stars:>200 archived:false"),
                "stars",
                page,
                limit,
            )
            .await?;
        repos.retain(|r| category.matches_repo(&r.topics, &r.description, &r.name));
        Ok((repos, more))
    }

    /// Official pre-indexed shelves: `/v1/categories/{trending|new-releases|most-popular}/{platform}`.
    /// Fetches the curated `/v1/feed` catalog pages (high-quality rotating selections, paginated).
    /// Preserves backend curated order; falls back to GitHub direct topic search when backend is unreachable.
    pub async fn curated_feed(
        &self,
        platform: Option<Platform>,
        page: u32,
        limit: u32,
    ) -> DomainResult<Vec<RepoSummary>> {
        if self.http.backend_enabled() {
            let mut url = format!("{}feed?limit={limit}&page={page}", self.backend_url(""));
            if let Some(p) = platform.filter(|p| *p != Platform::All) {
                url.push_str(&format!("&platform={}", p.key()));
            }
            if let Ok(val) = self.http.get_json(&url, false).await {
                if let Some(arr) = extract_items(&val) {
                    let mut repos: Vec<RepoSummary> =
                        arr.iter().map(RepoSummary::from_backend_json).collect();
                    let mut seen = std::collections::HashSet::new();
                    repos.retain(|r| {
                        seen.insert(format!("{}:{}", r.host, r.full_name.to_lowercase()))
                    });
                    if !repos.is_empty() {
                        return Ok(repos);
                    }
                }
            }
        }

        let q = match platform.filter(|p| *p != Platform::All) {
            Some(Platform::Windows) => "topic:windows stars:>500 archived:false",
            Some(Platform::Macos) => "topic:macos stars:>500 archived:false",
            Some(Platform::Linux) => "topic:linux stars:>500 archived:false",
            Some(Platform::Android) => "topic:android stars:>300 archived:false",
            _ => "stars:>2000 archived:false",
        };
        let (repos, _) = self
            .search_github_direct(q, "stars", page.max(1), limit)
            .await?;
        Ok(repos)
    }

    pub async fn home_shelf(
        &self,
        shelf: HomeShelf,
        platform: Platform,
        limit: u32,
    ) -> DomainResult<Vec<RepoSummary>> {
        let plat = if platform == Platform::All {
            Platform::current()
        } else {
            platform
        };
        let plat_key = match plat {
            Platform::Windows => "windows",
            Platform::Macos => "macos",
            Platform::Linux => "linux",
            _ => "android",
        };
        if self.http.backend_enabled() {
            let url = self.backend_url(&format!("categories/{}/{}", shelf.api_key(), plat_key));
            if let Ok(val) = self.http.get_json(&url, false).await {
                if let Some(arr) = val
                    .as_array()
                    .or_else(|| val.get("items").and_then(|i| i.as_array()))
                {
                    let repos: Vec<RepoSummary> = arr
                        .iter()
                        .take(limit as usize)
                        .map(RepoSummary::from_backend_json)
                        .collect();
                    if !repos.is_empty() {
                        return Ok(repos);
                    }
                }
            }
        }
        let (repos, _) = self
            .home_feed(
                Some(platform),
                1,
                limit,
                match shelf {
                    HomeShelf::Trending => FeedSort::Trending,
                    HomeShelf::NewReleases => FeedSort::RecentlyReleased,
                    HomeShelf::MostPopular => FeedSort::MostPopular,
                },
            )
            .await?;
        Ok(repos.into_iter().take(limit as usize).collect())
    }

    /// Official topic buckets: privacy, media, productivity, networking, dev-tools.
    pub async fn topic_bucket_repos(
        &self,
        category: TopicCategory,
        platform: Platform,
        limit: u32,
    ) -> DomainResult<Vec<RepoSummary>> {
        let bucket = match category {
            TopicCategory::Privacy => "privacy",
            TopicCategory::Media => "media",
            TopicCategory::Productivity => "productivity",
            TopicCategory::Networking => "networking",
            TopicCategory::DevTools => "dev-tools",
        };
        let plat = match platform {
            Platform::Windows => "windows",
            Platform::Macos => "macos",
            Platform::Linux => "linux",
            _ => "android",
        };
        if self.http.backend_enabled() {
            let url = self.backend_url(&format!("topics/{}/{}", bucket, plat));
            if let Ok(val) = self.http.get_json(&url, false).await {
                if let Some(arr) = val
                    .as_array()
                    .or_else(|| val.get("items").and_then(|i| i.as_array()))
                {
                    let repos: Vec<RepoSummary> = arr
                        .iter()
                        .take(limit as usize)
                        .map(RepoSummary::from_backend_json)
                        .collect();
                    if !repos.is_empty() {
                        return Ok(repos);
                    }
                }
            }
        }
        let (repos, _) = self.topic_repos(category, 1, limit).await?;
        Ok(repos.into_iter().take(limit as usize).collect())
    }

    pub async fn announcements(&self) -> DomainResult<Vec<Announcement>> {
        let url = self.backend_url("announcements");
        let val = self.http.get_json(&url, false).await?;
        Ok(val
            .get("items")
            .and_then(|i| i.as_array())
            .map(|arr| arr.iter().map(Announcement::from_json).collect())
            .unwrap_or_default())
    }

    /// Official external package-to-repository matcher (`/v1/external-match`), max 25 per batch.
    pub async fn external_match(
        &self,
        platform: Platform,
        packages: &[SystemPackage],
    ) -> DomainResult<Vec<ExternalMatchEntry>> {
        let mut out = Vec::new();
        for batch in packages.chunks(25) {
            let items: Vec<serde_json::Value> = batch.iter().map(|p| serde_json::json!({
                "packageName": if p.install_location.is_empty() { p.name.clone() } else { p.install_location.chars().take(180).collect::<String>() },
                "appLabel": p.name.clone(),
            })).collect();
            let body = serde_json::json!({
                "platform": platform.key(),
                "candidates": items,
            });
            let url = self.backend_url("external-match");
            let val = self
                .http
                .send_json_with_retry(Method::POST, &url, false, Some(body), 2)
                .await?;
            if let Some(matches) = val.get("matches").and_then(|m| m.as_array()) {
                for m in matches {
                    let pkg = m
                        .get("packageName")
                        .and_then(|x| x.as_str())
                        .unwrap_or("")
                        .to_string();
                    let cands = m
                        .get("candidates")
                        .and_then(|c| c.as_array())
                        .map(|arr| {
                            arr.iter()
                                .map(|c| ExternalMatchCandidate {
                                    owner: c
                                        .get("owner")
                                        .and_then(|x| x.as_str())
                                        .unwrap_or("")
                                        .to_string(),
                                    repo: c
                                        .get("repo")
                                        .and_then(|x| x.as_str())
                                        .unwrap_or("")
                                        .to_string(),
                                    confidence: c
                                        .get("confidence")
                                        .and_then(|x| x.as_f64())
                                        .unwrap_or(0.0)
                                        as f32,
                                    source: c
                                        .get("source")
                                        .and_then(|x| x.as_str())
                                        .unwrap_or("")
                                        .to_string(),
                                    stars: c.get("stars").and_then(|x| x.as_u64()).unwrap_or(0),
                                    description: c
                                        .get("description")
                                        .and_then(|x| x.as_str())
                                        .unwrap_or("")
                                        .to_string(),
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    out.push(ExternalMatchEntry {
                        package_name: pkg,
                        candidates: cands,
                    });
                }
            }
        }
        Ok(out)
    }

    pub async fn search(
        &self,
        query: &str,
        sort: SearchSort,
        platform: Option<Platform>,
        page: u32,
        per_page: u32,
        source_host: Option<&str>,
    ) -> DomainResult<(Vec<RepoSummary>, bool, u64)> {
        let q_trimmed = query.trim();
        if let Some(host) = source_host {
            if self.is_forgejo_host(host) {
                let (r, more) = self
                    .forge
                    .client_for(host)
                    .search_repos(q_trimmed, page, per_page)
                    .await?;
                let filtered = filter_by_platform(r, platform);
                return Ok((filtered, more, per_page as u64));
            }
        }

        // Pasting a full URL or `owner/repo` resolves the exact repository immediately.
        let extra_hosts: Vec<String> = { self.http.extra_forge_hosts.read().unwrap().clone() };
        if page == 1 && (q_trimmed.contains('/') || q_trimmed.contains("://")) {
            if let Some(r) = repo_url_parser::parse(q_trimmed, &extra_hosts) {
                if let Ok(repo) = self.get_repo(&r.owner, &r.repo, &r.host).await {
                    return Ok((vec![repo], false, 1));
                }
            }
        }

        // Backend catalog search (rich platform metadata + rating), fallback to GitHub.
        if self.http.backend_enabled() {
            let sort_param = match sort {
                SearchSort::BestMatch => "best",
                SearchSort::Stars => "stars",
                SearchSort::Updated => "updated",
                SearchSort::Downloads => "downloads",
            };
            let offset = (page.saturating_sub(1)) * per_page;
            // Backend requires platform enum when supplied; omit param for cross-platform searches.
            let plat_param = match platform.filter(|p| *p != Platform::All) {
                Some(p) => p.key(),
                None => "",
            };
            let mut url = format!(
                "{}search?q={}&limit={}&offset={}&sort={}",
                self.backend_url(""),
                urlencoding_encode(q_trimmed),
                per_page.min(50),
                offset,
                sort_param
            );
            if !plat_param.is_empty() {
                url.push_str(&format!("&platform={plat_param}"));
            }
            let mut extra_headers = Vec::new();
            if let Some(tok) = self.http.github_token() {
                extra_headers.push(("X-GitHub-Token".to_string(), tok));
            }
            if let Ok(val) = self
                .http
                .get_json_headers(&url, &extra_headers, false)
                .await
            {
                let raw_items = extract_items(&val).unwrap_or_default();
                let raw_items_len = raw_items.len();
                let mut repos: Vec<RepoSummary> = raw_items
                    .iter()
                    .map(RepoSummary::from_backend_json)
                    .collect();
                if !repos.is_empty() {
                    if let Some(p) = platform {
                        repos.retain(|r| r.supports_platform(p));
                    }
                    match sort {
                        SearchSort::Stars => repos.sort_by(|a, b| b.stars.cmp(&a.stars)),
                        SearchSort::Downloads => {
                            repos.sort_by(|a, b| b.downloads.cmp(&a.downloads))
                        }
                        _ => {}
                    }
                    let has_more = val
                        .get("hasMore")
                        .and_then(|b| b.as_bool())
                        .unwrap_or(raw_items_len >= per_page.min(50) as usize);
                    let total = val
                        .get("totalCount")
                        .or_else(|| val.get("total"))
                        .and_then(|n| n.as_u64())
                        .unwrap_or_else(|| {
                            (offset as u64) + repos.len() as u64 + if has_more { 1 } else { 0 }
                        });
                    return Ok((repos, has_more, total));
                }
            }
        }

        let gh_sort = sort.github_sort().unwrap_or("stars");
        let (mut repos, more) = self
            .search_github_direct(q_trimmed, gh_sort, page, per_page)
            .await?;
        if let Some(p) = platform {
            // Don't aggressively drop repos that lack tags on direct GitHub search, only drop explicit other-OS-only names
            repos.retain(|r| r.supports_platform(p) || p == Platform::All);
        }
        let total = repos.len() as u64;
        Ok((repos, more, total))
    }

    async fn search_github_direct(
        &self,
        query: &str,
        sort: &str,
        page: u32,
        per_page: u32,
    ) -> DomainResult<(Vec<RepoSummary>, bool)> {
        let q = if query.contains("stars:") || query.contains("topic:") {
            query.to_string()
        } else {
            format!("{query} stars:>5")
        };
        let url = format!(
            "https://api.github.com/search/repositories?q={}&sort={sort}&order=desc&per_page={per_page}&page={page}",
            urlencoding_encode(&q)
        );
        let val = self.http.get_json(&url, true).await?;
        let items = val
            .get("items")
            .and_then(|i| i.as_array())
            .cloned()
            .unwrap_or_default();
        let has_more = u64::from(page * per_page)
            < val.get("total_count").and_then(|n| n.as_u64()).unwrap_or(0)
            || items.len() as u32 >= per_page;
        let repos = items
            .iter()
            .map(|v| RepoSummary::from_github_json(v, "github.com"))
            .collect();
        Ok((repos, has_more))
    }

    pub async fn get_repo(&self, owner: &str, repo: &str, host: &str) -> DomainResult<RepoSummary> {
        if self.is_forgejo_host(host) {
            return self.forge.client_for(host).get_repo(owner, repo).await;
        }

        if self.http.backend_enabled() {
            let url = self.backend_url(&format!("repo/{owner}/{repo}"));
            if let Ok(val) = self.http.get_json(&url, false).await {
                if val.get("id").is_some() || val.get("fullName").is_some() {
                    return Ok(RepoSummary::from_backend_json(&val));
                }
            }
        }

        let url = format!("https://api.github.com/repos/{owner}/{repo}");
        let val = self.http.get_json(&url, true).await?;
        Ok(RepoSummary::from_github_json(&val, "github.com"))
    }

    pub async fn releases(
        &self,
        owner: &str,
        repo: &str,
        host: &str,
        page: u32,
        per_page: u32,
    ) -> DomainResult<Vec<Release>> {
        if self.is_forgejo_host(host) {
            return self
                .forge
                .client_for(host)
                .releases(owner, repo, page, per_page)
                .await;
        }
        if self.http.backend_enabled() {
            let url = self.backend_url(&format!(
                "releases/{owner}/{repo}?per_page={per_page}&page={page}"
            ));
            if let Ok(val) = self.http.get_json(&url, false).await {
                if let Some(arr) = val.as_array() {
                    if !arr.is_empty() || page > 1 {
                        let rels: Vec<Release> = arr.iter().map(Release::from_json).collect();
                        return Ok(rels);
                    }
                }
            }
        }
        let url = format!(
            "https://api.github.com/repos/{owner}/{repo}/releases?per_page={per_page}&page={page}"
        );
        let val = self.http.get_json(&url, true).await?;
        let arr = val.as_array().cloned().unwrap_or_default();
        Ok(arr.iter().map(Release::from_json).collect())
    }

    pub async fn latest_release(
        &self,
        owner: &str,
        repo: &str,
        host: &str,
    ) -> DomainResult<Release> {
        if self.is_forgejo_host(host) {
            let rels = self
                .forge
                .client_for(host)
                .releases(owner, repo, 1, 5)
                .await?;
            return rels
                .into_iter()
                .find(|r| !r.draft)
                .ok_or(DomainError::NotFound);
        }
        let url = format!("https://api.github.com/repos/{owner}/{repo}/releases/latest");
        match self.http.get_json(&url, true).await {
            Ok(val) => Ok(Release::from_json(&val)),
            Err(DomainError::NotFound) => {
                let rels = self.releases(owner, repo, host, 1, 10).await?;
                rels.into_iter()
                    .find(|r| !r.draft && !r.prerelease)
                    .ok_or(DomainError::NotFound)
            }
            Err(e) => Err(e),
        }
    }

    pub async fn readme(
        &self,
        owner: &str,
        repo: &str,
        branch: &str,
        host: &str,
    ) -> DomainResult<String> {
        if self.is_forgejo_host(host) {
            return self
                .forge
                .client_for(host)
                .readme(owner, repo, branch)
                .await;
        }

        // 1. Direct GitHub raw Accept header (fastest, cleanest, supports token for private repos)
        let url = format!("https://api.github.com/repos/{owner}/{repo}/readme");
        if let Ok((_, _, text)) = self
            .http
            .request_text_with_retry(
                Method::GET,
                &url,
                &[("Accept".into(), "application/vnd.github.raw+json".into())],
                None,
                2,
            )
            .await
        {
            if !text.trim().is_empty() && !text.trim_start().starts_with('{') {
                return Ok(text);
            }
            if text.trim_start().starts_with('{') {
                if let Ok(val) = serde_json::from_str::<Value>(&text) {
                    if let Some(content) = val.get("content").and_then(|c| c.as_str()) {
                        if let Ok(bytes) = decode_base64_clean(content) {
                            return Ok(String::from_utf8_lossy(&bytes).to_string());
                        }
                    }
                }
            }
        }

        // 2. Backend readme proxy (base64 JSON)
        if self.http.backend_enabled() {
            let burl = self.backend_url(&format!("readme/{owner}/{repo}"));
            if let Ok(val) = self.http.get_json(&burl, false).await {
                if let Some(content) = val.get("content").and_then(|c| c.as_str()) {
                    if let Ok(bytes) = decode_base64_clean(content) {
                        return Ok(String::from_utf8_lossy(&bytes).to_string());
                    }
                }
                if let Some(raw) = val
                    .get("raw")
                    .or_else(|| val.get("markdown"))
                    .and_then(|c| c.as_str())
                {
                    return Ok(raw.to_string());
                }
            }
        }

        // 3. Raw githubusercontent direct fallback
        for name in ["README.md", "readme.md", "README.MD"] {
            let raw_url =
                format!("https://raw.githubusercontent.com/{owner}/{repo}/{branch}/{name}");
            if let Ok((_, _, text)) = self
                .http
                .request_text_with_retry(Method::GET, &raw_url, &[], None, 1)
                .await
            {
                return Ok(text);
            }
        }

        Err(DomainError::NotFound)
    }

    pub async fn user_profile(&self, login: &str, host: &str) -> DomainResult<UserProfile> {
        if self.is_forgejo_host(host) {
            return self.forge.client_for(host).user_profile(login).await;
        }
        if self.http.backend_enabled() {
            let burl = self.backend_url(&format!("user/{login}"));
            if let Ok(val) = self.http.get_json(&burl, false).await {
                let login_present = val.get("login").is_some() || val.get("loginName").is_some();
                if login_present || val.get("avatarUrl").is_some() {
                    let mut v = val.clone();
                    if v.get("login").is_none() {
                        v["login"] = Value::from(login.to_string());
                    }
                    return Ok(UserProfile::from_github_json(&v));
                }
            }
        }
        let url = format!("https://api.github.com/users/{login}");
        let val = self.http.get_json(&url, true).await?;
        Ok(UserProfile::from_github_json(&val))
    }

    pub async fn user_repos(
        &self,
        login: &str,
        host: &str,
        page: u32,
        per_page: u32,
    ) -> DomainResult<Vec<RepoSummary>> {
        if self.is_forgejo_host(host) {
            return self
                .forge
                .client_for(host)
                .user_repos(login, page, per_page)
                .await;
        }
        if self.http.backend_enabled() && page == 1 {
            let url = self.backend_url(&format!("users/{login}/repos?limit={per_page}"));
            if let Ok(val) = self.http.get_json(&url, false).await {
                let arr = val
                    .as_array()
                    .cloned()
                    .or_else(|| val.get("items").and_then(|i| i.as_array()).cloned());
                if let Some(items) = arr {
                    if !items.is_empty() {
                        let repos: Vec<RepoSummary> = items
                            .iter()
                            .map(|v| RepoSummary::from_github_json(v, "github.com"))
                            .collect();
                        return Ok(repos);
                    }
                }
            }
        }
        let url = format!(
            "https://api.github.com/users/{login}/repos?sort=stars&per_page={per_page}&page={page}"
        );
        let val = self.http.get_json(&url, true).await?;
        let arr = val.as_array().cloned().unwrap_or_default();
        Ok(arr
            .iter()
            .map(|v| RepoSummary::from_github_json(v, "github.com"))
            .collect())
    }

    pub async fn my_profile(&self) -> DomainResult<UserProfile> {
        let token = self.http.github_token().ok_or(DomainError::Unauthorized)?;
        let url = "https://api.github.com/user";
        let (status, _, text) = self
            .http
            .request_text_with_retry(
                Method::GET,
                url,
                &[
                    ("Authorization".into(), format!("token {token}")),
                    ("Accept".into(), "application/json".into()),
                ],
                None,
                2,
            )
            .await?;
        if status != reqwest::StatusCode::OK {
            return Err(gs_domain::DomainError::Unauthorized);
        }
        let val: Value =
            serde_json::from_str(&text).map_err(|e| DomainError::Parse(e.to_string()))?;
        Ok(UserProfile::from_github_json(&val))
    }

    pub async fn starred_repos(&self, page: u32, per_page: u32) -> DomainResult<Vec<RepoSummary>> {
        let token = self.http.github_token().ok_or(DomainError::Unauthorized)?;
        let url = format!("https://api.github.com/user/starred?per_page={per_page}&page={page}&sort=created&direction=desc");
        let (status, _, text) = self
            .http
            .request_text_with_retry(
                Method::GET,
                &url,
                &[
                    ("Authorization".into(), format!("token {token}")),
                    ("Accept".into(), "application/json".into()),
                ],
                None,
                2,
            )
            .await?;
        if !status.is_success() {
            return Err(gs_domain::DomainError::Unauthorized);
        }
        let val: Value =
            serde_json::from_str(&text).map_err(|e| DomainError::Parse(e.to_string()))?;
        Ok(val
            .as_array()
            .map(|arr| {
                arr.iter()
                    .map(|v| RepoSummary::from_github_json(v, "github.com"))
                    .collect()
            })
            .unwrap_or_default())
    }

    pub async fn set_star(&self, owner: &str, repo: &str, star: bool) -> DomainResult<()> {
        let token = self.http.github_token().ok_or(DomainError::Unauthorized)?;
        let url = format!("https://api.github.com/user/starred/{owner}/{repo}");
        let method = if star { Method::PUT } else { Method::DELETE };
        let resp = self
            .http
            .request(method, &url, false)
            .header("Authorization", format!("token {token}"))
            .header("Accept", "application/json")
            .header("Content-Length", "0")
            .send()
            .await
            .map_err(|e| DomainError::Network(e.to_string()))?;
        if resp.status().is_success() {
            Ok(())
        } else {
            Err(gs_domain::DomainError::Api {
                code: format!("http_{}", resp.status().as_u16()),
                message: None,
            })
        }
    }

    pub async fn license_text(
        &self,
        owner: &str,
        repo: &str,
        branch: &str,
        host: &str,
    ) -> DomainResult<String> {
        if self.is_forgejo_host(host) {
            let client = self.forge.client_for(host);
            for name in ["LICENSE", "LICENSE.md", "LICENSE.txt", "COPYING"] {
                let url = client.api_url(&format!(
                    "/repos/{owner}/{repo}/contents/{name}?ref={branch}"
                ));
                if let Ok(val) = self.http.get_json(&url, true).await {
                    if let Some(content) = val.get("content").and_then(|c| c.as_str()) {
                        if let Ok(bytes) = decode_base64_clean(content) {
                            return Ok(String::from_utf8_lossy(&bytes).to_string());
                        }
                    }
                }
            }
            return Err(DomainError::NotFound);
        }
        let url = format!("https://api.github.com/repos/{owner}/{repo}/license");
        match self.http.get_json(&url, true).await {
            Ok(val) => {
                if let Some(content) = val.get("content").and_then(|c| c.as_str()) {
                    let bytes = decode_base64_clean(content)?;
                    return Ok(String::from_utf8_lossy(&bytes).to_string());
                }
                Err(DomainError::NotFound)
            }
            Err(e) => Err(e),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedSort {
    Trending,
    MostPopular,
    RecentlyReleased,
}

fn filter_by_platform(repos: Vec<RepoSummary>, platform: Option<Platform>) -> Vec<RepoSummary> {
    match platform {
        None | Some(Platform::All) => repos,
        Some(p) => repos
            .into_iter()
            .filter(|r| r.supports_platform(p))
            .collect(),
    }
}

fn sort_repos(repos: &mut [RepoSummary], sort: FeedSort) {
    match sort {
        FeedSort::Trending => repos.sort_by(|a, b| {
            b.trending_score
                .partial_cmp(&a.trending_score)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(b.daily_stars.cmp(&a.daily_stars))
        }),
        FeedSort::MostPopular => repos.sort_by(|a, b| b.stars.cmp(&a.stars)),
        FeedSort::RecentlyReleased => {
            repos.sort_by(|a, b| b.latest_release_date.cmp(&a.latest_release_date))
        }
    }
}

fn extract_items(val: &Value) -> Option<Vec<Value>> {
    if let Some(arr) = val.as_array() {
        return Some(arr.clone());
    }
    val.get("items").and_then(|i| i.as_array()).cloned()
}

/// Resolves relative README asset URLs and rewrites GitHub `/blob/` links to raw content
/// (mirrors upstream `DetailsRepositoryImpl` behaviour).
pub fn resolve_readme_url(src: &str, owner: &str, repo: &str, branch: &str, host: &str) -> String {
    let s = src.trim();
    if s.is_empty()
        || s.starts_with("data:")
        || s.starts_with("http://")
        || s.starts_with("https://")
    {
        if s.starts_with("https://github.com/") && s.contains("/blob/") {
            return s
                .replacen(
                    "https://github.com/",
                    "https://raw.githubusercontent.com/",
                    1,
                )
                .replacen("/blob/", "/", 1);
        }
        return s.to_string();
    }
    if s.starts_with("#") {
        return String::new();
    }
    let clean = s.trim_start_matches("./").trim_start_matches('/');
    if matches!(ForgeKind::for_host(host), ForgeKind::GitHub) {
        format!("https://raw.githubusercontent.com/{owner}/{repo}/{branch}/{clean}")
    } else {
        format!("https://{host}/{owner}/{repo}/raw/branch/{branch}/{clean}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readme_url_resolution() {
        assert_eq!(
            resolve_readme_url("assets/logo.png", "o", "r", "main", "github.com"),
            "https://raw.githubusercontent.com/o/r/main/assets/logo.png"
        );
        assert_eq!(
            resolve_readme_url(
                "https://github.com/o/r/blob/main/banner.png",
                "o",
                "r",
                "main",
                "github.com"
            ),
            "https://raw.githubusercontent.com/o/r/main/banner.png"
        );
        assert_eq!(
            resolve_readme_url("/media/x.png", "o", "r", "dev", "codeberg.org"),
            "https://codeberg.org/o/r/raw/branch/dev/media/x.png"
        );
    }

    #[test]
    fn backend_summary_parsing() {
        let sample = serde_json::json!({
            "id": 15634981,
            "name": "godot",
            "fullName": "godotengine/godot",
            "owner": {"login": "godotengine", "avatarUrl": "https://avatars.githubusercontent.com/u/6318500?v=4"},
            "description": "Game engine",
            "stargazersCount": 122934,
            "hasInstallersAndroid": true,
            "hasInstallersWindows": false,
            "platformReleases": {"android": {"tag": "4.8-stable"}},
            "rating": {"average": 4.7, "count": 42}
        });
        let r = RepoSummary::from_backend_json(&sample);
        assert_eq!(r.full_name, "godotengine/godot");
        assert_eq!(r.stars, 122934);
        assert_eq!(r.rating_avg, Some(4.7));
        assert_eq!(r.rating_count, 42);
        assert!(r.supports_platform(Platform::Android));

        let gh = serde_json::json!({
            "id": 99, "name": "demo", "full_name": "alice/demo",
            "owner": {"login": "alice", "avatar_url": "https://x/avatar.png"},
            "stargazers_count": 12, "forks_count": 3, "license": {"spdx_id": "MIT"}
        });
        let g = RepoSummary::from_github_json(&gh, "codeberg.org");
        assert!(g.id < 0);
        assert_eq!(g.host, "codeberg.org");
        assert_eq!(g.stars, 12);
        assert_eq!(g.license.as_deref(), Some("MIT"));
    }
}
