use gs_domain::utils::tracked_release::ResolveParams;
use gs_domain::utils::{
    asset_filter::AssetFilter, asset_ownership, asset_platform, asset_selector, asset_variant,
    mirror_rewriter, release_lines, tracked_release, update_verdict, version_math,
};
use gs_domain::{Arch, ForgeKind, InstallKind, InstalledApp, Platform, Release, ReleaseAsset};

fn asset(id: i64, name: &str) -> ReleaseAsset {
    ReleaseAsset {
        id,
        name: name.to_string(),
        label: None,
        size: 10 * 1024 * 1024,
        download_count: 100,
        browser_download_url: format!("https://github.com/org/repo/releases/download/v1/{name}"),
        content_type: "application/octet-stream".into(),
        digest: None,
        created_at: None,
        updated_at: None,
    }
}

fn release(id: i64, tag: &str, assets: Vec<ReleaseAsset>) -> Release {
    Release {
        id,
        tag_name: tag.into(),
        name: tag.into(),
        body: String::new(),
        html_url: format!("https://github.com/org/repo/releases/tag/{tag}"),
        draft: false,
        prerelease: false,
        created_at: "2026-12-01T00:00:00Z".into(),
        published_at: "2026-12-01T00:00:00Z".into(),
        assets,
        author_login: None,
        author_avatar: None,
    }
}

#[test]
fn monorepo_release_lines_and_narrowing() {
    let r1 = release(
        3,
        "auth-v4.4.25",
        vec![
            asset(31, "auth-4.4.25-win-x64.exe"),
            asset(32, "locker-1.0.0-win-x64.exe"),
        ],
    );
    let r2 = release(
        2,
        "locker-v1.0.0",
        vec![
            asset(21, "auth-4.4.24-win-x64.exe"),
            asset(22, "locker-1.0.0-win-x64.exe"),
        ],
    );
    let r3 = release(
        1,
        "auth-v4.4.24",
        vec![asset(11, "auth-4.4.24-win-x64.exe")],
    );
    let history = vec![r1.clone(), r2.clone(), r3.clone()];

    assert!(release_lines::is_multi_line(&history));
    assert_eq!(release_lines::line_of("auth-v4.4.25"), "auth");
    assert_eq!(release_lines::line_of("locker-v1.0.0"), "locker");

    let same_auth = release_lines::same_line(&history, &r1, &history);
    assert_eq!(same_auth.len(), 2);

    // Asset ownership narrows to the installed app family, not sibling monorepo apps
    let narrow = asset_ownership::narrow_to_app(
        &r1.assets,
        Some("auth-4.4.20-win-x64.exe"),
        Some("auth-v4.4.25"),
        Some("4.4.20"),
    );
    assert!(narrow.iter().any(|a| a.name.starts_with("auth-")));
    assert!(narrow.iter().all(|a| a.name.starts_with("auth-")));
}

#[test]
fn tracked_release_falls_back_to_older_release_when_asset_missing() {
    // Latest release only has macOS dmg; previous release had Windows msi
    let r_latest = release(2, "v2.0.0", vec![asset(201, "App-2.0.0-arm64.dmg")]);
    let r_prev = release(
        1,
        "v1.9.0",
        vec![
            asset(101, "App-1.9.0-x64.msi"),
            asset(102, "App-1.9.0-x64.exe.sha256"),
        ],
    );
    let releases = vec![r_latest, r_prev];

    let res = tracked_release::resolve(
        &releases,
        &ResolveParams {
            platform: Platform::Windows,
            arch: Arch::X86_64,
            show_archives: true,
            include_prereleases: false,
            fallback_to_older_releases: true,
            filter: None,
            preferred_variant: None,
            preferred_tokens: Default::default(),
            preferred_glob: None,
            picked_index: None,
            picked_sibling_count: None,
            tracked_package_name: "app",
            installed_asset_name: Some("App-1.8.0-x64.msi"),
            repo_apps: &[],
        },
    );
    let res = res.expect("should fall back to older release with msi");
    assert_eq!(res.tag_name, "v1.9.0");
    assert_eq!(res.primary_asset.name, "App-1.9.0-x64.msi");
}

#[test]
fn regex_filter_and_pinned_glob_work_together() {
    let filter = AssetFilter::parse(Some("portable.*\\.zip$")).unwrap();
    assert!(filter.matches("MyApp-1.0-Portable-win.zip"));
    assert!(!filter.matches("MyApp-1.0-Setup.exe"));

    let glob = asset_variant::tag_glob("MyApp-1.2.3-win-x64.exe", Some("v1.2.3")).unwrap();
    assert_eq!(glob, "myapp-*-win-x64.exe");
    let families = asset_variant::family_globs("MyApp-1.2.3-win-x64.exe", Some("v1.2.3"));
    assert!(families.contains(&glob));
}

#[test]
fn owner_of_handles_rename_across_releases() {
    let mut app = InstalledApp {
        id: "a1".into(),
        repo_id: 10,
        host: "github.com".into(),
        forge: ForgeKind::GitHub,
        owner: "org".into(),
        repo: "repo".into(),
        full_name: "org/repo".into(),
        app_name: "OldName".into(),
        package_name: "org.oldname".into(),
        installed_version: "1.0.0".into(),
        installed_tag: Some("v1.0.0".into()),
        installed_asset_name: Some("OldApp-1.0.0-win-x64.exe".into()),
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
    };
    app.installed_asset_name = Some("OldApp-1.0.0-win-x64.exe".into());

    // Releases ordered newest first; new name only appears in newest releases (strictly after old)
    let history = vec![
        release(3, "v3.0.0", vec![asset(31, "BrandNew-3.0.0-win-x64.exe")]),
        release(2, "v2.0.0", vec![asset(21, "BrandNew-2.0.0-win-x64.exe")]),
        release(1, "v1.0.0", vec![asset(11, "OldApp-1.0.0-win-x64.exe")]),
    ];
    let r_assets = &history[0].assets;
    let owner = asset_ownership::owner_of(
        "BrandNew-3.0.0-win-x64.exe",
        std::slice::from_ref(&app),
        r_assets,
        &history,
        Some("v3.0.0"),
    );
    assert!(
        owner.is_some(),
        "expected renamed asset to be adopted by installed app"
    );
}

#[test]
fn alpine_apks_and_archives_classified_right() {
    assert_eq!(
        asset_platform::asset_platform_of("termux-app_v0.118.0+github-debug_universal.apk"),
        Some(Platform::Android)
    );
    assert_eq!(
        asset_platform::asset_platform_of("container-linux-amd64.apk"),
        Some(Platform::Linux)
    );
    assert!(asset_platform::is_archive_asset(
        "Godot_v4.2-stable_win64.exe.zip"
    ));
    assert!(!asset_platform::is_checksum_or_signature_asset(
        "Godot_v4.2-stable_win64.exe.zip"
    ));
}

#[test]
fn timestamp_tracked_tag_uses_publish_time_and_identity() {
    let installed = update_verdict::InstalledInfo {
        tag: Some("nightly".into()),
        version_name: None,
    };
    let stored = update_verdict::StoredInfo {
        latest_tag: Some("nightly".into()),
        published_at: Some("2026-12-20T00:00:00Z".into()),
        was_update_available: false,
        ..Default::default()
    };
    let matched = update_verdict::MatchedInfo {
        tag: "nightly".into(),
        published_at: Some("2026-12-26T00:00:00Z".into()),
        asset_id: Some(999),
        ..Default::default()
    };
    let v = update_verdict::decide(&installed, &stored, &matched, None, None, None);
    assert!(
        v.is_update_available,
        "rolling tag with newer publishedAt must report update"
    );
}

#[test]
fn mirror_candidates_rewrite_only_supported_traffic() {
    let list = mirror_rewriter::bundled_mirrors();
    let jsdelivr = list.iter().find(|m| m.id == "fastly_jsdelivr").unwrap();
    let raw = "https://raw.githubusercontent.com/o/r/main/README.md";
    assert_eq!(
        mirror_rewriter::rewrite_url(raw, Some(jsdelivr)),
        "https://fastly.jsdelivr.net/gh/o/r@main/README.md"
    );
    let rel = "https://github.com/o/r/releases/download/v1/app.exe";
    assert_eq!(
        mirror_rewriter::rewrite_url(rel, Some(jsdelivr)),
        rel,
        "jsdelivr does not proxy release assets"
    );

    assert!(version_math::is_version_newer(
        Some("v10.0.0"),
        Some("v9.9.9")
    ));
    let arr = [asset(1, "a-x86_64.msi"), asset(2, "a-x86_64.exe")];
    let sorted = asset_selector::sorted_best(&arr, Arch::X86_64, &[".exe".into()]);
    assert_eq!(sorted[0].name, "a-x86_64.exe");
}
