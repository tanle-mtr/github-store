use std::path::Path;

use sha2::{Digest, Sha256};
use tokio::io::AsyncReadExt;

use gs_domain::{DomainError, DomainResult};

pub async fn sha256_file(path: &Path) -> DomainResult<String> {
    let mut file = tokio::fs::File::open(path)
        .await
        .map_err(|e| DomainError::Storage(format!("open for sha256: {e}")))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .await
            .map_err(|e| DomainError::Storage(e.to_string()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

pub fn normalize_expected_sha256(raw: &str) -> Option<String> {
    let s = raw.trim().to_lowercase();
    let s = s.strip_prefix("sha256:").unwrap_or(&s);
    let first = s.split_whitespace().next().unwrap_or("");
    if first.len() == 64 && first.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(first.to_string())
    } else {
        None
    }
}

/// Extract SHA-256 of a specific asset name from checksums.txt content (common formats).
pub fn find_in_checksums(checksums_text: &str, asset_name: &str) -> Option<String> {
    let lower_name = asset_name.to_lowercase();
    for line in checksums_text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let cleaned = line.trim_start_matches('*');
        let parts: Vec<&str> = cleaned.split_whitespace().collect();
        if parts.len() >= 2 {
            let candidate_name = parts[1..].join(" ").trim_start_matches('*').to_lowercase();
            if candidate_name == lower_name || candidate_name.ends_with(&format!("/{lower_name}")) {
                if let Some(h) = normalize_expected_sha256(parts[0]) {
                    return Some(h);
                }
            }
        } else if parts.len() == 1 && line.to_lowercase().ends_with(&lower_name) {
            // "hash filename" without spaces? fallback below handles standard "hash *name"
        }
        // Also support "filename: hash" format
        if let Some((left, right)) = line.split_once(':') {
            if left.trim().to_lowercase().ends_with(&lower_name) {
                if let Some(h) = normalize_expected_sha256(right) {
                    return Some(h);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksums_parser() {
        let text = "abc123  other.exe\ne3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855 *MyApp-1.0-win64.exe\n";
        let h = find_in_checksums(text, "MyApp-1.0-win64.exe").unwrap();
        assert_eq!(
            h,
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            normalize_expected_sha256(
                "SHA256:E3B0C44298FC1C149AFBF4C8996FB92427AE41E4649B934CA495991B7852B855"
            ),
            Some("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855".into())
        );
    }
}
