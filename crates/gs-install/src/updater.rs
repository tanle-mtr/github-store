use gs_domain::utils::{
    asset_filter::AssetFilter, asset_selector, asset_variant, tracked_release, update_verdict,
    version_math,
};
use gs_domain::{Arch, InstallKind, InstalledApp, Platform, Release, Tweaks};

use gs_domain::utils::tracked_release::ResolveParams;

pub fn platform_for_app(app: &InstalledApp) -> Platform {
    match app.install_kind {
        InstallKind::Apk => Platform::Android,
        InstallKind::Dmg | InstallKind::Pkg | InstallKind::MacApp => Platform::Macos,
        InstallKind::AppImage | InstallKind::Deb | InstallKind::Rpm => Platform::Linux,
        _ => Platform::current(),
    }
}

/// Port of upstream update-check pipeline (`TrackedReleaseResolver` + `UpdateVerdict`).
/// Stores the matched asset metadata on the `InstalledApp` so "update now" downloads the exact
/// asset the check just described (upstream `AppsViewModel.resolveUpdateTarget`).
pub fn compute_update(
    app: &InstalledApp,
    releases: &[Release],
    tweaks: &Tweaks,
    repo_apps: &[InstalledApp],
) -> InstalledApp {
    let mut updated = app.clone();
    let platform = platform_for_app(app);
    let arch = Arch::current();
    let filter = AssetFilter::parse(app.asset_filter_regex.as_deref());
    let tokens = asset_variant::deserialize_tokens(app.preferred_tokens.as_deref());
    let preferred_variant = app.pinned_variant.clone().or_else(|| {
        app.installed_asset_name
            .as_deref()
            .and_then(|n| asset_variant::extract_variant(n, app.installed_version.as_str().into()))
    });

    let params = ResolveParams {
        platform,
        arch,
        show_archives: tweaks.show_archives,
        include_prereleases: version_math::is_pre_release_tag(Some(&app.installed_version)),
        fallback_to_older_releases: true,
        filter: filter.as_ref(),
        preferred_variant: preferred_variant.as_deref(),
        preferred_tokens: tokens,
        preferred_glob: app.preferred_glob.as_deref(),
        picked_index: None,
        picked_sibling_count: None,
        tracked_package_name: &app.package_name,
        installed_asset_name: app.installed_asset_name.as_deref(),
        repo_apps,
    };

    let Some(resolved) = tracked_release::resolve(releases, &params) else {
        updated.update_available = false;
        return updated;
    };

    let matched_asset = &resolved.primary_asset;
    let tag = resolved.tag_name.clone();
    let prev_latest_tag = app.latest_tag.clone();
    let prev_published = app.latest_published_at.clone();
    let prev_was_update = app.update_available;
    let prev_rel_id = app.latest_release_id;
    let prev_asset_id = app.latest_asset_id;
    let prev_digest = app.latest_asset_digest.clone();
    let prev_size = app.latest_asset_size;

    let installed_tag = app
        .installed_tag
        .clone()
        .or_else(|| Some(app.installed_version.clone()));
    let verdict = update_verdict::decide(
        &update_verdict::InstalledInfo {
            tag: installed_tag.clone(),
            version_name: Some(app.installed_version.clone()),
        },
        &update_verdict::StoredInfo {
            latest_tag: prev_latest_tag.clone(),
            published_at: prev_published,
            was_update_available: prev_was_update,
            latest_release_id: prev_rel_id,
            latest_asset_id: prev_asset_id,
            latest_asset_digest: prev_digest,
            latest_asset_size: prev_size,
        },
        &update_verdict::MatchedInfo {
            tag: tag.clone(),
            published_at: Some(resolved.published_at.clone()),
            is_prerelease: resolved.prerelease,
            release_id: Some(resolved.release_id),
            asset_id: Some(matched_asset.id),
            asset_digest: matched_asset.expected_sha256(),
            asset_size: Some(matched_asset.size),
        },
        app.skipped_tag.as_deref(),
        Some(&update_verdict::BoundInfo {
            asset_id: app.installed_asset_id,
            asset_digest: app.installed_asset_digest.clone(),
            release_published_at: app.installed_published_at.clone(),
        }),
        None,
    );

    // Also consider strict numeric version increase (covers stable SemVer straightforwardly).
    let numeric_newer = version_math::is_version_newer(Some(&tag), Some(&app.installed_version));
    let skipped = app
        .skipped_tag
        .as_deref()
        .map(|s| version_math::is_exact_same_version(Some(s), Some(&tag)))
        .unwrap_or(false);

    updated.latest_tag = Some(tag.clone());
    updated.latest_version = Some(
        asset_variant::tag_version(Some(&tag))
            .unwrap_or_else(|| version_math::normalize_version(Some(&tag))),
    );
    updated.latest_published_at = Some(resolved.published_at.clone());
    updated.latest_release_id = Some(resolved.release_id);
    updated.latest_asset_id = Some(matched_asset.id);
    updated.latest_asset_name = Some(matched_asset.name.clone());
    updated.latest_asset_url = Some(matched_asset.browser_download_url.clone());
    updated.latest_asset_digest = matched_asset.expected_sha256();
    updated.latest_asset_size = Some(matched_asset.size);
    updated.update_available = (verdict.is_update_available || numeric_newer) && !skipped;
    updated
}

pub struct UpdateDownloadTarget {
    pub asset_url: String,
    pub asset_name: String,
    pub asset_size: u64,
    pub asset_id: i64,
    pub sha256: Option<String>,
    pub release_tag: String,
}

/// Mirrors upstream `resolveUpdateTarget`: uses the asset stored by the last update check first.
pub fn stored_update_target(app: &InstalledApp) -> Option<UpdateDownloadTarget> {
    let url = app.latest_asset_url.as_ref()?;
    Some(UpdateDownloadTarget {
        asset_url: url.clone(),
        asset_name: app
            .latest_asset_name
            .clone()
            .unwrap_or_else(|| "download.bin".into()),
        asset_size: app.latest_asset_size.unwrap_or(0),
        asset_id: app.latest_asset_id.unwrap_or(0),
        sha256: app.latest_asset_digest.clone(),
        release_tag: app.latest_tag.clone().unwrap_or_default(),
    })
}

/// Picks the single best recommended asset for Details page (for a given platform/arch).
pub fn recommended_asset(
    assets: &[gs_domain::ReleaseAsset],
    platform: Platform,
    arch: Arch,
) -> Option<gs_domain::ReleaseAsset> {
    let filtered: Vec<gs_domain::ReleaseAsset> = assets
        .iter()
        .filter(|a| {
            gs_domain::utils::asset_platform::is_installable_for_platform(&a.name, platform, true)
        })
        .cloned()
        .collect();
    if filtered.is_empty() {
        return None;
    }
    asset_selector::choose_for_platform(&filtered, platform, arch).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gs_domain::ReleaseAsset;

    fn mk_asset(name: &str) -> ReleaseAsset {
        ReleaseAsset {
            id: 5,
            name: name.into(),
            label: None,
            size: 1024,
            download_count: 0,
            browser_download_url: format!("https://github.com/o/r/releases/download/v2.0.0/{name}"),
            content_type: String::new(),
            digest: None,
            created_at: None,
            updated_at: None,
        }
    }

    #[test]
    fn recommends_installer_over_checksums() {
        let assets = vec![
            mk_asset("app-2.0.0-x86_64.exe.sha256"),
            mk_asset("app-2.0.0-arm64.exe"),
            mk_asset("app-2.0.0-x86_64.msi"),
            mk_asset("app-2.0.0-x86_64.exe"),
        ];
        let rec = recommended_asset(&assets, Platform::Windows, Arch::X86_64).unwrap();
        assert_eq!(rec.name, "app-2.0.0-x86_64.msi");
    }
}
