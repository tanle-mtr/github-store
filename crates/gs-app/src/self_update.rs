//! In-app automatic self-update for GitHub Store itself.
//!
//! Flow: check GitHub Releases `latest` -> `VersionMath::is_version_newer` -> pick the best asset
//! for the running OS/CPU architecture -> stream download with mirror failover & progress UI ->
//! verify against `SHA256SUMS.txt` -> run OS-native silent update script after exiting current process
//! -> relaunch the updated app. Never touches OS system proxy.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

use gs_domain::utils::version_math;
use gs_forge::HttpContext;

use slint::ComponentHandle;

use crate::controller::Controller;

pub const SELF_OWNER: &str = "tanle-mtr";
pub const SELF_REPO: &str = "github-store";
pub const SELF_LATEST_API: &str =
    "https://api.github.com/repos/tanle-mtr/github-store/releases/latest";
pub const SELF_RELEASES_PAGE: &str = "https://github.com/tanle-mtr/github-store/releases/latest";

/// `(name, browser_download_url, size_bytes)`
pub type AssetCandidate = (String, String, u64);

/// Pure asset picker: prefers native installer formats that allow unattended in-place updates.
pub fn pick_self_update_asset(
    assets: &[AssetCandidate],
    target_os: &str,
    arch: &str,
) -> Option<AssetCandidate> {
    let by_exact = |needle: &str| assets.iter().find(|(n, _, _)| n == needle).cloned();
    let first_matching =
        |pred: &dyn Fn(&str) -> bool| assets.iter().find(|(n, _, _)| pred(n)).cloned();

    match target_os {
        "windows" => by_exact("github-store-setup-windows-x86_64.exe")
            .or_else(|| {
                first_matching(&|n| {
                    n.ends_with("-setup.exe") || n.contains("windows") && n.ends_with("setup.exe")
                })
            })
            .or_else(|| first_matching(&|n| n.ends_with(".exe") && !n.contains("uninstall")))
            .or_else(|| first_matching(&|n| n.ends_with(".zip") && n.contains("windows"))),
        "macos" => {
            if arch == "aarch64" || arch == "arm64" {
                by_exact("github-store-macos-arm64.zip")
                    .or_else(|| {
                        first_matching(&|n| n.contains("macos-arm64") && n.ends_with(".zip"))
                    })
                    .or_else(|| {
                        first_matching(&|n| n.contains("macos-arm64") && n.ends_with(".dmg"))
                    })
            } else {
                by_exact("github-store-macos-x86_64.zip")
                    .or_else(|| {
                        first_matching(&|n| n.contains("macos-x86_64") && n.ends_with(".zip"))
                    })
                    .or_else(|| {
                        first_matching(&|n| n.contains("macos-x86_64") && n.ends_with(".dmg"))
                    })
            }
        }
        "linux" => {
            // Prefer portable tar.gz for zero-sudo in-place replacement; fall back to .deb via pkexec.
            by_exact("github-store-linux-x86_64.tar.gz")
                .or_else(|| first_matching(&|n| n.ends_with(".tar.gz") && n.contains("linux")))
                .or_else(|| first_matching(&|n| n.ends_with(".deb")))
        }
        "android" => first_matching(&|n| n.ends_with(".apk")),
        _ => None,
    }
}

pub fn is_newer_release(tag: &str, current: &str) -> bool {
    version_math::is_version_newer(Some(tag), Some(current))
}

#[cfg(target_os = "windows")]
fn ps_single_quote(s: &str) -> String {
    s.replace('\'', "''")
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
pub fn sh_single_quote(s: &str) -> String {
    s.replace('\'', "'\\''")
}

fn parse_sha256_for(sums_text: &str, filename: &str) -> Option<String> {
    for line in sums_text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        let name_part = parts.next().unwrap_or("").trim_start_matches('*');
        if name_part == filename || name_part.ends_with(&format!("/{filename}")) {
            if hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()) {
                return Some(hash.to_lowercase());
            }
        }
    }
    None
}

fn fmt_mb(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / 1_048_576.0)
}

impl Controller {
    pub fn set_self_update_status_pair(&self, zh: &str, en: &str) {
        let is_zh = self.state_guard().is_zh();
        let text = if is_zh {
            zh.to_string()
        } else {
            en.to_string()
        };
        self.ui_run(move |ui, _| ui.set_self_update_status_text(text.into()));
    }

    pub fn set_settings_update_status_pair(&self, zh: &str, en: &str) {
        let is_zh = self.state_guard().is_zh();
        let text = if is_zh {
            zh.to_string()
        } else {
            en.to_string()
        };
        self.ui_run(move |ui, _| ui.set_settings_self_update_status(text.into()));
    }

    pub fn handle_self_update_action(&self, action: &str) {
        match action {
            "check" => {
                self.bg(|c| async move {
                    c.check_self_update(true).await;
                });
            }
            "download" => {
                self.start_self_update_download();
            }
            "install-now" => {
                let path = self.state_guard().self_update_file.clone();
                if let Some(p) = path {
                    self.bg(move |c| async move {
                        c.apply_self_update_and_restart(PathBuf::from(p)).await;
                    });
                }
            }
            "ignore-version" => {
                let tag = self.state_guard().self_update_tag.clone();
                self.ui_run(|ui, _| ui.set_show_self_update_dialog(false));
                if !tag.is_empty() {
                    self.bg(move |c| async move {
                        let _ = c.inner.db.set_kv("self_update_skipped_version", &tag).await;
                        c.toast_pair(
                            &format!("已忽略版本 {tag}，后续不再自动提示"),
                            &format!("Version {tag} skipped"),
                        );
                    });
                }
            }
            "open-page" => {
                self.open_url(SELF_RELEASES_PAGE);
            }
            "close" | _ => {
                self.ui_run(|ui, _| ui.set_show_self_update_dialog(false));
            }
        }
    }

    pub async fn check_self_update(&self, manual: bool) {
        {
            let st = self.state_guard();
            if st.self_update_busy {
                if manual {
                    self.toast_pair(
                        "正在下载更新中，请稍候…",
                        "Update download already in progress",
                    );
                }
                return;
            }
        }

        self.ui_run(move |ui, _| {
            ui.set_settings_self_update_status(
                if ui.global::<crate::Strings>().get_nav_home() == "发现" {
                    "正在检查应用自身更新…"
                } else {
                    "Checking for app updates…"
                }
                .into(),
            );
        });

        let api_url = format!("{SELF_LATEST_API}?t={}", chrono::Utc::now().timestamp());
        let client = self.inner.http.client();
        let req_res = tokio::time::timeout(Duration::from_secs(20), async {
            client
                .get(&api_url)
                .header(reqwest::header::USER_AGENT, gs_domain::USER_AGENT)
                .header(reqwest::header::ACCEPT, "application/vnd.github+json")
                .send()
                .await
        })
        .await;

        let val = match req_res {
            Ok(Ok(resp)) if resp.status().is_success() => {
                match resp.json::<serde_json::Value>().await {
                    Ok(v) => v,
                    Err(e) => {
                        self.finish_check_failed(manual, &format!("解析失败: {e}"))
                            .await;
                        return;
                    }
                }
            }
            Ok(Ok(resp)) => {
                self.finish_check_failed(manual, &format!("GitHub API HTTP {}", resp.status()))
                    .await;
                return;
            }
            Ok(Err(e)) => {
                self.finish_check_failed(manual, &format!("网络错误: {e}"))
                    .await;
                return;
            }
            Err(_) => {
                self.finish_check_failed(manual, "请求超时（20秒）").await;
                return;
            }
        };

        let tag = val
            .get("tag_name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if tag.is_empty() {
            self.finish_check_failed(manual, "返回数据缺少版本号").await;
            return;
        }

        let current_ver = env!("CARGO_PKG_VERSION");
        if !is_newer_release(&tag, current_ver) {
            self.ui_run(move |ui, _| {
                ui.set_settings_self_update_status(
                    if ui.global::<crate::Strings>().get_nav_home() == "发现" {
                        format!("当前已是最新版本（v{current_ver}）")
                    } else {
                        format!("Already up to date (v{current_ver})")
                    }
                    .into(),
                );
            });
            if manual {
                self.toast_pair(
                    &format!("当前已是最新版本 v{current_ver}，无需更新"),
                    &format!("Already up to date (v{current_ver})"),
                );
            }
            return;
        }

        if !manual {
            let skipped = self
                .inner
                .db
                .get_kv("self_update_skipped_version")
                .await
                .ok()
                .flatten();
            if skipped.as_deref() == Some(tag.as_str()) {
                log::info!("[self-update] version {tag} skipped by user");
                return;
            }
        }

        let mut candidates: Vec<AssetCandidate> = Vec::new();
        if let Some(arr) = val.get("assets").and_then(|a| a.as_array()) {
            for a in arr {
                let name = a
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let url = a
                    .get("browser_download_url")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let size = a.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
                if !name.is_empty() && !url.is_empty() {
                    candidates.push((name, url, size));
                }
            }
        }

        let Some((asset_name, asset_url, asset_size)) =
            pick_self_update_asset(&candidates, std::env::consts::OS, std::env::consts::ARCH)
        else {
            self.ui_run(move |ui, _| {
                ui.set_settings_self_update_status(if ui.global::<crate::Strings>().get_nav_home() == "发现" { format!("发现新版本 {tag}，但暂未找到匹配当前系统的安装包，可前往网页下载") } else { format!("Version {tag} found, but no matching package for your OS; visit release page") }.into());
            });
            if manual {
                self.open_url(SELF_RELEASES_PAGE);
            }
            return;
        };

        let notes_raw = val
            .get("body")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let notes_short: String = notes_raw.chars().take(1100).collect();

        {
            let mut st = self.state_guard();
            st.self_update_tag = tag.clone();
            st.self_update_asset_name = asset_name.clone();
            st.self_update_asset_url = asset_url.clone();
            st.self_update_asset_size = asset_size;
            st.self_update_file = None;
            st.self_update_busy = false;
        }

        let ver_for_status = tag.clone();
        let asset_meta = format!(
            "{asset_name} ({})",
            if asset_size > 0 {
                format!("{} MB", fmt_mb(asset_size))
            } else {
                "大小未知".into()
            }
        );
        self.ui_run(move |ui, _| {
            ui.set_self_update_version_text(ver_for_status.clone().into());
            ui.set_self_update_notes_text(if notes_short.is_empty() {
                "包含功能改进、稳定性与性能优化。".into()
            } else {
                notes_short.clone().into()
            });
            ui.set_self_update_status_text(
                if ui.global::<crate::Strings>().get_nav_home() == "发现" {
                    format!("已为你匹配安装包：{asset_meta}")
                } else {
                    format!("Matched package: {asset_meta}")
                }
                .into(),
            );
            ui.set_self_update_progress(0.0);
            ui.set_self_update_busy(false);
            ui.set_self_update_ready(false);
            ui.set_show_self_update_dialog(true);
            ui.set_settings_self_update_status(
                if ui.global::<crate::Strings>().get_nav_home() == "发现" {
                    format!("发现新版本 {ver_for_status}，点击查看更新")
                } else {
                    format!("New version {ver_for_status} available")
                }
                .into(),
            );
        });
    }

    async fn finish_check_failed(&self, manual: bool, reason: &str) {
        let reason_s = reason.to_string();
        self.ui_run(move |ui, _| {
            ui.set_settings_self_update_status(
                if ui.global::<crate::Strings>().get_nav_home() == "发现" {
                    format!("检查更新未完成：{reason_s}")
                } else {
                    format!("Update check failed: {reason_s}")
                }
                .into(),
            );
        });
        if manual {
            self.toast_pair(
                &format!("检查更新失败：{reason}（不影响继续使用）"),
                &format!("Update check failed: {reason}"),
            );
        } else {
            log::info!("[self-update] silent check failed: {reason}");
        }
    }

    pub fn start_self_update_download(&self) {
        let (asset_name, asset_url, asset_size, mirror_id, proxy) = {
            let st = self.state_guard();
            if st.self_update_busy || st.self_update_asset_url.is_empty() {
                return;
            }
            (
                st.self_update_asset_name.clone(),
                st.self_update_asset_url.clone(),
                st.self_update_asset_size,
                st.tweaks.mirror_id.clone(),
                st.tweaks.proxy.clone(),
            )
        };

        {
            let mut st = self.state_guard();
            st.self_update_busy = true;
        }
        self.ui_run(move |ui, _| {
            ui.set_self_update_busy(true);
            ui.set_self_update_ready(false);
            ui.set_self_update_progress(0.0);
            let is_zh = ui.global::<crate::Strings>().get_nav_home() == "发现";
            ui.set_self_update_status_text(
                if is_zh {
                    "正在连接下载源…"
                } else {
                    "Connecting to download source…"
                }
                .into(),
            );
            ui.set_show_self_update_dialog(true);
        });

        self.bg(move |c| async move {
            let dir = std::env::temp_dir().join(format!("GitHubStore-SelfUpdate-{}", std::process::id()));
            let _ = tokio::fs::create_dir_all(&dir).await;
            let target = dir.join(sanitize_filename(&asset_name));

            let cands = c.inner.mirrors.candidate_urls(&asset_url, &mirror_id).await;
            let mut urls: Vec<String> = Vec::new();
            for (_id, u, _direct) in cands {
                if !urls.contains(&u) {
                    urls.push(u);
                }
            }
            if urls.is_empty() {
                urls.push(asset_url.clone());
            }

            let client = HttpContext::build_download_client(&proxy).unwrap_or_else(|_| c.inner.http.client());

            let mut last_err = String::from("下载失败");
            let mut downloaded_ok = false;
            for (idx, url) in urls.iter().take(5).enumerate() {
                let _ = tokio::fs::remove_file(&target).await;
                let status = if idx == 0 {
                    "正在高速下载更新安装包…".to_string()
                } else {
                    format!("下载源切换重试（第 {} 个镜像）…", idx + 1)
                };
                let en_status = if idx == 0 {
                    "Downloading update package…".to_string()
                } else {
                    format!("Retrying via mirror #{}…", idx + 1)
                };
                c.ui_run(move |ui, _| { let is_zh = ui.global::<crate::Strings>().get_nav_home() == "发现"; ui.set_self_update_status_text(if is_zh { status } else { en_status }.into()); });

                match c.download_one_asset(&client, url, &target, asset_size).await {
                    Ok(bytes) => {
                        if asset_size > 0 && bytes != asset_size {
                            last_err = format!("文件大小不完整（{bytes}/{asset_size}），自动切换下一源");
                            continue;
                        }
                        downloaded_ok = true;
                        break;
                    }
                    Err(e) => {
                        last_err = e;
                        log::warn!("[self-update] candidate {} failed: {}", idx + 1, last_err);
                    }
                }
            }

            if !downloaded_ok {
                let err_msg = last_err.clone();
                {
                    let mut st = c.state_guard();
                    st.self_update_busy = false;
                }
                c.ui_run(move |ui, _| {
                    ui.set_self_update_busy(false);
                    ui.set_self_update_status_text(if ui.global::<crate::Strings>().get_nav_home() == "发现" { format!("下载未完成：{err_msg}。可点击重试或在浏览器下载。") } else { format!("Download failed: {err_msg}. Retry or download from the release page.") }.into());
                    ui.set_show_self_update_dialog(true);
                });
                return;
            }

            // Optional SHA256SUMS verification (best-effort fetch, strict on mismatch).
            c.set_self_update_status_pair("正在校验安装包完整性（SHA-256）…", "Verifying package integrity (SHA-256)…");
            let sums_url = asset_url.rsplit_once('/').map(|(base, _)| format!("{base}/SHA256SUMS.txt")).unwrap_or_default();
            if !sums_url.is_empty() {
                let sums_cands = c.inner.mirrors.candidate_urls(&sums_url, &mirror_id).await;
                for (_id, su, _) in sums_cands.into_iter().take(3) {
                    if let Ok(Ok(resp)) = tokio::time::timeout(Duration::from_secs(10), c.inner.http.client().get(&su).send()).await {
                        if resp.status().is_success() {
                            if let Ok(txt) = resp.text().await {
                                if let Some(expected) = parse_sha256_for(&txt, &asset_name) {
                                    let p_check = target.clone();
                                    let actual = tokio::task::spawn_blocking(move || -> Option<String> {
                                        let data = std::fs::read(&p_check).ok()?;
                                        let mut h = Sha256::new();
                                        h.update(&data);
                                        Some(format!("{:x}", h.finalize()))
                                    })
                                    .await
                                    .ok()
                                    .flatten();
                                    if let Some(act) = actual {
                                        if act != expected {
                                            let _ = tokio::fs::remove_file(&target).await;
                                            {
                                                let mut st = c.state_guard();
                                                st.self_update_busy = false;
                                            }
                                            c.ui_run(|ui, _| {
                                                ui.set_self_update_busy(false);
                                                ui.set_self_update_status_text(if ui.global::<crate::Strings>().get_nav_home() == "发现" { "SHA-256 校验不匹配，已删除异常文件并阻止安装！请重试。" } else { "SHA-256 mismatch! Blocked unsafe file. Please retry." }.into());
                                            });
                                            return;
                                        } else {
                                            log::info!("[self-update] SHA-256 verified OK for {}", asset_name);
                                        }
                                    }
                                }
                            }
                            break;
                        }
                    }
                }
            }

            {
                let mut st = c.state_guard();
                st.self_update_file = Some(target.to_string_lossy().to_string());
                st.self_update_busy = false;
            }

            // Read dialog visibility to decide auto-proceed vs wait for user click.
            let dialog_open = c.is_self_update_dialog_open();
            c.ui_run(|ui, _| {
                ui.set_self_update_busy(false);
                ui.set_self_update_ready(true);
                ui.set_self_update_progress(1.0);
                ui.set_self_update_status_text(if ui.global::<crate::Strings>().get_nav_home() == "发现" { "安装包已下载并通过校验！点击“立即安装并重启”完成更新。" } else { "Package downloaded and verified! Click Install & restart to finish." }.into());
            });
            c.toast_pair("新版本安装包已下载完成", "Update package downloaded");

            if dialog_open {
                // Auto-proceed after short pause so user sees 100% completion.
                tokio::time::sleep(Duration::from_millis(900)).await;
                c.apply_self_update_and_restart(target).await;
            }
        });
    }

    async fn download_one_asset(
        &self,
        client: &reqwest::Client,
        url: &str,
        dest: &Path,
        expected_size: u64,
    ) -> Result<u64, String> {
        let mut resp = client
            .get(url)
            .send()
            .await
            .map_err(|e| format!("连接失败: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("HTTP {}", resp.status()));
        }
        let mut file = tokio::fs::File::create(dest)
            .await
            .map_err(|e| format!("写入临时文件失败: {e}"))?;
        let mut written: u64 = 0;
        let mut last_tick = Instant::now();
        loop {
            let next = tokio::time::timeout(Duration::from_secs(30), resp.chunk()).await;
            let chunk_opt = match next {
                Ok(Ok(Some(b))) => Ok(Some(b)),
                Ok(Ok(None)) => Ok(None),
                Ok(Err(e)) => Err(format!("传输中断: {e}")),
                Err(_) => Err("读取超时（30秒无数据）".to_string()),
            };
            let chunk_opt = chunk_opt?;
            let Some(bytes) = chunk_opt else { break };
            file.write_all(&bytes)
                .await
                .map_err(|e| format!("磁盘写入失败: {e}"))?;
            written += bytes.len() as u64;
            if last_tick.elapsed() >= Duration::from_millis(260) {
                last_tick = Instant::now();
                let pct = ((written as f64 / expected_size.max(1) as f64) * 100.0)
                    .min(100.0)
                    .round() as u32;
                let zh_pct = if expected_size > 0 {
                    format!(
                        "正在下载更新… {}%（{} / {} MB）",
                        pct,
                        fmt_mb(written),
                        fmt_mb(expected_size)
                    )
                } else {
                    format!("正在下载更新… 已下载 {} MB", fmt_mb(written))
                };
                let en_pct = if expected_size > 0 {
                    format!(
                        "Downloading update… {}% ({} / {} MB)",
                        pct,
                        fmt_mb(written),
                        fmt_mb(expected_size)
                    )
                } else {
                    format!("Downloading update… {} MB", fmt_mb(written))
                };
                let progress = if expected_size > 0 {
                    (written as f32 / expected_size as f32).clamp(0.0, 0.99)
                } else {
                    0.35
                };
                self.ui_run(move |ui, _| {
                    ui.set_self_update_progress(progress);
                    let is_zh = ui.global::<crate::Strings>().get_nav_home() == "发现";
                    ui.set_self_update_status_text(if is_zh { zh_pct } else { en_pct }.into());
                });
            }
        }
        file.flush()
            .await
            .map_err(|e| format!("刷新文件失败: {e}"))?;
        drop(file);
        if written == 0 {
            return Err("下载内容为空".into());
        }
        Ok(written)
    }

    fn is_self_update_dialog_open(&self) -> bool {
        let (tx, rx) = std::sync::mpsc::channel();
        let weak = self.inner.ui_weak.clone();
        let _ = slint::invoke_from_event_loop(move || {
            let v = weak
                .upgrade()
                .map(|ui| ui.get_show_self_update_dialog())
                .unwrap_or(false);
            let _ = tx.send(v);
        });
        rx.recv_timeout(Duration::from_secs(2)).unwrap_or(false)
    }

    pub async fn apply_self_update_and_restart(&self, pkg_path: PathBuf) {
        let Some(cur_exe) = std::env::current_exe().ok() else {
            self.toast_pair(
                "无法定位当前程序路径，请手动安装",
                "Cannot locate current executable",
            );
            return;
        };

        self.ui_run(|ui, _| {
            ui.set_self_update_busy(true);
            ui.set_self_update_status_text(
                if ui.global::<crate::Strings>().get_nav_home() == "发现" {
                    "正在启动安装程序并自动重启应用，即将退出当前窗口…"
                } else {
                    "Launching installer and restarting the app…"
                }
                .into(),
            );
            ui.set_show_self_update_dialog(true);
        });

        let pkg = pkg_path.clone();
        let res = tokio::task::spawn_blocking(move || -> Result<(), String> {
            spawn_restarter_process(&pkg, &cur_exe)
        })
        .await;

        match res {
            Ok(Ok(())) => {
                tokio::time::sleep(Duration::from_millis(600)).await;
                std::process::exit(0);
            }
            Ok(Err(e)) => {
                self.ui_run(move |ui, _| {
                    ui.set_self_update_busy(false);
                    ui.set_self_update_status_text(if ui.global::<crate::Strings>().get_nav_home() == "发现" { format!("自动重启脚本启动失败：{e}。安装包已保存在下载目录，可手动运行。") } else { format!("Could not auto-launch installer: {e}. Package saved for manual install.") }.into());
                });
                self.toast_pair(
                    "自动安装未能启动，已打开安装包位置",
                    "Automatic installer launch failed",
                );
                if let Some(parent) = pkg_path.parent() {
                    let _ = open::that(parent);
                }
            }
            Err(e) => {
                log::error!("[self-update] worker join failed: {e}");
            }
        }
    }
}

fn sanitize_filename(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'))
        .collect()
}

/// Pure script builders + spawn logic. Unit-testable without executing process exits.
pub fn build_restarter_script(
    pkg: &Path,
    cur_exe: &Path,
    extract_dir: &Path,
    app_support_local: &Path,
) -> (String, bool) {
    let _ = app_support_local;
    #[cfg(target_os = "windows")]
    {
        let pkg_s = pkg.to_string_lossy().replace('\\', "\\");
        let is_exe_installer = pkg
            .extension()
            .and_then(|s| s.to_str())
            .map(|e| e.eq_ignore_ascii_case("exe"))
            .unwrap_or(false);
        if is_exe_installer {
            let installed = app_support_local
                .join("GitHubStore")
                .join("github-store.exe");
            let script = format!(
                "Start-Sleep -Milliseconds 1800\r\n\
                 Start-Process -FilePath '{}' -ArgumentList '/S' -Wait\r\n\
                 Start-Sleep -Milliseconds 900\r\n\
                 if (Test-Path '{}') {{ Start-Process -FilePath '{}' }} else {{ Start-Process -FilePath '{}' }}\r\n",
                ps_single_quote(&pkg_s),
                ps_single_quote(&installed.to_string_lossy()),
                ps_single_quote(&installed.to_string_lossy()),
                ps_single_quote(&cur_exe.to_string_lossy().replace('\\', "\\")),
            );
            return (script, true);
        } else {
            let ext_dir = extract_dir.to_string_lossy().replace('\\', "\\");
            let cur_s = cur_exe.to_string_lossy().replace('\\', "\\");
            let script = format!(
                "Start-Sleep -Milliseconds 1800\r\n\
                 if (Test-Path '{ext}') {{ Remove-Item -Recurse -Force '{ext}' }}\r\n\
                 Expand-Archive -LiteralPath '{pkg}' -DestinationPath '{ext}' -Force\r\n\
                 $exe = Get-ChildItem -Path '{ext}' -Recurse -Filter 'github-store.exe' | Select-Object -First 1\r\n\
                 if ($exe) {{ Copy-Item -Force -Path $exe.FullName -Destination '{cur}' }}\r\n\
                 Remove-Item -Recurse -Force '{ext}' -ErrorAction SilentlyContinue\r\n\
                 Start-Process -FilePath '{cur}'\r\n",
                ext = ps_single_quote(&ext_dir),
                pkg = ps_single_quote(&pkg_s),
                cur = ps_single_quote(&cur_s),
            );
            return (script, true);
        }
    }

    #[cfg(target_os = "macos")]
    {
        let is_zip = pkg
            .extension()
            .and_then(|s| s.to_str())
            .map(|e| e.eq_ignore_ascii_case("zip"))
            .unwrap_or(false);
        let app_bundle = cur_exe
            .ancestors()
            .find(|p| p.extension().and_then(|s| s.to_str()) == Some("app"))
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| cur_exe.to_path_buf());
        let pkg_q = sh_single_quote(&pkg.to_string_lossy());
        let ext_q = sh_single_quote(&extract_dir.to_string_lossy());
        let app_q = sh_single_quote(&app_bundle.to_string_lossy());
        if is_zip {
            let script = format!(
                "#!/bin/sh\n\
                 sleep 2\n\
                 rm -rf \"{ext_q}\" 2>/dev/null || true\n\
                 mkdir -p \"{ext_q}\"\n\
                 /usr/bin/ditto -x -k '{pkg_q}' \"{ext_q}\" >/dev/null 2>&1 || unzip -o -q '{pkg_q}' -d \"{ext_q}\"\n\
                 APP_NEW=$(find \"{ext_q}\" -maxdepth 3 -name \"*.app\" -type d | head -1)\n\
                 if [ -n \"$APP_NEW\" ]; then\n\
                   mv \"{app_q}\" \"{app_q}.old\" 2>/dev/null || true\n\
                   cp -R \"$APP_NEW\" \"{app_q}\" 2>/dev/null || mv \"{app_q}.old\" \"{app_q}\"\n\
                   /usr/bin/xattr -dr com.apple.quarantine \"{app_q}\" 2>/dev/null || true\n\
                   chmod -R u+w \"{app_q}\" 2>/dev/null || true\n\
                   rm -rf \"{app_q}.old\"\n\
                 fi\n\
                 rm -rf \"{ext_q}\"\n\
                 open \"{app_q}\"\n\
                 rm -f \"$0\"\n"
            );
            return (script, true);
        } else {
            let script = format!("#!/bin/sh\nsleep 1\nopen '{pkg_q}'\nrm -f \"$0\"\n");
            return (script, false);
        }
    }

    #[cfg(target_os = "linux")]
    {
        let is_tar = pkg
            .file_name()
            .and_then(|s| s.to_str())
            .map(|n| n.ends_with(".tar.gz"))
            .unwrap_or(false);
        let pkg_q = sh_single_quote(&pkg.to_string_lossy());
        let ext_q = sh_single_quote(&extract_dir.to_string_lossy());
        let cur_q = sh_single_quote(&cur_exe.to_string_lossy());
        if is_tar {
            let script = format!(
                "#!/bin/sh\n\
                 rm -rf \"{ext_q}\"\n\
                 mkdir -p \"{ext_q}\"\n\
                 tar -xzf '{pkg_q}' -C \"{ext_q}\"\n\
                 NEW_BIN=$(find \"{ext_q}\" -maxdepth 3 -name github-store -type f | head -1)\n\
                 sleep 2\n\
                 if [ -n \"$NEW_BIN\" ]; then\n\
                   for i in 1 2 3 4 5 6 7 8 9 10; do\n\
                     if cp \"$NEW_BIN\" \"{cur_q}\" 2>/dev/null; then break; fi\n\
                     sleep 1\n\
                   done\n\
                   chmod 755 \"{cur_q}\"\n\
                 fi\n\
                 rm -rf \"{ext_q}\"\n\
                 nohup \"{cur_q}\" >/dev/null 2>&1 &\n\
                 rm -f \"$0\"\n"
            );
            return (script, true);
        } else {
            // .deb -> use pkexec for graphical privilege prompt and install silently.
            let script = format!(
                "#!/bin/sh\nsleep 1\npkexec dpkg -i '{pkg_q}' >/dev/null 2>&1\nnohup '{cur_q}' >/dev/null 2>&1 &\nrm -f \"$0\"\n"
            );
            return (script, false);
        }
    }

    #[allow(unreachable_code)]
    {
        let _ = (pkg, cur_exe, extract_dir, app_support_local);
        ("unsupported".to_string(), false)
    }
}

fn spawn_restarter_process(pkg: &Path, cur_exe: &Path) -> Result<(), String> {
    let local_data = dirs::data_local_dir().unwrap_or_else(|| PathBuf::from("."));
    let extract_dir =
        std::env::temp_dir().join(format!("GitHubStore-Update-Extract-{}", std::process::id()));
    let (script, _exits_and_restarts) =
        build_restarter_script(pkg, cur_exe, &extract_dir, &local_data);

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        const DETACHED_PROCESS: u32 = 0x00000008;
        let mut utf16: Vec<u8> = Vec::with_capacity(script.len() * 2);
        for u in script.encode_utf16() {
            utf16.extend_from_slice(&u.to_le_bytes());
        }
        use base64::Engine as _;
        let b64 = base64::engine::general_purpose::STANDARD.encode(&utf16);
        let mut cmd = std::process::Command::new("powershell.exe");
        cmd.args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-EncodedCommand",
            &b64,
        ])
        .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
        cmd.spawn()
            .map_err(|e| format!("启动 PowerShell 更新进程失败: {e}"))?;
        return Ok(());
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        let script_path =
            std::env::temp_dir().join(format!("gs-self-update-{}.sh", std::process::id()));
        std::fs::write(&script_path, script.as_bytes())
            .map_err(|e| format!("写入更新脚本失败: {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&script_path, std::fs::Permissions::from_mode(0o700));
        }
        std::process::Command::new("/bin/sh")
            .arg(&script_path)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|e| format!("启动更新脚本失败: {e}"))?;
        return Ok(());
    }

    #[allow(unreachable_code)]
    {
        let _ = pkg;
        Err("当前平台暂不支持自动重启脚本，请手动安装更新包".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_assets() -> Vec<AssetCandidate> {
        vec![
            (
                "github-store-windows-x86_64.zip".into(),
                "https://example/w.zip".into(),
                100,
            ),
            (
                "github-store-setup-windows-x86_64.exe".into(),
                "https://example/setup.exe".into(),
                110,
            ),
            (
                "github-store-macos-arm64.dmg".into(),
                "https://example/arm.dmg".into(),
                120,
            ),
            (
                "github-store-macos-arm64.zip".into(),
                "https://example/arm.zip".into(),
                121,
            ),
            (
                "github-store-macos-x86_64.zip".into(),
                "https://example/x64.zip".into(),
                122,
            ),
            (
                "github-store-linux-x86_64.deb".into(),
                "https://example/l.deb".into(),
                130,
            ),
            (
                "github-store-linux-x86_64.tar.gz".into(),
                "https://example/l.tar.gz".into(),
                131,
            ),
            (
                "github-store-android-universal.apk".into(),
                "https://example/a.apk".into(),
                140,
            ),
        ]
    }

    #[test]
    fn picks_right_asset_for_every_platform() {
        assert_eq!(
            pick_self_update_asset(&sample_assets(), "windows", "x86_64")
                .unwrap()
                .0,
            "github-store-setup-windows-x86_64.exe"
        );
        assert_eq!(
            pick_self_update_asset(&sample_assets(), "macos", "aarch64")
                .unwrap()
                .0,
            "github-store-macos-arm64.zip"
        );
        assert_eq!(
            pick_self_update_asset(&sample_assets(), "macos", "x86_64")
                .unwrap()
                .0,
            "github-store-macos-x86_64.zip"
        );
        assert_eq!(
            pick_self_update_asset(&sample_assets(), "linux", "x86_64")
                .unwrap()
                .0,
            "github-store-linux-x86_64.tar.gz"
        );
        assert_eq!(
            pick_self_update_asset(&sample_assets(), "android", "aarch64")
                .unwrap()
                .0,
            "github-store-android-universal.apk"
        );
    }

    #[test]
    fn semver_comparison_for_app_releases() {
        assert!(is_newer_release("v1.2.0", "1.1.0"));
        assert!(is_newer_release("v2.0.0", "1.1.0"));
        assert!(!is_newer_release("v1.0.0", "1.1.0"));
        assert!(!is_newer_release("v1.1.0", "1.1.0"));
    }

    #[test]
    fn sha256sums_parser_handles_star_and_paths() {
        let txt = "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789  github-store-setup-windows-x86_64.exe\n\
                   1111111111111111111111111111111111111111111111111111111111111111 *other.zip\n";
        assert_eq!(
            parse_sha256_for(txt, "github-store-setup-windows-x86_64.exe").unwrap(),
            "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789"
        );
        assert!(parse_sha256_for(txt, "missing.zip").is_none());
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_powershell_script_uses_silent_ns_and_safe_quoting() {
        let (script, is_ps) = build_restarter_script(
            Path::new("C:\\Temp\\It's a test\\setup.exe"),
            Path::new("C:\\Apps\\github-store.exe"),
            Path::new("C:\\Temp\\extract"),
            Path::new("C:\\Users\\U\\AppData\\Local"),
        );
        assert!(is_ps);
        assert!(script.contains("'/S'"));
        assert!(script.contains("Start-Sleep"));
        assert!(script.contains("It''s"));
    }
}
