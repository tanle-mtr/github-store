//! Discovery, interest-profile and custom-board algorithms.
//!
//! Ported in spirit from xiaogit (MIT, bigww41/xiaogit) into pure Rust so the
//! native desktop app can offer personalised discovery while keeping all user
//! data local and under explicit privacy toggles.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::RepoSummary;

/// Activity record stored locally in SQLite. Only written when recording is enabled.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivityEvent {
    pub id: i64,
    pub repo_key: String,
    pub event_type: String,
    pub tags: Vec<String>,
    pub seconds: u64,
    pub at_ms: i64,
}

/// One derived interest topic with its evidence score.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InterestEvidence {
    pub tag: String,
    pub score: f64,
    pub notes: Vec<String>,
    pub projects: Vec<String>,
    pub explicit: bool,
    pub ai_weight: f64,
}

/// Ranking weights: (interest affinity, popularity, discovery bonus).
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct RankWeights {
    pub interest: f64,
    pub popularity: f64,
    pub discovery: f64,
}

impl Default for RankWeights {
    fn default() -> Self {
        Self {
            interest: 55.0,
            popularity: 30.0,
            discovery: 15.0,
        }
    }
}

/// Normalises a topic tag to lowercase alphanumeric plus `-`/`_`.
pub fn valid_tag(tag: &str) -> Option<String> {
    let t = tag.trim().to_lowercase();
    if t.is_empty() || t.len() > 40 {
        return None;
    }
    if !t
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return None;
    }
    Some(t)
}

/// Derives the single main topic for a repository from its topics or language.
pub fn main_topic(repo: &RepoSummary) -> Option<String> {
    for t in &repo.topics {
        if let Some(n) = valid_tag(t) {
            return Some(n);
        }
    }
    if let Some(lang) = &repo.language {
        return valid_tag(lang);
    }
    None
}

/// Computes the local interest profile from recorded events, pinned tags,
/// favourites, removed tags and optional AI-adjusted weights.
///
/// Uses a 7-day half-life (`2^(-age / 604800000)`) over a 30-day window,
/// mirroring xiaogit's evidence model:
/// - pinned tag: +9 (explicit)
/// - explicit tag event within 7 days: +3 * decay (explicit)
/// - favourite: +6 (explicit), like: +4 (explicit)
/// - deep read (>10s): +min(3, seconds/15) * decay
/// - visited source: +2 * decay
/// - a topic needs explicit evidence or >= 2 distinct projects to survive
pub fn interest_evidence(
    events: &[ActivityEvent],
    pinned_tags: &[String],
    removed_tags: &[String],
    now_ms: i64,
    personalization_enabled: bool,
) -> Vec<InterestEvidence> {
    if !personalization_enabled {
        return Vec::new();
    }
    let removed: HashSet<String> = removed_tags.iter().filter_map(|t| valid_tag(t)).collect();
    let mut map: HashMap<String, InterestEvidence> = HashMap::new();
    let half_life_ms = 604_800_000i64;
    let window_ms = 30 * 86_400_000i64;

    fn entry<'a>(
        map: &'a mut HashMap<String, InterestEvidence>,
        tag: &str,
    ) -> &'a mut InterestEvidence {
        map.entry(tag.to_string())
            .or_insert_with(|| InterestEvidence {
                tag: tag.to_string(),
                score: 0.0,
                notes: Vec::new(),
                projects: Vec::new(),
                explicit: false,
                ai_weight: 0.0,
            })
    }

    for pin in pinned_tags {
        if let Some(tag) = valid_tag(pin) {
            if removed.contains(&tag) {
                continue;
            }
            let e = entry(&mut map, &tag);
            e.explicit = true;
            e.score += 9.0;
            if !e.notes.iter().any(|n| n == "pinned") {
                e.notes.push("pinned".into());
            }
        }
    }

    for ev in events {
        let age = (now_ms - ev.at_ms).max(0);
        if age > window_ms || ev.event_type != "tag" || age > half_life_ms {
            continue;
        }
        let decay = 2f64.powf(-(age as f64) / (half_life_ms as f64));
        if let Some(tag) = ev.tags.first().and_then(|t| valid_tag(t)) {
            if !removed.contains(&tag) {
                let e = entry(&mut map, &tag);
                e.explicit = true;
                e.score += 3.0 * decay;
                if !e.notes.iter().any(|n| n == "tag") {
                    e.notes.push("tag".into());
                }
            }
        }
    }

    // Base evidence from pinned tags and tag events; repository-derived
    // evidence is added by `interest_evidence_with_repos` which has the repo map.
    let mut out: Vec<InterestEvidence> = map
        .into_values()
        .filter(|e| !removed.contains(&e.tag))
        .collect();
    out.sort_by(|a, b| b.score.total_cmp(&a.score));
    out
}

/// Full interest profile that resolves repository keys to their main topics.
pub fn interest_evidence_with_repos(
    events: &[ActivityEvent],
    repos: &HashMap<String, RepoSummary>,
    pinned_tags: &[String],
    favourite_keys: &HashSet<String>,
    liked_keys: &HashSet<String>,
    removed_tags: &[String],
    ai_rules: &HashMap<String, f64>,
    now_ms: i64,
    personalization_enabled: bool,
) -> Vec<InterestEvidence> {
    let mut base = interest_evidence(
        events,
        pinned_tags,
        removed_tags,
        now_ms,
        personalization_enabled,
    );
    if !personalization_enabled {
        return base;
    }
    let half_life_ms = 604_800_000i64;
    let window_ms = 30 * 86_400_000i64;
    let mut recent: HashMap<String, (u64, bool, f64)> = HashMap::new();
    for ev in events {
        let age = (now_ms - ev.at_ms).max(0);
        if age > window_ms || ev.repo_key.is_empty() {
            continue;
        }
        let decay = 2f64.powf(-(age as f64) / (half_life_ms as f64));
        let rec = recent.entry(ev.repo_key.clone()).or_insert((0, false, 0.0));
        match ev.event_type.as_str() {
            "read" if ev.seconds >= 10 => rec.0 += ev.seconds,
            "source" => rec.1 = true,
            _ => {}
        }
        rec.2 = rec.2.max(decay);
    }

    let mut map: HashMap<String, InterestEvidence> =
        base.drain(..).map(|e| (e.tag.clone(), e)).collect();
    let mut keys: HashSet<String> = favourite_keys.clone();
    keys.extend(liked_keys.iter().cloned());
    keys.extend(recent.keys().cloned());

    let removed: HashSet<String> = removed_tags.iter().filter_map(|t| valid_tag(t)).collect();

    for key in keys {
        let Some(repo) = repos.get(&key) else {
            continue;
        };
        let Some(tag) = main_topic(repo) else {
            continue;
        };
        if removed.contains(&tag) {
            continue;
        }
        let saved = favourite_keys.contains(&key);
        let liked = liked_keys.contains(&key);
        let r = recent.get(&key);
        if !saved && !liked && !r.is_some_and(|v| v.0 > 0 || v.1) {
            continue;
        }
        let e = map.entry(tag.clone()).or_insert_with(|| InterestEvidence {
            tag: tag.clone(),
            score: 0.0,
            notes: Vec::new(),
            projects: Vec::new(),
            explicit: false,
            ai_weight: 0.0,
        });
        let mut notes = Vec::new();
        if saved {
            e.score += 6.0;
            e.explicit = true;
            notes.push("favourite".to_string());
        }
        if liked {
            e.score += 4.0;
            e.explicit = true;
            notes.push("like".to_string());
        }
        if let Some((reads, source, decay)) = r {
            if *reads > 0 {
                e.score += ((*reads as f64) / 15.0).min(3.0) * decay;
                notes.push(format!("read {reads}s"));
            }
            if *source {
                e.score += 2.0 * decay;
                notes.push("source".to_string());
            }
        }
        if !e.projects.contains(&key) {
            e.projects.push(key.clone());
        }
        if !notes.is_empty() {
            e.notes.push(format!("{} · {key}", notes.join("、")));
        }
    }

    // Apply AI weight adjustments to the completed evidence scores.
    for (tag, e) in map.iter_mut() {
        if let Some(&ai) = ai_rules.get(tag) {
            let clamped = ai.clamp(-6.0, 6.0);
            let delta = (-0.5 * e.score).max((0.5 * e.score).min(clamped));
            e.ai_weight = delta;
            e.score += delta;
        }
    }

    let mut out: Vec<InterestEvidence> = map
        .into_values()
        .filter(|e| {
            !removed.contains(&e.tag) && (e.explicit || e.projects.len() >= 2) && e.score > 0.0
        })
        .collect();
    out.sort_by(|a, b| b.score.total_cmp(&a.score));
    out
}

pub fn profile_pairs(evidence: &[InterestEvidence]) -> Vec<(String, f64)> {
    evidence.iter().map(|e| (e.tag.clone(), e.score)).collect()
}

/// Personalised repository ranking (xiaogit-compatible formula).
pub fn sort_projects(
    items: Vec<RepoSummary>,
    weights: RankWeights,
    interests: &[(String, f64)],
    round: u32,
    history: &[String],
    opens: &[String],
    follows: &[String],
    hide: &HashSet<String>,
) -> Vec<RepoSummary> {
    let p: HashMap<&str, f64> = interests.iter().map(|(t, s)| (t.as_str(), *s)).collect();
    let seen: HashSet<&str> = history.iter().take(50).map(|s| s.as_str()).collect();
    let mut opened: HashMap<&str, u32> = HashMap::new();
    for id in opens {
        *opened.entry(id.as_str()).or_insert(0) += 1;
    }
    let mut scored: Vec<(RepoSummary, f64)> = items
        .into_iter()
        .filter(|r| !hide.contains(&r.full_name))
        .map(|r| {
            let tags = facets(&r);
            let matches: Vec<f64> = tags
                .iter()
                .map(|t| p.get(t.as_str()).copied().unwrap_or(0.0))
                .collect();
            let affinity = matches.iter().map(|n| n.tanh()).sum::<f64>()
                / (matches.iter().filter(|&&n| n != 0.0).count() as f64)
                    .sqrt()
                    .max(1.0);
            let fresh = matches.iter().all(|&n| n <= 0.0) && !seen.contains(r.full_name.as_str());
            let tie = fnv1a(&r.full_name, round);
            let follow_bonus = follows
                .iter()
                .any(|f| r.full_name.starts_with(&format!("{f}/")));
            let score = weights.interest * affinity
                + (weights.popularity * (1.0 + r.stars as f64).log10()) / 6.0
                + weights.discovery * if fresh { 0.35 } else { 0.0 }
                + if round > 0 {
                    (tie as f64 / u32::MAX as f64) * (15.0 + weights.discovery)
                } else {
                    0.0
                }
                + if follow_bonus { 18.0 } else { 0.0 }
                - if seen.contains(r.full_name.as_str()) {
                    40.0
                } else {
                    0.0
                }
                - opened
                    .get(r.full_name.as_str())
                    .copied()
                    .unwrap_or(0)
                    .min(5) as f64
                    * 5.0;
            (r, score)
        })
        .collect();
    scored.sort_by(|a, b| b.1.total_cmp(&a.1));
    scored.into_iter().map(|(r, _)| r).collect()
}

fn fnv1a(text: &str, seed: u32) -> u32 {
    let mut h = 2166136261u32 ^ seed;
    for b in text.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(16777619);
    }
    h
}

/// Tags used for affinity matching: repository topics plus its main language.
pub fn facets(repo: &RepoSummary) -> Vec<String> {
    let mut out = Vec::new();
    for t in &repo.topics {
        if let Some(n) = valid_tag(t) {
            if !out.contains(&n) {
                out.push(n);
            }
        }
    }
    if let Some(lang) = &repo.language {
        if let Some(n) = valid_tag(lang) {
            if !out.contains(&n) {
                out.push(n);
            }
        }
    }
    out
}

/// Custom discovery board rule (importable/exportable as JSON).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomBoardRule {
    pub name: String,
    #[serde(default)]
    pub query: String,
    #[serde(default)]
    pub lang: String,
    #[serde(default)]
    pub days: u32,
    #[serde(default)]
    pub stars: u64,
    #[serde(default = "default_popularity")]
    pub popularity: u32,
    #[serde(default)]
    pub boost: Vec<String>,
}

fn default_popularity() -> u32 {
    60
}

impl CustomBoardRule {
    pub fn sanitize(mut self) -> Self {
        self.name = self.name.trim().chars().take(24).collect();
        self.query = self
            .query
            .trim()
            .chars()
            .take(75)
            .filter(|c| c.is_alphanumeric() || " #+_.:-".contains(*c))
            .collect();
        self.lang = self
            .lang
            .trim()
            .chars()
            .take(18)
            .filter(|c| c.is_ascii_alphanumeric() || "#+.-".contains(*c))
            .collect();
        self.days = self.days.min(3650);
        self.stars = self.stars.min(9_999_999);
        self.popularity = self.popularity.min(100);
        self.boost = self
            .boost
            .iter()
            .map(|s| s.trim().to_lowercase().chars().take(24).collect::<String>())
            .filter(|s| !s.is_empty())
            .take(8)
            .collect();
        self.boost.dedup();
        self
    }

    /// Generates a GitHub Search query string from the rule.
    pub fn search_query(&self, now_ms: i64) -> String {
        let mut parts = Vec::new();
        if !self.query.is_empty() {
            parts.push(self.query.clone());
        }
        if !self.lang.is_empty() {
            parts.push(format!("language:{}", self.lang));
        }
        if self.days > 0 {
            let since = chrono::DateTime::from_timestamp_millis(now_ms)
                .unwrap_or_else(chrono::Utc::now)
                - chrono::Duration::days(self.days as i64);
            parts.push(format!("created:>={}", since.format("%Y-%m-%d")));
        }
        if self.stars > 0 {
            parts.push(format!("stars:>={}", self.stars));
        }
        parts.join(" ")
    }

    /// Ranks candidate repositories by popularity and keyword boost hits.
    pub fn rank(&self, mut items: Vec<RepoSummary>) -> Vec<RepoSummary> {
        let boost: Vec<String> = self.boost.iter().map(|b| b.to_lowercase()).collect();
        items.sort_by(|a, b| {
            let sa = self.score(a, &boost);
            let sb = self.score(b, &boost);
            sb.total_cmp(&sa).then_with(|| b.stars.cmp(&a.stars))
        });
        items
    }

    fn score(&self, r: &RepoSummary, boost: &[String]) -> f64 {
        let text = format!(
            "{} {} {}",
            r.full_name.to_lowercase(),
            r.description.to_lowercase(),
            r.topics.join(" ").to_lowercase()
        );
        let hits = boost.iter().filter(|b| text.contains(b.as_str())).count();
        (self.popularity as f64 * (1.0 + r.stars as f64).log10()) / 6.0
            + ((100 - self.popularity) as f64 * hits as f64) / boost.len().max(1) as f64
    }
}

/// Extracts a safe JSON object substring from a model response.
pub fn parse_ai_json_object(raw: &str) -> Option<Value> {
    let start = raw.find('{')?;
    let end = raw.rfind('}')?;
    if end <= start {
        return None;
    }
    serde_json::from_str(&raw[start..=end]).ok()
}

/// Sanitises AI-extracted GitHub search keywords (1-2 ASCII words).
pub fn sanitize_search_keywords(raw: &str) -> Option<String> {
    let cleaned: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == ' ' || *c == '-')
        .collect();
    let words: Vec<&str> = cleaned.split_whitespace().take(2).collect();
    if words.is_empty() {
        return None;
    }
    let out = words.join(" ");
    if out.is_empty() || out.len() > 60 {
        return None;
    }
    Some(out)
}

/// Builds the Chinese Agent installation handoff prompt for a repository.
pub fn agent_install_prompt(repo_url: &str, zh: bool) -> String {
    if zh {
        format!(
            "请帮我在本机安装并验证 {repo_url} 。先阅读 README 和官方安装说明，检查我的系统和依赖，选择适合的安装方式。优先使用独立目录或隔离环境，保留已有文件。涉及管理员权限、密钥或覆盖数据时先向我确认。安装后请做一次最小运行测试，告诉我如何使用和卸载。如果项目不支持本机安装，请说明原因和可用方案。"
        )
    } else {
        format!(
            "Please install and verify {repo_url} on my machine. Read the README and official install docs first, check my OS and dependencies, and choose a suitable isolated installation method preserving existing files. Ask before elevating privileges, handling secrets, or overwriting data. Run a minimal smoke test afterwards and tell me how to use and uninstall it. If installation is unsupported, explain why and suggest alternatives."
        )
    }
}

/// Exports a self-contained recommendation script snippet (local interest snapshot).
pub fn recommendation_script(weights: RankWeights, interests: &[(String, f64)]) -> String {
    let config = serde_json::json!({
        "weights": weights,
        "interests": interests,
    });
    format!(
        "// GitHub Store Rust · local interest snapshot (no secrets, no browsing log)\n\
         export const rules = {};\n\
         export default function scoreTag(tag) {{\n\
         \x20 const hit = rules.interests.find(([t]) => t === tag);\n\
         \x20 return hit ? Math.tanh(hit[1] / 6.0) * rules.weights.interest : 0;\n\
         }}\n",
        serde_json::to_string_pretty(&config).unwrap_or_default()
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ForgeKind, Platform};
    use std::collections::BTreeMap;

    fn mk_repo(name: &str, stars: u64, lang: &str, topics: &[&str]) -> RepoSummary {
        RepoSummary {
            id: 1,
            raw_id: 1,
            host: "github.com".into(),
            forge: ForgeKind::GitHub,
            name: name.into(),
            owner: "org".into(),
            full_name: format!("org/{name}"),
            description: String::new(),
            html_url: format!("https://github.com/org/{name}"),
            avatar_url: String::new(),
            default_branch: "main".into(),
            stars,
            forks: 0,
            open_issues: 0,
            language: Some(lang.into()),
            license: None,
            topics: topics.iter().map(|s| s.to_string()).collect(),
            downloads: 0,
            daily_stars: 0,
            trending_score: 0.0,
            popularity_score: 0.0,
            updated_at: None,
            latest_release_tag: None,
            latest_release_date: None,
            has_installers: vec![Platform::Windows],
            platform_tags: BTreeMap::new(),
            rating_avg: None,
            rating_count: 0,
            is_favourite: false,
            is_installed: false,
        }
    }

    fn ev(kind: &str, key: &str, age_days: i64, seconds: u64, tag: &str) -> ActivityEvent {
        ActivityEvent {
            id: 1,
            repo_key: key.into(),
            event_type: kind.into(),
            tags: if tag.is_empty() {
                vec![]
            } else {
                vec![tag.into()]
            },
            seconds,
            at_ms: 1_800_000_000_000 - age_days * 86_400_000,
        }
    }

    #[test]
    fn half_life_decays_interest_scores() {
        let now = 1_800_000_000_000;
        let events = vec![
            ev("read", "org/a", 0, 60, ""),
            ev("read", "org/b", 7, 60, ""),
        ];
        let mut repos = HashMap::new();
        repos.insert("org/a".into(), mk_repo("a", 100, "Rust", &["cli"]));
        repos.insert("org/b".into(), mk_repo("b", 100, "Rust", &["cli"]));
        let out = interest_evidence_with_repos(
            &events,
            &repos,
            &[],
            &HashSet::new(),
            &HashSet::new(),
            &[],
            &HashMap::new(),
            now,
            true,
        );
        let cli = out.iter().find(|e| e.tag == "cli").unwrap();
        assert!(cli.score > 0.0);
        assert_eq!(cli.projects.len(), 2);
        // 7-day-old identical read scores exactly half of a fresh read (half-life = 7d).
        let fresh_only = interest_evidence_with_repos(
            &events[..1],
            &repos,
            &[],
            &HashSet::new(),
            &HashSet::new(),
            &[],
            &HashMap::new(),
            now,
            true,
        );
        let old_only = interest_evidence_with_repos(
            &events[1..],
            &repos,
            &[],
            &HashSet::new(),
            &HashSet::new(),
            &[],
            &HashMap::new(),
            now,
            true,
        );
        let sf = fresh_only.iter().find(|e| e.tag == "cli").unwrap().score;
        let so = old_only.iter().find(|e| e.tag == "cli").unwrap().score;
        assert!(
            (so - sf * 0.5).abs() < 0.01,
            "half-life mismatch: {so} vs {}",
            sf * 0.5
        );
        let disabled = interest_evidence_with_repos(
            &events,
            &repos,
            &[],
            &HashSet::new(),
            &HashSet::new(),
            &[],
            &HashMap::new(),
            now,
            false,
        );
        assert!(disabled.is_empty());
    }

    #[test]
    fn personalised_ranking_prefers_matching_interest() {
        let a = mk_repo("a", 1000, "Rust", &["cli"]);
        let b = mk_repo("b", 2000, "Java", &["enterprise"]);
        let ranked = sort_projects(
            vec![b, a],
            RankWeights::default(),
            &[("rust".into(), 9.0), ("cli".into(), 6.0)],
            0,
            &[],
            &[],
            &[],
            &HashSet::new(),
        );
        assert_eq!(ranked[0].full_name, "org/a");
    }

    #[test]
    fn custom_board_query_and_rank() {
        let r = CustomBoardRule {
            name: "离线笔记".into(),
            query: "notes".into(),
            lang: "rust".into(),
            days: 30,
            stars: 500,
            popularity: 50,
            boost: vec!["offline".into(), "markdown".into()],
        }
        .sanitize();
        let q = r.search_query(1_800_000_000_000);
        assert!(q.contains("notes"));
        assert!(q.contains("language:rust"));
        assert!(q.contains("stars:>=500"));
        assert!(q.contains("created:>="));
        let mut a = mk_repo("a", 1000, "Rust", &["offline"]);
        a.description = "offline notes".into();
        let b = mk_repo("b", 5000, "Rust", &[]);
        let ranked = r.rank(vec![b, a]);
        assert_eq!(ranked[0].full_name, "org/a");
    }

    #[test]
    fn parses_ai_json_and_keywords() {
        let obj = parse_ai_json_object("```json\n{\"rust\": 4.5, \"cli\": -2}\n```").unwrap();
        assert_eq!(obj["rust"], 4.5);
        assert_eq!(
            sanitize_search_keywords("offline note-taking").as_deref(),
            Some("offline note-taking")
        );
        assert_eq!(sanitize_search_keywords("!!!").is_none(), true);
    }

    #[test]
    fn agent_prompt_contains_repo_url() {
        let p = agent_install_prompt("https://github.com/neovim/neovim", true);
        assert!(p.contains("https://github.com/neovim/neovim"));
        assert!(p.contains("README"));
    }
}
