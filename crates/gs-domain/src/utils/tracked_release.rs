use std::collections::BTreeSet;

use crate::models::{Arch, InstalledApp, Platform, Release, ReleaseAsset};
use crate::utils::asset_filter::AssetFilter;
use crate::utils::{arch_matcher, asset_ownership, asset_platform, asset_selector, asset_variant};

#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedRelease {
    pub release_id: i64,
    pub tag_name: String,
    pub published_at: String,
    pub prerelease: bool,
    pub primary_asset: ReleaseAsset,
    pub variant_was_lost: bool,
}

pub struct ResolveParams<'a> {
    pub platform: Platform,
    pub arch: Arch,
    pub show_archives: bool,
    pub include_prereleases: bool,
    pub fallback_to_older_releases: bool,
    pub filter: Option<&'a AssetFilter>,
    pub preferred_variant: Option<&'a str>,
    pub preferred_tokens: BTreeSet<String>,
    pub preferred_glob: Option<&'a str>,
    pub picked_index: Option<usize>,
    pub picked_sibling_count: Option<usize>,
    pub tracked_package_name: &'a str,
    pub installed_asset_name: Option<&'a str>,
    pub repo_apps: &'a [InstalledApp],
}

/// Port of upstream `TrackedReleaseResolver.resolve` generalized for desktop & Android platforms.
pub fn resolve(releases: &[Release], params: &ResolveParams<'_>) -> Option<ResolvedRelease> {
    if releases.is_empty() {
        return None;
    }
    let self_app = params
        .repo_apps
        .iter()
        .find(|a| a.package_name == params.tracked_package_name);
    let has_any_pin = params.preferred_variant.is_some()
        || !params.preferred_tokens.is_empty()
        || params
            .preferred_glob
            .map(str::trim)
            .map(|s| !s.is_empty())
            .unwrap_or(false);

    let candidates: &[Release] = if params.filter.is_some() && !params.fallback_to_older_releases {
        &releases[..releases.len().min(1)]
    } else {
        releases
    };

    for release in candidates {
        if release.draft || (!params.include_prereleases && release.prerelease && !has_any_pin) {
            continue;
        }
        let installable_for_platform: Vec<ReleaseAsset> = release
            .assets
            .iter()
            .filter(|a| {
                asset_platform::is_installable_for_platform(
                    &a.name,
                    params.platform,
                    params.show_archives,
                )
            })
            .cloned()
            .collect();

        let belongs_elsewhere = |asset: &ReleaseAsset| -> bool {
            let Some(self_app) = self_app else {
                return false;
            };
            if !asset_ownership::can_own(self_app, &asset.name) {
                return true;
            }
            match asset_ownership::owner_of(
                &asset.name,
                params.repo_apps,
                &installable_for_platform,
                releases,
                Some(&release.tag_name),
            ) {
                None => self_app.installed_asset_name.is_some(),
                Some(owner) => owner.package_name != params.tracked_package_name,
            }
        };

        let installable_for_app: Vec<ReleaseAsset> = installable_for_platform
            .iter()
            .filter(|a| params.filter.map(|f| f.matches(&a.name)).unwrap_or(true))
            .filter(|a| !belongs_elsewhere(a))
            .cloned()
            .collect();

        if installable_for_app.is_empty() {
            continue;
        }

        let same_app: Vec<ReleaseAsset> = asset_ownership::narrow_to_app(
            &installable_for_app,
            params.installed_asset_name,
            Some(&release.tag_name),
            self_app.map(|s| s.installed_version.as_str()),
        )
        .into_iter()
        .cloned()
        .collect();

        let fingerprint_match = asset_variant::resolve_preferred_asset(
            &same_app,
            params.preferred_variant,
            Some(&params.preferred_tokens),
            params.preferred_glob,
            Some(&release.tag_name),
        )
        .cloned();

        let position_match = if fingerprint_match.is_none()
            && has_any_pin
            && same_app.len() == installable_for_app.len()
        {
            match (params.picked_index, params.picked_sibling_count) {
                (Some(idx), Some(count)) if count > 0 && installable_for_app.len() == count => {
                    installable_for_app.get(idx).cloned()
                }
                _ => None,
            }
        } else {
            None
        };

        let filtered_flavor: Vec<ReleaseAsset> = asset_variant::filter_by_package_flavor(
            &installable_for_app,
            params.tracked_package_name,
        )
        .into_iter()
        .cloned()
        .collect();
        let auto_pool: Vec<ReleaseAsset> = asset_ownership::narrow_to_app(
            &filtered_flavor,
            params.installed_asset_name,
            Some(&release.tag_name),
            self_app.map(|s| s.installed_version.as_str()),
        )
        .into_iter()
        .cloned()
        .collect();

        // Prefer arch-compatible assets when choosing automatically (avoid picking arm64 on x86_64).
        let compat: Vec<ReleaseAsset> = {
            let filtered: Vec<ReleaseAsset> = auto_pool
                .iter()
                .filter(|a| arch_matcher::is_compatible(&a.name, params.arch))
                .cloned()
                .collect();
            if filtered.is_empty() {
                auto_pool.clone()
            } else {
                filtered
            }
        };
        let auto_pick: Vec<ReleaseAsset> = {
            let primary_ref =
                asset_selector::choose_for_platform(&compat, params.platform, params.arch);
            primary_ref.cloned().into_iter().collect()
        };

        let variant_was_lost =
            has_any_pin && fingerprint_match.is_none() && position_match.is_none();
        let primary = fingerprint_match
            .or(position_match)
            .or_else(|| auto_pick.into_iter().next());

        if let Some(asset) = primary {
            return Some(ResolvedRelease {
                release_id: release.id,
                tag_name: release.tag_name.clone(),
                published_at: release.published_at.clone(),
                prerelease: release.prerelease,
                primary_asset: asset,
                variant_was_lost,
            });
        }
    }
    None
}
