# Grandettoken 新版（纯 Rust）vs 原版（Tauri v0.3.x）代码审查差异清单

> 审查日期：2026-12-03  
> 对照基准：**原版未重构程序**（`app/src/**`、`app/src-tauri/src/**`、原版实机截图 `Grandettoken.png`）  
> 审查对象：当前磁盘最新代码 `app/desktop/src/**`、`app/runtime/src/**`、`app/webcapture/src/**`  
> 用途：直接作为其他开发 Agent 的修复工单清单；每修完一项打勾 `[x]` 并附验收命令结果。

---

## P0｜阻断项、内存泄漏与红线违规（必须优先清零）

- [ ] **P0-1｜顶栏 Brand Logo 每帧重建 `image::Handle` 导致慢速内存泄漏**
  - **位置**：`app/desktop/src/ui/home/top_bar.rs:28`
  - **问题**：每次 `view()` 都执行 `image::Handle::from_bytes(mark_bytes)`。本项目 `app/desktop/src/logos.rs:62` 已实测证明 Iced 0.13 每帧新建 `Handle::from_bytes` 会导致图片缓存无限增长（10 分钟涨到 ~300 MB）。
  - **修复**：参照 `logos.rs::handle_of`，用 `OnceLock<image::Handle>` 静态缓存 `MARK_WHITE` 与 `MARK_INK` 两个句柄，禁止在 `view()` 内新建句柄（同时全仓搜索 `Handle::from_bytes` 排查是否还有其他漏网之鱼）。

- [ ] **P0-2｜多处按钮遗漏 `.style(...)`，渲染为刺眼的 Iced 默认蓝底方块**
  - **位置**：
    - `app/desktop/src/ui/manage/mod.rs:173-195`（显示设置页「深色/浅色」「标准/大/特大」按钮）
    - `app/desktop/src/ui/manage/mod.rs:256-258`（显示设置页「单列/双列/缩略」按钮）
    - `app/desktop/src/ui/manage/mod.rs:318`（关于与更新页「检查更新」按钮）
    - `app/desktop/src/ui/home/compact.rs:168`（紧凑条芯片按钮）
    - `app/desktop/src/ui/home/mod.rs:266`（单列折叠组头部按钮）
    - `app/desktop/src/ui/home/quota_banner.rs:120`（套餐横幅按钮）
  - **修复**：全部显式传入 `theme::btn_style` / `theme::btn_tone` / `theme::text_btn` / `theme::text_btn_on`，确保全应用 **0 处** 默认蓝色按钮。

- [ ] **P0-3｜单文件超 500 行红线**
  - **位置**：`app/desktop/src/ui/detail/codex.rs`（当前 **515 行**，超过 ≤500 行红线）；另 `ui/detail/expiry.rs`（492 行）、`ui/detail/quota_plan_data.rs`（493 行）逼近红线。
  - **修复**：将 `ui/detail/codex.rs` 拆分为 `codex.rs` + `codex_plan.rs`（或子模块），控制每个 `.rs` 文件 ≤ 450 行。

- [ ] **P0-4｜详情弹层头部未使用真实渠道品牌 Logo**
  - **位置**：`app/desktop/src/ui/detail/mod.rs:114`
  - **问题**：主面板已接入 11 渠道真实 PNG Logo（`logos::channel_logo`），但详情页头部仍硬编码灰底字母方块 `logos::short_label(&c.short, &c.name)`，点开后视觉割裂。
  - **修复**：改调 `logos::channel_logo(t, &c.id, &c.short, &c.name, &c.color, px(30.0, u), c.has_key && c.valid)`。

---

## P1｜与原版视觉、交互、功能的明确差异（需逐项 1:1 对齐）

### A. 主面板视觉（对照原版 `Grandettoken.png` 与 `app/src/styles-panel.css`）

- [ ] **P1-1｜临期渠道卡片缺少琥珀细边框**
  - **位置**：`app/desktop/src/ui/home/cards.rs:422`（`open_button`）
  - **原版**：存在近 7 天临期积分的卡片（如 `WorkBuddy`、`Trae`）外框为柔和琥珀色（`rgba(237,193,133,0.35)`），一眼区分风险渠道。
  - **新版**：`open_button` 仅对 `ctx.focused` 变色，其余一律用灰边 `t.line`。

- [ ] **P1-2｜单列卡片多画了原版没有的 4px 进度条，且图标偏小、脚注缺时钟图标**
  - **位置**：`app/desktop/src/ui/home/cards_layout.rs:76-136`
  - **差异**：
    1. L120-136 对比例型渠道（`OpenCode Go`、`Codex`）额外画了 4px 进度条，原版 `Grandettoken.png` 单列卡片中无此进度条，导致卡片过高且破坏原版留白节奏（对照 `app/src/app-rows.js` 确认仅在需要处展示）。
    2. L108 渠道图标尺寸为 `26px`，原版为 `32px` 圆角图标。
    3. L76-82 底部脚注栏 `rail_row` 左侧缺少原版的时钟小图标。
    4. `app/desktop/src/ui/home/cards.rs:138` 峰谷价文案写为 `"当前峰时 · 稍贵"` / `"当前谷时 · 便宜"`，右侧 L201 为 `"{} 后切换"`；原版为更紧凑的 `"高峰价"` / `"谷时价"` 与 `"34 分后转谷价"`。

- [ ] **P1-3｜顶部三格风险带视觉与文案细节对齐**
  - **位置**：`app/desktop/src/ui/home/risk_band.rs:74,120-165`
  - **差异**：
    1. 第一格「已确认临期」在有临期时缺少原版的柔和琥珀细边框与标题前的时钟小图标。
    2. 副文案写了 `"3 个积分渠道 · 3 未知"`（偏长易挤占迷你柱状图空间），原版为简洁的 `"3 渠道 · 3 未知"`。

- [ ] **P1-4｜底栏布局分段器缺外框容器、优惠缺状态圆点、服务灯图标需摆脱字体符号**
  - **位置**：`app/desktop/src/ui/home/footer.rs:28,117-122,171`
  - **差异**：
    1. `[单列 | 双列 | 缩略]` 直接裸放 `row!`，缺少原版外层 `1px t.line` 圆角分段容器框。
    2. 左侧「优惠 · N 条新」缺少原版最左侧的小圆点 `•`。
    3. L171 使用 Unicode 符号 `"⏻"` / `"☁"`（注释称 SVG 不可用），在部分 Windows 字体下 `"☁"` 可能退化为彩色 emoji 或方框；建议改用 `Canvas` 矢量绘制或预渲染小 PNG 图标（并 `OnceLock` 缓存）。

### B. 核心功能与原版后端命令缺口（对照 `app/src-tauri/src/*.rs` 与 `app/src/*.js`）

- [ ] **P1-5｜Antigravity 多账号管理与状态提示缺失**
  - **原版参考**：`app/src/antigravity.js`、`app/src/antigravity.css`
  - **缺口**：原版支持 `antigravity:<24hex>` 多账号聚合折叠管理、账号自定义命名与排序、`stale` 账号状态提示（「上次记录 · 切回此账号后刷新可更新记录」）、以及 Antigravity 本地路径配置；新版 `app/desktop` 尚未实现对应管理与详情提示。

- [ ] **P1-6｜手机同步（Sync）缺失的 5 项原版能力**
  - **原版参考**：`app/src-tauri/src/sync_oauth_cmds.rs`、`sync_group_cmds.rs`、`sync_cmds.rs`
  - **缺口**：对比旧版命令，新版 `app/runtime` / `app/desktop` 缺少：
    - `sync_oauth_cancel`（取消进行中的 GitHub Device Flow 登录）
    - `sync_disconnect_github`（断开 GitHub 授权）
    - `sync_set_oauth_client_id`（自定义 OAuth Client ID）
    - `sync_set_platform_label`（设置本机平台标签）
    - `sync_recovery_candidates` / `sync_read_group`（同步组恢复候选列表与只读预览）

- [ ] **P1-7｜Google Cloud 交互登录与手动刷新链路核查**
  - **原版参考**：`app/src-tauri/src/google_cloud_web.rs`（`google_cloud_login`、`google_cloud_refresh`、`google_cloud_disconnect`）
  - **缺口**：`app/runtime` 仅有 `google_cloud_disconnect` 与后台轮询循环，需确认点击详情页 Google Cloud 登录/手动刷新按钮能否拉起 `webcapture` 子进程完成交互登录并即时刷新余额。

- [ ] **P1-8｜本地模型网关单渠道连通性测试对齐**
  - **原版参考**：`app/src-tauri/src/gateway_test_cmds.rs`（`gateway_test_channel`）
  - **缺口**：确认新版 `ui/manage/gateway*.rs` 的单渠道测试按钮已完整对齐原版行为，并对照 `build/verify-gateway.js`、`build/verify-gateway-magpie.js` 的草稿保护/脱敏/上架断言补齐 Rust 单测。

- [ ] **P1-9｜遮罩弹层点击外部关闭与全局 `Esc` 键行为一致性**
  - **位置**：`app/desktop/src/ui/detail/mod.rs:300-322`、`app/desktop/src/ui/overlays.rs`
  - **要求**：点击详情遮罩外部空白区、按 `Esc` 键时，必须与原版一致平滑关闭详情弹层 / 优惠浮层 / 更新浮层 / 设置子页。

---

## P2｜代码清理、警告清零与验收门槛

- [ ] **P2-1｜清理死代码与编译器警告**
  - 删除 `app/desktop/src/ui/manage/advanced.rs` 中已被 `run.rs` / `vault.rs` / `sync.rs` 取代的废弃函数（`run_settings`、`vault_view`、`sync_view`）。
  - 清理 `app/runtime`（如 `unused import: lock_rw`）和 `app/desktop` 的全部 `cargo test` 编译警告。

- [ ] **P2-2｜全量复测与长稳内存验证（修改完成后的最终放行标准）**
  1. **单元测试**：`.\build\build-native.ps1 -RunTests` 全绿（`runtime`、`webcapture`、`desktop` 零失败、零警告）。
  2. **静态门禁**：`check-encoding.js`、`check-lock-unwrap.js`、`check-file-size.js`、`check-tracked-artifacts.js`、`scan-secrets.ps1` 全绿。
  3. **长稳内存与视觉复测**：Release 构建 `tokenscope-desktop.exe` 并与原版 `v0.3.89` 并排运行 ≥ 10 分钟：
     - 展开面板 Working Set ≤ 50 MB 且 **10 分钟无持续上涨**（验证 P0-1 修复生效）；
     - 托盘驻留 ≤ 35 MB，空闲 CPU = 0.0%，常驻 `msedgewebview2.exe` = 0；
     - 深色/浅色主题、100%/125%/150% DPI、6 种窗口形态与原版逐页核对无视觉硬伤。


---

> 2026-12-04 复核与修复状态：见 `docs/report/native-full-test-2026-12-03.md` 的「2026-12-04 差异清单逐条复核与修复」。根目录同名清单已逐条标注；本副本保留原始计划口径。
