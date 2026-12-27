use std::collections::HashSet;

use gs_domain::utils::{
    arch_matcher, asset_platform, asset_selector, asset_variant, update_verdict,
};
use gs_domain::{
    DownloadState, DownloadTaskInfo, InstalledApp, MirrorConfig, MirrorType, Platform, Release,
    ReleaseAsset, RepoSummary, Review, TopicCategory,
};
use slint::{Image, Model, ModelRc, SharedString, VecModel};

use crate::format::{avatar_bg, fmt_bytes, fmt_count, fmt_date, fmt_speed, initials, lang_color};
use crate::images::AvatarCache;
use crate::{
    AssetRow, CollectionRow, DownloadRow, InstalledRow, MirrorRow, ReleaseRow, RepoRow, ReviewRow,
};

pub fn repo_key(host: &str, owner: &str, name: &str) -> String {
    format!("{host}|{owner}|{name}")
}

pub fn repo_key_of(r: &RepoSummary) -> String {
    repo_key(&r.host, &r.owner, &r.name)
}

pub fn rc_model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

pub fn str_model(items: Vec<String>) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(
        items
            .into_iter()
            .map(SharedString::from)
            .collect::<Vec<_>>(),
    ))
}

fn platform_badges(r: &RepoSummary) -> String {
    let order = [
        (Platform::Windows, "Win"),
        (Platform::Macos, "macOS"),
        (Platform::Linux, "Linux"),
        (Platform::Android, "Android"),
    ];
    let names: Vec<&str> = order
        .iter()
        .filter(|(p, _)| r.supports_platform(*p))
        .map(|(_, label)| *label)
        .collect();
    names.join(" · ")
}

pub fn repo_to_row(
    r: &RepoSummary,
    avatars: &AvatarCache,
    fav_keys: &HashSet<String>,
    installed_keys: &HashSet<String>,
    update_keys: &HashSet<String>,
) -> RepoRow {
    let key = repo_key_of(r);
    let avatar = avatars
        .get_cached(&r.avatar_url)
        .map(|p| p.to_slint())
        .unwrap_or_default();
    RepoRow {
        key: key.clone().into(),
        host: r.host.clone().into(),
        owner: r.owner.clone().into(),
        name: r.name.clone().into(),
        full_name: r.full_name.clone().into(),
        description: r.description.clone().into(),
        stars_text: fmt_count(r.stars).into(),
        forks_text: fmt_count(r.forks).into(),
        downloads_text: fmt_count(r.downloads).into(),
        language: r.language.clone().unwrap_or_default().into(),
        lang_color: lang_color(r.language.as_deref().unwrap_or("")),
        license: r.license.clone().unwrap_or_default().into(),
        latest_tag: r.latest_release_tag.clone().unwrap_or_default().into(),
        platform_badges: platform_badges(r).into(),
        rating_text: r
            .rating_avg
            .map(|avg| format!("★ {:.1} ({})", avg, r.rating_count))
            .unwrap_or_default()
            .into(),
        has_rating: r.rating_avg.is_some(),
        is_fav: fav_keys.contains(&key),
        is_installed: installed_keys.contains(&key),
        has_update: update_keys.contains(&key),
        avatar,
        initials: initials(&r.name).into(),
        avatar_bg: avatar_bg(&r.owner),
        forge_label: match r.forge {
            gs_domain::ForgeKind::GitHub => "GitHub",
            gs_domain::ForgeKind::Codeberg => "Codeberg",
            gs_domain::ForgeKind::Forgejo => "Forgejo",
            gs_domain::ForgeKind::Gitea => "Gitea",
        }
        .into(),
        html_url: r.html_url.clone().into(),
    }
}

pub fn repos_to_rows(
    repos: &[RepoSummary],
    avatars: &AvatarCache,
    fav_keys: &HashSet<String>,
    installed_keys: &HashSet<String>,
    update_keys: &HashSet<String>,
) -> Vec<RepoRow> {
    repos
        .iter()
        .map(|r| repo_to_row(r, avatars, fav_keys, installed_keys, update_keys))
        .collect()
}

pub fn asset_row(
    a: &ReleaseAsset,
    is_rec: bool,
    installed_app: Option<&InstalledApp>,
    current_platform: Platform,
) -> AssetRow {
    let plat = asset_platform::asset_platform_of(&a.name);
    let plat_label = match plat {
        Some(p) => match p {
            Platform::Windows => "Windows".to_string(),
            Platform::Macos => "macOS".to_string(),
            Platform::Linux => "Linux".to_string(),
            Platform::Android => "Android".to_string(),
            Platform::Ios => "iOS".to_string(),
            Platform::All => "All".to_string(),
        },
        None => {
            let lower = a.name.to_lowercase();
            if lower.ends_with(".zip")
                || lower.ends_with(".7z")
                || lower.ends_with(".tar.gz")
                || lower.ends_with(".tgz")
            {
                "Archive".to_string()
            } else {
                "Other".to_string()
            }
        }
    };
    let arch_label = match arch_matcher::match_architecture(&a.name) {
        arch_matcher::ArchMatch::Known(ar) => ar.key().to_string(),
        arch_matcher::ArchMatch::Universal => "universal".to_string(),
        arch_matcher::ArchMatch::Foreign => "other-arch".to_string(),
    };

    let mut status_label = String::new();
    let mut status_kind = 0i32;
    if let Some(app) = installed_app {
        if app.installed_asset_name.as_deref() == Some(&a.name)
            || asset_variant::tag_glob(&a.name, None).is_some()
        {
            if app.installed_asset_name.as_deref() == Some(&a.name) {
                if app.update_available && plat == Some(current_platform) {
                    status_label = "可更新".to_string();
                    status_kind = 2;
                } else {
                    status_label = "已安装".to_string();
                    status_kind = 1;
                }
            }
        }
    }
    // Variant fingerprint comparison against release tag handled at higher level for exact status

    let lower = a.name.to_lowercase();
    let installable_here = plat.map(|p| p == Platform::current()).unwrap_or_else(|| {
        (lower.ends_with(".zip") || lower.ends_with(".tar.gz") || lower.ends_with(".tgz"))
            && !cfg!(target_os = "android")
    });

    AssetRow {
        asset_id: a.id.to_string().into(),
        name: a.name.clone().into(),
        size_text: fmt_bytes(a.size).into(),
        downloads_text: fmt_count(a.download_count).into(),
        platform_label: plat_label.into(),
        arch_label: arch_label.into(),
        format_label: lower
            .rsplit_once('.')
            .map(|(_, e)| format!(".{e}"))
            .unwrap_or_default()
            .into(),
        status_label: status_label.into(),
        status_kind,
        sha256_available: a.expected_sha256().is_some(),
        is_recommended: is_rec,
        installable_here,
        url: a.browser_download_url.clone().into(),
    }
}

pub fn release_row(
    r: &Release,
    expanded: bool,
    rec_asset_id: Option<i64>,
    installed_app: Option<&InstalledApp>,
    line_label: &str,
    platform_filter: Platform,
    arch: gs_domain::Arch,
    show_archives: bool,
) -> ReleaseRow {
    let mut asset_rows = Vec::new();
    if expanded {
        let filtered: Vec<ReleaseAsset> = r
            .assets
            .iter()
            .filter(|a| {
                if asset_platform::is_checksum_or_signature_asset(&a.name) {
                    return false;
                }
                if platform_filter == Platform::All {
                    true
                } else {
                    asset_platform::is_installable_for_platform(
                        &a.name,
                        platform_filter,
                        show_archives,
                    ) || asset_platform::asset_platform_of(&a.name) == Some(platform_filter)
                }
            })
            .cloned()
            .collect();
        let sorted = asset_selector::sorted_best(
            &filtered,
            arch,
            &platform_filter
                .default_extension_priority()
                .into_iter()
                .map(|s| s.to_string())
                .collect::<Vec<_>>(),
        );
        asset_rows = sorted
            .iter()
            .map(|a| {
                asset_row(
                    a,
                    Some(a.id) == rec_asset_id,
                    installed_app,
                    Platform::current(),
                )
            })
            .collect();
    }

    ReleaseRow {
        id: r.id.to_string().into(),
        tag: r.tag_name.clone().into(),
        title: r.name.clone().into(),
        published_text: fmt_date(&r.published_at).into(),
        is_prerelease: r.prerelease,
        downloads_text: fmt_count(r.total_downloads()).into(),
        is_expanded: expanded,
        line_label: line_label.to_string().into(),
        assets_count_text: r.assets.len().to_string().into(),
        assets: rc_model(asset_rows),
    }
}

pub fn installed_to_row(
    app: &InstalledApp,
    avatars: &AvatarCache,
    repo_avatar_url: Option<&str>,
) -> InstalledRow {
    let avatar = repo_avatar_url
        .and_then(|u| avatars.get_cached(u))
        .map(|p| p.to_slint())
        .unwrap_or_default();
    let kind_text = match app.install_kind {
        gs_domain::InstallKind::InstallerExe => ".exe",
        gs_domain::InstallKind::InstallerMsi => ".msi",
        gs_domain::InstallKind::Portable => "便携包",
        gs_domain::InstallKind::AppImage => "AppImage",
        gs_domain::InstallKind::Deb => ".deb",
        gs_domain::InstallKind::Rpm => ".rpm",
        gs_domain::InstallKind::Dmg => ".dmg",
        gs_domain::InstallKind::Pkg => ".pkg",
        gs_domain::InstallKind::MacApp => ".app",
        gs_domain::InstallKind::Apk => "APK",
        gs_domain::InstallKind::External => "本机导入",
    };
    InstalledRow {
        id: app.id.clone().into(),
        app_name: app.app_name.clone().into(),
        repo_full_name: app.full_name.clone().into(),
        key: repo_key(&app.host, &app.owner, &app.repo).into(),
        version: app.installed_version.clone().into(),
        latest_version: app
            .latest_tag
            .clone()
            .or_else(|| app.latest_version.clone())
            .unwrap_or_default()
            .into(),
        has_update: app.update_available,
        pending: app.pending_install,
        install_kind_text: kind_text.into(),
        auto_update: app.auto_update,
        avatar,
        initials: initials(&app.app_name).into(),
        install_path: app.install_path.clone().into(),
    }
}

pub fn download_to_row(t: &DownloadTaskInfo, lang_zh: bool) -> DownloadRow {
    let (label, color) = match t.status {
        DownloadState::Queued => (if lang_zh { "排队中" } else { "Queued" }, (190, 200, 230)),
        DownloadState::Running => (if lang_zh { "下载中" } else { "Running" }, (168, 199, 250)),
        DownloadState::Paused => (if lang_zh { "已暂停" } else { "Paused" }, (244, 196, 106)),
        DownloadState::Verifying => (
            if lang_zh {
                "校验 SHA-256"
            } else {
                "Verifying"
            },
            (168, 199, 250),
        ),
        DownloadState::Completed => (
            if lang_zh { "已完成" } else { "Completed" },
            (123, 216, 164),
        ),
        DownloadState::Failed => (if lang_zh { "下载失败" } else { "Failed" }, (255, 138, 128)),
        DownloadState::Cancelled => (
            if lang_zh { "已取消" } else { "Cancelled" },
            (139, 145, 165),
        ),
        DownloadState::Installing => (
            if lang_zh { "安装中" } else { "Installing" },
            (168, 199, 250),
        ),
    };
    let status_key = t.status.key();
    let progress = t.progress();
    let size_text = if t.asset_size > 0 {
        format!(
            "{} / {}",
            fmt_bytes(t.downloaded_bytes),
            fmt_bytes(t.asset_size)
        )
    } else {
        fmt_bytes(t.downloaded_bytes)
    };
    let error_text = t.error.clone().unwrap_or_default();

    DownloadRow {
        id: t.id.clone().into(),
        title: t.repo.clone().into(),
        full_name: t.full_name.clone().into(),
        file_name: t.asset_name.clone().into(),
        status_key: status_key.into(),
        status_label: label.into(),
        status_color: slint::Color::from_rgb_u8(color.0, color.1, color.2),
        progress,
        percent_text: format!("{:.0}%", progress * 100.0).into(),
        size_text: size_text.into(),
        speed_text: fmt_speed(t.speed_bps).into(),
        mirror_text: if t.mirror_used.is_empty() {
            String::new()
        } else {
            format!("镜像: {}", t.mirror_used)
        }
        .into(),
        error_text: error_text.into(),
        can_pause: matches!(
            t.status,
            DownloadState::Queued | DownloadState::Running | DownloadState::Verifying
        ),
        can_resume: matches!(
            t.status,
            DownloadState::Paused | DownloadState::Failed | DownloadState::Cancelled
        ),
        can_cancel: matches!(
            t.status,
            DownloadState::Queued | DownloadState::Running | DownloadState::Paused
        ),
        is_completed: t.status == DownloadState::Completed,
    }
}

pub fn review_to_row(
    r: &Review,
    my_login: Option<&str>,
    my_vote: i32,
    avatars: &AvatarCache,
) -> ReviewRow {
    let author_login = r
        .author
        .as_ref()
        .map(|a| a.login.clone())
        .unwrap_or_else(|| "user".into());
    let avatar_url = r
        .author
        .as_ref()
        .map(|a| a.avatar_url.as_str())
        .unwrap_or("");
    let avatar = avatars
        .get_cached(avatar_url)
        .map(|p| p.to_slint())
        .unwrap_or_default();
    let is_mine = my_login
        .map(|ml| ml.eq_ignore_ascii_case(&author_login))
        .unwrap_or(false);
    let stars: String = (1..=5)
        .map(|i| if i <= r.rating { '★' } else { '☆' })
        .collect();

    ReviewRow {
        id: r.id.clone().into(),
        author_login: author_login.clone().into(),
        avatar,
        rating: r.rating as i32,
        stars_text: stars.into(),
        text: r.text.clone().unwrap_or_default().into(),
        version: r.version.clone().unwrap_or_default().into(),
        platform: r.platform.clone().unwrap_or_default().into(),
        date_text: fmt_date(&r.updated_at).into(),
        score_text: r.score.to_string().into(),
        my_vote,
        is_mine,
        reply_text: r
            .reply
            .as_ref()
            .map(|rp| rp.text.clone())
            .unwrap_or_default()
            .into(),
        reply_author: r
            .reply
            .as_ref()
            .and_then(|rp| rp.author.as_ref())
            .map(|a| a.login.clone())
            .unwrap_or_default()
            .into(),
        hidden: r.hidden,
    }
}

pub fn collection_rows(cols: &[(String, String)], selected: &str) -> Vec<CollectionRow> {
    cols.iter()
        .map(|(id, name)| CollectionRow {
            id: id.clone().into(),
            name: name.clone().into(),
            selected: id == selected,
        })
        .collect()
}

pub fn mirror_row(m: &MirrorConfig, selected_id: &str) -> MirrorRow {
    let latency_text = match m.latency_ms {
        Some(ms) if ms < 300 => format!("{ms} ms  ●"),
        Some(ms) if ms < 900 => format!("{ms} ms"),
        Some(ms) => format!("{ms} ms (慢)"),
        None => "未测速".to_string(),
    };
    let color = match m.latency_ms {
        Some(ms) if ms < 350 => slint::Color::from_rgb_u8(123, 216, 164),
        Some(ms) if ms < 900 => slint::Color::from_rgb_u8(244, 196, 106),
        Some(_) => slint::Color::from_rgb_u8(255, 138, 128),
        None => slint::Color::from_rgb_u8(139, 145, 165),
    };
    MirrorRow {
        id: m.id.clone().into(),
        name: m.name.clone().into(),
        template: m.url_template.clone().unwrap_or_default().into(),
        latency_text: latency_text.into(),
        is_selected: m.id == selected_id || (selected_id == "auto" && m.id == "auto"),
        status_color: color,
        is_custom: m.mirror_type == MirrorType::Custom,
    }
}

pub fn topic_title(topic_key: &str, zh: bool) -> String {
    match topic_key {
        "privacy" => if zh {
            "隐私安全专题"
        } else {
            "Privacy & Security"
        }
        .into(),
        "media" => if zh {
            "影音媒体专题"
        } else {
            "Media & Music"
        }
        .into(),
        "productivity" => if zh {
            "效率办公专题"
        } else {
            "Productivity"
        }
        .into(),
        "networking" => if zh {
            "网络工具专题"
        } else {
            "Networking"
        }
        .into(),
        "dev-tools" => if zh {
            "开发者工具专题"
        } else {
            "Developer Tools"
        }
        .into(),
        _ => if zh { "专题精选" } else { "Topic" }.into(),
    }
}

pub fn topic_from_key(key: &str) -> Option<TopicCategory> {
    match key {
        "privacy" => Some(TopicCategory::Privacy),
        "media" => Some(TopicCategory::Media),
        "productivity" => Some(TopicCategory::Productivity),
        "networking" => Some(TopicCategory::Networking),
        "dev-tools" => Some(TopicCategory::DevTools),
        _ => None,
    }
}

/// Patch avatar in a `ModelRc<RepoRow>` by key (runs on UI thread).
pub fn patch_avatar(model: &ModelRc<RepoRow>, key: &str, img: &Image) {
    let count = model.row_count();
    for i in 0..count {
        if let Some(mut row) = model.row_data(i) {
            if row.key.as_str() == key {
                row.avatar = img.clone();
                model.set_row_data(i, row);
            }
        }
    }
}

pub fn update_verdict_simple(installed: &str, candidate: &str) -> bool {
    let _ = update_verdict::decide;
    gs_domain::utils::version_math::is_version_newer(Some(candidate), Some(installed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_format() {
        assert_eq!(
            repo_key("github.com", "rust-lang", "rust"),
            "github.com|rust-lang|rust"
        );
        let _ = TopicCategory::Privacy;
    }
}
