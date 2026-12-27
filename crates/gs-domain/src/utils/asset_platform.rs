use std::sync::OnceLock;

use regex::Regex;

use crate::models::Platform;

fn alpine_apk_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(^|[^a-z0-9])(linux|amd64|386|armhf|armel|armv7l|armv6l|arm32|riscv64|riscv|s390x|ppc64le|ppc64|powerpc|mips64|mips|loong64|loongarch|sparc64|sparc)([^a-z0-9]|$)",
        )
        .unwrap()
    })
}

pub fn is_android_apk(asset_name: &str) -> bool {
    let lower = asset_name.to_lowercase();
    if !lower.ends_with(".apk") {
        return false;
    }
    !alpine_apk_regex().is_match(&lower)
}

pub fn asset_platform_of(asset_name: &str) -> Option<Platform> {
    let lower = asset_name.to_lowercase();
    if lower.ends_with(".apk") {
        return Some(if is_android_apk(asset_name) {
            Platform::Android
        } else {
            Platform::Linux
        });
    }
    if lower.ends_with(".ipa") {
        return Some(Platform::Ios);
    }
    if lower.ends_with(".exe")
        || lower.ends_with(".msi")
        || lower.ends_with(".msix")
        || lower.ends_with(".appx")
    {
        return Some(Platform::Windows);
    }
    if lower.ends_with(".dmg") || lower.ends_with(".pkg") {
        return Some(Platform::Macos);
    }
    if lower.ends_with(".deb")
        || lower.ends_with(".rpm")
        || lower.ends_with(".appimage")
        || lower.ends_with(".pkg.tar.zst")
        || lower.ends_with(".snap")
        || lower.ends_with(".flatpakref")
        || lower.ends_with(".flatpak")
    {
        return Some(Platform::Linux);
    }
    None
}

const ARCHIVE_EXTENSIONS: &[&str] = &[
    ".zip", ".zipx", ".7z", ".rar", ".tar", ".tgz", ".txz", ".tbz", ".tbz2", ".tzst", ".gz", ".xz",
    ".bz2", ".zst", ".tar.gz", ".tar.xz", ".tar.bz2", ".tar.zst",
];

pub fn is_archive_asset(asset_name: &str) -> bool {
    let lower = asset_name.to_lowercase();
    if asset_platform_of(asset_name).is_some() {
        return false;
    }
    ARCHIVE_EXTENSIONS.iter().any(|ext| lower.ends_with(ext))
}

pub fn is_checksum_or_signature_asset(asset_name: &str) -> bool {
    let lower = asset_name.to_lowercase();
    const SUFFIXES: &[&str] = &[
        ".sha256",
        ".sha512",
        ".sha1",
        ".md5",
        ".sha256sum",
        ".sha256sums",
        ".sha512sum",
        ".sha512sums",
        ".sig",
        ".asc",
        ".sigstore.json",
        ".sbom",
        ".spdx.json",
        ".spdx",
        ".cyclonedx.json",
        ".blockmap",
        ".yml.sig",
        ".pem",
        ".pub",
        ".minisig",
        ".signtool",
        ".p7s",
    ];
    if SUFFIXES.iter().any(|s| lower.ends_with(s)) {
        return true;
    }
    let base = lower.rsplit('/').next().unwrap_or(&lower);
    matches!(
        base,
        "checksums.txt"
            | "checksums.sha256"
            | "sha256sums.txt"
            | "sha256sum.txt"
            | "sha256.txt"
            | "hashes.txt"
            | "digests.txt"
            | "manifest.json"
    )
}

pub fn is_installable_for_platform(
    asset_name: &str,
    platform: Platform,
    show_archives: bool,
) -> bool {
    if is_checksum_or_signature_asset(asset_name) {
        return false;
    }
    match asset_platform_of(asset_name) {
        Some(p) => p == platform || (platform == Platform::Android && p == Platform::Android),
        None => {
            // Archives like `foo-windows-x64.zip` are allowed on their OS (and on desktop generally).
            if is_archive_asset(asset_name) {
                if platform == Platform::Android {
                    return false;
                }
                if !show_archives {
                    return false;
                }
                let lower = asset_name.to_lowercase();
                let os_mention = match platform {
                    Platform::Windows => lower.contains("win"),
                    Platform::Macos => {
                        lower.contains("mac") || lower.contains("osx") || lower.contains("darwin")
                    }
                    Platform::Linux => {
                        lower.contains("linux")
                            || lower.contains("ubuntu")
                            || lower.contains("debian")
                    }
                    Platform::Android => false,
                    Platform::Ios | Platform::All => true,
                };
                let other_mention = match platform {
                    Platform::Windows => {
                        lower.contains("darwin")
                            || lower.contains("macos")
                            || lower.contains("linux")
                    }
                    Platform::Macos => lower.contains("win") || lower.contains("linux"),
                    Platform::Linux => {
                        lower.contains("win") || lower.contains("macos") || lower.contains("darwin")
                    }
                    _ => false,
                };
                return !other_mention || os_mention;
            }
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn platform_detection() {
        assert_eq!(asset_platform_of("app-x86_64.apk"), Some(Platform::Android));
        assert_eq!(
            asset_platform_of("foo-linux-amd64.apk"),
            Some(Platform::Linux)
        );
        assert_eq!(asset_platform_of("AppSetup.exe"), Some(Platform::Windows));
        assert_eq!(asset_platform_of("App.dmg"), Some(Platform::Macos));
        assert_eq!(
            asset_platform_of("foo-x86_64.AppImage"),
            Some(Platform::Linux)
        );
        assert_eq!(asset_platform_of("foo-arm64.deb"), Some(Platform::Linux));
        assert_eq!(asset_platform_of("foo.zip"), None);
        assert!(is_archive_asset("foo.zip"));
        assert!(!is_archive_asset("foo.exe"));
    }

    #[test]
    fn checksums_are_skipped() {
        assert!(is_checksum_or_signature_asset("app.exe.sha256"));
        assert!(is_checksum_or_signature_asset("checksums.txt"));
        assert!(!is_checksum_or_signature_asset("app.msi"));
    }
}
