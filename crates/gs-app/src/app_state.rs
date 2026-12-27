use std::collections::{HashMap, HashSet};

use gs_domain::utils::{asset_filter::AssetFilter, release_lines, tracked_release, version_math};
use gs_domain::{
    ForgeKind, InstallKind, InstalledApp, Platform, Release, ReleaseAsset, RepoSummary, Review,
    Tweaks, UserProfile,
};

use crate::images::AvatarCache;
use crate::markdown::RawMdBlock;
use crate::models_map::{
    asset_row, installed_to_row, mirror_row, rc_model, release_row, repo_key, repo_key_of,
    repos_to_rows, review_to_row, str_model,
};
use crate::AppWindow;

pub struct AppState {
    pub tweaks: Tweaks,
    pub user_profile: Option<UserProfile>,
    pub user_login: Option<String>,

    pub fav_keys: HashSet<String>,
    pub hidden_keys: HashSet<String>,
    pub installed_keys: HashSet<String>,
    pub update_keys: HashSet<String>,
    pub repos_by_key: HashMap<String, RepoSummary>,

    pub home_trending: Vec<RepoSummary>,
    pub home_new: Vec<RepoSummary>,
    pub home_popular: Vec<RepoSummary>,
    pub home_topic: Vec<RepoSummary>,
    pub home_topic_key: String,
    pub home_feed_cursor: u32,
    pub home_req_seq: u64,
    pub last_home_platform: String,
    pub home_ann_hidden: bool,
    pub self_update_tag: String,
    pub self_update_asset_name: String,
    pub self_update_asset_url: String,
    pub self_update_asset_size: u64,
    pub self_update_file: Option<String>,
    pub self_update_busy: bool,

    pub search_results: Vec<RepoSummary>,
    pub search_page: u32,
    pub search_last_query: String,
    pub search_source_host: Option<String>,

    pub starred_items: Vec<RepoSummary>,
    pub starred_page: u32,

    pub installed: Vec<InstalledApp>,
    pub system_packages: Vec<SystemPackageOwned>,
    pub system_filtered: Vec<SystemPackageOwned>,
    pub system_repo_map: HashMap<String, String>,

    pub fav_items: Vec<RepoSummary>,
    pub recent_items: Vec<RepoSummary>,
    pub hidden_items: Vec<RepoSummary>,
    pub collections: Vec<(String, String)>,
    pub collection_items: Vec<RepoSummary>,
    pub active_collection: String,

    pub dev_repos: Vec<RepoSummary>,
    pub dev_login_current: String,
    pub dev_host_current: String,

    // Details
    pub detail_repo: Option<RepoSummary>,
    pub releases_raw: Vec<Release>,
    pub expanded_releases: HashSet<i64>,
    pub rec_release_tag: Option<String>,
    pub rec_asset: Option<ReleaseAsset>,
    pub asset_map: HashMap<String, (ReleaseAsset, String)>,
    pub selected_line: String,
    pub stable_only: bool,
    pub show_changelog: bool,
    pub asset_filter: String,
    pub license_text: String,
    pub readme_blocks: Vec<RawMdBlock>,
    pub changelog_blocks: Vec<RawMdBlock>,
    pub detail_session: u64,
    pub readme_trans_text: Vec<Option<String>>,
    pub changelog_trans_text: Vec<Option<String>>,
    pub readme_show_translated: bool,
    pub translate_busy: bool,
    pub translate_status: String,

    // Reviews
    pub reviews_raw: Vec<Review>,
    pub reviews_page: u32,
    pub reviews_has_more: bool,
    pub review_sort: String,
    pub review_rating_filter: Option<u32>,
    pub review_unavailable: bool,
    pub my_review_state: Option<gs_domain::MyReviewState>,
    pub review_fresh_nonce: Option<(String, std::time::Instant)>,
    pub report_review_id: String,

    // Download snapshot
    pub last_downloads: Vec<gs_domain::DownloadTaskInfo>,

    // Confirm dialog pending action
    pub pending_confirm: Option<(String, String)>,
}

#[derive(Clone)]
pub struct SystemPackageOwned {
    pub pkg: gs_domain::SystemPackage,
    pub imported: bool,
    pub matched_repo: String,
}

impl AppState {
    pub fn new(tweaks: Tweaks) -> Self {
        Self {
            tweaks,
            user_profile: None,
            user_login: None,
            fav_keys: HashSet::new(),
            hidden_keys: HashSet::new(),
            installed_keys: HashSet::new(),
            update_keys: HashSet::new(),
            repos_by_key: HashMap::new(),
            home_trending: Vec::new(),
            home_new: Vec::new(),
            home_popular: Vec::new(),
            home_topic: Vec::new(),
            home_topic_key: String::new(),
            home_feed_cursor: 1,
            home_req_seq: 0,
            last_home_platform: String::new(),
            home_ann_hidden: false,
            self_update_tag: String::new(),
            self_update_asset_name: String::new(),
            self_update_asset_url: String::new(),
            self_update_asset_size: 0,
            self_update_file: None,
            self_update_busy: false,
            search_results: Vec::new(),
            search_page: 1,
            search_last_query: String::new(),
            search_source_host: None,
            starred_items: Vec::new(),
            starred_page: 1,
            installed: Vec::new(),
            system_packages: Vec::new(),
            system_filtered: Vec::new(),
            system_repo_map: HashMap::new(),
            fav_items: Vec::new(),
            recent_items: Vec::new(),
            hidden_items: Vec::new(),
            collections: Vec::new(),
            collection_items: Vec::new(),
            active_collection: String::new(),
            dev_repos: Vec::new(),
            dev_login_current: String::new(),
            dev_host_current: "github.com".into(),
            detail_repo: None,
            releases_raw: Vec::new(),
            expanded_releases: HashSet::new(),
            rec_release_tag: None,
            rec_asset: None,
            asset_map: HashMap::new(),
            selected_line: String::new(),
            stable_only: false,
            show_changelog: false,
            asset_filter: String::new(),
            license_text: String::new(),
            readme_blocks: Vec::new(),
            changelog_blocks: Vec::new(),
            detail_session: 0,
            readme_trans_text: Vec::new(),
            changelog_trans_text: Vec::new(),
            readme_show_translated: true,
            translate_busy: false,
            translate_status: String::new(),
            reviews_raw: Vec::new(),
            reviews_page: 1,
            reviews_has_more: false,
            review_sort: "top".into(),
            review_rating_filter: None,
            review_unavailable: false,
            my_review_state: None,
            review_fresh_nonce: None,
            report_review_id: String::new(),
            last_downloads: Vec::new(),
            pending_confirm: None,
        }
    }

    fn apply_trans(orig: &[RawMdBlock], trans: &[Option<String>], show: bool) -> Vec<RawMdBlock> {
        orig.iter()
            .enumerate()
            .map(|(i, b)| {
                let mut nb = b.clone();
                if show {
                    if let Some(Some(t)) = trans.get(i) {
                        if !t.is_empty() {
                            nb.text = t.clone();
                        }
                    }
                }
                nb
            })
            .collect()
    }

    pub fn displayed_readme_blocks(&self) -> Vec<RawMdBlock> {
        Self::apply_trans(
            &self.readme_blocks,
            &self.readme_trans_text,
            self.readme_show_translated,
        )
    }

    pub fn displayed_changelog_blocks(&self) -> Vec<RawMdBlock> {
        Self::apply_trans(
            &self.changelog_blocks,
            &self.changelog_trans_text,
            self.readme_show_translated,
        )
    }

    pub fn is_zh(&self) -> bool {
        self.tweaks.language == gs_domain::Language::ZhCn
    }

    pub fn register_repos(&mut self, repos: &[RepoSummary]) {
        for r in repos {
            self.repos_by_key.insert(repo_key_of(r), r.clone());
        }
    }

    pub fn find_repo(&self, key: &str) -> Option<RepoSummary> {
        self.repos_by_key.get(key).cloned()
    }

    pub fn refresh_installed_flags(&mut self) {
        self.installed_keys = self
            .installed
            .iter()
            .filter(|a| !a.install_path.is_empty() || a.install_kind == InstallKind::InstallerExe)
            .map(|a| repo_key(&a.host, &a.owner, &a.repo))
            .collect();
        self.update_keys = self
            .installed
            .iter()
            .filter(|a| a.update_available)
            .map(|a| repo_key(&a.host, &a.owner, &a.repo))
            .collect();
    }

    pub fn push_all_repo_models(&self, ui: &AppWindow, avatars: &AvatarCache) {
        let build = |list: &[RepoSummary]| {
            rc_model(repos_to_rows(
                list,
                avatars,
                &self.fav_keys,
                &self.installed_keys,
                &self.update_keys,
            ))
        };
        ui.set_home_trending(build(&self.home_trending));
        ui.set_home_new_releases(build(&self.home_new));
        ui.set_home_popular(build(&self.home_popular));
        ui.set_home_topic_repos(build(&self.home_topic));
        ui.set_search_results(build(&self.search_results));
        ui.set_fav_items(build(&self.fav_items));
        ui.set_recent_items(build(&self.recent_items));
        ui.set_hidden_items(build(&self.hidden_items));
        ui.set_fav_collection_items(build(&self.collection_items));
        ui.set_starred_items(build(&self.starred_items));
        ui.set_dev_repos(build(&self.dev_repos));

        if let Some(dr) = &self.detail_repo {
            ui.set_detail_repo(
                repos_to_rows(
                    std::slice::from_ref(dr),
                    avatars,
                    &self.fav_keys,
                    &self.installed_keys,
                    &self.update_keys,
                )
                .into_iter()
                .next()
                .unwrap(),
            );
        }
    }

    pub fn push_installed_models(&self, ui: &AppWindow, avatars: &AvatarCache) {
        let avatar_url_for = |app: &InstalledApp| -> Option<String> {
            self.repos_by_key
                .get(&repo_key(&app.host, &app.owner, &app.repo))
                .map(|r| r.avatar_url.clone())
        };
        let rows: Vec<_> = self
            .installed
            .iter()
            .map(|a| installed_to_row(a, avatars, avatar_url_for(a).as_deref()))
            .collect();
        let updates: Vec<_> = self
            .installed
            .iter()
            .filter(|a| a.update_available)
            .map(|a| installed_to_row(a, avatars, avatar_url_for(a).as_deref()))
            .collect();
        ui.set_lib_installed(rc_model(rows));
        ui.set_lib_updates(rc_model(updates));
        ui.set_updates_count(self.installed.iter().filter(|a| a.update_available).count() as i32);
        ui.set_detail_has_installed(
            self.detail_repo
                .as_ref()
                .map(|r| {
                    self.installed
                        .iter()
                        .any(|a| repo_key(&a.host, &a.owner, &a.repo) == repo_key_of(r))
                })
                .unwrap_or(false),
        );
        if let Some(dr) = &self.detail_repo {
            if let Some(app) = self
                .installed
                .iter()
                .find(|a| repo_key(&a.host, &a.owner, &a.repo) == repo_key_of(dr))
            {
                ui.set_detail_installed_app_id(app.id.clone().into());
                ui.set_detail_installed_version(app.installed_version.clone().into());
                ui.set_detail_has_update(app.update_available);
            } else {
                ui.set_detail_has_update(false);
                ui.set_detail_installed_app_id("".into());
            }
        }
    }

    pub fn push_system_models(&self, ui: &AppWindow) {
        let rows: Vec<crate::SystemPkgRow> = self
            .system_filtered
            .iter()
            .map(|item| crate::SystemPkgRow {
                name: item.pkg.name.clone().into(),
                version: item.pkg.version.clone().into(),
                publisher: item.pkg.publisher.clone().into(),
                install_location: item.pkg.install_location.clone().into(),
                uninstall_string: item.pkg.uninstall_string.clone().into(),
                display_icon: item.pkg.display_icon.clone().into(),
                matched_repo: item.matched_repo.clone().into(),
                imported: item.imported,
            })
            .collect();
        ui.set_lib_system_packages(rc_model(rows));
    }

    pub fn push_detail_release_models(&self, ui: &AppWindow) {
        let history: Vec<Release> = self.releases_raw.clone();
        let multi = release_lines::is_multi_line(&history);
        let mut lines_set: Vec<String> = Vec::new();
        if multi {
            lines_set.push(String::new());
            for r in &self.releases_raw {
                let ln = release_lines::line_of(&r.tag_name);
                if !ln.is_empty() && !lines_set.contains(&ln) {
                    lines_set.push(ln);
                }
            }
        }
        ui.set_detail_release_lines(str_model(lines_set));

        let installed_app = self.detail_repo.as_ref().and_then(|dr| {
            self.installed
                .iter()
                .find(|a| repo_key(&a.host, &a.owner, &a.repo) == repo_key_of(dr))
        });

        let platform = platform_from_str(&ui.get_detail_platform_filter());
        let show_arch = self.tweaks.show_archives;
        let arch = gs_domain::Arch::current();

        let mut out = Vec::new();
        for r in &self.releases_raw {
            if r.draft {
                continue;
            }
            if self.stable_only && r.prerelease {
                continue;
            }
            let line = if multi {
                release_lines::line_of(&r.tag_name)
            } else {
                String::new()
            };
            if !self.selected_line.is_empty() && line != self.selected_line {
                continue;
            }
            let expanded = self.expanded_releases.contains(&r.id);
            let rec_id = if self.rec_release_tag.as_deref() == Some(&r.tag_name) {
                self.rec_asset.as_ref().map(|a| a.id)
            } else {
                None
            };
            out.push(release_row(
                r,
                expanded,
                rec_id,
                installed_app,
                &line,
                platform,
                arch,
                show_arch,
            ));
        }
        ui.set_detail_releases(rc_model(out));
        ui.set_detail_selected_line(self.selected_line.clone().into());
        ui.set_detail_stable_only(self.stable_only);

        // Refresh asset_map for callbacks
        let mut map = HashMap::new();
        for r in &self.releases_raw {
            for a in &r.assets {
                map.insert(a.id.to_string(), (a.clone(), r.tag_name.clone()));
            }
        }
        let _ = map;
    }

    pub fn build_asset_map(&mut self) {
        let mut map = HashMap::new();
        for r in &self.releases_raw {
            for a in &r.assets {
                map.insert(a.id.to_string(), (a.clone(), r.tag_name.clone()));
            }
        }
        self.asset_map = map;
    }

    pub fn push_recommendation_models(&mut self, ui: &AppWindow, platform_str: &str) {
        let Some(repo) = &self.detail_repo else {
            ui.set_detail_has_rec(false);
            return;
        };
        let target_platform = if platform_str == "all" {
            Platform::current()
        } else {
            platform_from_str(platform_str)
        };
        let arch = gs_domain::Arch::current();
        let filter = AssetFilter::parse(Some(&self.asset_filter));

        let repo_apps: Vec<InstalledApp> = self
            .installed
            .iter()
            .filter(|a| repo_key(&a.host, &a.owner, &a.repo) == repo_key_of(repo))
            .cloned()
            .collect();
        let installed_asset_name = repo_apps
            .first()
            .and_then(|a| a.installed_asset_name.clone());
        let tokens = gs_domain::utils::asset_variant::deserialize_tokens(
            repo_apps
                .first()
                .and_then(|a| a.preferred_tokens.as_deref()),
        );
        let pinned_variant = repo_apps.first().and_then(|a| a.pinned_variant.clone());
        let preferred_glob = repo_apps.first().and_then(|a| a.preferred_glob.clone());

        let resolved = tracked_release::resolve(
            &self.releases_raw,
            &tracked_release::ResolveParams {
                platform: target_platform,
                arch,
                show_archives: self.tweaks.show_archives,
                include_prereleases: filter.is_some(),
                fallback_to_older_releases: true,
                filter: filter.as_ref(),
                preferred_variant: pinned_variant.as_deref(),
                preferred_tokens: tokens,
                preferred_glob: preferred_glob.as_deref(),
                picked_index: None,
                picked_sibling_count: None,
                tracked_package_name: repo_apps
                    .first()
                    .map(|a| a.package_name.as_str())
                    .unwrap_or(&repo.name),
                installed_asset_name: installed_asset_name.as_deref(),
                repo_apps: &repo_apps,
            },
        );

        match resolved {
            Some(res) => {
                self.rec_release_tag = Some(res.tag_name.clone());
                self.rec_asset = Some(res.primary_asset.clone());
                ui.set_detail_has_rec(true);
                ui.set_detail_rec_asset_name(res.primary_asset.name.clone().into());
                let sha_note = if res.primary_asset.expected_sha256().is_some() {
                    "  ·  SHA-256 √"
                } else {
                    ""
                };
                ui.set_detail_rec_asset_meta(
                    format!(
                        "大小 {}  ·  来源版本 {}{}",
                        crate::format::fmt_bytes(res.primary_asset.size),
                        res.tag_name,
                        sha_note
                    )
                    .into(),
                );
            }
            None => {
                self.rec_release_tag = None;
                self.rec_asset = None;
                ui.set_detail_has_rec(false);
                ui.set_detail_rec_asset_name("".into());
                ui.set_detail_rec_asset_meta("".into());
            }
        }
        self.push_detail_release_models(ui);
    }

    pub fn push_reviews_models(&self, ui: &AppWindow, avatars: &AvatarCache) {
        let mut list: Vec<&Review> = Vec::new();
        if let Some(my) = &self.my_review_state {
            if let Some(my_rv) = &my.review {
                list.push(my_rv);
            }
        }
        for r in &self.reviews_raw {
            if let Some(my) = &self.my_review_state {
                if my.review.as_ref().map(|m| m.id == r.id).unwrap_or(false) {
                    continue;
                }
            }
            list.push(r);
        }

        let votes = self
            .my_review_state
            .as_ref()
            .map(|m| m.votes.clone())
            .unwrap_or_default();
        let my_login = self.user_login.as_deref();
        let rows: Vec<_> = list
            .iter()
            .map(|r| review_to_row(r, my_login, votes.get(&r.id).copied().unwrap_or(0), avatars))
            .collect();
        ui.set_detail_reviews(rc_model(rows));
        ui.set_detail_reviews_has_more(self.reviews_has_more);
        ui.set_detail_reviews_unavailable(self.review_unavailable);
    }

    pub fn build_mirror_rows(
        &self,
        mirrors: &[gs_domain::MirrorConfig],
        health: &std::collections::HashMap<String, bool>,
    ) -> Vec<crate::MirrorRow> {
        let mut rows: Vec<crate::MirrorRow> = Vec::new();
        // Synthetic "auto" entry at top for user selection convenience
        rows.push(crate::MirrorRow {
            id: "auto".into(),
            name: self
                .tweaks_text("自动选择最快可用镜像", "Auto (fastest reachable)")
                .into(),
            template: "".into(),
            latency_text: "推荐".into(),
            is_selected: self.tweaks.mirror_id == "auto",
            status_color: slint::Color::from_rgb_u8(123, 216, 164),
            is_custom: false,
        });
        for m in mirrors {
            let mut r = mirror_row(m, &self.tweaks.mirror_id);
            if let Some(ok) = health.get(&m.id) {
                if !*ok && r.latency_text == "未测速" {
                    r.latency_text = "官方探测离线".into();
                    r.status_color = slint::Color::from_rgb_u8(255, 138, 128);
                }
            }
            rows.push(r);
        }
        rows
    }

    fn tweaks_text(&self, zh: &str, en: &str) -> String {
        if self.is_zh() {
            zh.into()
        } else {
            en.into()
        }
    }

    pub fn version_is_newer(&self, a: &str, b: &str) -> bool {
        version_math::is_version_newer(Some(a), Some(b))
    }

    pub fn forge_for_host(host: &str) -> ForgeKind {
        ForgeKind::for_host(host)
    }
}

pub fn platform_from_str(s: &str) -> Platform {
    Platform::from_key(s).unwrap_or(Platform::Windows)
}

pub fn host_to_forge_label(host: &str) -> String {
    match ForgeKind::for_host(host) {
        ForgeKind::GitHub => "GitHub".into(),
        ForgeKind::Codeberg => "Codeberg".into(),
        ForgeKind::Forgejo => "Forgejo".into(),
        ForgeKind::Gitea => "Gitea".into(),
    }
}

pub fn row_for_asset(
    asset: &ReleaseAsset,
    is_rec: bool,
    installed: Option<&InstalledApp>,
) -> crate::AssetRow {
    asset_row(asset, is_rec, installed, Platform::current())
}

pub fn import_kind_from_asset(name: &str) -> InstallKind {
    gs_install::platform::install_kind_of(name).unwrap_or(InstallKind::Portable)
}

pub fn unused_repo_avatar_hint() -> &'static str {
    ""
}

/// Whether a repo fits the selected home platform filter (checks installer availability flags
/// and platform release tags; allows unknown metadata only for non-`all` direct search results).
pub fn supports_home_platform(r: &RepoSummary, plat: Platform, is_all: bool) -> bool {
    if is_all {
        if r.has_installers.is_empty() {
            return true;
        }
        return r
            .has_installers
            .iter()
            .any(|p| matches!(p, Platform::Windows | Platform::Macos | Platform::Linux));
    }
    if !r.has_installers.is_empty() {
        return r.has_installers.contains(&plat) || r.platform_tags.contains_key(plat.key());
    }
    if !r.platform_tags.is_empty() {
        return r.platform_tags.contains_key(plat.key());
    }
    true
}

fn filter_dedup_pick(
    pool: Vec<RepoSummary>,
    seen: &mut HashSet<String>,
    plat: Platform,
    is_all: bool,
    hidden: &HashSet<String>,
    limit: usize,
) -> Vec<RepoSummary> {
    let mut out = Vec::new();
    for r in pool {
        if out.len() >= limit {
            break;
        }
        let key = repo_key_of(&r);
        if seen.contains(&key) || hidden.contains(&key) {
            continue;
        }
        if !supports_home_platform(&r, plat, is_all) {
            continue;
        }
        seen.insert(key);
        out.push(r);
    }
    out
}

/// Builds three shelves with STRICT cross-shelf and within-shelf deduplication and platform matching.
pub fn build_home_shelves(
    mut trend_pool: Vec<RepoSummary>,
    mut new_pool: Vec<RepoSummary>,
    mut pop_pool: Vec<RepoSummary>,
    plat: Platform,
    is_all: bool,
    hidden: &HashSet<String>,
    per_shelf: usize,
) -> (Vec<RepoSummary>, Vec<RepoSummary>, Vec<RepoSummary>) {
    // Stable sort by shelf-specific signal while preserving upstream order on ties:
    trend_pool.sort_by(|a, b| {
        b.trending_score
            .partial_cmp(&a.trending_score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(b.stars.cmp(&a.stars))
    });
    new_pool.sort_by(|a, b| {
        b.latest_release_date
            .cmp(&a.latest_release_date)
            .then(b.stars.cmp(&a.stars))
    });
    pop_pool.sort_by(|a, b| b.stars.cmp(&a.stars));

    let mut seen: HashSet<String> = HashSet::new();
    let s1 = filter_dedup_pick(
        trend_pool.clone(),
        &mut seen,
        plat,
        is_all,
        hidden,
        per_shelf,
    );
    let s2 = filter_dedup_pick(new_pool.clone(), &mut seen, plat, is_all, hidden, per_shelf);
    // Popular shelf backfills from remaining trending/new items so the shelf is still full and rich.
    let mut pop_combined = pop_pool;
    pop_combined.extend(trend_pool);
    pop_combined.extend(new_pool);
    let s3 = filter_dedup_pick(pop_combined, &mut seen, plat, is_all, hidden, per_shelf);
    (s1, s2, s3)
}

#[cfg(test)]
mod home_shelf_tests {
    use super::*;

    fn mk(full: &str, plat_installers: Vec<Platform>, stars: u64, rel_date: &str) -> RepoSummary {
        let (owner, name) = full.split_once('/').unwrap();
        RepoSummary {
            id: 1,
            raw_id: 1,
            host: "github.com".into(),
            forge: gs_domain::ForgeKind::GitHub,
            name: name.into(),
            owner: owner.into(),
            full_name: full.into(),
            description: "".into(),
            html_url: format!("https://github.com/{full}"),
            avatar_url: "".into(),
            default_branch: "main".into(),
            stars,
            forks: 0,
            open_issues: 0,
            language: None,
            license: None,
            topics: vec![],
            downloads: 0,
            daily_stars: 0,
            trending_score: stars as f64,
            popularity_score: stars as f64,
            updated_at: None,
            latest_release_tag: None,
            latest_release_date: Some(rel_date.into()),
            has_installers: plat_installers,
            platform_tags: std::collections::BTreeMap::new(),
            rating_avg: None,
            rating_count: 0,
            is_favourite: false,
            is_installed: false,
        }
    }

    #[test]
    fn cross_shelf_dedup_is_strict_even_with_heavy_overlap() {
        let a = mk("org/a", vec![Platform::Windows], 9000, "2026-12-01");
        let b = mk("org/b", vec![Platform::Windows], 8000, "2026-12-26");
        let c = mk("org/c", vec![Platform::Windows], 7000, "2026-12-20");
        let overlap = vec![a.clone(), b.clone(), c.clone()];
        let (s1, s2, s3) = build_home_shelves(
            overlap.clone(),
            overlap.clone(),
            overlap,
            Platform::Windows,
            false,
            &HashSet::new(),
            10,
        );
        let keys1: HashSet<_> = s1.iter().map(repo_key_of).collect();
        let keys2: HashSet<_> = s2.iter().map(repo_key_of).collect();
        let keys3: HashSet<_> = s3.iter().map(repo_key_of).collect();
        assert_eq!(keys1.len(), s1.len());
        assert_eq!(keys2.len(), s2.len());
        assert_eq!(keys3.len(), s3.len());
        assert!(keys1.is_disjoint(&keys2), "shelf1 and shelf2 share items!");
        assert!(keys1.is_disjoint(&keys3), "shelf1 and shelf3 share items!");
        assert!(keys2.is_disjoint(&keys3), "shelf2 and shelf3 share items!");
        assert_eq!(s1.len() + s2.len() + s3.len(), 3);
    }

    #[test]
    fn platform_filter_respects_installer_flags() {
        let win_only = mk("org/win", vec![Platform::Windows], 100, "2026-12-20");
        let android_only = mk("org/android", vec![Platform::Android], 99999, "2026-12-26");
        let (s1, s2, s3) = build_home_shelves(
            vec![android_only.clone(), win_only.clone()],
            vec![android_only.clone(), win_only.clone()],
            vec![android_only],
            Platform::Windows,
            false,
            &HashSet::new(),
            10,
        );
        assert_eq!(
            s1.len() + s2.len() + s3.len(),
            1,
            "android-only app leaked into Windows home"
        );
    }

    #[test]
    fn hidden_repos_are_excluded_from_all_shelves() {
        let a = mk("org/hidden", vec![Platform::Windows], 100, "2026-12-20");
        let mut hidden = HashSet::new();
        hidden.insert(repo_key_of(&a));
        let (s1, s2, s3) = build_home_shelves(
            vec![a.clone()],
            vec![a.clone()],
            vec![a],
            Platform::Windows,
            false,
            &hidden,
            10,
        );
        assert!(s1.is_empty() && s2.is_empty() && s3.is_empty());
    }

    #[test]
    fn all_platform_mode_still_prefers_desktop_installable_apps() {
        let android_only = mk("org/android", vec![Platform::Android], 99999, "2026-12-26");
        let mac_app = mk("org/mac", vec![Platform::Macos], 5000, "2026-12-26");
        let (s1, _, _) = build_home_shelves(
            vec![android_only, mac_app],
            vec![],
            vec![],
            Platform::Windows,
            true,
            &HashSet::new(),
            10,
        );
        assert_eq!(s1.len(), 1);
        assert_eq!(s1[0].full_name, "org/mac");
    }
}
