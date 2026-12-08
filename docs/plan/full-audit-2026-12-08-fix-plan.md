# Grandettoken 全量审查 Bug 修复技术方案与进度跟踪（2026-12-08）

> 对应报告：`docs/report/full-audit-2026-12-08-final.md`（经二次源码复核后有效缺陷：**P1 2 条 + P2 47 条 = 49 条**）
> 基线提交：`c107dca`（v0.4.5）
> 硬性约束：
> 1. 保持 `Iced 0.13.1 + tiny-skia` 纯 Rust 架构，不引入 `wgpu` 或常驻 WebView2。
> 2. 三个原生 crate（`app/runtime`、`app/webcapture`、`app/desktop`）所有 `.rs` 文件必须 `<= 500` 行。
> 3. 生产代码零 `.lock().unwrap()` / `.expect()`，统一使用 `lock_rw()` / `lockx::lock()`，锁序遵循 **store before config**。
> 4. 每完成一个 Wave 必须设置 `NO_PROXY=127.0.0.1,localhost,::1` 串行运行受影响 crate 的 `cargo test --locked` + `cargo check --all-targets --locked` 及静态门禁，并同步更新本文档与最终报告中的修复进度。

---

## 总进度一览（49 / 49 已完成）

- [x] **Wave 1**：更新链 & 升级数据安全（4 条：`P1-1`, `R1-P2-06`, `R2-P2-13`, `R3-P2-07`）
- [x] **Wave 2**：网关协议 & 同步链接/缓存可靠性（5 条：`R1-P2-01`, `R1-P2-02`, `R1-P2-07`, `R3-P2-02`, `R1-P2-04`）
- [x] **Wave 3**：账号 / 凭据 / 密钥箱 / 数据归属（7 条：`R1-P2-10`, `R2-P2-10`, `R2-P2-15`, `R3-P2-04`, `R2-P2-18`, `R2-P2-16`, `R1-P2-09`）
- [x] **Wave 4**：取数 / 刷新 / 性能（7 条：`R1-P2-11`, `R1-P2-12`, `R1-P2-13`, `R1-P2-30`, `R1-P2-31`, `R3-P2-01`, `R3-P2-05`）
- [x] **Wave 5**：网页登录 / 换号全链路（6 条：`R2-P2-01` ~ `R2-P2-06`）
- [x] **Wave 6**：签到状态机 & UI 交互（7 条：`R2-P2-07`, `R2-P2-08`, `R2-P2-11`, `R2-P2-17`, `R2-P2-09`, `R1-P2-26`, `R1-P2-27`）
- [x] **Wave 7**：同步载荷 & Android 端（4 条：`R3-P2-06`, `R1-P2-14`, `R1-P2-15`, `R1-P2-16`）
- [x] **Wave 8**：CI / 构建 / 发版脚本 / 文档（9 条：`P1-2`, `R1-P2-17`, `R1-P2-18`, `R1-P2-19`, `R1-P2-20`, `R1-P2-22`, `R1-P2-23`, `R1-P2-24`, `R1-P2-25`）

### 全量门禁验证结果（`build/run-gates.ps1`）
- 静态门禁：`check-tracked-artifacts` / `check-file-size`（184 个原生 `.rs` ≤ 500 行，最大 499 行）/ `check-encoding`（619 文件）/ `check-lock-unwrap`（279 文件 0 处）/ `verify-qoder-expiry --self-test` / `verify-antigravity-capture` — **全部 PASS**。
- Rust 四 crate：`core` 688 passed、`runtime` 70 passed、`webcapture` 5 passed、`desktop` 195 passed（合计 **958 passed, 0 failed**）+ 四 crate `cargo check --all-targets --locked` — **全部 PASS**。
- 凭据扫描：`scan-secrets --self-test` + `scan-secrets`（722 文件 CLEAN）— **全部 PASS**。
- Android 单元测试：`.\gradlew.bat :app:testDebugUnitTest --no-daemon` — **BUILD SUCCESSFUL（全部 PASS）**。

---

## Wave 1：更新链 & 升级数据安全（4 条）

### 1. `P1-1` 更新安装包下载复用 20 秒总超时 HTTP 客户端
- **文件**：`app/runtime/src/updater.rs`
- **方案**：在 `download_verified_update` 内构造独立的下载用 `reqwest::Client::builder().connect_timeout(Duration::from_secs(15)).read_timeout(Duration::from_secs(60)).user_agent("TokenScope/0.1").build()`（不设总 `.timeout()`），并在 `send()` 后调用 `.error_for_status()`。
- **防回归**：仅影响安装包下载，普通 API 请求仍保持 `fetcher.http` 20s 超时。

### 2. `R1-P2-06` 下载阶段就持 Maintenance Exclusive
- **文件**：`app/runtime/src/updater.rs`、`app/desktop/src/handlers/update_overlay.rs`
- **方案**：
  - 将 `download_verified_update` 提升为 `AppRuntime::download_verified_update` 公开方法，下载与验签阶段**不持** `Maintenance` 闸门（UI 侧 `self.update_phase = UpdatePhase::Downloading` 防止重复点击即可）。
  - 下载验签通过后，再调用 `runtime.begin_maintenance()?.prepare_downloaded_update(path).await?` 进入 `quiesce()` 并启动安装器。
- **防回归**：下载期间允许用户正常退出、轮询与写入密钥；进入安装前仍严格执行 `quiesce()` 排空写操作与 WAL checkpoint。

### 3. `R2-P2-13` 安装器 spawn 失败后网关/Commander 已停且不恢复
- **文件**：`app/runtime/src/updater.rs`、`app/runtime/src/gateway_svc.rs`、`app/desktop/src/handlers/update_overlay.rs`
- **方案**：
  - `stop_services_for_exit` 返回是否原本开启了网关与 Commander（或在 `PreparedUpdate` 中保存 `runtime: Arc<AppRuntime>` 与 `was_gateway_running: bool` / `was_commander_running: bool`）。
  - 当 `launch_with` 的 `launch(&self.path)` 返回 `Err` 时，释放 `Exclusive` 后触发异步恢复任务重启原本运行的网关（并在 `UpdateInstallDone(Err)` 时刷新桌面端 `gateway_running` / `commander_running` 状态）。
- **防回归**：仅在 `launch` 失败时恢复；成功启动安装器后仍 `commit_exit()` 立即退出。

### 4. `R3-P2-07` 渠道自引用默认密钥箱条目时删除唯一密文
- **文件**：`app/runtime/src/vault_sync.rs`
- **方案**：在 `resolve_channel_key(id)?` 返回 `secrets::Resolved::VaultRef(ref_id)` 时，若 `existing` 存在且 `existing.id == ref_id`，说明该渠道引用的就是它自己的默认条目，**绝不清空密文**，直接返回 `Ok(Some(existing.id))`；仅当 `ref_id != item.id`（引用了另一条自建条目）或无引用/空值时，才清空冗余副本。
- **测试**：新增单测验证自引用默认条目执行同步后密文完好无损。

---

## Wave 2：网关协议 & 同步链接/缓存可靠性（5 条）

### 5. `R1-P2-01` Anthropic 协议并行工具参数交错损坏
- **文件**：`app/core/src/gateway_proto/anthropic.rs`
- **方案**：在 `AnthropicStreamState` 中新增 `tool_meta: HashMap<u64, (String, String)>` 与 `tool_args_buf: HashMap<u64, String>`；当收到非当前打开的 `tool_index` 的 delta 时，记录其 `id`/`name` 并缓冲其 `arguments` 片段（不反复关闭/重开重复 `content_block_start`），待前一个工具块在 `finish()` 或合适边界关闭后，依次一次性完整输出每个缓冲工具的 `content_block_start` -> `input_json_delta` -> `content_block_stop`。
- **测试**：新增并行 2 工具交错 chunk 单测，验证每个 `tool_index` 只开 1 次 `content_block_start`，`id`/`name`/`arguments` 100% 完整。

### 6. `R1-P2-02` Responses 流 reasoning summary 与 raw 共用键冲突
- **文件**：`app/core/src/gateway_proto/responses/stream.rs`
- **方案**：将 `Part` 中的逻辑键与输出 JSON 字段解耦：summary 键用 `(index, "reasoning_summary", summary_index)`，raw 键用 `(index, "reasoning_raw", content_index)`，`emit_text` 输出时统一映射到 JSON 字段 `"reasoning_content"`；`final_item` 对 `reasoning.summary` 校验 `"reasoning_summary"` 键。
- **测试**：新增先发 raw reasoning 再发 summary 及 `final_item` 的单测，确保不报“上游改写了已经发送的文本”。

### 7. `R1-P2-07` 关闭远程链接同步时撤销失败被 `let _` 吞
- **文件**：`app/runtime/src/sync_flow/remote_links.rs`
- **方案**：关闭远程链接同步（`!on`）且本机处于同步组（`sync_relay_id.is_some()`）时：
  - 若 `sync_publish_now()` 失败，或因 `github_needs_reauth` / 缺令牌无法立刻撤销远端，返回明确错误提示（“已关闭本机共享，但远端旧链接尚未撤销：...”），不再静默返回 `Ok(())`。

### 8. `R3-P2-02` 远程链接缓存不校验 gist/epoch，restore/rotate 不清
- **文件**：`app/runtime/src/sync_flow/remote_pull.rs`、`app/runtime/src/sync_flow.rs`、`app/runtime/src/sync_group.rs`
- **方案**：
  - `RemoteLinksSnapshot` 新增内部字段 `gist_id: Option<String>`、`key_epoch: u32`；`SyncFlow` 新增 `remote_links_gen: AtomicU64`。
  - 新增 `clear_remote_links_cache()` 辅助函数（递增 `remote_links_gen`、置空 `remote_links_cache`、发 `RemoteLinksUpdated`），在 `forget_with`、`sync_rotate`、`restore_with_code_locked`、`sync_create` 时统一调用。
  - `sync_pull_remote_links` 启动前记录 `gen`，写回前校验 `gen` 未变且 `gist_id`/`key_epoch` 与当前配置一致；请求前仅当 `prev.gist_id == Some(gist_id)` 且 `prev.key_epoch == cfg.sync_key_epoch` 时才复用 `prev.etag` 与 `prev.links`。

### 9. `R1-P2-04` 找回旧同步组硬编码 `has_local_source=true`
- **文件**：`app/runtime/src/sync_group.rs`、`app/desktop/src/handlers/sync_admin.rs`
- **方案**：`AppRuntime::sync_restore` 返回 `Result<SyncRestoreResult, String>`（直接透传 `restore_with_code_locked` 结果），`sync_admin.rs::sync_restore_id` 直接传递真实 `SyncRestoreResult`。

---

## Wave 3：账号 / 凭据 / 密钥箱 / 数据归属（7 条）

### 10. `R1-P2-10` `latest_snapshot` 不按账号 scope 过滤
- **文件**：`app/core/src/store/snapshots.rs`、`app/runtime/src/checkin_run.rs`
- **方案**：在 `Store` 新增 `latest_snapshot_for(&self, provider_id: &str, key_fp: Option<&str>)`（当提供非空 `key_fp` 时附加 `AND key_fp = ?2`），`checkin_run.rs` 查当前渠道账号指纹传入，避免跨账号串基线。

### 11. `R2-P2-10` 自定义渠道 id 复用导致旧账串入新定义
- **文件**：`app/runtime/src/config.rs`
- **方案**：`next_custom_id` 改为从 SQLite `settings` 持久化单调递增计数器（同时兼容已有最大编号 `max_existing + 1`），绝不复用已删除的历史编号。

### 12. `R2-P2-15` 模型缓存不绑定密钥指纹
- **文件**：`app/runtime/src/models_svc.rs`
- **方案**：`ModelCatalog`（或缓存包装）增加 `#[serde(default)] key_fp: String`（使用 `tokenscope_core::store::key_fingerprint(&key)`），命中缓存时额外校验 `cached.key_fp == current_fp`。

### 13. `R3-P2-04` WorkBuddy 刷新槽位无 `uin` 导致换号串账
- **文件**：`app/core/src/workbuddy/mod.rs`
- **方案**：`StoredRefresh` 增加 `#[serde(default)] pub uin: Option<String>`（持久化 JSON 向后兼容）。`plan_tokens` 中，若当前桌面端 `creds` 存在有效 `uin`，仅将 `s.uin` 匹配当前账号的 `stored` 排在文件凭据前；不匹配的旧号刷新槽跳过不用于当前账号取数。

### 14. `R2-P2-18` 密钥引用 SQLite 索引只在启动 3s 后重建
- **文件**：`app/runtime/src/config.rs`
- **方案**：`set_key_ref` 写入 `secrets::link_set` 后同步调用 `store.vault_ref_set(&id, &vault_id)`；`set_key` 与 `delete_key` 清除 `secrets::link_clear` 后同步调用 `store.vault_ref_clear(&id)`。

### 15. `R2-P2-16` 引用密钥箱后默认投影条目被误标“未配置”
- **文件**：`app/runtime/src/vault.rs`、`app/runtime/src/vault_sync.rs`
- **方案**：在 `vault.rs::vault_snapshot` 中，若某默认投影条目对应的渠道已经通过 `secrets::resolve(ch)` 解析为 `Resolved::VaultRef(ref_id)` 且 `ref_id != item.id`（即该渠道已改用自建条目，不再依赖此默认投影），则从返回快照的默认条目列表中过滤掉该已清空的冗余投影条目（同时不纳入 `unavailable_defaults`）。

### 16. `R1-P2-09` CritAlert 通知未接线且默认值与注释相反
- **文件**：`app/core/src/config.rs`、`app/desktop/src/handlers/mod.rs`、`app/desktop/src/notify.rs`
- **方案**：
  - 将 `Config::default().notify_on_crit` 改为 `true`（与注释裁决 3A 一致；核对相关测试）。
  - 在 `handlers/mod.rs` 处理 `RuntimeEvent::CritAlert { name, message, .. }`：当 `self.cfg.notify_on_crit` 为真时触发系统通知 + 面板 toast。

---

## Wave 4：取数 / 刷新 / 性能（7 条）

### 17. `R1-P2-11` Google Cloud 首页仍按 900s 判陈旧
- **文件**：`app/core/src/view.rs`
- **方案**：`state_of()` 中计算 `let stale_sec = if v.id == "google-cloud" { input.stale_after_sec.max(crate::google_cloud::REFRESH_INTERVAL_SEC) } else { input.stale_after_sec };`。

### 18. `R1-P2-12` Qoder 合法空积分包被判 `Unrecognized`
- **文件**：`app/core/src/qoderweb.rs`
- **方案**：在 `extract_packs` 的 ① `details` 和 ② `["packs", "items", "list", "packages", "records"]` 路径中，若命中对应数组字段且数组本身就是空的（`arr.is_empty()`），记录 `saw_empty_container = true`；若最终 `found.is_empty() && saw_empty_container`，返回 `Some(Vec::new())` 而非 `None`。

### 19. `R1-P2-13` 4SAPI 兜底分支不检查 `code`/`is_active`
- **文件**：`app/core/src/providers/mod.rs`
- **方案**：将 `extract_4sapi` 的 `code == Some(false)` / `is_active == Some(false)` 业务失败检查前置到读取 `granted`/`available` 之前，使主路径与兜底路径共用同一套业务成功校验。

### 20. `R1-P2-30` 自动发布每轮触发完整取数，绕过隐藏态 idle 降载
- **文件**：`app/runtime/src/sync_flow.rs`
- **方案**：`publish_locked()` 优先使用 `self.fetcher.last_views()`（内存最近一轮视图），仅当 `last_views()` 为 `None`（刚启动尚未取数）时才触发 `self.get_channels(false).await`。

### 21. `R1-P2-31` 每渠道每轮构建两次完整视图且进度阶段 `accounts=1`
- **文件**：`app/core/src/fetch.rs`、`app/core/src/fetch_db.rs`
- **方案**：`publish_pending` 仅在确实注册了 `progress_sink` 时才执行，且 `publish_pending` 中直接复用 `self.account_count(&s, f.def.id, &f.fp)`（不再硬编码 `1`）；在最终汇总阶段对已在进度阶段构造且未再写库的渠道避免重复全量覆盖扫描（或在无 sink 时完全跳过进度构建）。

### 22. `R3-P2-01` `invalidate` 对在途轮次无效
- **文件**：`app/core/src/fetch.rs`
- **方案**：`Fetcher` 新增 `gen: AtomicU64`。`invalidate()` 递增 `gen` 并清空 `last_run`；`fetch_shared_using` 与 `fetch_retries_using` 进入 `fetch_selected` 前读取 `start_gen = self.gen.load(Ordering::SeqCst)`，结束后仅当 `self.gen.load(Ordering::SeqCst) == start_gen` 时才写回 `last_run`。

### 23. `R3-P2-05` 隐藏限流渠道不从重试表移除导致 1 Hz 空转
- **文件**：`app/core/src/fetch.rs`
- **方案**：在 `fetch_selected` 的隐藏渠道分支（`hidden.iter().any(|h| h == def.id)`）中清理 `self.channel_state().recovery.remove(def.id)`；同时 `next_retry_at` 过滤当前隐藏渠道。

---

## Wave 5：网页登录 / 换号全链路（6 条）

### 24. `R2-P2-01` 登录窗无 `always_on_top` 被置顶主面板遮挡
- **文件**：`app/webcapture/src/browser.rs`
- **方案**：当 `mode.is_interactive()` 为真时，对 `window_builder` 附加 `.with_always_on_top(true)`。

### 25. `R2-P2-02` Google Cloud 交互登录把当前结算账号当 `expected`
- **文件**：`app/runtime/src/web_google_cloud.rs`
- **方案**：`CaptureMode::GoogleCloudLogin` 分支传 `expected = None`（仅 `GoogleCloudRefresh` 后台刷新才绑定 `expected = Some(selected)`）。

### 26. `R2-P2-03` WorkBuddy 网页复登不清当天 `auth` 封锁
- **文件**：`app/runtime/src/web.rs`
- **方案**：`apply_capture` 成功保存 `CaptureMode::Workbuddy` 会话后，若 `live.checkin.get_mut("workbuddy")` 当天 `last_code == Some("auth")`（或 `needs_user`），重置其 `last_code`/`last_day`/`next_try_at`/`last_alert_key` 以允许立即重试签到。

### 27. `R2-P2-04` 清除登录不删 WebView2 Cookie
- **文件**：`app/runtime/src/config.rs`、`app/runtime/src/web.rs`
- **方案**：
  - `delete_key` 在清理 `web_session_v1:{cid}` 时，同步删除对应 `capture_root().join(profile_key)` 目录（忽略 `NotFound`）。
  - `web.rs` 当 `switch == true` 时，对 `Workbuddy` / `Doubao` 也同样清理其独立 `profile_dir`。

### 28. `R2-P2-05` 豆包登录窗 UA 与取数 UA 不一致
- **文件**：`app/webcapture/src/browser.rs`、`app/webcapture/src/lib.rs`、`app/runtime/src/web.rs`
- **方案**：`CaptureRequest` 增加可选 `user_agent: Option<String>`，`browser.rs` 在 `WebViewBuilder` 上通过 `.with_user_agent(ua)` 透传；豆包登录请求传入与 `doubao.rs` 一致的桌面 UA。

### 29. `R2-P2-06` 登录收尾不再真打接口校验会话
- **文件**：`app/runtime/src/web.rs`
- **方案**：`apply_capture` 拿到 Cookie 后，在落库前调用 `self.fetcher.probe`（WorkBuddy/豆包）或 `self.fetcher.probe_qoder_web`（Qoder/QoderCn）验证会话真实有效；验证不通过则返回对应错误，不落库不报成功。

---

## Wave 6：签到状态机 & UI 交互（7 条）

### 30. `R2-P2-07` Qoder 往期 `CLAIMED` 误判今日已领
- **文件**：`app/core/src/checkin/mod.rs`
- **方案**：`qoder_pick` 在将 `CLAIMED` 记入 `pick.already = true` 前，检查活动项是否存在结束时间字段（`endTime`/`end_time`/`expireTime`/`endAt`）且已早于当前时间，或存在活动状态字段（`campaignStatus`/`status` 为 `ENDED`/`EXPIRED`/`FINISHED`），已结束的往期活动不触发 `pick.already`。

### 31. `R2-P2-08` Qoder 监测不写 `activity_state`
- **文件**：`app/runtime/src/checkin_activity.rs`
- **方案**：`poll_qoder_activity` 写 `latest_activity` 时同步维护 `entry.activity_state`（当检测到可领活动时写入/更新 `ActivityState`，避免领取按钮和重试链路读不到状态）。

### 32. `R2-P2-11` `config_broken` 时签到闸门不落盘导致请求风暴
- **文件**：`app/runtime/src/checkin_run.rs`、`app/runtime/src/checkin.rs`
- **方案**：在 `AppRuntime` 维护进程内内存闸门 `checkin_mem_gate: RwLock<HashMap<String, i64>>`（记录每个渠道的内存级 `next_try_at`）；每次尝试签到前同时检查配置闸门与内存闸门，即使 `save_config_off_main` 因 `config_broken` 拒绝落盘，仍更新内存闸门阻断高频重打。

### 33. `R2-P2-17` “全部签到”统计口径错乱
- **文件**：`app/desktop/src/handlers/checkin_center.rs`
- **方案**：按 `checkin_now` 返回的 `Outcome` 细分：`Claimed`/`Confirming`/`Already` 计入成功/已签，`Failed`/`AuthNeeded`/`BadShape` 计入失败，`Inactive`/`Manual` 单独说明；`Err(CheckinError::Gate(_))` 计入跳过而非失败。

### 34. `R2-P2-09` Antigravity 首页仍按 Claude/GPT 窗口判限流
- **文件**：`app/core/src/view.rs`
- **方案**：`is_limited(v)` 对 `antigravity_accounts::is_channel(&v.id)` 仅检查 `v.limited || binding_window(v).is_some_and(|w| w.status == "rate-limited")`（同步修正对应测试断言）。

### 35. `R1-P2-26` 远程浮层不随形态切换关闭
- **文件**：`app/desktop/src/handlers/update_part1.rs`
- **方案**：`Msg::SwitchForm` 中增加 `self.show_remote = false;`。

### 36. `R1-P2-27` 无焦点 Enter 默认激活第 0 卡且穿透远程浮层
- **文件**：`app/desktop/src/handlers/mod.rs`
- **方案**：`activate_focus` 增加 `if self.show_remote || self.detail_id.is_some() || ... { return Task::none(); }`；且 `focused_target` 仅在 `self.focus_index` 为 `Some(idx)` 时返回目标（`None` 时返回 `None`，不默认激活第 0 卡）。

---

## Wave 7：同步载荷 & Android 端（4 条）

### 37. `R3-P2-06` 未配置渠道以 `SYNC_UPSTREAM`/`updatedAt=1` 发布
- **文件**：`app/core/src/sync/builder.rs`
- **方案**：构建同步快照渠道列表时跳过 `!view.has_key` 的未配置渠道（仅发布实际配置过凭据的渠道）。

### 38. `R1-P2-14` Android 单条坏链接/未知枚举使整源 `PAYLOAD_INVALID`
- **文件**：`android/app/src/main/java/com/wacil/grandettoken/sync/sync/Merge.kt`
- **方案**：单条 `remoteLink` 校验失败（非法 URL 或未知枚举）时仅过滤跳过该条链接，不拒绝整份 `SyncSnapshot`。

### 39. `R1-P2-15` Android `retainMissing` 不按失败来源过滤
- **文件**：`android/app/src/main/java/com/wacil/grandettoken/sync/sync/Merge.kt`、`GroupRepository.kt`、`RemoteLinksMergeTest.kt`
- **方案**：`retainMissing` 接收 `failedSources: Set<String>`，仅对 `source in failedSources` 的旧渠道/链接保留为 `stale = true`；同步更新 `RemoteLinksMergeTest.kt`。

### 40. `R1-P2-16` Android Keystore 失效死路与 refresh 保存异常未收敛
- **文件**：`android/app/src/main/java/com/wacil/grandettoken/sync/sync/SyncStore.kt`、`GroupRepository.kt`
- **方案**：Keystore 解密/初始化抛出 `KeyPermanentlyInvalidatedException` / `GeneralSecurityException` 时，删除损坏 alias 并重建密钥安全降级（返回可恢复错误提示重新扫码）；`GroupRepository.refresh` 捕获保存异常并收敛状态。

---

## Wave 8：CI / 构建 / 发版脚本 / 文档（9 条）

### 41. `P1-2` CI 成对 `--self-test` 退出码被覆盖
- **文件**：`.github/workflows/ci.yml`
- **方案**：4 个成对 `node ... --self-test` / `node ...` 的 pwsh step 均改为 `if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }` 或 `&&`（pwsh 7 支持 `&&`）。

### 42. `R1-P2-17` 纯文档提交跳过凭据扫描
- **文件**：`.github/workflows/text-encoding.yml`
- **方案**：在 `text-encoding.yml` 中增加凭据扫描步骤（或在 `pwsh` 下调用 `build/scan-secrets.ps1`，使纯文档提交也被扫描）。

### 43. `R1-P2-23` `scan-secrets.ps1 -SelfTest` 未接入任何门禁
- **文件**：`.github/workflows/ci.yml`、`build/run-gates.ps1`
- **方案**：在正式执行 `scan-secrets.ps1` 前先执行 `scan-secrets.ps1 -SelfTest` 并检查退出码。

### 44. `R1-P2-24` `scan-secrets.ps1` 在 PS 5.1 按 ANSI 读 UTF-8 漏检
- **文件**：`build/scan-secrets.ps1`
- **方案**：第 235 行改用 `[System.IO.File]::ReadAllText($full, [System.Text.UTF8Encoding]::new($false))` 读取文本，并补充中文+`sk-` 样本进 `-SelfTest`。

### 45. `R1-P2-18` 旧 Tauri WebView2 CDP 脚本指向已删除路径
- **文件**：`build/run-native-checks.ps1`、`build/lib/native-debug.ps1`、`build/launch-debug.ps1`（核实后清理或标明退役）
- **方案**：确认无 CI/门禁引用后，直接移除或清理已退役的 Tauri CDP 失效引用。

### 46. `R1-P2-19` 实例守卫漏 `tokenscope-desktop`
- **文件**：`build/stop-app.ps1`、`build/lib/native-debug.ps1`（如保留）
- **方案**：进程名列表补齐 `'tokenscope-desktop'`。

### 47. `R1-P2-20` 硬编码 `app/desktop/target/release` 忽略 `CARGO_TARGET_DIR`
- **文件**：`build/build-native.ps1`、`build/release-desktop.ps1`、`build/make-latest-json.js`
- **方案**：统一优先解析 `CARGO_TARGET_DIR`（若为相对路径则相对 `app/desktop` 解析），缺省才回落 `app/desktop/target`。

### 48. `R1-P2-22` `release-desktop.ps1` 先设 `GH_TOKEN` 再跑门禁
- **文件**：`build/release-desktop.ps1`
- **方案**：在 `Invoke-Preflight` 中把 `run-gates.ps1` 移到 `Initialize-GitHubAuth` 之前执行（或仅在 `gh api` 调用时按需读取，不提前污染子进程环境）。

### 49. `R1-P2-25` 文档仍指向已删除的 `build.ps1` / Tauri 流程 / 已精简 UI 开关
- **文件**：`README.md`、`RELEASE.md`、`app/README.md`
- **方案**：按纯 Rust 原生架构（`build-native.ps1`、`release-desktop.ps1`、`app/desktop/target`、默认轮询与 `MINIMAX_NOWRITEBACK=1`）同步更新文档。
