pub mod ai;
pub mod auth;
pub mod forgejo;
pub mod github;
pub mod http;
pub mod mirror;
pub mod reviews;
pub mod translate;

pub use ai::{AiConfig, AiPick, AiResult, AiService};
pub use auth::AuthService;
pub use forgejo::{ForgeRegistry, ForgejoClient};
pub use github::GitHubService;
pub use http::{HttpContext, RateLimitSnapshot};
pub use mirror::MirrorService;
pub use reviews::ReviewsService;
pub use translate::{
    content_cache_key, system_translate_target, TranslateTarget, TranslationOutcome,
    TranslationService,
};

pub const BACKEND_BASE: &str = "https://api.github-store.org/v1";
