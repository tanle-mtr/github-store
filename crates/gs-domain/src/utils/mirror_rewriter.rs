use crate::models::{MirrorConfig, MirrorType, TrafficKind};

const REWRITE_HOSTS: &[&str] = &[
    "github.com",
    "raw.githubusercontent.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];

pub const PROBE_URL: &str = "https://raw.githubusercontent.com/octocat/Hello-World/master/README";

fn url_parts(url: &str) -> Option<(String, String)> {
    let u = url::Url::parse(url).ok()?;
    let host = u.host_str()?.to_lowercase();
    let path = u.path().to_string();
    Some((host, path))
}

pub fn should_rewrite(url: &str) -> bool {
    url_parts(url)
        .map(|(h, _)| REWRITE_HOSTS.contains(&h.as_str()))
        .unwrap_or(false)
}

pub fn classify(url: &str) -> Option<TrafficKind> {
    let (host, path) = url_parts(url)?;
    if host == "objects.githubusercontent.com" || host == "release-assets.githubusercontent.com" {
        return Some(TrafficKind::ReleaseAsset);
    }
    if host == "github.com" && path.contains("/releases/download/") {
        return Some(TrafficKind::ReleaseAsset);
    }
    if host == "raw.githubusercontent.com" {
        return Some(TrafficKind::RawFile);
    }
    if host == "github.com" && (path.contains("/raw/") || path.contains("/blob/")) {
        return Some(TrafficKind::RawFile);
    }
    None
}

#[derive(Debug)]
struct Decomposed {
    owner: String,
    repo: String,
    reference: String,
    path: String,
}

fn decompose(github_url: &str) -> Option<Decomposed> {
    let parsed = url::Url::parse(github_url).ok()?;
    let host = parsed.host_str()?.to_lowercase();
    let segments: Vec<&str> = parsed
        .path()
        .trim_start_matches('/')
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();
    match host.as_str() {
        "raw.githubusercontent.com" => {
            if segments.len() < 4 {
                return None;
            }
            Some(Decomposed {
                owner: segments[0].to_string(),
                repo: segments[1].to_string(),
                reference: segments[2].to_string(),
                path: segments[3..].join("/"),
            })
        }
        "github.com" => {
            if segments.len() < 5 {
                return None;
            }
            let verb = segments[2];
            if verb != "raw" && verb != "blob" {
                return None;
            }
            Some(Decomposed {
                owner: segments[0].to_string(),
                repo: segments[1].to_string(),
                reference: segments[3].to_string(),
                path: segments[4..].join("/"),
            })
        }
        _ => None,
    }
}

pub fn apply_template(template: &str, github_url: &str) -> Option<String> {
    if template.contains("{url}") {
        return Some(template.replace("{url}", github_url));
    }
    if template.contains("{owner}") {
        let parts = decompose(github_url)?;
        return Some(
            template
                .replace("{owner}", &parts.owner)
                .replace("{repo}", &parts.repo)
                .replace("{ref}", &parts.reference)
                .replace("{path}", &parts.path),
        );
    }
    None
}

pub fn mirror_probe_url(template: Option<&str>) -> String {
    match template {
        None => PROBE_URL.to_string(),
        Some(t) => apply_template(t, PROBE_URL).unwrap_or_else(|| PROBE_URL.to_string()),
    }
}

/// Mirrors upstream `MirrorRewriter`: rewrites only traffic kinds supported by the mirror.
/// When `selected` is `None` or id == "direct", returns the original URL untouched.
pub fn rewrite_url(url: &str, mirror: Option<&MirrorConfig>) -> String {
    let Some(m) = mirror else {
        return url.to_string();
    };
    if m.id == "direct" || m.url_template.is_none() {
        return url.to_string();
    }
    let Some(kind) = classify(url) else {
        return url.to_string();
    };
    if !m.traffic_kinds.contains(&kind) {
        return url.to_string();
    }
    apply_template(m.url_template.as_deref().unwrap(), url).unwrap_or_else(|| url.to_string())
}

/// Bundled mirrors ported 1:1 from upstream `BundledMirrors.kt`.
pub fn bundled_mirrors() -> Vec<MirrorConfig> {
    let full = vec![TrafficKind::ReleaseAsset, TrafficKind::RawFile];
    let raw_only = vec![TrafficKind::RawFile];
    vec![
        MirrorConfig {
            id: "direct".into(),
            name: "Direct GitHub".into(),
            url_template: None,
            mirror_type: MirrorType::Official,
            latency_ms: None,
            enabled: true,
            traffic_kinds: full.clone(),
        },
        MirrorConfig {
            id: "fastly_jsdelivr".into(),
            name: "fastly.jsdelivr.net".into(),
            url_template: Some("https://fastly.jsdelivr.net/gh/{owner}/{repo}@{ref}/{path}".into()),
            mirror_type: MirrorType::Community,
            latency_ms: None,
            enabled: true,
            traffic_kinds: raw_only,
        },
        MirrorConfig {
            id: "ghfast_top".into(),
            name: "ghfast.top".into(),
            url_template: Some("https://ghfast.top/{url}".into()),
            mirror_type: MirrorType::Community,
            latency_ms: None,
            enabled: true,
            traffic_kinds: full.clone(),
        },
        MirrorConfig {
            id: "gh_proxy_com".into(),
            name: "gh-proxy.com".into(),
            url_template: Some("https://gh-proxy.com/{url}".into()),
            mirror_type: MirrorType::Community,
            latency_ms: None,
            enabled: true,
            traffic_kinds: full.clone(),
        },
        MirrorConfig {
            id: "moeyy_xyz".into(),
            name: "github.moeyy.xyz".into(),
            url_template: Some("https://github.moeyy.xyz/{url}".into()),
            mirror_type: MirrorType::Community,
            latency_ms: None,
            enabled: true,
            traffic_kinds: full.clone(),
        },
        MirrorConfig {
            id: "ghps_cc".into(),
            name: "ghps.cc".into(),
            url_template: Some("https://ghps.cc/{url}".into()),
            mirror_type: MirrorType::Community,
            latency_ms: None,
            enabled: true,
            traffic_kinds: full.clone(),
        },
        MirrorConfig {
            id: "gh_99988866_xyz".into(),
            name: "gh.api.99988866.xyz".into(),
            url_template: Some("https://gh.api.99988866.xyz/{url}".into()),
            mirror_type: MirrorType::Community,
            latency_ms: None,
            enabled: true,
            traffic_kinds: full,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mirror_rewrite_rules() {
        assert!(should_rewrite(
            "https://github.com/o/r/releases/download/v1/a.exe"
        ));
        assert!(!should_rewrite("https://api.github.com/repos/o/r"));
        assert_eq!(
            classify("https://github.com/o/r/releases/download/v1/a.exe"),
            Some(TrafficKind::ReleaseAsset)
        );
        assert_eq!(
            classify("https://raw.githubusercontent.com/o/r/main/README.md"),
            Some(TrafficKind::RawFile)
        );
        assert_eq!(
            classify("https://github.com/o/r/blob/main/README.md"),
            Some(TrafficKind::RawFile)
        );

        let mirrors = bundled_mirrors();
        let jsdelivr = &mirrors[1];
        // jsdelivr is RAW_FILE_ONLY so release assets are NOT rewritten to it
        assert_eq!(
            rewrite_url(
                "https://github.com/o/r/releases/download/v1/a.exe",
                Some(jsdelivr)
            ),
            "https://github.com/o/r/releases/download/v1/a.exe"
        );
        assert_eq!(
            rewrite_url(
                "https://raw.githubusercontent.com/o/r/main/README.md",
                Some(jsdelivr)
            ),
            "https://fastly.jsdelivr.net/gh/o/r@main/README.md"
        );

        let ghfast = &mirrors[2];
        assert_eq!(
            rewrite_url(
                "https://github.com/o/r/releases/download/v1/a.exe",
                Some(ghfast)
            ),
            "https://ghfast.top/https://github.com/o/r/releases/download/v1/a.exe"
        );
    }
}
