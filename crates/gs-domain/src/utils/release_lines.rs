use std::collections::BTreeMap;
use std::sync::OnceLock;

use regex::Regex;

use crate::models::Release;

fn version_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"\d+(?:[._]\d+)+").unwrap())
}
fn separators_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"[-_./@\s]+").unwrap())
}

const NOT_AN_APP: &[&str] = &[
    "v", "android", "ios", "desktop", "mobile", "windows", "win", "macos", "mac", "osx", "linux",
];

pub fn line_of(tag: &str) -> String {
    let lower = tag.to_lowercase();
    let prefix = match version_re().find(&lower) {
        Some(m) => &lower[..m.start()],
        None => {
            let idx = lower
                .find(|c: char| c.is_ascii_digit())
                .unwrap_or(lower.len());
            &lower[..idx]
        }
    };
    separators_re()
        .split(prefix)
        .filter(|part| !part.is_empty() && !NOT_AN_APP.contains(part))
        .collect::<Vec<_>>()
        .join("-")
}

pub fn is_multi_line(releases: &[Release]) -> bool {
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut groups: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for (i, r) in releases.iter().enumerate() {
        let line = line_of(&r.tag_name);
        groups
            .entry(line)
            .and_modify(|(min, max)| {
                if i < *min {
                    *min = i;
                }
                if i > *max {
                    *max = i;
                }
            })
            .or_insert((i, i));
    }
    for (min, max) in groups.values() {
        spans.push((*min, *max));
    }
    for i in 0..spans.len() {
        for j in (i + 1)..spans.len() {
            let (a, b) = spans[i];
            let (c, d) = spans[j];
            if a < d && c < b {
                return true;
            }
        }
    }
    false
}

pub fn same_line<'a>(
    releases: &'a [Release],
    anchor: &Release,
    history: &[Release],
) -> Vec<&'a Release> {
    if !is_multi_line(history) {
        return releases.iter().collect();
    }
    let line = line_of(&anchor.tag_name);
    releases
        .iter()
        .filter(|r| line_of(&r.tag_name) == line)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rel(tag: &str) -> Release {
        Release {
            id: 1,
            tag_name: tag.into(),
            name: tag.into(),
            body: String::new(),
            html_url: String::new(),
            draft: false,
            prerelease: false,
            created_at: String::new(),
            published_at: String::new(),
            assets: vec![],
            author_login: None,
            author_avatar: None,
        }
    }

    #[test]
    fn lines_and_multiline() {
        assert_eq!(line_of("auth-v4.4.25"), "auth");
        assert_eq!(line_of("v1.2.3"), "");
        assert_eq!(line_of("android-1.0.0"), "");
        let rels = vec![
            rel("auth-v4.4.25"),
            rel("locker-v1.0.0"),
            rel("auth-v4.4.26"),
        ];
        assert!(is_multi_line(&rels));
        let same = same_line(&rels, &rels[0], &rels);
        assert_eq!(same.len(), 2);

        let single = vec![rel("release-1.0"), rel("v1.1")];
        assert!(!is_multi_line(&single));
    }
}
