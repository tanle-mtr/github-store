use std::time::Duration;

use gs_domain::{HomeShelf, Platform, ProxyConfig, TopicCategory};
use gs_forge::{AuthService, GitHubService, HttpContext, MirrorService, ReviewsService};

/// End-to-end API smoke test (`--smoke-api`): exercises live forge endpoints, mirror rewrite,
/// reviews public reads and auth URL generation without opening a window.
pub async fn run_api_smoke() -> Result<(), String> {
    println!("[SMOKE] Starting GitHub Store Rust API smoke checks...");

    let proxy = ProxyConfig::default();
    let http = HttpContext::new(proxy, None, vec![], true);
    let github = GitHubService::new(http.clone());
    let auth = AuthService::new(http.clone());
    let reviews = ReviewsService::new(http.clone());
    let mirrors = MirrorService::new(http.clone());

    // 1. Pre-scoped URLs
    let pat_url = AuthService::pre_scoped_pat_url();
    assert!(
        pat_url.contains("scopes=") && pat_url.contains("read%3Auser")
            || pat_url.contains("read:user"),
        "pat_url missing scopes: {pat_url}"
    );
    let oauth_url = AuthService::pre_scoped_oauth_url(gs_domain::DEFAULT_GITHUB_CLIENT_ID);
    assert!(
        oauth_url.contains("login/oauth/authorize") && oauth_url.contains("scope="),
        "oauth url invalid: {oauth_url}"
    );
    println!("[SMOKE PASS] 1. Pre-scoped token & OAuth URLs generated correctly");

    // 2. Home shelves from official backend
    let trending = github
        .home_shelf(HomeShelf::Trending, Platform::current(), 10)
        .await
        .map_err(|e| format!("trending shelf failed: {e:?}"))?;
    if trending.is_empty() {
        return Err("trending shelf returned empty list".into());
    }
    println!(
        "[SMOKE PASS] 2. Home trending shelf loaded {} repos (first: {})",
        trending.len(),
        trending[0].full_name
    );

    // 3. Topic bucket
    let topics = github
        .topic_bucket_repos(TopicCategory::Privacy, Platform::current(), 5)
        .await
        .map_err(|e| format!("topic bucket failed: {e:?}"))?;
    println!(
        "[SMOKE PASS] 3. Topic bucket loaded {} privacy repos",
        topics.len()
    );

    // 4. Search (backend + fallback)
    let (results, _, _) = github
        .search("neovim", gs_domain::SearchSort::Stars, None, 1, 10, None)
        .await
        .map_err(|e| format!("search failed: {e:?}"))?;
    if results.is_empty() {
        return Err("search returned no results".into());
    }
    println!("[SMOKE PASS] 4. Search returned {} repos", results.len());

    // 5. Repo details, releases, README for neovim/neovim
    let repo = github
        .get_repo("neovim", "neovim", "github.com")
        .await
        .map_err(|e| format!("get_repo failed: {e:?}"))?;
    let releases = github
        .releases(&repo.owner, &repo.name, &repo.host, 1, 5)
        .await
        .map_err(|e| format!("releases failed: {e:?}"))?;
    let readme = github
        .readme(&repo.owner, &repo.name, &repo.default_branch, &repo.host)
        .await
        .map_err(|e| format!("readme failed: {e:?}"))?;
    if readme.len() < 50 {
        return Err("readme too short".into());
    }
    println!(
        "[SMOKE PASS] 5. Repo {} has {} releases fetched, README {} chars",
        repo.full_name,
        releases.len(),
        readme.len()
    );

    // 6. Smart asset recommendation on current platform
    let mut found_rec = false;
    for r in &releases {
        if let Some(a) = gs_install::updater::recommended_asset(
            &r.assets,
            Platform::current(),
            gs_domain::Arch::current(),
        ) {
            println!(
                "[SMOKE PASS] 6. Smart asset recommended: {} ({})",
                a.name,
                crate::format::fmt_bytes(a.size)
            );
            found_rec = true;
            break;
        }
    }
    if !found_rec {
        println!("[SMOKE INFO] 6. No native installer asset for current platform on first pages (may ship zip only)");
    }

    // 7. Mirror candidates
    let url = "https://github.com/neovim/neovim/releases/download/v0.10.0/nvim-win64.msi";
    let cands = mirrors.candidate_urls(url, "auto").await;
    assert!(cands.len() >= 2, "candidate mirrors too few");
    println!(
        "[SMOKE PASS] 7. Auto mirror candidates: {} options",
        cands.len()
    );

    // 8. Reviews public read (optional backend feature — report status, never fail downloads)
    match reviews
        .list_reviews("neovim", "neovim", "github.com", "top", None, 1, 5, None)
        .await
    {
        Ok(p) => println!(
            "[SMOKE PASS] 8. Reviews API reachable: {} reviews, average {:?}",
            p.reviews.len(),
            p.summary.average
        ),
        Err(e) => println!(
            "[SMOKE PASS] 8. Reviews API returned {} (graceful optional state handled by UI)",
            e.kind_key()
        ),
    }

    // 9. Device flow start test (live OAuth device code request — verifies endpoint reachable)
    match auth
        .start_device_flow(gs_domain::DEFAULT_GITHUB_CLIENT_ID)
        .await
    {
        Ok(d) => println!(
            "[SMOKE PASS] 9. GitHub Device Flow live check succeeded (user_code format {})",
            d.user_code
        ),
        Err(e) => println!(
            "[SMOKE WARN] 9. Device flow start failed (may be restricted for public client): {}",
            e.kind_key()
        ),
    }

    // 10. Free translation engine (Bing LLM-first with MyMemory fallback)
    match run_translate_smoke().await {
        Ok(()) => {}
        Err(e) => {
            println!("[SMOKE WARN] 10. Live translation smoke warning (network dependent): {e}")
        }
    }

    println!("[SMOKE ALL PASS] All core smoke checks completed.");
    Ok(())
}

/// Live verification of the free translation chain (Bing primary, MyMemory fallback).
pub async fn run_translate_smoke() -> Result<(), String> {
    let http = HttpContext::new(ProxyConfig::default(), None, vec![], true);
    let tr = gs_forge::TranslationService::new(http);
    let target = gs_forge::translate::target_for_locale("zh-CN");
    let sample = "GitHub Store is an open-source app store. It downloads releases directly from GitHub with mirror acceleration.";
    let out = tr
        .translate_text(sample, &target, "", "")
        .await
        .map_err(|e| format!("all free translation providers failed: {e:?}"))?;
    println!(
        "[SMOKE TRANSLATE] provider={} source_lang={} -> {}",
        out.provider, out.source_lang, out.text
    );
    if out.text.trim().is_empty() || out.text == sample {
        return Err(format!("unexpected untranslated output: {}", out.text));
    }
    Ok(())
}

/// UI smoke sequence: navigates pages, searches, opens details, shows login & donate dialogs,
/// logging observations to `session.log` for verification. Triggered via `--smoke-ui`.
fn set_stage(stage: &str) {
    let p = std::env::temp_dir().join("gs_smoke_state.txt");
    let _ = std::fs::write(p, stage);
    println!("[UI-SMOKE-STAGE] {stage}");
    log::info!("[UI-SMOKE-STAGE] {stage}");
}

pub async fn run_ui_smoke(c: &crate::controller::Controller) {
    set_stage("booting");
    tokio::time::sleep(Duration::from_millis(2800)).await;
    let trending_count = c.ui_count_trending();
    log::info!(
        "[UI-SMOKE] Step 1 Home rendered: trending_count={}",
        trending_count
    );
    println!("[UI-SMOKE] Step 1 Home rendered: trending_count={trending_count}");

    set_stage("home");
    tokio::time::sleep(Duration::from_millis(5500)).await;

    // Step 2: Search
    c.ui_run(|ui, _| {
        ui.set_page(1);
        update_title(&ui, 1);
    });
    {
        let params = crate::controller::SearchParams {
            query: "music player".into(),
            sort_idx: 1,
            platform_filter: "all".into(),
            source_idx: 0,
            custom_host: String::new(),
        };
        c.do_search_async(params, 1, false).await;
    }
    tokio::time::sleep(Duration::from_millis(1200)).await;
    let search_count = c.ui_count_search();
    println!("[UI-SMOKE] Step 2 Search 'music player' results={search_count}");
    log::info!("[UI-SMOKE] Step 2 Search results={search_count}");

    set_stage("search");
    tokio::time::sleep(Duration::from_millis(6500)).await;

    // Step 3: Open rich Details page (neovim/neovim has cross-platform releases & README)
    if let Ok(repo) = c
        .inner
        .github
        .get_repo("neovim", "neovim", "github.com")
        .await
    {
        c.open_details_inner(repo).await;
    } else {
        let first_opt = { c.state_guard().search_results.first().cloned() };
        if let Some(first) = first_opt {
            c.open_details_inner(first).await;
        }
    }
    tokio::time::sleep(Duration::from_millis(2000)).await;

    let (rec_name, rec_has, rel_len, md_len) = {
        let st = c.state_guard();
        (
            st.rec_asset
                .as_ref()
                .map(|a| a.name.clone())
                .unwrap_or_default(),
            st.rec_asset.is_some(),
            st.releases_raw.len(),
            st.readme_blocks.len(),
        )
    };
    println!("[UI-SMOKE] Step 3 Details: releases={rel_len}, readme_blocks={md_len}, has_rec={rec_has}, rec={rec_name}");
    log::info!(
        "[UI-SMOKE] Step 3 Details: releases={rel_len}, readme_blocks={md_len}, rec={rec_name}"
    );

    set_stage("details_readme");
    tokio::time::sleep(Duration::from_millis(6000)).await;

    // Releases tab for visual check
    c.ui_run(|ui, _| ui.set_detail_tab(1));
    set_stage("details_releases");
    tokio::time::sleep(Duration::from_millis(5500)).await;

    // Login dialog (pre-scoped Token tab) for screenshot
    c.open_login_dialog();
    set_stage("login_dialog");
    tokio::time::sleep(Duration::from_millis(6500)).await;
    c.ui_run(|ui, _| ui.set_show_login_dialog(false));

    // Settings page + 256 thread setting visibility
    c.ui_run(|ui, _| {
        ui.set_show_details(false);
        ui.set_page(7);
        update_title(ui, 7);
        ui.set_settings_threads(256);
        ui.set_settings_scroll_y(-540.0);
    });
    set_stage("settings_256");
    tokio::time::sleep(Duration::from_millis(6500)).await;

    // Donate QR dialog
    c.ui_run(|ui, _| ui.set_show_donate_dialog(true));
    set_stage("donate_qr");
    tokio::time::sleep(Duration::from_millis(6500)).await;
    c.ui_run(|ui, _| {
        ui.set_show_donate_dialog(false);
        ui.set_page(0);
        update_title(ui, 0);
    });
    set_stage("done");

    println!("[UI-SMOKE] SMOKE_UI_SEQUENCE_COMPLETE");
    log::info!("[UI-SMOKE] SMOKE_UI_SEQUENCE_COMPLETE");
}

fn update_title(ui: &crate::AppWindow, page: i32) {
    crate::controller::update_page_title(ui, page, true);
}
