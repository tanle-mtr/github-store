//! Free, key-less translation engine tuned for both mainland-China and global networks.
//!
//! Provider chain (auto fallback):
//! 1. Optional user-configured LibreTranslate endpoint (self-hosted / own instance) if set.
//! 2. Microsoft Bing web translator (`cn.bing.com` / `www.bing.com` `ttranslatev3`) using the
//!    public 1-hour `params_AbusePreventionHelper` token scraped from the translator page.
//!    Verified live: mainland-direct HTTP 200, `usedLLM: true`, preserves `\n\n` paragraphs,
//!    returns `detectedLanguage`. No API key required.
//! 3. MyMemory official free API (`api.mymemory.translated.net/get`): key-less, ~5,000 chars/day
//!    anonymous quota, or ~50,000 chars/day when a user email is supplied via `de`.

use std::sync::Arc;
use std::time::{Duration, Instant};

use gs_domain::{DomainError, DomainResult};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio::sync::Mutex;

use crate::http::HttpContext;

const BROWSER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
/// Bing web endpoint accepts a few thousand characters per call; 1800 is conservative and safe.
const MAX_BING_CHUNK_CHARS: usize = 1800;
/// MyMemory free GET endpoint documents a 500-byte segment limit.
const MAX_MYMEMORY_CHUNK_CHARS: usize = 440;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranslateTarget {
    pub locale: String,
    pub bing_code: String,
    pub mymemory_code: String,
    pub libre_code: String,
    pub label_zh: String,
    pub label_en: String,
}

impl TranslateTarget {
    pub fn label(&self, is_zh: bool) -> String {
        if is_zh {
            self.label_zh.clone()
        } else {
            self.label_en.clone()
        }
    }
}

pub fn normalize_locale(raw: &str) -> String {
    let s = raw.trim();
    let cut = s.split(['.', '@']).next().unwrap_or(s).trim();
    let normalized = cut.replace('_', "-");
    if normalized.is_empty()
        || normalized.eq_ignore_ascii_case("c")
        || normalized.eq_ignore_ascii_case("posix")
    {
        "en-US".to_string()
    } else {
        normalized
    }
}

pub fn system_locale() -> String {
    sys_locale::get_locale()
        .map(|s| normalize_locale(&s))
        .unwrap_or_else(|| normalize_locale(&std::env::var("LANG").unwrap_or_default()))
}

pub fn target_for_locale(raw_locale: &str) -> TranslateTarget {
    let loc = normalize_locale(raw_locale);
    let lower = loc.to_lowercase();
    let lang = lower.split('-').next().unwrap_or("en");

    if lang == "zh" {
        let traditional = lower.contains("hant")
            || lower.ends_with("-tw")
            || lower.ends_with("-hk")
            || lower.ends_with("-mo");
        if traditional {
            return TranslateTarget {
                locale: loc,
                bing_code: "zh-Hant".into(),
                mymemory_code: "zh-TW".into(),
                libre_code: "zh".into(),
                label_zh: "繁體中文".into(),
                label_en: "Traditional Chinese".into(),
            };
        }
        return TranslateTarget {
            locale: loc,
            bing_code: "zh-Hans".into(),
            mymemory_code: "zh-CN".into(),
            libre_code: "zh".into(),
            label_zh: "简体中文".into(),
            label_en: "Simplified Chinese".into(),
        };
    }

    let (code, label_zh, label_en) = match lang {
        "en" => ("en", "英语", "English"),
        "ja" => ("ja", "日语", "Japanese"),
        "ko" => ("ko", "韩语", "Korean"),
        "fr" => ("fr", "法语", "French"),
        "de" => ("de", "德语", "German"),
        "es" => ("es", "西班牙语", "Spanish"),
        "ru" => ("ru", "俄语", "Russian"),
        "pt" => ("pt", "葡萄牙语", "Portuguese"),
        "it" => ("it", "意大利语", "Italian"),
        "vi" => ("vi", "越南语", "Vietnamese"),
        "th" => ("th", "泰语", "Thai"),
        "ar" => ("ar", "阿拉伯语", "Arabic"),
        "hi" => ("hi", "印地语", "Hindi"),
        "id" | "in" => ("id", "印尼语", "Indonesian"),
        "tr" => ("tr", "土耳其语", "Turkish"),
        "nl" => ("nl", "荷兰语", "Dutch"),
        "pl" => ("pl", "波兰语", "Polish"),
        "uk" => ("uk", "乌克兰语", "Ukrainian"),
        "sv" => ("sv", "瑞典语", "Swedish"),
        _ => {
            return TranslateTarget {
                locale: loc.clone(),
                bing_code: lang.to_string(),
                mymemory_code: loc.split('-').next().unwrap_or(lang).to_string(),
                libre_code: lang.to_string(),
                label_zh: loc.clone(),
                label_en: loc,
            }
        }
    };

    TranslateTarget {
        locale: loc,
        bing_code: code.into(),
        mymemory_code: code.into(),
        libre_code: code.into(),
        label_zh: label_zh.into(),
        label_en: label_en.into(),
    }
}

pub fn system_translate_target() -> TranslateTarget {
    target_for_locale(&system_locale())
}

/// Compare two language tags semantically (handles zh-Hans vs zh-CN as same family, zh-TW separate).
pub fn same_language(detected_source: &str, target_locale: &str) -> bool {
    fn group(s: &str) -> String {
        let n = s.trim().to_lowercase().replace('_', "-");
        if n.starts_with("zh") {
            if n.contains("hant") || n.ends_with("-tw") || n.ends_with("-hk") || n.ends_with("-mo")
            {
                "zh-hant".into()
            } else {
                "zh-hans".into()
            }
        } else {
            n.split('-').next().unwrap_or(&n).to_string()
        }
    }
    let a = group(detected_source);
    let b = group(target_locale);
    !a.is_empty() && a == b
}

/// SHA-256 based stable key for caching a piece of source text + provider config generation.
pub fn content_cache_key(text: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"gs-translate-v1\0");
    hasher.update(text.as_bytes());
    format!("{:x}", hasher.finalize())
}

#[derive(Debug, Clone)]
pub struct TranslationOutcome {
    pub text: String,
    pub provider: String,
    pub source_lang: String,
    pub skipped: bool,
}

struct BingSession {
    key: String,
    token: String,
    ig: String,
    iid: String,
    base: String,
    expires_at: Instant,
}

fn extract_between<'a>(haystack: &'a str, start_pat: &str, end_pat: &str) -> Option<&'a str> {
    let start = haystack.find(start_pat)? + start_pat.len();
    let rest = &haystack[start..];
    let end = rest.find(end_pat)?;
    Some(&rest[..end])
}

fn parse_bing_page(html: &str, base: &str) -> DomainResult<BingSession> {
    let ig = extract_between(html, "IG:\"", "\"")
        .or_else(|| extract_between(html, "IG=", "&"))
        .ok_or_else(|| DomainError::Parse("Bing page missing IG token".into()))?
        .to_string();
    let iid = extract_between(html, "data-iid=\"", "\"")
        .unwrap_or("SERP.5023")
        .to_string();
    let pos = html.find("params_AbusePreventionHelper").ok_or_else(|| {
        DomainError::Parse("Bing page missing AbusePreventionHelper params".into())
    })?;
    let tail = &html[pos..];
    let lbr = tail
        .find('[')
        .ok_or_else(|| DomainError::Parse("Bing params missing [".into()))?;
    let rbr = tail
        .find(']')
        .ok_or_else(|| DomainError::Parse("Bing params missing ]".into()))?;
    let arr: Value = serde_json::from_str(&tail[lbr..=rbr])
        .map_err(|e| DomainError::Parse(format!("Bing params JSON: {e}")))?;
    let key = arr
        .get(0)
        .and_then(|v| v.as_i64())
        .map(|n| n.to_string())
        .ok_or_else(|| DomainError::Parse("Bing key missing".into()))?;
    let token = arr
        .get(1)
        .and_then(|v| v.as_str())
        .ok_or_else(|| DomainError::Parse("Bing token missing".into()))?
        .to_string();
    let ttl_ms = arr
        .get(2)
        .and_then(|v| v.as_u64())
        .unwrap_or(3_600_000)
        .clamp(60_000, 3_600_000);
    let valid_ms = ttl_ms * 4 / 5;
    Ok(BingSession {
        key,
        token,
        ig,
        iid,
        base: base.to_string(),
        expires_at: Instant::now() + Duration::from_millis(valid_ms),
    })
}

/// Splits text into chunks of at most `max_chars` characters (char-safe), preferring to break
/// at newlines or spaces, and keeping delimiters attached so `chunks.concat() == text`.
pub fn split_preserving(text: &str, max_chars: usize) -> Vec<String> {
    let max_chars = max_chars.max(1);
    let total: Vec<char> = text.chars().collect();
    if total.len() <= max_chars {
        return vec![text.to_string()];
    }
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < total.len() {
        let end = (i + max_chars).min(total.len());
        if end == total.len() {
            out.push(total[i..end].iter().collect());
            break;
        }
        // Prefer last newline (include it), else last space (include it).
        let window = &total[i..end];
        let split_at = window
            .iter()
            .rposition(|c| *c == '\n')
            .map(|p| p + 1)
            .or_else(|| {
                window
                    .iter()
                    .rposition(|c| c.is_whitespace())
                    .map(|p| p + 1)
            })
            .filter(|p| *p > max_chars / 4)
            .unwrap_or(max_chars);
        out.push(total[i..i + split_at].iter().collect());
        i += split_at;
    }
    out
}

fn mymemory_lang(code_or_locale: &str) -> String {
    let l = code_or_locale.to_lowercase().replace('_', "-");
    if l.starts_with("zh") {
        if l.contains("hant") || l.ends_with("tw") || l.ends_with("hk") {
            "zh-TW".into()
        } else {
            "zh-CN".into()
        }
    } else {
        code_or_locale.to_string()
    }
}

pub struct TranslationService {
    http: Arc<HttpContext>,
    bing_session: Mutex<Option<BingSession>>,
}

impl TranslationService {
    pub fn new(http: Arc<HttpContext>) -> Arc<Self> {
        Arc::new(Self {
            http,
            bing_session: Mutex::new(None),
        })
    }

    async fn get_bing_session(&self, force_refresh: bool) -> DomainResult<BingSession> {
        let mut guard = self.bing_session.lock().await;
        if !force_refresh {
            if let Some(s) = guard.as_ref() {
                if s.expires_at > Instant::now() + Duration::from_secs(60) {
                    return Ok(BingSession {
                        key: s.key.clone(),
                        token: s.token.clone(),
                        ig: s.ig.clone(),
                        iid: s.iid.clone(),
                        base: s.base.clone(),
                        expires_at: s.expires_at,
                    });
                }
            }
        }
        let mut last_err = DomainError::Network("Bing session unavailable".into());
        // cn.bing.com works inside mainland China and globally; www.bing.com is global fallback.
        for base in ["https://cn.bing.com", "https://www.bing.com"] {
            let client = self.http.client();
            let res = tokio::time::timeout(Duration::from_secs(18), async {
                client
                    .get(format!("{base}/translator"))
                    .header(reqwest::header::USER_AGENT, BROWSER_UA)
                    .header(reqwest::header::ACCEPT_LANGUAGE, "zh-CN,zh;q=0.9,en;q=0.8")
                    .send()
                    .await
            })
            .await;
            let fetched = match res {
                Ok(Ok(resp)) if resp.status().is_success() => match resp.text().await {
                    Ok(html) => parse_bing_page(&html, base),
                    Err(e) => Err(DomainError::Network(e.to_string())),
                },
                Ok(Ok(resp)) => Err(DomainError::Network(format!(
                    "Bing translator page HTTP {}",
                    resp.status()
                ))),
                Ok(Err(e)) => Err(DomainError::Network(format!("Bing translator page: {e}"))),
                Err(_) => Err(DomainError::Timeout),
            };
            match fetched {
                Ok(s) => {
                    *guard = Some(BingSession {
                        key: s.key.clone(),
                        token: s.token.clone(),
                        ig: s.ig.clone(),
                        iid: s.iid.clone(),
                        base: s.base.clone(),
                        expires_at: s.expires_at,
                    });
                    return Ok(s);
                }
                Err(e) => last_err = e,
            }
        }
        Err(last_err)
    }

    async fn bing_chunk_once(
        &self,
        session: &BingSession,
        text: &str,
        target_bing: &str,
    ) -> DomainResult<(String, String)> {
        let url = format!(
            "{}/ttranslatev3?isVertical=1&IG={}&IID={}",
            session.base, session.ig, session.iid
        );
        let form = [
            ("fromLang", "auto-detect"),
            ("text", text),
            ("to", target_bing),
            ("token", session.token.as_str()),
            ("key", session.key.as_str()),
            ("tryFetchingGenderDebiasedTranslations", "true"),
        ];
        let client = self.http.client();
        let resp = client
            .post(&url)
            .header(reqwest::header::USER_AGENT, BROWSER_UA)
            .header(
                reqwest::header::REFERER,
                format!("{}/translator", session.base),
            )
            .header(reqwest::header::ORIGIN, session.base.as_str())
            .form(&form)
            .timeout(Duration::from_secs(25))
            .send()
            .await
            .map_err(|e| DomainError::Network(format!("Bing translate request: {e}")))?;
        let status = resp.status();
        if !status.is_success() {
            return Err(DomainError::Network(format!(
                "Bing translate HTTP {status}"
            )));
        }
        let body = resp
            .text()
            .await
            .map_err(|e| DomainError::Network(e.to_string()))?;
        if body.contains("\"ShowCaptcha\":true") {
            return Err(DomainError::RateLimited {
                retry_after_secs: Some(60),
            });
        }
        let val: Value = serde_json::from_str(&body)
            .map_err(|e| DomainError::Parse(format!("Bing translate non-JSON response: {e}")))?;
        let arr = val.as_array().ok_or_else(|| {
            DomainError::Parse(format!(
                "Bing unexpected payload: {}",
                body.chars().take(120).collect::<String>()
            ))
        })?;
        let mut out_text = String::new();
        let mut src_lang = String::new();
        for item in arr {
            if let Some(t) = item
                .get("translations")
                .and_then(|v| v.get(0))
                .and_then(|v| v.get("text"))
                .and_then(|v| v.as_str())
            {
                if !out_text.is_empty() {
                    out_text.push('\n');
                }
                out_text.push_str(t);
            }
            if src_lang.is_empty() {
                if let Some(s) = item
                    .get("detectedLanguage")
                    .and_then(|v| v.get("language"))
                    .and_then(|v| v.as_str())
                {
                    src_lang = s.to_string();
                }
            }
        }
        if out_text.is_empty() {
            return Err(DomainError::Parse("Bing returned empty translation".into()));
        }
        Ok((out_text, src_lang))
    }

    pub async fn translate_bing(
        &self,
        text: &str,
        target: &TranslateTarget,
    ) -> DomainResult<TranslationOutcome> {
        let pieces = split_preserving(text, MAX_BING_CHUNK_CHARS);
        let mut final_text = String::new();
        let mut source_lang = String::new();
        let mut used_session: Option<BingSession> = None;

        for piece in &pieces {
            if piece.trim().is_empty() {
                final_text.push_str(piece);
                continue;
            }
            let mut session = self.get_bing_session(false).await?;
            let mut attempt = self
                .bing_chunk_once(&session, piece, &target.bing_code)
                .await;
            if attempt.is_err() {
                // Refresh session token once and retry.
                session = self.get_bing_session(true).await?;
                attempt = self
                    .bing_chunk_once(&session, piece, &target.bing_code)
                    .await;
            }
            let (t, src) = attempt?;
            if source_lang.is_empty() {
                source_lang = src;
            }
            final_text.push_str(&t);
            used_session = Some(session);
            if pieces.len() > 1 {
                tokio::time::sleep(Duration::from_millis(60)).await;
            }
        }
        drop(used_session);

        let skipped = !source_lang.is_empty() && same_language(&source_lang, &target.locale);
        Ok(TranslationOutcome {
            text: if skipped {
                text.to_string()
            } else {
                final_text
            },
            provider: "Bing (免费 LLM 增强)".to_string(),
            source_lang,
            skipped,
        })
    }

    pub async fn translate_mymemory(
        &self,
        text: &str,
        source_hint: &str,
        target: &TranslateTarget,
        email: &str,
    ) -> DomainResult<TranslationOutcome> {
        let pieces = split_preserving(text, MAX_MYMEMORY_CHUNK_CHARS);
        let mut out = String::new();
        let mut detected_source = String::new();
        let src_code = if source_hint.trim().is_empty() {
            "en"
        } else {
            source_hint
        };
        let langpair = format!("{}|{}", mymemory_lang(src_code), target.mymemory_code);

        for piece in &pieces {
            if piece.trim().is_empty() {
                out.push_str(piece);
                continue;
            }
            let client = self.http.client();
            let mut query: Vec<(&str, &str)> =
                vec![("q", piece.as_str()), ("langpair", langpair.as_str())];
            if !email.trim().is_empty() {
                query.push(("de", email.trim()));
            }
            let resp = client
                .get("https://api.mymemory.translated.net/get")
                .query(&query)
                .header(reqwest::header::USER_AGENT, USER_AGENT_SAFE)
                .timeout(Duration::from_secs(20))
                .send()
                .await
                .map_err(|e| DomainError::Network(format!("MyMemory request: {e}")))?;
            if !resp.status().is_success() {
                return Err(DomainError::Network(format!(
                    "MyMemory HTTP {}",
                    resp.status()
                )));
            }
            let val: Value = resp
                .json()
                .await
                .map_err(|e| DomainError::Parse(e.to_string()))?;
            let status_code = val
                .get("responseStatus")
                .and_then(|v| {
                    v.as_i64()
                        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
                })
                .unwrap_or(0);
            let t = val
                .get("responseData")
                .and_then(|v| v.get("translatedText"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if status_code != 200 || t.starts_with("MYMEMORY WARNING") {
                return Err(DomainError::RateLimited {
                    retry_after_secs: None,
                });
            }
            if detected_source.is_empty() {
                if let Some(s) = val
                    .get("matches")
                    .and_then(|m| m.get(0))
                    .and_then(|m| m.get("source"))
                    .and_then(|v| v.as_str())
                {
                    detected_source = s.to_string();
                }
            }
            out.push_str(t);
            if pieces.len() > 1 {
                tokio::time::sleep(Duration::from_millis(120)).await;
            }
        }
        if out.is_empty() {
            return Err(DomainError::Parse("MyMemory empty response".into()));
        }
        let skipped =
            !detected_source.is_empty() && same_language(&detected_source, &target.locale);
        Ok(TranslationOutcome {
            text: if skipped { text.to_string() } else { out },
            provider: "MyMemory (官方免费)".to_string(),
            source_lang: detected_source,
            skipped,
        })
    }

    pub async fn translate_libre(
        &self,
        text: &str,
        target: &TranslateTarget,
        base_url: &str,
    ) -> DomainResult<TranslationOutcome> {
        let trimmed = base_url.trim().trim_end_matches('/');
        let endpoint = if trimmed.ends_with("/translate") {
            trimmed.to_string()
        } else {
            format!("{trimmed}/translate")
        };
        let body = serde_json::json!({
            "q": text,
            "source": "auto",
            "target": target.libre_code,
            "format": "text",
        });
        let resp = self
            .http
            .client()
            .post(&endpoint)
            .json(&body)
            .timeout(Duration::from_secs(25))
            .send()
            .await
            .map_err(|e| DomainError::Network(format!("LibreTranslate request: {e}")))?;
        if !resp.status().is_success() {
            return Err(DomainError::Network(format!(
                "LibreTranslate HTTP {}",
                resp.status()
            )));
        }
        let val: Value = resp
            .json()
            .await
            .map_err(|e| DomainError::Parse(e.to_string()))?;
        let t = val
            .get("translatedText")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if t.is_empty() {
            return Err(DomainError::Parse(
                "LibreTranslate missing translatedText".into(),
            ));
        }
        Ok(TranslationOutcome {
            text: t.to_string(),
            provider: "LibreTranslate (自定义)".to_string(),
            source_lang: String::new(),
            skipped: false,
        })
    }

    /// Full auto-fallback chain. Never touches the OS proxy (uses HttpContext client).
    pub async fn translate_text(
        &self,
        text: &str,
        target: &TranslateTarget,
        libre_url: &str,
        my_email: &str,
    ) -> DomainResult<TranslationOutcome> {
        if text.trim().is_empty() {
            return Ok(TranslationOutcome {
                text: text.to_string(),
                provider: "skip".into(),
                source_lang: String::new(),
                skipped: true,
            });
        }

        if !libre_url.trim().is_empty() {
            if let Ok(res) = self.translate_libre(text, target, libre_url).await {
                return Ok(res);
            }
        }

        match self.translate_bing(text, target).await {
            Ok(res) => return Ok(res),
            Err(e) => {
                log::info!("Bing free translation failed, falling back to MyMemory: {e}");
            }
        }

        let src_hint = "en";
        self.translate_mymemory(text, src_hint, target, my_email)
            .await
    }
}

const USER_AGENT_SAFE: &str = BROWSER_UA;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locale_mapping_and_chinese_variants() {
        assert_eq!(normalize_locale("zh_CN.UTF-8"), "zh-CN");
        assert_eq!(normalize_locale("C"), "en-US");
        assert_eq!(target_for_locale("zh-CN").bing_code, "zh-Hans");
        assert_eq!(target_for_locale("zh_TW.Big5").bing_code, "zh-Hant");
        assert_eq!(target_for_locale("zh_HK").mymemory_code, "zh-TW");
        assert_eq!(target_for_locale("ja_JP.UTF-8").bing_code, "ja");
        assert_eq!(target_for_locale("en_US").bing_code, "en");
        assert_eq!(target_for_locale("fr-FR").mymemory_code, "fr");
    }

    #[test]
    fn same_language_semantics() {
        assert!(same_language("en", "en-US"));
        assert!(same_language("zh-Hans", "zh-CN"));
        assert!(!same_language("en", "zh-CN"));
        assert!(!same_language("zh-Hant", "zh-CN"));
        assert!(!same_language("zh-CN", "zh-Hant"));
        assert!(same_language("zh-TW", "zh-Hant"));
    }

    #[test]
    fn split_preserving_roundtrip_and_limits() {
        let text = "Hello world! This is a test.\n\n".repeat(120);
        for max_chars in [50usize, 200, 440, 1800] {
            let chunks = split_preserving(&text, max_chars);
            assert!(chunks.iter().all(|c| c.chars().count() <= max_chars));
            assert_eq!(chunks.concat(), text);
        }
        assert_eq!(split_preserving("短文本", 10), vec!["短文本".to_string()]);
    }

    #[test]
    fn parse_synthetic_bing_html() {
        let html = r#"<html><head><script>var params_AbusePreventionHelper = [1798371590454,"Tok_abc-123",3600000];</script></head><body data-iid="SERP.5023"><div IG="1A2B3C4D5E"></div></body></html>"#;
        // Our extractor expects IG:"..." format; include both forms in fixture to verify primary path.
        let html2 = html.replace("IG=\"1A2B3C4D5E\"", "x IG:\"1A2B3C4D5E\" y");
        let s = parse_bing_page(&html2, "https://cn.bing.com").expect("parse ok");
        assert_eq!(s.key, "1798371590454");
        assert_eq!(s.token, "Tok_abc-123");
        assert_eq!(s.ig, "1A2B3C4D5E");
        assert_eq!(s.iid, "SERP.5023");
        assert_eq!(s.base, "https://cn.bing.com");
        assert!(s.expires_at > Instant::now() + Duration::from_secs(2700));
    }

    #[test]
    fn cache_key_is_deterministic() {
        assert_eq!(content_cache_key("abc"), content_cache_key("abc"));
        assert_ne!(content_cache_key("abc"), content_cache_key("abd"));
    }
}
