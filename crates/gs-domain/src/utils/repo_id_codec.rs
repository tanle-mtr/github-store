const HOST_FINGERPRINT_MASK: u64 = 0x7F_FFFF;
const RAW_ID_MASK: u64 = 0xFF_FFFF_FFFF;
const HOST_FINGERPRINT_SHIFT: u32 = 40;

/// Java/Kotlin `String.hashCode()` over UTF-16 code units with wrapping i32 arithmetic.
fn java_hash_code(s: &str) -> i32 {
    let mut h: i32 = 0;
    for unit in s.encode_utf16() {
        h = h.wrapping_mul(31).wrapping_add(unit as i32);
    }
    h
}

pub struct RepoIdCodec;

impl RepoIdCodec {
    pub fn encode(host: Option<&str>, raw_id: i64) -> i64 {
        let Some(h) = host.map(str::trim).filter(|s| !s.is_empty()) else {
            return raw_id;
        };
        if h.eq_ignore_ascii_case("github.com") {
            return raw_id;
        }
        let hash = java_hash_code(&h.to_lowercase()) as i64;
        let host_bits = ((hash & HOST_FINGERPRINT_MASK as i64) as u64) << HOST_FINGERPRINT_SHIFT;
        let id_bits = (raw_id as u64) & RAW_ID_MASK;
        let combined = (host_bits | id_bits) as i64;
        combined.wrapping_neg()
    }

    pub fn is_foreign_source(repo_id: i64) -> bool {
        repo_id < 0
    }

    pub fn source_host_of(repo_id: i64, repo_url: &str) -> Option<String> {
        if !Self::is_foreign_source(repo_id) {
            return None;
        }
        let after_scheme = repo_url
            .split_once("://")
            .map(|(_, r)| r)
            .unwrap_or(repo_url);
        let host = after_scheme.split('/').next().unwrap_or("").to_lowercase();
        if host.is_empty() {
            None
        } else {
            Some(host)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn github_keeps_raw_id() {
        assert_eq!(RepoIdCodec::encode(None, 42), 42);
        assert_eq!(RepoIdCodec::encode(Some("github.com"), 42), 42);
        assert!(!RepoIdCodec::is_foreign_source(42));
    }

    #[test]
    fn foreign_is_negative_and_deterministic() {
        let a = RepoIdCodec::encode(Some("codeberg.org"), 123456);
        let b = RepoIdCodec::encode(Some("CodeBerg.Org"), 123456);
        assert_eq!(a, b);
        assert!(a < 0);
        assert_eq!(
            RepoIdCodec::source_host_of(a, "https://Codeberg.org/owner/repo"),
            Some("codeberg.org".into())
        );
        assert_ne!(a, RepoIdCodec::encode(Some("codeberg.org"), 123457));
        assert_ne!(a, RepoIdCodec::encode(Some("git.disroot.org"), 123456));
    }
}
