use slint::ComponentHandle;

use crate::controller::{update_page_title, Controller, SearchParams, SettingsSnapshot};
use crate::models_map::str_model;
use crate::AppWindow;

pub fn attach_all_callbacks(ui: &AppWindow, c: &Controller) {
    {
        let cc = c.clone();
        ui.on_self_update_action(move |act| {
            cc.handle_self_update_action(act.as_str());
        });
    }
    {
        let w = ui.as_weak();
        let cc = c.clone();
        ui.on_navigate_page(move |page| {
            if let Some(ui) = w.upgrade() {
                cc.ui_run(move |ui, _| {
                    ui.set_page(page);
                    ui.set_show_details(false);
                    let is_zh = ui.global::<crate::Strings>().get_nav_home() == "发现";
                    update_page_title(ui, page, is_zh);
                });
                match page {
                    1 => {
                        cc.bg(|c| async move {
                            let h = c.inner.db.list_search_history().await.unwrap_or_default();
                            c.ui_run(move |ui, _| ui.set_search_history(str_model(h)));
                        });
                    }
                    2 => {
                        cc.bg(|c| async move {
                            c.refresh_installed_from_db().await;
                        });
                    }
                    3 => {
                        let tab = ui.get_fav_tab();
                        cc.bg(move |c| async move {
                            c.do_fav_tab_async(tab).await;
                        });
                    }
                    4 => {
                        if ui.get_starred_items().row_count() == 0 && ui.get_logged_in() {
                            cc.bg(|c| async move { c.load_starred_async(false).await });
                        }
                    }
                    _ => {}
                }
            }
        });
    }

    {
        let cc = c.clone();
        ui.on_repo_action(move |action, key| {
            cc.handle_repo_action(action.as_str(), key.as_str());
        });
    }

    // Unified search request from both Home hero & Search page
    {
        let w = ui.as_weak();
        let cc = c.clone();
        ui.on_search_request(move |q| {
            if let Some(ui) = w.upgrade() {
                let query = q.to_string();
                let (sort_idx, platform_filter, source_idx, custom_host) = if ui.get_page() == 0 {
                    // Coming from Home hero -> switch to Search page
                    ui.set_page(1);
                    ui.set_show_details(false);
                    ui.set_search_query(query.clone().into());
                    update_page_title(&ui, 1, cc.state_guard().is_zh());
                    (
                        ui.get_search_sort_idx(),
                        ui.get_search_platform_filter().to_string(),
                        ui.get_search_source_idx(),
                        ui.get_search_custom_host().to_string(),
                    )
                } else {
                    (
                        ui.get_search_sort_idx(),
                        ui.get_search_platform_filter().to_string(),
                        ui.get_search_source_idx(),
                        ui.get_search_custom_host().to_string(),
                    )
                };
                let params = SearchParams {
                    query,
                    sort_idx,
                    platform_filter,
                    source_idx,
                    custom_host,
                };
                cc.bg(move |c| async move {
                    c.do_search_async(params, 1, false).await;
                });
            }
        });
    }

    {
        let w = ui.as_weak();
        let cc = c.clone();
        ui.on_search_more(move || {
            if let Some(ui) = w.upgrade() {
                if ui.get_search_loading() || !ui.get_search_has_more() {
                    return;
                }
                let next_page = cc.state_guard().search_page + 1;
                let params = SearchParams {
                    query: ui.get_search_query().to_string(),
                    sort_idx: ui.get_search_sort_idx(),
                    platform_filter: ui.get_search_platform_filter().to_string(),
                    source_idx: ui.get_search_source_idx(),
                    custom_host: ui.get_search_custom_host().to_string(),
                };
                cc.bg(move |c| async move {
                    c.do_search_async(params, next_page, true).await;
                });
            }
        });
    }

    {
        let cc = c.clone();
        ui.on_clear_history(move || {
            cc.bg(move |c| async move {
                let _ = c.inner.db.clear_search_history().await;
                c.ui_run(|ui, _| ui.set_search_history(str_model(Vec::new())));
            });
        });
    }

    {
        let w = ui.as_weak();
        let cc = c.clone();
        ui.on_refresh_home(move || {
            if let Some(ui) = w.upgrade() {
                let page = ui.get_page();
                let plat = ui.get_home_platform_filter().to_string();
                cc.bg(move |c| async move {
                    match page {
                        0 => {
                            let is_zh = { c.state_guard().is_zh() };
                            c.load_home_async(plat).await;
                            c.toast_pair(
                                "发现页已刷新：已更新为你筛选的系统专属应用（自动去除重复）",
                                "Discover refreshed: fresh non-duplicate picks for your filter",
                            );
                            let _ = is_zh;
                        }
                        2 => {
                            c.check_all_updates_async().await;
                        }
                        3 => c.do_fav_tab_async(0).await,
                        4 => c.load_starred_async(false).await,
                        _ => c.load_home_async(plat).await,
                    }
                });
            }
        });
    }

    {
        let w = ui.as_weak();
        let cc = c.clone();
        ui.on_select_topic(move |topic_key| {
            if let Some(ui) = w.upgrade() {
                let t = topic_key.to_string();
                let plat = ui.get_home_platform_filter().to_string();
                cc.bg(move |c| async move {
                    c.select_topic_async(t, plat).await;
                });
            }
        });
    }

    {
        let w = ui.as_weak();
        let cc = c.clone();
        ui.on_dismiss_announcement(move || {
            cc.state_guard().home_ann_hidden = true;
            if let Some(ui) = w.upgrade() {
                ui.set_home_show_ann(false);
            }
        });
    }

    {
        let w = ui.as_weak();
        let cc = c.clone();
        ui.on_cycle_theme(move || {
            if let Some(ui) = w.upgrade() {
                let next = match ui.get_settings_theme_idx() {
                    0 => 1,
                    1 => 2,
                    _ => 0,
                };
                ui.set_settings_theme_idx(next);
                let snap = settings_snapshot(&ui);
                cc.bg(move |c| async move {
                    c.apply_setting_kind("theme", snap).await;
                });
            }
        });
    }

    // ---------------- Library ----------------

    {
        let cc = c.clone();
        ui.on_app_action(move |action, id| {
            cc.handle_app_action(action.as_str(), id.as_str());
        });
    }

    {
        let cc = c.clone();
        ui.on_check_all_updates(move || {
            cc.bg(|c| async move {
                c.check_all_updates_async().await;
            });
        });
    }

    {
        let w = ui.as_weak();
        let cc = c.clone();
        ui.on_update_all(move || {
            if let Some(ui) = w.upgrade() {
                let ids: Vec<String> = {
                    let model = ui.get_lib_updates();
                    let mut out = Vec::new();
                    for i in 0..model.row_count() {
                        if let Some(r) = slint::Model::row_data(&model, i) {
                            out.push(r.id.to_string());
                        }
                    }
                    out
                };
                cc.bg(move |c| async move {
                    for id in ids {
                        c.update_installed_app(id);
                    }
                    c.toast_pair(
                        "已启动全部可更新应用的下载",
                        "Started downloading all updates",
                    );
                });
            }
        });
    }

    {
        let cc = c.clone();
        ui.on_scan_system(move || {
            cc.bg(|c| async move { c.scan_system_async().await });
        });
    }

    {
        let cc = c.clone();
        ui.on_match_system(move || {
            cc.bg(|c| async move { c.match_system_github_async().await });
        });
    }

    {
        let cc = c.clone();
        ui.on_import_system(move |idx| {
            cc.bg(move |c| async move { c.import_system_index_async(idx.max(0) as usize).await });
        });
    }

    {
        let cc = c.clone();
        ui.on_sys_search_filter(move |q| {
            cc.filter_system_packages(q.to_string());
        });
    }

    ui.on_open_apps_dir(move || {
        let root = gs_install::platform::apps_root();
        let _ = std::fs::create_dir_all(&root);
        let _ = open::that(root);
    });

    // ---------------- Favourites & Collections ----------------

    {
        let cc = c.clone();
        ui.on_fav_tab_changed(move |tab| {
            cc.bg(move |c| async move {
                c.do_fav_tab_async(tab).await;
            });
        });
    }

    {
        let cc = c.clone();
        ui.on_select_collection(move |id| {
            let id_s = id.to_string();
            cc.bg(move |c| async move {
                c.select_collection_async(id_s).await;
            });
        });
    }

    {
        let cc = c.clone();
        ui.on_new_collection(move || {
            cc.ui_run(|ui, _| {
                ui.set_collection_name_input("".into());
                ui.set_show_collection_dialog(true);
            });
        });
    }

    {
        let w = ui.as_weak();
        let cc = c.clone();
        ui.on_create_collection(move || {
            if let Some(ui) = w.upgrade() {
                let name = ui.get_collection_name_input().trim().to_string();
                if name.is_empty() {
                    return;
                }
                ui.set_show_collection_dialog(false);
                cc.bg(move |c| async move {
                    if c.inner.db.create_collection(&name).await.is_ok() {
                        c.do_fav_tab_async(1).await;
                        c.toast_pair("合集已创建", "Collection created");
                    }
                });
            }
        });
    }

    {
        let cc = c.clone();
        ui.on_delete_collection(move |id| {
            let id_s = id.to_string();
            cc.ui_run(move |ui, ctrl| {
                ui.set_confirm_title("删除合集".into());
                ui.set_confirm_message("确定删除该合集吗？（不会删除收藏夹中的仓库）".into());
                ctrl.state_guard().pending_confirm =
                    Some(("delete-collection".into(), id_s.clone()));
                ui.set_show_confirm_dialog(true);
            });
        });
    }

    // ---------------- Starred ----------------

    {
        let cc = c.clone();
        ui.on_load_starred(move || {
            cc.bg(|c| async move {
                c.load_starred_async(false).await;
            });
        });
    }

    {
        let w = ui.as_weak();
        let cc = c.clone();
        ui.on_import_starred_fav(move || {
            if let Some(ui) = w.upgrade() {
                let repos: Vec<gs_domain::RepoSummary> = {
                    let st = cc.state_guard();
                    st.starred_items.clone()
                };
                let _ = ui;
                cc.bg(move |c| async move {
                    for r in &repos {
                        let _ = c.inner.db.add_favourite(r, "").await;
                    }
                    let n = repos.len();
                    let fav_keys: std::collections::HashSet<String> = c
                        .inner
                        .db
                        .favourite_keys()
                        .await
                        .unwrap_or_default()
                        .into_iter()
                        .collect();
                    let fav_items = c.inner.db.list_favourites(None).await.unwrap_or_default();
                    c.do_fav_tab_async(0).await;
                    c.ui_run(move |ui, ctrl| {
                        let mut st = ctrl.state_guard();
                        st.fav_keys = fav_keys;
                        st.fav_items = fav_items;
                        st.push_all_repo_models(ui, &ctrl.inner.avatars);
                    });
                    c.toast_pair(
                        &format!("已将 {n} 个 Starred 仓库加入收藏夹"),
                        &format!("Added {n} starred repos to favourites"),
                    );
                });
            }
        });
    }

    {
        let cc = c.clone();
        ui.on_open_login(move || {
            cc.open_login_dialog();
        });
    }

    // ---------------- Downloads ----------------

    {
        let cc = c.clone();
        ui.on_task_action(move |action, id| {
            cc.handle_task_action(action.as_str(), id.as_str());
        });
    }

    {
        let cc = c.clone();
        ui.on_pause_all_downloads(move || {
            cc.bg(|c| async move {
                let tasks = c.inner.downloads.list_tasks().await;
                for t in tasks {
                    if t.status.is_active() {
                        c.inner.downloads.pause(&t.id).await;
                    }
                }
                let tasks = c.inner.downloads.list_tasks().await;
                c.refresh_downloads_ui(tasks);
            });
        });
    }

    {
        let cc = c.clone();
        ui.on_resume_all_downloads(move || {
            cc.bg(|c| async move {
                let tasks = c.inner.downloads.list_tasks().await;
                for t in tasks {
                    if matches!(
                        t.status,
                        gs_domain::DownloadState::Paused
                            | gs_domain::DownloadState::Failed
                            | gs_domain::DownloadState::Queued
                    ) {
                        c.inner.downloads.clone().resume(&t.id).await;
                    }
                }
            });
        });
    }

    {
        let cc = c.clone();
        ui.on_clear_finished_downloads(move || {
            cc.bg(|c| async move {
                c.inner.downloads.clear_finished().await;
                let tasks = c.inner.downloads.list_tasks().await;
                c.refresh_downloads_ui(tasks);
            });
        });
    }

    // ---------------- Dev Profile ----------------

    {
        let cc = c.clone();
        ui.on_query_dev(move |q| {
            let q_s = q.to_string();
            cc.bg(move |c| async move {
                c.query_dev_async(q_s, None).await;
            });
        });
    }

    {
        let cc = c.clone();
        ui.on_open_url(move |u| {
            cc.open_url(u.as_str());
        });
    }
    {
        let cc = c.clone();
        ui.on_copy_text(move |t| {
            cc.copy_text(t.to_string());
        });
    }

    // ---------------- Settings ----------------

    {
        let w = ui.as_weak();
        let cc = c.clone();
        ui.on_setting_changed(move |kind| {
            if let Some(ui) = w.upgrade() {
                let snap = settings_snapshot(&ui);
                let k = kind.to_string();
                cc.bg(move |c| async move {
                    c.apply_setting_kind(&k, snap).await;
                });
            }
        });
    }

    {
        let w = ui.as_weak();
        let cc = c.clone();
        ui.on_pick_download_dir(move || {
            let start = w
                .upgrade()
                .map(|ui| ui.get_settings_download_dir().to_string())
                .unwrap_or_default();
            cc.bg(move |c| async move {
                match gs_install::picker::pick_folder(Some(&start)).await {
                    Ok(Some(dir)) => {
                        {
                            let mut st = c.state_guard();
                            st.tweaks.download_dir = dir.clone();
                        }
                        let t = c.state_guard().tweaks.clone();
                        let _ = c.inner.db.save_tweaks(&t).await;
                        c.ui_run(move |ui, _| ui.set_settings_download_dir(dir.into()));
                        c.toast_pair("下载目录已更新", "Download folder updated");
                    }
                    _ => {}
                }
            });
        });
    }

    {
        let w = ui.as_weak();
        ui.on_open_download_dir(move || {
            if let Some(ui) = w.upgrade() {
                let dir = ui.get_settings_download_dir().to_string();
                let _ = std::fs::create_dir_all(&dir);
                let _ = open::that(dir);
            }
        });
    }

    {
        let cc = c.clone();
        ui.on_select_mirror(move |id| {
            let id_s = id.to_string();
            cc.bg(move |c| async move {
                {
                    let mut st = c.state_guard();
                    st.tweaks.mirror_id = id_s.clone();
                }
                let t = c.state_guard().tweaks.clone();
                let _ = c.inner.db.save_tweaks(&t).await;
                c.inner
                    .downloads
                    .update_config(
                        t.concurrent_downloads,
                        t.connections_per_download,
                        &t.mirror_id,
                        t.verify_sha256,
                    )
                    .await;
                c.ui_run(move |ui, _| ui.set_settings_mirror_id(id_s.into()));
                c.push_mirror_rows_async().await;
                c.toast_pair("下载镜像偏好已保存", "Download mirror preference saved");
            });
        });
    }

    {
        let cc = c.clone();
        ui.on_test_mirrors(move || {
            cc.bg(|c| async move { c.test_mirrors_async().await });
        });
    }

    {
        let w = ui.as_weak();
        let cc = c.clone();
        ui.on_add_mirror(move || {
            if let Some(ui) = w.upgrade() {
                let tpl = ui.get_settings_custom_mirror().to_string();
                cc.bg(move |c| async move { c.add_custom_mirror_async(tpl).await });
            }
        });
    }

    {
        let cc = c.clone();
        ui.on_remove_mirror(move |id| {
            let id_s = id.to_string();
            cc.bg(move |c| async move { c.remove_mirror_async(&id_s).await });
        });
    }

    {
        let w = ui.as_weak();
        let cc = c.clone();
        ui.on_apply_proxy(move || {
            if let Some(ui) = w.upgrade() {
                let enabled = ui.get_settings_proxy_enabled();
                let url = ui.get_settings_proxy_url().to_string();
                cc.bg(move |c| async move { c.apply_proxy_async(enabled, url).await });
            }
        });
    }

    {
        let cc = c.clone();
        ui.on_logout(move || {
            cc.ui_run(|ui, ctrl| {
                ui.set_confirm_title("退出 GitHub 登录".into());
                ui.set_confirm_message(
                    "确定退出当前 GitHub 账号吗？本地加密的 Token 将被删除。".into(),
                );
                ctrl.state_guard().pending_confirm = Some(("logout".into(), String::new()));
                ui.set_show_confirm_dialog(true);
            });
        });
    }

    {
        let w = ui.as_weak();
        let cc = c.clone();
        ui.on_add_host_token(move || {
            if let Some(ui) = w.upgrade() {
                let host = ui.get_settings_token_host().to_string();
                let tok = ui.get_settings_token_value().to_string();
                cc.bg(move |c| async move { c.add_host_token_async(host, tok).await });
            }
        });
    }

    {
        let cc = c.clone();
        ui.on_remove_host_token(move |h| {
            let host = h.to_string();
            cc.bg(move |c| async move { c.remove_host_token_async(&host).await });
        });
    }

    {
        let cc = c.clone();
        ui.on_open_donate(move || {
            cc.ui_run(|ui, _| ui.set_show_donate_dialog(true));
        });
    }

    // ---------------- Details ----------------

    {
        let cc = c.clone();
        ui.on_details_back(move || {
            cc.ui_run(|ui, _| ui.set_show_details(false));
        });
    }

    {
        let cc = c.clone();
        ui.on_details_action(move |action, val| match action.as_str() {
            "ai-explain" => cc.handle_ai_explain(val.to_string()),
            "share-agent" => cc.handle_share_agent(val.to_string()),
            _ => cc.handle_details_action(action.as_str(), val.as_str()),
        });
    }

    {
        let cc = c.clone();
        ui.on_review_action(move |action, val| {
            cc.handle_review_action(action.as_str(), val.as_str());
        });
    }

    {
        let w = ui.as_weak();
        let cc = c.clone();
        ui.on_open_author(move || {
            if let Some(ui) = w.upgrade() {
                let login = ui.get_detail_repo().owner.to_string();
                let host = ui.get_detail_repo().host.to_string();
                ui.set_show_details(false);
                ui.set_page(6);
                ui.set_dev_login_query(login.clone().into());
                update_page_title(&ui, 6, cc.state_guard().is_zh());
                cc.bg(move |c| async move {
                    c.query_dev_async(login, Some(host)).await;
                });
            }
        });
    }

    // ---------------- xiaogit-inspired discovery ----------------
    {
        let cc = c.clone();
        ui.on_ai_explore(move |t| cc.handle_ai_explore(t.to_string()));
    }
    {
        let cc = c.clone();
        ui.on_ai_clear(move || cc.handle_ai_clear());
    }
    {
        let cc = c.clone();
        ui.on_select_board(move |id| cc.handle_select_board(id.to_string()));
    }
    {
        let cc = c.clone();
        ui.on_delete_board(move |id| cc.handle_delete_board(id.to_string()));
    }
    {
        let cc = c.clone();
        ui.on_interest_action(move |a, t| cc.handle_interest_action(a.as_str(), t.as_str()));
    }
    {
        let cc = c.clone();
        ui.on_board_generate(move |t| cc.handle_board_generate(t.to_string()));
    }
    {
        let w = ui.as_weak();
        let cc = c.clone();
        ui.on_board_save(move || {
            if let Some(ui) = w.upgrade() {
                let name = ui.get_board_name_input().to_string();
                let query = ui.get_board_query_input().to_string();
                let lang = ui.get_board_lang_input().to_string();
                let stars = ui.get_board_stars_input().to_string();
                let days = ui.get_board_days_input().to_string();
                let boost = ui.get_board_boost_input().to_string();
                cc.handle_board_save(name, query, lang, stars, days, boost);
            }
        });
    }
    {
        let cc = c.clone();
        ui.on_guide_next(move || cc.guide_next());
    }

    // ---------------- Dialogs & Auth ----------------

    {
        let cc = c.clone();
        ui.on_close_dialog(move |kind| {
            if kind.as_str() == "login" {
                cc.cancel_device_flow();
            }
        });
    }

    {
        let cc = c.clone();
        ui.on_submit_pat(move |t| {
            let tok = t.to_string();
            cc.bg(move |c| async move { c.submit_pat_async(tok).await });
        });
    }

    {
        let cc = c.clone();
        ui.on_start_device(move || {
            cc.bg(|c| async move { c.start_device_flow_async().await });
        });
    }

    {
        let cc = c.clone();
        ui.on_cancel_device(move || {
            cc.cancel_device_flow();
            cc.ui_run(|ui, _| {
                ui.set_login_device_code("".into());
                ui.set_login_device_remaining("".into());
                ui.set_login_status_text("已取消设备码登录".into());
            });
        });
    }

    {
        let cc = c.clone();
        ui.on_consume_handoff(move |h| {
            let input = h.to_string();
            cc.bg(move |c| async move { c.consume_handoff_async(input).await });
        });
    }

    {
        let w = ui.as_weak();
        let cc = c.clone();
        ui.on_submit_review(move || {
            if let Some(ui) = w.upgrade() {
                let rating = ui.get_review_rating();
                let body = ui.get_review_body().to_string();
                cc.bg(move |c| async move { c.submit_review_async(rating, body).await });
            }
        });
    }

    {
        let cc = c.clone();
        ui.on_asset_dialog_action(move |action, id| {
            cc.handle_asset_dialog_action(action.as_str(), id.as_str());
        });
    }

    {
        let cc = c.clone();
        ui.on_confirm_action(move || {
            let pending = { cc.state_guard().pending_confirm.clone() };
            cc.ui_run(|ui, _| ui.set_show_confirm_dialog(false));
            if let Some((key, arg)) = pending {
                cc.bg(move |c| async move { c.run_confirm_action(&key, &arg).await });
            }
        });
    }

    {
        let cc = c.clone();
        ui.on_report_action(move |r| {
            cc.handle_report_action(r.as_str());
        });
    }

    ui.on_dismiss_toast(|| {});
}

fn settings_snapshot(ui: &AppWindow) -> SettingsSnapshot {
    SettingsSnapshot {
        theme_idx: ui.get_settings_theme_idx(),
        accent_color: ui.get_settings_accent_color().to_string(),
        lang_idx: ui.get_settings_lang_idx(),
        threads: ui.get_settings_threads(),
        concurrent: ui.get_settings_concurrent(),
        silent_install: ui.get_settings_silent_install(),
        auto_install: ui.get_settings_auto_install(),
        verify_sha: ui.get_settings_verify_sha(),
        show_archives: ui.get_settings_show_archives(),
        backend_enabled: ui.get_settings_backend_enabled(),
        client_id: ui.get_settings_client_id().to_string(),
        auto_translate: ui.get_settings_auto_translate(),
        libre_url: ui.get_settings_libre_url().to_string(),
        my_email: ui.get_settings_my_email().to_string(),
        privacy_personalization: ui.get_privacy_personalization(),
        privacy_record: ui.get_privacy_record(),
        privacy_auto_ai: ui.get_privacy_auto_ai(),
        ai_base_url: ui.get_ai_base_url().to_string(),
        ai_model: ui.get_ai_model().to_string(),
        ai_api_key: ui.get_ai_api_key().to_string(),
        ai_budget: ui.get_ai_budget_input().to_string(),
        ai_interval: ui.get_ai_interval_input().to_string(),
    }
}

use slint::Model as _;
