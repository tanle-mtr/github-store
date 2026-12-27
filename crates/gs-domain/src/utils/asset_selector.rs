use std::cmp::Ordering;
use std::sync::OnceLock;

use regex::Regex;

use crate::models::{Arch, Platform, ReleaseAsset};
use crate::utils::arch_matcher::{match_architecture, ArchMatch};

const ARCH_EXACT: i32 = 3;
const ARCH_UNIVERSAL: i32 = 2;
const ARCH_FALLBACK: i32 = 1;
const ARCH_INCOMPATIBLE: i32 = 0;

const FLAVOR_STABLE: i32 = 3;
const FLAVOR_PRERELEASE: i32 = 2;
const FLAVOR_UNSTABLE: i32 = 1;
const FLAVOR_DEBUG: i32 = 0;

const DEVICE_VARIANT_MOBILE: i32 = 2;
const DEVICE_VARIANT_DEFAULT: i32 = 1;
const DEVICE_VARIANT_LEANBACK: i32 = 0;

fn boundary(tokens: &[&str]) -> Regex {
    Regex::new(&format!(
        r"(^|[^a-z0-9])({})([^a-z0-9]|$)",
        tokens.join("|")
    ))
    .unwrap()
}

fn debug_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| boundary(&["debug"]))
}
fn unstable_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| boundary(&["nightly", "canary", "snapshot"]))
}
fn prerelease_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"(^|[^a-z0-9])(alpha|beta|rc|preview|pre)[-_.]?\d*([^a-z0-9]|$)").unwrap()
    })
}
fn mobile_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| boundary(&["mobile"]))
}
fn leanback_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| boundary(&["leanback"]))
}

pub fn arch_rank(asset_name: &str, device_arch: Arch) -> i32 {
    match match_architecture(asset_name) {
        ArchMatch::Universal => ARCH_UNIVERSAL,
        ArchMatch::Foreign => ARCH_INCOMPATIBLE,
        ArchMatch::Known(a) => {
            if a == device_arch {
                ARCH_EXACT
            } else if (device_arch == Arch::Aarch64 && a == Arch::Arm)
                || (device_arch == Arch::X86_64 && a == Arch::X86)
            {
                ARCH_FALLBACK
            } else {
                ARCH_INCOMPATIBLE
            }
        }
    }
}

pub fn flavor_rank(asset_name: &str) -> i32 {
    let name = asset_name.to_lowercase();
    if debug_re().is_match(&name) {
        FLAVOR_DEBUG
    } else if unstable_re().is_match(&name) {
        FLAVOR_UNSTABLE
    } else if prerelease_re().is_match(&name) {
        FLAVOR_PRERELEASE
    } else {
        FLAVOR_STABLE
    }
}

pub fn device_variant_rank(asset_name: &str) -> i32 {
    let name = asset_name.to_lowercase();
    if !name.ends_with(".apk") {
        return DEVICE_VARIANT_DEFAULT;
    }
    if mobile_re().is_match(&name) {
        DEVICE_VARIANT_MOBILE
    } else if leanback_re().is_match(&name) {
        DEVICE_VARIANT_LEANBACK
    } else {
        DEVICE_VARIANT_DEFAULT
    }
}

pub fn extension_rank(asset_name: &str, extension_priority: &[String]) -> i32 {
    if extension_priority.is_empty() {
        return 0;
    }
    let name = asset_name.to_lowercase();
    match extension_priority
        .iter()
        .position(|ext| name.ends_with(&ext.to_lowercase()))
    {
        Some(idx) => (extension_priority.len() - idx) as i32,
        None => -1,
    }
}

/// Comparator matching upstream `AssetSelector.comparator`: higher rank sorts first.
pub fn compare_assets(
    a: &ReleaseAsset,
    b: &ReleaseAsset,
    device_arch: Arch,
    ext_priority: &[String],
) -> Ordering {
    extension_rank(&b.name, ext_priority)
        .cmp(&extension_rank(&a.name, ext_priority))
        .then_with(|| flavor_rank(&b.name).cmp(&flavor_rank(&a.name)))
        .then_with(|| arch_rank(&b.name, device_arch).cmp(&arch_rank(&a.name, device_arch)))
        .then_with(|| device_variant_rank(&b.name).cmp(&device_variant_rank(&a.name)))
        .then_with(|| b.size.cmp(&a.size))
        .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
}

pub fn sorted_best<'a>(
    assets: &'a [ReleaseAsset],
    device_arch: Arch,
    ext_priority: &[String],
) -> Vec<&'a ReleaseAsset> {
    let mut v: Vec<&ReleaseAsset> = assets.iter().collect();
    v.sort_by(|a, b| compare_assets(a, b, device_arch, ext_priority));
    v
}

pub fn choose<'a>(
    assets: &'a [ReleaseAsset],
    device_arch: Arch,
    ext_priority: &[String],
) -> Option<&'a ReleaseAsset> {
    sorted_best(assets, device_arch, ext_priority)
        .into_iter()
        .next()
}

pub fn choose_for_platform<'a>(
    assets: &'a [ReleaseAsset],
    platform: Platform,
    device_arch: Arch,
) -> Option<&'a ReleaseAsset> {
    let ext: Vec<String> = platform
        .default_extension_priority()
        .into_iter()
        .map(|s| s.to_string())
        .collect();
    choose(assets, device_arch, &ext)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(name: &str, size: u64) -> ReleaseAsset {
        ReleaseAsset {
            id: 1,
            name: name.to_string(),
            label: None,
            size,
            download_count: 0,
            browser_download_url: String::new(),
            content_type: String::new(),
            digest: None,
            created_at: None,
            updated_at: None,
        }
    }

    #[test]
    fn prefers_msi_then_exe_stable_exact_arch() {
        let assets = vec![
            asset("App-1.2.3-arm64.exe", 100),
            asset("App-1.2.3-x64.exe", 100),
            asset("App-1.2.3-x64-debug.exe", 100),
            asset("App-1.2.3-x64.msi", 100),
        ];
        let picked = choose_for_platform(&assets, Platform::Windows, Arch::X86_64).unwrap();
        assert_eq!(picked.name, "App-1.2.3-x64.msi");
        let exes: Vec<&str> = sorted_best(&assets, Arch::X86_64, &[".exe".into()])
            .iter()
            .map(|a| a.name.as_str())
            .collect();
        assert_eq!(exes[0], "App-1.2.3-x64.exe");
    }

    #[test]
    fn prefers_exact_arm64_over_universal() {
        let assets = vec![
            asset("app-universal.apk", 200),
            asset("app-arm64-v8a.apk", 100),
        ];
        let picked = choose_for_platform(&assets, Platform::Android, Arch::Aarch64).unwrap();
        assert_eq!(picked.name, "app-arm64-v8a.apk");
    }
}
