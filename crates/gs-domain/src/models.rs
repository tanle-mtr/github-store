use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::utils::repo_id_codec::RepoIdCodec;

pub const DEFAULT_GITHUB_CLIENT_ID: &str = "Ov23linTY28VFpFjFiI9";
pub const BACKEND_ORIGIN: &str = "https://api.github-store.org";
pub const BACKEND_BASE_URL: &str = "https://api.github-store.org/v1/";
pub const WEB_ORIGIN: &str = "https://github-store.org";
pub const USER_AGENT: &str = "GitHubStore-Rust/1.0 (github-store rust rewrite)";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ForgeKind {
    GitHub,
    Codeberg,
    Forgejo,
    Gitea,
}

impl ForgeKind {
    pub fn for_host(host: &str) -> Self {
        let h = host.to_lowercase();
        if h == "github.com" || h == "www.github.com" || h == "api.github.com" {
            Self::GitHub
        } else if h == "codeberg.org" || h == "www.codeberg.org" {
            Self::Codeberg
        } else if h == "gitea.com" {
            Self::Gitea
        } else {
            Self::Forgejo
        }
    }

    pub fn default_host(&self) -> &'static str {
        match self {
            Self::GitHub => "github.com",
            Self::Codeberg => "codeberg.org",
            Self::Forgejo => "forgejo.org",
            Self::Gitea => "gitea.com",
        }
    }
}

impl fmt::Display for ForgeKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            Self::GitHub => "github",
            Self::Codeberg => "codeberg",
            Self::Forgejo => "forgejo",
            Self::Gitea => "gitea",
        };
        f.write_str(s)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Platform {
    Android,
    Ios,
    Windows,
    Macos,
    Linux,
    All,
}

impl Platform {
    pub const DESKTOP_AND_MOBILE: [Platform; 4] = [
        Platform::Windows,
        Platform::Macos,
        Platform::Linux,
        Platform::Android,
    ];

    pub fn key(&self) -> &'static str {
        match self {
            Self::Android => "android",
            Self::Ios => "ios",
            Self::Windows => "windows",
            Self::Macos => "macos",
            Self::Linux => "linux",
            Self::All => "all",
        }
    }

    pub fn from_key(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "android" => Some(Self::Android),
            "ios" => Some(Self::Ios),
            "windows" | "win" => Some(Self::Windows),
            "macos" | "mac" | "osx" => Some(Self::Macos),
            "linux" => Some(Self::Linux),
            "all" => Some(Self::All),
            _ => None,
        }
    }

    pub fn current() -> Self {
        if cfg!(target_os = "windows") {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::Macos
        } else if cfg!(target_os = "android") {
            Self::Android
        } else if cfg!(target_os = "ios") {
            Self::Ios
        } else {
            Self::Linux
        }
    }

    /// Whether this platform's package format can be installed/run locally.
    pub fn can_install_here(&self) -> bool {
        if cfg!(target_os = "android") {
            matches!(self, Self::Android)
        } else {
            *self == Platform::current()
        }
    }

    pub fn default_extension_priority(&self) -> Vec<&'static str> {
        match self {
            Self::Windows => vec![".msi", ".exe", ".msix", ".appx", ".zip", ".7z"],
            Self::Macos => vec![".dmg", ".pkg", ".zip", ".tar.gz"],
            Self::Linux => vec![
                ".appimage",
                ".deb",
                ".rpm",
                ".flatpakref",
                ".snap",
                ".pkg.tar.zst",
                ".tar.gz",
                ".tgz",
                ".tar.xz",
                ".zip",
            ],
            Self::Android => vec![".apk"],
            Self::Ios => vec![".ipa"],
            Self::All => vec![".exe", ".msi", ".dmg", ".appimage", ".deb", ".apk"],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Arch {
    X86_64,
    Aarch64,
    X86,
    Arm,
    Unknown,
}

impl Arch {
    pub fn current() -> Self {
        match std::env::consts::ARCH {
            "x86_64" => Self::X86_64,
            "aarch64" => Self::Aarch64,
            "x86" => Self::X86,
            "arm" => Self::Arm,
            _ => Self::Unknown,
        }
    }

    pub fn key(&self) -> &'static str {
        match self {
            Self::X86_64 => "x86_64",
            Self::Aarch64 => "aarch64",
            Self::X86 => "x86",
            Self::Arm => "arm",
            Self::Unknown => "unknown",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rating {
    pub average: Option<f32>,
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RepoSummary {
    pub id: i64,
    pub raw_id: i64,
    pub host: String,
    pub forge: ForgeKind,
    pub name: String,
    pub owner: String,
    pub full_name: String,
    pub description: String,
    pub html_url: String,
    pub avatar_url: String,
    pub default_branch: String,
    pub stars: u64,
    pub forks: u64,
    pub open_issues: u64,
    pub language: Option<String>,
    pub license: Option<String>,
    pub topics: Vec<String>,
    pub downloads: u64,
    pub daily_stars: u64,
    pub trending_score: f64,
    pub popularity_score: f64,
    pub updated_at: Option<String>,
    pub latest_release_tag: Option<String>,
    pub latest_release_date: Option<String>,
    pub has_installers: Vec<Platform>,
    pub platform_tags: BTreeMap<String, String>,
    pub rating_avg: Option<f32>,
    pub rating_count: u32,
    #[serde(default)]
    pub is_favourite: bool,
    #[serde(default)]
    pub is_installed: bool,
}

fn v_str(v: &Value, keys: &[&str]) -> Option<String> {
    for k in keys {
        if let Some(s) = v.get(k).and_then(|x| x.as_str()) {
            if !s.is_empty() {
                return Some(s.to_string());
            }
        }
    }
    None
}

fn v_u64(v: &Value, keys: &[&str]) -> u64 {
    for k in keys {
        if let Some(n) = v.get(k).and_then(|x| x.as_u64()) {
            return n;
        }
    }
    0
}

fn v_f64(v: &Value, keys: &[&str]) -> f64 {
    for k in keys {
        if let Some(n) = v.get(k).and_then(|x| x.as_f64()) {
            return n;
        }
    }
    0.0
}

impl RepoSummary {
    pub fn from_backend_json(v: &Value) -> Self {
        Self::from_json_common(v, None)
    }

    pub fn from_github_json(v: &Value, host: &str) -> Self {
        Self::from_json_common(v, Some(host))
    }

    fn from_json_common(v: &Value, explicit_host: Option<&str>) -> Self {
        let html_url = v_str(v, &["htmlUrl", "html_url"]).unwrap_or_default();
        let parsed_host = if let Some(h) = explicit_host {
            Some(h.to_string())
        } else if let Some(h) = v.get("source_host").and_then(|x| x.as_str()) {
            if h.is_empty() || h == "github" {
                None
            } else {
                Some(h.to_string())
            }
        } else {
            url::Url::parse(&html_url)
                .ok()
                .and_then(|u| u.host_str().map(|s| s.to_string()))
        };
        let host = parsed_host
            .unwrap_or_else(|| "github.com".to_string())
            .to_lowercase();
        let forge = ForgeKind::for_host(&host);
        let raw_id = v.get("id").and_then(|x| x.as_i64()).unwrap_or(0);
        let id = if host == "github.com" {
            raw_id
        } else {
            RepoIdCodec::encode(Some(&host), raw_id)
        };

        let owner = match v.get("owner") {
            Some(Value::String(s)) => s.clone(),
            Some(obj) => v_str(obj, &["login", "username"]).unwrap_or_default(),
            None => v_str(v, &["owner_login"]).unwrap_or_default(),
        };
        let name = v_str(v, &["name"]).unwrap_or_default();
        let full_name =
            v_str(v, &["fullName", "full_name"]).unwrap_or_else(|| format!("{}/{}", owner, name));

        let avatar_url = v_str(v, &["avatarUrl", "avatar_url"])
            .or_else(|| {
                v.get("owner")
                    .and_then(|o| v_str(o, &["avatarUrl", "avatar_url"]))
            })
            .unwrap_or_else(|| {
                format!(
                    "https://github.com/{}.png?size=96",
                    if owner.is_empty() {
                        "octocat"
                    } else {
                        owner.as_str()
                    }
                )
            });

        let license = v
            .get("license")
            .and_then(|l| {
                if let Some(s) = l.as_str() {
                    Some(s.to_string())
                } else {
                    v_str(l, &["spdxId", "spdx_id", "name"])
                }
            })
            .or_else(|| v_str(v, &["licenseSpdxId"]));

        let mut topics = Vec::new();
        if let Some(arr) = v.get("topics").and_then(|t| t.as_array()) {
            for t in arr {
                if let Some(s) = t.as_str() {
                    topics.push(s.to_string());
                } else if let Some(name) = v_str(t, &["name"]) {
                    topics.push(name);
                }
            }
        }

        let mut has_installers = Vec::new();
        for (key, plat) in [
            ("hasInstallersAndroid", Platform::Android),
            ("hasInstallersWindows", Platform::Windows),
            ("hasInstallersMacos", Platform::Macos),
            ("hasInstallersLinux", Platform::Linux),
        ] {
            if v.get(key).and_then(|b| b.as_bool()).unwrap_or(false) {
                has_installers.push(plat);
            }
        }

        let mut platform_tags = BTreeMap::new();
        if let Some(obj) = v.get("platformReleases").and_then(|p| p.as_object()) {
            for (k, val) in obj {
                if let Some(tag) = v_str(val, &["tag", "tag_name"]) {
                    platform_tags.insert(k.clone(), tag);
                }
            }
        }

        let rating = v.get("rating").filter(|r| !r.is_null());
        let rating_avg = rating
            .and_then(|r| r.get("average").and_then(|a| a.as_f64()))
            .map(|x| x as f32);
        let rating_count = rating.map(|r| v_u64(r, &["count"]) as u32).unwrap_or(0);

        Self {
            id,
            raw_id,
            host: host.clone(),
            forge,
            name: name.clone(),
            owner: owner.clone(),
            full_name,
            description: v_str(v, &["description"]).unwrap_or_default(),
            html_url: if html_url.is_empty() {
                format!("https://{}/{}/{}", host, owner, name)
            } else {
                html_url
            },
            avatar_url,
            default_branch: v_str(v, &["defaultBranch", "default_branch"])
                .unwrap_or_else(|| "main".into()),
            stars: v_u64(v, &["stargazersCount", "stargazers_count", "stars_count"]),
            forks: v_u64(v, &["forksCount", "forks_count"]),
            open_issues: v_u64(v, &["openIssuesCount", "open_issues_count"]),
            language: v_str(v, &["language"]),
            license,
            topics,
            downloads: v_u64(v, &["downloadCount", "download_count"]),
            daily_stars: v_u64(v, &["dailyStars", "daily_stars"]),
            trending_score: v_f64(v, &["trendingScore", "trending_score"]),
            popularity_score: v_f64(v, &["popularityScore", "popularity_score"]),
            updated_at: v_str(v, &["updatedAt", "updated_at"]),
            latest_release_tag: v_str(v, &["latestReleaseTag", "latest_release_tag"]),
            latest_release_date: v_str(v, &["latestReleaseDate", "latest_release_date"]),
            has_installers,
            platform_tags,
            rating_avg,
            rating_count,
            is_favourite: false,
            is_installed: false,
        }
    }

    pub fn repo_url(&self) -> String {
        if self.host == "github.com" {
            format!("https://github.com/{}/{}", self.owner, self.name)
        } else {
            format!("https://{}/{}/{}", self.host, self.owner, self.name)
        }
    }

    pub fn key(&self) -> String {
        format!("{}:{}/{}", self.host, self.owner, self.name)
    }

    pub fn supports_platform(&self, p: Platform) -> bool {
        if p == Platform::All {
            return true;
        }
        if self.platform_tags.contains_key(p.key()) {
            return true;
        }
        if self.has_installers.contains(&p) {
            return true;
        }
        self.topics
            .iter()
            .any(|t| t.to_lowercase().contains(p.key()))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReleaseAsset {
    pub id: i64,
    pub name: String,
    pub label: Option<String>,
    pub size: u64,
    pub download_count: u64,
    pub browser_download_url: String,
    pub content_type: String,
    pub digest: Option<String>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

impl ReleaseAsset {
    pub fn from_json(v: &Value) -> Self {
        let name = v_str(v, &["name"]).unwrap_or_default();
        Self {
            id: v.get("id").and_then(|x| x.as_i64()).unwrap_or_else(|| {
                // Deterministic fallback for forges that use string uuids for asset ids
                use std::hash::{Hash, Hasher};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                v_str(v, &["uuid"])
                    .unwrap_or_else(|| name.clone())
                    .hash(&mut h);
                (h.finish() & 0x7FFF_FFFF_FFFF_FFFF) as i64
            }),
            name,
            label: v_str(v, &["label"]),
            size: v_u64(v, &["size"]),
            download_count: v_u64(v, &["download_count", "downloadCount"]),
            browser_download_url: v_str(v, &["browser_download_url", "download_url"])
                .unwrap_or_default(),
            content_type: v_str(v, &["content_type"]).unwrap_or_default(),
            digest: v_str(v, &["digest"]).map(|d| {
                let d = d.trim().to_lowercase();
                d.strip_prefix("sha256:").unwrap_or(&d).to_string()
            }),
            created_at: v_str(v, &["created_at", "createdAt"]),
            updated_at: v_str(v, &["updated_at", "updatedAt"]),
        }
    }

    pub fn expected_sha256(&self) -> Option<String> {
        self.digest.as_ref().and_then(|d| {
            let clean = d.trim().trim_start_matches("sha256:").to_lowercase();
            if clean.len() == 64 && clean.chars().all(|c| c.is_ascii_hexdigit()) {
                Some(clean)
            } else {
                None
            }
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Release {
    pub id: i64,
    pub tag_name: String,
    pub name: String,
    pub body: String,
    pub html_url: String,
    pub draft: bool,
    pub prerelease: bool,
    pub created_at: String,
    pub published_at: String,
    pub assets: Vec<ReleaseAsset>,
    pub author_login: Option<String>,
    pub author_avatar: Option<String>,
}

impl Release {
    pub fn from_json(v: &Value) -> Self {
        let tag_name = v_str(v, &["tag_name", "tagName"]).unwrap_or_default();
        let assets = v
            .get("assets")
            .and_then(|a| a.as_array())
            .map(|arr| arr.iter().map(ReleaseAsset::from_json).collect())
            .unwrap_or_default();
        let created_at = v_str(v, &["created_at", "createdAt"]).unwrap_or_default();
        Self {
            id: v.get("id").and_then(|x| x.as_i64()).unwrap_or(0),
            name: v_str(v, &["name"]).unwrap_or_else(|| tag_name.clone()),
            tag_name,
            body: v_str(v, &["body"]).unwrap_or_default(),
            html_url: v_str(v, &["html_url", "htmlUrl"]).unwrap_or_default(),
            draft: v.get("draft").and_then(|b| b.as_bool()).unwrap_or(false),
            prerelease: v
                .get("prerelease")
                .and_then(|b| b.as_bool())
                .unwrap_or(false),
            published_at: v_str(v, &["published_at", "publishedAt"])
                .unwrap_or_else(|| created_at.clone()),
            created_at,
            assets,
            author_login: v.get("author").and_then(|a| v_str(a, &["login"])),
            author_avatar: v
                .get("author")
                .and_then(|a| v_str(a, &["avatar_url", "avatarUrl"])),
        }
    }

    pub fn total_downloads(&self) -> u64 {
        self.assets.iter().map(|a| a.download_count).sum()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DownloadState {
    Queued,
    Running,
    Paused,
    Verifying,
    Completed,
    Failed,
    Cancelled,
    Installing,
}

impl DownloadState {
    pub fn key(&self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Paused => "paused",
            Self::Verifying => "verifying",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::Installing => "installing",
        }
    }

    pub fn is_active(&self) -> bool {
        matches!(
            self,
            Self::Queued | Self::Running | Self::Verifying | Self::Installing
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadTaskInfo {
    pub id: String,
    pub repo_id: i64,
    pub host: String,
    pub owner: String,
    pub repo: String,
    pub full_name: String,
    pub asset_id: i64,
    pub asset_name: String,
    pub asset_url: String,
    pub asset_size: u64,
    pub downloaded_bytes: u64,
    pub status: DownloadState,
    pub speed_bps: f64,
    pub file_path: String,
    pub expected_sha256: Option<String>,
    pub install_on_complete: bool,
    pub silent_install: bool,
    pub created_at: String,
    pub updated_at: String,
    pub error: Option<String>,
    pub mirror_used: String,
}

impl DownloadTaskInfo {
    pub fn progress(&self) -> f32 {
        if self.asset_size == 0 {
            return if self.status == DownloadState::Completed {
                1.0
            } else {
                0.0
            };
        }
        ((self.downloaded_bytes as f64 / self.asset_size as f64).clamp(0.0, 1.0)) as f32
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum InstallKind {
    InstallerExe,
    InstallerMsi,
    Portable,
    AppImage,
    Deb,
    Rpm,
    Dmg,
    Pkg,
    MacApp,
    Apk,
    External,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledApp {
    pub id: String,
    pub repo_id: i64,
    pub host: String,
    pub forge: ForgeKind,
    pub owner: String,
    pub repo: String,
    pub full_name: String,
    pub app_name: String,
    pub package_name: String,
    pub installed_version: String,
    pub installed_tag: Option<String>,
    pub installed_asset_name: Option<String>,
    pub installed_asset_id: Option<i64>,
    pub installed_asset_digest: Option<String>,
    pub installed_asset_size: Option<u64>,
    pub installed_published_at: Option<String>,
    pub asset_filter_regex: Option<String>,
    pub pinned_variant: Option<String>,
    pub preferred_tokens: Option<String>,
    pub preferred_glob: Option<String>,
    pub install_path: String,
    pub executable_path: Option<String>,
    pub uninstall_command: Option<String>,
    pub install_kind: InstallKind,
    pub installed_at: String,
    pub latest_version: Option<String>,
    pub latest_tag: Option<String>,
    pub latest_published_at: Option<String>,
    pub latest_release_id: Option<i64>,
    pub latest_asset_id: Option<i64>,
    pub latest_asset_name: Option<String>,
    pub latest_asset_url: Option<String>,
    pub latest_asset_digest: Option<String>,
    pub latest_asset_size: Option<u64>,
    pub pending_install: bool,
    pub auto_update: bool,
    pub update_available: bool,
    pub skipped_tag: Option<String>,
}

impl InstalledApp {
    pub fn repo_key(&self) -> String {
        format!("{}:{}/{}", self.host, self.owner, self.repo)
    }
}

/// System package found by scanning local OS installation registries / app directories.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemPackage {
    pub name: String,
    pub version: String,
    pub publisher: String,
    pub install_location: String,
    pub uninstall_string: String,
    pub display_icon: String,
    pub estimated_match: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MirrorType {
    Official,
    Community,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TrafficKind {
    ReleaseAsset,
    RawFile,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MirrorConfig {
    pub id: String,
    pub name: String,
    pub url_template: Option<String>,
    pub mirror_type: MirrorType,
    pub latency_ms: Option<u64>,
    pub enabled: bool,
    pub traffic_kinds: Vec<TrafficKind>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProxyConfig {
    pub enabled: bool,
    pub url: String,
}

impl Default for ProxyConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            url: String::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeMode {
    Light,
    Dark,
    Amoled,
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    ZhCn,
    En,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Personality {
    Classic,
    Vibrant,
    Minimal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Tweaks {
    pub theme_mode: ThemeMode,
    pub accent_color: String,
    pub personality: Personality,
    pub language: Language,
    pub download_dir: String,
    pub concurrent_downloads: u32,
    pub connections_per_download: u32,
    pub mirror_id: String,
    pub custom_mirrors: Vec<MirrorConfig>,
    pub proxy: ProxyConfig,
    pub silent_install: bool,
    pub verify_sha256: bool,
    pub auto_install_after_download: bool,
    pub github_client_id: String,
    pub backend_enabled: bool,
    pub auto_check_updates_on_start: bool,
    pub show_archives: bool,
    pub reduce_animations: bool,
    pub preferred_forge_hosts: Vec<String>,
    pub libre_translate_url: String,
    pub auto_translate_details: bool,
    pub mymemory_email: String,
    pub auto_check_app_update: bool,
    pub skipped_versions: Vec<String>,
    // Privacy & AI-assisted discovery (inspired by xiaogit, all local-first)
    pub privacy_personalization: bool,
    pub privacy_record_activity: bool,
    pub privacy_auto_ai: bool,
    pub ai_base_url: String,
    pub ai_model: String,
    pub ai_daily_budget: u32,
    pub ai_auto_interval: u32,
}

impl Default for Tweaks {
    fn default() -> Self {
        Self {
            theme_mode: ThemeMode::Dark,
            accent_color: "#6750A4".to_string(),
            personality: Personality::Classic,
            language: Language::ZhCn,
            download_dir: default_download_dir(),
            concurrent_downloads: 3,
            connections_per_download: 8,
            mirror_id: "auto".to_string(),
            custom_mirrors: Vec::new(),
            proxy: ProxyConfig::default(),
            silent_install: false,
            verify_sha256: true,
            auto_install_after_download: false,
            github_client_id: DEFAULT_GITHUB_CLIENT_ID.to_string(),
            backend_enabled: true,
            auto_check_updates_on_start: true,
            show_archives: !cfg!(target_os = "android"),
            reduce_animations: false,
            preferred_forge_hosts: vec!["codeberg.org".to_string(), "gitea.com".to_string()],
            libre_translate_url: String::new(),
            auto_translate_details: true,
            mymemory_email: String::new(),
            auto_check_app_update: true,
            skipped_versions: Vec::new(),
            privacy_personalization: true,
            privacy_record_activity: true,
            privacy_auto_ai: false,
            ai_base_url: "https://api.deepseek.com".to_string(),
            ai_model: "deepseek-flash".to_string(),
            ai_daily_budget: 100_000,
            ai_auto_interval: 20,
        }
    }
}

pub fn default_download_dir() -> String {
    let base = dirs_desktop_fallback();
    let dir = base.join("GitHubStore").join("Downloads");
    let _ = std::fs::create_dir_all(&dir);
    dir.to_string_lossy().to_string()
}

fn dirs_desktop_fallback() -> std::path::PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Ok(p) = std::env::var("USERPROFILE") {
            return std::path::PathBuf::from(p).join("Downloads");
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        if let Ok(h) = std::env::var("HOME") {
            return std::path::PathBuf::from(h).join("Downloads");
        }
    }
    std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HostToken {
    pub host: String,
    pub token: String,
    pub display_name: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserProfile {
    pub login: String,
    pub id: i64,
    pub name: Option<String>,
    pub avatar_url: String,
    pub bio: Option<String>,
    pub followers: u64,
    pub following: u64,
    pub public_repos: u64,
    pub html_url: String,
    pub company: Option<String>,
    pub location: Option<String>,
    pub blog: Option<String>,
    pub created_at: Option<String>,
}

impl UserProfile {
    pub fn from_github_json(v: &Value) -> Self {
        Self {
            login: v_str(v, &["login"]).unwrap_or_default(),
            id: v.get("id").and_then(|x| x.as_i64()).unwrap_or(0),
            name: v_str(v, &["name"]),
            avatar_url: v_str(v, &["avatar_url", "avatarUrl"]).unwrap_or_default(),
            bio: v_str(v, &["bio"]),
            followers: v_u64(v, &["followers"]),
            following: v_u64(v, &["following"]),
            public_repos: v_u64(v, &["public_repos", "publicRepos"]),
            html_url: v_str(v, &["html_url", "htmlUrl"]).unwrap_or_default(),
            company: v_str(v, &["company"]),
            location: v_str(v, &["location"]),
            blog: v_str(v, &["blog"]),
            created_at: v_str(v, &["created_at", "createdAt"]),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceFlowStart {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
    pub interval: u64,
    #[serde(default)]
    pub via_backend: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReviewAuthor {
    pub id: i64,
    pub login: String,
    pub avatar_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReviewReply {
    pub author: Option<ReviewAuthor>,
    pub text: String,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Review {
    pub id: String,
    pub rating: u32,
    pub text: Option<String>,
    pub version: Option<String>,
    pub platform: Option<String>,
    pub app_label: Option<String>,
    pub author: Option<ReviewAuthor>,
    pub created_at: String,
    pub updated_at: String,
    pub edited: bool,
    pub score: i64,
    pub hidden: bool,
    pub reply: Option<ReviewReply>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReviewSummary {
    pub average: Option<f32>,
    pub count: u32,
    pub histogram: BTreeMap<String, u32>,
}

impl Default for ReviewSummary {
    fn default() -> Self {
        let mut h = BTreeMap::new();
        for i in 1..=5 {
            h.insert(i.to_string(), 0);
        }
        Self {
            average: None,
            count: 0,
            histogram: h,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReviewsPage {
    pub summary: ReviewSummary,
    pub reviews: Vec<Review>,
    pub page: u32,
    pub has_more: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MyReviewState {
    pub review: Option<Review>,
    pub votes: BTreeMap<String, i32>,
    pub can_review: bool,
    pub cannot_review_reason: Option<String>,
    pub can_reply: bool,
    pub is_moderator: bool,
}

impl Review {
    pub fn from_json(v: &Value) -> Self {
        let author = v.get("author").map(|a| ReviewAuthor {
            id: a.get("id").and_then(|x| x.as_i64()).unwrap_or(0),
            login: v_str(a, &["login"]).unwrap_or_default(),
            avatar_url: v_str(a, &["avatarUrl", "avatar_url"]).unwrap_or_default(),
        });
        let reply = v.get("reply").filter(|r| !r.is_null()).map(|r| {
            let ra = r
                .get("author")
                .filter(|a| !a.is_null())
                .map(|a| ReviewAuthor {
                    id: a.get("id").and_then(|x| x.as_i64()).unwrap_or(0),
                    login: v_str(a, &["login"]).unwrap_or_default(),
                    avatar_url: v_str(a, &["avatarUrl", "avatar_url"]).unwrap_or_default(),
                });
            ReviewReply {
                author: ra,
                text: v_str(r, &["text"]).unwrap_or_default(),
                created_at: v_str(r, &["createdAt", "created_at"]),
                updated_at: v_str(r, &["updatedAt", "updated_at"]),
            }
        });
        Self {
            id: v_str(v, &["id"]).unwrap_or_default(),
            rating: v_u64(v, &["rating"]) as u32,
            text: v_str(v, &["text"]),
            version: v_str(v, &["version"]),
            platform: v_str(v, &["platform"]),
            app_label: v_str(v, &["appLabel", "app_label"]),
            author,
            created_at: v_str(v, &["createdAt", "created_at"]).unwrap_or_default(),
            updated_at: v_str(v, &["updatedAt", "updated_at"]).unwrap_or_default(),
            edited: v.get("edited").and_then(|b| b.as_bool()).unwrap_or(false),
            score: v.get("score").and_then(|x| x.as_i64()).unwrap_or(0),
            hidden: v.get("hidden").and_then(|b| b.as_bool()).unwrap_or(false),
            reply,
        }
    }
}

pub fn parse_review_summary(v: &Value) -> ReviewSummary {
    let mut s = ReviewSummary::default();
    s.average = v.get("average").and_then(|x| x.as_f64()).map(|x| x as f32);
    s.count = v_u64(v, &["count"]) as u32;
    if let Some(h) = v.get("histogram").and_then(|h| h.as_object()) {
        for (k, val) in h {
            s.histogram
                .insert(k.clone(), val.as_u64().unwrap_or(0) as u32);
        }
    }
    s
}

pub fn parse_my_review_state(v: &Value) -> MyReviewState {
    let review = v
        .get("review")
        .filter(|r| !r.is_null())
        .map(Review::from_json);
    let mut votes = BTreeMap::new();
    if let Some(obj) = v.get("votes").and_then(|x| x.as_object()) {
        for (k, val) in obj {
            votes.insert(k.clone(), val.as_i64().unwrap_or(0) as i32);
        }
    }
    MyReviewState {
        review,
        votes,
        can_review: v
            .get("canReview")
            .and_then(|b| b.as_bool())
            .unwrap_or(false),
        cannot_review_reason: v_str(v, &["cannotReviewReason"]),
        can_reply: v.get("canReply").and_then(|b| b.as_bool()).unwrap_or(false),
        is_moderator: v
            .get("isModerator")
            .and_then(|b| b.as_bool())
            .unwrap_or(false),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchSort {
    BestMatch,
    Stars,
    Updated,
    Downloads,
}

impl SearchSort {
    pub fn github_sort(&self) -> Option<&'static str> {
        match self {
            Self::BestMatch => None,
            Self::Stars => Some("stars"),
            Self::Updated => Some("updated"),
            Self::Downloads => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HomeShelf {
    Trending,
    NewReleases,
    MostPopular,
}

impl HomeShelf {
    pub fn api_key(&self) -> &'static str {
        match self {
            Self::Trending => "trending",
            Self::NewReleases => "new-releases",
            Self::MostPopular => "most-popular",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Announcement {
    pub id: String,
    pub published_at: Option<String>,
    pub expires_at: Option<String>,
    pub severity: String,
    pub category: String,
    pub title: String,
    pub body: String,
    pub action_url: Option<String>,
    pub action_label: Option<String>,
}

impl Announcement {
    pub fn from_json(v: &Value) -> Self {
        Self {
            id: v_str(v, &["id"]).unwrap_or_default(),
            published_at: v_str(v, &["publishedAt", "published_at"]),
            expires_at: v_str(v, &["expiresAt", "expires_at"]),
            severity: v_str(v, &["severity"]).unwrap_or_else(|| "INFO".into()),
            category: v_str(v, &["category"]).unwrap_or_default(),
            title: v_str(v, &["title"]).unwrap_or_default(),
            body: v_str(v, &["body"]).unwrap_or_default(),
            action_url: v_str(v, &["actionUrl", "action_url", "url", "linkUrl"]),
            action_label: v_str(v, &["actionLabel", "action_label", "buttonLabel"]),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExternalMatchCandidate {
    pub owner: String,
    pub repo: String,
    pub confidence: f32,
    pub source: String,
    pub stars: u64,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExternalMatchEntry {
    pub package_name: String,
    pub candidates: Vec<ExternalMatchCandidate>,
}
