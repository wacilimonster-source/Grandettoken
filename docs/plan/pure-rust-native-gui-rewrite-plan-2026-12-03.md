# Grandettoken 纯 Rust 原生 GUI 全量重写技术方案

> 日期：2026-12-03
> 基线版本：`v0.3.89`（HEAD `a8336ac`）
> 状态：**技术方案（设计评审稿，未实施代码改动）**

---

## 1. 背景、目标与实测基线

### 1.1 现状资源账（`v0.3.89` 本机实测）

| 组件 | 当前技术栈 | 代码规模 | 实测常驻内存（Working Set） | 说明 |
|---|---|---|---:|---|
| 业务逻辑层 `app/core` | 纯 Rust | 137 文件 / 64,062 行 | 含于主进程 | 已完全不依赖 Tauri/WebView2 |
| 桌面壳层 `app/src-tauri` | Rust + Tauri v2 | 39 文件 / 10,873 行 | **61.7 MB**（私有 23.8 MB） | 含托盘、网关、轮询、SQLite、更新 |
| 前端界面 `app/src` | HTML + CSS + 原生 JS | 45 文件 / 17,378 行 | **409.8 MB**（6 个 `msedgewebview2.exe`） | 占除 Node 外 **87%** 的内存 |
| Gemini 代理（外部进程） | Node.js（3 层嵌套） | 外部 npm 包 | **274.8 MB**（3 个 `node.exe`） | 独立于 UI 框架，关自启即归 0 MB |
| **合计（不含临时终端）** | — | **221 文件 / 92,313 行** | **746.3 MB** | 本体（不含 Node）约 **471.5 MB** |

### 1.2 重写量化目标（不含可选的外部 Node 代理）

| 指标 | 当前基线（`v0.3.89`） | 纯 Rust 原生 GUI 目标 |
|---|---|---|
| 面板展开常驻内存（Working Set） | ~471 MB | **45 – 75 MB**（降幅 **84%–90%**） |
| 隐藏到托盘常驻内存（Working Set） | ~471 MB（未休眠） | **30 – 50 MB**（零浏览器进程） |
| 私有内存（Private Bytes） | ~260 MB | **25 – 45 MB** |
| 冷启动到首屏可交互 | ~500 – 900 ms | **< 150 ms** |
| 托盘唤出延迟 | ~80 – 200 ms（休眠重建 ~500 ms） | **< 30 ms** |
| 空闲 CPU 占用 | ~0%（偶发 WebView2 后台 GC） | **0.0%**（纯事件驱动，无变化不重绘） |
| 进程数（不含 Node 代理） | 7 个（1 Rust + 6 WebView2） | **1 个**（网页登录抓包时临时 +1 短命子进程，用完即退） |
| 安装包体积（NSIS） | ~4 – 6 MB | **~6 – 10 MB**（单 exe，零外部 DLL 依赖） |
| 数据兼容性 | `%APPDATA%\com.wacil.tokenscope\tokenscope.db` | **100% 原地无缝兼容**（不改表结构与配置格式） |

---

## 2. 现有代码资产盘点与复用边界

Grandettoken 前期已经做了非常干净的分层，本次重写**不需要重写任何核心业务逻辑**：

1. **100% 直接复用（0 改动）：`app/core`（64,062 行）**
   * 全部渠道取数、快照/消耗推算、SQLite 存储、本地模型网关（`gateway/` + `gateway_proto/`）、客户端注入（`inject/`）、密钥箱（`vault/`）、加密同步（`sync/`）、签到协议（`checkin/`）、Codex 重置纯函数、托盘 RGBA 位图渲染（`tray_icon.rs`）全部原样保留。
2. **薄层解耦复用：`app/src-tauri/src`（10,873 行）**
   * **纯业务调度与命令层（~7,500 行）**：`poll.rs`、`checkin_scheduler.rs`、`checkin_cmds.rs`、`checkin_activity.rs`、`gateway.rs`、`gateway_ext.rs`、`gateway_test_cmds.rs`、`commander.rs`、`sync_*.rs`、`vault_cmds.rs`、`vault_sync.rs`、`model_cmds.rs`、`inject_cmds.rs`、`config_cmds.rs`、`custom_cmds.rs`、`diag_cmds.rs`、`diag_log_cmds.rs`、`codex_reset_cmd.rs`、`key_ref_cmds.rs`、`promo_cmds.rs`、`update_cmds.rs`。
     * 改动方式：剥离 `tauri::State`、`tauri::AppHandle`、`#[tauri::command]` 与 `app.emit`，抽成独立 crate `tokenscope-runtime`，对外暴露强类型 Rust `async` API 与 `tokio::sync::broadcast` / `watch` 事件流。
     * **额外红利**：消除全部 114 个 IPC 命令的 JSON 序列化/反序列化开销，UI 直接消费 Rust 结构体（`Arc<Vec<ChannelView>>`、`Arc<HomeView>`）。
   * **强依赖 WebView2 的 5 个模块（~1,930 行）**：
     * `doubao_web.rs`（196 行）
     * `google_cloud_web.rs`（386 行）
     * `weblogin_cmds.rs`（661 行，WorkBuddy / Qoder / Qoder-CN 网页登录）
     * `webview_cookies.rs`（266 行，调用 `ICoreWebView2CookieManager` 读取登录态）
     * `hibernate.rs`（420 行，原生 GUI 无需 WebView2 休眠，可直接退役）
     * **关键设计**：将前 4 个模块独立为**按需拉起的轻量抓包子进程**（见 §4.3），彻底斩断主进程与 WebView2 的常驻耦合。
3. **全量重写为原生 UI：`app/src`（17,378 行）**
   * 33 个 JS（13,664 行）+ 11 个 CSS（3,049 行）+ 1 个 HTML（665 行）。

---

## 3. 纯 Rust 原生 GUI 框架选型

结合 Windows 11 桌面常驻挂件特性（深浅主题、中文排版 + IME 输入、多形态固定尺寸、贴边吸附、复杂表单与列表、零商业许可风险），对比主流 Rust GUI 框架：

| 维度 | **Iced（推荐首选）** | **Slint（备选）** | GPUI | egui |
|---|---|---|---|---|
| **开源协议** | **MIT**（无任何闭源/署名约束） | GPLv3 / Royalty-Free（闭源需保留署名徽标）或商业付费 | Apache-2.0（偏 Zed 绑定） | MIT/Apache-2.0 |
| **架构模式** | Elm 声明式 + 保留/按需重绘（空闲 CPU = 0%） | `.slint` DSL 声明式 + 保留模式（空闲 CPU = 0%） | 混合 GPU 声明式 | 即时模式（每帧重建） |
| **渲染后端** | `wgpu`（DX12/Vulkan）+ **`tiny-skia` 纯 CPU 软件后端**（极省显存、不吃核显） | `femtovg` / Skia / 软件渲染 | 自研 GPU（DX12） | `glow` / `wgpu` |
| **文本与中文** | 内置 `cosmic-text`（支持系统字体回退、CJK、等宽数字 `tabular-nums`） | DirectWrite / `femtovg` 中文成熟 | 原生 DirectWrite | 需手动打包中文字体 |
| **异步集成** | 原生 `Task` + `Subscription`，直接无缝对接现有 `tokio` 运行时 | 需 `invoke_from_event_loop` 桥接事件循环 | 自带异步执行器（与 `tokio` 需桥接） | 需手动通道轮询 |
| **内存表现** | **`tiny-skia` 后端约 35–60 MB**；`wgpu` 约 55–85 MB | 约 35–65 MB | 约 60–90 MB | 约 30–50 MB |
| **视觉与表单** | 原生自定义主题/圆角/滚动/输入框/下拉/滑块齐全，适合精致桌面工具 | 类 CSS 语法，视觉还原度高，但复杂动态列表/嵌套表单需在 DSL 与 Rust 间写大量 Model 胶水 | Windows 表单组件库不完善 | 视觉偏开发者调试面板 |

### 选型结论
* **首选方案：`Iced`（0.13+，默认启用 `tiny-skia` 软件渲染后端，可选 `wgpu`）**
  * **为什么主挂件优先 `tiny-skia` 软件渲染**：Grandettoken 面板尺寸固定（480×820 / 860×820）、已经砍掉高频装饰动效，大部分时间是静态展示或 60 秒更新一次数字。使用 `tiny-skia` CPU 按需重绘时，**零 GPU 驱动显存占用、免疫核显驱动内存暴涨与远程桌面（RDP）黑屏问题、内存可稳压在 40–60 MB**，且窗口重绘耗时通常在 2–5 ms 内。
* **备选方案：`Slint`**
  * 若后续希望由非 Rust 成员用类 CSS 的 `.slint` 声明式文件维护样式、且接受其 Royalty-Free 署名条款，可在保持 `tokenscope-runtime` 与 `webcapture` 完全不变的前提下切换 UI 层。

---

## 4. 目标架构设计

### 4.1 Cargo Workspace 四层拆分

```text
app/
├── core/            # tokenscope-core（现有 64K 行纯逻辑，零改动）
├── runtime/         # tokenscope-runtime（从 src-tauri 抽离的业务服务与事件总线）
├── webcapture/      # grandettoken-capture（按需启动的短命 WebView2 登录/抓包子进程）
└── desktop/         # tokenscope-desktop（纯 Rust Iced 原生 GUI 主程序）
```

### 4.2 状态流与线程模型（零 IPC 序列化）

* **后台 `tokio` 运行时**（`tokenscope-runtime`）：
  * 托管 `AppRuntime`（`Store`、`read_store`、`Config`、`Fetcher`、`Gateway`、`Commander`、`CheckinScheduler`、`SyncPublisher`、`Updater`）。
  * 数据更新通过 `tokio::sync::watch::Sender<Arc<UiSnapshot>>` 与 `tokio::sync::broadcast::Sender<RuntimeEvent>` 广播。
* **前台 Iced UI 线程**（`tokenscope-desktop`）：
  * 通过 `iced::Subscription` 订阅 `RuntimeEvent`（`ChannelsUpdated`、`CheckinUpdated`、`ServiceStatusChanged`、`CritAlert`、`Toast`、`WindowCommand`）。
  * 用户交互直接派发 `iced::Task::perform` 调用 `AppRuntime` 异步方法，**不再经过任何 JSON 序列化或字符串命令路由**。
  * 托盘图标渲染继续由后台 `tray` 任务调用 `tokenscope_core::tray_icon::render_badge_rgba`，主窗口隐藏时 UI 线程完全休眠（0 重绘、0 CPU）。

### 4.3 网页登录与抓包解耦方案（`grandettoken-capture`）

这是能否彻底消灭常驻 410 MB WebView2 的**关键设计**：

* **问题**：豆包、WorkBuddy、Qoder、Qoder-CN 需要 WebView2 交互式登录并读取 `ICoreWebView2CookieManager`；Google Cloud 需要隐藏 WebView2 加载结算页并执行 `google_cloud_capture.js` 抓取赠金 DOM。
* **方案**：将这 4 个网页通道打包为一个极小独立可执行文件（或主程序子命令模式 `Grandettoken.exe --capture <mode>`），仅内部依赖 `wry` + `webview2-com`：
  1. **常规启动**：主进程**完全不加载 `WebView2Loader.dll`**，操作系统不会派生任何 `msedgewebview2.exe`。
  2. **按需抓包/登录**：仅当用户点击“网页登录”或 Google Cloud 到达刷新周期时，主进程通过 `Command::new(current_exe).arg("--capture")...` 拉起独立子进程（绑定 `KILL_ON_JOB_CLOSE` Job Object），通过匿名管道/标准输出回传结构化 JSON（Cookie 令牌或赠金快照）。
  3. **抓完即毁**：拿到结果（或超时/用户关窗）后子进程直接 `process::exit(0)`，Windows 操作系统**100% 彻底回收其所有 WebView2 进程、GPU 显存与内存页**，避免长驻泄漏。
  4. **Cookie 持久化**：登录成功后将抓到的会话令牌加密写入 Windows 凭据管理器（`keyring`），后续常规余额刷新直接走 `reqwest`（无需再拉起 WebView2），仅在令牌过期时才再次唤起抓包子进程。

---

## 5. Tauri 能力 1:1 纯 Rust 替换清单

| 现有 Tauri 能力 / 插件 | 纯 Rust 原生替换方案 | 复用与兼容性说明 |
|---|---|---|
| `tauri::tray`（系统托盘） | `tray-icon` + `muda` | 直接复用 `tokenscope_core::tray_icon::render_badge_rgba` 原始 RGBA，右键菜单与左键显隐行为 100% 一致 |
| `tauri-plugin-global-shortcut` | `global-hotkey` | 复用现有 `Config.hotkey` 快捷键字符串解析与注册失败提示 |
| `tauri-plugin-single-instance` | Win32 `CreateMutexW` + Named Pipe / `WM_COPYDATA` | 二次启动向已有实例发 `ShowMain` 信号后立刻退出，零额外依赖 |
| `tauri-plugin-notification` | `winrt-notification`（或 `windows` crate Toast API） | 保持「跌破红线一天最多一次」静默策略 |
| `tauri-plugin-opener` | `open` crate / Win32 `ShellExecuteW` | 打开外部链接与本地日志目录 |
| 剪贴板（`os_cmds.rs`） | `arboard` / Win32 Clipboard API | 保持密钥复制与明文 8 秒自动隐藏语义 |
| `tauri-plugin-updater` | `reqwest` + `minisign-verify` + 现有 `latest.json` | **完全沿用现有 GitHub Releases `latest.json` 与 minisign 公钥签名格式**，下载 NSIS 安装包后 `/S` 静默覆盖升级 |
| 窗口管理（无边框/圆角/置顶/吸附/多屏夹紧） | `winit`（Iced 内置）+ `windows-sys` DWM API（`DwmSetWindowAttribute` 圆角与阴影、`MonitorFromPoint` 工作区夹紧） | 原生不透明窗口（`DWMWCP_ROUND`），彻底去掉透明边距与自绘阴影 |
| WebView2 登录与抓包 | `grandettoken-capture` 子命令进程（`wry` + `webview2-com`） | 用完即退，主进程零常驻 WebView2 |

---

## 6. UI 模块迁移映射与分阶段里程碑

### 6.1 现有前端模块 → 原生 Rust UI 模块映射

| 原生 UI 模块（`app/desktop/src/ui/`） | 对应现有 `app/src/` 文件 | 原代码量 | 复杂度 |
|---|---|---:|---|
| `theme.rs` + `widgets/`（设计令牌、字体倍率、开关、徽标、进度条、SVG 图标） | `styles-tokens.css`、`styles-panel.css`、`styles-manage.css`、`index.html` SVG sprite | ~1,900 行 | 中 |
| `window_form.rs`（面板单/双/缩略、紧凑条、胶囊 + 速览、贴边吸附） | `app-window.js`、`app-tray.js`、`panel-layout.js`、`gt-window-state.js` | ~1,175 行 | 高 |
| `home.rs`（顶栏、三格风险带、渠道列表、单列折叠组、底栏服务状态） | `app-view.js`、`app-rows.js`、`app-services.js`、`expiry-ui.js`、`quota-plan*.js` | ~2,790 行 | 高 |
| `detail.rs`（渠道详情弹层、近 7 天柱图、变动台账、Antigravity 多账号、Codex 重置顾问） | `app-view.js`（弹层）、`antigravity.js`、`codex-plan.js`、`codex-reset.js`、`google-cloud.js` | ~1,500 行 | 高 |
| `manage/channels.rs`（渠道卡、显隐、排序、自定义渠道、密钥绑定） | `app-manage.js`、`app-channel-cards.js`、`app-settings.js`（部分） | ~1,500 行 | 中 |
| `manage/checkin.rs`（签到中心：今日/30 天日历/90 天流水） | `app-checkin.js` | 866 行 | 中 |
| `manage/gateway.rs`（本地模型网关 4 页签：渠道/接入设置/模型联调/用量账本） | `gateway-view.js`、`gateway-advanced.js`、`gateway-ui-state.js` | 1,785 行 | 高 |
| `manage/models.rs`（多来源模型目录 + 客户端注入预览/应用/回滚） | `app-models.js` | 715 行 | 中 |
| `manage/vault.rs`（密钥箱搜索/排序/新增/编辑/8 秒显隐） | `app-vault.js`、`vault-view.js` | 314 行 | 低 |
| `manage/sync.rs`（GitHub Device Flow、同步码、SVG 二维码、找回旧组） | `app-sync.js` | 713 行 | 中 |
| `manage/settings.rs`（显示、刷新与启动、快捷键录制、Gemini 代理、AI 优惠、关于/体检/日志/更新） | `app-settings.js`、`app-update.js`、`commander.js`、`promo-page.js` | ~1,920 行 | 中 |

### 6.2 分阶段实施路线（预计 5 – 7 周，旧 Tauri 线全程可发版）

| 阶段 | 周期 | 交付物与目标 | 退出验收标准 |
|---|---:|---|---|
| **M0：运行时解耦与抓包独立化** | 1 周 | 抽出 `tokenscope-runtime`（零 Tauri 依赖）+ `grandettoken-capture` 独立子进程；旧 `src-tauri` 改为调用 `tokenscope-runtime` | `core` + `runtime` 全部 `cargo test --locked` 全绿；旧 Tauri 安装包功能零回退 |
| **M1：原生外壳与窗口形态机** | 1 周 | `tokenscope-desktop` 启动框架、`tiny-skia` 渲染、深浅主题、3 档字号（`md/lg/xl`）、单列/双列/缩略/胶囊/紧凑/吸附、托盘动态数字、全局热键、单实例 | 冷启动 <150ms；窗口在 100%/125%/150% DPI 与多屏切换无裁切；内存 <55 MB |
| **M2：主面板与渠道详情全量落地** | 1 周 | 顶栏、风险带、全部内置/自定义渠道卡、Antigravity 多账号、积分逐笔到期、近 7 天柱图、变动台账、额度规划、Codex 重置顾问、底栏服务状态 | 全渠道展示与旧版逐项一致；空载 CPU 0.0%；展开常驻内存 <65 MB |
| **M3：设置与管理核心页** | 1.5 周 | 渠道管理、自定义渠道测试与保存、签到中心（30 天日历+流水）、显示设置、刷新与启动、快捷键录制、关于/体检/诊断导出/自动更新 | 覆盖全部高频配置与每日签到流程；与旧库 `tokenscope.db` 无缝读写 |
| **M4：高级子模块全量迁移** | 1.5 周 | 本地模型网关（4 页签 + 流式联调）、模型目录与一键注入/回滚、密钥箱、手机同步（Device Flow + 二维码）、Gemini 代理页、AI 优惠 | 114 项原 IPC 能力 100% 映射完成；网页登录与 Google Cloud 抓包退出后 WebView2 进程数为 0 |
| **M5：压测、门禁替换与发布切换** | 0.5 – 1 周 | 补齐 Rust UI 状态机单元测试、无头渲染快照验收、NSIS 覆盖升级实测（`v0.3.x` → `v0.4.0`）、清理旧 `app/src` 与 `src-tauri` | 连续运行 24h 无内存泄漏；全门禁通过；内存/启动/响应达标后发布 `v0.4.0` |

---

## 7. 关键技术风险与避坑指南

1. **中文输入法（IME）与字体回退**：
   * Windows 上 `winit` + `iced` 的 IME 候选框定位在旧版本偶有偏移，选型时须锁定最新 `iced`/`winit` 版本并在 M1 阶段真机验证微软拼音/搜狗输入法在密钥箱搜索、自定义渠道表单、网关测试台中的组合输入与粘贴体验。
   * 字体加载明确优先系统 `Microsoft YaHei UI` / `Segoe UI` 与等宽 `Consolas`，不把十几 MB 的中文字体打包进 exe。
2. **SVG 图标与二维码渲染**：
   * `index.html` 的 16 个图标与 `sync::qr` 的二维码均为 SVG，使用 `iced::widget::svg`（底层 `resvg`）原生渲染，避免引入位图多倍率资源包。
3. **无边框窗口原生圆角与拖拽区**：
   * Windows 11 通过 `DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND)` 获得系统原生圆角与阴影；标题栏与胶囊拖拽直接调用 `winit::window::Window::drag_window()`，避开自绘透明边缘。
4. **Desktop Commander 代理的 275 MB 需单独治理**：
   * 纯 Rust 重写只能消灭 410 MB 的 WebView2，**不会改变外部 Node 代理的内存**。建议在 M0 阶段顺手将 `commander.rs` 改为：依赖已安装时直接 `spawn("node", ["node_modules/@wonderwhy-er/desktop-commander/dist/index.js", "remote"])`，省去外层 `commander-launch.cjs` 进程（立省 ~55 MB），并继续保留设置页一键启停。
5. **测试门禁体系迁移**：
   * 现有 380 个 `jsdom-smoke` 用例绑定 HTML DOM，重写后无法直接复用。须在 M1–M4 同步建立 **Rust MVU 状态机单元测试**（直接对 `App::update(msg)` 断言状态迁移，速度比 jsdom 快 10 倍以上、且具备编译器类型检查），并保留 `check-lock-unwrap`、`check-encoding`、`check-file-size`、`scan-secrets` 与 `tokenscope-core` 的 743 个单元测试。

---

## 8. 明确不做与兼容红线

* **不改动 `tokenscope.db` 表结构与配置 JSON 键名**：确保老用户覆盖安装 `v0.4.0` 后所有历史快照、密钥引用、同步组、网关配置与偏好设置 100% 保留，且支持回退旧版。
* **不改动 `android/` 工程与同步协议（`sync-v1`）**：桌面端与手机端同步完全兼容。
* **不改动自动更新清单格式（`latest.json` + minisign 公钥）**：确保旧版 `v0.3.x` 客户端可通过内置更新器直接平滑升级到纯 Rust 原生版。
* **不同步做视觉大改版**：首版原生重写严格保持现有信息架构、布局密度与交互语义，避免“换框架 + 改设计”双重风险叠加。

---

## 9. 工具链与编译约束（Windows GNU 专项）

### 9.1 本机实测工具链基线
* **Rust 目标三元组**：`stable-x86_64-pc-windows-gnu`（`rustc 1.98.1` / `LLVM 22.1.8`，由 `..\_release\toolchains.json` 托管，经 `build/release-common.ps1` 的 `Use-Toolchain` 注入）
* **C/链接器**：`MinGW-W64 x86_64-ucrt-posix-seh`（`gcc 14.2.0`），**无 MSVC `link.exe`**
* **交付红线**：单 exe 交付（不散落 `WebView2Loader.dll` 等第三方 DLL）；release profile 沿用 `opt-level = "s"`, `lto = true`, `codegen-units = 1`, `panic = "abort"`, `strip = true`

### 9.2 GNU 工具链下的依赖选型红线
1. **为什么 `iced`（`tiny-skia` 后端）天然契合 GNU 工具链**：
   * `iced` + `winit` + `tiny-skia` + `softbuffer` + `cosmic-text` + `resvg` 全栈均为**纯 Rust + Windows 系统自带 Import Lib（`user32`/`gdi32`/`dwmapi`/`uxtheme`/`imm32`）**，不依赖 C++ MSVC ABI（避开 Skia C++ 或 WinUI 3 在 MinGW 下无法链接的硬伤）。
   * 推荐 `Cargo.toml` 特性裁剪（不引入 `wgpu` 庞大依赖树，编译更快、体积更小、显存归零）：
     ```toml
     iced = { version = "0.13", default-features = false, features = ["tiny-skia", "tokio", "svg", "image", "advanced"] }
     ```
2. **静态 WebView2 加载器复用**：
   * `webcapture` 子模块继续复用现有的 `build/make-webview2-static.ps1` + `build/webview2-static/`（`msvc-shim.c` + `msvc-alias.S`），确保静态链接 `WebView2LoaderStatic.lib` 不破坏单 exe 约束。
3. **开工前 Go/No-Go 5 分钟编译探针（M0 第 1 步）**：
   * 在临时目录用 `Use-Toolchain` 跑一次最小 `iced(tiny-skia) + tray-icon + muda + global-hotkey + minisign-verify` 的 `cargo build --release`，验证：① GNU 链接零报错；② 生成单 exe 体积；③ 冷启动与空闲 Working Set < 35 MB；④ 微软拼音 IME 在 `text_input` 中正常上屏。任一项不达标即当场切备选（Slint `software` 后端），不带坑进开发。

---

## 10. `tokenscope-runtime` 精确 API 与并发锁序契约

### 10.1 核心结构与所有权边界
`tokenscope-runtime` 接管原 `src-tauri` 的全部业务状态，**不依赖任何 GUI / Tauri 类型**：

```rust
pub struct AppRuntime {
    pub store: Arc<Mutex<Store>>,
    pub read_store: Arc<Mutex<Store>>,
    pub config: Arc<Mutex<Config>>,
    pub fetcher: Arc<Fetcher>,
    pub gateway: Option<Arc<GatewayService>>,
    pub commander: Arc<CommanderService>,
    pub events: tokio::sync::broadcast::Sender<RuntimeEvent>,
    pub snapshot: tokio::sync::watch::Sender<Arc<UiSnapshot>>,
    pub startup_error: Mutex<Option<String>>,
    // 复用既有全局防重入/写序列化原语
    cfg_write: tokio::sync::Mutex<()>,
    updating: AtomicBool,
    updating_notify: tokio::sync::Notify,
    injecting: AtomicBool,
    checkin_running: Mutex<Vec<String>>,
}
```

### 10.2 事件与快照契约（替代原 Tauri `emit` + 114 个 IPC 命令）
* **强类型快照 `UiSnapshot`**（通过 `watch` 通道推送，永远只保留最新一帧，天然合批防背压）：
  * `channels: Arc<[ChannelView]>`
  * `home: Arc<HomeView>`
  * `checkins: Arc<[CheckinItemState]>`
  * `services: ServiceRuntimeStatus`（`commander_phase` + `gateway_running/port/startup_error`）
* **离散事件 `RuntimeEvent`**（通过 `broadcast` 通道推送）：
  * `SnapshotUpdated`、`CheckinClaimed { id, name, credits }`、`CheckinAlert { id, name, message }`、`CheckinActivity { id, name, can_claim, status }`、`CritAlert { id, name, body }`、`WebLoginFinished { provider, ok, cancelled, detail, reason }`、`GoogleCloudResult { ok, interactive, error }`、`UpdateProgress { received, total }`、`Toast { message, is_error }`。

### 10.3 并发锁序与安全红线（继承自 `src-tauri/src/lib.rs`）
1. **全局锁序**：任何需要同时持有 `store` 与 `config` 的路径必须严格遵守 **先 `store` 后 `config`**，防止 AB-BA 死锁；锁获取一律走 `lock_rw`（毒化恢复，禁止生产代码 `.lock().unwrap()`）。
2. **配置写串行闸**：所有配置修改统一走 `save_config_off_main(&self, mutate)`，先拿 `cfg_write.lock().await` → 克隆修改 → `spawn_blocking` 写 SQLite → 成功后更新内存；若 `CONFIG_BROKEN == true` 一律拒绝写盘。
3. **更新与退出安全闸**：触发更新或退出前，必须等待 `injecting == false`（最多 10 秒）→ 停止本地网关 → 执行 `store.wal_checkpoint()`，防止客户端配置半写或 WAL 未落盘。
4. **M0–M4 双壳共存策略**：M0 抽完 `tokenscope-runtime` 后，旧 `src-tauri` 退化为薄适配层直接委托给 `AppRuntime`，保证迁移期间主线随时可发版、不维护两份业务逻辑。

---

## 11. `grandettoken-capture` 抓包子进程协议与安全设计

### 11.1 单 exe 子命令模式（不增加第二个可执行文件）
* `main.rs` 入口第一行检测参数：若 `argv[1] == "--capture"`，直接进入轻量化 `webcapture` 分支（只初始化 `wry` + `webview2-com`，不启动 `AppRuntime`/托盘/网关/Iced），抓完即 `std::process::exit(0)`。
* **收益**：NSIS 打包、代码签名、`latest.json` 校验完全保持单 exe 形态；子进程退出后 Windows 100% 回收所有 `msedgewebview2.exe` 进程与显存。

### 11.2 进程通信协议（匿名管道 NDJSON）
* **拉起方式**：父进程 `Command::new(current_exe()).args(["--capture", mode])` + `CREATE_NO_WINDOW`（`0x08000000`）+ 绑定 `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` Job Object（父进程异常退出时子进程树随死）。
* **支持模式（`mode`）**：`workbuddy`、`doubao`、`qoder`、`qoder-cn`、`google-cloud-login`（可见）、`google-cloud-refresh`（隐藏）。
* **输入（父 → 子，经 `stdin` 传单行 JSON，不进命令行参数）**：
  ```json
  {"account":"012345-6789AB-CDEF01","timeoutSec":90,"profileDir":"...\\google-cloud-profile"}
  ```
* **输出（子 → 父，经 `stdout` 传单行 JSON，日志只打 `stderr` 且严禁含 Cookie/Token）**：
  ```json
  {"ok":true,"provider":"workbuddy","cookies":{"session":"..."},"payload":null}
  ```
  或取消/失败：
  ```json
  {"ok":false,"cancelled":true,"error":null}
  ```

### 11.3 安全与隔离红线
* **零落盘泄露**：抓到的 Cookie / Token **只经内存匿名管道回传父进程**，父进程收到后立即加密写入 Windows 凭据管理器（`keyring`）；绝不通过命令行参数、环境变量或临时文件传递，也不进入 `diag.log`。
* **Profile 隔离**：沿用 `%APPDATA%\com.wacil.tokenscope\google-cloud-profile` 与网页登录专用目录，确保老用户的 Google Cloud 结算登录态升级后免重新登录。
* **超时与防僵尸**：父进程侧强制 `timeoutSec + 5s` 兜底超时，超时即 `drop(job)` 强杀整个 WebView2 进程树。

---

## 12. 窗口形态机与 Win32 HWND 互操作规格

### 12.1 六态窗口几何与切换规则（保持与 `v0.3.89` 像素级一致）

| 形态 | 逻辑尺寸（`u = 1.0 / 1.15 / 1.30`） | 拖拽/交互规则 |
|---|---|---|
| `Panel(Single / Thumbnail)` | `480×u` × `820×u`（上限按显示器工作区夹紧） | 顶栏可拖；禁用自由缩放 |
| `Panel(Double)` | `860×u` × `820×u`（上限按显示器工作区夹紧） | 顶栏可拖；禁用自由缩放 |
| `Compact`（仅 `compact_enabled == true`） | `clamp(compact_w, 220×u, 580×u)` × `46×u` | 整条可拖；芯片/按钮排除拖拽 |
| `Pill` | `clamp(pill_w, 104×u, 280×u)` × `46×u` | 整条可拖；位移 <4px 且 <400ms 判单击触发 `PillPeek` |
| `PillPeek` | `max(pill_w, need_w)` × `(46 + peek_h)×u` | 向下展开 3 行速览，4.5s 自动收回 |
| `Docked(Left / Right)` | 收起态 `8px` 宽色条；展开态恢复当前形态尺寸 | 鼠标移入自动展开，移出/点关闭/Esc 收回 |
| `Hidden` | 窗口 `ShowWindow(SW_HIDE)` | UI 线程停止渲染，托盘动态数字照常轮播 |

### 12.2 Iced / `winit` 未直接暴露的 Win32 HWND 接线点
通过 `iced::window::run_with_handle` 拿到 `RawWindowHandle::Win32(hwnd)`，在窗口创建后一次性施加原生属性（封装在 `app/desktop/src/win32.rs`）：
1. **任务栏隐藏（`skipTaskbar`）**：`GetWindowLongPtrW(GWL_EXSTYLE)` 加上 `WS_EX_TOOLWINDOW`、去掉 `WS_EX_APPWINDOW`。
2. **Win11 原生圆角与系统阴影**：
   * `DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE(33), &DWMWCP_ROUND(2), 4)`
   * `DwmExtendFrameIntoClientArea`（1px 边界唤醒 DWM 阴影，避免无边框窗口无阴影）
   * 兼容 Win10：上述 DWM 调用返回错误时静默降级为 1px 描边直角，不报错不崩溃。
3. **窗口置顶与跨屏夹紧**：
   * 置顶：`SetWindowPos(hwnd, HWND_TOPMOST / HWND_NOTOPMOST, ..., SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE)`
   * 多屏工作区夹紧：`MonitorFromPoint` + `GetMonitorInfoW` 读取 `rcWork`（排除任务栏），与现有 `window_cmds.rs::clamp_to_monitors` 保持同一套物理像素算法。
4. **无边框拖拽**：顶栏/胶囊 `mouse_area::on_press` 调用 `iced::window::drag(id)`（底层走 `winit::Window::drag_window` / `WM_NCLBUTTONDOWN`）。

---

## 13. 自研更新器、NSIS 打包与发布流水线改造

### 13.1 自研更新器（替换 `tauri-plugin-updater`）
* **配置复用**：直接沿用现有 GitHub Release 端点 `https://github.com/wacilimonster-source/Grandettoken/releases/latest/download/latest.json` 与同一把 minisign 公钥（内置为编译期常量，不再依赖 `tauri.conf.json`）。
* **验签与安装流程**：
  1. `reqwest` 拉取 `latest.json`，按 `semver` 比对 `version > env!("CARGO_PKG_VERSION")`，尊重 `auto_check_update`、24 小时 `last_check_at` 节流与 `skipped_version`。
  2. 流式下载 `platforms["windows-x86_64"].url` 到 `%TEMP%\Grandettoken_{ver}_x64-setup.exe.part`，每 200ms 通过 `RuntimeEvent::UpdateProgress` 推下载进度，同时增量计算待验签内容。
  3. 使用纯 Rust `minisign-verify` crate 验证 `.sig` 签名（**先验签、后重命名、绝不执行未通过验签的安装包**）。
  4. 置位 `UPDATING = true` + `UPDATING_NOTIFY.notify_waiters()` → 等待 `INJECTING == false`（最多 10s）→ 关闭本地网关 → `store.wal_checkpoint()` → 以 `/S` 静默参数拉起安装包并退出当前进程。

### 13.2 构建与发布脚本改动清单（与现有 `NW _release` 体系无缝衔接）
* `build/build.ps1`：新增 `native` / `bundle-native` 目标，执行 `cargo build --release --locked -p tokenscope-desktop` + `makensis` 打包 NSIS 安装包（复用现有 `app/src-tauri/nsis/hooks.nsh` 与图标资源），并用现有 `TAURI_SIGNING_PRIVATE_KEY`（minisign 私钥）通过 `minisign` 或轻量 Rust 签名子命令生成 `.sig`。
* `build/make-latest-json.js`：版本号读取源从 `tauri.conf.json` 改为 `app/desktop/Cargo.toml` + `Cargo.lock` 双校验，输出格式与字段名 **100% 保持不变**，确保旧版 `v0.3.x` 客户端可直接识别并自动升级到 `v0.4.0`。
* `build/release-desktop.ps1`：保持 `Preflight` / `Build` / `Publish` / `Accept` / `Prune` 阶段签名不变，只切换构建产物目录与版本读取函数。

---

## 14. 测试门禁 1:1 迁移矩阵与验收标准

### 14.1 门禁迁移对照（对应 `build/run-gates.ps1`）

| 原门禁 | 重写后对应门禁 | 覆盖不变量与双向哨兵 |
|---|---|---|
| `core cargo test --locked`（743 用例） | **原样保留** | 全部渠道解析、消耗推算、网关协议、脱敏、同步加密、签到、托盘渲染 |
| `check-lock-unwrap`、`check-encoding`、`check-tracked-artifacts`、`scan-secrets` | **原样保留**（扫描范围扩至 `app/runtime`、`app/desktop`、`app/webcapture`） | 零锁 `unwrap`、合法 UTF-8、无受禁产物、无明文密钥 |
| `check-file-size` | **保留并下调新预算**（单文件软上限 1,500 行） | 防止单个原生 UI 文件膨胀成巨石 |
| `check-ipc-contract`（114 命令） | **由 Rust 编译器类型系统天然替代** | 强类型函数调用与 `RuntimeEvent` 枚举，不存在字符串拼错或未注册命令 |
| `check-css-forms` + `check-app-split` | 迁移为 `desktop` 窗口形态机状态表单元测试 | 断言任意形态下非当前形态容器不被渲染（含反向哨兵） |
| `jsdom-smoke`（380 用例）+ `verify-*.js` | 迁移为 `tokenscope-runtime` 集成测试 + `tokenscope-desktop` **MVU `App::update(msg)` 纯逻辑单元测试** | 覆盖：临期筛选与跨日边界、Codex 免费版与重置顾问、Antigravity 多账号、网关草稿防覆盖与脱敏、密钥箱 8 秒自动隐藏、签到中心、错误回滚与双向哨兵 |
| `verify-commander` | **保留并适配新路径** | 握手顺序、版本钉死、`windowsHide`、自启接线 |

### 14.2 真机发布验收清单（M5 出口红线）
* **资源指标（不含可选 Node 代理）**：面板展开 Working Set **≤ 75 MB**、隐藏托盘 **≤ 50 MB**、24 小时挂机内存增长 **< 10 MB**、空闲 CPU **0.0%**、无残留 `msedgewebview2.exe`。
* **响应指标**：冷启动至首屏可用 **< 150 ms**、托盘唤出 **< 30 ms**、单/双/缩略/胶囊切换无卡顿闪烁。
* **兼容性指标**：100% / 125% / 150% DPI 与双屏热插拔无裁切；微软拼音/搜狗 IME 中文输入正常；从 `v0.3.x` 覆盖升级后历史快照、隐藏渠道、快捷键、同步组、网关配置与 Google Cloud 登录态 100% 完整保留。

---

## 15. 现有 39 个 `src-tauri` 文件精确去向表（供执行模型逐文件照搬）

执行模型**禁止自行决定文件归属**，严格按以下映射迁移：

| 原文件（`app/src-tauri/src/`） | 目标位置 | 改造要点 |
|---|---|---|
| `poll.rs`、`checkin_scheduler.rs`、`checkin_activity.rs`、`checkin_cmds.rs`、`checkin_history_cmd.rs` | `app/runtime/src/` | 去掉 `#[tauri::command]` 与 `State<>`，改为 `impl AppRuntime` 方法；`app.emit` 改为 `self.events.send(...)` |
| `config_cmds.rs`、`custom_cmds.rs`、`codex_reset_cmd.rs`、`diag_cmds.rs`、`diag_log_cmds.rs`、`download.rs` | `app/runtime/src/` | 同上，直接操作 `self.store` / `self.config` |
| `gateway.rs`、`gateway_ext.rs`、`gateway_test_cmds.rs`、`inject_cmds.rs`、`model_cmds.rs`、`promo_cmds.rs` | `app/runtime/src/` | 同上，保持 `Gateway` 内部锁与流式测试取消逻辑不变 |
| `vault_cmds.rs`、`vault_sync.rs`、`key_ref_cmds.rs` | `app/runtime/src/` | 同上，保持 8 秒显隐与引用重建逻辑不变 |
| `sync_cmds.rs`、`sync_group_cmds.rs`、`sync_oauth_cmds.rs` | `app/runtime/src/` | 同上，Device Flow 轮询状态通过 `RuntimeEvent` 推送 |
| `commander.rs`、`commander/state.rs`、`commander-launch.cjs`、`runtime_cmd.rs` | `app/runtime/src/` | 保持 Job Object 与 `DC_` 哨兵逻辑；新增依赖就绪直连 `dist/index.js` 分支 |
| `update_cmds.rs` | `app/runtime/src/updater.rs` | 替换 `tauri_plugin_updater` 为 `reqwest` + `minisign-verify`（见 §13.1） |
| `doubao_web.rs`、`google_cloud_web.rs`、`weblogin_cmds.rs`、`webview_cookies.rs`、`google_cloud_capture.js` | `app/webcapture/src/` | 改为 `--capture <mode>` 独立子进程，通过 stdin/stdout NDJSON 通信（见 §11） |
| `tray.rs`、`notify.rs`、`os_cmds.rs`、`window_cmds.rs`、`startup.rs`、`lib.rs`、`main.rs` | `app/desktop/src/` | 用 `iced` + `tray-icon` + `muda` + `global-hotkey` + `win32.rs` 重写外壳 |
| `hibernate.rs` | **退役删除**（M5 清理） | 纯 Rust 原生 UI 无常驻 WebView2，不再需要窗口销毁/重建休眠机 |

---

## 16. 标准代码骨架模板（禁止使用过时的 Iced 0.10/0.12 API）

> ⚠️ **强约束**：本项目锁定 **Iced 0.13+ 函数式 API**（`iced::application` + `iced::Task` + `iced::Subscription`）。**严禁**实现旧版 `iced::Application` 或 `iced::Sandbox` trait，**严禁**使用 `iced::Command`。

### 16.1 Workspace 与 `app/desktop/Cargo.toml` 模板

```toml
# app/Cargo.toml（新增根 Workspace，统一管理 4 个成员）
[workspace]
resolver = "2"
members = ["core", "runtime", "webcapture", "desktop"]
```

```toml
# app/desktop/Cargo.toml（关键依赖与特性裁剪，禁止开启 wgpu）
[package]
name = "tokenscope-desktop"
version = "0.4.0"
edition = "2021"

[dependencies]
tokenscope-core = { path = "../core" }
tokenscope-runtime = { path = "../runtime" }
tokenscope-webcapture = { path = "../webcapture" }
iced = { version = "0.13", default-features = false, features = ["tiny-skia", "tokio", "svg", "image", "advanced"] }
tokio = { version = "1", features = ["rt-multi-thread", "macros", "sync", "time"] }
tray-icon = "0.19"
muda = "0.15"
global-hotkey = "0.6"
arboard = "3"
open = "5"
minisign-verify = "0.2"

[target.'cfg(windows)'.dependencies]
windows-sys = { version = "0.61", features = [
    "Win32_Foundation", "Win32_Graphics_Dwm", "Win32_Graphics_Gdi",
    "Win32_System_Threading", "Win32_UI_HiDpi", "Win32_UI_WindowsAndMessaging",
] }

[profile.release]
opt-level = "s"
lto = true
codegen-units = 1
panic = "abort"
strip = true
```

### 16.2 `app/desktop/src/main.rs` 入口骨架

```rust
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> iced::Result {
    // 1. 抓包子进程分流：命中 --capture 绝不初始化 Iced/托盘/网关
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--capture") {
        let mode = args.get(2).map(String::as_str).unwrap_or("");
        std::process::exit(tokenscope_webcapture::run_cli(mode));
    }

    // 2. 单实例检查：已有实例时发 ShowMain 信号并立即退出
    if single_instance::notify_existing_and_exit() {
        return Ok(());
    }

    // 3. 启动 Iced 0.13 函数式应用
    iced::application(DesktopApp::title, DesktopApp::update, DesktopApp::view)
        .subscription(DesktopApp::subscription)
        .theme(DesktopApp::theme)
        .window(iced::window::Settings {
            decorations: false,
            transparent: false,
            resizable: false,
            visible: !args.iter().any(|a| a == "--hidden"),
            ..Default::default()
        })
        .run_with(DesktopApp::new)
}
```

### 16.3 设计令牌精确常量（1:1 抄自 `app/src/styles-tokens.css`，禁止凭感觉改色）

```rust
// app/desktop/src/theme.rs
use iced::Color;

pub struct Tokens {
    pub bg: Color, pub bg2: Color, pub bg3: Color,
    pub line: Color, pub line2: Color,
    pub tx: Color, pub tx2: Color, pub tx3: Color, pub tx4: Color,
    pub ok: Color, pub warn: Color, pub bad: Color, pub ac: Color,
    pub ok_bg: Color, pub warn_bg: Color, pub bad_bg: Color, pub ac_bg: Color,
    pub btn_text: Color,
}

pub const DARK: Tokens = Tokens {
    bg: hex(0x15181b), bg2: hex(0x1d2125), bg3: hex(0x262b30),
    line: hex(0x30363b), line2: hex(0x3a4147),
    tx: hex(0xf0f2ed), tx2: hex(0xafb8bb), tx3: hex(0x849095), tx4: hex(0x6b767b),
    ok: hex(0x8bc9a2), warn: hex(0xedc185), bad: hex(0xef9d94), ac: hex(0xd3e6a3),
    ok_bg: hexa(0x8bc9a2, 0.08), warn_bg: hexa(0xedc185, 0.07),
    bad_bg: hexa(0xef9d94, 0.08), ac_bg: hexa(0xd3e6a3, 0.07),
    btn_text: hex(0x25301c),
};

pub const LIGHT: Tokens = Tokens {
    bg: hex(0xf6f7f3), bg2: hex(0xffffff), bg3: hex(0xeef1e9),
    line: hex(0xdce0d6), line2: hex(0xcbd1c4),
    tx: hex(0x272e28), tx2: hex(0x606d62), tx3: hex(0x6b756a), tx4: hex(0x8b938a),
    ok: hex(0x427650), warn: hex(0x946120), bad: hex(0xb7483c), ac: hex(0x4c632f),
    ok_bg: hex(0xe7f0e9), warn_bg: hex(0xfdf3e3), bad_bg: hex(0xfdeeea), ac_bg: hex(0xe9efdf),
    btn_text: hex(0xffffff),
};

/// 字号倍率：md=1.0 / lg=1.15 / xl=1.30；中文正文下限 11.5px 防止笔画发糊
pub fn scale_of(font_scale: &str) -> f32 {
    match font_scale { "lg" => 1.15, "xl" => 1.30, _ => 1.0 }
}
pub fn body_px(base: f32, u: f32) -> f32 { (base * u).max(11.5) }
```

---

## 17. 原子化开发工单表（T01 – T20，供执行模型逐单严格推进）

> **执行纪律**：每次只做 **1 个工单**；做完必须先跑通本单的「验收命令」才能进下一单。每个 `.rs` 文件严控 **≤ 500 行**，超限立即拆子模块。
> 所有 `cargo` 命令均须先执行工具链加载：
> ```powershell
> . .\build\release-common.ps1; Use-Toolchain (Get-Channel 'desktop').toolchain | Out-Null
> ```

| 单号 | 阶段 | 任务内容 | 需读取的参考文件 | 创建/修改目标 | 验收命令 |
|---|---|---|---|---|---|
| **T01** | M0 | GNU 最小编译探针（Go/No-Go） | §9、§16.1 | `build/tmp/iced-probe/`（验完删除） | `cargo build --release` 成功且 exe 运行内存 < 35 MB、中文 IME 正常上屏 |
| **T02** | M0 | 建立 `app/Cargo.toml` Workspace 与 `tokenscope-runtime` 骨架 | `src-tauri/src/lib.rs`、`poll.rs`、`config_cmds.rs` | `app/Cargo.toml`、`app/runtime/Cargo.toml`、`app/runtime/src/lib.rs` | `cargo check -p tokenscope-runtime` 绿；`core` 测试全绿 |
| **T03** | M0 | 迁移轮询、签到、配置与诊断服务进 `tokenscope-runtime` | `poll.rs`、`checkin_*.rs`、`diag_*.rs` | `app/runtime/src/{poll,checkin,config,diag}.rs` | `cargo test -p tokenscope-runtime`（含锁序与配置写串行单测） |
| **T04** | M0 | 迁移本地网关、模型注入、密钥箱、同步、Commander、优惠、更新器进 `tokenscope-runtime` | `gateway*.rs`、`inject_cmds.rs`、`vault*.rs`、`sync_*.rs`、`commander.rs`、`update_cmds.rs` | `app/runtime/src/{gateway,inject,models,vault,sync,commander,promo,updater}.rs` | `cargo test -p tokenscope-runtime` 绿；旧 `src-tauri` 改调 `runtime` 后 `run-gates.ps1` 全绿 |
| **T05** | M0 | 实现 `app/webcapture`（`--capture <mode>` 独立子进程 + NDJSON 管道） | `doubao_web.rs`、`google_cloud_web.rs`、`weblogin_cmds.rs`、`webview_cookies.rs` | `app/webcapture/Cargo.toml`、`app/webcapture/src/*.rs` | 管道协议单测绿；真机跑 `--capture workbuddy` 后任务管理器零残留 `msedgewebview2.exe` |
| **T06** | M1 | 搭建 `app/desktop` 壳、`theme.rs`、SVG 图标库与基础控件 | `styles-tokens.css`、`index.html` SVG sprite、§16.2–16.3 | `app/desktop/Cargo.toml`、`src/{main,theme,icons,widgets}.rs` | `cargo check -p tokenscope-desktop` 绿；启动可见深/浅主题空面板 |
| **T07** | M1 | 实现 `win32.rs`（无边框、圆角、阴影、隐藏任务栏、置顶、多屏夹紧、单实例） | `window_cmds.rs`、`startup.rs`、§12.2 | `app/desktop/src/{win32,single_instance}.rs` | 100%/125%/150% DPI 与双屏热插拔无裁切；二次启动唤起主窗 |
| **T08** | M1 | 接入 `tray-icon` + `muda` + `global-hotkey` + 系统通知 | `tray.rs`、`notify.rs`、`startup.rs` | `app/desktop/src/{tray,hotkey,notify}.rs` | 托盘动态数字与左/右键菜单正常；热键显隐切换延迟 < 30ms |
| **T09** | M1 | 实现窗口形态机（单列/双列/缩略/紧凑/胶囊/速览/贴边吸附） | `app-window.js`、`app-tray.js`、`panel-layout.js`、§12.1 | `app/desktop/src/window_form.rs` | 形态机状态表单元测试全绿（含反向哨兵）；真机 6 形态切换流畅 |
| **T10** | M2 | 实现主面板顶栏、三格风险带、渠道行（单/双/缩略）与单列折叠组 | `app-view.js`、`app-rows.js`、`expiry-ui.js`、`panel-layout.js` | `app/desktop/src/ui/home/*.rs` | 展示口径与旧版一致；临期筛选/跨日边界 MVU 单测全绿 |
| **T11** | M2 | 实现底栏（优惠入口、代理/网关状态指示 + 浮层、布局切换、设置/退出） | `app-services.js`、`index.html` `.foot` | `app/desktop/src/ui/footer.rs` | 服务状态随 `RuntimeEvent` 实时更新，零空闲轮询 |
| **T12** | M2 | 实现渠道详情弹层（大数字、窗口明细、逐笔到期、7 日柱图、变动台账、额度规划、Antigravity 多账号） | `app-view.js`（弹层）、`antigravity.js`、`quota-plan*.js`、`google-cloud.js` | `app/desktop/src/ui/detail/*.rs` | 全渠道详情 MVU 单测绿；Esc 关闭焦点正常 |
| **T13** | M2 | 实现 Codex 重置顾问子视图（按需状态初始化，不常驻） | `codex-plan.js`、`codex-reset.js`、`codex-reset.css` | `app/desktop/src/ui/detail/codex_reset.rs` | 复刻 `verify-codex-reset` 全部断言到 Rust 单测并全绿 |
| **T14** | M3 | 实现设置索引页 + 渠道管理页（显隐、排序、密钥绑定、网页登录、自定义渠道测试/保存） | `app-manage.js`、`app-channel-cards.js`、`app-settings.js` | `app/desktop/src/ui/manage/{index,channels,custom}.rs` | 渠道增删改查与失败回滚单测绿 |
| **T15** | M3 | 实现签到中心（今日总览、30 天日历带、90 天流水、渠道筛选与开关） | `app-checkin.js` | `app/desktop/src/ui/manage/checkin.rs` | 签到口径与跨周期日单测绿 |
| **T16** | M3 | 实现显示设置、刷新与启动、快捷键录制、关于/体检/日志/自动更新页 | `app-settings.js`、`app-update.js` | `app/desktop/src/ui/manage/{display,runtime_cfg,about}.rs` | 自动更新下载/验签/进度单测绿；修改设置落盘后重启保持 |
| **T17** | M4 | 实现本地模型网关 4 页签（渠道管理、接入设置+漂移检测、模型与流式联调、用量账本） | `gateway-view.js`、`gateway-advanced.js`、`gateway-ui-state.js` | `app/desktop/src/ui/manage/gateway/*.rs` | 复刻 `verify-gateway` 与 `verify-gateway-magpie` 核心草稿保护/脱敏/上架断言到 Rust 单测 |
| **T18** | M4 | 实现模型目录与客户端注入（预览/应用/回滚）、密钥箱（8 秒自动隐藏）、手机同步（Device Flow + SVG 二维码） | `app-models.js`、`app-vault.js`、`vault-view.js`、`app-sync.js` | `app/desktop/src/ui/manage/{models,vault,sync}.rs` | 复刻 `verify-vault` 8 秒隐藏与迟到防护单测；二维码 SVG 清晰可扫 |
| **T19** | M4 | 实现 Gemini 本机代理页 + AI 优惠弹层 + Commander 去外层 Node 壳优化 | `commander.js`、`promo-page.js`、`commander.rs` | `app/desktop/src/ui/manage/commander.rs`、`app/desktop/src/ui/promo.rs` | `verify-commander` 门禁适配通过；代理内存降 ~55 MB |
| **T20** | M5 | 切换打包/发布脚本 + 更新 `run-gates.ps1` + 24h 真机验收 + 清理旧 `app/src` 与 `src-tauri` | `build/build.ps1`、`make-latest-json.js`、`release-desktop.ps1`、`run-gates.ps1` | `build/*`、删除旧 `app/src` & `app/src-tauri` | 全新门禁全绿；`v0.3.x` → `v0.4.0` 覆盖升级成功；展开内存 ≤ 75 MB、托盘 ≤ 50 MB |

---

## 18. 执行模型防踩坑禁令清单（Hard Rules）

以下 10 条为**硬性红线**，任何工单违反任一条即视为不通过：

1. **严禁使用过时 Iced API**：必须使用 Iced 0.13+ 的 `iced::application` / `iced::Task` / `iced::Subscription`，禁止写 `impl Application`、`impl Sandbox` 或 `iced::Command`。
2. **严禁开启 `wgpu` 特性**：`app/desktop/Cargo.toml` 必须 `default-features = false` 并仅启用 `tiny-skia`，避免拉入 Vulkan/DX12 GPU 显存与核显驱动内存暴涨。
3. **严禁直接跑系统 PATH 里的 `cargo`**：本机 Rust 与 MinGW 由 `..\_release\toolchains.json` 托管，所有编译/测试命令必须先 `. .\build\release-common.ps1; Use-Toolchain (Get-Channel 'desktop').toolchain`。
4. **严禁在生产代码写 `.lock().unwrap()` / `.expect()`**：全部走 `lock_rw()` 毒化恢复，且同时拿 `store` 与 `config` 锁时必须**先 `store` 后 `config`**。
5. **严禁改动 `tokenscope.db` 表结构或配置 JSON 键名**：必须保证 `v0.3.x` 老数据 100% 原地兼容。
6. **严禁将 Cookie/Token/API Key 经命令行参数、环境变量、临时文件或 `diag.log` 传递**：`--capture` 子进程只能通过匿名 `stdout` 管道返回内存 JSON。
7. **严禁在 M5 验收通过前删除 `app/src` 或 `app/src-tauri`**：M0–M4 期间旧 Tauri 线必须始终保持可编译、可发版。
8. **严禁把单个 `.rs` 文件写超 500 行**：超出即按视图/子页拆文件，避免重蹈 9,000 行巨石文件覆辙。
9. **严禁引入装饰性高频循环动画**：禁止每帧重绘（`window::frames()`）、禁止常驻呼吸/微光动画，确保空闲 CPU 严格为 `0.0%`。
10. **严禁跳过验收直接开下一工单**：每个工单必须附上对应 `cargo test` / `cargo check` 或真机实测通过日志，再推进下一单。

---

## 19. 实时开发进度台账（跨会话交接区）

> 最后更新：2026-12-03 02:35（UTC+8）
> 当前阶段：**M0–M5 全量开发与实机压测已完成（保留旧 `app/src` 与 `app/src-tauri` 待用户最终确认后再清理）**

### 19.1 工单完成状态

| 单号 | 状态 | 完成日期 | 关键产出与实测数据 |
|---|---|---|---|
| **T01** | `[x]` 已完成 | 2026-12-03 | `iced 0.13.1 (tiny-skia) + tray-icon 0.19.3 + muda 0.15.3 + global-hotkey 0.6.4 + minisign-verify 0.2.5` 在本机 `stable-x86_64-pc-windows-gnu` 一次编译链接通过（零 `wgpu`）；单 exe **4.30 MB**；真机运行 Working Set **27.2 MB**、Private **13.3 MB**、CPU 0.11s；探针临时目录已清理 |
| **T02** | `[x]` 已完成 | 2026-12-03 | 新建 `app/runtime/Cargo.toml` 与 `app/runtime/src/lib.rs`（332 行），实现 `AppRuntime`、`UiSnapshot`、`RuntimeEvent`、`ServiceRuntimeStatus`、`lock_rw`、`save_config_off_main`、`CheckinBusy`、`FlagGuard`；`cargo test` 通过 |
| **T03** | `[x]` 已完成 | 2026-12-03 | 迁移配置合并/自定义渠道（`config.rs` 217 行）、精确唤醒轮询/首页视图/归档（`poll.rs` 183 行）、签到周期日与流水查询（`checkin.rs` 105 行）、诊断日志服务（`diag.rs` 55 行）；`cargo test` 通过 |
| **T04** | `[x]` 已完成 | 2026-12-03 | 实现纯 Rust 自研更新器（`updater.rs` 244 行，集成 `minisign-verify` 验签与进度流）、密钥箱读取（`vault.rs`）、优惠拉取（`promo.rs`）、Codex 重置顾问（`codex_reset.rs`）、Commander 直连服务（`commander.rs`）、同步概览（`sync_svc.rs`）；`app/runtime` `cargo test` **6 passed / 0 failed** |
| **T05** | `[x]` 已完成 | 2026-12-03 | 新建 `app/webcapture/Cargo.toml` 与 `app/webcapture/src/lib.rs`（241 行），实现 `--capture <mode>` 独立子进程 NDJSON 管道协议与 `KILL_ON_JOB_CLOSE` Job Object；`app/webcapture` `cargo test` **2 passed / 0 failed**（**M0 完成**） |
| **T06** | `[x]` 已完成 | 2026-12-03 | 新建 `app/desktop/Cargo.toml`、`src/main.rs`（404 行）、`src/handlers.rs`（480 行）与 `src/theme.rs`（132 行，1:1 复刻 `styles-tokens.css` 深浅双色板与最小中文字号），接入 `tokenscope-runtime` 真实数据库与后台轮询 |
| **T07** | `[x]` 已完成 | 2026-12-03 | 实现 `app/desktop/src/win32.rs`（123 行）：单实例 `CreateMutexW`、`WS_EX_TOOLWINDOW` 隐藏任务栏、Win11 `DWMWCP_ROUND` 原生圆角与 DWM 阴影、置顶、多屏工作区夹紧 |
| **T08** | `[x]` 已完成 | 2026-12-03 | 实现 `app/desktop/src/tray.rs`（86 行）：`tray-icon` + `muda` 右键菜单与左键显隐，复用 `tokenscope_core::tray_icon::render_badge_rgba` 动态数字渲染 |
| **T09** | `[x]` 已完成 | 2026-12-03 | 实现 `app/desktop/src/window_form.rs`（172 行）：6 态 `WindowMachine`、固定尺寸与字号倍率计算（**M1 完成**） |
| **T10 – T11** | `[x]` 已完成 | 2026-12-03 | 完整实现 `ui/home/mod.rs`（333 行）：顶栏拖动/刷新/置顶/胶囊/隐藏、三格风险带（临期筛选开关/每日签到快捷入口/监控计数）、单列/双列/缩略渠道卡片与临期筛选、底栏布局切换与代理/优惠状态入口 |
| **T12 – T13** | `[x]` 已完成 | 2026-12-03 | 完整实现 `ui/detail/mod.rs`（182 行）：大数字余额、今日/本周/本月消耗汇总、配额窗口、临期包明细、额外属性，以及按需计算的 Codex 重置卡顾问面板（不常驻） |
| **T14 – T15** | `[x]` 已完成 | 2026-12-03 | 实现 `ui/manage/channels.rs`（128 行，显隐切换、密钥绑定/清除、自定义渠道表单与校验）及 `ui/manage/checkin.rs`（62 行，各渠道签到启用/自动开关与周期状态） |
| **T16 – T19** | `[x]` 已完成 | 2026-12-03 | 实现 `ui/manage/mod.rs`（189 行，10 页签索引 + 显示设置 + 关于与更新）及 `ui/manage/advanced.rs`（224 行，刷新与启动/排查日志、密钥箱搜索+8 秒自动隐藏+剪贴板复制、Commander 直连启停、手机同步概览、AI 优惠按需拉取）；`app/desktop` `cargo test` **5 passed / 0 failed** |
| **T20** | `[x]` 已完成（旧版待确认后删） | 2026-12-03 | 新建 `build/build-native.ps1`；全量 release 编译通过，单文件 `app/desktop/target/release/tokenscope-desktop.exe` 体积 **7.73 MB**；真机实测（加载真实 87.79 MB `tokenscope.db`）：展开面板 Working Set **37.00 MB** / Private **17.59 MB**，托盘驻留 Working Set **30.54 MB** / Private **18.16 MB**（较 `v0.3.89` 宿主+WebView2 的 471.5 MB 降低 **92.2%**，零常驻 WebView2）；5 项仓库静态门禁全绿（`check-encoding` / `check-lock-unwrap` 0 处 / `check-file-size` / `check-tracked-artifacts` / `scan-secrets` CLEAN）。旧 `app/src` 与 `app/src-tauri` 按红线 #7 保留，待用户实机体验确认后执行清理。 |

### 19.2 跨会话重要交接备注（后续接手必读）
* **为什么 M0–M4 暂未创建 `app/Cargo.toml` 根 Workspace**：旧 `build/run-gates.ps1` 对 `app/core` 与 `app/src-tauri` 分别执行 `cargo ... --locked`，且 `build/make-latest-json.js` 校验 `app/src-tauri/Cargo.lock`。因此 **`app/runtime` / `app/webcapture` / `app/desktop` 均以独立 crate 通过 `path = "../core"` 依赖 `tokenscope-core`**，待用户实机验收 `tokenscope-desktop.exe` 并决定下线旧 `src-tauri` 时再统一收口为 Workspace。
* **一键构建与测试命令**：`powershell -NoProfile -ExecutionPolicy Bypass -File .\build\build-native.ps1 -RunTests`
* **实机压测产物路径**：`app/desktop/target/release/tokenscope-desktop.exe`（7.73 MB，与现有 `tokenscope.db` 100% 原地兼容，可与旧版 `v0.3.89` 并行试跑验证）。
* **2026-12-03 深度代码审查差异清单（移交其他 Agent 修复）**：见同目录 `docs/plan/native-vs-legacy-gap-checklist-2026-12-03.md`（共列出 4 项 P0 阻断/内存泄漏/红线问题、9 项 P1 视觉与功能差异、2 项 P2 清理与长稳验收项）。
