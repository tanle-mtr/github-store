use std::collections::BTreeSet;

use crate::models::{InstalledApp, Release, ReleaseAsset};
use crate::utils::asset_filter::AssetFilter;
use crate::utils::asset_variant::{extract_base_stem, family_globs, tag_stem, version_major};
use crate::utils::version_math::{is_exact_same_version, is_version_newer};
use crate::utils::{release_lines, version_math};

pub fn is_same_app(
    asset_name: &str,
    other_asset_name: &str,
    asset_tag: Option<&str>,
    other_tag: Option<&str>,
) -> bool {
    let stems = stems_of(asset_name, asset_tag);
    stems_of(other_asset_name, other_tag)
        .iter()
        .any(|s| stems.contains(s))
}

fn stems_of(asset_name: &str, release_tag: Option<&str>) -> BTreeSet<String> {
    let mut set = BTreeSet::new();
    let base = extract_base_stem(asset_name);
    if !base.is_empty() {
        set.insert(base);
    }
    if let Some(t) = tag_stem(asset_name, release_tag) {
        set.insert(t);
    }
    set
}

pub fn narrow_to_app<'a>(
    assets: &'a [ReleaseAsset],
    anchor_asset_name: Option<&str>,
    release_tag: Option<&str>,
    anchor_tag: Option<&str>,
) -> Vec<&'a ReleaseAsset> {
    let Some(anchor) = anchor_asset_name else {
        return assets.iter().collect();
    };
    let filtered: Vec<&ReleaseAsset> = assets
        .iter()
        .filter(|a| is_same_app(&a.name, anchor, release_tag, anchor_tag))
        .collect();
    if filtered.is_empty() {
        assets.iter().collect()
    } else {
        filtered
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VariantStatus {
    Installed,
    Update,
    OtherVersion,
}

fn installed_globs(app: &InstalledApp) -> BTreeSet<String> {
    if let Some(name) = &app.installed_asset_name {
        let globs = family_globs(
            name,
            app.installed_tag
                .as_deref()
                .or(Some(&app.installed_version)),
        );
        if !globs.is_empty() {
            return globs;
        }
    }
    BTreeSet::new()
}

pub fn variant_status(
    asset_name: &str,
    release_tag: Option<&str>,
    apps: &[InstalledApp],
) -> Option<VariantStatus> {
    let globs = family_globs(asset_name, release_tag);
    let app = apps.iter().find(|app| {
        if app.pending_install {
            return false;
        }
        if globs.is_empty() {
            app.installed_asset_name.as_deref() == Some(asset_name)
        } else {
            installed_globs(app).iter().any(|g| globs.contains(g))
        }
    })?;

    if is_exact_same_version(Some(&app.installed_version), release_tag) {
        Some(VariantStatus::Installed)
    } else if is_version_newer(release_tag, Some(&app.installed_version)) {
        Some(VariantStatus::Update)
    } else {
        Some(VariantStatus::OtherVersion)
    }
}

fn regex_package_major(pkg: &str) -> Option<i32> {
    for seg in pkg.split('.') {
        let lower = seg.to_lowercase();
        if let Some(rest) = lower.strip_prefix('v') {
            if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
                if let Ok(n) = rest.parse::<i32>() {
                    return Some(n);
                }
            }
        }
    }
    None
}

pub fn can_own(app: &InstalledApp, asset_name: &str) -> bool {
    let Some(package_major) = regex_package_major(&app.package_name) else {
        return true;
    };
    match version_major(asset_name) {
        Some(asset_major) => package_major == asset_major,
        None => true,
    }
}

fn version_line_major(app: &InstalledApp) -> Option<i32> {
    app.installed_asset_name
        .as_deref()
        .and_then(version_major)
        .or_else(|| version_major(&app.installed_version))
}

fn closest_version_line<'a>(
    apps: &[&'a InstalledApp],
    asset_name: &str,
) -> Option<&'a InstalledApp> {
    let first = *apps.first()?;
    if apps.len() == 1 {
        return Some(first);
    }
    let major = version_major(asset_name)?;
    apps.iter()
        .find(|a| version_line_major(a) == Some(major))
        .copied()
        .or(Some(first))
}

fn is_rename(from_asset_name: &str, to_asset_name: &str, release_history: &[Release]) -> bool {
    let newest_with_old = release_history.iter().position(|r| {
        r.assets
            .iter()
            .any(|a| is_same_app(&a.name, from_asset_name, None, None))
    });
    let Some(nwo) = newest_with_old else {
        return true;
    };
    let oldest_with_new = release_history.iter().rposition(|r| {
        r.assets
            .iter()
            .any(|a| is_same_app(&a.name, to_asset_name, None, None))
    });
    let Some(own) = oldest_with_new else {
        return true;
    };
    if own > nwo {
        return false;
    }
    release_lines::line_of(&release_history[own].tag_name)
        == release_lines::line_of(&release_history[nwo].tag_name)
}

pub fn owner_of<'a>(
    asset_name: &str,
    apps: &'a [InstalledApp],
    release_assets: &[ReleaseAsset],
    release_history: &[Release],
    release_tag: Option<&str>,
) -> Option<&'a InstalledApp> {
    if apps.is_empty() {
        return None;
    }
    let by_filter: Vec<&InstalledApp> = apps
        .iter()
        .filter(|app| {
            AssetFilter::parse(app.asset_filter_regex.as_deref())
                .map(|f| f.matches(asset_name))
                .unwrap_or(false)
        })
        .collect();
    if !by_filter.is_empty() {
        return closest_version_line(&by_filter, asset_name);
    }

    let candidates: Vec<&InstalledApp> =
        apps.iter().filter(|app| can_own(app, asset_name)).collect();
    let globs = family_globs(asset_name, release_tag);
    if !globs.is_empty() {
        let by_glob: Vec<&InstalledApp> = candidates
            .iter()
            .copied()
            .filter(|app| installed_globs(app).iter().any(|g| globs.contains(g)))
            .collect();
        if !by_glob.is_empty() {
            return closest_version_line(&by_glob, asset_name);
        }
    }

    let by_stem: Vec<&InstalledApp> = candidates
        .iter()
        .copied()
        .filter(|app| {
            app.installed_asset_name
                .as_deref()
                .map(|own| is_same_app(own, asset_name, app.installed_tag.as_deref(), release_tag))
                .unwrap_or(false)
        })
        .collect();
    if !by_stem.is_empty() {
        return closest_version_line(&by_stem, asset_name);
    }

    let missing: Vec<&InstalledApp> = apps
        .iter()
        .filter(|app| {
            can_own(app, asset_name)
                && app
                    .installed_asset_name
                    .as_deref()
                    .map(|own| {
                        release_assets.iter().all(|it| {
                            !is_same_app(&it.name, own, release_tag, app.installed_tag.as_deref())
                        })
                    })
                    .unwrap_or(true)
        })
        .collect();

    if missing.len() != 1 {
        return None;
    }
    let renamed = missing[0];
    let Some(renamed_from) = &renamed.installed_asset_name else {
        return if apps.len() == 1 { Some(renamed) } else { None };
    };
    if is_rename(renamed_from, asset_name, release_history) {
        Some(renamed)
    } else {
        None
    }
}

pub fn update_verdict_simple(installed: &str, candidate_tag: &str) -> bool {
    version_math::is_version_newer(Some(candidate_tag), Some(installed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{ForgeKind, InstallKind, Platform};

    fn app(name: &str, asset: &str) -> InstalledApp {
        InstalledApp {
            id: uuid::Uuid::new_v4().to_string(),
            repo_id: 1,
            host: "github.com".into(),
            forge: ForgeKind::GitHub,
            owner: "o".into(),
            repo: "r".into(),
            full_name: "o/r".into(),
            app_name: name.into(),
            package_name: name.into(),
            installed_version: "1.0.0".into(),
            installed_tag: Some("v1.0.0".into()),
            installed_asset_name: Some(asset.into()),
            installed_asset_id: None,
            installed_asset_digest: None,
            installed_asset_size: None,
            installed_published_at: None,
            asset_filter_regex: None,
            pinned_variant: None,
            preferred_tokens: None,
            preferred_glob: None,
            install_path: String::new(),
            executable_path: None,
            uninstall_command: None,
            install_kind: InstallKind::InstallerExe,
            installed_at: String::new(),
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
            auto_update: true,
            update_available: false,
            skipped_tag: None,
        }
    }

    #[test]
    fn ownership_by_stem_and_filter() {
        assert!(is_same_app(
            "App-1.0.0-win.exe",
            "App-2.0.0-win.exe",
            Some("v1.0.0"),
            Some("v2.0.0")
        ));
        assert!(!is_same_app(
            "Foo-1.0.0.exe",
            "Bar-1.0.0.exe",
            Some("v1.0.0"),
            Some("v1.0.0")
        ));
        let apps = vec![
            app("Foo", "Foo-1.0.0-win.exe"),
            app("Bar", "Bar-1.0.0-win.exe"),
        ];
        let owner = owner_of("Foo-2.0.0-win.exe", &apps, &[], &[], Some("v2.0.0")).unwrap();
        assert_eq!(owner.app_name, "Foo");
        assert_eq!(owner.install_kind, InstallKind::InstallerExe);
        let _ = Platform::Windows;
    }
}
