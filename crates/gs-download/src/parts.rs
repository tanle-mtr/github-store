use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChunkRange {
    pub start: u64,
    pub end: u64,
    /// Bytes already downloaded for this chunk on disk.
    pub downloaded: u64,
}

impl ChunkRange {
    pub fn next_offset(&self) -> u64 {
        self.start + self.downloaded
    }

    pub fn length(&self) -> u64 {
        self.end.saturating_sub(self.start) + 1
    }

    pub fn is_done(&self) -> bool {
        self.next_offset() > self.end
    }

    pub fn remaining(&self) -> u64 {
        if self.is_done() {
            0
        } else {
            self.end - self.next_offset() + 1
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PartsManifest {
    pub url: String,
    pub file_name: String,
    pub total_size: u64,
    pub chunks: Vec<ChunkRange>,
}

impl PartsManifest {
    pub fn downloaded_total(&self) -> u64 {
        self.chunks.iter().map(|c| c.downloaded).sum()
    }

    pub fn from_size(total_size: u64, connections: usize) -> Self {
        let conns = connections.clamp(1, 256) as u64;
        let mut chunks = Vec::new();
        if total_size == 0 {
            chunks.push(ChunkRange {
                start: 0,
                end: u64::MAX,
                downloaded: 0,
            });
            return Self {
                url: String::new(),
                file_name: String::new(),
                total_size: 0,
                chunks,
            };
        }

        // Adaptive minimum chunk size: supports up to 256 threads on large files without
        // spawning tiny 4 KB requests for small downloads.
        let min_chunk = if conns > 32 { 256 * 1024 } else { 512 * 1024 };
        let effective = (total_size / min_chunk).clamp(1, conns);
        let per = total_size / effective;
        let mut start = 0u64;
        for i in 0..effective {
            let end = if i == effective - 1 {
                total_size - 1
            } else {
                start + per - 1
            };
            chunks.push(ChunkRange {
                start,
                end,
                downloaded: 0,
            });
            start = end + 1;
        }
        Self {
            url: String::new(),
            file_name: String::new(),
            total_size,
            chunks,
        }
    }

    pub fn load(path: &Path) -> Option<Self> {
        let raw = std::fs::read_to_string(path).ok()?;
        serde_json::from_str(&raw).ok()
    }

    pub fn save(&self, path: &Path) {
        if let Ok(json) = serde_json::to_string(self) {
            let _ = std::fs::write(path, json);
        }
    }

    pub fn remove(path: &Path) {
        let _ = std::fs::remove_file(path);
    }
}

pub fn part_file_path(final_path: &Path) -> PathBuf {
    let mut name = final_path.file_name().unwrap_or_default().to_os_string();
    name.push(".gsdownload");
    final_path.with_file_name(name)
}

pub fn manifest_file_path(final_path: &Path) -> PathBuf {
    let mut name = final_path.file_name().unwrap_or_default().to_os_string();
    name.push(".gsparts");
    final_path.with_file_name(name)
}

pub fn sanitize_filename(raw: &str) -> String {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or("download.bin");
    let cleaned: String = base
        .chars()
        .filter(|c| !matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*' | '\0') && !c.is_control())
        .collect();
    let trimmed = cleaned.trim_matches(['.', ' ']).to_string();
    if trimmed.is_empty() {
        "download.bin".to_string()
    } else if trimmed.len() > 180 {
        trimmed[trimmed.len() - 180..].to_string()
    } else {
        trimmed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_split_covers_exact_range() {
        let m = PartsManifest::from_size(10 * 1024 * 1024, 4);
        assert_eq!(m.chunks.len(), 4);
        assert_eq!(m.chunks[0].start, 0);
        assert_eq!(m.chunks.last().unwrap().end, 10 * 1024 * 1024 - 1);
        for w in m.chunks.windows(2) {
            assert_eq!(w[0].end + 1, w[1].start);
        }
    }

    #[test]
    fn max_256_threads_split_exact() {
        for size_mb in [64u64, 128, 512, 2048] {
            let total = size_mb * 1024 * 1024;
            let m = PartsManifest::from_size(total, 256);
            assert_eq!(m.chunks.len(), 256, "expected 256 chunks for {size_mb}MB");
            assert_eq!(m.chunks[0].start, 0);
            assert_eq!(m.chunks.last().unwrap().end, total - 1);
            for w in m.chunks.windows(2) {
                assert_eq!(w[0].end + 1, w[1].start);
            }
            assert_eq!(m.chunks.iter().map(|c| c.length()).sum::<u64>(), total);
        }
        // Small files still adapt sensibly without spawning 256 tiny sockets
        let small = PartsManifest::from_size(128 * 1024, 256);
        assert_eq!(small.chunks.len(), 1);
        assert_eq!(sanitize_filename("../evil<>?.exe"), "evil.exe");
    }
}
