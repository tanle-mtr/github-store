use std::sync::OnceLock;

use regex::Regex;

use crate::models::ForgeKind;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepositoryReference {
    pub host: String,
    pub forge: ForgeKind,
    pub owner: String,
    pub repo: String,
}

impl RepositoryReference {
    pub fn full_name(&self) -> String {
        format!("{}/{}", self.owner, self.repo)
    }
}

const KNOWN_FORGEJO_HOSTS: &[&str] = &["codeberg.org", "git.disroot.org", "gitea.com"];

fn url_regex() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"(?i)^(?:https?://)?([^/\s:]+(?:\:\d+)?)/([^/\s?#]+)/([^/\s?#]+)(?:[/?#].*)?$")
            .unwrap()
    })
}

fn strip_git_suffix(name: &str) -> &str {
    name.strip_suffix(".git")
        .or_else(|| name.strip_suffix(".GIT"))
        .unwrap_or(name)
}

fn looks_like_forgejo_host(host: &str) -> bool {
    let lower = host.to_lowercase();
    lower.contains("forgejo") || lower.contains("gitea") || lower.starts_with("git.")
}

/// Accepts:
/// - `https://github.com/owner/repo` (also `/releases/tag/v1`, trailing `.git`)
/// - `owner/repo` (defaults to github.com, or `host:owner/repo`)
/// - `git@github.com:owner/repo.git`
/// - `codeberg.org/owner/repo`
pub fn parse(raw_url: &str, additional_forgejo_hosts: &[String]) -> Option<RepositoryReference> {
    let trimmed = raw_url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return None;
    }

    if let Some(rest) = trimmed.strip_prefix("git@") {
        if let Some((host, path)) = rest.split_once(':') {
            let mut parts = path.split('/');
            let owner = parts.next().unwrap_or("");
            let name = strip_git_suffix(parts.next().unwrap_or(""));
            if !owner.is_empty() && !name.is_empty() {
                return build_ref(host, owner, name, additional_forgejo_hosts);
            }
        }
    }

    if let Some(caps) = url_regex().captures(trimmed) {
        let host = caps[1].to_lowercase();
        let owner = caps[2].to_string();
        let repo = strip_git_suffix(&caps[3]).to_string();
        if !owner.is_empty() && !repo.is_empty() {
            return build_ref(&host, &owner, &repo, additional_forgejo_hosts);
        }
    }

    // Shorthand `owner/repo` or `owner/repo@codeberg.org`
    if !trimmed.contains("://") && !trimmed.contains(' ') {
        if let Some((path_part, host_part)) = trimmed.rsplit_once('@') {
            if host_part.contains('.') || host_part == "localhost" {
                let segs: Vec<&str> = path_part.trim_matches('/').split('/').collect();
                if segs.len() >= 2 {
                    return build_ref(
                        host_part,
                        segs[segs.len() - 2],
                        strip_git_suffix(segs[segs.len() - 1]),
                        additional_forgejo_hosts,
                    );
                }
            }
        }
        let segs: Vec<&str> = trimmed.split('/').collect();
        if segs.len() == 2 && !segs[0].contains('.') {
            return build_ref(
                "github.com",
                segs[0],
                strip_git_suffix(segs[1]),
                additional_forgejo_hosts,
            );
        }
        if let Some((host, rest)) = trimmed.split_once(':') {
            if host.contains('.') {
                let segs: Vec<&str> = rest.split('/').collect();
                if segs.len() >= 2 {
                    return build_ref(
                        host,
                        segs[0],
                        strip_git_suffix(segs[1]),
                        additional_forgejo_hosts,
                    );
                }
            }
        }
    }
    None
}

fn build_ref(
    host: &str,
    owner: &str,
    repo: &str,
    additional_forgejo_hosts: &[String],
) -> Option<RepositoryReference> {
    let host_clean = host.to_lowercase().trim_end_matches('/').to_string();
    let host_clean = host_clean
        .strip_prefix("www.")
        .unwrap_or(&host_clean)
        .to_string();
    let user_hosts: Vec<String> = additional_forgejo_hosts
        .iter()
        .map(|h| h.to_lowercase().trim().to_string())
        .collect();

    let is_github = host_clean == "github.com" || host_clean == "api.github.com";
    let is_forgejo = KNOWN_FORGEJO_HOSTS.contains(&host_clean.as_str())
        || user_hosts.contains(&host_clean)
        || looks_like_forgejo_host(&host_clean);

    if !is_github && !is_forgejo {
        return None;
    }

    Some(RepositoryReference {
        forge: ForgeKind::for_host(&host_clean),
        host: host_clean,
        owner: owner.to_string(),
        repo: repo.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_urls_and_shorthands() {
        let r = parse("https://github.com/rust-lang/rust/releases", &[]).unwrap();
        assert_eq!(
            (r.host.as_str(), r.owner.as_str(), r.repo.as_str()),
            ("github.com", "rust-lang", "rust")
        );
        let r2 = parse("git@codeberg.org:foo/bar.git", &[]).unwrap();
        assert_eq!(r2.host, "codeberg.org");
        assert_eq!(r2.repo, "bar");
        assert_eq!(r2.forge, ForgeKind::Codeberg);
        let r3 = parse("rust-lang/rust", &[]).unwrap();
        assert_eq!(r3.host, "github.com");
        let r4 = parse("git.custom.example.com/team/proj", &[]).unwrap();
        assert_eq!(r4.host, "git.custom.example.com");
        assert!(parse("https://example.com/some/page", &[]).is_none());
        let r5 = parse("foo/bar@codeberg.org", &[]).unwrap();
        assert_eq!(r5.host, "codeberg.org");
    }
}
