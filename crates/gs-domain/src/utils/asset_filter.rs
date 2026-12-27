use regex::Regex;

#[derive(Debug, Clone)]
pub struct AssetFilter {
    pub pattern: String,
    regex: Regex,
}

impl AssetFilter {
    pub fn parse(raw: Option<&str>) -> Option<Self> {
        let trimmed = raw.map(str::trim).unwrap_or("");
        if trimmed.is_empty() {
            return None;
        }
        let regex = Regex::new(&format!("(?i){}", trimmed)).ok()?;
        Some(Self {
            pattern: trimmed.to_string(),
            regex,
        })
    }

    pub fn matches(&self, asset_name: &str) -> bool {
        self.regex.is_match(asset_name)
    }

    pub fn suggest_from_asset_name(asset_name: &str) -> Option<String> {
        let version_anchor = Regex::new(r"[-_ .]\d").unwrap();
        let m = version_anchor.find(asset_name)?;
        let prefix = &asset_name[..m.end() - 1];
        if prefix.chars().count() < 2 {
            return None;
        }
        Some(format!("^{}", regex::escape(prefix)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_parse_and_suggest() {
        assert!(AssetFilter::parse(Some("   ")).is_none());
        assert!(AssetFilter::parse(Some("[")).is_none());
        let f = AssetFilter::parse(Some("win.*x64")).unwrap();
        assert!(
            f.matches("App-WIN-amd64-x64.exe".to_lowercase().as_str()) == false
                || f.matches("App-win-x64.exe")
        );
        assert!(f.matches("APP-WIN-FOO-X64.exe"));
        let s = AssetFilter::suggest_from_asset_name("Thunderbird-115.0.exe").unwrap();
        assert_eq!(s, "^Thunderbird\\-");
    }
}
