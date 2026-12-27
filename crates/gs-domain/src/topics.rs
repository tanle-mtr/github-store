use serde::{Deserialize, Serialize};

/// Mirrors upstream `TopicCategory` in feature/home/domain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TopicCategory {
    Privacy,
    Media,
    Productivity,
    Networking,
    DevTools,
}

impl TopicCategory {
    pub const ALL: [TopicCategory; 5] = [
        Self::Privacy,
        Self::Media,
        Self::Productivity,
        Self::Networking,
        Self::DevTools,
    ];

    pub fn key(&self) -> &'static str {
        match self {
            Self::Privacy => "privacy",
            Self::Media => "media",
            Self::Productivity => "productivity",
            Self::Networking => "networking",
            Self::DevTools => "dev_tools",
        }
    }

    pub fn match_topics(&self) -> &'static [&'static str] {
        match self {
            Self::Privacy => &[
                "privacy",
                "security",
                "encryption",
                "vpn",
                "firewall",
                "password-manager",
                "privacy-tools",
                "e2ee",
                "secure",
                "anonymity",
                "tor",
                "pgp",
                "2fa",
                "auth",
            ],
            Self::Media => &[
                "music-player",
                "video-player",
                "media",
                "podcast",
                "streaming",
                "audio",
                "video",
                "media-player",
                "music",
                "player",
                "mpv",
                "vlc",
                "recorder",
                "screen-recorder",
                "gallery",
            ],
            Self::Productivity => &[
                "productivity",
                "file-manager",
                "notes",
                "launcher",
                "keyboard",
                "browser",
                "calendar",
                "todo",
                "note-taking",
                "editor",
                "organizer",
                "task-manager",
                "markdown",
                "writing",
            ],
            Self::Networking => &[
                "proxy",
                "dns",
                "ad-blocker",
                "torrent",
                "downloader",
                "network",
                "ssh",
                "wireguard",
                "adblock",
                "download-manager",
                "firewall",
                "socks5",
                "http-proxy",
                "p2p",
                "ftp",
            ],
            Self::DevTools => &[
                "terminal",
                "developer-tools",
                "git-client",
                "editor",
                "cli",
                "ide",
                "devtools",
                "code-editor",
                "terminal-emulator",
                "development",
                "adb",
                "debugger",
                "api-client",
                "shell",
                "sdk",
            ],
        }
    }

    pub fn search_keywords(&self) -> &'static str {
        match self {
            Self::Privacy => "privacy security encryption vpn firewall",
            Self::Media => "music-player video-player media podcast audio",
            Self::Productivity => "productivity file-manager notes launcher browser",
            Self::Networking => "proxy dns ad-blocker torrent downloader network",
            Self::DevTools => "terminal developer-tools git-client code-editor cli",
        }
    }

    pub fn matches_repo(&self, topics: &[String], description: &str, name: &str) -> bool {
        let lower_topics: Vec<String> = topics.iter().map(|t| t.to_lowercase()).collect();
        if lower_topics
            .iter()
            .any(|t| self.match_topics().contains(&t.as_str()))
        {
            return true;
        }
        let haystack = format!("{} {}", description.to_lowercase(), name.to_lowercase());
        self.match_topics().iter().any(|kw| haystack.contains(kw))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn privacy_matches_topic() {
        let topics = vec!["encryption".to_string()];
        assert!(TopicCategory::Privacy.matches_repo(&topics, "chat app", "foo"));
        assert!(!TopicCategory::Media.matches_repo(&[], "text editor", "writer"));
    }
}
