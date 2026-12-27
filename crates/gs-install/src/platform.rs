use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use gs_domain::{DomainError, DomainResult, InstallKind, SystemPackage};

pub const MANAGED_MARKER: &str = ".github-store-app";

pub fn apps_root() -> PathBuf {
    if let Ok(custom) = std::env::var("GS_APPS_ROOT") {
        return PathBuf::from(custom);
    }
    #[cfg(target_os = "windows")]
    {
        let base = std::env::var("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("."));
        base.join("GitHubStore-Rust").join("Apps")
    }
    #[cfg(target_os = "macos")]
    {
        dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("Applications")
            .join("GitHubStore")
    }
    #[cfg(target_os = "linux")]
    {
        dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".local")
            .join("share")
            .join("github-store")
            .join("apps")
    }
    #[cfg(target_os = "android")]
    {
        std::env::var("GS_ANDROID_FILES_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("."))
            .join("apps")
    }
    #[cfg(not(any(
        target_os = "windows",
        target_os = "macos",
        target_os = "linux",
        target_os = "android"
    )))]
    {
        PathBuf::from("./apps")
    }
}

pub fn install_kind_of(file_name: &str) -> Option<InstallKind> {
    let lower = file_name.to_lowercase();
    if lower.ends_with(".exe") {
        Some(InstallKind::InstallerExe)
    } else if lower.ends_with(".msi") {
        Some(InstallKind::InstallerMsi)
    } else if lower.ends_with(".appimage") {
        Some(InstallKind::AppImage)
    } else if lower.ends_with(".deb") {
        Some(InstallKind::Deb)
    } else if lower.ends_with(".rpm") {
        Some(InstallKind::Rpm)
    } else if lower.ends_with(".dmg") {
        Some(InstallKind::Dmg)
    } else if lower.ends_with(".pkg") {
        Some(InstallKind::Pkg)
    } else if lower.ends_with(".apk") {
        Some(InstallKind::Apk)
    } else if lower.ends_with(".zip")
        || lower.ends_with(".tar.gz")
        || lower.ends_with(".tgz")
        || lower.ends_with(".tar.xz")
        || lower.ends_with(".7z")
    {
        Some(InstallKind::Portable)
    } else {
        None
    }
}

/// Spawn detached process so child doesn't die when app exits (Windows GUI apps won't open a console).
pub fn spawn_detached(program: &str, args: &[String], cwd: Option<&Path>) -> DomainResult<u32> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP
        cmd.creation_flags(0x00000008 | 0x00000200);
    }
    let child = cmd
        .spawn()
        .map_err(|e| DomainError::InstallFailed(format!("spawn {program}: {e}")))?;
    Ok(child.id())
}

/// Parse Windows uninstall strings like `"C:\Program Files\App\uninstall.exe" /S` or `MsiExec.exe /X{...}`.
pub fn split_command_line(cmdline: &str) -> (String, Vec<String>) {
    let s = cmdline.trim();
    if let Some(rest) = s.strip_prefix('"') {
        if let Some(end) = rest.find('"') {
            let exe = rest[..end].to_string();
            let args = shell_words_simple(&rest[end + 1..]);
            return (exe, args);
        }
    }
    let words = shell_words_simple(s);
    if words.is_empty() {
        return (s.to_string(), vec![]);
    }
    (words[0].clone(), words[1..].to_vec())
}

fn shell_words_simple(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quote = false;
    for c in s.chars() {
        match c {
            '"' => in_quote = !in_quote,
            c if c.is_whitespace() && !in_quote => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

pub fn run_command_wait(program: &str, args: &[String], timeout_secs: u64) -> DomainResult<bool> {
    let mut cmd = Command::new(program);
    cmd.args(args);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW for CLI helpers
    }
    let mut child = cmd
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| DomainError::InstallFailed(format!("run {program}: {e}")))?;

    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status.success()),
            Ok(None) => {
                if start.elapsed().as_secs() > timeout_secs {
                    let _ = child.kill();
                    return Ok(false);
                }
                std::thread::sleep(std::time::Duration::from_millis(300));
            }
            Err(e) => return Err(DomainError::InstallFailed(e.to_string())),
        }
    }
}

/// Safe extraction of a zip archive into destination (protects against Zip Slip traversal).
pub fn extract_zip_safe(zip_path: &Path, dest: &Path) -> DomainResult<Vec<PathBuf>> {
    let file =
        std::fs::File::open(zip_path).map_err(|e| DomainError::InstallFailed(e.to_string()))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| DomainError::InstallFailed(format!("zip open: {e}")))?;
    let mut extracted = Vec::new();
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| DomainError::InstallFailed(e.to_string()))?;
        let Some(rel) = entry.enclosed_name() else {
            continue;
        };
        let out_path = dest.join(rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&out_path)
                .map_err(|e| DomainError::InstallFailed(e.to_string()))?;
            continue;
        }
        if let Some(parent) = out_path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| DomainError::InstallFailed(e.to_string()))?;
        }
        let mut out_file = std::fs::File::create(&out_path)
            .map_err(|e| DomainError::InstallFailed(e.to_string()))?;
        std::io::copy(&mut entry, &mut out_file)
            .map_err(|e| DomainError::InstallFailed(e.to_string()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if let Some(mode) = entry.unix_mode() {
                let _ = std::fs::set_permissions(&out_path, std::fs::Permissions::from_mode(mode));
            }
        }
        extracted.push(out_path);
    }
    Ok(extracted)
}

pub fn extract_tar_safe(archive_path: &Path, dest: &Path) -> DomainResult<Vec<PathBuf>> {
    let file =
        std::fs::File::open(archive_path).map_err(|e| DomainError::InstallFailed(e.to_string()))?;
    let lower = archive_path.to_string_lossy().to_lowercase();
    std::fs::create_dir_all(dest).map_err(|e| DomainError::InstallFailed(e.to_string()))?;
    let mut paths = Vec::new();

    if lower.ends_with(".tar.xz") || lower.ends_with(".txz") {
        // Use system tar if xz decompression not in flate2
        let status = run_command_wait(
            "tar",
            &[
                "-xf".into(),
                archive_path.to_string_lossy().to_string(),
                "-C".into(),
                dest.to_string_lossy().to_string(),
            ],
            120,
        )?;
        if !status {
            return Err(DomainError::InstallFailed("tar extraction failed".into()));
        }
        collect_files(dest, &mut paths, 0);
        return Ok(paths);
    }

    let decoder = flate2::read::GzDecoder::new(file);
    let mut archive = tar::Archive::new(decoder);
    let entries = archive
        .entries()
        .map_err(|e| DomainError::InstallFailed(e.to_string()))?;
    for entry in entries {
        let mut e = entry.map_err(|e| DomainError::InstallFailed(e.to_string()))?;
        if let Ok(p) = e.path() {
            if p.components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
            {
                continue;
            }
            let target = dest.join(p.as_ref());
            let _ = e.unpack(&target);
            if e.header().entry_type().is_file() {
                paths.push(target);
            }
        }
    }
    Ok(paths)
}

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>, depth: u32) {
    if depth > 6 {
        return;
    }
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                collect_files(&p, out, depth + 1);
            } else {
                out.push(p);
            }
        }
    }
}

/// Picks the most likely main application executable inside an extracted portable bundle.
pub fn choose_main_executable(files: &[PathBuf], app_hint: &str) -> Option<PathBuf> {
    let hint = app_hint.to_lowercase().replace([' ', '-', '_'], "");
    let mut candidates: Vec<(i32, PathBuf)> = Vec::new();

    for f in files {
        let name = f
            .file_name()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let full = f.to_string_lossy().to_lowercase();
        if full.contains("__macosx") || full.contains(".dSYM") {
            continue;
        }
        if name.contains("uninstall")
            || name.contains("unins")
            || name.contains("crash")
            || name.contains("updater")
            || name.contains("setup")
        {
            continue;
        }
        let mut score = 0i32;
        let name_clean = name.replace([' ', '-', '_'], "");

        #[cfg(target_os = "windows")]
        {
            if !name.ends_with(".exe") {
                continue;
            }
            score += 10;
        }
        #[cfg(target_os = "macos")]
        {
            if full.contains(".app/contents/macos/") {
                score += 50;
            } else if name.contains('.') {
                continue;
            } else {
                score += 5;
            }
        }
        #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
        {
            if name.ends_with(".so")
                || name.contains(".so.")
                || name.ends_with(".txt")
                || name.ends_with(".md")
                || name.ends_with(".json")
                || name.ends_with(".png")
                || name.ends_with(".svg")
                || name.ends_with(".dll")
            {
                continue;
            }
            if full.contains("share/") || full.contains("doc/") || full.contains("man/") {
                continue;
            }
            if !name.contains('.') {
                score += 15;
            }
        }

        if name_clean.starts_with(&hint)
            || hint.starts_with(&name_clean.chars().take(hint.len()).collect::<String>())
        {
            score += 40;
        }
        if !name.contains('.') && !name.contains(' ') {
            score += 5;
        }
        if !f.to_string_lossy().contains("bin/") {
            score += 2;
        } else {
            score += 6; // bin/ directory usually holds the real executable
        }
        candidates.push((score, f.clone()));
    }

    candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    candidates.into_iter().next().map(|(_, p)| p)
}

/// On Windows create a Start Menu shortcut for a managed executable using PowerShell WScript.Shell.
pub fn create_windows_shortcut(exe_path: &Path, app_name: &str) -> Option<PathBuf> {
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (exe_path, app_name);
        return None;
    }
    #[cfg(target_os = "windows")]
    {
        let appdata = std::env::var("APPDATA").ok()?;
        let dir = PathBuf::from(appdata)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join("GitHub Store");
        let _ = std::fs::create_dir_all(&dir);
        let safe_name: String = app_name
            .chars()
            .filter(|c| !matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
            .collect();
        let lnk = dir.join(format!("{safe_name}.lnk"));
        let script = format!(
            "$ws = New-Object -ComObject WScript.Shell; $sc = $ws.CreateShortcut('{}'); $sc.TargetPath = '{}'; $sc.WorkingDirectory = '{}'; $sc.Save()",
            lnk.to_string_lossy().replace('\'', "''"),
            exe_path.to_string_lossy().replace('\'', "''"),
            exe_path.parent().unwrap_or(Path::new(".")).to_string_lossy().replace('\'', "''"),
        );
        let _ = Command::new("powershell")
            .args(["-NoProfile", "-Command", &script])
            .output();
        if lnk.exists() {
            Some(lnk)
        } else {
            None
        }
    }
}

pub fn write_managed_marker(dir: &Path, app_name: &str, repo_url: &str) {
    let content = format!("app={}\nrepo={}\n", app_name, repo_url);
    let _ = std::fs::write(dir.join(MANAGED_MARKER), content);
}

pub fn is_safe_managed_dir(dir: &Path) -> bool {
    if !dir.join(MANAGED_MARKER).exists() {
        return false;
    }
    let root = apps_root();
    let Ok(canon_root) = root.canonicalize() else {
        return true;
    };
    if let Ok(canon_dir) = dir.canonicalize() {
        return canon_dir.starts_with(&canon_root)
            && canon_dir != canon_root
            && canon_dir.components().count() > canon_root.components().count();
    }
    false
}

// ---------------- OS Package Scanning ----------------

pub fn scan_system_packages() -> DomainResult<Vec<SystemPackage>> {
    #[cfg(target_os = "windows")]
    {
        return scan_windows_registry();
    }
    #[cfg(target_os = "macos")]
    {
        return Ok(scan_macos_applications());
    }
    #[cfg(all(
        not(target_os = "windows"),
        not(target_os = "macos"),
        not(target_os = "android")
    ))]
    {
        return Ok(scan_linux_desktop_entries());
    }
    #[cfg(target_os = "android")]
    {
        return Ok(Vec::new());
    }
    #[allow(unreachable_code)]
    Ok(Vec::new())
}

#[cfg(target_os = "windows")]
fn scan_windows_registry() -> DomainResult<Vec<SystemPackage>> {
    use winreg::enums::{
        HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
    };
    use winreg::RegKey;
    #[allow(unused_imports)]
    use winreg::RegKey as _;

    let roots: Vec<(winreg::HKEY, &str, u32)> = vec![
        (
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
            KEY_READ | KEY_WOW64_64KEY,
        ),
        (
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
            KEY_READ,
        ),
        (
            HKEY_CURRENT_USER,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
            KEY_READ,
        ),
        (
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
            KEY_READ | KEY_WOW64_32KEY,
        ),
    ];

    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (hkey, subkey, flags) in roots {
        let root = RegKey::predef(hkey);
        let Ok(uninstall) = root.open_subkey_with_flags(subkey, flags) else {
            continue;
        };
        for name_res in uninstall.enum_keys() {
            let Ok(name) = name_res else { continue };
            let Ok(k) = uninstall.open_subkey_with_flags(&name, flags) else {
                continue;
            };
            let display_name: String = k.get_value("DisplayName").unwrap_or_default();
            let display_name = display_name.trim().to_string();
            if display_name.is_empty() {
                continue;
            }
            let system_component: u32 = k.get_value("SystemComponent").unwrap_or(0);
            if system_component == 1 {
                continue;
            }
            let uninstall_string: String = k.get_value("UninstallString").unwrap_or_default();
            if uninstall_string.is_empty() {
                continue;
            }
            let version: String = k.get_value("DisplayVersion").unwrap_or_default();
            let publisher: String = k.get_value("Publisher").unwrap_or_default();
            let install_location: String = k.get_value("InstallLocation").unwrap_or_default();
            let display_icon: String = k.get_value("DisplayIcon").unwrap_or_default();
            let dedup_key = format!("{}|{}", display_name.to_lowercase(), version.to_lowercase());
            if !seen.insert(dedup_key) {
                continue;
            }
            out.push(SystemPackage {
                name: display_name,
                version,
                publisher,
                install_location,
                uninstall_string,
                display_icon,
                estimated_match: None,
            });
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(out)
}

#[cfg(target_os = "macos")]
fn scan_macos_applications() -> Vec<SystemPackage> {
    let mut out = Vec::new();
    let mut dirs_to_scan = vec![PathBuf::from("/Applications")];
    if let Some(home) = dirs::home_dir() {
        dirs_to_scan.push(home.join("Applications"));
    }
    for dir in dirs_to_scan {
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().map(|x| x == "app").unwrap_or(false) {
                    let name = p
                        .file_stem()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_default();
                    let mut version = String::new();
                    let plist = p.join("Contents").join("Info.plist");
                    if let Ok(content) = std::fs::read_to_string(plist) {
                        if let Some(idx) = content.find("<key>CFBundleShortVersionString</key>") {
                            let tail = &content[idx..];
                            if let (Some(a), Some(b)) =
                                (tail.find("<string>"), tail.find("</string>"))
                            {
                                if a < b {
                                    version = tail[a + 8..b].to_string();
                                }
                            }
                        }
                    }
                    out.push(SystemPackage {
                        name,
                        version,
                        publisher: String::new(),
                        install_location: p.to_string_lossy().to_string(),
                        uninstall_string: String::new(),
                        display_icon: p.to_string_lossy().to_string(),
                        estimated_match: None,
                    });
                }
            }
        }
    }
    out
}

#[cfg(all(
    not(target_os = "windows"),
    not(target_os = "macos"),
    not(target_os = "android")
))]
fn scan_linux_desktop_entries() -> Vec<SystemPackage> {
    let mut out = Vec::new();
    let mut dirs_to_scan = vec![PathBuf::from("/usr/share/applications")];
    if let Some(home) = dirs::home_dir() {
        dirs_to_scan.push(home.join(".local").join("share").join("applications"));
    }
    for dir in dirs_to_scan {
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.extension().map(|x| x == "desktop").unwrap_or(false) {
                    if let Ok(content) = std::fs::read_to_string(&p) {
                        if content.contains("NoDisplay=true") {
                            continue;
                        }
                        let mut name = String::new();
                        let mut exec = String::new();
                        let mut icon = String::new();
                        for line in content.lines() {
                            if let Some(v) = line.strip_prefix("Name=") {
                                if name.is_empty() {
                                    name = v.trim().to_string();
                                }
                            } else if let Some(v) = line.strip_prefix("Exec=") {
                                exec = v.trim().split_whitespace().next().unwrap_or("").to_string();
                            } else if let Some(v) = line.strip_prefix("Icon=") {
                                icon = v.trim().to_string();
                            }
                        }
                        if !name.is_empty() {
                            out.push(SystemPackage {
                                name,
                                version: String::new(),
                                publisher: String::new(),
                                install_location: exec,
                                uninstall_string: String::new(),
                                display_icon: icon,
                                estimated_match: None,
                            });
                        }
                    }
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_uninstall_commands() {
        let (exe, args) = split_command_line(r#""C:\Program Files\Foo\uninstall.exe" /S /NCRC"#);
        assert_eq!(exe, r"C:\Program Files\Foo\uninstall.exe");
        assert_eq!(args, vec!["/S", "/NCRC"]);
        let (exe2, args2) = split_command_line("MsiExec.exe /X{ABC-123}");
        assert_eq!(exe2, "MsiExec.exe");
        assert_eq!(args2, vec!["/X{ABC-123}"]);
        assert_eq!(
            install_kind_of("App-x64.AppImage"),
            Some(InstallKind::AppImage)
        );
        assert_eq!(install_kind_of("a.zip"), Some(InstallKind::Portable));
    }

    #[test]
    fn picks_main_exe() {
        let files = vec![
            PathBuf::from("/tmp/app/uninstall.exe"),
            PathBuf::from("/tmp/app/crashpad_handler.exe"),
            PathBuf::from("/tmp/app/CoolPlayer.exe"),
            PathBuf::from("/tmp/app/readme.txt"),
        ];
        let picked = choose_main_executable(&files, "CoolPlayer").unwrap();
        assert!(picked.to_string_lossy().contains("CoolPlayer.exe"));
    }
}
