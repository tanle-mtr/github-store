use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::Utc;
use gs_domain::utils::asset_platform;
use gs_domain::{
    DomainError, DownloadState, DownloadTaskInfo, HostToken, InstalledApp, Language, MirrorConfig,
    MirrorType, MyReviewState, Platform, ProxyConfig, Release, ReleaseAsset, RepoSummary,
    SearchSort, ThemeMode, TrafficKind, Tweaks,
};
use gs_download::{DownloadManager, NewDownloadRequest};
use gs_forge::content_cache_key;
use gs_forge::{AuthService, GitHubService, HttpContext, MirrorService, ReviewsService};
use gs_install::{InstallInput, InstallManager, UninstallOutcome};
use gs_store::{Database, SecretsData, SecretsVault};
use slint::{ComponentHandle, Image, Weak};
use tokio::sync::watch;

use crate::app_state::{platform_from_str, AppState, SystemPackageOwned};
use crate::images::{AvatarCache, PixelImage};
use crate::markdown::render_markdown_blocks;
use crate::models_map::{
    patch_avatar, rc_model, repo_key, repo_key_of, str_model, topic_from_key, topic_title,
};
use crate::theme::apply_all_theme;
use crate::AppWindow;

pub struct Inner {
    pub ui_weak: Weak<AppWindow>,
    pub rt: tokio::runtime::Handle,
    pub db: Database,
    pub vault: SecretsVault,
    pub data_dir: PathBuf,
    pub http: Arc<HttpContext>,
    pub translator: std::sync::Arc<gs_forge::TranslationService>,
    pub github: GitHubService,
    pub auth: AuthService,
    pub reviews: ReviewsService,
    pub mirrors: Arc<MirrorService>,
    pub downloads: Arc<DownloadManager>,
    pub installer: Arc<InstallManager>,
    pub ai: Arc<gs_forge::AiService>,
    pub avatars: AvatarCache,
    pub state: Mutex<AppState>,
    pub secrets: Mutex<SecretsData>,
    pub mirror_health: Mutex<HashMap<String, bool>>,
    pub device_cancel: Mutex<Option<watch::Sender<bool>>>,
    pub toast_gen: std::sync::atomic::AtomicU64,
}

#[derive(Clone)]
pub struct Controller {
    pub inner: Arc<Inner>,
}

#[derive(Debug, Clone)]
pub struct SearchParams {
    pub query: String,
    pub sort_idx: i32,
    pub platform_filter: String,
    pub source_idx: i32,
    pub custom_host: String,
}

#[derive(Clone)]
pub struct SettingsSnapshot {
    pub theme_idx: i32,
    pub accent_color: String,
    pub lang_idx: i32,
    pub threads: i32,
    pub concurrent: i32,
    pub silent_install: bool,
    pub auto_install: bool,
    pub verify_sha: bool,
    pub show_archives: bool,
    pub backend_enabled: bool,
    pub client_id: String,
    pub auto_translate: bool,
    pub libre_url: String,
    pub my_email: String,
    pub privacy_personalization: bool,
    pub privacy_record: bool,
    pub privacy_auto_ai: bool,
    pub ai_base_url: String,
    pub ai_model: String,
    pub ai_api_key: String,
    pub ai_budget: String,
    pub ai_interval: String,
}

impl Controller {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        ui: &AppWindow,
        rt: tokio::runtime::Handle,
        db: Database,
        vault: SecretsVault,
        data_dir: PathBuf,
        http: Arc<HttpContext>,
        github: GitHubService,
        auth: AuthService,
        reviews: ReviewsService,
        mirrors: Arc<MirrorService>,
        downloads: Arc<DownloadManager>,
        installer: Arc<InstallManager>,
        ai: Arc<gs_forge::AiService>,
        tweaks: Tweaks,
        secrets: SecretsData,
    ) -> Self {
        ui.set_home_platform_filter(Platform::current().key().into());
        ui.set_app_current_version(env!("CARGO_PKG_VERSION").into());
        let avatars = AvatarCache::new(data_dir.clone(), http.clone());
        let mut state = AppState::new(tweaks);
        if secrets.github_token.is_some() {
            state.user_login = secrets.github_login.clone();
        }
        Self {
            inner: Arc::new(Inner {
                ui_weak: ui.as_weak(),
                rt,
                db,
                vault,
                data_dir,
                http: http.clone(),
                translator: gs_forge::TranslationService::new(http),
                github,
                auth,
                reviews,
                mirrors,
                downloads,
                installer,
                ai,
                avatars,
                state: Mutex::new(state),
                secrets: Mutex::new(secrets),
                mirror_health: Mutex::new(HashMap::new()),
                device_cancel: Mutex::new(None),
                toast_gen: std::sync::atomic::AtomicU64::new(0),
            }),
        }
    }

    /// Run `f` on the Slint UI thread with `(&AppWindow, &Controller)` — closures never capture `self`.
    pub fn ui_run<F>(&self, f: F)
    where
        F: FnOnce(&AppWindow, &Controller) + Send + 'static,
    {
        let weak = self.inner.ui_weak.clone();
        let me = self.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                f(&ui, &me);
            }
        });
    }

    /// Spawn an async task receiving an owned `Controller` (`'static`, move-safe).
    pub fn bg<F, Fut>(&self, f: F)
    where
        F: FnOnce(Controller) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = ()> + Send + 'static,
    {
        let c = self.clone();
        self.inner.rt.spawn(f(c));
    }

    pub fn state_guard(&self) -> std::sync::MutexGuard<'_, AppState> {
        self.inner.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn toast(&self, msg: impl Into<String>) {
        let text: String = msg.into();
        let my_gen = self
            .inner
            .toast_gen
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            + 1;
        let this = self.clone();
        self.ui_run(move |ui, _| {
            ui.set_toast_text(text.into());
            ui.set_toast_visible(true);
            let weak2 = ui.as_weak();
            slint::Timer::single_shot(Duration::from_millis(3400), move || {
                if this
                    .inner
                    .toast_gen
                    .load(std::sync::atomic::Ordering::SeqCst)
                    == my_gen
                {
                    if let Some(ui2) = weak2.upgrade() {
                        ui2.set_toast_visible(false);
                    }
                }
            });
        });
    }

    pub fn toast_pair(&self, zh: &str, en: &str) {
        let is_zh = self.state_guard().is_zh();
        self.toast(if is_zh { zh } else { en });
    }

    pub fn apply_theme_to(&self, ui: &AppWindow) {
        let t = self.state_guard().tweaks.clone();
        let mode_idx = match t.theme_mode {
            ThemeMode::Light => 0,
            ThemeMode::Dark => 1,
            ThemeMode::Amoled => 2,
            ThemeMode::System => 1,
        };
        apply_all_theme(
            ui,
            t.theme_mode,
            &t.accent_color,
            t.language,
            t.reduce_animations,
        );
        ui.set_theme_mode_index(mode_idx);
        ui.set_settings_theme_idx(mode_idx);
        ui.set_settings_accent_color(t.accent_color.clone().into());
        ui.set_settings_lang_idx(if t.language == Language::ZhCn { 0 } else { 1 });
    }

    pub fn save_secrets(&self, mutate: impl FnOnce(&mut SecretsData)) {
        let mut sec = self.inner.secrets.lock().unwrap_or_else(|e| e.into_inner());
        mutate(&mut sec);
        let _ = self.inner.vault.save(&sec);
        self.inner.http.set_host_tokens(sec.host_tokens.clone());
    }

    pub fn update_github_login_ui(&self, logged_in: bool, login: &str, avatar: Option<PixelImage>) {
        let login_s = login.to_string();
        self.ui_run(move |ui, _| {
            ui.set_logged_in(logged_in);
            ui.set_user_login(login_s.clone().into());
            if let Some(img) = avatar {
                ui.set_user_avatar(img.to_slint());
            }
        });
    }

    pub fn refresh_downloads_ui(&self, tasks: Vec<DownloadTaskInfo>) {
        self.ui_run(move |ui, _| {
            let is_zh = ui.global::<crate::Strings>().get_nav_home() == "发现";
            let active = tasks.iter().filter(|t| t.status.is_active()).count();
            let running_speed: f64 = tasks
                .iter()
                .filter(|t| t.status == DownloadState::Running)
                .map(|t| t.speed_bps)
                .sum();
            let speed_txt = crate::format::fmt_speed(running_speed);
            let summary = if is_zh {
                format!(
                    "进行中: {active} 个   ·   总速度: {}",
                    if speed_txt.is_empty() {
                        "0 B/s".into()
                    } else {
                        speed_txt
                    }
                )
            } else {
                format!(
                    "{active} active   ·   {}",
                    if speed_txt.is_empty() {
                        "0 B/s".into()
                    } else {
                        speed_txt
                    }
                )
            };
            ui.set_active_downloads_count(active as i32);
            ui.set_download_summary_text(summary.into());
            let rows: Vec<crate::DownloadRow> = tasks
                .iter()
                .map(|t| crate::models_map::download_to_row(t, is_zh))
                .collect();
            ui.set_download_tasks(rc_model(rows));
        });
    }

    // ---------------- Initial Loads ----------------

    pub fn init_loads(&self) {
        self.bg(|c| async move {
            let fav_repos = c.inner.db.list_favourites(None).await.unwrap_or_default();
            let recent = c.inner.db.list_recent(80).await.unwrap_or_default();
            let installed = c.inner.db.list_installed_apps().await.unwrap_or_default();
            let fav_keys: HashSet<String> = c
                .inner
                .db
                .favourite_keys()
                .await
                .unwrap_or_default()
                .into_iter()
                .collect();
            let hidden_keys: Vec<String> = c.inner.db.hidden_repo_keys().await.unwrap_or_default();
            let history = c.inner.db.list_search_history().await.unwrap_or_default();
            let cols = c.inner.db.list_collections().await.unwrap_or_default();
            let host_tokens = {
                c.inner
                    .secrets
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .host_tokens
                    .clone()
            };

            let t_init = c.state_guard().tweaks.clone();
            let mirrors = c.inner.mirrors.all_mirrors().await;

            c.ui_run(move |ui, ctrl| {
                {
                    let mut st = ctrl.state_guard();
                    st.fav_keys = fav_keys;
                    st.hidden_keys = hidden_keys.into_iter().collect();
                    st.installed = installed;
                    st.refresh_installed_flags();
                    st.register_repos(&fav_repos);
                    st.register_repos(&recent);
                    st.fav_items = fav_repos;
                    st.recent_items = recent;
                    st.collections = cols
                        .iter()
                        .map(|cl| (cl.id.clone(), cl.name.clone()))
                        .collect();

                    ui.set_settings_download_dir(t_init.download_dir.clone().into());
                    ui.set_settings_threads(t_init.connections_per_download as i32);
                    ui.set_settings_concurrent(t_init.concurrent_downloads as i32);
                    ui.set_settings_silent_install(t_init.silent_install);
                    ui.set_settings_auto_install(t_init.auto_install_after_download);
                    ui.set_settings_verify_sha(t_init.verify_sha256);
                    ui.set_settings_show_archives(t_init.show_archives);
                    ui.set_settings_auto_translate(t_init.auto_translate_details);
                    ui.set_settings_libre_url(t_init.libre_translate_url.clone().into());
                    ui.set_settings_my_email(t_init.mymemory_email.clone().into());
                    let tgt_init = gs_forge::system_translate_target();
                    ui.set_settings_translate_target(
                        format!(
                            "{} ({})",
                            tgt_init.label(t_init.language == Language::ZhCn),
                            tgt_init.locale
                        )
                        .into(),
                    );
                    ui.set_settings_mirror_id(t_init.mirror_id.clone().into());
                    ui.set_settings_proxy_enabled(t_init.proxy.enabled);
                    ui.set_settings_proxy_url(t_init.proxy.url.clone().into());
                    ui.set_settings_backend_enabled(t_init.backend_enabled);
                    ui.set_settings_client_id(t_init.github_client_id.clone().into());
                    ui.set_detail_platform_filter(Platform::current().key().into());

                    let rows =
                        st.build_mirror_rows(&mirrors, &ctrl.inner.mirror_health.lock().unwrap());
                    ui.set_settings_mirrors(rc_model(rows));

                    st.push_all_repo_models(ui, &ctrl.inner.avatars);
                    st.push_installed_models(ui, &ctrl.inner.avatars);
                }

                ui.set_search_history(str_model(history));
                ui.set_search_hot_tags(str_model(vec![
                    "password manager".into(),
                    "music player".into(),
                    "terminal".into(),
                    "video player".into(),
                    "markdown editor".into(),
                    "screenshot".into(),
                    "vpn".into(),
                    "file manager".into(),
                    "rust".into(),
                    "notes".into(),
                ]));

                let login_opt = ctrl.state_guard().user_login.clone();
                if let Some(login) = login_opt {
                    ui.set_logged_in(true);
                    ui.set_user_login(login.into());
                }
                ctrl.push_host_token_rows_ui(ui, &host_tokens);
                ctrl.apply_theme_to(ui);
                ui.set_page_title(
                    if t_init.language == Language::ZhCn {
                        "发现开源宝藏"
                    } else {
                        "Discover"
                    }
                    .into(),
                );
            });

            c.inner.downloads.init_restore().await;
            let tasks = c.inner.downloads.list_tasks().await;
            c.refresh_downloads_ui(tasks);

            let home_plat = Platform::current().key().to_string();
            c.load_home_async(home_plat).await;
            c.bg(|uc| async move {
                tokio::time::sleep(Duration::from_secs(5)).await;
                let auto = { uc.state_guard().tweaks.auto_check_app_update };
                if auto {
                    uc.check_self_update(false).await;
                }
            });

            let has_token = {
                c.inner
                    .secrets
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .github_token
                    .is_some()
            };
            if has_token {
                c.refresh_current_user().await;
            }

            let c2 = c.clone();
            c.bg(|_inner_c| async move {
                let list = c2.inner.mirrors.refresh_from_backend().await;
                {
                    let mut health = c2
                        .inner
                        .mirror_health
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    for m in list {
                        if m.latency_ms.map(|ms| ms < 2500).unwrap_or(false) {
                            health.insert(m.id, true);
                        }
                    }
                }
                c2.push_mirror_rows_async().await;
            });

            c.bg(|c3| async move {
                loop {
                    tokio::time::sleep(Duration::from_secs(30)).await;
                    c3.update_rate_limit_ui();
                }
            });
        });
    }

    pub async fn push_mirror_rows_async(&self) {
        let mirrors = self.inner.mirrors.all_mirrors().await;
        self.ui_run(move |ui, ctrl| {
            let rows = ctrl.state_guard().build_mirror_rows(
                &mirrors,
                &ctrl
                    .inner
                    .mirror_health
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()),
            );
            ui.set_settings_mirrors(rc_model(rows));
        });
    }

    pub fn push_host_token_rows_ui(&self, ui: &AppWindow, tokens: &[HostToken]) {
        let rows: Vec<crate::HostTokenRow> = tokens
            .iter()
            .map(|t| {
                let len = t.token.len();
                let preview = if len > 8 {
                    format!("{}****{}", &t.token[..4], &t.token[len - 4..])
                } else {
                    "****".into()
                };
                crate::HostTokenRow {
                    host: t.host.clone().into(),
                    display_name: t.display_name.clone().into(),
                    token_preview: preview.into(),
                    created_text: "".into(),
                }
            })
            .collect();
        ui.set_settings_host_tokens(rc_model(rows));
    }

    pub fn update_rate_limit_ui(&self) {
        let snap = self.inner.http.rate_limit_snapshot();
        self.ui_run(move |ui, _| {
            if snap.checked {
                let txt = format!("API {}/{}", snap.remaining, snap.limit);
                ui.set_top_rate_limit(txt.clone().into());
                ui.set_home_rate_limit_text(txt.clone().into());
                ui.set_settings_rate_limit(
                    format!("GitHub API Rate Limit: {}/{}", snap.remaining, snap.limit).into(),
                );
            }
        });
    }

    pub async fn refresh_current_user(&self) {
        match self.inner.github.my_profile().await {
            Ok(profile) => {
                let avatar_url = profile.avatar_url.clone();
                let login = profile.login.clone();
                {
                    let mut st = self.state_guard();
                    st.user_login = Some(login.clone());
                    st.user_profile = Some(profile);
                }
                self.save_secrets(|s| s.github_login = Some(login.clone()));
                self.update_github_login_ui(true, &login, None);
                let this = self.clone();
                self.inner.avatars.load(&avatar_url, move |img| {
                    let login_c = login.clone();
                    this.ui_run(move |ui, _| {
                        ui.set_logged_in(true);
                        ui.set_user_login(login_c.into());
                        ui.set_user_avatar(img.to_slint());
                    });
                });
            }
            Err(_) => {
                let login = {
                    self.state_guard()
                        .user_login
                        .clone()
                        .unwrap_or_else(|| "GitHub".into())
                };
                self.update_github_login_ui(true, &login, None);
            }
        }
    }

    // ---------------- Home & Search ----------------

    pub async fn load_home_async(&self, platform_filter: String) {
        let is_all = platform_filter == "all";
        let plat = if is_all {
            Platform::current()
        } else {
            platform_from_str(&platform_filter)
        };
        let plat_key = platform_filter.clone();

        let (my_seq, cursor) = {
            let mut st = self.state_guard();
            st.home_req_seq = st.home_req_seq.wrapping_add(1);
            let seq = st.home_req_seq;
            let cur = st.home_feed_cursor.max(1);
            st.home_feed_cursor = (cur % 8) + 1; // Rotate curated pages on each refresh
            (seq, cur)
        };

        let plat_for_ui = plat_key.clone();
        self.ui_run(move |ui, _| {
            ui.set_home_loading(true);
            ui.set_home_platform_filter(plat_for_ui.into());
        });

        let cat_plat = if is_all { Platform::current() } else { plat };
        let feed_plat_opt = if is_all { None } else { Some(cat_plat) };

        let (fa_res, fb_res, cat_t, cat_n, cat_p, ann_res) = tokio::join!(
            self.inner.github.curated_feed(feed_plat_opt, cursor, 30),
            self.inner
                .github
                .curated_feed(feed_plat_opt, cursor + 1, 30),
            self.inner
                .github
                .home_shelf(gs_domain::HomeShelf::Trending, cat_plat, 40),
            self.inner
                .github
                .home_shelf(gs_domain::HomeShelf::NewReleases, cat_plat, 40),
            self.inner
                .github
                .home_shelf(gs_domain::HomeShelf::MostPopular, cat_plat, 40),
            self.inner.github.announcements(),
        );

        // Stale response guard: only apply if this is still the latest home request.
        if self.state_guard().home_req_seq != my_seq {
            return;
        }

        let fa = fa_res.unwrap_or_default();
        let fb = fb_res.unwrap_or_default();
        let cat_t = cat_t.unwrap_or_default();
        let cat_n = cat_n.unwrap_or_default();
        let cat_p = cat_p.unwrap_or_default();

        // Pools: curated feed pages give high-signal everyday apps first; category lists diversify.
        // We pass feed into pools via stable order then let build_home_shelves score/dedup.
        let mut trend_pool = Vec::new();
        trend_pool.extend(fa.iter().cloned().map(|mut r| {
            r.trending_score += 1_000_000.0;
            r
        }));
        trend_pool.extend(cat_t.iter().cloned());

        let mut new_pool = Vec::new();
        new_pool.extend(cat_n.iter().cloned());
        new_pool.extend(fb.iter().cloned());

        let mut pop_pool = Vec::new();
        pop_pool.extend(cat_p.iter().cloned());
        pop_pool.extend(fb.iter().cloned());

        let (trending, new_releases, popular) = {
            let st = self.state_guard();
            crate::app_state::build_home_shelves(
                trend_pool,
                new_pool,
                pop_pool,
                plat,
                is_all,
                &st.hidden_keys,
                14,
            )
        };

        let mut ann_data: Option<(String, String)> = None;
        if let Ok(anns) = ann_res {
            let now = Utc::now();
            for a in anns {
                let expired = a
                    .expires_at
                    .as_deref()
                    .and_then(|e| chrono::DateTime::parse_from_rfc3339(e).ok())
                    .map(|dt| dt < now)
                    .unwrap_or(false);
                if !expired {
                    ann_data = Some((a.title, a.body));
                    break;
                }
            }
        }

        let all_repos: Vec<RepoSummary> = trending
            .iter()
            .chain(new_releases.iter())
            .chain(popular.iter())
            .cloned()
            .collect();
        let all_repos_for_avatars = all_repos.clone();

        self.ui_run(move |ui, ctrl| {
            let cur_seq = ctrl.state_guard().home_req_seq;
            if cur_seq != my_seq {
                return;
            }
            {
                let mut st = ctrl.state_guard();
                let platform_changed = st.last_home_platform != plat_key;
                st.last_home_platform = plat_key;
                st.register_repos(&all_repos);
                st.home_trending = trending;
                st.home_new = new_releases;
                st.home_popular = popular;
                if platform_changed {
                    st.home_topic.clear();
                    st.home_topic_key.clear();
                    ui.set_home_selected_topic("".into());
                    ui.set_home_topic_title("".into());
                } else if !st.home_topic.is_empty() {
                    // Keep topic shelf consistent with active platform filter as well
                    let mut topic_dedup = HashSet::new();
                    let current_topic = std::mem::take(&mut st.home_topic);
                    st.home_topic = current_topic
                        .into_iter()
                        .filter(|r| crate::app_state::supports_home_platform(r, plat, is_all))
                        .filter(|r| topic_dedup.insert(repo_key_of(r)))
                        .collect();
                }
                st.push_all_repo_models(ui, &ctrl.inner.avatars);
            }
            let ann_hidden = { ctrl.state_guard().home_ann_hidden };
            if let Some((t, b)) = ann_data {
                if !ann_hidden {
                    ui.set_home_ann_title(t.into());
                    ui.set_home_ann_body(b.into());
                    ui.set_home_show_ann(true);
                }
            }
            ui.set_home_loading(false);
        });
        self.update_rate_limit_ui();
        self.schedule_repo_avatars(&all_repos_for_avatars);
        self.personalize_home_shelves();
    }

    pub fn schedule_repo_avatars(&self, repos: &[RepoSummary]) {
        let mut seen = HashSet::new();
        let mut jobs = Vec::new();
        for r in repos {
            if !seen.insert(repo_key_of(r)) {
                continue;
            }
            jobs.push((r.avatar_url.clone(), repo_key_of(r)));
        }
        self.schedule_avatar_jobs(jobs);
    }

    pub fn schedule_avatar_jobs(&self, jobs: Vec<(String, String)>) {
        let mut seen = HashSet::new();
        for (url, key) in jobs {
            if url.is_empty() || !seen.insert(key.clone()) {
                continue;
            }
            if self.inner.avatars.get_cached(&url).is_some() {
                continue;
            }
            let this = self.clone();
            let key_c = key.clone();
            self.inner.avatars.load(&url, move |img| {
                this.ui_run(move |ui, _| patch_avatar_everywhere(ui, &key_c, &img.to_slint()));
            });
        }
    }

    pub async fn select_topic_async(&self, topic_key: String, platform_filter: String) {
        // Clicking the already-active topic chip toggles the topic shelf closed.
        let is_same_open = {
            let st = self.state_guard();
            st.home_topic_key == topic_key && !st.home_topic_key.is_empty()
        };
        if is_same_open {
            self.ui_run(|ui, ctrl| {
                {
                    let mut st = ctrl.state_guard();
                    st.home_topic.clear();
                    st.home_topic_key.clear();
                    st.push_all_repo_models(ui, &ctrl.inner.avatars);
                }
                ui.set_home_selected_topic("".into());
                ui.set_home_topic_title("".into());
                ui.set_home_loading(false);
            });
            return;
        }

        self.ui_run(|ui, _| ui.set_home_loading(true));
        let cat = topic_from_key(&topic_key);
        let is_all = platform_filter == "all";
        let plat = if is_all {
            Platform::current()
        } else {
            platform_from_str(&platform_filter)
        };
        let repos = if let Some(c) = cat {
            self.inner
                .github
                .topic_bucket_repos(c, plat, 40)
                .await
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        // Filter by active home platform and deduplicate internally.
        let mut seen = HashSet::new();
        let mut deduped: Vec<RepoSummary> = Vec::new();
        for r in repos {
            if seen.contains(&repo_key_of(&r)) {
                continue;
            }
            if !crate::app_state::supports_home_platform(&r, plat, is_all) {
                continue;
            }
            seen.insert(repo_key_of(&r));
            deduped.push(r);
            if deduped.len() >= 20 {
                break;
            }
        }
        let repos_clone = deduped.clone();
        self.ui_run(move |ui, ctrl| {
            {
                let mut st = ctrl.state_guard();
                st.register_repos(&deduped);
                st.home_topic = deduped;
                st.home_topic_key = topic_key.clone();
                let t = topic_title(&topic_key, st.is_zh());
                ui.set_home_topic_title(t.into());
                ui.set_home_selected_topic(topic_key.clone().into());
                st.push_all_repo_models(ui, &ctrl.inner.avatars);
            }
            ui.set_home_loading(false);
        });
        self.schedule_repo_avatars(&repos_clone);
    }

    pub async fn do_search_async(&self, params: SearchParams, page: u32, append: bool) {
        let is_zh = self.state_guard().is_zh();
        self.ui_run(move |ui, _| {
            ui.set_search_loading(true);
            ui.set_search_status_text(
                if is_zh {
                    "搜索中…"
                } else {
                    "Searching…"
                }
                .into(),
            );
        });

        let sort = match params.sort_idx {
            1 => SearchSort::Stars,
            2 => SearchSort::Updated,
            3 => SearchSort::Downloads,
            _ => SearchSort::BestMatch,
        };
        let platform_opt = if params.platform_filter == "all" {
            None
        } else {
            Platform::from_key(&params.platform_filter)
        };
        let source_host: Option<String> = match params.source_idx {
            1 => Some("codeberg.org".into()),
            2 => Some(if params.custom_host.trim().is_empty() {
                "codeberg.org".into()
            } else {
                params.custom_host.trim().to_string()
            }),
            _ => None,
        };

        let res = self
            .inner
            .github
            .search(
                &params.query,
                sort,
                platform_opt,
                page,
                30,
                source_host.as_deref(),
            )
            .await;
        match res {
            Ok((repos, has_more, _total)) => {
                if page == 1 && !params.query.trim().is_empty() {
                    let _ = self.inner.db.record_search(&params.query).await;
                }
                let history = self
                    .inner
                    .db
                    .list_search_history()
                    .await
                    .unwrap_or_default();
                let repos_clone = repos.clone();
                let params_q = params.query.clone();
                self.ui_run(move |ui, ctrl| {
                    let count = {
                        let mut st = ctrl.state_guard();
                        st.register_repos(&repos);
                        st.search_last_query = params_q;
                        st.search_page = page;
                        st.search_source_host = source_host;
                        if append {
                            let existing: HashSet<String> =
                                st.search_results.iter().map(repo_key_of).collect();
                            for r in repos {
                                if !existing.contains(&repo_key_of(&r)) {
                                    st.search_results.push(r);
                                }
                            }
                        } else {
                            st.search_results = repos;
                        }
                        let count = st.search_results.len();
                        st.push_all_repo_models(ui, &ctrl.inner.avatars);
                        count
                    };
                    ui.set_search_history(str_model(history));
                    ui.set_search_has_more(has_more);
                    ui.set_search_loading(false);
                    let msg = if is_zh {
                        format!(
                            "共显示 {count} 个项目{}",
                            if has_more {
                                "（可加载更多）"
                            } else {
                                ""
                            }
                        )
                    } else {
                        format!(
                            "Showing {count} repositories{}",
                            if has_more { " (load more)" } else { "" }
                        )
                    };
                    ui.set_search_status_text(msg.into());
                });
                self.schedule_repo_avatars(&repos_clone);
            }
            Err(e) => {
                let msg = error_localized(&e, is_zh);
                self.ui_run(move |ui, _| {
                    ui.set_search_loading(false);
                    ui.set_search_status_text(msg.into());
                });
            }
        }
    }

    pub async fn load_starred_async(&self, append: bool) {
        let is_zh = self.state_guard().is_zh();
        self.ui_run(|ui, _| ui.set_starred_loading(true));
        let page = if append {
            self.state_guard().starred_page + 1
        } else {
            1
        };
        match self.inner.github.starred_repos(page, 50).await {
            Ok(items) => {
                let items_clone = items.clone();
                self.ui_run(move |ui, ctrl| {
                    let n = {
                        let mut st = ctrl.state_guard();
                        st.register_repos(&items);
                        if append {
                            let existing: HashSet<String> =
                                st.starred_items.iter().map(repo_key_of).collect();
                            for r in items {
                                if !existing.contains(&repo_key_of(&r)) {
                                    st.starred_items.push(r);
                                }
                            }
                        } else {
                            st.starred_items = items;
                        }
                        st.starred_page = page;
                        let n = st.starred_items.len();
                        st.push_all_repo_models(ui, &ctrl.inner.avatars);
                        n
                    };
                    ui.set_starred_loading(false);
                    ui.set_starred_status_text(
                        (if is_zh {
                            format!("已加载 {n} 个 Starred 仓库")
                        } else {
                            format!("Loaded {n} starred repositories")
                        })
                        .into(),
                    );
                });
                self.schedule_repo_avatars(&items_clone);
            }
            Err(e) => {
                let msg = error_localized(&e, is_zh);
                self.ui_run(move |ui, _| {
                    ui.set_starred_loading(false);
                    ui.set_starred_status_text(msg.into());
                });
            }
        }
    }

    pub async fn do_fav_tab_async(&self, tab: i32) {
        match tab {
            0 => {
                let items = self
                    .inner
                    .db
                    .list_favourites(None)
                    .await
                    .unwrap_or_default();
                self.ui_run(move |ui, ctrl| {
                    let mut st = ctrl.state_guard();
                    st.register_repos(&items);
                    st.fav_items = items;
                    st.push_all_repo_models(ui, &ctrl.inner.avatars);
                });
            }
            1 => {
                let cols = self.inner.db.list_collections().await.unwrap_or_default();
                self.ui_run(move |ui, ctrl| {
                    let col_rows: Vec<crate::CollectionRow> = {
                        let mut st = ctrl.state_guard();
                        st.collections = cols
                            .iter()
                            .map(|c| (c.id.clone(), c.name.clone()))
                            .collect();
                        cols.iter()
                            .map(|c| crate::CollectionRow {
                                id: c.id.clone().into(),
                                name: c.name.clone().into(),
                                selected: st.active_collection == c.id,
                            })
                            .collect()
                    };
                    ui.set_fav_collections(rc_model(col_rows));
                });
                self.select_collection_async(String::new()).await;
            }
            2 => {
                let recent = self.inner.db.list_recent(100).await.unwrap_or_default();
                self.ui_run(move |ui, ctrl| {
                    let mut st = ctrl.state_guard();
                    st.register_repos(&recent);
                    st.recent_items = recent;
                    st.push_all_repo_models(ui, &ctrl.inner.avatars);
                });
            }
            _ => {}
        }
    }

    pub async fn select_collection_async(&self, id: String) {
        let items = self
            .inner
            .db
            .list_favourites(if id.is_empty() {
                None
            } else {
                Some(id.as_str())
            })
            .await
            .unwrap_or_default();
        self.ui_run(move |ui, ctrl| {
            let col_rows: Vec<crate::CollectionRow> = {
                let mut st = ctrl.state_guard();
                st.active_collection = id.clone();
                st.register_repos(&items);
                st.collection_items = items;
                st.collections
                    .iter()
                    .map(|(cid, name)| crate::CollectionRow {
                        id: cid.clone().into(),
                        name: name.clone().into(),
                        selected: cid == &id,
                    })
                    .collect()
            };
            ui.set_fav_collections(rc_model(col_rows));
            ui.set_fav_active_collection(id.into());
            ctrl.state_guard()
                .push_all_repo_models(ui, &ctrl.inner.avatars);
        });
    }

    // ---------------- Repo Actions ----------------

    pub fn handle_repo_action(&self, action: &str, key: &str) {
        match action {
            "open" => {
                let found_repo = self.state_guard().find_repo(key);
                if let Some(repo) = found_repo {
                    self.open_details_async(repo);
                }
            }
            "fav" => {
                let key_s = key.to_string();
                self.bg(move |c| async move {
                    let found_repo = c.state_guard().find_repo(&key_s);
                    if let Some(repo) = found_repo {
                        let added = c.inner.db.toggle_favourite(&repo).await.unwrap_or(false);
                        let rk = repo_key_of(&repo);
                        c.record_discovery_event(&repo, if added { "save" } else { "unsave" }, 0);
                        c.ui_run(move |ui, ctrl| {
                            let mut st = ctrl.state_guard();
                            if added {
                                st.fav_keys.insert(rk.clone());
                                st.fav_items.insert(0, repo.clone());
                            } else {
                                st.fav_keys.remove(&rk);
                                st.fav_items.retain(|r| repo_key_of(r) != rk);
                            }
                            st.push_all_repo_models(ui, &ctrl.inner.avatars);
                        });
                        c.toast_pair(
                            if added {
                                "已加入收藏夹 ❤️"
                            } else {
                                "已取消收藏"
                            },
                            if added {
                                "Added to favourites"
                            } else {
                                "Removed from favourites"
                            },
                        );
                    }
                });
            }
            "quick-download" => {
                let found_repo = self.state_guard().find_repo(key);
                if let Some(repo) = found_repo {
                    self.bg(move |c| async move {
                        c.quick_download_async(repo).await;
                    });
                }
            }
            "visit" => {
                let found_repo = self.state_guard().find_repo(key);
                if let Some(repo) = found_repo {
                    self.open_url(&repo.repo_url());
                }
            }
            "copy-link" => {
                let found_repo = self.state_guard().find_repo(key);
                if let Some(repo) = found_repo {
                    self.copy_text(repo.repo_url());
                }
            }
            "hide" => {
                let k = key.to_string();
                self.bg(move |c| async move {
                    let _ = c.inner.db.set_hidden_repo(&k, true).await;
                    let k2 = k.clone();
                    c.ui_run(move |ui, ctrl| {
                        let mut st = ctrl.state_guard();
                        st.hidden_keys.insert(k2.clone());
                        st.home_trending.retain(|r| repo_key_of(r) != k2);
                        st.home_new.retain(|r| repo_key_of(r) != k2);
                        st.home_popular.retain(|r| repo_key_of(r) != k2);
                        st.search_results.retain(|r| repo_key_of(r) != k2);
                        st.push_all_repo_models(ui, &ctrl.inner.avatars);
                    });
                    c.toast_pair("已隐藏该仓库（可在设置/收藏中恢复）", "Repository hidden");
                });
            }
            _ => {}
        }
    }

    pub async fn quick_download_async(&self, repo: RepoSummary) {
        self.toast_pair(
            "正在查找适合你平台的安装包…",
            "Finding the best package for your platform…",
        );
        let releases = self
            .inner
            .github
            .releases(&repo.owner, &repo.name, &repo.host, 1, 15)
            .await
            .unwrap_or_default();
        let target_plat = Platform::current();
        let arch = gs_domain::Arch::current();
        let (show_arch, install_on_complete) = {
            let st = self.state_guard();
            (
                st.tweaks.show_archives,
                st.tweaks.auto_install_after_download,
            )
        };

        for r in releases.iter().filter(|r| !r.draft) {
            let filtered: Vec<ReleaseAsset> = r
                .assets
                .iter()
                .filter(|a| {
                    asset_platform::is_installable_for_platform(&a.name, target_plat, show_arch)
                })
                .cloned()
                .collect();
            if let Some(chosen) =
                gs_install::updater::recommended_asset(&filtered, target_plat, arch)
            {
                self.enqueue_download(
                    &repo,
                    &r.tag_name,
                    &chosen,
                    install_on_complete,
                    r.assets.clone(),
                )
                .await;
                return;
            }
        }

        self.toast_pair(
            "未找到当前平台的直接安装包，已为你打开详情页手动挑选",
            "No exact asset for this platform; opened details to choose manually",
        );
        self.open_details_inner(repo).await;
    }

    pub async fn enqueue_download(
        &self,
        repo: &RepoSummary,
        tag: &str,
        asset: &ReleaseAsset,
        install_now: bool,
        all_assets: Vec<ReleaseAsset>,
    ) -> String {
        let checksum_urls = build_checksum_urls(asset, tag, &all_assets);
        let tweaks = self.state_guard().tweaks.clone();
        let req = NewDownloadRequest {
            repo_id: repo.id,
            host: repo.host.clone(),
            owner: repo.owner.clone(),
            repo: repo.name.clone(),
            full_name: repo.full_name.clone(),
            asset_id: asset.id,
            asset_name: asset.name.clone(),
            asset_url: asset.browser_download_url.clone(),
            asset_size: asset.size,
            expected_sha256: asset.expected_sha256(),
            checksum_urls,
            dest_dir: None,
            install_on_complete: install_now,
            silent_install: tweaks.silent_install,
        };
        match self.inner.downloads.clone().enqueue(req, true).await {
            Ok(id) => {
                let _ = self
                    .inner
                    .db
                    .set_kv(&format!("release_tag_{id}"), tag)
                    .await;
                self.toast_pair(
                    &format!("已加入下载队列：{}", asset.name),
                    &format!("Queued download: {}", asset.name),
                );
                let tasks = self.inner.downloads.list_tasks().await;
                self.refresh_downloads_ui(tasks);
                id
            }
            Err(e) => {
                let zh = self.state_guard().is_zh();
                self.toast(error_localized(&e, zh));
                String::new()
            }
        }
    }

    // ---------------- Details ----------------

    pub fn open_details_async(&self, repo: RepoSummary) {
        self.bg(move |c| async move {
            c.open_details_inner(repo).await;
        });
    }

    pub async fn open_details_inner(&self, repo: RepoSummary) {
        let is_zh = self.state_guard().is_zh();
        let session_id = {
            let mut st = self.state_guard();
            st.detail_session = st.detail_session.wrapping_add(1);
            st.detail_session
        };
        let _ = self.inner.db.record_view(&repo).await;
        self.record_discovery_event(&repo, "source", 0);
        let fresh_installed = self
            .inner
            .db
            .list_installed_apps()
            .await
            .unwrap_or_default();
        let r_for_ui = repo.clone();

        self.ui_run(move |ui, ctrl| {
            ui.set_show_details(true);
            ui.set_detail_tab(0);
            ui.set_detail_show_changelog(false);
            ui.set_detail_platform_filter(Platform::current().key().into());
            ui.set_detail_asset_filter_regex("".into());
            ui.set_detail_license_text("".into());
            ui.set_detail_status_banner(
                (if is_zh {
                    "正在加载版本与智能匹配安装包…"
                } else {
                    "Loading releases…"
                })
                .into(),
            );
            ui.set_detail_loading_releases(true);
            ui.set_detail_loading_readme(true);
            ui.set_detail_readme_blocks(rc_model(Vec::new()));
            ui.set_detail_changelog_blocks(rc_model(Vec::new()));
            ui.set_detail_translate_busy(false);
            ui.set_detail_translate_status("".into());
            ui.set_detail_has_translation(false);
            ui.set_detail_show_translated(true);
            ui.set_detail_releases(rc_model(Vec::new()));
            ui.set_detail_reviews(rc_model(Vec::new()));
            ui.set_detail_reviews_unavailable(false);
            ui.set_detail_review_status("".into());

            {
                let mut st = ctrl.state_guard();
                st.register_repos(std::slice::from_ref(&r_for_ui));
                st.installed = fresh_installed;
                st.refresh_installed_flags();
                st.detail_repo = Some(r_for_ui.clone());
                st.releases_raw.clear();
                st.expanded_releases.clear();
                st.rec_asset = None;
                st.rec_release_tag = None;
                st.asset_filter.clear();
                st.selected_line.clear();
                st.stable_only = false;
                st.show_changelog = false;
                st.license_text.clear();
                st.readme_blocks.clear();
                st.changelog_blocks.clear();
                st.readme_trans_text.clear();
                st.changelog_trans_text.clear();
                st.readme_show_translated = true;
                st.translate_busy = false;
                st.translate_status.clear();
                st.reviews_raw.clear();
                st.reviews_page = 1;
                st.my_review_state = None;
                st.push_installed_models(ui, &ctrl.inner.avatars);
                st.push_all_repo_models(ui, &ctrl.inner.avatars);
            }
        });

        if self.inner.avatars.get_cached(&repo.avatar_url).is_none() {
            let this = self.clone();
            let key = repo_key_of(&repo);
            self.inner.avatars.load(&repo.avatar_url, move |img| {
                this.ui_run(move |ui, _| patch_avatar_everywhere(ui, &key, &img.to_slint()));
            });
        }

        let owner = repo.owner.clone();
        let name = repo.name.clone();
        let host = repo.host.clone();
        let branch = repo.default_branch.clone();

        let (releases_res, readme_res) = tokio::join!(
            self.inner.github.releases(&owner, &name, &host, 1, 30),
            self.inner.github.readme(&owner, &name, &branch, &host),
        );

        match releases_res {
            Ok(rels) => {
                let non_draft: Vec<Release> = rels.into_iter().filter(|r| !r.draft).collect();
                let latest_body = non_draft
                    .iter()
                    .find(|r| !r.prerelease)
                    .or_else(|| non_draft.first())
                    .map(|r| r.body.clone())
                    .unwrap_or_default();
                let tag_label = non_draft
                    .first()
                    .map(|r| r.tag_name.clone())
                    .unwrap_or_default();

                let mirror_tpl = self.active_raw_mirror_template().await;
                let (cl_blocks, _cl_imgs) = render_markdown_blocks(
                    &latest_body,
                    &owner,
                    &name,
                    &branch,
                    &host,
                    mirror_tpl.as_deref(),
                );
                let count = non_draft.len();

                self.ui_run(move |ui, ctrl| {
                    {
                        let mut st = ctrl.state_guard();
                        st.releases_raw = non_draft;
                        if let Some(first) = st.releases_raw.first() {
                            let fid = first.id;
                            st.expanded_releases.insert(fid);
                        }
                        st.build_asset_map();
                        st.changelog_blocks = cl_blocks;
                        st.push_detail_release_models(ui);
                        st.push_recommendation_models(ui, Platform::current().key());
                        st.push_installed_models(ui, &ctrl.inner.avatars);
                    }
                    ui.set_detail_loading_releases(false);
                    let msg = if is_zh {
                        format!("已加载 {count} 个版本 · 最新标签 {tag_label}")
                    } else {
                        format!("Loaded {count} releases · latest {tag_label}")
                    };
                    ui.set_detail_status_banner(msg.into());
                });
            }
            Err(e) => {
                let msg = error_localized(&e, is_zh);
                self.ui_run(move |ui, _| {
                    ui.set_detail_loading_releases(false);
                    ui.set_detail_status_banner(msg.into());
                });
            }
        }

        match readme_res {
            Ok(md) => {
                let mirror_tpl = self.active_raw_mirror_template().await;
                let (blocks, images) = render_markdown_blocks(
                    &md,
                    &owner,
                    &name,
                    &branch,
                    &host,
                    mirror_tpl.as_deref(),
                );
                self.ui_run(move |ui, ctrl| {
                    {
                        let mut st = ctrl.state_guard();
                        st.readme_blocks = blocks;
                        ui.set_detail_readme_blocks(rc_model(crate::markdown::to_slint_md(
                            &st.readme_blocks,
                        )));
                    }
                    ui.set_detail_loading_readme(false);
                });
                self.load_readme_images(images);
            }
            Err(_) => {
                self.ui_run(move |ui, _| {
                    ui.set_detail_loading_readme(false);
                    ui.set_detail_readme_blocks(rc_model(Vec::new()));
                });
            }
        }

        let cur_session = self.state_guard().detail_session;
        let auto_tr = self.state_guard().tweaks.auto_translate_details;
        if cur_session == session_id && auto_tr {
            self.trigger_translate(false);
        }
    }

    async fn translate_blocks_async(
        &self,
        blocks: &[crate::markdown::RawMdBlock],
        target: &gs_forge::TranslateTarget,
        libre_url: &str,
        email: &str,
        scope: &str,
    ) -> (Vec<Option<String>>, usize, String) {
        use futures::StreamExt;
        let mut results: Vec<Option<String>> = vec![None; blocks.len()];
        let mut jobs: Vec<(usize, String, String)> = Vec::new();

        for (i, b) in blocks.iter().enumerate() {
            if !matches!(b.kind, 0 | 1 | 2 | 3 | 5 | 6) || b.text.trim().is_empty() {
                continue;
            }
            let ck = content_cache_key(&format!("{scope}::{}", b.text));
            if let Ok(Some(cached)) = self
                .inner
                .db
                .get_cached_translation(&ck, &target.bing_code)
                .await
            {
                results[i] = Some(cached);
            } else {
                jobs.push((i, ck, b.text.clone()));
            }
        }

        let mut used_provider = String::new();
        if !jobs.is_empty() {
            let translator = self.inner.translator.clone();
            let target_c = target.clone();
            let libre_s = libre_url.to_string();
            let email_s = email.to_string();
            let fetched = futures::stream::iter(jobs.into_iter().map(|(i, ck, text)| {
                let tr = translator.clone();
                let tc = target_c.clone();
                let ls = libre_s.clone();
                let es = email_s.clone();
                async move {
                    match tr.translate_text(&text, &tc, &ls, &es).await {
                        Ok(out) => Some((i, ck, out.text, out.provider)),
                        Err(e) => {
                            log::warn!("Block translation failed: {e}");
                            None
                        }
                    }
                }
            }))
            .buffered(4)
            .collect::<Vec<_>>()
            .await;

            for item in fetched.into_iter().flatten() {
                let (i, ck, text, provider) = item;
                let _ = self
                    .inner
                    .db
                    .put_cached_translation(&ck, &target.bing_code, &provider, &text)
                    .await;
                if used_provider.is_empty() {
                    used_provider = provider;
                }
                results[i] = Some(text);
            }
        }

        let count = results.iter().filter(|t| t.is_some()).count();
        (results, count, used_provider)
    }

    pub fn trigger_translate(&self, force: bool) {
        let (busy, session_id, readme, changelog, tweaks) = {
            let st = self.state_guard();
            (
                st.translate_busy,
                st.detail_session,
                st.readme_blocks.clone(),
                st.changelog_blocks.clone(),
                st.tweaks.clone(),
            )
        };
        if busy {
            if force {
                self.toast_pair("正在翻译中，请稍候…", "Translation already in progress");
            }
            return;
        }
        if readme.is_empty() && changelog.is_empty() {
            return;
        }

        let target = gs_forge::system_translate_target();
        let is_zh = tweaks.language == Language::ZhCn;
        let target_label = target.label(is_zh);
        let scope = if tweaks.libre_translate_url.trim().is_empty() {
            "bing".to_string()
        } else {
            format!("libre:{}", tweaks.libre_translate_url.trim())
        };

        {
            let mut st = self.state_guard();
            st.translate_busy = true;
            st.translate_status = if is_zh {
                format!("正在自动翻译为{target_label}（Bing 免费通道优先）…")
            } else {
                format!("Translating to {target_label} (free tier)…")
            };
        }
        let initial_status = self.state_guard().translate_status.clone();
        self.ui_run(move |ui, _| {
            ui.set_detail_translate_busy(true);
            ui.set_detail_translate_status(initial_status.into());
        });

        self.bg(move |c| async move {
            let (rm_res, rm_count, provider) = c
                .translate_blocks_async(
                    &readme,
                    &target,
                    &tweaks.libre_translate_url,
                    &tweaks.mymemory_email,
                    &scope,
                )
                .await;

            let cur_session = c.state_guard().detail_session;
            if cur_session != session_id {
                return;
            }

            c.ui_run(move |ui, ctrl| {
                let mut st = ctrl.state_guard();
                st.readme_trans_text = rm_res;
                st.readme_show_translated = rm_count > 0;
                ui.set_detail_show_translated(st.readme_show_translated);
                ui.set_detail_has_translation(rm_count > 0);
                let status = if rm_count > 0 {
                    if is_zh {
                        let prov = if provider.is_empty() {
                            "免费缓存".to_string()
                        } else {
                            provider.clone()
                        };
                        format!("已翻译为{target_label} · {prov} · 点上方按钮可切回原文")
                    } else {
                        format!("Translated to {target_label} · click above to view original")
                    }
                } else {
                    if is_zh {
                        format!("已显示原文（目标语言：{target_label}，点击“翻译 / 重翻”重试）")
                    } else {
                        format!("Showing original (target: {target_label})")
                    }
                };
                st.translate_status = status.clone();
                ui.set_detail_translate_status(status.into());
                ui.set_detail_readme_blocks(rc_model(crate::markdown::to_slint_md(
                    &st.displayed_readme_blocks(),
                )));
            });

            if !changelog.is_empty() {
                let (cl_res, _cl_count, _cl_prov) = c
                    .translate_blocks_async(
                        &changelog,
                        &target,
                        &tweaks.libre_translate_url,
                        &tweaks.mymemory_email,
                        &scope,
                    )
                    .await;
                let cur_session2 = c.state_guard().detail_session;
                if cur_session2 == session_id {
                    c.ui_run(move |ui, ctrl| {
                        let mut st = ctrl.state_guard();
                        st.changelog_trans_text = cl_res;
                        ui.set_detail_changelog_blocks(rc_model(crate::markdown::to_slint_md(
                            &st.displayed_changelog_blocks(),
                        )));
                    });
                }
            }

            let cur_session3 = c.state_guard().detail_session;
            if cur_session3 == session_id {
                {
                    let mut st = c.state_guard();
                    st.translate_busy = false;
                }
                c.ui_run(move |ui, ctrl| {
                    ctrl.state_guard().translate_busy = false;
                    ui.set_detail_translate_busy(false);
                });
            }
        });
    }

    pub async fn active_raw_mirror_template(&self) -> Option<String> {
        let mirror_id = self.state_guard().tweaks.mirror_id.clone();
        if mirror_id == "direct" {
            return None;
        }
        if mirror_id == "auto" {
            return None; // Direct raw via rustls is reliable; users can pin a specific mirror for acceleration
        }
        self.inner
            .mirrors
            .find_mirror(&mirror_id)
            .await
            .and_then(|m| m.url_template)
    }

    pub fn load_readme_images(&self, images: Vec<(usize, String)>) {
        let session_id = self.state_guard().detail_session;
        for (idx, url) in images.into_iter().take(36) {
            self.bg(move |c| async move {
                let client = c.inner.http.client();
                let res = tokio::time::timeout(Duration::from_secs(16), async {
                    let resp = client.get(&url).send().await.ok()?;
                    if !resp.status().is_success() {
                        return None;
                    }
                    let bytes = resp.bytes().await.ok()?;
                    if bytes.len() > 15 * 1024 * 1024 {
                        return None;
                    }
                    tokio::task::spawn_blocking(move || {
                        let img = image::load_from_memory(&bytes).ok()?;
                        let thumb = img.thumbnail(1100, 800);
                        let disp_h = ((thumb.height() as f32 / thumb.width().max(1) as f32) * 900.0)
                            .clamp(60.0, 380.0) as i32;
                        let rgba = thumb.to_rgba8();
                        let (tw, th) = rgba.dimensions();
                        let px = PixelImage {
                            bytes: std::sync::Arc::new(rgba.into_raw()),
                            width: tw,
                            height: th,
                        };
                        Some((px, disp_h))
                    })
                    .await
                    .ok()
                    .flatten()
                })
                .await;

                if let Ok(Some((sl_img, disp_h))) = res {
                    c.ui_run(move |ui, ctrl| {
                        let cur_seq = ctrl.state_guard().detail_session;
                        if cur_seq != session_id {
                            return;
                        }
                        let blocks = {
                            let mut st = ctrl.state_guard();
                            if let Some(b) = st.readme_blocks.get_mut(idx) {
                                b.img_px = Some(sl_img);
                                b.img_h = disp_h;
                            }
                            crate::markdown::to_slint_md(&st.displayed_readme_blocks())
                        };
                        ui.set_detail_readme_blocks(rc_model(blocks));
                    });
                }
            });
        }
    }

    pub fn handle_details_action(&self, action: &str, val: &str) {
        let val_s = val.to_string();
        match action {
            "download-only" | "download-install" => {
                let install_now = action == "download-install";
                self.bg(move |c| async move {
                    let info = {
                        let st = c.state_guard();
                        (
                            st.detail_repo.clone(),
                            st.rec_asset.clone(),
                            st.rec_release_tag.clone(),
                        )
                    };
                    if let (Some(repo), Some(asset), Some(tag)) = info {
                        c.enqueue_download(&repo, &tag, &asset, install_now, Vec::new())
                            .await;
                    }
                });
            }
            "asset-download" | "asset-download-install" => {
                let install_now = action == "asset-download-install";
                self.bg(move |c| async move {
                    let info = {
                        let st = c.state_guard();
                        st.asset_map
                            .get(&val_s)
                            .cloned()
                            .map(|(asset, tag)| (st.detail_repo.clone(), asset, tag))
                    };
                    if let Some((Some(repo), asset, tag)) = info {
                        c.enqueue_download(&repo, &tag, &asset, install_now, Vec::new())
                            .await;
                    }
                });
            }
            "choose-asset" => {
                self.ui_run(|ui, ctrl| {
                    let (rows, title) = {
                        let st = ctrl.state_guard();
                        let target_rel = st
                            .releases_raw
                            .iter()
                            .find(|r| Some(&r.tag_name) == st.rec_release_tag.as_ref())
                            .or_else(|| st.releases_raw.iter().find(|r| !r.assets.is_empty()))
                            .or_else(|| st.releases_raw.first());
                        let mut rows = Vec::new();
                        let mut title = String::new();
                        if let Some(rel) = target_rel {
                            title = rel.tag_name.clone();
                            for a in &rel.assets {
                                if asset_platform::is_checksum_or_signature_asset(&a.name) {
                                    continue;
                                }
                                rows.push(crate::models_map::asset_row(
                                    a,
                                    st.rec_asset.as_ref().map(|x| x.id == a.id).unwrap_or(false),
                                    None,
                                    Platform::current(),
                                ));
                            }
                        }
                        (rows, title)
                    };
                    ui.set_asset_picker_title(title.into());
                    ui.set_asset_picker_items(rc_model(rows));
                    ui.set_show_asset_dialog(true);
                });
            }
            "set-platform" => {
                self.ui_run(move |ui, ctrl| {
                    ui.set_detail_platform_filter(val_s.clone().into());
                    ctrl.state_guard().push_recommendation_models(ui, &val_s);
                });
            }
            "apply-filter" => {
                self.ui_run(move |ui, ctrl| {
                    ui.set_detail_asset_filter_regex(val_s.clone().into());
                    let pf = ui.get_detail_platform_filter().to_string();
                    let mut st = ctrl.state_guard();
                    st.asset_filter = val_s;
                    st.push_recommendation_models(ui, &pf);
                });
            }
            "toggle-stable" => {
                self.ui_run(move |ui, ctrl| {
                    let mut st = ctrl.state_guard();
                    st.stable_only = !st.stable_only;
                    st.push_detail_release_models(ui);
                });
            }
            "set-line" => {
                self.ui_run(move |ui, ctrl| {
                    let mut st = ctrl.state_guard();
                    st.selected_line = val_s;
                    st.push_detail_release_models(ui);
                });
            }
            "toggle-release" => {
                if let Ok(id) = val_s.parse::<i64>() {
                    self.ui_run(move |ui, ctrl| {
                        let mut st = ctrl.state_guard();
                        if st.expanded_releases.contains(&id) {
                            st.expanded_releases.remove(&id);
                        } else {
                            st.expanded_releases.insert(id);
                        }
                        st.push_detail_release_models(ui);
                    });
                }
            }
            "toggle-translate-view" => {
                self.ui_run(|ui, ctrl| {
                    let mut st = ctrl.state_guard();
                    let has_any = st.readme_trans_text.iter().any(|t| t.is_some())
                        || st.changelog_trans_text.iter().any(|t| t.is_some());
                    if has_any {
                        st.readme_show_translated = !st.readme_show_translated;
                    } else {
                        st.readme_show_translated = false;
                    }
                    ui.set_detail_show_translated(st.readme_show_translated);
                    ui.set_detail_readme_blocks(rc_model(crate::markdown::to_slint_md(
                        &st.displayed_readme_blocks(),
                    )));
                    ui.set_detail_changelog_blocks(rc_model(crate::markdown::to_slint_md(
                        &st.displayed_changelog_blocks(),
                    )));
                });
            }
            "retranslate" => {
                self.trigger_translate(true);
            }
            "refresh-releases" => {
                self.bg(|c| async move {
                    let repo = c.state_guard().detail_repo.clone();
                    if let Some(repo) = repo {
                        if let Ok(rels) = c
                            .inner
                            .github
                            .releases(&repo.owner, &repo.name, &repo.host, 1, 30)
                            .await
                        {
                            c.ui_run(move |ui, ctrl| {
                                let mut st = ctrl.state_guard();
                                st.releases_raw = rels.into_iter().filter(|r| !r.draft).collect();
                                st.build_asset_map();
                                let pf = ui.get_detail_platform_filter().to_string();
                                st.push_recommendation_models(ui, &pf);
                                ui.set_detail_loading_releases(false);
                            });
                        }
                    }
                });
            }
            "view-license" => {
                self.bg(|c| async move {
                    let repo = c.state_guard().detail_repo.clone();
                    if let Some(r) = repo {
                        match c
                            .inner
                            .github
                            .license_text(&r.owner, &r.name, &r.default_branch, &r.host)
                            .await
                        {
                            Ok(txt) => c.ui_run(move |ui, _| {
                                ui.set_detail_license_text(
                                    txt.chars().take(8000).collect::<String>().into(),
                                )
                            }),
                            Err(_) => c.ui_run(move |ui, _| {
                                ui.set_detail_license_text("LICENSE file not found via API".into())
                            }),
                        }
                    }
                });
            }
            "launch" => self.launch_app(val_s),
            "update" => self.update_installed_app(val_s),
            "uninstall" => self.confirm_uninstall(val_s),
            _ => {}
        }
    }

    pub fn handle_asset_dialog_action(&self, action: &str, asset_id_str: &str) {
        match action {
            "copy" => {
                let url = self
                    .state_guard()
                    .asset_map
                    .get(asset_id_str)
                    .map(|(a, _)| a.browser_download_url.clone())
                    .unwrap_or_default();
                if !url.is_empty() {
                    self.copy_text(url);
                }
            }
            "download" | "install" => {
                let install_now = action == "install";
                let id = asset_id_str.to_string();
                self.bg(move |c| async move {
                    let info = {
                        let st = c.state_guard();
                        st.asset_map
                            .get(&id)
                            .cloned()
                            .map(|(a, tag)| (st.detail_repo.clone(), a, tag))
                    };
                    if let Some((Some(repo), asset, tag)) = info {
                        c.ui_run(|ui, _| ui.set_show_asset_dialog(false));
                        c.enqueue_download(&repo, &tag, &asset, install_now, Vec::new())
                            .await;
                    }
                });
            }
            _ => {}
        }
    }

    // ---------------- Installed Apps ----------------

    pub fn launch_app(&self, app_id: String) {
        self.bg(move |c| async move {
            if c.inner.installer.launch(&app_id).await.is_err() {
                c.toast_pair("启动失败（可能尚未完成安装或已被卸载）", "Launch failed");
            }
        });
    }

    pub fn confirm_uninstall(&self, app_id: String) {
        self.ui_run(move |ui, ctrl| {
            let (app_name, is_zh) = {
                let st = ctrl.state_guard();
                (st.installed.iter().find(|a| a.id == app_id).map(|a| a.app_name.clone()).unwrap_or_else(|| "App".into()), st.is_zh())
            };
            ui.set_confirm_title(if is_zh { "确认卸载" } else { "Confirm uninstall" }.into());
            ui.set_confirm_message((if is_zh {
                format!("确定要卸载「{app_name}」吗？官方安装包将启动系统卸载程序，便携包将安全清理目录。")
            } else {
                format!("Uninstall \"{app_name}\"? Installer-based apps open the OS uninstaller; portable apps are cleaned up directly.")
            }).into());
            ctrl.state_guard().pending_confirm = Some(("uninstall-app".into(), app_id));
            ui.set_show_confirm_dialog(true);
        });
    }

    pub fn update_installed_app(&self, app_id: String) {
        self.bg(move |c| async move {
            let Some(app) = c.inner.db.get_installed_app(&app_id).await.unwrap_or(None) else {
                return;
            };
            let target = if let Some(t) = gs_install::updater::stored_update_target(&app) {
                Some(t)
            } else {
                let releases = c
                    .inner
                    .github
                    .releases(&app.owner, &app.repo, &app.host, 1, 20)
                    .await
                    .unwrap_or_default();
                let tweaks = c.state_guard().tweaks.clone();
                let updated = gs_install::updater::compute_update(
                    &app,
                    &releases,
                    &tweaks,
                    std::slice::from_ref(&app),
                );
                let _ = c.inner.db.upsert_installed_app(&updated).await;
                gs_install::updater::stored_update_target(&updated)
            };

            match target {
                Some(t) if !t.asset_url.is_empty() => {
                    if let Some(repo) = c.resolve_repo_for_app(&app).await {
                        let asset = ReleaseAsset {
                            id: t.asset_id,
                            name: t.asset_name,
                            label: None,
                            size: t.asset_size,
                            download_count: 0,
                            browser_download_url: t.asset_url,
                            content_type: String::new(),
                            digest: t.sha256.map(|s| format!("sha256:{s}")),
                            created_at: None,
                            updated_at: None,
                        };
                        c.enqueue_download(&repo, &t.release_tag, &asset, true, Vec::new())
                            .await;
                        c.toast_pair("开始下载更新版本", "Downloading update");
                    }
                }
                _ => c.toast_pair(
                    "当前已是最新版本或未找到适用更新包",
                    "Already up to date or no matching asset",
                ),
            }
        });
    }

    pub async fn resolve_repo_for_app(&self, app: &InstalledApp) -> Option<RepoSummary> {
        let key = repo_key(&app.host, &app.owner, &app.repo);
        let found_r = self.state_guard().find_repo(&key);
        if let Some(r) = found_r {
            return Some(r);
        }
        if app.owner == "external" || app.repo.is_empty() {
            return None;
        }
        self.inner
            .github
            .get_repo(&app.owner, &app.repo, &app.host)
            .await
            .ok()
    }

    pub async fn install_from_task_async(&self, task_id: &str) {
        let Some(task) = self.inner.downloads.get_task(task_id).await else {
            return;
        };
        let release_tag = self
            .inner
            .db
            .get_kv(&format!("release_tag_{task_id}"))
            .await
            .ok()
            .flatten()
            .or_else(|| gs_domain::utils::asset_variant::tag_version(Some(&task.asset_name)))
            .unwrap_or_else(|| "latest".into());

        let tweaks = self.state_guard().tweaks.clone();
        let input = InstallInput {
            repo_id: task.repo_id,
            host: task.host.clone(),
            owner: task.owner.clone(),
            repo: task.repo.clone(),
            full_name: task.full_name.clone(),
            asset_id: task.asset_id,
            asset_name: task.asset_name.clone(),
            asset_url: task.asset_url.clone(),
            asset_size: task.asset_size,
            asset_sha256: task.expected_sha256.clone(),
            file_path: task.file_path.clone(),
            release_tag,
            silent: task.silent_install || tweaks.silent_install,
            asset_filter_regex: None,
        };
        match self.inner.installer.install_downloaded(input).await {
            Ok(app) => {
                self.refresh_installed_from_db().await;
                if app.pending_install {
                    self.toast_pair(
                        "安装向导已启动，请按屏幕提示完成安装",
                        "Installer launched — follow the setup wizard",
                    );
                } else {
                    self.toast_pair(
                        &format!("已安装/解压成功：{}", app.app_name),
                        &format!("Installed: {}", app.app_name),
                    );
                }
            }
            Err(DomainError::Unsupported(msg)) => {
                self.toast(&msg);
            }
            Err(e) => {
                self.toast_pair(
                    &format!("安装未完成：{}", e.kind_key()),
                    &format!("Install failed: {}", e.kind_key()),
                );
            }
        }
    }

    pub async fn refresh_installed_from_db(&self) {
        let apps = self
            .inner
            .db
            .list_installed_apps()
            .await
            .unwrap_or_default();
        self.ui_run(move |ui, ctrl| {
            let mut st = ctrl.state_guard();
            st.installed = apps;
            st.refresh_installed_flags();
            st.push_installed_models(ui, &ctrl.inner.avatars);
            st.push_all_repo_models(ui, &ctrl.inner.avatars);
            if st.detail_repo.is_some() {
                st.push_detail_release_models(ui);
            }
        });
    }

    pub async fn check_all_updates_async(&self) {
        self.ui_run(|ui, _| {
            ui.set_lib_busy(true);
            ui.set_lib_status_text("正在检查所有已安装应用的更新…".into());
        });
        let apps = self
            .inner
            .db
            .list_installed_apps()
            .await
            .unwrap_or_default();
        let tweaks = self.state_guard().tweaks.clone();

        let mut repo_keys: Vec<(String, String, String, String)> = Vec::new();
        let mut seen = HashSet::new();
        for a in &apps {
            let rk = a.repo_key();
            if seen.insert(rk) {
                repo_keys.push((
                    a.repo_key(),
                    a.owner.clone(),
                    a.repo.clone(),
                    a.host.clone(),
                ));
            }
        }

        let gh = &self.inner.github;
        let releases_vec: Vec<(String, Vec<Release>)> =
            futures::future::join_all(repo_keys.into_iter().map(
                |(rk, owner, repo, host)| async move {
                    let rels = gh
                        .releases(&owner, &repo, &host, 1, 25)
                        .await
                        .unwrap_or_default();
                    (rk, rels)
                },
            ))
            .await;

        let mut map = HashMap::new();
        for (k, v) in releases_vec {
            map.insert(k, v);
        }
        let updated = self
            .inner
            .installer
            .check_updates_for(&apps, &map, &tweaks)
            .await;
        let upd_count = updated.iter().filter(|a| a.update_available).count();

        self.ui_run(move |ui, _| {
            ui.set_lib_busy(false);
            ui.set_lib_status_text(format!("检查完成：发现 {upd_count} 个可更新应用").into());
        });
        self.refresh_installed_from_db().await;
        self.toast_pair(
            &format!("检查更新完成：发现 {upd_count} 个可用更新"),
            &format!("Update check complete: {upd_count} updates found"),
        );
    }

    pub async fn scan_system_async(&self) {
        self.ui_run(|ui, _| {
            ui.set_lib_busy(true);
            ui.set_lib_status_text("正在扫描本机已安装的软件…".into());
        });
        match self.inner.installer.scan_system_apps().await {
            Ok(pkgs) => {
                let count = pkgs.len();
                self.ui_run(move |ui, ctrl| {
                    {
                        let mut st = ctrl.state_guard();
                        st.system_packages = pkgs
                            .into_iter()
                            .map(|pkg| SystemPackageOwned {
                                pkg,
                                imported: false,
                                matched_repo: String::new(),
                            })
                            .collect();
                        st.system_filtered = st.system_packages.clone();
                        st.push_system_models(ui);
                    }
                    ui.set_lib_busy(false);
                    ui.set_lib_status_text(
                        format!("扫描到 {count} 个本机软件（点击「匹配 GitHub」可自动关联仓库）")
                            .into(),
                    );
                });
            }
            Err(_) => {
                self.ui_run(|ui, _| {
                    ui.set_lib_busy(false);
                    ui.set_lib_status_text("本机软件扫描失败".into());
                });
            }
        }
    }

    pub fn filter_system_packages(&self, query: String) {
        self.ui_run(move |ui, ctrl| {
            let q = query.trim().to_lowercase();
            {
                let mut st = ctrl.state_guard();
                st.system_filtered = if q.is_empty() {
                    st.system_packages.clone()
                } else {
                    st.system_packages
                        .iter()
                        .filter(|p| {
                            p.pkg.name.to_lowercase().contains(&q)
                                || p.pkg.publisher.to_lowercase().contains(&q)
                        })
                        .cloned()
                        .collect()
                };
                st.push_system_models(ui);
            }
        });
    }

    pub async fn match_system_github_async(&self) {
        self.ui_run(|ui, _| {
            ui.set_lib_busy(true);
            ui.set_lib_status_text("正在通过官方接口匹配 GitHub 仓库…".into());
        });
        let candidates: Vec<gs_domain::SystemPackage> = self
            .state_guard()
            .system_packages
            .iter()
            .take(200)
            .map(|p| p.pkg.clone())
            .collect();
        if candidates.is_empty() {
            self.ui_run(|ui, _| {
                ui.set_lib_busy(false);
                ui.set_lib_status_text("请先点击「扫描本机软件」".into());
            });
            return;
        }

        match self
            .inner
            .github
            .external_match(Platform::current(), &candidates)
            .await
        {
            Ok(entries) => {
                self.ui_run(move |ui, ctrl| {
                    let matched = {
                        let mut st = ctrl.state_guard();
                        for entry in entries {
                            if let Some(first) = entry.candidates.first() {
                                st.system_repo_map.insert(
                                    entry.package_name.clone(),
                                    format!("{}/{}", first.owner, first.repo),
                                );
                            }
                        }
                        let map = st.system_repo_map.clone();
                        for item in &mut st.system_packages {
                            if let Some(m) = map
                                .get(&item.pkg.install_location)
                                .or_else(|| map.get(&item.pkg.name))
                            {
                                item.matched_repo = m.clone();
                            }
                        }
                        let snapshot = st.system_packages.clone();
                        for item in &mut st.system_filtered {
                            if let Some(src) = snapshot.iter().find(|p| {
                                p.pkg.name == item.pkg.name && p.pkg.version == item.pkg.version
                            }) {
                                item.matched_repo = src.matched_repo.clone();
                            }
                        }
                        let m = st
                            .system_packages
                            .iter()
                            .filter(|p| !p.matched_repo.is_empty())
                            .count();
                        st.push_system_models(ui);
                        m
                    };
                    ui.set_lib_busy(false);
                    ui.set_lib_status_text(
                        format!("匹配完成：{matched} 个本机软件已关联到 GitHub 仓库").into(),
                    );
                });
            }
            Err(e) => {
                let msg = format!(
                    "GitHub 匹配服务暂不可用（{}），仍可点击「导入」手动加入应用库",
                    e.kind_key()
                );
                self.ui_run(move |ui, _| {
                    ui.set_lib_busy(false);
                    ui.set_lib_status_text(msg.into());
                });
            }
        }
    }

    pub async fn import_system_index_async(&self, index: usize) {
        let item = { self.state_guard().system_filtered.get(index).cloned() };
        let Some(item) = item else { return };

        let mut matched_repo: Option<RepoSummary> = None;
        if !item.matched_repo.is_empty() {
            if let Some((owner, name)) = item.matched_repo.split_once('/') {
                matched_repo = self
                    .inner
                    .github
                    .get_repo(owner, name, "github.com")
                    .await
                    .ok();
            }
        }
        let mut pkg = item.pkg.clone();
        if pkg.version.is_empty() {
            if let Some(r) = &matched_repo {
                if let Ok(rel) = self
                    .inner
                    .github
                    .latest_release(&r.owner, &r.name, &r.host)
                    .await
                {
                    pkg.version = rel.tag_name;
                }
            }
        }
        let pkg_name = pkg.name.clone();
        match self
            .inner
            .installer
            .record_external_package(&pkg, matched_repo.as_ref())
            .await
        {
            Ok(_) => {
                self.refresh_installed_from_db().await;
                self.ui_run(move |ui, ctrl| {
                    let mut st = ctrl.state_guard();
                    for p in &mut st.system_filtered {
                        if p.pkg.name == pkg_name {
                            p.imported = true;
                        }
                    }
                    for p in &mut st.system_packages {
                        if p.pkg.name == pkg_name {
                            p.imported = true;
                        }
                    }
                    st.push_system_models(ui);
                });
                self.toast_pair("已导入到「应用库」", "Imported into Apps library");
            }
            Err(_) => self.toast_pair("导入失败", "Import failed"),
        }
    }

    pub fn handle_app_action(&self, action: &str, app_id: &str) {
        let id = app_id.to_string();
        match action {
            "launch" => self.launch_app(id),
            "uninstall" => self.confirm_uninstall(id),
            "update" => self.update_installed_app(id),
            "details" => {
                self.bg(move |c| async move {
                    if let Ok(Some(app)) = c.inner.db.get_installed_app(&id).await {
                        if let Some(repo) = c.resolve_repo_for_app(&app).await {
                            c.open_details_inner(repo).await;
                        }
                    }
                });
            }
            _ => {}
        }
    }

    pub async fn run_confirm_action(&self, action_key: &str, arg: &str) {
        match action_key {
            "uninstall-app" => match self.inner.installer.uninstall(arg).await {
                Ok(UninstallOutcome::RemovedCompletely) => {
                    self.toast_pair("已彻底卸载并移除记录", "Uninstalled and record removed");
                    self.refresh_installed_from_db().await;
                }
                Ok(UninstallOutcome::UninstallerLaunched) => {
                    self.toast_pair(
                        "已启动系统卸载程序（15 秒后自动清理列表记录）",
                        "Uninstaller launched",
                    );
                    let id = arg.to_string();
                    self.bg(move |c| async move {
                        tokio::time::sleep(Duration::from_secs(15)).await;
                        let _ = c.inner.installer.forget(&id).await;
                        c.refresh_installed_from_db().await;
                    });
                }
                Ok(UninstallOutcome::NeedsManualRemoval) => {
                    let _ = self.inner.installer.forget(arg).await;
                    self.refresh_installed_from_db().await;
                    self.toast_pair("已移除跟踪记录（残留目录可手动删除）", "Tracking removed");
                }
                Err(_) => self.toast_pair("卸载操作未完成", "Uninstall failed"),
            },
            "logout" => {
                self.inner.auth.logout();
                self.save_secrets(|s| {
                    s.github_token = None;
                    s.github_login = None;
                });
                {
                    let mut st = self.state_guard();
                    st.user_login = None;
                    st.user_profile = None;
                    st.starred_items.clear();
                }
                self.update_github_login_ui(false, "", None);
                self.ui_run(|ui, _| ui.set_starred_items(rc_model(Vec::new())));
                self.toast_pair("已退出 GitHub 登录", "Signed out from GitHub");
            }
            "delete-collection" => {
                let _ = self.inner.db.delete_collection(arg).await;
                self.do_fav_tab_async(1).await;
                self.select_collection_async(String::new()).await;
            }
            _ => {}
        }
    }

    pub fn handle_task_action(&self, action: &str, id: &str) {
        let action_s = action.to_string();
        let id_s = id.to_string();
        self.bg(move |c| async move {
            match action_s.as_str() {
                "pause" => c.inner.downloads.pause(&id_s).await,
                "resume" => c.inner.downloads.clone().resume(&id_s).await,
                "cancel" => c.inner.downloads.cancel(&id_s).await,
                "remove" => c.inner.downloads.remove(&id_s, false).await,
                "open-folder" => {
                    if let Some(t) = c.inner.downloads.get_task(&id_s).await {
                        if let Some(parent) = std::path::Path::new(&t.file_path).parent() {
                            let p = parent.to_path_buf();
                            let _ = tokio::task::spawn_blocking(move || open::that(p)).await;
                        }
                    }
                }
                "install" => c.install_from_task_async(&id_s).await,
                _ => {}
            }
            let tasks = c.inner.downloads.list_tasks().await;
            c.refresh_downloads_ui(tasks);
        });
    }

    // ---------------- Dev Profile ----------------

    pub async fn query_dev_async(&self, raw_query: String, explicit_host: Option<String>) {
        let mut q = raw_query.trim().to_string();
        let mut host = explicit_host.unwrap_or_else(|| "github.com".into());
        if let Ok(u) = url::Url::parse(&q) {
            if let Some(h) = u.host_str() {
                host = h.to_string();
            }
            q = u
                .path()
                .trim_matches('/')
                .split('/')
                .next()
                .unwrap_or("")
                .to_string();
        } else if let Some((user, h)) = q.split_once('@') {
            if h.contains('.') {
                host = h.to_string();
                q = user.to_string();
            }
        } else if q.contains('/') {
            let parts: Vec<&str> = q.split('/').collect();
            if parts.len() >= 2 {
                if parts[0].contains('.') {
                    host = parts[0].to_string();
                    q = parts[1].to_string();
                } else {
                    q = parts[1].to_string();
                }
            }
        }
        q = q.trim_matches('/').to_string();
        if q.is_empty() {
            return;
        }

        self.ui_run(|ui, _| ui.set_dev_loading(true));
        let profile_res = self.inner.github.user_profile(&q, &host).await;
        let repos_res = self.inner.github.user_repos(&q, &host, 1, 50).await;

        match (profile_res, repos_res) {
            (Ok(profile), repos_r) => {
                let mut repos_sorted = repos_r.unwrap_or_default();
                repos_sorted.sort_by(|a, b| b.stars.cmp(&a.stars));
                let avatar_url = profile.avatar_url.clone();
                let login_c = profile.login.clone();
                let is_zh = self.state_guard().is_zh();
                let stats = format!(
                    "{}: {}    ·    {}: {}    ·    {}: {}",
                    if is_zh { "关注者" } else { "Followers" },
                    profile.followers,
                    if is_zh { "正在关注" } else { "Following" },
                    profile.following,
                    if is_zh { "公开仓库" } else { "Repos" },
                    profile.public_repos,
                );
                let meta = [profile.company.clone(), profile.location.clone()]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join("  ·  ");
                let repos_for_avatars = repos_sorted.clone();

                self.ui_run(move |ui, ctrl| {
                    ui.set_dev_login(login_c.clone().into());
                    ui.set_dev_login_query(login_c.clone().into());
                    ui.set_dev_name(profile.name.clone().unwrap_or_default().into());
                    ui.set_dev_bio(profile.bio.clone().unwrap_or_default().into());
                    ui.set_dev_stats(stats.into());
                    ui.set_dev_meta(meta.into());
                    ui.set_dev_url(profile.html_url.clone().into());
                    ui.set_dev_has_profile(true);
                    ui.set_dev_loading(false);

                    let mut st = ctrl.state_guard();
                    st.register_repos(&repos_sorted);
                    st.dev_repos = repos_sorted;
                    st.dev_login_current = login_c;
                    st.dev_host_current = host;
                    st.push_all_repo_models(ui, &ctrl.inner.avatars);
                });

                let this = self.clone();
                self.inner.avatars.load(&avatar_url, move |img| {
                    this.ui_run(move |ui, _| ui.set_dev_avatar(img.to_slint()));
                });
                self.schedule_repo_avatars(&repos_for_avatars);
            }
            (Err(e), _) => {
                self.ui_run(|ui, _| ui.set_dev_loading(false));
                self.toast_pair(
                    "未找到该用户",
                    &format!("Developer lookup failed: {}", e.kind_key()),
                );
            }
        }
    }

    // ---------------- Settings ----------------

    pub async fn apply_setting_kind(&self, kind: &str, snapshot: SettingsSnapshot) {
        let privacy_snapshot = snapshot.clone();
        {
            let mut st = self.state_guard();
            match kind {
                "theme" => {
                    st.tweaks.theme_mode = match snapshot.theme_idx {
                        0 => ThemeMode::Light,
                        2 => ThemeMode::Amoled,
                        _ => ThemeMode::Dark,
                    };
                }
                "accent" => st.tweaks.accent_color = snapshot.accent_color,
                "lang" => {
                    st.tweaks.language = if snapshot.lang_idx == 1 {
                        Language::En
                    } else {
                        Language::ZhCn
                    }
                }
                "threads" => {
                    st.tweaks.connections_per_download = (snapshot.threads as u32).clamp(1, 256);
                    st.tweaks.concurrent_downloads = (snapshot.concurrent as u32).clamp(1, 16);
                }
                "switches" => {
                    st.tweaks.silent_install = snapshot.silent_install;
                    st.tweaks.auto_install_after_download = snapshot.auto_install;
                    st.tweaks.verify_sha256 = snapshot.verify_sha;
                    st.tweaks.show_archives = snapshot.show_archives;
                    st.tweaks.backend_enabled = snapshot.backend_enabled;
                    self.inner
                        .http
                        .set_backend_enabled(snapshot.backend_enabled);
                    st.tweaks.auto_translate_details = snapshot.auto_translate;
                }
                "translate-extra" => {
                    st.tweaks.auto_translate_details = snapshot.auto_translate;
                    st.tweaks.libre_translate_url = snapshot.libre_url.trim().to_string();
                    st.tweaks.mymemory_email = snapshot.my_email.trim().to_string();
                }
                "client-id" => st.tweaks.github_client_id = snapshot.client_id,
                _ => {}
            }
        }

        let tweaks = self.state_guard().tweaks.clone();
        let _ = self.inner.db.save_tweaks(&tweaks).await;
        self.inner
            .downloads
            .update_config(
                tweaks.concurrent_downloads,
                tweaks.connections_per_download,
                &tweaks.mirror_id,
                tweaks.verify_sha256,
            )
            .await;
        self.inner.mirrors.sync_from_tweaks(&tweaks).await;

        if kind == "translate-extra" {
            self.toast_pair("翻译设置已保存", "Translation settings saved");
            let has_detail_open = self.state_guard().detail_repo.is_some();
            if has_detail_open && tweaks.auto_translate_details {
                self.trigger_translate(true);
            }
        }

        if matches!(
            kind,
            "privacy"
                | "ai-save"
                | "ai-analyze"
                | "ai-export"
                | "onboarding"
                | "clear-personal-data"
        ) {
            self.handle_discovery_setting(kind, privacy_snapshot).await;
        }

        if kind == "theme" || kind == "accent" || kind == "lang" {
            let is_zh = tweaks.language == Language::ZhCn;
            self.ui_run(move |ui, ctrl| {
                ctrl.apply_theme_to(ui);
                let page = ui.get_page();
                update_page_title(ui, page, is_zh);
            });
        }
    }

    pub async fn apply_proxy_async(&self, enabled: bool, url: String) {
        let proxy = ProxyConfig {
            enabled,
            url: url.trim().to_string(),
        };
        if enabled && proxy.url.is_empty() {
            self.ui_run(|ui, _| {
                ui.set_settings_proxy_status("请填写代理地址，例如 http://127.0.0.1:7890".into())
            });
            return;
        }
        match self.inner.http.set_proxy(proxy.clone()) {
            Ok(_) => {
                {
                    let mut st = self.state_guard();
                    st.tweaks.proxy = proxy.clone();
                }
                let t = self.state_guard().tweaks.clone();
                let _ = self.inner.db.save_tweaks(&t).await;
                self.ui_run(|ui, _| {
                    ui.set_settings_proxy_status("代理已应用，正在测试 GitHub 连通性…".into())
                });

                if let Ok(client) = HttpContext::build_client(&proxy, 12) {
                    match client.get("https://api.github.com/rate_limit").send().await {
                        Ok(r) if r.status().is_success() => {
                            self.ui_run(|ui, _| {
                                ui.set_settings_proxy_status(
                                    "√ 代理连接正常，GitHub API 可达（未改动系统代理）".into(),
                                )
                            });
                        }
                        _ => {
                            self.ui_run(|ui, _| {
                                ui.set_settings_proxy_status(
                                    "⚠ 代理已保存，但连接 GitHub 测试超时/失败，请检查地址端口"
                                        .into(),
                                )
                            });
                        }
                    }
                }
            }
            Err(e) => {
                self.ui_run(move |ui, _| {
                    ui.set_settings_proxy_status(format!("代理地址无效: {e}").into())
                });
            }
        }
    }

    pub async fn test_mirrors_async(&self) {
        self.ui_run(|ui, _| {
            ui.set_settings_mirror_status("正在并发测速所有镜像（约 8 秒）…".into())
        });
        let mirrors = self.inner.mirrors.probe_all().await;
        let best = mirrors
            .iter()
            .filter(|m| m.id != "direct")
            .filter_map(|m| m.latency_ms.map(|ms| (m.name.clone(), ms)))
            .min_by_key(|(_, ms)| *ms);

        self.ui_run(move |ui, ctrl| {
            let rows = ctrl.state_guard().build_mirror_rows(
                &mirrors,
                &ctrl
                    .inner
                    .mirror_health
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()),
            );
            ui.set_settings_mirrors(rc_model(rows));
            let msg = match best {
                Some((name, ms)) => format!("测速完成！最快社区镜像: {name}（{ms} ms）"),
                None => "测速完成，社区镜像响应较慢，建议直连或切换其他镜像".into(),
            };
            ui.set_settings_mirror_status(msg.into());
        });
    }

    pub async fn add_custom_mirror_async(&self, template: String) {
        let t = template.trim().to_string();
        if !t.starts_with("http") {
            self.toast_pair(
                "镜像模板需以 https:// 开头，并包含 {url}",
                "Mirror template must start with https:// and contain {url}",
            );
            return;
        }
        let id = format!("custom_{}", &uuid::Uuid::new_v4().to_string()[..8]);
        let name = url::Url::parse(&t)
            .ok()
            .and_then(|u| u.host_str().map(|s| s.to_string()))
            .unwrap_or_else(|| "Custom Mirror".into());
        let m = MirrorConfig {
            id,
            name,
            url_template: Some(if t.contains("{url}") {
                t
            } else {
                format!("{t}/{{url}}")
            }),
            mirror_type: MirrorType::Custom,
            latency_ms: None,
            enabled: true,
            traffic_kinds: vec![TrafficKind::ReleaseAsset, TrafficKind::RawFile],
        };
        {
            let mut st = self.state_guard();
            st.tweaks.custom_mirrors.push(m);
        }
        let tweaks = self.state_guard().tweaks.clone();
        let _ = self.inner.db.save_tweaks(&tweaks).await;
        self.inner.mirrors.sync_from_tweaks(&tweaks).await;
        self.ui_run(|ui, _| ui.set_settings_custom_mirror("".into()));
        self.push_mirror_rows_async().await;
        self.toast_pair("自定义镜像已添加", "Custom mirror added");
    }

    pub async fn remove_mirror_async(&self, id: &str) {
        {
            let mut st = self.state_guard();
            st.tweaks.custom_mirrors.retain(|m| m.id != id);
            if st.tweaks.mirror_id == id {
                st.tweaks.mirror_id = "auto".into();
            }
        }
        let tweaks = self.state_guard().tweaks.clone();
        let _ = self.inner.db.save_tweaks(&tweaks).await;
        self.inner
            .downloads
            .update_config(
                tweaks.concurrent_downloads,
                tweaks.connections_per_download,
                &tweaks.mirror_id,
                tweaks.verify_sha256,
            )
            .await;
        self.inner.mirrors.sync_from_tweaks(&tweaks).await;
        let mid = self.state_guard().tweaks.mirror_id.clone();
        self.ui_run(move |ui, _| ui.set_settings_mirror_id(mid.into()));
        self.push_mirror_rows_async().await;
    }

    pub async fn add_host_token_async(&self, host: String, token: String) {
        let h = host.trim().to_string();
        let t = token.trim().to_string();
        if h.is_empty() || t.is_empty() {
            self.ui_run(|ui, _| ui.set_settings_token_status("域名和 Token 不能为空".into()));
            return;
        }
        self.ui_run(|ui, _| ui.set_settings_token_status("正在验证 Token…".into()));
        match self.inner.auth.validate_host_token(&h, &t).await {
            Ok(login_name) => {
                let normalized = gs_forge::http::normalize_host_key(&h);
                let entry = HostToken {
                    host: normalized.clone(),
                    token: t,
                    display_name: login_name.clone(),
                    created_at: chrono::Utc::now().timestamp_millis(),
                };
                self.save_secrets(|s| {
                    s.host_tokens.retain(|x| x.host != normalized);
                    s.host_tokens.push(entry);
                });
                let list = {
                    self.inner
                        .secrets
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .host_tokens
                        .clone()
                };
                self.ui_run(move |ui, ctrl| {
                    ui.set_settings_token_value("".into());
                    ui.set_settings_token_status(
                        format!("已验证并加密保存（用户: {login_name}）").into(),
                    );
                    ctrl.push_host_token_rows_ui(ui, &list);
                });
            }
            Err(e) => {
                let msg = format!("Token 验证失败: {}", e.kind_key());
                self.ui_run(move |ui, _| ui.set_settings_token_status(msg.into()));
            }
        }
    }

    pub async fn remove_host_token_async(&self, host: &str) {
        self.save_secrets(|s| s.host_tokens.retain(|x| x.host != host));
        let list = {
            self.inner
                .secrets
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .host_tokens
                .clone()
        };
        self.ui_run(move |ui, ctrl| {
            ctrl.push_host_token_rows_ui(ui, &list);
            ui.set_settings_token_status("已删除该主机 Token".into());
        });
    }

    // ---------------- Auth Flows ----------------

    pub fn open_login_dialog(&self) {
        let client_id = self.state_guard().tweaks.github_client_id.clone();
        let pat_url = AuthService::pre_scoped_pat_url();
        let oauth_url = AuthService::pre_scoped_oauth_url(&client_id);
        self.ui_run(move |ui, _| {
            ui.set_login_pat_url(pat_url.into());
            ui.set_login_oauth_url(oauth_url.into());
            ui.set_login_status_text("".into());
            ui.set_show_login_dialog(true);
        });
    }

    pub async fn submit_pat_async(&self, token: String) {
        self.ui_run(|ui, _| {
            ui.set_login_busy(true);
            ui.set_login_status_text("正在验证 GitHub Token…".into());
        });
        match self.inner.auth.login_with_pat_resilient(&token).await {
            Ok((login, profile)) => {
                let display_login = profile.as_ref().map(|p| p.login.clone()).unwrap_or(login);
                self.save_secrets(|s| {
                    s.github_token = Some(token);
                    s.github_login = Some(display_login.clone());
                });
                {
                    let mut st = self.state_guard();
                    st.user_login = Some(display_login.clone());
                }
                self.ui_run(|ui, _| {
                    ui.set_login_busy(false);
                    ui.set_login_status_text("登录成功！".into());
                    ui.set_login_pat_text("".into());
                    ui.set_show_login_dialog(false);
                });
                self.update_github_login_ui(true, &display_login, None);
                self.refresh_current_user().await;
                self.toast_pair("GitHub 登录成功！", "Signed in to GitHub!");
            }
            Err(e) => {
                let msg = if matches!(e, DomainError::Unauthorized) {
                    "Token 无效或已过期，请使用上方「已选好权限」链接重新生成".to_string()
                } else {
                    format!("登录失败: {}", e.kind_key())
                };
                self.ui_run(move |ui, _| {
                    ui.set_login_busy(false);
                    ui.set_login_status_text(msg.into());
                });
            }
        }
    }

    pub async fn start_device_flow_async(&self) {
        self.cancel_device_flow();

        let client_id = self.state_guard().tweaks.github_client_id.clone();
        self.ui_run(|ui, _| {
            ui.set_login_busy(true);
            ui.set_login_status_text("正在向 GitHub 申请设备验证码…".into());
        });

        match self.inner.auth.start_device_flow(&client_id).await {
            Ok(start) => {
                let (tx, rx) = watch::channel(false);
                *self
                    .inner
                    .device_cancel
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()) = Some(tx);
                let done = Arc::new(std::sync::atomic::AtomicBool::new(false));

                let start_for_ui = start.clone();
                self.ui_run(move |ui, _| {
                    ui.set_login_busy(false);
                    ui.set_login_device_code(start_for_ui.user_code.clone().into());
                    ui.set_login_device_uri(start_for_ui.verification_uri.clone().into());
                    ui.set_login_status_text(
                        "请在浏览器打开 GitHub 授权页并输入上方验证码（正在自动轮询…）".into(),
                    );
                });

                let expires = start.expires_in;
                let done_cd = done.clone();
                self.bg(move |c| async move {
                    let start_t = Instant::now();
                    while !done_cd.load(std::sync::atomic::Ordering::Relaxed) {
                        let rem = expires.saturating_sub(start_t.elapsed().as_secs());
                        if rem == 0 {
                            break;
                        }
                        c.ui_run(move |ui, _| {
                            ui.set_login_device_remaining(
                                format!(
                                    "验证码有效期剩余 {:02}:{:02} · 权限已由 OAuth 应用预设",
                                    rem / 60,
                                    rem % 60
                                )
                                .into(),
                            );
                        });
                        tokio::time::sleep(Duration::from_secs(1)).await;
                    }
                });

                let res = self
                    .inner
                    .auth
                    .poll_device_flow_until_done(&client_id, &start, rx)
                    .await;
                done.store(true, std::sync::atomic::Ordering::Relaxed);

                match res {
                    Ok(token) => {
                        self.submit_pat_async(token).await;
                    }
                    Err(e) => {
                        let msg = match e {
                            DomainError::AuthorizationExpired => {
                                "验证码已过期，请重新获取设备验证码"
                            }
                            DomainError::AccessDenied => "授权被取消（Access denied）",
                            DomainError::Cancelled => "已取消设备码登录",
                            _ => "设备码登录超时或网络异常，可改用「Token（权限已选好）」登录",
                        };
                        self.ui_run(move |ui, _| {
                            ui.set_login_status_text(msg.into());
                            ui.set_login_busy(false);
                        });
                    }
                }
            }
            Err(e) => {
                self.ui_run(move |ui, _| {
                    ui.set_login_busy(false);
                    ui.set_login_status_text(
                        format!(
                            "无法连接 GitHub 设备授权服务（{}），请使用 Token 登录方式",
                            e.kind_key()
                        )
                        .into(),
                    );
                });
            }
        }
    }

    pub fn cancel_device_flow(&self) {
        if let Some(tx) = self
            .inner
            .device_cancel
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            let _ = tx.send_replace(true);
        }
    }

    pub async fn consume_handoff_async(&self, input: String) {
        self.ui_run(|ui, _| {
            ui.set_login_busy(true);
            ui.set_login_status_text("正在兑换 OAuth 授权令牌…".into());
        });
        match self.inner.auth.consume_oauth_handoff(&input).await {
            Ok(token) => self.submit_pat_async(token).await,
            Err(e) => {
                self.ui_run(move |ui, _| {
                    ui.set_login_busy(false);
                    ui.set_login_status_text(
                        format!(
                            "授权兑换失败（{}）：请确认回调链接完整，或直接复制 Token 粘贴到第一页",
                            e.kind_key()
                        )
                        .into(),
                    );
                });
            }
        }
    }

    // ---------------- Reviews ----------------

    pub async fn load_reviews_async(&self, page: u32, append: bool) {
        let repo = self.state_guard().detail_repo.clone();
        let Some(repo) = repo else { return };

        self.ui_run(|ui, _| ui.set_detail_reviews_loading(true));

        let (sort, rating_filter, fresh_nonce, prev_reviews) = {
            let mut st = self.state_guard();
            if let Some((ref _nonce, when)) = st.review_fresh_nonce {
                if when.elapsed() > Duration::from_secs(300) {
                    st.review_fresh_nonce = None;
                }
            }
            let nonce = st.review_fresh_nonce.as_ref().map(|(n, _)| n.clone());
            let prev = if append {
                st.reviews_raw.clone()
            } else {
                Vec::new()
            };
            (st.review_sort.clone(), st.review_rating_filter, nonce, prev)
        };

        let sort_param = if sort.starts_with('5') || sort.starts_with('4') || sort.starts_with('3')
        {
            "top"
        } else {
            &sort
        };

        let list_res = self
            .inner
            .reviews
            .list_reviews(
                &repo.owner,
                &repo.name,
                &repo.host,
                sort_param,
                rating_filter,
                page,
                20,
                fresh_nonce.as_deref(),
            )
            .await;
        let my_res = if self.inner.http.github_token().is_some() {
            self.inner
                .reviews
                .my_state(&repo.owner, &repo.name, &repo.host)
                .await
                .ok()
        } else {
            None
        };

        match list_res {
            Ok(mut p) => {
                if sort == "5" || sort == "4" || sort == "3" {
                    let target: u32 = sort.parse().unwrap_or(5);
                    p.reviews.retain(|r| r.rating == target);
                }
                let summary_avg = p.summary.average;
                let summary_count = p.summary.count;
                let mut hist_fracs = [0f32; 5];
                let max_bucket = p
                    .summary
                    .histogram
                    .values()
                    .copied()
                    .max()
                    .unwrap_or(1)
                    .max(1) as f32;
                for i in 1..=5 {
                    let v = p
                        .summary
                        .histogram
                        .get(&i.to_string())
                        .copied()
                        .unwrap_or(0) as f32;
                    hist_fracs[i - 1] = v / max_bucket;
                }
                let has_more = p.has_more;
                let summary_text = summary_avg
                    .map(|a| format!("{a:.1}"))
                    .unwrap_or_else(|| "-".into());
                let stars = summary_avg
                    .map(|a| {
                        let full = a.round() as i32;
                        (1..=5)
                            .map(|i| if i <= full { '★' } else { '☆' })
                            .collect::<String>()
                    })
                    .unwrap_or_default();

                let mut combined = prev_reviews;
                combined.extend(p.reviews.clone());

                self.ui_run(move |ui, ctrl| {
                    {
                        let mut st = ctrl.state_guard();
                        st.reviews_raw = combined;
                        st.reviews_page = page;
                        st.reviews_has_more = has_more;
                        st.review_unavailable = false;
                        if my_res.is_some() {
                            st.my_review_state = my_res;
                        } else if st.user_login.is_none() {
                            st.my_review_state = None;
                        }
                        ui.set_detail_reviews_unavailable(false);
                        ui.set_detail_rating_summary(summary_text.into());
                        ui.set_detail_rating_count(summary_count as i32);
                        ui.set_detail_rating_stars(stars.into());
                        ui.set_detail_hist_5(hist_fracs[4]);
                        ui.set_detail_hist_4(hist_fracs[3]);
                        ui.set_detail_hist_3(hist_fracs[2]);
                        ui.set_detail_hist_2(hist_fracs[1]);
                        ui.set_detail_hist_1(hist_fracs[0]);
                        ui.set_detail_review_status(if summary_count == 0 {
                            "暂无评价，来抢沙发写第一条吧！".into()
                        } else {
                            "".into()
                        });
                        st.push_reviews_models(ui, &ctrl.inner.avatars);
                    }
                    ui.set_detail_reviews_loading(false);
                });
            }
            Err(_) => {
                self.ui_run(|ui, _| {
                    ui.set_detail_reviews_unavailable(true);
                    ui.set_detail_reviews_loading(false);
                });
            }
        }
    }

    pub fn handle_review_action(&self, action: &str, val: &str) {
        let val_s = val.to_string();
        match action {
            "open-tab" => {
                self.bg(|c| async move { c.load_reviews_async(1, false).await });
            }
            "load-more" => {
                self.bg(|c| async move {
                    let next_page = c.state_guard().reviews_page + 1;
                    c.load_reviews_async(next_page, true).await;
                });
            }
            "sort" => {
                self.ui_run(move |_ui, ctrl| {
                    let mut st = ctrl.state_guard();
                    st.review_sort = val_s;
                    st.review_rating_filter = None;
                });
                self.bg(|c| async move { c.load_reviews_async(1, false).await });
            }
            "write" => {
                if self.inner.http.github_token().is_none() {
                    self.open_login_dialog();
                    self.ui_run(|ui, _| {
                        ui.set_login_status_text(
                            "发表评论需要先登录 GitHub（账号需满 30 天）".into(),
                        )
                    });
                    return;
                }
                self.ui_run(|ui, ctrl| {
                    let ver = {
                        let st = ctrl.state_guard();
                        let my_rv = st.my_review_state.as_ref().and_then(|m| m.review.clone());
                        ui.set_review_rating(my_rv.as_ref().map(|r| r.rating as i32).unwrap_or(5));
                        ui.set_review_body(
                            my_rv
                                .as_ref()
                                .and_then(|r| r.text.clone())
                                .unwrap_or_default()
                                .into(),
                        );
                        ui.set_review_is_edit(my_rv.is_some());
                        st.installed
                            .iter()
                            .find(|a| {
                                st.detail_repo
                                    .as_ref()
                                    .map(|r| repo_key(&a.host, &a.owner, &a.repo) == repo_key_of(r))
                                    .unwrap_or(false)
                            })
                            .map(|a| a.installed_version.clone())
                            .or_else(|| st.rec_release_tag.clone())
                            .unwrap_or_default()
                    };
                    ui.set_review_version_text(ver.into());
                    ui.set_review_status_text("".into());
                    ui.set_show_review_dialog(true);
                });
            }
            "upvote" | "downvote" => {
                if self.inner.http.github_token().is_none() {
                    self.open_login_dialog();
                    return;
                }
                let rid = val_s.clone();
                let desired = if action == "upvote" { 1 } else { -1 };
                let new_vote = self.ui_vote_update(&rid, desired);
                self.bg(move |c| async move {
                    let send_val = if new_vote == 0 { None } else { Some(new_vote) };
                    if c.inner.reviews.vote(&rid, send_val).await.is_err() {
                        c.toast_pair("投票未成功（需登录且账号满 30 天）", "Vote failed");
                    }
                    let pg = c.state_guard().reviews_page;
                    c.load_reviews_async(pg, false).await;
                });
            }
            "delete" => {
                self.bg(|c| async move {
                    let repo = c.state_guard().detail_repo.clone();
                    if let Some(repo) = repo {
                        if c.inner
                            .reviews
                            .delete_review(&repo.owner, &repo.name, &repo.host)
                            .await
                            .is_ok()
                        {
                            c.toast_pair("已删除我的评价", "Review deleted");
                            c.load_reviews_async(1, false).await;
                        }
                    }
                });
            }
            _ => {}
        }
    }

    fn ui_vote_update(&self, rid: &str, desired: i32) -> i32 {
        let current = self
            .state_guard()
            .my_review_state
            .as_ref()
            .and_then(|m| m.votes.get(rid).copied())
            .unwrap_or(0);
        let new_vote = if current == desired { 0 } else { desired };
        let rid_c = rid.to_string();
        self.ui_run(move |ui, ctrl| {
            {
                let mut st = ctrl.state_guard();
                if let Some(my) = &mut st.my_review_state {
                    if new_vote == 0 {
                        my.votes.remove(&rid_c);
                    } else {
                        my.votes.insert(rid_c.clone(), new_vote);
                    }
                } else {
                    let mut m = MyReviewState::default();
                    m.votes.insert(rid_c.clone(), new_vote);
                    st.my_review_state = Some(m);
                }
            }
            ctrl.state_guard()
                .push_reviews_models(ui, &ctrl.inner.avatars);
        });
        new_vote
    }

    pub async fn submit_review_async(&self, rating: i32, body: String) {
        let repo = self.state_guard().detail_repo.clone();
        let Some(repo) = repo else { return };
        self.ui_run(|ui, _| ui.set_review_busy(true));

        let version = {
            let st = self.state_guard();
            st.installed
                .iter()
                .find(|a| repo_key(&a.host, &a.owner, &a.repo) == repo_key_of(&repo))
                .map(|a| a.installed_version.clone())
                .or_else(|| st.rec_release_tag.clone())
                .unwrap_or_default()
        };

        match self
            .inner
            .reviews
            .put_review(
                &repo.owner,
                &repo.name,
                &repo.host,
                rating.clamp(1, 5) as u32,
                Some(&body),
                if version.is_empty() {
                    None
                } else {
                    Some(&version)
                },
                Platform::current(),
                None,
            )
            .await
        {
            Ok(_) => {
                self.ui_run(|ui, _| {
                    ui.set_review_busy(false);
                    ui.set_show_review_dialog(false);
                });
                {
                    let mut st = self.state_guard();
                    let nonce = format!("{}", chrono::Utc::now().timestamp_millis());
                    st.review_fresh_nonce = Some((nonce, Instant::now()));
                }
                self.toast_pair("评价已发布，感谢分享！", "Review published — thank you!");
                self.load_reviews_async(1, false).await;
            }
            Err(e) => {
                let msg = match &e {
                    DomainError::Api { code, .. } => match code.as_str() {
                        "account_too_new" => "GitHub 账号需注册满 30 天才能发表评价".to_string(),
                        "own_repo" => "不能给自己的仓库写评价".to_string(),
                        "banned" => "当前账号已被限制发表评论".to_string(),
                        "text_too_long" => "评价文字超过 2000 字上限".to_string(),
                        other => format!("提交失败: {other}"),
                    },
                    DomainError::Unauthorized => "登录状态已失效，请重新登录".to_string(),
                    _ => format!("提交失败: {}", e.kind_key()),
                };
                self.ui_run(move |ui, _| {
                    ui.set_review_busy(false);
                    ui.set_review_status_text(msg.into());
                });
            }
        }
    }

    pub fn handle_report_action(&self, reason: &str) {
        let reason_s = reason.to_string();
        self.bg(move |c| async move {
            if c.inner.http.github_token().is_none() {
                c.ui_run(|ui, _| {
                    ui.set_show_report_dialog(false);
                    ui.set_login_status_text("举报评论需要登录 GitHub".into());
                    ui.set_show_login_dialog(true);
                });
                return;
            }
            let rid = c.state_guard().report_review_id.clone();
            if rid.is_empty() {
                return;
            }
            match c.inner.reviews.report(&rid, &reason_s, None).await {
                Ok(_) => c.ui_run(|ui, _| ui.set_report_status("已提交举报，感谢反馈".into())),
                Err(_) => c.ui_run(|ui, _| {
                    ui.set_report_status("提交举报失败（不可举报自己的评论）".into())
                }),
            }
        });
    }

    // ---------------- Misc Utilities ----------------

    pub fn copy_text(&self, text: String) {
        self.bg(move |c| async move {
            #[cfg(not(target_os = "android"))]
            let res = tokio::task::spawn_blocking(move || -> bool {
                match arboard::Clipboard::new() {
                    Ok(mut cb) => cb.set_text(text).is_ok(),
                    Err(_) => false,
                }
            })
            .await
            .unwrap_or(false);
            #[cfg(target_os = "android")]
            let res = {
                let _ = text;
                false
            };

            if res {
                c.toast_pair("已复制到剪贴板", "Copied to clipboard");
            } else {
                c.toast_pair(
                    "当前环境不支持自动复制，请手动选中复制",
                    "Automatic copy unavailable on this platform",
                );
            }
        });
    }

    pub fn open_url(&self, url: &str) {
        let u = url.to_string();
        if u.is_empty() {
            return;
        }
        self.bg(move |_c| async move {
            let _ = tokio::task::spawn_blocking(move || open::that(&u)).await;
        });
    }
}

pub fn update_page_title(ui: &AppWindow, page: i32, is_zh: bool) {
    let title = if is_zh {
        match page {
            0 => "发现开源宝藏",
            1 => "搜索 GitHub / Codeberg 应用",
            2 => "应用库与更新",
            3 => "收藏夹、合集与足迹",
            4 => "GitHub Starred 仓库",
            5 => "下载管理器",
            6 => "开发者主页",
            _ => "个性化与设置 (Tweaks)",
        }
    } else {
        match page {
            0 => "Discover Open Source",
            1 => "Search Apps",
            2 => "Apps & Updates",
            3 => "Favourites & Collections",
            4 => "GitHub Starred",
            5 => "Download Manager",
            6 => "Developer Profile",
            _ => "Tweaks & Settings",
        }
    };
    ui.set_page_title(title.into());
}

fn patch_avatar_everywhere(ui: &AppWindow, key: &str, img: &Image) {
    patch_avatar(&ui.get_home_trending(), key, img);
    patch_avatar(&ui.get_home_new_releases(), key, img);
    patch_avatar(&ui.get_home_popular(), key, img);
    patch_avatar(&ui.get_home_topic_repos(), key, img);
    patch_avatar(&ui.get_search_results(), key, img);
    patch_avatar(&ui.get_fav_items(), key, img);
    patch_avatar(&ui.get_recent_items(), key, img);
    patch_avatar(&ui.get_fav_collection_items(), key, img);
    patch_avatar(&ui.get_starred_items(), key, img);
    patch_avatar(&ui.get_dev_repos(), key, img);

    let mut dr = ui.get_detail_repo();
    if dr.key.as_str() == key {
        dr.avatar = img.clone();
        ui.set_detail_repo(dr);
    }
}

fn build_checksum_urls(
    target: &ReleaseAsset,
    _tag: &str,
    all_assets: &[ReleaseAsset],
) -> Vec<String> {
    let mut urls = vec![format!("{}.sha256", target.browser_download_url)];
    for a in all_assets {
        let n = a.name.to_lowercase();
        if n == "checksums.txt"
            || n == "sha256sums.txt"
            || n == "sha256sums"
            || n == "checksums.sha256"
        {
            urls.push(a.browser_download_url.clone());
        }
    }
    urls
}

pub fn error_localized(e: &DomainError, is_zh: bool) -> String {
    let zh = match e {
        DomainError::RateLimited { .. } => {
            "GitHub API 触发限流，请稍后重试（登录 GitHub 可提升至 5000 次/小时）"
        }
        DomainError::Unauthorized => "需要登录或 Token 权限不足",
        DomainError::Forbidden => "访问被拒绝（可能是私有仓库无权限或 IP 限流）",
        DomainError::NotFound => "未找到对应的仓库或资源",
        DomainError::Timeout | DomainError::Network(_) => {
            "网络连接超时或不可达（可在设置中配置代理或加速镜像）"
        }
        _ => "操作失败，请稍后重试",
    };
    let en = match e {
        DomainError::RateLimited { .. } => {
            "GitHub API rate limited — retry later or sign in for 5000/hr limits"
        }
        DomainError::Unauthorized => "Authentication required or token lacks scope",
        DomainError::Forbidden => "Forbidden (private repo permission or IP rate limit)",
        DomainError::NotFound => "Repository or resource not found",
        DomainError::Timeout | DomainError::Network(_) => {
            "Network timeout — configure proxy or mirror in Tweaks"
        }
        _ => "Operation failed, please retry",
    };
    if is_zh {
        zh.into()
    } else {
        en.into()
    }
}

impl Controller {
    pub fn ui_count_trending(&self) -> usize {
        self.ui_count_sync(|ui| slint::Model::row_count(&ui.get_home_trending()))
    }

    pub fn ui_count_search(&self) -> usize {
        self.ui_count_sync(|ui| slint::Model::row_count(&ui.get_search_results()))
    }

    fn ui_count_sync<F>(&self, f: F) -> usize
    where
        F: FnOnce(&AppWindow) -> usize + Send + 'static,
    {
        let (tx, rx) = std::sync::mpsc::channel();
        let weak = self.inner.ui_weak.clone();
        let _ = slint::invoke_from_event_loop(move || {
            let v = weak.upgrade().map(|ui| f(&ui)).unwrap_or(0);
            let _ = tx.send(v);
        });
        rx.recv_timeout(std::time::Duration::from_secs(5))
            .unwrap_or(0)
    }
}
