<div align="center">

<img src="assets/icon_preview_512.png" width="128" alt="GitHub Store 图标" />

# GitHub Store — Pure Rust Edition 🦀

**100% 纯 Rust 重写的跨平台开源应用商店**（致敬并重写原 [GitHub Store / 现 Komi Store](https://github.com/komi-store/komi-store)）

原生 **Rust + Slint** 图形界面（零 Kotlin、零 JVM、零 Electron / WebView），支持 **Windows / macOS / Linux / Android**。

[![CI & Release](https://github.com/tanle-mtr/github-store/actions/workflows/build.yml/badge.svg)](https://github.com/tanle-mtr/github-store/actions/workflows/build.yml)
[![Latest Release](https://img.shields.io/github/v/release/tanle-mtr/github-store?display_name=tag&color=6750A4)](https://github.com/tanle-mtr/github-store/releases/latest)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue)](LICENSE)
[![Pure Rust](https://img.shields.io/badge/100%25-Pure%20Rust-orange?logo=rust)](https://www.rust-lang.org/)

[⬇️ 下载最新发行版](https://github.com/tanle-mtr/github-store/releases/latest) · [✨ 功能亮点](#-核心亮点) · [🌐 自动翻译](#-详情自动翻译免费) · [☕ 赞助支持](#-赞助与支持作者)

</div>

---

## 📸 实机运行截图

| 发现首页（多专区货架） | 搜索开源应用 |
|---|---|
| ![发现首页](screenshots/home.png) | ![搜索](screenshots/search.png) |

| 详情 README（支持自动翻译为系统语言） | 全部版本与安装包浏览 |
|---|---|
| ![详情 README](screenshots/details_readme.png) | ![全部版本](screenshots/details_releases.png) |

| 登录（Token 权限已自动预选） | 256 线程与主题设置 | 应用内赞赏弹窗 |
|---|---|---|
| ![预选权限登录](screenshots/login_dialog.png) | ![256线程设置](screenshots/settings_256.png) | ![赞赏码](screenshots/donate_qr.png) |

---

## ✨ 核心亮点

| 特性 | 说明 |
|---|---|
| **🖥️ 正式安装包 & 专属图标** | 全新品牌图标（紫靛商店雨棚 + 下载包 + Git 分支），内嵌 exe、任务栏、安装包与全平台启动器；Windows 提供中文 NSIS 安装包（免管理员权限安装、开始菜单/桌面快捷方式、完整卸载程序） |
| **🔄 应用内自动更新** | 启动自动静默检查本软件 GitHub 新版本（支持忽略指定版本），一键镜像加速下载安装包、SHA-256 校验、自动安装并重启新版应用 |
| **🏠 发现页精准推荐** | 默认锁定当前系统芯片（Windows 默认只推荐带 Windows 安装包的软件），全局跨货架严格去重（一个仓库全页最多出现一次），点击刷新轮换新精选页码 |
| **100% 纯 Rust 全栈** | 领域模型、多源 HTTP 客户端、AES-256-GCM 加密令牌保险柜、SQLite 持久层、多线程下载引擎、跨平台安装器、Slint 原生 GUI 全部为 Rust，编译为单一原生可执行文件 |
| **🌐 详情自动翻译（免费）** | 自动识别系统语言，将 README 与更新日志自动翻译为目标语言；Bing 免费通道（国内直连）优先、MyMemory 官方免费 API 兜底、支持自定义 LibreTranslate；支持一键切换原文/译文与本地缓存 |
| **⚡ 最高 256 线程下载** | 单任务下载线程数 **1–256** 可调（滑块 + 4/8/16/32/64/128/256 快捷预设），自适应分块；专用无总超时 HTTP 客户端（连接池容量 256） |
| **断点续传与镜像容灾** | `.gsparts` 分块进度落盘（**跨重启断点续传**）、暂停/恢复/取消秒级响应、镜像自动测速与失败回退直连、SHA-256 自动校验 |
| **🔑 API 授权链接已选好权限** | 内置带 `scopes` 参数的 GitHub 官方 Token 生成链接，打开页面权限已自动勾选；OAuth 链接同样预填 `scope`；另支持 Device Flow 自动轮询登录 |
| **多源 Forge 支持** | GitHub（官方目录加速后端 + GitHub REST API 双通道自动回退）、Codeberg、任意自建 Forgejo/Gitea 实例；`RepoIdCodec` 兼容上游外部源编码 |
| **原版核心算法精准移植** | `AssetPlatform`、`AssetArchitectureMatcher`、`AssetSelector`、`VersionMath`（SemVer / CalVer / 预发布 / 哈希尾缀）、`ReleaseLines`（Monorepo 版本线）、`AssetVariant` 变体指纹、`AssetOwnership`（应用改名检测）、`UpdateVerdict` |
| **智能安装与更新管理** | Windows `.exe`（NSIS/Inno 静默参数）/`.msi`（`msiexec`）/便携 ZIP 防 Zip Slip 解压 + 开始菜单快捷方式 + 注册表卸载；macOS `.dmg/.pkg/.app`；Linux `.AppImage`（自动生成 `.desktop`）/`.deb`；Android APK 安装 Intent |
| **完整商店体验** | 趋势/新发布/热门/五大主题专区、搜索（历史 + 热门词 + URL 直解 + 正则筛选）、Markdown 块级渲染与异步图片加载、版本资产浏览器、评论评分（上游契约）、收藏夹、自定义合集、最近浏览、Starred 同步导入、开发者主页、本机软件扫描匹配、Material 3 深浅色 / AMOLED 主题与中英双语 |

---

## 🤖 AI 探索与本机兴趣画像（v1.2.0）

融合 [小Git书 · RED.git](https://github.com/bigww41/xiaogit)（MIT）的发现体验，全部以**纯 Rust + 本机 SQLite**实现，数据默认留在本机，隐私开关即时生效：

| 能力 | 说明 |
| --- | --- |
| **AI 探索** | 在发现页输入「找一款能离线用的笔记工具」，自动提取 GitHub 搜索词 → 拉取候选 → AI 挑出最合适的 ≤10 个项目并附推荐标题 |
| **AI 解读** | 详情页一键生成两三句话的项目定位、适用人群与亮点 |
| **自定义标签 / 热榜** | 点「＋ 新建标签」，用自然语言描述需求让 AI 生成筛选规则（关键词、语言、天数、最低 Star、加权词），也可手动编辑；规则保存在本机，可复用 |
| **兴趣画像** | 基于收藏、深度阅读（≥10 秒）、访问仓库与主动标签，按 **7 天半衰期**计算本机兴趣权重；≥2 个同主题项目或显式收藏才建画像 |
| **个性化排序** | 将兴趣亲和度、人气 log10 与探索奖励加权排序，屏蔽与重复浏览自动降权 |
| **隐私与数据** | 「设置 → 隐私与数据」提供个性化推荐 / 记录浏览行为 / 自动 AI 行为分析三个独立开关，支持一键清除全部个人数据、重看新手引导；关闭记录后不再新增行为采集 |
| **AI 模型连接** | 默认 DeepSeek（`deepseek-flash`），兼容任意 OpenAI `/chat/completions` 接口；密钥以 **AES-256-GCM** 加密保存在本机保险柜，支持每日 Token 预算与自动分析间隔；失败自动降级本地排序 |
| **分享给 Agent** | 详情页复制仓库地址与「安装并验证」的 Agent 提示词，可直接交给 WorkBuddy / Claude Code 等执行 |

> 手动 AI 探索、解读与自然语言生成标签始终可用；自动 AI 行为分析默认关闭，需同时开启「个性化推荐 + 记录浏览行为」后才生效，且只发送标签互动计数摘要，不发送原始浏览日志或密钥。

## 🌐 详情自动翻译（免费）

项目详情页会根据**操作系统语言**（通过 `sys-locale` 读取系统区域设置，如 `zh-CN`、`ja-JP`、`en-US`）自动翻译 README 与版本更新日志：

1. **先秒开原文，后无感替换**：打开详情立即显示原始 README，后台以 4 路有序并发逐块翻译，完成后自动切换为译文；随时可点「查看原文 / 查看译文」一键切换。
2. **结构完整保留**：代码块、分割线、图片块不参与翻译，已加载的 README 图片自动对齐到译文相同位置；自动检测源语言，若原文已是系统语言则跳过翻译避免破坏排版。
3. **防串页与本地缓存**：基于会话代次防止慢翻译覆盖新打开的仓库；翻译结果写入 SQLite `translation_cache` 表（45 天滚动清理），再次打开零流量秒显。

### 免费翻译引擎选型（全部实测）

| 引擎 | 是否需要 Key | 国内直连 | 额度与特点 | 角色 |
|---|---|---|---|---|
| **微软 Bing 网页翻译**（`cn.bing.com` `ttranslatev3`） | 无需（应用自动获取 1 小时临时令牌并自动刷新） | ✅ 实测 HTTP 200 | `usedLLM: true` 大模型增强翻译，多段落格式保留，自带源语言检测 | **默认主通道** |
| **MyMemory 官方免费 API**（`api.mymemory.translated.net`） | 无需（填邮箱可提额） | ✅ 实测 HTTP 200 | 匿名约 5,000 字符/天；设置页填入邮箱 `de` 参数后约 **50,000 字符/天** | **自动兜底** |
| **自定义 LibreTranslate** | 视实例而定 | 自建则通 | 在「设置 → 详情自动翻译」填入自建实例地址即可**优先使用** | 用户可选 |
| Google `gtx` 非官方端点 / 公共 LibreTranslate 镜像 | — | ❌ 国内实测连接失败或 403 | 不作为默认，避免用户踩坑 | 未采用 |

> 关闭方式：「设置」→ 关闭「详情自动翻译为系统语言」即可；也可以在详情页随时手动点「翻译 / 重翻」。

---

## 🔑 GitHub API 授权（权限已帮你选好）

不用再对着满屏英文权限列表犯迷糊！应用内「登录」弹窗直接提供：

- **预选权限 Token 生成直链**（点击下方链接直接打开 GitHub 官方页面，已自动勾选权限）：

  👉 **[一键打开已选好权限的 Token 生成页](https://github.com/settings/tokens/new?scopes=repo%2Cread%3Auser%2Cuser%3Aemail%2Cgist&description=GitHub%20Store%20(Rust)%20API%20Token)**

  对应 URL（利用 GitHub 官方支持的 `scopes` 查询参数）：
  ```text
  https://github.com/settings/tokens/new?scopes=repo%2Cread%3Auser%2Cuser%3Aemail%2Cgist&description=GitHub%20Store%20(Rust)%20API%20Token
  ```

  预勾选的权限：
  - `repo`：读取仓库与 Release 资产列表、Starred 同步与导入收藏
  - `read:user`：读取用户资料与头像、开发者主页展示
  - `user:email`：读取用户邮箱（账户身份识别）
  - `gist`：可选扩展能力

  打开页面后**拉到最底部点一次 `Generate token`** 即可，复制生成的 `ghp_...` 粘贴回应用内自动验证登录。
- **OAuth 预填权限链接**：同样自动带上 `scope` 参数。
- **Device Flow 设备码登录**：浏览器输入 8 位验证码授权（权限由 OAuth 应用预设），应用自动轮询完成登录；直连失败自动回退官方后端通道。
- 所有 Token 使用 **AES-256-GCM** 加密保存在本机独立保险柜文件中，绝不上传第三方服务器。

---

## ⬇️ 下载与安装

前往 **[Releases 最新发行版](https://github.com/tanle-mtr/github-store/releases/latest)** 下载：

| 平台 | 发行包 | 安装 / 运行方式 |
|---|---|---|
| **Windows 10 / 11 (x64) — 安装包（强烈推荐）** | `github-store-setup-windows-x86_64.exe` | 中文安装向导，免管理员权限安装到 `%LOCALAPPDATA%\GitHubStore`，自动建快捷方式与卸载项，**支持应用内自动更新** |
| **Windows 10 / 11 (x64) — 便携免安装** | `github-store-windows-x86_64.zip` | 解压后双击 `github-store.exe`（纯 GUI 无黑窗） |
| **macOS (Apple Silicon M 系列)** | `github-store-macos-arm64.dmg` / `.zip` | 打开 DMG 拖入「应用程序」 |
| **macOS (Intel)** | `github-store-macos-x86_64.dmg` / `.zip` | 同上 |
| **Linux (Debian / Ubuntu x64)** | `github-store-linux-x86_64.deb` | `sudo dpkg -i github-store-linux-x86_64.deb` |
| **Linux (通用 x64)** | `github-store-linux-x86_64.tar.gz` | `tar -xzf ... && chmod +x github-store && ./github-store` |
| **Android 8.0+** | `github-store-android-universal.apk` | 包含 `arm64-v8a` 与 `x86_64` 双架构原生库，正式密钥签名 |

**校验下载完整性**：下载 Release 中的 `SHA256SUMS.txt`，在文件所在目录运行 `sha256sum -c SHA256SUMS.txt`（Windows PowerShell 可运行 `Get-FileHash` 对照）。

**首次运行系统提示说明**：
- **Windows SmartScreen**：开源项目未购买商业代码签名证书，如弹出蓝色提示，点击「更多信息」→「仍要运行」即可。
- **macOS Gatekeeper**：应用使用 ad-hoc 签名，如提示无法验证开发者，请在「应用程序」中右键 →「打开」，或运行：
  `xattr -dr com.apple.quarantine "/Applications/GitHub Store.app"`
- **Android**：需在系统设置中允许当前浏览器/文件管理器「安装未知应用」；后续版本使用同一发布密钥签名，可直接覆盖安装升级。

---

## 🔄 应用内自动更新

软件内置了完整的自更新引擎（`crates/gs-app/src/self_update.rs`）：

- **自动检查**：每次启动约 5 秒后自动静默请求 GitHub Releases 最新版本，用移植自原版的 `VersionMath` 语义比较版本号；若有更新自动弹出更新对话框（也可点「忽略此版本」不再提示）。
- **手动检查**：「设置 → 应用内自动更新 → 检查应用更新」随时查看是否有新版本（已是最新版也会给出明确提示）。
- **安装包匹配与加速下载**：自动按当前系统与 CPU 架构挑选最合适资产（Windows 优先 `setup.exe` 安装包，macOS 优先 `.zip` App 包，Linux 优先 `.tar.gz`，Android 选 `.apk`），通过镜像服务自动加速与失败切换，界面实时显示进度百分比。
- **安全校验与无感重启**：自动拉取 `SHA256SUMS.txt` 做 SHA-256 完整性校验（校验不过绝不安装）；随后通过隐藏后台脚本（Windows 用 PowerShell `-EncodedCommand` + `CREATE_NO_WINDOW` 完全无黑窗）在当前进程退出后完成覆盖/静默安装并重启新版应用。

> 💡 **Windows 用户提示**：本版已将 exe 编译为 `windows_subsystem = "windows"`，双击启动**不会再弹出黑色控制台窗口**（命令行带 `--smoke-*` 参数时仍会自动附加到终端打印诊断日志）。建议下载 `setup.exe` 安装包安装到固定目录使用，不要直接在解压软件（Bandizip/WinRAR）的临时文件夹中双击运行 exe。

---

## 🏗️ 工程架构

纯 Rust Cargo Workspace，按职责拆分为六个独立 crate（核心层与平台安装层完全解耦）：

```text
github-store/
├── Cargo.toml                    # Workspace 与统一依赖版本、Release 优化配置（Apache-2.0）
├── .cargo/config.toml            # 跨平台通用 Cargo 配置（无本机绝对路径、不碰系统代理）
├── .github/workflows/build.yml   # 云端测试门禁 + 五端跨平台打包 + Tag 自动发布 Release
├── android/                      # 纯 NativeActivity 安卓壳工程（零 Java/Kotlin 源码）
├── assets/
│   └── donate_qr.png             # 赞赏收款码（内嵌至应用并展示在 README）
├── crates/
│   ├── gs-domain/                # 纯领域层：模型、全部原版匹配/版本/归属算法（含单元测试）
│   ├── gs-forge/                 # 网络层：reqwest + rustls、GitHub/Forgejo、三种登录、镜像测速、translate 免费翻译引擎
│   ├── gs-store/                 # 持久层：rusqlite (bundled)、收藏/合集/已装/下载任务、AES-256-GCM 保险柜、翻译缓存表
│   ├── gs-download/              # 下载引擎：1–256 线程分块并发、.gsparts 续传清单、暂停/恢复/取消、镜像回退、SHA-256
│   ├── gs-install/               # 跨平台安装/启动/卸载/本机扫描/更新检查器（安全标记文件防误删）
│   └── gs-app/                   # 纯 Rust Slint GUI 与 MVVM 控制器（桌面可执行文件 + Android cdylib）
└── screenshots/                  # 实机运行截图
```

### 与原版（Kotlin Multiplatform）模块对照

| 原版模块（KMP） | 本仓库 Rust 实现 |
|---|---|
| `core/domain` (`RepoIdCodec`, `AssetVariant`, `VersionMath`, `UpdateVerdict`…) | `crates/gs-domain/src/utils/*`（算法逐项移植并配测试） |
| `core/data` (Ktor / Room / KSafe / HostToken / Mirror / ExternalMatch) | `crates/gs-forge` + `crates/gs-store`（reqwest + rusqlite + AES-256-GCM vault + 翻译缓存） |
| `feature/home` / `feature/search` | 发现页（4 大货架 + 5 大主题专区 + 公告）、搜索页（后端目录 + GitHub 直连双回退） |
| `feature/details` | 详情页（智能推荐卡、平台切换、正则筛选、**自动翻译 README/日志**、全部版本与资产列表） |
| `feature/apps` / `feature/favourites` / `feature/starred` / `feature/recently-viewed` | 应用库（已安装/可更新/本机软件）、收藏与合集页、Starred 页（含一键导入收藏） |
| `feature/auth` / `feature/dev-profile` | 三通道登录弹窗（预选权限 Token / Device Flow / OAuth+Handoff）、开发者主页 |
| `feature/reviews` | 详情页「评分与评论」标签（完整对齐上游 API 契约与降级策略） |
| `feature/tweaks` | 设置页（主题、下载与 256 线程、自动翻译设置、镜像测速、网络代理、Token 管理、赞赏码与关于） |

---

## 🛠️ 云端编译与本地构建

### 1. GitHub Actions 云端编译与自动发布（推荐，低配置电脑友好）

仓库自带 `.github/workflows/build.yml`：
- 推送代码到 `main` 或提交 PR 时，自动在云端 Ubuntu 运行 `cargo test --workspace --locked` 全量测试 + 免费翻译实测，并并行构建 Windows / macOS ARM64 / macOS Intel / Linux 与 Android 安装包。
- 推送 `v*` 标签时，全部测试通过后自动生成各平台安装包、计算 `SHA256SUMS.txt` 并创建 GitHub Release。

手动触发云端构建：进入 GitHub 仓库的 **Actions → CI & Release → Run workflow**。

### 2. 本地构建（开发者可选）

环境要求：Rust stable（1.85+）。Windows 需 Visual Studio 2022 Build Tools（C++ 负载）；macOS 需 Xcode Command Line Tools；Linux 需安装 `libxkbcommon-dev`、`libwayland-dev`、`libfontconfig1-dev`、`libxcb1-dev` 等开发包（完整列表见 CI 配置）。Windows 下建议在 **Developer PowerShell / Developer Command Prompt** 中执行构建，以便 Cargo 自动找到 MSVC 链接器。

```bash
# 全量单元测试
cargo test --workspace --locked

# 编译 Release 优化版（启用 LTO + strip）
cargo build --release -p github-store
```

### 3. Android 本地打包

仓库内附 `android/` 纯原生壳工程。本地一键脚本 `./scripts/build-android.sh`（需 `ANDROID_HOME`、NDK 与 Android 链接器环境），或直接使用 GitHub Actions 自动产出的已签名 APK。

---

## ⌨️ 命令行参数

| 参数 | 说明 |
|---|---|
| `github-store` | 正常启动图形界面 |
| `github-store --repo owner/name` | 启动后直接打开指定仓库详情页 |
| `github-store --auth-callback <url>` | 处理 `githubstore://auth?handoff=...` OAuth 回调（协议关联自动调用） |
| `github-store --smoke-api` | 无界面运行端到端 API 冒烟测试（目录/搜索/版本/README/镜像/评论/Device Flow/翻译） |
| `github-store --smoke-translate` | 单独实测免费翻译链路（Bing 优先、MyMemory 兜底） |
| `github-store --smoke-ui` | 启动界面并自动巡礼各页面，用于自动化截图与验收 |

---

## 🔒 数据、安全与隐私

- **数据库与缓存目录**：
  - Windows：`%LOCALAPPDATA%\GitHubStore-Rust\`（`store.db` SQLite WAL 数据库、`vault` 加密凭据、头像缓存、日志 `logs\session.log`）
  - macOS：`~/Library/Application Support/GitHubStore-Rust/`
  - Linux：`~/.local/share/GitHubStore-Rust/`（或对应 XDG 数据目录）
- **默认下载目录**：`~/Downloads/GitHubStore/Downloads`（可在「设置」中更改）。
- **凭据加密**：采用 **AES-256-GCM** 认证加密；Token 在 UI 列表中掩码显示，仅在向对应域名的 HTTPS 请求时携带（跨主机重定向与镜像下载自动剥离）。
- **系统代理不动**：应用网络栈默认 `.no_proxy()`，绝不读取或修改操作系统代理设置；只有当你在「设置」中显式开启代理时才使用该代理（支持 HTTP 与 SOCKS5）。
- **下载安全**：便携 ZIP 解压内置路径穿越（Zip Slip）防护；支持 SHA-256 摘要校验。

---

## ☕ 赞助与支持作者

如果这个纯 Rust 应用商店帮你节省了找软件、找安装包和等下载的时间，欢迎微信扫码请作者喝杯咖啡 ☕（作者：**天天 / tanle-mtr**）。

<div align="center">

<img src="assets/donate_qr.png" width="260" alt="微信赞赏码 - 天天" />

**每一份赞赏都是继续打磨开源作品的燃料 ❤️**

</div>

你也可以直接在应用左侧边栏点击「支持作者」查看内嵌高清赞赏码。

---

## 📄 开源协议与致谢

- 本项目基于 **[Apache License 2.0](LICENSE)** 开源。
- 灵感来源与领域核心算法致谢：**[Komi Store（原 GitHub Store）](https://github.com/komi-store/komi-store)**（Copyright RainXchzed and Komi Store contributors，Apache-2.0），详见 [`NOTICE`](NOTICE)。
- 界面框架：[Slint](https://slint.dev/)（使用其 Royalty-free 许可进行桌面/移动应用开发）。
- 免费翻译服务：Microsoft Bing Translator 公共网页端点、MyMemory（使用时请遵守各自服务条款）。
- 免责声明：本软件仅聚合第三方开发者公开发布的 Release 资产，不对第三方软件本身的安全性作担保，下载安装请自行甄别。
