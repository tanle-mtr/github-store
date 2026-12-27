use std::path::{Path, PathBuf};

use chrono::Utc;
use gs_domain::utils::{asset_ownership, asset_variant};
use gs_domain::{
    DomainError, DomainResult, ForgeKind, InstallKind, InstalledApp, Release, RepoSummary,
    SystemPackage, Tweaks,
};
use gs_store::Database;

use crate::platform::{
    apps_root, choose_main_executable, create_windows_shortcut, extract_tar_safe, extract_zip_safe,
    install_kind_of, is_safe_managed_dir, run_command_wait, spawn_detached, split_command_line,
    write_managed_marker, MANAGED_MARKER,
};

#[derive(Debug, Clone)]
pub struct InstallInput {
    pub repo_id: i64,
    pub host: String,
    pub owner: String,
    pub repo: String,
    pub full_name: String,
    pub asset_id: i64,
    pub asset_name: String,
    pub asset_url: String,
    pub asset_size: u64,
    pub asset_sha256: Option<String>,
    pub file_path: String,
    pub release_tag: String,
    pub silent: bool,
    pub asset_filter_regex: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UninstallOutcome {
    RemovedCompletely,
    UninstallerLaunched,
    NeedsManualRemoval,
}

pub struct InstallManager {
    pub db: Database,
}

impl InstallManager {
    pub fn new(db: Database) -> Self {
        Self { db }
    }

    pub fn apps_root_dir(&self) -> PathBuf {
        apps_root()
    }

    /// Install or record a downloaded file, persisting (and deduplicating) the InstalledApp record.
    pub async fn install_downloaded(&self, input: InstallInput) -> DomainResult<InstalledApp> {
        let file_path = PathBuf::from(&input.file_path);
        if !file_path.exists() {
            return Err(DomainError::InstallFailed(format!(
                "file not found: {}",
                input.file_path
            )));
        }
        let kind = install_kind_of(&input.asset_name).unwrap_or(InstallKind::Portable);
        let repo_slug = sanitize_name(&format!("{}_{}", input.owner, input.repo));
        let app_label = derive_app_label(&input.asset_name);

        let label_for_op = app_label.clone();
        let file_for_op = file_path.clone();
        let label_for_closure = label_for_op.clone();
        let slug_for_op = repo_slug.clone();
        let silent = input.silent;
        let input_for_op = input.clone();

        let installed = tokio::task::spawn_blocking(move || -> DomainResult<(InstallKind, String, Option<String>, Option<String>, bool, String)> {
            perform_install_blocking(&file_for_op, kind, &label_for_closure, &slug_for_op, silent, &input_for_op)
        })
        .await
        .map_err(|e| DomainError::InstallFailed(e.to_string()))??;

        let (kind_final, install_path, executable_path, uninstall_command, pending, version_str) =
            installed;
        let now = Utc::now().to_rfc3339();

        let existing = self
            .db
            .find_installed_for_repo(&format!("{}:{}/{}", input.host, input.owner, input.repo))
            .await
            .unwrap_or_default();
        let prior = existing
            .iter()
            .find(|a| {
                a.package_name == package_id_for(&input.repo, &label_for_op)
                    || (a.installed_asset_name.is_some()
                        && asset_ownership::is_same_app(
                            a.installed_asset_name.as_deref().unwrap_or(""),
                            &input.asset_name,
                            Some(&a.installed_version),
                            Some(&input.release_tag),
                        ))
            })
            .cloned();

        let asset_tag_ver = asset_variant::tag_version(Some(&input.release_tag))
            .or_else(|| version_math_or_raw(&input.release_tag))
            .unwrap_or_else(|| input.release_tag.clone());

        let mut app = prior.clone().unwrap_or_else(|| InstalledApp {
            id: uuid::Uuid::new_v4().to_string(),
            repo_id: input.repo_id,
            host: input.host.clone(),
            forge: ForgeKind::for_host(&input.host),
            owner: input.owner.clone(),
            repo: input.repo.clone(),
            full_name: input.full_name.clone(),
            app_name: label_for_op_for_repo(&input.repo, &label_for_op),
            package_name: package_id_for(&input.repo, &label_for_op),
            installed_version: version_str.clone(),
            installed_tag: Some(input.release_tag.clone()),
            installed_asset_name: Some(input.asset_name.clone()),
            installed_asset_id: Some(input.asset_id),
            installed_asset_digest: input.asset_sha256.clone(),
            installed_asset_size: Some(input.asset_size),
            installed_published_at: None,
            asset_filter_regex: input.asset_filter_regex.clone(),
            pinned_variant: asset_variant::extract_variant(
                &input.asset_name,
                Some(&input.release_tag),
            ),
            preferred_tokens: None,
            preferred_glob: asset_variant::tag_glob(&input.asset_name, Some(&input.release_tag))
                .or_else(|| asset_variant::derive_glob(&input.asset_name)),
            install_path: install_path.clone(),
            executable_path: executable_path.clone(),
            uninstall_command: uninstall_command.clone(),
            install_kind: kind_final,
            installed_at: now.clone(),
            latest_version: None,
            latest_tag: None,
            latest_published_at: None,
            latest_release_id: None,
            latest_asset_id: None,
            latest_asset_name: None,
            latest_asset_url: None,
            latest_asset_digest: None,
            latest_asset_size: None,
            pending_install: pending,
            auto_update: true,
            update_available: false,
            skipped_tag: None,
        });

        // Update fields on existing record
        app.installed_version = if version_str.is_empty() {
            asset_tag_ver
        } else {
            version_str
        };
        app.installed_tag = Some(input.release_tag.clone());
        app.installed_asset_name = Some(input.asset_name.clone());
        app.installed_asset_id = Some(input.asset_id);
        app.installed_asset_digest = input.asset_sha256.clone();
        app.installed_asset_size = Some(input.asset_size);
        app.install_kind = kind_final;
        app.install_path = install_path;
        app.executable_path = executable_path;
        app.uninstall_command = uninstall_command;
        app.pending_install = pending;
        app.update_available = false;
        if app.preferred_glob.is_none() {
            app.preferred_glob =
                asset_variant::tag_glob(&input.asset_name, Some(&input.release_tag))
                    .or_else(|| asset_variant::derive_glob(&input.asset_name));
        }

        self.db.upsert_installed_app(&app).await?;
        let _ = input.asset_url;
        Ok(app)
    }

    pub async fn record_external_package(
        &self,
        pkg: &SystemPackage,
        matched_repo: Option<&RepoSummary>,
    ) -> DomainResult<InstalledApp> {
        let (owner, repo_name, host, repo_id) = match matched_repo {
            Some(r) => (r.owner.clone(), r.name.clone(), r.host.clone(), r.id),
            None => (
                "external".to_string(),
                slugify(&pkg.name),
                "github.com".to_string(),
                0,
            ),
        };
        let install_path = pkg.install_location.trim_matches('"').to_string();
        let exe = find_executable_for_external(&install_path, &pkg.display_icon, &pkg.name);
        let now = Utc::now().to_rfc3339();
        let repo_key = format!("{host}:{owner}/{repo_name}");

        let existing = self
            .db
            .find_installed_for_repo(&repo_key)
            .await
            .unwrap_or_default();
        let prior = existing
            .iter()
            .find(|a| {
                a.install_kind == InstallKind::External
                    && a.app_name.eq_ignore_ascii_case(&pkg.name)
            })
            .cloned();

        let full_name_str = if owner != "external" {
            format!("{owner}/{repo_name}")
        } else {
            pkg.name.clone()
        };
        let app = InstalledApp {
            id: prior
                .as_ref()
                .map(|p| p.id.clone())
                .unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
            repo_id,
            host: host.clone(),
            forge: ForgeKind::for_host(&host),
            owner,
            repo: repo_name.clone(),
            full_name: full_name_str,
            app_name: pkg.name.clone(),
            package_name: pkg.name.to_lowercase().replace(' ', "."),
            installed_version: if pkg.version.is_empty() {
                "0.0.0".into()
            } else {
                pkg.version.clone()
            },
            installed_tag: None,
            installed_asset_name: None,
            installed_asset_id: None,
            installed_asset_digest: None,
            installed_asset_size: None,
            installed_published_at: None,
            asset_filter_regex: None,
            pinned_variant: None,
            preferred_tokens: None,
            preferred_glob: None,
            install_path,
            executable_path: exe,
            uninstall_command: if pkg.uninstall_string.is_empty() {
                None
            } else {
                Some(pkg.uninstall_string.clone())
            },
            install_kind: InstallKind::External,
            installed_at: prior.map(|p| p.installed_at).unwrap_or(now),
            latest_version: None,
            latest_tag: None,
            latest_published_at: None,
            latest_release_id: None,
            latest_asset_id: None,
            latest_asset_name: None,
            latest_asset_url: None,
            latest_asset_digest: None,
            latest_asset_size: None,
            pending_install: false,
            auto_update: false,
            update_available: false,
            skipped_tag: None,
        };
        self.db.upsert_installed_app(&app).await?;
        Ok(app)
    }

    pub async fn launch(&self, app_id: &str) -> DomainResult<()> {
        let app = self
            .db
            .get_installed_app(app_id)
            .await?
            .ok_or(DomainError::NotFound)?;

        if cfg!(target_os = "android") {
            return launch_android_app(&app);
        }

        if let Some(exe) = app
            .executable_path
            .as_ref()
            .filter(|p| !p.is_empty() && Path::new(p).exists())
        {
            let exe_path = PathBuf::from(exe);
            #[cfg(target_os = "macos")]
            {
                if exe_path.extension().map(|e| e == "app").unwrap_or(false)
                    || exe.contains(".app/Contents/MacOS/")
                {
                    let bundle = exe.split(".app/").next().unwrap_or(&exe);
                    let bundle_path = format!("{bundle}.app");
                    let ok = run_command_wait("open", &[bundle_path], 15)?;
                    return if ok {
                        Ok(())
                    } else {
                        Err(DomainError::InstallFailed("open failed".into()))
                    };
                }
            }
            let cwd = exe_path.parent().map(|p| p.to_path_buf());
            spawn_detached(&exe, &[], cwd.as_deref())?;
            return Ok(());
        }

        let install_path = PathBuf::from(&app.install_path);
        if install_path.exists() {
            if install_path.is_dir() {
                if let Some(main) = find_main_in_dir(&install_path, &app.app_name) {
                    spawn_detached(&main.to_string_lossy(), &[], main.parent())?;
                    return Ok(());
                }
            }
            open::that(&install_path).map_err(|e| DomainError::InstallFailed(e.to_string()))?;
            return Ok(());
        }

        Err(DomainError::NotFound)
    }

    pub async fn uninstall(&self, app_id: &str) -> DomainResult<UninstallOutcome> {
        let app = self
            .db
            .get_installed_app(app_id)
            .await?
            .ok_or(DomainError::NotFound)?;
        let outcome = self.perform_uninstall(&app).await?;
        if outcome == UninstallOutcome::RemovedCompletely {
            self.db.delete_installed_app(app_id).await?;
        }
        Ok(outcome)
    }

    /// Remove tracking record only (keep files on disk) — useful for External imported apps.
    pub async fn forget(&self, app_id: &str) -> DomainResult<()> {
        self.db.delete_installed_app(app_id).await
    }

    async fn perform_uninstall(&self, app: &InstalledApp) -> DomainResult<UninstallOutcome> {
        let install_path = PathBuf::from(&app.install_path);
        let uninstall_cmd = app.uninstall_command.clone();

        match app.install_kind {
            InstallKind::External => {
                if let Some(cmd) = uninstall_cmd.filter(|s| !s.trim().is_empty()) {
                    let (exe, args) = split_command_line(&cmd);
                    spawn_detached(&exe, &args, None)?;
                    return Ok(UninstallOutcome::UninstallerLaunched);
                }
                if install_path.is_file()
                    && install_path
                        .extension()
                        .map(|e| e == "app")
                        .unwrap_or(false)
                {
                    std::fs::remove_dir_all(&install_path)
                        .map_err(|e| DomainError::InstallFailed(e.to_string()))?;
                    return Ok(UninstallOutcome::RemovedCompletely);
                }
                return Ok(UninstallOutcome::NeedsManualRemoval);
            }
            InstallKind::InstallerMsi => {
                if let Some(cmd) = uninstall_cmd {
                    let (exe, args) = split_command_line(&cmd);
                    if exe.to_lowercase().contains("msiexec") {
                        let mut new_args = args.clone();
                        for a in &mut new_args {
                            let u = a.to_uppercase();
                            if u.starts_with("/I{") {
                                *a = format!("/x{}", &a[2..]);
                            }
                        }
                        new_args.push("/passive".into());
                        spawn_detached("msiexec.exe", &new_args, None)?;
                    } else {
                        spawn_detached(&exe, &args, None)?;
                    }
                    return Ok(UninstallOutcome::UninstallerLaunched);
                }
            }
            InstallKind::Deb => {
                #[cfg(target_os = "linux")]
                {
                    let pkg_arg = app.app_name.to_lowercase();
                    let ok = tokio::task::spawn_blocking(move || {
                        run_command_wait("pkexec", &["dpkg".into(), "-r".into(), pkg_arg], 120)
                    })
                    .await
                    .unwrap_or(Ok(false))
                    .unwrap_or(false);
                    if ok {
                        self.db.delete_installed_app(&app.id).await?;
                        return Ok(UninstallOutcome::RemovedCompletely);
                    }
                }
            }
            _ => {}
        }

        // Managed portable / AppImage / macOS app directories -> safe deletion via marker verification
        if is_safe_managed_dir(&install_path) {
            tokio::fs::remove_dir_all(&install_path)
                .await
                .map_err(|e| DomainError::InstallFailed(e.to_string()))?;
            remove_windows_shortcuts(&app.app_name);
            return Ok(UninstallOutcome::RemovedCompletely);
        }

        if app.install_kind == InstallKind::AppImage && install_path.is_file() {
            let _ = tokio::fs::remove_file(&install_path).await;
            remove_desktop_files(&app.app_name);
            return Ok(UninstallOutcome::RemovedCompletely);
        }

        if let Some(cmd) = uninstall_cmd.filter(|s| !s.trim().is_empty()) {
            let (exe, args) = split_command_line(&cmd);
            spawn_detached(&exe, &args, None)?;
            return Ok(UninstallOutcome::UninstallerLaunched);
        }

        remove_windows_shortcuts(&app.app_name);
        Ok(UninstallOutcome::NeedsManualRemoval)
    }

    pub async fn scan_system_apps(&self) -> DomainResult<Vec<SystemPackage>> {
        tokio::task::spawn_blocking(crate::platform::scan_system_packages)
            .await
            .map_err(|e| DomainError::InstallFailed(e.to_string()))?
    }

    pub async fn check_updates_for(
        &self,
        apps: &[InstalledApp],
        releases_by_repo: &std::collections::HashMap<String, Vec<Release>>,
        tweaks: &Tweaks,
    ) -> Vec<InstalledApp> {
        let mut out = Vec::with_capacity(apps.len());
        for app in apps {
            let repo_key = app.repo_key();
            if let Some(releases) = releases_by_repo.get(&repo_key) {
                let updated = crate::updater::compute_update(app, releases, tweaks, apps);
                let _ = self.db.upsert_installed_app(&updated).await;
                out.push(updated);
            } else {
                out.push(app.clone());
            }
        }
        out
    }
}

fn sanitize_name(raw: &str) -> String {
    raw.chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn slugify(raw: &str) -> String {
    raw.to_lowercase().replace(' ', "-")
}

fn package_id_for(repo: &str, label: &str) -> String {
    format!("{}.{}", slugify(repo), slugify(label))
}

fn label_for_op_for_repo(repo: &str, label: &str) -> String {
    if label.is_empty() {
        repo.to_string()
    } else {
        label.to_string()
    }
}

fn version_math_or_raw(tag: &str) -> Option<String> {
    let v = gs_domain::utils::version_math::normalize_version(Some(tag));
    if v.is_empty() {
        None
    } else {
        Some(v)
    }
}

fn derive_app_label(asset_name: &str) -> String {
    let stem = asset_variant::extract_base_stem(asset_name);
    if stem.is_empty() {
        String::new()
    } else {
        stem
    }
}

fn perform_install_blocking(
    file: &Path,
    kind: InstallKind,
    label: &str,
    slug: &str,
    silent: bool,
    input: &InstallInput,
) -> DomainResult<(
    InstallKind,
    String,
    Option<String>,
    Option<String>,
    bool,
    String,
)> {
    let tag_ver = asset_variant::tag_version(Some(&input.release_tag))
        .unwrap_or_else(|| input.release_tag.clone());
    match kind {
        InstallKind::InstallerExe => {
            let mut args: Vec<String> = Vec::new();
            if silent {
                // NSIS only understands /S; Inno Setup uses /VERYSILENT.
                let lower = input.asset_name.to_lowercase();
                if lower.contains("inno") {
                    args = vec![
                        "/VERYSILENT".into(),
                        "/SUPPRESSMSGBOXES".into(),
                        "/NORESTART".into(),
                    ];
                } else {
                    args = vec!["/S".into()];
                }
            }
            let mut cmd = std::process::Command::new(file);
            cmd.args(&args);
            #[cfg(target_os = "windows")]
            {
                use std::os::windows::process::CommandExt;
                if silent {
                    cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
                }
            }
            let mut child = cmd
                .spawn()
                .map_err(|e| DomainError::InstallFailed(format!("run installer: {e}")))?;

            if silent {
                let start = std::time::Instant::now();
                loop {
                    match child.try_wait() {
                        Ok(Some(_)) => break,
                        Ok(None) => {
                            if start.elapsed().as_secs() > 600 {
                                let _ = child.kill();
                                break;
                            }
                            std::thread::sleep(std::time::Duration::from_millis(500));
                        }
                        Err(_) => break,
                    }
                }
                if let Some(found) = locate_installed_windows_app(label, &input.repo) {
                    return Ok((
                        InstallKind::InstallerExe,
                        found.0,
                        found.1,
                        found.2,
                        false,
                        tag_ver,
                    ));
                }
            }
            // Interactive installer (or silent installer whose path wasn't auto-detected yet)
            Ok((
                InstallKind::InstallerExe,
                file.parent()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_default(),
                None,
                None,
                true,
                tag_ver,
            ))
        }
        InstallKind::InstallerMsi => {
            let mut args = vec!["/i".into(), file.to_string_lossy().to_string()];
            if silent {
                args.push("/qn".into());
            } else {
                args.push("/passive".into());
            }
            args.push("/norestart".into());
            run_command_wait("msiexec.exe", &args, 600)?;
            if let Some(found) = locate_installed_windows_app(label, &input.repo) {
                return Ok((
                    InstallKind::InstallerMsi,
                    found.0,
                    found.1,
                    found.2,
                    false,
                    tag_ver,
                ));
            }
            Ok((
                InstallKind::InstallerMsi,
                String::new(),
                None,
                None,
                true,
                tag_ver,
            ))
        }
        InstallKind::AppImage => {
            let dest_dir = apps_root().join(slug);
            std::fs::create_dir_all(&dest_dir)
                .map_err(|e| DomainError::InstallFailed(e.to_string()))?;
            let dest_app = dest_dir.join(file.file_name().unwrap_or_default());
            std::fs::copy(file, &dest_app)
                .map_err(|e| DomainError::InstallFailed(e.to_string()))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&dest_app, std::fs::Permissions::from_mode(0o755));
            }
            create_linux_desktop_entry(label, &dest_app);
            write_managed_marker(
                &dest_dir,
                label,
                &format!("https://{}/{}/{}", input.host, input.owner, input.repo),
            );
            Ok((
                InstallKind::AppImage,
                dest_app.to_string_lossy().to_string(),
                Some(dest_app.to_string_lossy().to_string()),
                None,
                false,
                tag_ver,
            ))
        }
        InstallKind::Deb => {
            let path_s = file.to_string_lossy().to_string();
            let pkg_name = query_deb_field(file, "Package").unwrap_or_else(|| input.repo.clone());
            let ver = query_deb_field(file, "Version").unwrap_or_else(|| tag_ver.clone());
            let ok = run_command_wait("pkexec", &["dpkg".into(), "-i".into(), path_s], 300)
                .unwrap_or(false)
                || run_command_wait(
                    "sudo",
                    &[
                        "dpkg".into(),
                        "-i".into(),
                        file.to_string_lossy().to_string(),
                    ],
                    300,
                )
                .unwrap_or(false);
            if !ok {
                return Err(DomainError::InstallFailed(
                    "dpkg -i failed (admin privileges required)".into(),
                ));
            }
            Ok((InstallKind::Deb, pkg_name, None, None, false, ver))
        }
        InstallKind::Dmg => install_macos_dmg(file, slug, label, input, &tag_ver),
        InstallKind::Pkg => {
            let path_s = file.to_string_lossy().to_string();
            let script = format!(
                "do shell script \"installer -pkg '{}' -target /\" with administrator privileges",
                path_s.replace('\'', "'\\''")
            );
            let ok = run_command_wait("osascript", &["-e".into(), script], 300).unwrap_or(false);
            if !ok {
                return Err(DomainError::InstallFailed("pkg installation failed".into()));
            }
            let found = find_macos_app_for(label, &input.repo);
            Ok((
                InstallKind::Pkg,
                found.clone().unwrap_or_default(),
                found,
                None,
                false,
                tag_ver,
            ))
        }
        InstallKind::Portable | InstallKind::Rpm => {
            let dest_dir = apps_root().join(slug);
            if dest_dir.exists() {
                let _ = std::fs::remove_dir_all(&dest_dir);
            }
            std::fs::create_dir_all(&dest_dir)
                .map_err(|e| DomainError::InstallFailed(e.to_string()))?;
            let lower = file.to_string_lossy().to_lowercase();
            let files = if lower.ends_with(".zip") {
                extract_zip_safe(file, &dest_dir)?
            } else if lower.ends_with(".tar.gz")
                || lower.ends_with(".tgz")
                || lower.ends_with(".tar.xz")
            {
                extract_tar_safe(file, &dest_dir)?
            } else {
                return Err(DomainError::Unsupported(format!("archive format: {lower}")));
            };
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                for f in &files {
                    let _ = std::fs::set_permissions(f, std::fs::Permissions::from_mode(0o755));
                }
            }
            let exe =
                choose_main_executable(&files, if label.is_empty() { &input.repo } else { label });
            write_managed_marker(
                &dest_dir,
                label,
                &format!("https://{}/{}/{}", input.host, input.owner, input.repo),
            );
            if let Some(exe_path) = &exe {
                create_linux_desktop_entry(label, exe_path);
                create_windows_shortcut(exe_path, &label_for_op_for_repo(&input.repo, label));
            }
            Ok((
                InstallKind::Portable,
                dest_dir.to_string_lossy().to_string(),
                exe.map(|p| p.to_string_lossy().to_string()),
                None,
                false,
                tag_ver,
            ))
        }
        InstallKind::Apk => {
            #[cfg(target_os = "android")]
            {
                let ok = launch_android_install_intent(file, input.asset_size);
                if ok {
                    return Ok((
                        InstallKind::Apk,
                        file.to_string_lossy().to_string(),
                        None,
                        None,
                        true,
                        tag_ver,
                    ));
                }
            }
            // Desktop downloading an APK: open containing folder
            if let Some(parent) = file.parent() {
                let _ = open::that(parent);
            }
            Err(DomainError::Unsupported(if cfg!(target_os = "android") {
                "system package installer unavailable".into()
            } else {
                "APK is an Android package; switch Details platform filter to your desktop OS to install here.".into()
            }))
        }
        InstallKind::External | InstallKind::MacApp => Ok((
            kind,
            file.to_string_lossy().to_string(),
            None,
            None,
            false,
            tag_ver,
        )),
    }
}

fn create_linux_desktop_entry(app_name: &str, exec_path: &Path) {
    #[cfg(target_os = "linux")]
    {
        if let Some(home) = dirs::home_dir() {
            let dir = home.join(".local").join("share").join("applications");
            let _ = std::fs::create_dir_all(&dir);
            let slug: String = app_name
                .to_lowercase()
                .chars()
                .map(|c| if c.is_alphanumeric() { c } else { '-' })
                .collect();
            let desktop = format!(
                "[Desktop Entry]\nType=Application\nName={}\nExec={}\nTerminal=false\nCategories=Utility;\n",
                app_name,
                exec_path.to_string_lossy()
            );
            let _ = std::fs::write(dir.join(format!("github-store-{slug}.desktop")), desktop);
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (app_name, exec_path);
}

fn remove_desktop_files(app_name: &str) {
    #[cfg(target_os = "linux")]
    {
        if let Some(home) = dirs::home_dir() {
            let dir = home.join(".local").join("share").join("applications");
            let slug: String = app_name
                .to_lowercase()
                .chars()
                .map(|c| if c.is_alphanumeric() { c } else { '-' })
                .collect();
            let _ = std::fs::remove_file(dir.join(format!("github-store-{slug}.desktop")));
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = app_name;
}

fn remove_windows_shortcuts(app_name: &str) {
    #[cfg(target_os = "windows")]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            let dir = PathBuf::from(appdata)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs")
                .join("GitHub Store");
            let _ = std::fs::remove_file(dir.join(format!("{app_name}.lnk")));
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = app_name;
}

#[cfg(target_os = "windows")]
fn locate_installed_windows_app(
    label: &str,
    repo: &str,
) -> Option<(String, Option<String>, Option<String>)> {
    use winreg::enums::{
        HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
    };
    use winreg::RegKey;
    let roots = [
        (HKEY_LOCAL_MACHINE, KEY_READ | KEY_WOW64_64KEY),
        (HKEY_CURRENT_USER, KEY_READ),
        (HKEY_LOCAL_MACHINE, KEY_READ | KEY_WOW64_32KEY),
    ];
    let label_low = label.to_lowercase();
    let repo_low = repo.to_lowercase();

    for (hkey, flags) in roots {
        let root = RegKey::predef(hkey);
        let Ok(uninstall) = root.open_subkey_with_flags(
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
            flags,
        ) else {
            continue;
        };
        for name_res in uninstall.enum_keys() {
            let Ok(name) = name_res else { continue };
            let Ok(k) = uninstall.open_subkey_with_flags(&name, flags) else {
                continue;
            };
            let dn: String = k.get_value("DisplayName").unwrap_or_default();
            let dnl = dn.to_lowercase();
            if !label_low.is_empty() && !dnl.contains(&label_low) && !dnl.contains(&repo_low) {
                continue;
            }
            if label_low.is_empty() && !dnl.contains(&repo_low) {
                continue;
            }
            let loc: String = k.get_value("InstallLocation").unwrap_or_default();
            let uninst: String = k.get_value("UninstallString").unwrap_or_default();
            let icon: String = k.get_value("DisplayIcon").unwrap_or_default();
            let icon_clean = icon
                .trim_matches('"')
                .split(',')
                .next()
                .unwrap_or("")
                .to_string();
            let mut exe_path =
                if icon_clean.to_lowercase().ends_with(".exe") && Path::new(&icon_clean).exists() {
                    Some(icon_clean)
                } else {
                    None
                };
            let mut dir = if !loc.is_empty() && Path::new(&loc).exists() {
                PathBuf::from(loc)
            } else {
                PathBuf::new()
            };
            if exe_path.is_none() {
                if dir.as_os_str().is_empty() {
                    if let Some(ico) = &exe_path {
                        dir = PathBuf::from(ico)
                            .parent()
                            .unwrap_or(Path::new(""))
                            .to_path_buf();
                    }
                }
                if !dir.as_os_str().is_empty() {
                    if let Some(found) = find_main_in_dir(&dir, label) {
                        exe_path = Some(found.to_string_lossy().to_string());
                    }
                }
            } else if dir.as_os_str().is_empty() {
                if let Some(e) = &exe_path {
                    dir = PathBuf::from(e)
                        .parent()
                        .unwrap_or(Path::new(""))
                        .to_path_buf();
                }
            }
            if dir.as_os_str().is_empty() {
                dir = PathBuf::from(&exe_path.clone().unwrap_or_default())
                    .parent()
                    .unwrap_or(Path::new(""))
                    .to_path_buf();
            }
            return Some((
                dir.to_string_lossy().to_string(),
                exe_path,
                if uninst.is_empty() {
                    None
                } else {
                    Some(uninst)
                },
            ));
        }
    }
    None
}

#[cfg(not(target_os = "windows"))]
fn locate_installed_windows_app(
    _label: &str,
    _repo: &str,
) -> Option<(String, Option<String>, Option<String>)> {
    None
}

fn query_deb_field(file: &Path, field: &str) -> Option<String> {
    let out = std::process::Command::new("dpkg-deb")
        .args(vec![
            String::from("-f"),
            file.to_string_lossy().to_string(),
            field.to_string(),
        ])
        .output()
        .ok()?;
    if out.status.success() {
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !s.is_empty() {
            return Some(s);
        }
    }
    None
}

#[cfg(target_os = "macos")]
fn install_macos_dmg(
    file: &Path,
    slug: &str,
    label: &str,
    input: &InstallInput,
    tag_ver: &str,
) -> DomainResult<(
    InstallKind,
    String,
    Option<String>,
    Option<String>,
    bool,
    String,
)> {
    let out = std::process::Command::new("hdiutil")
        .args(["attach", "-nobrowse", "-readonly", &file.to_string_lossy()])
        .output()
        .map_err(|e| DomainError::InstallFailed(e.to_string()))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let mount_point = text
        .lines()
        .filter_map(|l| l.split_whitespace().last())
        .find(|p| p.starts_with("/Volumes/"))
        .map(|s| s.to_string());
    let Some(mount) = mount_point else {
        return Err(DomainError::InstallFailed(
            "hdiutil could not mount dmg".into(),
        ));
    };

    let mut app_bundle: Option<PathBuf> = None;
    if let Ok(rd) = std::fs::read_dir(&mount) {
        for e in rd.flatten() {
            if e.path().extension().map(|x| x == "app").unwrap_or(false) {
                app_bundle = Some(e.path());
                break;
            }
        }
    }
    let mut dest = String::new();
    let mut exe = None;
    if let Some(bundle) = app_bundle {
        let apps_dir = PathBuf::from("/Applications");
        let target_dir = if apps_dir.exists() {
            let test = apps_dir.join(".gs_write_test");
            if std::fs::File::create(&test).is_ok() {
                let _ = std::fs::remove_file(&test);
                apps_dir
            } else {
                dirs::home_dir()
                    .unwrap_or_else(|| PathBuf::from("/tmp"))
                    .join("Applications")
            }
        } else {
            dirs::home_dir()
                .unwrap_or_else(|| PathBuf::from("/tmp"))
                .join("Applications")
        };
        std::fs::create_dir_all(&target_dir).ok();
        let target_app = target_dir.join(bundle.file_name().unwrap_or_default());
        if target_app.exists() {
            let _ = std::fs::remove_dir_all(&target_app);
        }
        run_command_wait(
            "cp",
            &[
                "-R".into(),
                bundle.to_string_lossy().to_string(),
                target_app.to_string_lossy().to_string(),
            ],
            120,
        )?;
        dest = target_app.to_string_lossy().to_string();
        exe = Some(dest.clone());
    }
    let _ = run_command_wait("hdiutil", &["detach".into(), mount], 30);
    Ok((
        InstallKind::MacApp,
        dest,
        exe,
        None,
        false,
        tag_ver.to_string(),
    ))
}

#[cfg(not(target_os = "macos"))]
fn install_macos_dmg(
    _file: &Path,
    _slug: &str,
    _label: &str,
    _input: &InstallInput,
    _tag_ver: &str,
) -> DomainResult<(
    InstallKind,
    String,
    Option<String>,
    Option<String>,
    bool,
    String,
)> {
    Err(DomainError::Unsupported(
        "DMG packages can only be installed on macOS".into(),
    ))
}

#[cfg(target_os = "macos")]
fn find_macos_app_for(label: &str, repo: &str) -> Option<String> {
    for base in [
        "/Applications".to_string(),
        dirs::home_dir()
            .unwrap_or_default()
            .join("Applications")
            .to_string_lossy()
            .to_string(),
    ] {
        if let Ok(rd) = std::fs::read_dir(base) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_lowercase();
                if name.ends_with(".app")
                    && (name.contains(&label.to_lowercase()) || name.contains(&repo.to_lowercase()))
                {
                    return Some(e.path().to_string_lossy().to_string());
                }
            }
        }
    }
    None
}

fn find_main_in_dir(dir: &Path, hint: &str) -> Option<PathBuf> {
    let mut files = Vec::new();
    collect_files_limited(dir, &mut files, 0);
    choose_main_executable(&files, hint)
}

fn collect_files_limited(dir: &Path, out: &mut Vec<PathBuf>, depth: u32) {
    if depth > 3 {
        return;
    }
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                collect_files_limited(&p, out, depth + 1);
            } else {
                out.push(p);
            }
        }
    }
}

fn find_executable_for_external(install_location: &str, icon: &str, name: &str) -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        let icon_clean = icon.trim_matches('"').split(',').next().unwrap_or("");
        if icon_clean.to_lowercase().ends_with(".exe") && Path::new(icon_clean).exists() {
            return Some(icon_clean.to_string());
        }
    }
    let _ = icon;
    let p = PathBuf::from(install_location);
    if p.is_file() {
        return Some(install_location.to_string());
    }
    if p.is_dir() {
        return find_main_in_dir(&p, name).map(|x| x.to_string_lossy().to_string());
    }
    None
}

#[cfg(target_os = "android")]
mod android_jni {
    pub fn open_apk_installer(path: &str) -> bool {
        // Invoke Android's package installer activity via `am start` (fallback after `pm install`).
        let safe = path.replace('\'', "");
        let uri = format!("file:///{}", safe.trim_start_matches('/'));
        let script = format!(
            "am start -a android.intent.action.VIEW -d '{}' -t application/vnd.android.package-archive 2>/dev/null",
            uri
        );
        std::process::Command::new("sh")
            .args(["-c", &script])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
}

#[cfg(target_os = "android")]
fn launch_android_install_intent(file: &Path, _size: u64) -> bool {
    // Silent-capable when shell/root or Shizuku rish environment is present (`pm install`).
    let path_s = file.to_string_lossy().to_string();
    let script = format!("pm install -r '{}'", path_s.replace('\'', ""));
    let ok = std::process::Command::new("sh")
        .args(["-c", &script])
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if ok {
        return true;
    }
    // Standard Android package installer Intent via `am start`
    let am_ok = std::process::Command::new("am")
        .args([
            "start",
            "-a",
            "android.intent.action.VIEW",
            "-d",
            &format!("file://{path_s}"),
            "-t",
            "application/vnd.android.package-archive",
        ])
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if am_ok {
        return true;
    }
    android_jni::open_apk_installer(&path_s)
}

#[cfg(target_os = "android")]
fn launch_android_app(app: &InstalledApp) -> DomainResult<()> {
    // Launch package by package_name if known, else open stored install_path via am start.
    let out = std::process::Command::new("sh")
        .args([
            "-c",
            &format!(
                "monkey -p {} -c android.intent.category.LAUNCHER 1",
                app.package_name
            ),
        ])
        .status();
    if out.map(|s| s.success()).unwrap_or(false) {
        Ok(())
    } else {
        Err(DomainError::InstallFailed(
            "could not launch android package".into(),
        ))
    }
}

#[cfg(not(target_os = "android"))]
fn launch_android_app(_app: &InstalledApp) -> DomainResult<()> {
    Err(DomainError::Unsupported(
        "Android package launch requires Android".into(),
    ))
}

// Keep marker const referenced on all platforms
const _: &str = MANAGED_MARKER;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slug_and_package_ids() {
        assert_eq!(slugify("My Cool App"), "my-cool-app");
        assert_eq!(package_id_for("MyRepo", "My App"), "myrepo.my-app");
        let _ = MANAGED_MARKER;
    }
}

#[cfg(not(target_os = "macos"))]
fn find_macos_app_for(_label: &str, _repo: &str) -> Option<String> {
    None
}
