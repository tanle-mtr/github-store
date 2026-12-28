slint::include_modules!();

pub mod app_state;
pub mod callbacks;
pub mod controller;
pub mod discovery_ui;
pub mod format;
pub mod images;
pub mod markdown;
pub mod models_map;
pub mod self_update;
pub mod smoke;
pub mod strings_gen;
pub mod theme;

use std::collections::HashMap;
use std::fs::OpenOptions;
use std::io::Write as IoWrite;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gs_download::DownloadManager;
use gs_forge::{AuthService, GitHubService, HttpContext, MirrorService, ReviewsService};
use gs_install::InstallManager;
use gs_store::{Database, SecretsVault};
use slint::ComponentHandle;

use crate::controller::Controller;

struct TeeLogger {
    file: Mutex<std::fs::File>,
}

impl log::Log for TeeLogger {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Info
    }

    fn log(&self, record: &log::Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let line = format!(
            "{} [{}] {}\n",
            chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f"),
            record.level(),
            record.args()
        );
        if let Ok(mut f) = self.file.lock() {
            let _ = f.write_all(line.as_bytes());
            let _ = f.flush();
        }
        if std::env::var("GS_QUIET_STDERR").is_err() {
            eprint!("{line}");
        }
    }

    fn flush(&self) {
        if let Ok(mut f) = self.file.lock() {
            let _ = f.flush();
        }
    }
}

fn log_dir() -> PathBuf {
    let base = dirs::data_local_dir().unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("GitHubStore-Rust").join("logs");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn init_logging() {
    let dir = log_dir();
    let session_path = dir.join("session.log");
    if let Ok(file) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&session_path)
    {
        let logger = Box::new(TeeLogger {
            file: Mutex::new(file),
        });
        if log::set_boxed_logger(logger).is_ok() {
            log::set_max_level(log::LevelFilter::Info);
        }
    }
    std::panic::set_hook(Box::new(|info| {
        let dir = log_dir();
        let path = dir.join(format!(
            "crash-{}.log",
            chrono::Local::now().format("%Y%m%d-%H%M%S")
        ));
        let msg = format!("PANIC: {info}\n");
        let _ = std::fs::write(&path, &msg);
        log::error!("{msg}");
        eprintln!("{msg}");
    }));
    log::info!("=== GitHub Store (Pure Rust) session started ===");
}

#[cfg(target_os = "windows")]
fn register_deeplink_protocol() {
    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::RegKey;
    if let Ok(exe) = std::env::current_exe() {
        let exe_str = exe.to_string_lossy().to_string();
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        if let Ok((key, _)) = hkcu.create_subkey(r"Software\Classes\githubstore") {
            let _ = key.set_value("", &"URL:GitHub Store Protocol");
            let _ = key.set_value("URL Protocol", &"");
            if let Ok((cmd_key, _)) = key.create_subkey(r"shell\open\command") {
                let _ = cmd_key.set_value("", &format!("\"{exe_str}\" --auth-callback \"%1\""));
                log::info!("Registered githubstore:// protocol handler for user");
            }
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn register_deeplink_protocol() {}

fn build_runtime() -> Arc<tokio::runtime::Runtime> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(8)
        .max_blocking_threads(128)
        .enable_all()
        .build()
        .expect("tokio runtime build");
    Arc::new(rt)
}

pub fn run_desktop() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--smoke-translate") {
        let rt = build_runtime();
        let res = rt.block_on(smoke::run_translate_smoke());
        match res {
            Ok(()) => std::process::exit(0),
            Err(e) => {
                eprintln!("[SMOKE TRANSLATE FAIL] {e}");
                std::process::exit(1);
            }
        }
    }
    if args.iter().any(|a| a == "--smoke-api") {
        let rt = build_runtime();
        let res = rt.block_on(smoke::run_api_smoke());
        match res {
            Ok(()) => {
                std::process::exit(0);
            }
            Err(e) => {
                eprintln!("[SMOKE FAIL] {e}");
                std::process::exit(1);
            }
        }
    }

    init_logging();
    register_deeplink_protocol();
    let rt = build_runtime();
    run_gui(rt, false);
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub fn android_main(app: slint::android::AndroidApp) {
    if let Some(p) = app.internal_data_path() {
        std::env::set_var("GS_ANDROID_FILES_DIR", p.to_string_lossy().to_string());
    }
    init_logging();
    if let Err(e) = slint::android::init(app) {
        log::error!("slint android init failed: {e}");
        return;
    }
    let rt = build_runtime();
    run_gui(rt, true);
}

fn run_gui(rt: Arc<tokio::runtime::Runtime>, is_android: bool) {
    let args: Vec<String> = std::env::args().collect();
    let auth_callback_arg: Option<String> = args
        .windows(2)
        .find(|w| w[0] == "--auth-callback")
        .map(|w| w[1].clone())
        .or_else(|| {
            // If user invoked via protocol without explicit flag but first arg is githubstore://
            args.iter()
                .skip(1)
                .find(|a| a.starts_with("githubstore://"))
                .cloned()
        });

    let ui = match AppWindow::new() {
        Ok(u) => u,
        Err(e) => {
            log::error!("Failed to create Slint window: {e}");
            return;
        }
    };

    let data_dir = Database::default_data_dir();
    let _ = std::fs::create_dir_all(&data_dir);
    let db = match Database::open(data_dir.join("store.db")) {
        Ok(d) => d,
        Err(e) => {
            log::error!("Failed to open database: {e}");
            return;
        }
    };
    let vault = SecretsVault::new(data_dir.join("vault"));
    let secrets = vault.load();

    let rt_handle = rt.handle().clone();
    let mut tweaks = rt.block_on(db.get_tweaks()).unwrap_or_default();
    if tweaks.download_dir.trim().is_empty() {
        tweaks.download_dir = gs_domain::default_download_dir();
    }

    let http = HttpContext::new(
        tweaks.proxy.clone(),
        secrets.github_token.clone(),
        secrets.host_tokens.clone(),
        tweaks.backend_enabled,
    );
    {
        let mut extra = http
            .extra_forge_hosts
            .write()
            .unwrap_or_else(|e| e.into_inner());
        *extra = tweaks.preferred_forge_hosts.clone();
    }

    let github = GitHubService::new(http.clone());
    let auth = AuthService::new(http.clone());
    let reviews = ReviewsService::new(http.clone());
    let mirrors = Arc::new(MirrorService::new(http.clone()));
    rt.block_on(mirrors.sync_from_tweaks(&tweaks));

    let downloads = Arc::new(DownloadManager::new(
        http.clone(),
        mirrors.clone(),
        db.clone(),
        tweaks.concurrent_downloads,
        tweaks.connections_per_download,
        tweaks.mirror_id.clone(),
        tweaks.verify_sha256,
    ));

    let installer = Arc::new(InstallManager::new(db.clone()));
    let ai = Arc::new(gs_forge::AiService::new(http.clone()));

    let ctrl = Controller::new(
        &ui,
        rt_handle,
        db.clone(),
        vault,
        data_dir,
        http,
        github,
        auth,
        reviews,
        mirrors,
        downloads.clone(),
        installer,
        ai,
        tweaks,
        secrets,
    );

    // Load embedded donation QR via our own Rust image decoder (no Slint raster codec deps needed)
    {
        static QR_PNG: &[u8] = include_bytes!("../../../assets/donate_qr.png");
        if let Some(px) = crate::images::decode_to_pixel_image(QR_PNG, 720) {
            ui.global::<Images>().set_donate_qr(px.to_slint());
        }
        static APP_ICON_PNG: &[u8] = include_bytes!("../ui/assets/app_icon.png");
        if let Some(px) = crate::images::decode_to_pixel_image(APP_ICON_PNG, 256) {
            ui.global::<Images>().set_app_icon(px.to_slint());
        }
    }

    callbacks::attach_all_callbacks(&ui, &ctrl);
    ctrl.init_loads();
    ctrl.init_discovery();

    // Download progress bridge (coalesced updates every 350ms, only when changed)
    {
        let c = ctrl.clone();
        let downloads_ref = downloads.clone();
        c.bg(move |c| async move {
            let mut last_sig = String::new();
            let mut prev_states: HashMap<String, gs_domain::DownloadState> = HashMap::new();
            let mut interval = tokio::time::interval(Duration::from_millis(350));
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                interval.tick().await;
                let tasks = downloads_ref.list_tasks().await;
                let sig: String = tasks
                    .iter()
                    .map(|t| {
                        format!(
                            "{}:{:?}:{}:{:?}",
                            t.id, t.status, t.downloaded_bytes, t.error
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("|");
                if sig != last_sig {
                    // Detect fresh completions (not auto-installing ones) to notify user
                    for t in &tasks {
                        if t.status == gs_domain::DownloadState::Completed {
                            if let Some(prev) = prev_states.get(&t.id) {
                                if *prev != gs_domain::DownloadState::Completed
                                    && *prev != gs_domain::DownloadState::Verifying
                                    && !t.install_on_complete
                                {
                                    c.toast_pair(
                                        &format!("下载完成：{}", t.asset_name),
                                        &format!("Download complete: {}", t.asset_name),
                                    );
                                }
                            }
                        }
                    }
                    prev_states = tasks.iter().map(|t| (t.id.clone(), t.status)).collect();
                    c.refresh_downloads_ui(tasks);
                    last_sig = sig;
                }
            }
        });
    }

    // Completed downloads auto-install bridge
    {
        let c = ctrl.clone();
        let downloads_ref = downloads.clone();
        c.bg(move |c| async move {
            loop {
                let next_id = {
                    let mut rx = downloads_ref.completed_rx.lock().await;
                    rx.recv().await
                };
                let Some(id) = next_id else { break };
                c.install_from_task_async(&id).await;
            }
        });
    }

    // OAuth deep link handoff passed via command line
    if let Some(cb_url) = auth_callback_arg {
        let c = ctrl.clone();
        c.bg(move |c| async move {
            c.consume_handoff_async(cb_url).await;
        });
    }

    // CLI `--repo owner/name` open directly, or smoke UI script
    if args.iter().any(|a| a == "--smoke-ui") {
        let c = ctrl.clone();
        c.bg(|c| async move {
            smoke::run_ui_smoke(&c).await;
        });
    } else if let Some(pos) = args.iter().position(|a| a == "--repo") {
        if let Some(spec) = args.get(pos + 1).cloned() {
            let c = ctrl.clone();
            c.bg(move |c| async move {
                tokio::time::sleep(Duration::from_millis(1200)).await;
                if let Some((owner, name)) = spec.split_once('/') {
                    if let Ok(repo) = c.inner.github.get_repo(owner, name, "github.com").await {
                        c.open_details_inner(repo).await;
                    }
                }
            });
        }
    }

    let _ = is_android;
    if let Err(e) = ui.run() {
        log::error!("Slint run loop exited with error: {e}");
    }

    // Graceful shutdown: drop runtime to stop background tasks cleanly
    drop(rt);
}
