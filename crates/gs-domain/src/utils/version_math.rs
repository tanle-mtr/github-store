use std::cmp::Ordering;
use std::sync::OnceLock;

use regex::Regex;

const BUILD_VARIANT_LITERALS: &[&str] = &[
    "f",
    "m",
    "l",
    "r",
    "d",
    "x",
    "full",
    "mini",
    "minified",
    "lite",
    "release",
    "debug",
    "extended",
    "stable",
    "final",
    "prod",
    "production",
    "gms",
    "fdroid",
    "github",
    "store",
    "armv7",
    "armv8",
    "arm64",
    "armeabi",
    "x86",
    "x64",
    "x86_64",
    "universal",
    "android",
    "ios",
];

const KNOWN_PRE_RELEASE_PREFIXES: &[&str] = &[
    "alpha",
    "beta",
    "rc",
    "preview",
    "prerelease",
    "snapshot",
    "canary",
    "nightly",
    "rolling",
    "milestone",
    "ea",
    "dev",
    "pre",
];

fn dotted_digit_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"\d+(?:\.\d+)*(?:-[\w.]+)?").unwrap())
}
fn hex_tail_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)^\d+(?:\.\d+)*(?:\.)?([0-9a-f]{4,})$").unwrap())
}
fn version_word_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)^(version|release|app|build|ver)\s*[-_/.]\s*").unwrap())
}
fn calver_hyphen_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^((?:19|20|21)\d{2})-(\d{1,2})-(\d{1,2})(?:[-.](.+))?$").unwrap())
}
fn adjacent_alpha_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"\d[A-Za-z]").unwrap())
}
fn m_digit_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)^m\d+").unwrap())
}
fn commit_hash_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^[0-9a-f]{7,40}$").unwrap())
}
fn date_integer_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^(?:19|20|21)\d{2}\d{2}\d{2}$").unwrap())
}
fn dotted_calver_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^(?:19|20|21)\d{2}\.\d{1,2}\.\d{1,2}(?:\.\d+)?$").unwrap())
}
fn prerelease_marker_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(
            r"(?i)\b(alpha|beta|rc|preview|prerelease|snapshot|canary|nightly|rolling|milestone|ea|dev|pre|m\d+)\d*\b",
        )
        .unwrap()
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemanticVersion {
    pub numbers: Vec<u64>,
    pub pre_release: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scheme {
    SemVer,
    CalVer,
    CommitHash,
    Unknown,
}

fn parse_semantic_version(version: &str) -> Option<SemanticVersion> {
    if version.is_empty() {
        return None;
    }
    let (number_part, pre) = match version.find('-') {
        Some(i) => {
            let tail = if i < version.len() - 1 {
                Some(version[i + 1..].to_string())
            } else {
                None
            };
            (&version[..i], tail)
        }
        None => (version, None),
    };
    let parts: Vec<&str> = number_part.split('.').collect();
    let mut numbers = Vec::new();
    for p in &parts {
        match p.parse::<u64>() {
            Ok(n) => numbers.push(n),
            Err(_) => return None,
        }
    }
    if numbers.is_empty() {
        return None;
    }
    Some(SemanticVersion {
        numbers,
        pre_release: pre,
    })
}

fn strip_full_prefix(version: &str) -> String {
    let trimmed = version.trim().trim_start_matches("refs/tags/").trim();
    let without_word = match version_word_re().find(trimmed) {
        Some(m) => &trimmed[m.end()..],
        None => trimmed,
    };
    let s = without_word
        .strip_prefix('v')
        .or_else(|| without_word.strip_prefix('V'))
        .unwrap_or(without_word);
    s.trim().to_string()
}

fn normalize_calver_hyphen(s: &str) -> String {
    let Some(caps) = calver_hyphen_re().captures(s) else {
        return s.to_string();
    };
    let year = &caps[1];
    let month: u32 = caps[2].parse().unwrap_or(1);
    let day: u32 = caps[3].parse().unwrap_or(1);
    let tail = caps.get(4).map(|m| m.as_str()).unwrap_or("");
    let core = format!("{year}.{month:02}.{day:02}");
    if tail.is_empty() {
        core
    } else {
        format!("{core}-{tail}")
    }
}

fn insert_hyphen_before_known_marker(s: &str) -> String {
    let Some(m) = adjacent_alpha_re().find(s) else {
        return s.to_string();
    };
    let letter_start = m.start() + 1;
    let tail = s[letter_start..].to_lowercase();
    let is_known = KNOWN_PRE_RELEASE_PREFIXES
        .iter()
        .any(|p| tail.starts_with(p))
        || m_digit_re().is_match(&tail);
    if !is_known {
        return s.to_string();
    }
    format!("{}-{}", &s[..letter_start], &s[letter_start..])
}

fn is_build_variant_marker(pre: &str) -> bool {
    if pre.is_empty() || pre.contains('.') || pre.contains('-') {
        return false;
    }
    let token = pre.to_lowercase();
    if KNOWN_PRE_RELEASE_PREFIXES
        .iter()
        .any(|p| token.starts_with(p))
    {
        return false;
    }
    if m_digit_re().is_match(&token) {
        return false;
    }
    BUILD_VARIANT_LITERALS.contains(&token.as_str())
}

fn strip_build_variant_suffix(version: &str) -> String {
    let Some(parsed) = parse_semantic_version(version) else {
        return version.to_string();
    };
    match &parsed.pre_release {
        Some(pre) if is_build_variant_marker(pre) => parsed
            .numbers
            .iter()
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join("."),
        _ => version.to_string(),
    }
}

fn has_hex_tail_after_numeric_prefix(version: &str) -> bool {
    let Some(caps) = hex_tail_re().captures(version) else {
        return false;
    };
    let tail = &caps[1];
    tail.chars()
        .filter(|c| matches!(c, 'a'..='f' | 'A'..='F'))
        .count()
        >= 2
}

fn is_marker_with_opaque_suffix(version: &str) -> bool {
    let lower = version.to_lowercase();
    let Some(marker) = KNOWN_PRE_RELEASE_PREFIXES
        .iter()
        .find(|m| lower.starts_with(**m))
    else {
        return false;
    };
    let rest = &lower[marker.len()..];
    if rest.is_empty() {
        return true;
    }
    let first = rest.chars().next().unwrap();
    if first != '-' && first != '.' {
        return false;
    }
    let suffix = &rest[1..];
    if suffix.is_empty() || suffix.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return false;
    }
    true
}

pub fn normalize_version(version: Option<&str>) -> String {
    let Some(v) = version.map(str::trim).filter(|s| !s.is_empty()) else {
        return String::new();
    };
    let cleaned = strip_full_prefix(v);
    let without_build = cleaned.split('+').next().unwrap_or("");
    let calver = normalize_calver_hyphen(without_build);
    let separated = insert_hyphen_before_known_marker(&calver);
    let deflavoured = strip_build_variant_suffix(&separated);
    if parse_semantic_version(&deflavoured).is_some()
        || is_marker_with_opaque_suffix(&deflavoured)
        || has_hex_tail_after_numeric_prefix(&deflavoured)
    {
        return deflavoured;
    }
    match dotted_digit_re().find(&deflavoured) {
        Some(m) => m.as_str().to_string(),
        None => deflavoured,
    }
}

pub fn is_opaque_marker(version: Option<&str>) -> bool {
    is_marker_with_opaque_suffix(&normalize_version(version))
}

pub fn is_timestamp_tracked_tag(version: Option<&str>) -> bool {
    let Some(v) = version.map(str::trim).filter(|s| !s.is_empty()) else {
        return false;
    };
    if is_opaque_marker(Some(v)) {
        return true;
    }
    has_hex_tail_after_numeric_prefix(&normalize_version(Some(v)))
}

fn is_commit_hash_pre_release(pre: &str) -> bool {
    commit_hash_re().is_match(pre)
}

pub fn versions_reconcilable(installed: Option<&str>, latest: Option<&str>) -> bool {
    let ni = normalize_version(installed);
    let nl = normalize_version(latest);
    if has_hex_tail_after_numeric_prefix(&ni) || has_hex_tail_after_numeric_prefix(&nl) {
        return false;
    }
    let (Some(a), Some(b)) = (parse_semantic_version(&ni), parse_semantic_version(&nl)) else {
        return false;
    };
    let a_hash = a
        .pre_release
        .as_deref()
        .map(is_commit_hash_pre_release)
        .unwrap_or(false);
    let b_hash = b
        .pre_release
        .as_deref()
        .map(is_commit_hash_pre_release)
        .unwrap_or(false);
    a_hash == b_hash
}

fn compare_pre_release(a: &str, b: &str) -> Ordering {
    let a_parts: Vec<&str> = a.split('.').collect();
    let b_parts: Vec<&str> = b.split('.').collect();
    for (ap, bp) in a_parts.iter().zip(b_parts.iter()) {
        let a_num = ap.parse::<u64>();
        let b_num = bp.parse::<u64>();
        let ord = match (a_num, b_num) {
            (Ok(x), Ok(y)) => x.cmp(&y),
            (Ok(_), Err(_)) => Ordering::Less,
            (Err(_), Ok(_)) => Ordering::Greater,
            (Err(_), Err(_)) => ap.cmp(bp),
        };
        if ord != Ordering::Equal {
            return ord;
        }
    }
    a_parts.len().cmp(&b_parts.len())
}

fn compare_semver(a: &SemanticVersion, b: &SemanticVersion) -> Ordering {
    let max_len = a.numbers.len().max(b.numbers.len());
    for i in 0..max_len {
        let ai = a.numbers.get(i).copied().unwrap_or(0);
        let bi = b.numbers.get(i).copied().unwrap_or(0);
        if ai != bi {
            return ai.cmp(&bi);
        }
    }
    match (&a.pre_release, &b.pre_release) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(x), Some(y)) => compare_pre_release(x, y),
    }
}

pub fn compare_normalized(a: &str, b: &str) -> Ordering {
    if a == b {
        return Ordering::Equal;
    }
    match (parse_semantic_version(a), parse_semantic_version(b)) {
        (Some(x), Some(y)) => compare_semver(&x, &y),
        _ => a.cmp(b),
    }
}

pub fn compare_versions(a: Option<&str>, b: Option<&str>) -> Ordering {
    compare_normalized(&normalize_version(a), &normalize_version(b))
}

pub fn is_version_newer(candidate: Option<&str>, current: Option<&str>) -> bool {
    let nc = normalize_version(candidate);
    let nu = normalize_version(current);
    if nc.is_empty() || nu.is_empty() || nc == nu {
        return false;
    }
    compare_normalized(&nc, &nu) == Ordering::Greater
}

pub fn is_same_version(a: Option<&str>, b: Option<&str>) -> bool {
    compare_versions(a, b) == Ordering::Equal
}

pub fn is_exact_same_version(a: Option<&str>, b: Option<&str>) -> bool {
    let strip = |v: Option<&str>| -> Option<String> {
        let v = v?.trim();
        if v.is_empty() {
            return None;
        }
        let cleaned = strip_full_prefix(v);
        if cleaned.is_empty() {
            None
        } else {
            Some(cleaned)
        }
    };
    match (strip(a), strip(b)) {
        (Some(x), Some(y)) => x == y,
        _ => false,
    }
}

pub fn is_pre_release_tag(tag: Option<&str>) -> bool {
    let Some(t) = tag.map(str::trim).filter(|s| !s.is_empty()) else {
        return false;
    };
    let separated = insert_hyphen_before_known_marker(t);
    prerelease_marker_re().is_match(&separated)
}

pub fn detect_scheme(version: Option<&str>) -> Scheme {
    let Some(v) = version.map(str::trim).filter(|s| !s.is_empty()) else {
        return Scheme::Unknown;
    };
    let cleaned = strip_full_prefix(v);
    let cleaned = cleaned.split('+').next().unwrap_or("");
    if cleaned.is_empty() {
        return Scheme::Unknown;
    }
    if calver_hyphen_re().is_match(cleaned)
        || date_integer_re().is_match(cleaned)
        || dotted_calver_re().is_match(cleaned)
    {
        return Scheme::CalVer;
    }
    if parse_semantic_version(&insert_hyphen_before_known_marker(cleaned)).is_some() {
        return Scheme::SemVer;
    }
    if commit_hash_re().is_match(cleaned) {
        return Scheme::CommitHash;
    }
    Scheme::Unknown
}

fn parse_iso(s: Option<&str>) -> Option<chrono::DateTime<chrono::Utc>> {
    let raw = s?.trim();
    if raw.is_empty() {
        return None;
    }
    chrono::DateTime::parse_from_rfc3339(raw)
        .ok()
        .map(|dt| dt.with_timezone(&chrono::Utc))
        .or_else(|| {
            chrono::NaiveDateTime::parse_from_str(raw, "%Y-%m-%d %H:%M:%S%#z")
                .ok()
                .map(|n| n.and_utc())
        })
        .or_else(|| {
            chrono::NaiveDateTime::parse_from_str(&raw[..raw.len().min(19)], "%Y-%m-%dT%H:%M:%S")
                .ok()
                .map(|n| n.and_utc())
        })
        .or_else(|| {
            raw.split_whitespace()
                .next()
                .and_then(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").ok())
                .and_then(|d| d.and_hms_opt(0, 0, 0))
                .map(|n| n.and_utc())
        })
}

pub fn published_at_after(candidate: Option<&str>, baseline: Option<&str>) -> bool {
    match (parse_iso(candidate), parse_iso(baseline)) {
        (Some(c), Some(b)) => c > b,
        _ => false,
    }
}

pub fn asset_build_changed(
    matched_release_id: Option<i64>,
    matched_asset_id: Option<i64>,
    matched_digest: Option<&str>,
    matched_size: Option<u64>,
    stored_release_id: Option<i64>,
    stored_asset_id: Option<i64>,
    stored_digest: Option<&str>,
    stored_size: Option<u64>,
) -> bool {
    if let (Some(md), Some(sd)) = (matched_digest, stored_digest) {
        return md != sd;
    }
    release_object_changed(
        matched_release_id,
        matched_asset_id,
        stored_release_id,
        stored_asset_id,
    ) || asset_identity_changed(matched_digest, matched_size, stored_digest, stored_size)
}

pub fn release_object_changed(
    matched_release_id: Option<i64>,
    matched_asset_id: Option<i64>,
    stored_release_id: Option<i64>,
    stored_asset_id: Option<i64>,
) -> bool {
    if let (Some(m), Some(s)) = (matched_release_id, stored_release_id) {
        if m != s {
            return true;
        }
    }
    if let (Some(m), Some(s)) = (matched_asset_id, stored_asset_id) {
        if m != s {
            return true;
        }
    }
    false
}

pub fn asset_identity_changed(
    matched_digest: Option<&str>,
    matched_size: Option<u64>,
    stored_digest: Option<&str>,
    stored_size: Option<u64>,
) -> bool {
    if let (Some(md), Some(sd)) = (matched_digest, stored_digest) {
        return md != sd;
    }
    if let (Some(ms), Some(ss)) = (matched_size, stored_size) {
        return ms != ss;
    }
    false
}

#[allow(clippy::too_many_arguments)]
pub fn should_report_timestamp_update(
    matched_tag: Option<&str>,
    matched_published_at: Option<&str>,
    previous_latest_published_at: Option<&str>,
    previous_was_update_available: bool,
    previous_latest_tag: Option<&str>,
    matched_asset_digest: Option<&str>,
    matched_asset_size: Option<u64>,
    previous_asset_digest: Option<&str>,
    previous_asset_size: Option<u64>,
    matched_release_id: Option<i64>,
    matched_asset_id: Option<i64>,
    previous_release_id: Option<i64>,
    previous_asset_id: Option<i64>,
    installed_tag: Option<&str>,
) -> bool {
    if previous_latest_published_at
        .map(str::trim)
        .unwrap_or("")
        .is_empty()
        && matched_published_at.is_some()
    {
        return !is_exact_same_version(matched_tag, installed_tag);
    }
    let newer_by_timestamp = published_at_after(matched_published_at, previous_latest_published_at);
    let newer_by_build = asset_build_changed(
        matched_release_id,
        matched_asset_id,
        matched_asset_digest,
        matched_asset_size,
        previous_release_id,
        previous_asset_id,
        previous_asset_digest,
        previous_asset_size,
    );
    newer_by_timestamp
        || newer_by_build
        || (previous_was_update_available
            && is_exact_same_version(matched_tag, previous_latest_tag))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_comparison_semver() {
        assert!(is_version_newer(Some("v1.2.3"), Some("1.2.2")));
        assert!(!is_version_newer(Some("v1.2.3"), Some("1.2.3")));
        assert!(is_version_newer(Some("2.0.0"), Some("1.9.9")));
        assert!(is_version_newer(Some("1.0.0"), Some("1.0.0-rc.1")));
        assert!(is_version_newer(Some("1.0.0-rc.2"), Some("1.0.0-beta.3")));
        assert_eq!(normalize_version(Some("version-2026-1-5")), "2026.01.05");
        assert_eq!(normalize_version(Some("release-1.2.3")), "1.2.3");
        assert_eq!(normalize_version(Some("App_2.1.0")), "2.1.0");
    }

    #[test]
    fn opaque_and_calver_schemes() {
        assert!(is_timestamp_tracked_tag(Some("nightly")));
        assert!(is_opaque_marker(Some("nightly")));
        assert_eq!(detect_scheme(Some("2026.11.24")), Scheme::CalVer);
        assert_eq!(detect_scheme(Some("1.2.3")), Scheme::SemVer);
        assert!(versions_reconcilable(Some("1.0.0"), Some("1.1.0")));
        assert!(!versions_reconcilable(
            Some("2.0.9.1"),
            Some("2.0.9-1c19925b5")
        ));
        assert!(is_pre_release_tag(Some("v2.0.0-beta.1")));
        assert!(!is_pre_release_tag(Some("v2.0.0")));
        assert_eq!(
            compare_versions(Some("1.2"), Some("1.2.0")),
            Ordering::Equal
        );
    }
}
