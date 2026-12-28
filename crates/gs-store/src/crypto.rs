use std::path::PathBuf;

use aes_gcm::aead::{Aead, KeyInit, OsRng};
use aes_gcm::{AeadCore, Aes256Gcm, Key, Nonce};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use gs_domain::{DomainError, DomainResult, HostToken};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SecretsData {
    pub github_token: Option<String>,
    pub github_login: Option<String>,
    pub host_tokens: Vec<HostToken>,
    /// DeepSeek-compatible API key (encrypted at rest in the AES-256-GCM vault).
    #[serde(default)]
    pub ai_api_key: Option<String>,
}

/// AES-256-GCM encrypted local credentials vault (mirrors upstream `KSafe` AES-256-GCM storage).
/// Uses a per-install 32-byte salt file + machine hints to derive the key via SHA-256.
pub struct SecretsVault {
    dir: PathBuf,
}

impl SecretsVault {
    pub fn new(data_dir: PathBuf) -> Self {
        let _ = std::fs::create_dir_all(&data_dir);
        Self { dir: data_dir }
    }

    fn salt_path(&self) -> PathBuf {
        self.dir.join("vault.salt")
    }

    fn data_path(&self) -> PathBuf {
        self.dir.join("credentials.enc")
    }

    fn load_or_create_salt(&self) -> DomainResult<[u8; 32]> {
        let sp = self.salt_path();
        if let Ok(bytes) = std::fs::read(&sp) {
            if bytes.len() == 32 {
                let mut arr = [0u8; 32];
                arr.copy_from_slice(&bytes);
                return Ok(arr);
            }
        }
        let key = Aes256Gcm::generate_key(OsRng);
        let raw: [u8; 32] = key.into();
        std::fs::write(&sp, raw).map_err(|e| DomainError::Storage(e.to_string()))?;
        Ok(raw)
    }

    fn cipher(&self) -> DomainResult<Aes256Gcm> {
        let salt = self.load_or_create_salt()?;
        let machine = format!(
            "{}|{}|{}",
            std::env::var("USERNAME")
                .or_else(|_| std::env::var("USER"))
                .unwrap_or_default(),
            std::env::var("COMPUTERNAME")
                .or_else(|_| std::env::var("HOSTNAME"))
                .unwrap_or_default(),
            hex::encode(salt)
        );
        let digest = Sha256::digest(machine.as_bytes());
        let key: Key<Aes256Gcm> = Key::<Aes256Gcm>::from_slice(&digest).clone();
        Ok(Aes256Gcm::new(&key))
    }

    pub fn save(&self, data: &SecretsData) -> DomainResult<()> {
        let cipher = self.cipher()?;
        let nonce = Aes256Gcm::generate_nonce(&mut OsRng);
        let plain = serde_json::to_vec(data).map_err(|e| DomainError::Storage(e.to_string()))?;
        let encrypted = cipher
            .encrypt(&nonce, plain.as_ref())
            .map_err(|_| DomainError::Storage("AES-GCM encryption failed".into()))?;
        let mut out = nonce.to_vec();
        out.extend_from_slice(&encrypted);
        let tmp = self.dir.join("credentials.enc.tmp");
        std::fs::write(&tmp, out).map_err(|e| DomainError::Storage(e.to_string()))?;
        std::fs::rename(&tmp, self.data_path()).map_err(|e| {
            let _ = std::fs::copy(&tmp, self.data_path());
            let _ = std::fs::remove_file(&tmp);
            DomainError::Storage(e.to_string())
        })?;
        Ok(())
    }

    pub fn load(&self) -> SecretsData {
        let Ok(raw) = std::fs::read(self.data_path()) else {
            return SecretsData::default();
        };
        if raw.len() < 13 {
            return SecretsData::default();
        }
        let Ok(cipher) = self.cipher() else {
            return SecretsData::default();
        };
        let nonce = Nonce::from_slice(&raw[..12]);
        match cipher.decrypt(nonce, &raw[12..]) {
            Ok(plain) => serde_json::from_slice(&plain).unwrap_or_default(),
            Err(_) => SecretsData::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encrypt_decrypt_roundtrip() {
        let dir = std::env::temp_dir().join(format!("gs-vault-test-{}", uuid::Uuid::new_v4()));
        let vault = SecretsVault::new(dir.clone());
        let mut data = SecretsData {
            github_token: Some("ghp_test_secret_123".into()),
            github_login: Some("tanle".into()),
            host_tokens: vec![],
            ai_api_key: Some("sk_test_ai_secret_789".into()),
        };
        data.host_tokens.push(HostToken {
            host: "codeberg.org".into(),
            token: "cb_token_456".into(),
            display_name: "codeberg user".into(),
            created_at: 12345,
        });
        vault.save(&data).unwrap();
        // Raw file must NOT contain plaintext token
        let raw = std::fs::read(vault.data_path()).unwrap();
        let raw_str = String::from_utf8_lossy(&raw);
        assert!(!raw_str.contains("ghp_test_secret_123"));
        assert!(!raw_str.contains("cb_token_456"));
        assert!(!raw_str.contains("sk_test_ai_secret_789"));

        let loaded = vault.load();
        assert_eq!(loaded.github_token.as_deref(), Some("ghp_test_secret_123"));
        assert_eq!(loaded.ai_api_key.as_deref(), Some("sk_test_ai_secret_789"));
        assert_eq!(loaded.host_tokens.len(), 1);
        assert_eq!(loaded.host_tokens[0].token, "cb_token_456");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
