//! UI-facing discovery features inspired by xiaogit (MIT):
//! AI Explore, custom tags, local interest profile, privacy controls,
//! onboarding and Agent installation handoff.

use std::collections::{HashMap, HashSet};

use gs_domain::utils::discovery::{
    agent_install_prompt, interest_evidence_with_repos, recommendation_script, sort_projects,
    CustomBoardRule, RankWeights,
};
use gs_domain::{Platform, RepoSummary, SearchSort, Tweaks};
use gs_forge::{AiConfig, AiService};
use slint::ComponentHandle;

use crate::controller::{Controller, SettingsSnapshot};
use crate::models_map::{rc_model, repo_key_of, repos_to_rows, str_model};
use crate::{CustomBoardRow, InterestRow};

impl Controller {
    fn repo_rows(&self, repos: &[RepoSummary]) -> Vec<crate::RepoRow> {
        let st = self.state_guard();
        repos_to_rows(
            repos,
            &self.inner.avatars,
            &st.fav_keys,
            &st.installed_keys,
            &st.update_keys,
        )
    }

    async fn ai_cfg(&self) -> AiConfig {
        let used = self.inner.db.ai_tokens_today().await.unwrap_or(0);
        let t = self.state_guard().tweaks.clone();
        let key = self
            .inner
            .secrets
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .ai_api_key
            .clone()
            .unwrap_or_default();
        AiConfig {
            base_url: t.ai_base_url,
            model: t.ai_model,
            api_key: key,
            daily_budget: t.ai_daily_budget,
            tokens_used_today: used,
            interests: Vec::new(),
            personalization: t.privacy_personalization,
        }
    }

    async fn log_ai_result(&self, task: &str, model: &str, tokens: u32) {
        if tokens > 0 {
            let _ = self.inner.db.log_ai_usage(task, model, tokens).await;
        }
    }

    async fn profile_interests(&self) -> Vec<(String, f64)> {
        let (personal, favs, repos) = {
            let st = self.state_guard();
            (
                st.tweaks.privacy_personalization,
                st.fav_keys.clone(),
                st.repos_by_key.clone(),
            )
        };
        if !personal {
            return Vec::new();
        }
        let Ok(events) = self.inner.db.recent_activity(500).await else {
            return Vec::new();
        };
        let Ok(pinned) = self.inner.db.pinned_tags().await else {
            return Vec::new();
        };
        let Ok(removed) = self.inner.db.removed_interests().await else {
            return Vec::new();
        };
        let Ok(rules) = self.inner.db.ai_rules().await else {
            return Vec::new();
        };
        let liked = HashSet::new();
        let evidence = interest_evidence_with_repos(
            &events,
            &repos,
            &pinned,
            &favs,
            &liked,
            &removed,
            &rules,
            chrono::Utc::now().timestamp_millis(),
            personal,
        );
        evidence.iter().map(|e| (e.tag.clone(), e.score)).collect()
    }

    /// Loads privacy/AI settings, custom boards and interest profile into the UI.
    pub fn init_discovery(&self) {
        self.bg(|c| async move {
            let tweaks = c.state_guard().tweaks.clone();
            let boards = c.inner.db.list_custom_boards().await.unwrap_or_default();
            let seen = c
                .inner
                .db
                .get_kv("onboarding_seen")
                .await
                .unwrap_or(None)
                .unwrap_or_default();
            c.push_discovery_settings(&tweaks);
            c.push_custom_boards(&boards);
            c.push_interest_panel().await;
            if seen != "1" {
                c.ui_run(|ui, _| {
                    ui.set_show_guide_dialog(true);
                    ui.set_guide_step(0);
                });
            }
        });
    }

    pub fn push_discovery_settings(&self, t: &Tweaks) {
        let (personal, record, auto_ai, base, model, budget, interval) = (
            t.privacy_personalization,
            t.privacy_record_activity,
            t.privacy_auto_ai,
            t.ai_base_url.clone(),
            t.ai_model.clone(),
            t.ai_daily_budget.to_string(),
            t.ai_auto_interval.to_string(),
        );
        self.ui_run(move |ui, _| {
            ui.set_privacy_personalization(personal);
            ui.set_privacy_record(record);
            ui.set_privacy_auto_ai(auto_ai);
            ui.set_ai_base_url(base.into());
            ui.set_ai_model(model.into());
            ui.set_ai_budget_input(budget.into());
            ui.set_ai_interval_input(interval.into());
        });
    }

    pub fn push_custom_boards(&self, boards: &[(String, CustomBoardRule)]) {
        let rows: Vec<CustomBoardRow> = boards
            .iter()
            .map(|(id, r)| CustomBoardRow {
                id: id.clone().into(),
                name: r.name.clone().into(),
                query: r.query.clone().into(),
                lang: r.lang.clone().into(),
                stars: r.stars.to_string().into(),
                boost: r.boost.join(", ").into(),
            })
            .collect();
        self.ui_run(move |ui, _| ui.set_home_custom_boards(rc_model(rows)));
    }

    pub async fn push_interest_panel(&self) {
        let Ok(events) = self.inner.db.recent_activity(500).await else {
            return;
        };
        let Ok(pinned) = self.inner.db.pinned_tags().await else {
            return;
        };
        let Ok(removed) = self.inner.db.removed_interests().await else {
            return;
        };
        let Ok(rules) = self.inner.db.ai_rules().await else {
            return;
        };
        let st = self.state_guard();
        let favs = st.fav_keys.clone();
        let repos = st.repos_by_key.clone();
        let personal = st.tweaks.privacy_personalization;
        let is_zh = st.is_zh();
        drop(st);
        let evidence = interest_evidence_with_repos(
            &events,
            &repos,
            &pinned,
            &favs,
            &HashSet::new(),
            &removed,
            &rules,
            chrono::Utc::now().timestamp_millis(),
            personal,
        );
        let rows: Vec<InterestRow> = evidence
            .iter()
            .take(8)
            .map(|e| InterestRow {
                tag: e.tag.clone().into(),
                score: format!("{:.1}", e.score).into(),
                note: if is_zh {
                    "本机兴趣".into()
                } else {
                    "local".into()
                },
            })
            .collect();
        self.ui_run(move |ui, _| ui.set_home_interest_rows(rc_model(rows)));
    }

    pub fn record_discovery_event(&self, repo: &RepoSummary, kind: &str, seconds: u64) {
        let enabled = self.state_guard().tweaks.privacy_record_activity;
        if !enabled {
            return;
        }
        let key = repo_key_of(repo);
        let kind = kind.to_string();
        let tags: Vec<String> = gs_domain::utils::discovery::facets(repo);
        self.bg(move |c| async move {
            let _ = c
                .inner
                .db
                .record_activity(&key, &kind, &tags, seconds)
                .await;
            let (auto, interval) = {
                let t = &c.state_guard().tweaks;
                (
                    t.privacy_auto_ai && t.privacy_personalization,
                    t.ai_auto_interval.max(1),
                )
            };
            if auto {
                let n = c
                    .inner
                    .db
                    .recent_activity(500)
                    .await
                    .unwrap_or_default()
                    .len();
                if n > 0 && n % (interval as usize) == 0 {
                    c.analyze_interests_async(false).await;
                }
            }
        });
    }

    /// Re-ranks home shelves by local interest profile when personalisation is on.
    pub fn personalize_home_shelves(&self) {
        let personal = self.state_guard().tweaks.privacy_personalization;
        if !personal {
            return;
        }
        self.bg(|c| async move {
            let interests = c.profile_interests().await;
            if interests.is_empty() {
                return;
            }
            let (trending, new_rel, popular, hidden) = {
                let st = c.state_guard();
                (
                    st.home_trending.clone(),
                    st.home_new.clone(),
                    st.home_popular.clone(),
                    st.hidden_keys.clone(),
                )
            };
            let mut history = Vec::new();
            if let Ok(events) = c.inner.db.recent_activity(200).await {
                for e in events {
                    if !history.contains(&e.repo_key) {
                        history.push(e.repo_key);
                    }
                }
            }
            let w = RankWeights::default();
            let rank = |items: Vec<RepoSummary>| {
                sort_projects(items, w, &interests, 0, &history, &[], &[], &hidden)
            };
            let r1 = rank(trending);
            let r2 = rank(new_rel);
            let r3 = rank(popular);
            c.ui_run(move |ui, ctrl| {
                ui.set_home_trending(rc_model(ctrl.repo_rows(&r1)));
                ui.set_home_new_releases(rc_model(ctrl.repo_rows(&r2)));
                ui.set_home_popular(rc_model(ctrl.repo_rows(&r3)));
            });
        });
    }

    /// Handles new privacy/AI setting keys from the unified `setting-changed` bus.
    pub async fn handle_discovery_setting(&self, kind: &str, snap: SettingsSnapshot) {
        match kind {
            "privacy" => {
                {
                    let mut st = self.state_guard();
                    st.tweaks.privacy_personalization = snap.privacy_personalization;
                    st.tweaks.privacy_record_activity = snap.privacy_record;
                    st.tweaks.privacy_auto_ai =
                        snap.privacy_auto_ai && snap.privacy_record && snap.privacy_personalization;
                }
                let t = self.state_guard().tweaks.clone();
                let _ = self.inner.db.save_tweaks(&t).await;
                self.push_discovery_settings(&t);
                self.push_interest_panel().await;
                self.toast_pair("隐私设置已生效", "Privacy settings applied");
            }
            "ai-save" => {
                {
                    let mut st = self.state_guard();
                    st.tweaks.ai_base_url = if snap.ai_base_url.trim().is_empty() {
                        "https://api.deepseek.com".into()
                    } else {
                        snap.ai_base_url.trim().trim_end_matches('/').into()
                    };
                    st.tweaks.ai_model = if snap.ai_model.trim().is_empty() {
                        "deepseek-flash".into()
                    } else {
                        snap.ai_model.trim().into()
                    };
                    st.tweaks.ai_daily_budget = snap
                        .ai_budget
                        .parse::<u32>()
                        .unwrap_or(100_000)
                        .clamp(1, 1_000_000);
                    st.tweaks.ai_auto_interval =
                        snap.ai_interval.parse::<u32>().unwrap_or(20).clamp(5, 100);
                    if !snap.ai_api_key.trim().is_empty() {
                        let mut sec = self.inner.secrets.lock().unwrap_or_else(|e| e.into_inner());
                        sec.ai_api_key = Some(snap.ai_api_key.trim().to_string());
                        let _ = self.inner.vault.save(&sec);
                    }
                }
                let t = self.state_guard().tweaks.clone();
                let _ = self.inner.db.save_tweaks(&t).await;
                let msg = match self.inner.ai.test_connection(&self.ai_cfg().await).await {
                    Ok(reply) => format!("AI 连接正常：{reply} / Connection OK"),
                    Err(e) => format!("已保存，但连接测试失败：{e}"),
                };
                self.ui_run(move |ui, _| ui.set_ai_status(msg.into()));
            }
            "ai-analyze" => self.analyze_interests_async(true).await,
            "ai-export" => {
                let interests = self.profile_interests().await;
                let script = recommendation_script(RankWeights::default(), &interests);
                self.copy_text(script);
                self.toast_pair("推荐脚本已复制", "Recommendation script copied");
            }
            "onboarding" => {
                let _ = self.inner.db.set_kv("onboarding_seen", "0").await;
                self.ui_run(|ui, _| {
                    ui.set_guide_step(0);
                    ui.set_show_guide_dialog(true);
                });
            }
            "clear-personal-data" => {
                let _ = self.inner.db.clear_personal_data().await;
                self.push_custom_boards(&[]);
                self.push_interest_panel().await;
                self.ui_run(|ui, _| {
                    ui.set_home_ai_visible(false);
                    ui.set_home_ai_results(rc_model(Vec::<crate::RepoRow>::new()));
                    ui.set_home_ai_titles(str_model(Vec::<String>::new()));
                });
                self.toast_pair("个人数据已清除", "Personal data cleared");
            }
            _ => {}
        }
    }

    pub fn guide_next(&self) {
        self.ui_run(|ui, ctrl| {
            let next = ui.get_guide_step() + 1;
            if next >= 4 {
                ui.set_show_guide_dialog(false);
                ctrl.bg(|c| async move {
                    let _ = c.inner.db.set_kv("onboarding_seen", "1").await;
                });
                c_personalize(&ctrl);
            } else {
                ui.set_guide_step(next);
            }
        });
    }

    /// Natural-language AI repository exploration.
    pub fn handle_ai_explore(&self, text: String) {
        let req = text.trim().to_string();
        if req.is_empty() {
            self.toast_pair("请先描述想找的项目", "Describe what you want to find first");
            return;
        }
        let is_zh = self.state_guard().is_zh();
        self.ui_run(move |ui, _| {
            ui.set_home_ai_busy(true);
            ui.set_home_ai_visible(true);
            ui.set_home_ai_status(
                if is_zh {
                    "分析中…"
                } else {
                    "Analyzing…"
                }
                .into(),
            );
        });
        self.bg(move |c| async move {
            let mut cfg = c.ai_cfg().await;
            cfg.interests = c
                .profile_interests()
                .await
                .into_iter()
                .map(|(t, _)| t)
                .collect();
            let keywords = match c.inner.ai.extract_keywords(&cfg, &req).await {
                Ok(k) => k,
                Err(e) => {
                    c.ui_run(move |ui, _| {
                        ui.set_home_ai_busy(false);
                        ui.set_home_ai_status(e.to_string().into());
                    });
                    return;
                }
            };
            let platform = match Platform::current() {
                Platform::Windows => Some(Platform::Windows),
                Platform::Macos => Some(Platform::Macos),
                Platform::Linux => Some(Platform::Linux),
                Platform::Android => Some(Platform::Android),
                _ => None,
            };
            let (found, _, _) = c
                .inner
                .github
                .search(&keywords, SearchSort::Stars, platform, 1, 30, None)
                .await
                .unwrap_or((Vec::new(), false, 0));
            if found.is_empty() {
                c.ui_run(move |ui, _| {
                    ui.set_home_ai_busy(false);
                    ui.set_home_ai_status("未找到候选项目 / No candidates found".into());
                });
                return;
            }
            let candidates: Vec<(usize, String, u64, String)> = found
                .iter()
                .take(30)
                .enumerate()
                .map(|(i, r)| (i, r.full_name.clone(), r.stars, r.description.clone()))
                .collect();
            let (picks, tokens) = match c.inner.ai.select_repos(&cfg, &req, &candidates).await {
                Ok(v) => v,
                Err(e) => {
                    c.ui_run(move |ui, _| {
                        ui.set_home_ai_busy(false);
                        ui.set_home_ai_status(e.to_string().into());
                    });
                    return;
                }
            };
            c.log_ai_result("explore", &cfg.model, tokens).await;
            let mut repos = Vec::new();
            let mut titles = Vec::new();
            for p in picks {
                if let Some(r) = found.get(p.index) {
                    repos.push(r.clone());
                    titles.push(p.title);
                }
            }
            let status = format!("{} · {} → {}", keywords, found.len(), repos.len());
            c.ui_run(move |ui, ctrl| {
                ui.set_home_ai_results(rc_model(ctrl.repo_rows(&repos)));
                ui.set_home_ai_titles(str_model(titles));
                ui.set_home_ai_status(status.into());
                ui.set_home_ai_busy(false);
            });
        });
    }

    pub fn handle_ai_clear(&self) {
        self.ui_run(|ui, _| {
            ui.set_home_ai_visible(false);
            ui.set_home_ai_results(rc_model(Vec::<crate::RepoRow>::new()));
            ui.set_home_ai_titles(str_model(Vec::<String>::new()));
            ui.set_home_ai_status("".into());
        });
    }

    pub fn handle_board_generate(&self, description: String) {
        let text = description.trim().to_string();
        if text.is_empty() {
            self.toast_pair("请先描述标签需求", "Describe your tag first");
            return;
        }
        self.ui_run(|ui, _| ui.set_board_generating(true));
        self.bg(move |c| async move {
            let cfg = c.ai_cfg().await;
            match c.inner.ai.generate_board_rule(&cfg, &text).await {
                Ok((rule, tokens)) => {
                    c.log_ai_result("board", &cfg.model, tokens).await;
                    c.ui_run(move |ui, _| {
                        ui.set_board_name_input(rule.name.clone().into());
                        ui.set_board_query_input(rule.query.clone().into());
                        ui.set_board_lang_input(rule.lang.clone().into());
                        ui.set_board_stars_input(rule.stars.to_string().into());
                        ui.set_board_days_input(rule.days.to_string().into());
                        ui.set_board_boost_input(rule.boost.join(", ").into());
                        ui.set_board_status_text("已生成规则，确认后保存 / Rule generated".into());
                        ui.set_board_generating(false);
                    });
                }
                Err(e) => {
                    let msg = e.to_string();
                    c.ui_run(move |ui, _| {
                        ui.set_board_status_text(msg.into());
                        ui.set_board_generating(false);
                    });
                }
            }
        });
    }

    pub fn handle_board_save(
        &self,
        name: String,
        query: String,
        lang: String,
        stars: String,
        days: String,
        boost: String,
    ) {
        let rule = CustomBoardRule {
            name,
            query,
            lang,
            days: days.parse::<u32>().unwrap_or(0),
            stars: stars.parse::<u64>().unwrap_or(0),
            popularity: 60,
            boost: boost
                .split([',', '，', '、'])
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect(),
        }
        .sanitize();
        if rule.name.is_empty() {
            self.toast_pair("请填写标签名称", "Please enter a tag name");
            return;
        }
        self.bg(move |c| async move {
            let id = uuid::Uuid::new_v4().to_string();
            let _ = c.inner.db.save_custom_board(&id, &rule).await;
            let boards = c.inner.db.list_custom_boards().await.unwrap_or_default();
            c.push_custom_boards(&boards);
            c.ui_run(|ui, _| ui.set_show_board_dialog(false));
            c.toast_pair("自定义标签已保存", "Custom tag saved");
        });
    }

    pub fn handle_select_board(&self, id: String) {
        self.bg(move |c| async move {
            let boards = c.inner.db.list_custom_boards().await.unwrap_or_default();
            let Some((_, rule)) = boards.into_iter().find(|(i, _)| i == &id) else {
                return;
            };
            let q = rule.search_query(chrono::Utc::now().timestamp_millis());
            let platform = match Platform::current() {
                Platform::Windows => Some(Platform::Windows),
                Platform::Macos => Some(Platform::Macos),
                Platform::Linux => Some(Platform::Linux),
                Platform::Android => Some(Platform::Android),
                _ => None,
            };
            let (found, _, _) = c
                .inner
                .github
                .search(&q, SearchSort::Stars, platform, 1, 50, None)
                .await
                .unwrap_or((Vec::new(), false, 0));
            let ranked = rule.rank(found);
            c.ui_run(move |ui, ctrl| {
                ui.set_home_topic_title(rule.name.clone().into());
                ui.set_home_topic_repos(rc_model(ctrl.repo_rows(&ranked)));
                ui.set_page(0);
            });
        });
    }

    pub fn handle_delete_board(&self, id: String) {
        self.bg(move |c| async move {
            let _ = c.inner.db.delete_custom_board(&id).await;
            let boards = c.inner.db.list_custom_boards().await.unwrap_or_default();
            c.push_custom_boards(&boards);
            c.toast_pair("标签已删除", "Tag deleted");
        });
    }

    pub fn handle_interest_action(&self, action: &str, tag: &str) {
        let tag = tag.to_string();
        let act = action.to_string();
        self.bg(move |c| async move {
            if act == "remove" {
                let _ = c.inner.db.remove_interest(&tag).await;
            } else if act == "restore" {
                let _ = c.inner.db.restore_interest(&tag).await;
            } else if act == "pin" {
                let _ = c.inner.db.add_pinned_tag(&tag).await;
            }
            c.push_interest_panel().await;
        });
    }

    pub async fn analyze_interests_async(&self, manual: bool) {
        let cfg = self.ai_cfg().await;
        if cfg.api_key.is_empty() {
            if manual {
                self.toast_pair("请先配置 AI API Key", "Configure an AI API key first");
            }
            return;
        }
        let Ok(events) = self.inner.db.recent_activity(100).await else {
            return;
        };
        let repos = self.state_guard().repos_by_key.clone();
        let mut summary: HashMap<String, serde_json::Value> = HashMap::new();
        for ev in events.iter().rev().take(100) {
            let tag = repos
                .get(&ev.repo_key)
                .and_then(gs_domain::utils::discovery::main_topic)
                .or_else(|| ev.tags.first().cloned());
            let Some(tag) = tag else { continue };
            let counts = summary
                .entry(tag)
                .or_insert_with(|| serde_json::json!({}))
                .as_object_mut()
                .unwrap();
            let k = ev.event_type.clone();
            let next = counts.get(&k).and_then(|v| v.as_u64()).unwrap_or(0) + 1;
            counts.insert(k, serde_json::json!(next));
        }
        if summary.is_empty() {
            if manual {
                self.toast_pair("暂无足够的兴趣依据", "Not enough activity yet");
            }
            return;
        }
        let val = serde_json::Value::Object(summary.into_iter().collect());
        match self.inner.ai.analyze_activity(&cfg, &val).await {
            Ok((rules, tokens)) => {
                let _ = self.inner.db.save_ai_rules(&rules).await;
                self.log_ai_result("analyze", &cfg.model, tokens).await;
                self.push_interest_panel().await;
                if manual {
                    self.toast_pair("兴趣画像已更新", "Interest profile updated");
                }
            }
            Err(e) => {
                if manual {
                    self.toast_pair(
                        &format!("分析未完成：{e}"),
                        &format!("Analysis failed: {e}"),
                    );
                }
            }
        }
    }

    pub fn handle_ai_explain(&self, key: String) {
        let repo = self.state_guard().repos_by_key.get(&key).cloned();
        let Some(repo) = repo else { return };
        let is_zh = self.state_guard().is_zh();
        self.ui_run(move |ui, _| {
            ui.set_detail_ai_explain_busy(true);
            ui.set_detail_ai_explain_text(
                if is_zh {
                    "解读中…"
                } else {
                    "Explaining…"
                }
                .into(),
            );
        });
        self.bg(move |c| async move {
            let cfg = c.ai_cfg().await;
            match c.inner.ai.explain_repo(&cfg, &repo).await {
                Ok((text, tokens)) => {
                    c.log_ai_result("explain", &cfg.model, tokens).await;
                    c.ui_run(move |ui, _| {
                        ui.set_detail_ai_explain_text(text.into());
                        ui.set_detail_ai_explain_busy(false);
                    });
                }
                Err(e) => {
                    let msg = e.to_string();
                    c.ui_run(move |ui, _| {
                        ui.set_detail_ai_explain_text(msg.into());
                        ui.set_detail_ai_explain_busy(false);
                    });
                }
            }
        });
    }

    pub fn handle_share_agent(&self, key: String) {
        let repo = self.state_guard().repos_by_key.get(&key).cloned();
        let Some(repo) = repo else { return };
        let is_zh = self.state_guard().is_zh();
        let prompt = agent_install_prompt(&repo.html_url, is_zh);
        self.copy_text(prompt);
        self.toast_pair(
            "已复制仓库地址与 Agent 安装提示词",
            "Copied repo URL and Agent install prompt",
        );
    }

    pub fn handle_auto_ai_activity(&self, events: usize) {
        let st = self.state_guard();
        if !st.tweaks.privacy_auto_ai
            || !st.tweaks.privacy_record_activity
            || !st.tweaks.privacy_personalization
        {
            return;
        }
        let interval = st.tweaks.ai_auto_interval.max(5) as usize;
        drop(st);
        if events > 0 && events % interval == 0 {
            self.bg(|c| async move { c.analyze_interests_async(false).await });
        }
    }
}

fn c_personalize(ctrl: &Controller) {
    ctrl.personalize_home_shelves();
}
