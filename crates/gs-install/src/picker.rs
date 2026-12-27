use std::path::PathBuf;
#[cfg(not(target_os = "android"))]
use std::process::Command;

use gs_domain::{DomainError, DomainResult};

/// Cross-platform native folder picker via OS built-in dialogs (zero GTK/COM build deps).
pub async fn pick_folder(start_dir: Option<&str>) -> DomainResult<Option<String>> {
    let start = start_dir.map(|s| s.to_string()).unwrap_or_default();
    tokio::task::spawn_blocking(move || pick_folder_blocking(&start))
        .await
        .map_err(|e| DomainError::InstallFailed(e.to_string()))?
}

fn pick_folder_blocking(start: &str) -> DomainResult<Option<String>> {
    #[cfg(target_os = "windows")]
    {
        let start_escaped = start.replace('\'', "''");
        let script = format!(
            "Add-Type -AssemblyName System.Windows.Forms | Out-Null; $d = New-Object System.Windows.Forms.FolderBrowserDialog; $d.Description = 'Select download folder'; if ('{start_escaped}' -ne '') {{ $d.SelectedPath = '{start_escaped}' }}; if ($d.ShowDialog() -eq 'OK') {{ Write-Output $d.SelectedPath }}"
        );
        let out = Command::new("powershell")
            .args([
                "-NoProfile",
                "-STA",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                &script,
            ])
            .output()
            .map_err(|e| DomainError::InstallFailed(e.to_string()))?;
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            return Ok(if s.is_empty() { None } else { Some(s) });
        }
        return Ok(None);
    }

    #[cfg(target_os = "macos")]
    {
        let script = format!(
            "POSIX path of (choose folder with prompt \"Select download folder\"{})",
            if start.is_empty() {
                String::new()
            } else {
                format!(
                    " default location POSIX file \"{}\"",
                    start.replace('"', "\\\"")
                )
            }
        );
        let out = Command::new("osascript")
            .args(["-e", &script])
            .output()
            .map_err(|e| DomainError::InstallFailed(e.to_string()))?;
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout)
                .trim()
                .trim_end_matches('/')
                .to_string();
            return Ok(if s.is_empty() { None } else { Some(s) });
        }
        return Ok(None);
    }

    #[cfg(all(
        not(target_os = "windows"),
        not(target_os = "macos"),
        not(target_os = "android")
    ))]
    {
        for (prog, args) in [
            (
                "zenity",
                vec!["--file-selection", "--directory", "--title=Select folder"],
            ),
            ("kdialog", vec!["--getexistingdirectory"]),
        ] {
            let mut cmd = Command::new(prog);
            cmd.args(&args);
            if prog == "kdialog" && !start.is_empty() {
                cmd.arg(start);
            }
            if let Ok(out) = cmd.output() {
                if out.status.success() {
                    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    return Ok(if s.is_empty() { None } else { Some(s) });
                }
            }
        }
        Ok(None)
    }

    #[cfg(target_os = "android")]
    {
        let _ = start;
        Ok(None)
    }
}

pub fn open_folder_in_explorer(path: &PathBuf) -> DomainResult<()> {
    open::that(path).map_err(|e| DomainError::InstallFailed(format!("open folder: {e}")))
}
