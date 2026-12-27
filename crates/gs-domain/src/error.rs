use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Typed errors (mirrors the upstream rule: UI maps kinds to localized strings,
/// never raw `Throwable.message`).
#[derive(Debug, Clone, Serialize, Deserialize, Error)]
pub enum DomainError {
    #[error("network error: {0}")]
    Network(String),

    #[error("request timed out")]
    Timeout,

    #[error("unauthorized")]
    Unauthorized,

    #[error("forbidden")]
    Forbidden,

    #[error("not found")]
    NotFound,

    #[error("rate limited (retry after {retry_after_secs:?}s)")]
    RateLimited { retry_after_secs: Option<u64> },

    #[error("api error {code}: {message:?}")]
    Api {
        code: String,
        message: Option<String>,
    },

    #[error("all download mirrors failed")]
    MirrorUnavailable,

    #[error("checksum mismatch: expected {expected}, got {actual}")]
    ChecksumMismatch { expected: String, actual: String },

    #[error("no compatible release asset for this platform")]
    NoCompatibleAsset,

    #[error("installation failed: {0}")]
    InstallFailed(String),

    #[error("storage error: {0}")]
    Storage(String),

    #[error("operation cancelled")]
    Cancelled,

    #[error("invalid repository url or reference: {0}")]
    InvalidUrl(String),

    #[error("response parse failed: {0}")]
    Parse(String),

    #[error("unsupported on this platform: {0}")]
    Unsupported(String),

    #[error("device flow authorization pending")]
    AuthorizationPending,

    #[error("device flow authorization expired")]
    AuthorizationExpired,

    #[error("device flow access denied")]
    AccessDenied,
}

impl DomainError {
    pub fn kind_key(&self) -> &'static str {
        match self {
            Self::Network(_) => "network",
            Self::Timeout => "timeout",
            Self::Unauthorized => "unauthorized",
            Self::Forbidden => "forbidden",
            Self::NotFound => "not_found",
            Self::RateLimited { .. } => "rate_limited",
            Self::Api { .. } => "api",
            Self::MirrorUnavailable => "mirror_unavailable",
            Self::ChecksumMismatch { .. } => "checksum_mismatch",
            Self::NoCompatibleAsset => "no_compatible_asset",
            Self::InstallFailed(_) => "install_failed",
            Self::Storage(_) => "storage",
            Self::Cancelled => "cancelled",
            Self::InvalidUrl(_) => "invalid_url",
            Self::Parse(_) => "parse",
            Self::Unsupported(_) => "unsupported",
            Self::AuthorizationPending => "auth_pending",
            Self::AuthorizationExpired => "auth_expired",
            Self::AccessDenied => "access_denied",
        }
    }
}

pub type DomainResult<T> = Result<T, DomainError>;
