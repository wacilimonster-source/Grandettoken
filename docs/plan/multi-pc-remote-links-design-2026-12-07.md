# 多 PC 端远程访问地址同步 — 详细设计与开发方案（基于 v0.4.3）

> 基线代码：`557047b`（`v0.4.3`，纯 Rust 原生桌面端 `app/desktop` + `app/runtime` + `app/core`）  
> 核心产品约束：**不新增底栏或主导航层级**，仅将首页顶部三格摘要的第 2 格「最早可确认」替换为「远程访问」卡片；点击该卡片弹出「远程访问」覆盖层（与优惠/详情同级，`Esc` 或「返回」关闭）。

---

## 1. 需求规格（PRD）

1. **FR-1｜首页风险带第 2 格替换**（`risk_band.rs` & `risk_band_thumb.rs`）
   - 顶行：状态圆点（可用绿 `t.ok` / 仅陈旧琥珀 `t.warn` / 无或关闭灰 `t.tx3`）+ `远程访问` + 右上 `↗`。
   - 中行：
     - 未加入同步组 / 关闭接收：`未开启`（`t.tx3`）
     - 已开启接收：`N`（大号粗体数字）+ `台可用`（`t.ac` 或 `t.warn` / `t.tx3`）
   - 底行：首台可用 PC 摘要（如 `家里台式机 · ZCode`）或状态提示（`暂无其他 PC 共享` / `点此查看或配置`）。
   - 点击动作：触发 `Msg::OpenRemoteOverlay`，并若距上次拉取超过 60 秒自动发起一次 ETag 增量拉取。

2. **FR-2｜远程访问覆盖层**（`app/desktop/src/ui/overlays_remote.rs`）
   - 顶栏：`← 返回`、标题「远程访问」、`↻ 拉取`（强制 ETag 拉取）、`配置`（直达 `ManageTab::Sync`）。
   - 筛选条：`全部` / `ZCode` / `Antigravity`，右侧折叠按钮 `本机已发布 (N) ▾`（默认收起，避免误连本机）。
   - 分组卡片：按其他 PC 设备（`source` / `host`）分组；每条展示工具徽章、状态徽章（`可用` / `上次记录 · 陈旧` / `对端已关闭`）、脱敏摘要（`domain · #short_hash · account_hint`，**绝不展示明文 `sid`/`mid`/完整邮箱**）。
   - 操作按钮：`复制链接`（带敏感提示 Toast）、`浏览器打开`（调系统默认浏览器）；`stale == true` 或 `enabled == false` 时禁用打开与复制并展示原因。

3. **FR-3｜多端同步拉取与增量缓存**（`app/runtime/src/sync_flow/remote_pull.rs`）
   - 复用现有 `GistClient::get(gist_id, etag)` 与 `sync::crypto::decrypt`；304 Not Modified 零解密、零额外配额。
   - 新增 `sync_pull_remote_links(force)`：拉取同组所有来源文件，用本机同步组主密钥解密，经 `core::sync::merge::merge_snapshots_with_previous` 合并。
   - **仅按失败/跳过来源保留 `stale` 旧链接**（顺手修复原报告 P2-12，防止复活对端主动关闭共享的旧链接）。
   - 后台调度：在 `spawn_sync_loop` 中启动 5 秒后拉取一次，之后每 5 分钟（若已加入同步组）走 ETag 条件拉取。

4. **FR-4｜隐私与安全加固**（顺手修复原报告 P2-0）
   - `sync_preview_payload` 对 `remoteLinks[].url` 输出脱敏摘要（`host + #url_short_hash`），不回显明文 `sid`/`mid` 或完整邮箱。
   - `SyncUiState.code_hidden` 默认 `true`，点击「显示同步码」才明文展示。

---

## 2. 原子开发工单与进度

- [x] **R01｜`app/core`**：`remote_links::display_summary(url)` 脱敏摘要 + `sync::merge::retain_missing_remote_links`（按失败来源保留 stale，绝不复活成功清空的来源）+ 单元测试。
- [x] **R02｜`app/runtime`**：新增 `sync_flow/remote_pull.rs`（`RemoteLinksSnapshot` + `sync_pull_remote_links(force)` + ETag 缓存 + `RuntimeEvent::RemoteLinksUpdated` + `spawn_sync_loop` 接入）+ `sync_preview_payload` 脱敏 + 单元测试。
- [x] **R03｜`app/desktop`**：替换 `risk_band.rs` / `risk_band_thumb.rs` 第 2 格为「远程访问」卡片 + 新增 `ui/overlays_remote.rs` 远程覆盖层 + 接入 `Msg` / `handlers/remote_links.rs` / `Esc` 关闭 + `SyncUiState.code_hidden` 默认 `true`。
- [x] **R04｜验证**：`core` / `runtime` / `desktop` `cargo test --locked` 全绿 + `check-file-size` / `check-lock-unwrap` / `check-encoding` 静态门禁全绿。
