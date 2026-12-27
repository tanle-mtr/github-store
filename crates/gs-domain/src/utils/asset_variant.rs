use std::collections::BTreeSet;
use std::sync::OnceLock;

use regex::Regex;

use crate::models::ReleaseAsset;

const ARCH_TOKENS: &[&str] = &[
    "arm64-v8a",
    "arm64",
    "aarch64",
    "armeabi-v7a",
    "armeabi",
    "armv7",
    "armv7a",
    "armv8",
    "x86_64",
    "x86-64",
    "x64",
    "x86",
    "i386",
    "i686",
    "mips",
    "mips64",
    "universal",
    "all",
];
const FLAVOR_TOKENS: &[&str] = &[
    "fdroid",
    "f-droid",
    "play",
    "playstore",
    "googleplay",
    "gms",
    "nogms",
    "huawei",
    "amazon",
    "samsung",
    "foss",
    "libre",
    "free",
    "pro",
    "premium",
    "full",
    "lite",
    "beta",
    "stable",
    "canary",
    "nightly",
];

fn in_vocabulary(s: &str) -> bool {
    ARCH_TOKENS.contains(&s) || FLAVOR_TOKENS.contains(&s)
}

fn in_flavor_tokens(s: &str) -> bool {
    FLAVOR_TOKENS.contains(&s)
}

fn canonical_flavor_token(token: &str) -> String {
    token.replace(['-', '_', ' '], "").to_lowercase()
}

fn tokenize(asset_name: &str) -> Vec<String> {
    let without_ext = asset_name
        .rsplit_once('.')
        .map(|(a, _)| a)
        .unwrap_or(asset_name);
    without_ext
        .to_lowercase()
        .split(['-', '_', ' ', '.'])
        .filter(|t| !t.is_empty())
        .map(|s| s.to_string())
        .collect()
}

fn consume_vocab_tokens(tokens: &[String], skip_consumed: bool) -> Vec<bool> {
    let mut consumed = vec![false; tokens.len()];
    if tokens.len() >= 3 {
        for i in 0..=(tokens.len() - 3) {
            if consumed[i] || consumed[i + 1] || consumed[i + 2] {
                continue;
            }
            let c3 = format!("{}-{}-{}", tokens[i], tokens[i + 1], tokens[i + 2]);
            if in_vocabulary(&c3) {
                consumed[i] = true;
                consumed[i + 1] = true;
                consumed[i + 2] = true;
            }
        }
    }
    if tokens.len() >= 2 {
        for i in 0..=(tokens.len() - 2) {
            if consumed[i] || consumed[i + 1] {
                continue;
            }
            let dashed = format!("{}-{}", tokens[i], tokens[i + 1]);
            let underscored = format!("{}_{}", tokens[i], tokens[i + 1]);
            if in_vocabulary(&dashed) || in_vocabulary(&underscored) {
                consumed[i] = true;
                consumed[i + 1] = true;
            }
        }
    }
    let _ = skip_consumed;
    for i in 0..tokens.len() {
        if !consumed[i] && in_vocabulary(&tokens[i]) {
            consumed[i] = true;
        }
    }
    consumed
}

pub fn extract_tokens(asset_name: &str) -> BTreeSet<String> {
    let tokens = tokenize(asset_name);
    if tokens.is_empty() {
        return BTreeSet::new();
    }
    let mut found = BTreeSet::new();
    let mut consumed = vec![false; tokens.len()];

    if tokens.len() >= 3 {
        for i in 0..=(tokens.len() - 3) {
            if consumed[i] || consumed[i + 1] || consumed[i + 2] {
                continue;
            }
            let candidate = format!("{}-{}-{}", tokens[i], tokens[i + 1], tokens[i + 2]);
            if in_vocabulary(&candidate) {
                found.insert(candidate);
                consumed[i] = true;
                consumed[i + 1] = true;
                consumed[i + 2] = true;
            }
        }
    }
    if tokens.len() >= 2 {
        for i in 0..=(tokens.len() - 2) {
            if consumed[i] || consumed[i + 1] {
                continue;
            }
            let dashed = format!("{}-{}", tokens[i], tokens[i + 1]);
            let underscored = format!("{}_{}", tokens[i], tokens[i + 1]);
            let matched = if in_vocabulary(&dashed) {
                Some(dashed)
            } else if in_vocabulary(&underscored) {
                Some(underscored)
            } else {
                None
            };
            if let Some(m) = matched {
                found.insert(m);
                consumed[i] = true;
                consumed[i + 1] = true;
            }
        }
    }
    for (i, t) in tokens.iter().enumerate() {
        if !consumed[i] && in_vocabulary(t) {
            found.insert(t.clone());
            consumed[i] = true;
        }
    }
    found
}

fn is_version_like_token(token: &str) -> bool {
    if token.is_empty() {
        return false;
    }
    if token.chars().all(|c| c.is_ascii_digit()) {
        return true;
    }
    token.len() > 1 && token.starts_with('v') && token[1..].chars().all(|c| c.is_ascii_digit())
}

pub fn extract_base_stem(asset_name: &str) -> String {
    let tokens = tokenize(asset_name);
    if tokens.is_empty() {
        return String::new();
    }
    let consumed = consume_vocab_tokens(&tokens, true);
    let mut out = String::new();
    for (i, t) in tokens.iter().enumerate() {
        if consumed[i] || in_vocabulary(t) || is_version_like_token(t) {
            continue;
        }
        out.push_str(t);
    }
    out
}

fn standalone_number_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(^|[^A-Za-z0-9])(\d{2,})($|[^A-Za-z0-9])").unwrap())
}
fn multi_version_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"v?\d+(?:\.\d+)+").unwrap())
}

pub fn derive_glob(asset_name: &str) -> Option<String> {
    let lower = asset_name.to_lowercase();
    if !multi_version_re().is_match(&lower) && !standalone_number_re().is_match(&lower) {
        return None;
    }
    // Replace version spans while keeping surrounding boundary chars intact.
    let mut result = String::new();
    let mut last_end = 0usize;
    for caps in standalone_number_re().captures_iter(&lower) {
        let whole = caps.get(0).unwrap();
        if whole.start() < last_end {
            continue;
        }
        let group = caps.get(2).unwrap();
        result.push_str(&lower[last_end..group.start()]);
        result.push('*');
        last_end = group.end();
    }
    result.push_str(&lower[last_end..]);
    let after = multi_version_re().replace_all(&result, "*").to_string();
    Some(after)
}

fn tag_version_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"\d+(?:[._]\d+)+").unwrap())
}

pub fn tag_version(tag: Option<&str>) -> Option<String> {
    let raw = tag?.trim();
    if raw.is_empty() {
        return None;
    }
    let lower = raw.to_lowercase();
    let start = tag_version_re()
        .find(&lower)
        .map(|m| m.start())
        .or_else(|| lower.find(|c: char| c.is_ascii_digit()))?;
    let s = &lower[start..];
    if s.chars().count() >= 2 {
        Some(s.to_string())
    } else {
        None
    }
}

fn is_build_sep(c: char) -> bool {
    matches!(c, '.' | '-' | '_' | '+')
}

fn regex_escape_char(c: char) -> String {
    regex::escape(&c.to_string())
}

fn version_in_name_regex(version: &str) -> Regex {
    let mut pattern = String::new();
    let chars: Vec<char> = version.chars().collect();
    for (idx, &c) in chars.iter().enumerate() {
        if is_build_sep(c) {
            pattern.push_str("[._+-]");
        } else {
            let prev_diff_kind = idx > 0 && {
                let prev = chars[idx - 1];
                !is_build_sep(prev) && prev.is_ascii_digit() != c.is_ascii_digit()
            };
            if prev_diff_kind {
                pattern.push_str("[._-]?");
            }
            pattern.push_str(&regex_escape_char(c));
        }
    }
    Regex::new(&pattern).unwrap()
}

fn chars_of(s: &str) -> Vec<char> {
    s.chars().collect()
}

fn char_at(chars: &[char], idx: isize) -> Option<char> {
    if idx < 0 {
        None
    } else {
        chars.get(idx as usize).copied()
    }
}

fn is_build_id(token: &str) -> bool {
    let chars: Vec<char> = token.chars().collect();
    (chars.len() >= 3 && chars.iter().all(|c| c.is_ascii_digit()))
        || (chars.len() >= 6
            && chars
                .iter()
                .all(|c| c.is_ascii_digit() || matches!(c, 'a'..='f'))
            && chars.iter().any(|c| c.is_ascii_digit())
            && chars.iter().any(|c| c.is_ascii_alphabetic()))
}

fn has_version_prefix(chars: &[char], at: usize) -> bool {
    char_at(chars, at as isize - 1) == Some('v')
        && char_at(chars, at as isize - 2)
            .map(|c| c.is_alphanumeric())
            .unwrap_or(false)
            == false
}

fn starts_cleanly(chars: &[char], at: usize) -> bool {
    let Some(before) = char_at(chars, at as isize - 1) else {
        return true;
    };
    if before.is_ascii_digit() {
        return false;
    }
    if before.is_alphabetic() {
        return has_version_prefix(chars, at);
    }
    !(before == '.'
        && char_at(chars, at as isize - 2)
            .map(|c| c.is_ascii_digit())
            .unwrap_or(false))
}

fn ends_cleanly(chars: &[char], end: usize) -> bool {
    let Some(after) = char_at(chars, end as isize) else {
        return true;
    };
    if after.is_ascii_digit() {
        return false;
    }
    if (after == '.' || after == '_')
        && char_at(chars, end as isize + 1)
            .map(|c| c.is_ascii_digit())
            .unwrap_or(false)
    {
        return false;
    }
    true
}

fn build_id_after(chars: &[char], from: usize) -> Option<usize> {
    let mut start = from;
    if char_at(chars, start as isize)
        .map(is_build_sep)
        .unwrap_or(false)
    {
        start += 1;
    }
    let mut end = start;
    while end < chars.len() && chars[end].is_alphanumeric() {
        end += 1;
    }
    let token: String = chars[start..end].iter().collect();
    if is_build_id(&token) {
        Some(end)
    } else {
        None
    }
}

fn build_id_before(chars: &[char], version_at: usize) -> Option<usize> {
    if version_at == 0 {
        return None;
    }
    if !char_at(chars, version_at as isize - 1)
        .map(is_build_sep)
        .unwrap_or(false)
    {
        return None;
    }
    let end = version_at - 1;
    let mut start = end;
    while start > 0 && chars[start - 1].is_alphanumeric() {
        start -= 1;
    }
    let token: String = chars[start..end].iter().collect();
    if is_build_id(&token) {
        Some(start)
    } else {
        None
    }
}

/// Returns byte range of the release version (+ adjacent build ids + standalone `v`) inside `lower`.
fn release_version_range(lower: &str, version: &str) -> Option<(usize, usize)> {
    let re = version_in_name_regex(version);
    for m in re.find_iter(lower) {
        let at_char = lower[..m.start()].chars().count();
        let chars = chars_of(lower);
        if !starts_cleanly(&chars, at_char) {
            continue;
        }
        let matched_str = &lower[m.start()..m.end()];
        let mut end_char = at_char + matched_str.chars().count();
        loop {
            match build_id_after(&chars, end_char) {
                Some(next) => end_char = next,
                None => break,
            }
        }
        if !ends_cleanly(&chars, end_char) {
            continue;
        }
        let start_char = if has_version_prefix(&chars, at_char) {
            at_char - 1
        } else {
            at_char
        };
        let begin_char = build_id_before(&chars, start_char).unwrap_or(start_char);
        let start_byte = char_to_byte(lower, begin_char);
        let end_byte = char_to_byte(lower, end_char);
        return Some((start_byte, end_byte));
    }
    None
}

fn char_to_byte(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(b, _)| b)
        .unwrap_or(s.len())
}

pub fn tag_glob(asset_name: &str, release_tag: Option<&str>) -> Option<String> {
    let version = tag_version(release_tag)?;
    let lower = asset_name.to_lowercase();
    let (start, end) = release_version_range(&lower, &version)?;
    let mut out = String::with_capacity(lower.len());
    out.push_str(&lower[..start]);
    out.push('*');
    out.push_str(&lower[end..]);
    Some(out)
}

pub fn family_globs(asset_name: &str, release_tag: Option<&str>) -> BTreeSet<String> {
    let mut set = BTreeSet::new();
    if let Some(g) = derive_glob(asset_name) {
        set.insert(g);
    }
    if let Some(g) = tag_glob(asset_name, release_tag) {
        set.insert(g);
    }
    set
}

pub fn tag_stem(asset_name: &str, release_tag: Option<&str>) -> Option<String> {
    let g = tag_glob(asset_name, release_tag)?;
    let s = extract_base_stem(&g.replace('*', "-"));
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

fn version_major_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    // Rust regex has no lookbehind; capture boundary and match group 2 instead.
    R.get_or_init(|| Regex::new(r"(?i)(^|[^A-Za-z0-9])v?(\d+)\.\d+").unwrap())
}

pub fn version_major(name: &str) -> Option<i32> {
    version_major_re()
        .captures(name)
        .and_then(|c| c.get(2))
        .and_then(|m| m.as_str().parse::<i32>().ok())
}

fn version_segment_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    // Group 1 consumes optional trailing boundary so tail starts after it.
    R.get_or_init(|| Regex::new(r"(?i)[-_ ]v?\d+(?:\.\d+)+([-_. ]|$)").unwrap())
}

fn pre_release_prefix_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"(?i)^(beta|rc|alpha|dev|nightly|snapshot|pre|preview|m|milestone|pr)[.\-_]?\d+([-_. ]|$)")
            .unwrap()
    })
}

pub fn extract_variant(asset_name: &str, release_tag: Option<&str>) -> Option<String> {
    let without_ext = asset_name
        .rsplit_once('.')
        .map(|(a, _)| a)
        .unwrap_or(asset_name);
    // Keep index alignment per character for tag version range on withoutExt.
    let without_ext_lower: String = without_ext
        .chars()
        .map(|c| c.to_lowercase().next().unwrap_or(c))
        .collect();
    let tail_start = if let Some(tv) = tag_version(release_tag) {
        release_version_range(&without_ext_lower, &tv).map(|(_, end)| end)
    } else {
        None
    }
    .or_else(|| {
        version_segment_re().captures(without_ext).map(|c| {
            let whole = c.get(0).unwrap();
            let trail = c.get(1).map(|m| m.end() - m.start()).unwrap_or(0);
            whole.end() - trail
        })
    })?;

    if tail_start > without_ext.len() {
        return None;
    }
    let mut tail: String = without_ext[tail_start..]
        .trim_start_matches(['-', '_', ' ', '.'])
        .trim()
        .to_string();
    loop {
        let matched = pre_release_prefix_re().captures(&tail);
        match matched {
            Some(c) => {
                let whole = c.get(0).unwrap();
                let trail = c.get(2).map(|m| m.end() - m.start()).unwrap_or(0);
                let cut = whole.end() - trail;
                tail = tail[cut..]
                    .trim_start_matches(['-', '_', ' ', '.'])
                    .trim()
                    .to_string();
            }
            None => break,
        }
    }
    Some(tail)
}

pub fn resolve_preferred_asset<'a>(
    assets: &'a [ReleaseAsset],
    pinned_variant: Option<&str>,
    pinned_tokens: Option<&BTreeSet<String>>,
    pinned_glob: Option<&str>,
    release_tag: Option<&str>,
) -> Option<&'a ReleaseAsset> {
    if let Some(tokens) = pinned_tokens.filter(|t| !t.is_empty()) {
        if let Some(m) = assets.iter().find(|a| extract_tokens(&a.name) == *tokens) {
            return Some(m);
        }
    }
    if let Some(glob) = pinned_glob.map(str::trim).filter(|g| !g.is_empty()) {
        if let Some(m) = assets
            .iter()
            .find(|a| family_globs(&a.name, release_tag).contains(glob))
        {
            return Some(m);
        }
    }
    let target = pinned_variant.map(str::trim).filter(|s| !s.is_empty())?;
    assets.iter().find(|a| {
        extract_variant(&a.name, None)
            .map(|x| x.eq_ignore_ascii_case(target))
            .unwrap_or(false)
            || extract_variant(&a.name, release_tag)
                .map(|x| x.eq_ignore_ascii_case(target))
                .unwrap_or(false)
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariantFingerprint {
    pub variant: Option<String>,
    pub tokens: BTreeSet<String>,
    pub glob: Option<String>,
}

pub fn fingerprint_from_picked_asset(
    picked_asset_name: &str,
    sibling_asset_count: usize,
    release_tag: Option<&str>,
) -> Option<VariantFingerprint> {
    if sibling_asset_count <= 1 {
        return None;
    }
    let variant = extract_variant(picked_asset_name, release_tag).filter(|s| !s.is_empty());
    let tokens = extract_tokens(picked_asset_name);
    let glob = tag_glob(picked_asset_name, release_tag).or_else(|| derive_glob(picked_asset_name));
    if variant.is_none() && tokens.is_empty() && glob.is_none() {
        return None;
    }
    Some(VariantFingerprint {
        variant,
        tokens,
        glob,
    })
}

pub fn serialize_tokens(tokens: &BTreeSet<String>) -> Option<String> {
    if tokens.is_empty() {
        None
    } else {
        Some(tokens.iter().cloned().collect::<Vec<_>>().join("|"))
    }
}

pub fn deserialize_tokens(serialized: Option<&str>) -> BTreeSet<String> {
    serialized
        .unwrap_or("")
        .split('|')
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.to_string())
        .collect()
}

pub fn filter_by_package_flavor<'a>(
    assets: &'a [ReleaseAsset],
    tracked_package_name: &str,
) -> Vec<&'a ReleaseAsset> {
    if assets.is_empty() {
        return vec![];
    }
    let package_flavor_tokens: BTreeSet<String> = tracked_package_name
        .to_lowercase()
        .split('.')
        .filter(|s| !s.is_empty())
        .filter(|seg| in_flavor_tokens(seg))
        .map(canonical_flavor_token)
        .collect();

    if !package_flavor_tokens.is_empty() {
        let matching: Vec<&ReleaseAsset> = assets
            .iter()
            .filter(|a| {
                extract_tokens(&a.name)
                    .iter()
                    .map(|t| canonical_flavor_token(t))
                    .any(|t| package_flavor_tokens.contains(&t))
            })
            .collect();
        if !matching.is_empty() {
            return matching;
        }
        return assets.iter().collect();
    }

    let unflavoured: Vec<&ReleaseAsset> = assets
        .iter()
        .filter(|a| extract_tokens(&a.name).iter().all(|t| !in_flavor_tokens(t)))
        .collect();
    if !unflavoured.is_empty() {
        unflavoured
    } else {
        assets.iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stems_and_globs() {
        assert_eq!(
            extract_base_stem("Thunderbird-115.2.0-x64.exe"),
            "thunderbird"
        );
        assert_eq!(
            extract_base_stem("Thunderbird-115.2.0-win64.exe"),
            "thunderbirdwin64"
        );
        assert_eq!(
            tag_glob("app-4.4.25.apk", Some("auth-v4.4.25")),
            Some("app-*.apk".to_string())
        );
        assert_eq!(
            tag_glob("app-v4.4.25.apk", Some("v4.4.25")),
            Some("app-*.apk".to_string())
        );
        assert!(family_globs("app-4.4.25.apk", Some("v4.4.25")).contains("app-*.apk"));
        assert_eq!(version_major("godot.v4-editor.exe"), None);
        assert_eq!(version_major("Godot-4.0-editor.exe"), Some(4));
        assert_eq!(version_major("App-1.2.3.apk"), Some(1));
    }

    #[test]
    fn variant_extraction() {
        assert_eq!(
            extract_variant("App-1.2.3-fdroid.apk", None),
            Some("fdroid".to_string())
        );
        assert_eq!(
            extract_variant("App-1.2.3-x86_64.AppImage", None),
            Some("x86_64".to_string())
        );
        let tokens = extract_tokens("App-arm64-v8a-fdroid.apk");
        assert!(tokens.contains("arm64-v8a"));
        assert!(tokens.contains("fdroid"));
    }
}
