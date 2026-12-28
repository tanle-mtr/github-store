use gs_domain::Language;
use slint::ComponentHandle;
use slint::SharedString;

fn s(zh: &str, en: &str, lang: Language) -> SharedString {
    SharedString::from(if lang == Language::ZhCn { zh } else { en })
}

pub fn apply_strings(ui: &crate::AppWindow, lang: Language) {
    let g = ui.global::<crate::Strings>();
    g.set_app_name(s("GitHub Store", "GitHub Store", lang));
    g.set_app_tagline(s("纯 Rust 开源宝库", "Pure Rust Open Source Store", lang));
    g.set_nav_home(s("发现", "Discover", lang));
    g.set_nav_search(s("搜索", "Search", lang));
    g.set_nav_library(s("应用库", "Apps", lang));
    g.set_nav_fav(s("收藏与合集", "Favourites", lang));
    g.set_nav_starred(s("Starred", "Starred", lang));
    g.set_nav_downloads(s("下载管理", "Downloads", lang));
    g.set_nav_dev(s("开发者主页", "Developer", lang));
    g.set_nav_settings(s("设置", "Tweaks", lang));
    g.set_nav_donate(s("支持作者", "Support Author", lang));
    g.set_login(s("登录 GitHub", "Sign in to GitHub", lang));
    g.set_logout(s("退出登录", "Sign out", lang));
    g.set_not_logged_in(s("未登录", "Not signed in", lang));
    g.set_logged_in_badge(s("已登录", "Signed in", lang));
    g.set_search(s("搜索", "Search", lang));
    g.set_search_hint(s(
        "搜索开源应用、输入 owner/repo 或粘贴仓库链接…",
        "Search apps, owner/repo, or paste a repository URL…",
        lang,
    ));
    g.set_home_search_hint(s(
        "搜索你需要的神器，比如视频播放器、密码管理器…",
        "Find your next favorite app: video player, password manager…",
        lang,
    ));
    g.set_hero_title(s(
        "每一个 GitHub 发布，都是一座应用商店",
        "Every GitHub release is an app store",
        lang,
    ));
    g.set_hero_subtitle(s(
        "直接发现、校验并安装 GitHub / Codeberg 上的开源软件 — 纯 Rust 高速引擎",
        "Discover, verify and install open-source apps from GitHub & Codeberg — powered by Rust",
        lang,
    ));
    g.set_refresh(s("刷新", "Refresh", lang));
    g.set_loading(s("加载中…", "Loading…", lang));
    g.set_load_more(s("加载更多", "Load more", lang));
    g.set_no_more(s("没有更多了", "No more items", lang));
    g.set_empty(s("这里空空如也", "Nothing here yet", lang));
    g.set_empty_hint(s(
        "去「发现」或「搜索」逛逛开源世界吧",
        "Explore Discover or Search to find great open-source apps",
        lang,
    ));
    g.set_all(s("全部", "All", lang));
    g.set_windows(s("Windows", "Windows", lang));
    g.set_macos(s("macOS", "macOS", lang));
    g.set_linux(s("Linux", "Linux", lang));
    g.set_android(s("Android", "Android", lang));
    g.set_ios(s("iOS", "iOS", lang));
    g.set_topic_privacy(s("隐私安全", "Privacy", lang));
    g.set_topic_media(s("影音媒体", "Media", lang));
    g.set_topic_prod(s("效率办公", "Productivity", lang));
    g.set_topic_net(s("网络工具", "Networking", lang));
    g.set_topic_dev(s("开发工具", "Dev Tools", lang));
    g.set_shelf_trending(s("趋势飙升", "Trending", lang));
    g.set_shelf_new(s("新发布精选", "New Releases", lang));
    g.set_shelf_popular(s("口碑热门", "Most Popular", lang));
    g.set_shelf_topic(s("专题精选", "Topic Spotlight", lang));
    g.set_see_all(s("查看全部", "See all", lang));
    g.set_sort_best(s("最佳匹配", "Best match", lang));
    g.set_sort_stars(s("最多 Star", "Most stars", lang));
    g.set_sort_updated(s("最近更新", "Recently updated", lang));
    g.set_sort_downloads(s("最多下载", "Most downloads", lang));
    g.set_search_history(s("搜索历史", "Search history", lang));
    g.set_hot_searches(s("热门关键词", "Trending searches", lang));
    g.set_clear(s("清空", "Clear", lang));
    g.set_source(s("来源", "Source", lang));
    g.set_forge_github(s("GitHub", "GitHub", lang));
    g.set_forge_codeberg(s("Codeberg", "Codeberg", lang));
    g.set_forge_custom(s("自建 Forgejo/Gitea", "Forgejo / Gitea", lang));
    g.set_forge_host_hint(s("例如 git.disroot.org", "e.g. git.disroot.org", lang));
    g.set_tab_installed(s("已安装", "Installed", lang));
    g.set_tab_updates(s("可更新", "Updates", lang));
    g.set_tab_external(s("本机软件", "System apps", lang));
    g.set_check_all_updates(s("检查全部更新", "Check updates", lang));
    g.set_update_all(s("更新全部", "Update all", lang));
    g.set_scan_system(s("扫描本机软件", "Scan system apps", lang));
    g.set_open_apps_dir(s("打开安装目录", "Open apps folder", lang));
    g.set_match_github(s("匹配 GitHub", "Match GitHub", lang));
    g.set_import(s("导入", "Import", lang));
    g.set_launch(s("启动", "Launch", lang));
    g.set_update(s("更新", "Update", lang));
    g.set_uninstall(s("卸载", "Uninstall", lang));
    g.set_forget(s("移除记录", "Forget", lang));
    g.set_details(s("详情", "Details", lang));
    g.set_open_folder(s("打开目录", "Open folder", lang));
    g.set_installed(s("已安装", "Installed", lang));
    g.set_update_available(s("可更新", "Update available", lang));
    g.set_pending_install(s("待确认安装", "Pending install", lang));
    g.set_tab_fav(s("收藏夹", "Favourites", lang));
    g.set_tab_collections(s("合集", "Collections", lang));
    g.set_tab_recent(s("最近浏览", "Recently viewed", lang));
    g.set_tab_hidden(s("已隐藏", "Hidden", lang));
    g.set_new_collection(s("新建合集", "New collection", lang));
    g.set_all_favourites(s("全部收藏", "All favourites", lang));
    g.set_delete_collection(s("删除合集", "Delete collection", lang));
    g.set_starred_hint(s(
        "登录 GitHub 后同步你 Star 过的所有开源项目",
        "Sign in to GitHub to sync all repositories you starred",
        lang,
    ));
    g.set_load_starred(s("同步我的 Starred 仓库", "Sync my Starred repos", lang));
    g.set_import_starred_fav(s("全部导入收藏夹", "Favourite all", lang));
    g.set_pause(s("暂停", "Pause", lang));
    g.set_resume(s("继续", "Resume", lang));
    g.set_cancel(s("取消", "Cancel", lang));
    g.set_retry(s("重试", "Retry", lang));
    g.set_install(s("安装", "Install", lang));
    g.set_download_install(s("下载并安装", "Download & Install", lang));
    g.set_download_only(s("仅下载", "Download", lang));
    g.set_remove(s("移除", "Remove", lang));
    g.set_pause_all(s("全部暂停", "Pause all", lang));
    g.set_resume_all(s("全部继续", "Resume all", lang));
    g.set_clear_finished(s("清空已完成", "Clear finished", lang));
    g.set_back(s("返回", "Back", lang));
    g.set_visit_repo(s("打开仓库主页", "Open repository", lang));
    g.set_copy_link(s("复制链接", "Copy link", lang));
    g.set_hide_repo(s("不再推荐", "Hide", lang));
    g.set_favourite(s("收藏", "Favourite", lang));
    g.set_unfavourite(s("已收藏", "Favourited", lang));
    g.set_choose_asset(s("选择安装包", "Choose asset", lang));
    g.set_recommended_for_you(s("为你智能推荐", "Recommended for you", lang));
    g.set_platform_filter(s("目标平台", "Platform", lang));
    g.set_asset_filter_hint(s(
        "资产筛选正则（如 ^App.*win.*exe$），留空自动匹配",
        "Asset filter regex (e.g. ^App.*win.*exe$), blank for auto",
        lang,
    ));
    g.set_apply(s("应用", "Apply", lang));
    g.set_tab_readme(s("介绍 README", "README", lang));
    g.set_tab_releases(s("全部版本", "Releases", lang));
    g.set_tab_reviews(s("评分与评论", "Reviews", lang));
    g.set_readme_view(s("README", "README", lang));
    g.set_changelog_view(s("版本更新日志", "Release notes", lang));
    g.set_view_license(s("查看开源许可证", "View LICENSE", lang));
    g.set_prerelease(s("预发布", "Pre-release", lang));
    g.set_stable_only(s("只看稳定版", "Stable only", lang));
    g.set_current_platform_only(s("只看本平台", "This platform", lang));
    g.set_write_review(s("写评价", "Write a review", lang));
    g.set_edit_review(s("修改我的评价", "Edit my review", lang));
    g.set_delete_review(s("删除我的评价", "Delete my review", lang));
    g.set_reviews_unavailable(s(
        "评论服务暂时不可用，不影响软件浏览与下载",
        "Reviews service is temporarily unavailable (downloads unaffected)",
        lang,
    ));
    g.set_ratings_count_prefix(s("共", "", lang));
    g.set_ratings_unit(s("条评价", "reviews", lang));
    g.set_dev_reply(s("开发者回复", "Developer reply", lang));
    g.set_report(s("举报", "Report", lang));
    g.set_rating_title(s("发表你的评价", "Rate this app", lang));
    g.set_rating_text_hint(s(
        "分享使用体验（最多 2000 字，可选）",
        "Share your experience (max 2000 chars, optional)",
        lang,
    ));
    g.set_submit(s("提交", "Submit", lang));
    g.set_rating_need_login(s(
        "发表评论需要登录 GitHub 账号（账号需满 30 天）",
        "Sign in to GitHub to review (account must be 30+ days old)",
        lang,
    ));
    g.set_dev_repos(s("开源项目", "Repositories", lang));
    g.set_dev_followers(s("关注者", "Followers", lang));
    g.set_dev_following(s("正在关注", "Following", lang));
    g.set_dev_login_hint(s(
        "输入 GitHub / Codeberg 用户名",
        "GitHub / Codeberg username",
        lang,
    ));
    g.set_dev_query(s("查询开发者", "Look up", lang));
    g.set_dev_empty(s(
        "输入用户名，或从任意应用详情页点击作者名进入",
        "Enter a username, or tap an author name on any app details page",
        lang,
    ));
    g.set_sec_appearance(s("外观与主题", "Appearance & Theme", lang));
    g.set_theme_light(s("浅色", "Light", lang));
    g.set_theme_dark(s("深色", "Dark", lang));
    g.set_theme_amoled(s("AMOLED 纯黑", "AMOLED Black", lang));
    g.set_theme_system(s("跟随系统", "System", lang));
    g.set_accent_label(s("主题强调色", "Accent color", lang));
    g.set_language_label(s("界面语言", "Language", lang));
    g.set_reduce_anim(s("减少动画效果", "Reduce animations", lang));
    g.set_sec_downloads(s("下载与安装", "Downloads & Installation", lang));
    g.set_download_dir(s("下载保存目录", "Download folder", lang));
    g.set_browse(s("浏览…", "Browse…", lang));
    g.set_open(s("打开", "Open", lang));
    g.set_threads_label(s("单任务下载线程数", "Threads per download", lang));
    g.set_concurrency_label(s("同时下载任务数", "Concurrent downloads", lang));
    g.set_silent_install(s(
        "静默安装（支持时自动跳过安装向导）",
        "Silent install (skip installer wizard when supported)",
        lang,
    ));
    g.set_auto_install(s(
        "下载完成后自动开始安装",
        "Automatically install after download",
        lang,
    ));
    g.set_verify_sha(s(
        "SHA-256 哈希自动校验（防篡改）",
        "Verify SHA-256 checksum automatically",
        lang,
    ));
    g.set_show_archives(s(
        "桌面端显示 .zip / .tar.gz 便携压缩包",
        "Show .zip / .tar.gz portable archives on desktop",
        lang,
    ));
    g.set_sec_mirrors(s("GitHub 下载加速镜像", "GitHub Download Mirrors", lang));
    g.set_test_mirrors(s("测速全部镜像", "Test all mirrors", lang));
    g.set_mirror_auto(s("自动选择最快可用镜像", "Auto (fastest reachable)", lang));
    g.set_mirror_direct(s(
        "直连 GitHub（不使用加速镜像）",
        "Direct GitHub (no mirror)",
        lang,
    ));
    g.set_custom_mirror_hint(s(
        "自定义镜像模板，用 {url} 代表原始链接",
        "Custom mirror template with {url} placeholder",
        lang,
    ));
    g.set_add_mirror(s("添加镜像", "Add mirror", lang));
    g.set_sec_network(s("网络与代理", "Network & Proxy", lang));
    g.set_proxy_enable(s(
        "启用自定义网络代理（不影响系统代理）",
        "Enable custom proxy (does not change system proxy)",
        lang,
    ));
    g.set_proxy_hint(s(
        "例如 http://127.0.0.1:7890 或 socks5://127.0.0.1:1080",
        "e.g. http://127.0.0.1:7890 or socks5://127.0.0.1:1080",
        lang,
    ));
    g.set_apply_proxy(s("应用并测试连接", "Apply & test", lang));
    g.set_backend_enable(s(
        "启用官方目录加速后端（首页/分类秒开）",
        "Enable official catalog acceleration backend",
        lang,
    ));
    g.set_sec_auth(s("账号与访问令牌", "Accounts & Access Tokens", lang));
    g.set_host_tokens_title(s(
        "Codeberg / Forgejo 专属 Token",
        "Codeberg / Forgejo tokens",
        lang,
    ));
    g.set_host_hint(s("域名，如 codeberg.org", "Host e.g. codeberg.org", lang));
    g.set_token_hint(s("粘贴访问令牌", "Personal access token", lang));
    g.set_add_token(s("验证并添加", "Validate & add", lang));
    g.set_client_id_label(s("GitHub OAuth Client ID", "GitHub OAuth Client ID", lang));
    g.set_sec_about(s("关于与支持作者", "About & Support", lang));
    g.set_about_body(s("GitHub Store Rust 版 — 基于纯 Rust + Slint 重写的跨平台开源应用商店。致敬 Komi Store（原 GitHub Store）。", "GitHub Store (Rust) — a cross-platform open-source app store rewritten in pure Rust + Slint, inspired by Komi Store (formerly GitHub Store).", lang));
    g.set_donate_title(s("请作者喝杯咖啡", "Buy the author a coffee ☕", lang));
    g.set_donate_body(s("如果这款纯 Rust 版 GitHub Store 为你节省了找软件和等下载的时间，欢迎用微信扫一扫支持天天的开源创作！", "If this pure-Rust GitHub Store saved you time finding and downloading apps, scan with WeChat to support TianTian's open-source work!", lang));
    g.set_view_donate(s("查看赞赏码", "Show QR code", lang));
    g.set_login_title(s("登录 GitHub", "Sign in to GitHub", lang));
    g.set_login_tab_pat(s("Token（权限已选好）", "Token (pre-scoped)", lang));
    g.set_login_tab_device(s("设备码登录", "Device flow", lang));
    g.set_login_tab_oauth(s("OAuth 预填权限", "OAuth (pre-scoped)", lang));
    g.set_pat_desc(s("点击下方按钮打开 GitHub 官方 Token 生成页 — repo、read:user、user:email、gist 权限已自动帮你勾选！登录 GitHub 后只需拉到页面最底部点 Generate token，复制生成的令牌粘贴到下面即可。", "Click the button below to open GitHub's official token page — scopes (repo, read:user, user:email, gist) are ALREADY pre-checked for you! Just click Generate token at the bottom of that page, then paste the token here.", lang));
    g.set_open_prescoped_pat(s(
        "打开已选好权限的生成链接",
        "Open pre-scoped token page",
        lang,
    ));
    g.set_copy_prescoped_url(s("复制链接", "Copy link", lang));
    g.set_or_oauth_url(s(
        "OAuth 网页授权链接（同样已预填权限）：",
        "OAuth authorization link (scopes pre-selected):",
        lang,
    ));
    g.set_open_url(s("打开", "Open", lang));
    g.set_paste_pat_hint(s(
        "粘贴 ghp_ / github_pat_ 开头的令牌",
        "Paste token starting with ghp_ or github_pat_",
        lang,
    ));
    g.set_verify_login(s("验证并登录", "Verify & sign in", lang));
    g.set_device_desc(s("点击「打开授权页」并在 GitHub 页面输入下方验证码（权限已由官方应用预设），完成后此窗口自动登录：", "Click 'Open authorization page' and enter this code on GitHub (permissions pre-set by OAuth app). This window signs in automatically:", lang));
    g.set_start_device(s("获取设备验证码", "Get device code", lang));
    g.set_open_device_page(s("打开 GitHub 授权页", "Open GitHub device page", lang));
    g.set_handoff_hint(s("如果你从网页授权跳转到了 githubstore:// 链接，粘贴完整回调地址或 handoff 参数：", "If your browser redirected to a githubstore:// URL, paste the full callback URL or handoff code:", lang));
    g.set_consume_handoff(s("完成授权兑换", "Complete sign-in", lang));
    g.set_close(s("关闭", "Close", lang));
    g.set_delete(s("删除", "Delete", lang));
    g.set_confirm(s("确定", "Confirm", lang));
    g.set_collection_name_hint(s(
        "输入合集名称，例如「开发必备」",
        "Collection name, e.g. Dev Essentials",
        lang,
    ));
    g.set_create(s("创建", "Create", lang));
    g.set_add_to_collection(s("加入合集", "Add to collection", lang));
    g.set_copy(s("复制", "Copy", lang));
    g.set_auto_translate_details(s(
        "详情自动翻译为系统语言",
        "Auto-translate details to system language",
        lang,
    ));
    g.set_translate_settings(s(
        "详情自动翻译（免费）",
        "Detail Auto-Translation (Free)",
        lang,
    ));
    g.set_translate_target_lang(s("系统目标语言", "System target language", lang));
    g.set_translate_provider_hint(s("免费通道链：Bing 网页翻译（国内直连）→ MyMemory 官方免费 API；填自定义 LibreTranslate 地址可优先使用。已翻译内容自动本地缓存。", "Free chain: Bing Web Translate (direct in CN) -> MyMemory free API. Set a custom LibreTranslate URL to use it first. Results are cached locally.", lang));
    g.set_libre_url_hint(s(
        "自定义 LibreTranslate 地址（可选，例如 https://your-host）",
        "Custom LibreTranslate URL (optional, e.g. https://your-host)",
        lang,
    ));
    g.set_my_email_hint(s(
        "MyMemory 邮箱 de 参数（可选，免费额度 5k → 50k 字符/天）",
        "MyMemory email for quota boost (optional, 5k -> 50k chars/day)",
        lang,
    ));
    g.set_save_translate(s("保存翻译设置", "Save translation settings", lang));
    g.set_retranslate(s("翻译 / 重翻", "Translate / Retry", lang));
    g.set_view_original(s("查看原文", "View original", lang));
    g.set_view_translated(s("查看译文", "View translation", lang));
    g.set_app_update_title(s("应用内自动更新", "App updates", lang));
    g.set_self_update_desc(s("启动时自动检查本软件新版本；发现新版本后一键从 GitHub 下载（支持镜像加速与 SHA-256 校验）并自动安装重启。", "Check for newer releases and install them in-app with mirror acceleration and SHA-256 verification.", lang));
    g.set_check_app_update(s("检查应用更新", "Check for updates", lang));
    g.set_update_now(s("下载并立即更新", "Download & update now", lang));
    g.set_install_and_restart(s("立即安装并重启", "Install & restart", lang));
    g.set_later_remind(s("稍后提醒", "Remind me later", lang));
    g.set_ignore_version(s("忽略此版本", "Ignore this version", lang));
    g.set_view_release_page(s("查看 Release 详情", "View release page", lang));
    g.set_self_update_hint(s(
        "发现适用于你当前系统的新版本安装包（支持镜像加速下载与 SHA-256 完整性校验）：",
        "Found an installer for your OS (mirror accelerated, SHA-256 verified):",
        lang,
    ));
    g.set_ai_explore_title(s("AI 探索", "AI Explore", lang));
    g.set_ai_explore_hint(s(
        "用一句话描述你想找的开源软件…",
        "Describe the open-source app you are looking for…",
        lang,
    ));
    g.set_ai_explore_btn(s("AI 探索", "AI Explore", lang));
    g.set_ai_explore_busy(s("分析中…", "Analyzing…", lang));
    g.set_ai_result_title(s("AI 推荐结果", "AI Picks", lang));
    g.set_ai_clear(s("收起", "Dismiss", lang));
    g.set_custom_board_title(s("自定义标签", "Custom tags", lang));
    g.set_custom_board_new(s("新建标签", "New tag", lang));
    g.set_custom_board_del(s("删除", "Delete", lang));
    g.set_interest_title(s("兴趣画像", "Interest profile", lang));
    g.set_interest_empty(s(
        "还没有足够兴趣数据，浏览或收藏项目后自动生成",
        "Browse or favourite projects to build your local interest profile",
        lang,
    ));
    g.set_interest_remove(s("移除", "Remove", lang));
    g.set_privacy_title(s("隐私与数据", "Privacy & Data", lang));
    g.set_privacy_personalization(s("个性化推荐", "Personalised recommendations", lang));
    g.set_privacy_record(s("记录浏览行为", "Record browsing activity", lang));
    g.set_privacy_auto_ai(s(
        "自动 AI 行为分析",
        "Automatic AI activity analysis",
        lang,
    ));
    g.set_privacy_hint(s("所有数据仅保存在本机 SQLite。关闭记录后停止新增行为采集；关闭个性化后不再按兴趣排序。自动 AI 分析需同时开启前两项，汇总标签发送所选模型。", "All data stays in local SQLite. Turning recording off stops new activity capture; turning personalisation off stops interest-based ranking. Auto AI analysis requires both switches enabled and sends only tag counts to your chosen model.", lang));
    g.set_privacy_clear_data(s("清除全部个人数据", "Clear all personal data", lang));
    g.set_privacy_onboarding(s("重看新手引导", "Replay onboarding", lang));
    g.set_ai_settings_title(s("AI 与智能推荐", "AI & Smart Recommendations", lang));
    g.set_ai_base_url(s(
        "接口地址（OpenAI 兼容）",
        "Endpoint (OpenAI compatible)",
        lang,
    ));
    g.set_ai_model(s("模型名称", "Model name", lang));
    g.set_ai_api_key(s(
        "API Key（加密保存在本机）",
        "API Key (encrypted locally)",
        lang,
    ));
    g.set_ai_budget(s("每日 Token 预算", "Daily token budget", lang));
    g.set_ai_interval(s(
        "每 N 次互动分析一次",
        "Analyse every N interactions",
        lang,
    ));
    g.set_ai_test(s("保存并测试连接", "Save & test connection", lang));
    g.set_ai_analyze(s("立即分析兴趣", "Analyse interests now", lang));
    g.set_ai_export_script(s("导出推荐脚本", "Export recommendation script", lang));
    g.set_ai_settings_hint(s("默认 DeepSeek，可填任意 OpenAI 兼容接口；手动 AI 探索与解读始终可用，密钥不随界面保存明文。", "Defaults to DeepSeek; any OpenAI-compatible endpoint works. Manual AI Explore and Explain are always available. Keys are stored encrypted, never in plaintext UI files.", lang));
    g.set_ai_status(s("AI 状态", "AI status", lang));
    g.set_board_dialog_title(s("新建自定义标签", "New custom tag", lang));
    g.set_board_desc_label(s(
        "用自然语言描述筛选需求",
        "Describe what you want in plain language",
        lang,
    ));
    g.set_board_desc_hint(s(
        "例如：适合离线使用的 Markdown 笔记工具，Rust 编写，Star 500 以上",
        "e.g. Offline Markdown notes written in Rust with 500+ stars",
        lang,
    ));
    g.set_board_ai_generate(s("AI 生成规则", "Generate with AI", lang));
    g.set_board_name(s("标签名称", "Tag name", lang));
    g.set_board_query(s("搜索关键词", "Search keywords", lang));
    g.set_board_lang(s("语言", "Language", lang));
    g.set_board_stars(s("最低 Star", "Min stars", lang));
    g.set_board_days(s("最近天数（0 不限）", "Recent days (0 = any)", lang));
    g.set_board_boost(s(
        "加权词（逗号分隔）",
        "Boost words (comma separated)",
        lang,
    ));
    g.set_board_save(s("保存标签", "Save tag", lang));
    g.set_board_gen_busy(s("生成中…", "Generating…", lang));
    g.set_guide_title(s("欢迎使用 GitHub Store", "Welcome to GitHub Store", lang));
    g.set_guide_1(s("发现页默认只推荐适配你当前系统的软件，点「换一批」获取下一批精选。", "Discover defaults to apps with installers for your OS. Tap Refresh for a fresh curated batch.", lang));
    g.set_guide_2(s(
        "用「AI 探索」一句话描述需求，或点「＋」创建自定义标签与热榜。",
        "Use AI Explore to describe what you need, or tap + to create a custom tag / leaderboard.",
        lang,
    ));
    g.set_guide_3(s("详情页自动翻译 README 为系统语言，支持按平台智能匹配安装包与 256 线程加速下载。", "Details auto-translate READMEs into your system language, with smart asset matching and up to 256-thread downloads.", lang));
    g.set_guide_4(s("在「设置」里可随时调整隐私开关、AI 模型与自动更新；首次安装后即可应用内一键升级。", "Configure privacy switches, AI models and automatic updates in Tweaks. Once installed, future updates happen in-app.", lang));
    g.set_guide_next(s("下一步", "Next", lang));
    g.set_guide_skip(s("跳过", "Skip", lang));
    g.set_guide_done(s("开始使用", "Get started", lang));
    g.set_ai_explain(s("AI 解读", "AI Explain", lang));
    g.set_ai_explain_title(s("AI 项目解读", "AI project overview", lang));
    g.set_ai_explain_busy(s("解读中…", "Explaining…", lang));
    g.set_share_agent(s("分享给 Agent", "Share to Agent", lang));
    g.set_share_agent_copied(s(
        "已复制仓库地址与 Agent 安装提示词",
        "Copied repo URL and Agent install prompt",
        lang,
    ));
}
