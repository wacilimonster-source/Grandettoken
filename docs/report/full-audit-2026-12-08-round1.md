# Grandettoken 全量审查第 1 轮报告（2026-12-08）

> 基线：`c107dca`（v0.4.5），工作树干净。只读审查，未修改任何业务代码。
> 方法：9 个方向并行初审（core 持久化、core 取数、网关/同步、desktop/runtime、UI/视觉、安全、性能、构建/CI、Android），
> 每个方向完成后交由**独立子代理**逐条交叉复核（不复用初审代理），并按 `full-code-review-2026-12-06.md`、
> `full-code-and-device-test-v0.4.1-2026-12-06.md`、`acceptance-backlog.md` 去重。
> 初审共 88 条候选，复核后保留 85 条（P1 2、P2 31、P3 52），误报 0，降级/部分确认 20 余条见 §6。

## 1. 门禁与静态证据（本机实跑）

- `check-tracked-artifacts --self-test` + 正式：PASS（Git 索引无受禁产物）。
- `check-file-size --self-test` + 正式：PASS（184 个原生 `.rs`，最大 499 行）。
- `check-encoding --self-test` + 正式：PASS（619 个受版本控制文本文件合法 UTF-8，无 U+FFFD）。
- `check-lock-unwrap --self-test` + 正式：PASS（279 个生产源码文件，0 处锁 unwrap/expect）。
- `verify-qoder-expiry --self-test`：PASS；`verify-antigravity-capture`：PASS。
- 未跑 `cargo test/check` 与发版脚本（本轮为只读审查）；因此下文均为源码级证据，未以测试通过作为结论依据。
- 另确认：`app/README.md` 仍引用已删除的 `check-ipc-contract.js`、`check-silent-failures.js`、`check-css-forms.js`、
  `app/core/src/inject/`、`yamledge.rs`（v0.4.2 已删除），属文档腐烂，见 R1-P3-04。

## 2. P1（高优，2 条，均为本轮新发现）

### R1-P1-1 更新安装包下载复用 20 秒总超时 HTTP 客户端，慢网自动更新必失败

- 位置：`app/runtime/src/updater.rs:257-260`；客户端定义 `app/core/src/fetch.rs:485`。
- 证据：
  ```rust
  let resp = self.fetcher.http.get(url).send().await?;   // fetcher.http: .timeout(Duration::from_secs(20))
  ```
- 触发：点「立即更新」，安装包约 5.6–6.1 MB；下行低于约 2.3 Mbps（含 GitHub 被限速、移动网络）。
- 影响：reqwest `ClientBuilder::timeout` 覆盖“连接开始到响应体读完”；20 秒内未下完即中断，且失败直接进
  `UpdatePhase::Failed`（`handlers/update_overlay.rs:153-157`），无 Range 续传、无重试。自动更新在慢链路永久不可用。
- 期望 vs 实际：期望仅对 `latest.json` 等小请求限 20s，安装包用独立客户端或空闲超时；实际共用总超时。
- 复核：独立复核确认 P1；与既有 P3-17/P3-19（均为 updater 的 JSON 读取/检查节流）不重复。

### R1-P1-2 CI 中成对的 `--self-test` 失败会被后续正式检查覆盖

- 位置：`.github/workflows/ci.yml:92-94`（同型 `99-100`、`105-106`、`111-112`、`125`）；`text-encoding.yml:29-30/35-36`。
- 证据：
  ```yaml
  node build/check-tracked-artifacts.js --self-test
  node build/check-tracked-artifacts.js
  ```
- 触发：任一自检回归并非零退出，而随后正式检查仍为 0。
- 影响：GitHub Actions 的 pwsh step 只在末尾 `exit $LASTEXITCODE`，原生命令非零默认不终止脚本；
  自检失败被最后一条 `node` 的 0 覆盖。正式检查仍会拦真实违规，但“自检会变红”这半边负向控制失效，
  违反 AGENTS §2.1/§6.6。`build/run-gates.ps1` 用 `Invoke-Native` 逐条查退出码，不受影响。
- 期望 vs 实际：期望 `node X --self-test && node X` 或逐行检查 `$LASTEXITCODE`；实际最后一条命令决定 step 成败。
- 复核：独立复核确认，级别由初审 P0 下调为 P1（正式检查仍会判红）。

## 3. P2（中优，31 条）

> 标注【已知未修】者与 2026-12-06 两份报告同条，v0.4.5 仍成立；其余为本轮新发现。

### R1-P2-01 Anthropic 流式转换在并行工具调用参数交错时重复开块、参数截断【已知未修 P2-4/P2-17】

- 位置：`app/core/src/gateway_proto/anthropic.rs:543-561`（`ensure_tool`），调用处 `:656-676`。
- 证据：
  ```rust
  if let Some(&idx) = self.tool_blocks.get(&tool_index) {
      if matches!(self.open, Some(OpenBlock::Tool { block_index, .. }) if block_index == idx) { return idx; }
  }
  self.close_open(out);
  ```
- 触发：上游对多个 `tool_call` 的 arguments 交错下发（index 0→1→0）。
- 影响：回到 index 0 时新建 content_block_start；续帧无 id/name，回落 `toolu_0`/`tool`；首块已发的前半段
  `input_json_delta` 不重放，JSON 残缺。同一 tool_use 语义出现两个块，Claude Code/Anthropic SDK 后续回合失败。
- 期望 vs 实际：期望复用原块并保留首次 id/name；实际重复开块。复核确认 P2，既有报告已两次记录仍未修。

### R1-P2-02 Responses 流式 reasoning 的 summary_index 与 content_index 共用同一缓冲键（新）

- 位置：`app/core/src/gateway_proto/responses/stream.rs:196-202`（`text_delta`）、`:206-222`（`final_item`）、
  `:228-239`（`final_text`）。
- 证据：
  ```rust
  Some("response.reasoning_summary_text.delta") => ("reasoning_content", "summary_index"),
  _ => ("reasoning_content", "content_index"),
  let part = (index, field, event[part_index].as_u64().unwrap_or_default());
  ```
- 触发：同一 reasoning item 同时下发 summary 与 raw reasoning 两类 delta（index 都为 0）。
- 影响：两段文本写入同一 `parts` 条目；`output_item.done`/`response.completed` 用 summary 做前缀哈希校验时
  长度/摘要不符，已输出内容后中断为 502；若恰好前缀匹配则重复输出。
- 期望 vs 实际：期望 summary/raw reasoning 使用不同 part 键；实际键空间冲突。复核确认 P2。

### R1-P2-03 WorkBuddy/Qoder 凭据探测会执行任意盘符猜测目录下的同名 exe，无签名/归属校验（新）

- 位置：`app/core/src/workbuddy/locate.rs:129-141,268-315`、`workbuddy/mod.rs:333-356`；同类 `app/core/src/qoder.rs:152-178`。
- 证据：
  ```rust
  for drive in drive_letters() { for sub in ["Programs\\WorkBuddy", "WorkBuddy", ...] { out.push(...) } }
  cmd.arg("-e").arg(SCRIPT).env("ELECTRON_RUN_AS_NODE", "1")
  ```
- 触发：WorkBuddy/WorkBuddy AI 渠道启用（默认渠道之一）；key 缓存 6 小时过期后重探测。
- 影响：U 盘、映射网络盘、任何可写目录下的 `WorkBuddy.exe` 都会被当成目标执行；放一个同名文件即可在当前用户
  权限下获得代码执行。README 只披露“启动本机已安装客户端”，未说明按盘符猜测且不校验签名。
- 期望 vs 实际：期望校验签名/发布者/注册表登记；实际执行第一个同名文件。复核由 P1 下调为 P2（需本地可写路径）。

### R1-P2-04 「找回旧同步组」硬编码 has_local_source=true，来源缺失仍报绿色成功（新）

- 位置：`app/desktop/src/handlers/sync_admin.rs:176-183`；真实值被丢弃 `app/runtime/src/sync_group.rs:185`（`.map(|_| ())`）。
- 证据：
  ```rust
  rt.sync_restore(id.clone()).await?;
  Ok(SyncRestoreResult { gist_id: id, has_local_source: true })
  ```
- 触发：设置 → 手机同步 → 找回旧同步组；尤其先「退出同步组」再找回（`clear_state` 删掉本机发布状态，
  `local_recovery_source` 必为 None）。
- 影响：走绿色成功 toast「已找回旧同步组 · 自动发布已暂停」，随后开启自动同步却得到「请先创建或找回同步组」，
  自相矛盾；红色警告路径只在粘贴旧码时可用。
- 期望 vs 实际：期望透传运行时 `has_local_source`；实际写死 true。复核确认 P2。

### R1-P2-05 维护闸 `Reservation::drain` 是空等待，宣称“等在途写”实际零等待（新）

- 位置：`app/runtime/src/maintenance.rs:37-49`（reserve 先置 Exclusive）、`:55-61`（drain 再 wait_for 同值）。
- 证据：
  ```rust
  let ready = tokio::time::timeout(timeout, async {
      state.wait_for(|p| *p == Phase::Exclusive).await.is_ok()
  }).await...
  ```
- 触发：退出/安装更新时任意 `save_cfg`、签到流水、配置写入在跑。
- 影响：reserve 已把 phase 置 Exclusive，drain 首查即命中；Gate 无在途写计数，15 秒超时不可达。
  进程退出会丢失在途写（SQLite 事务回滚，最后一次设置改动丢失）；「等待超时，请稍后重试」分支永远走不到。
  复核补充：不会留下半截事务，表述应为“丢失在途写”而非“截断写入”。
- 期望 vs 实际：期望计数/租约真实排空；实际空操作。复核确认 P2。

### R1-P2-06 更新下载阶段就持有 maintenance Exclusive，期间拒绝退出/密钥写入、暂停轮询与签到（新）

- 位置：`app/desktop/src/handlers/update_overlay.rs:118-121`；`app/runtime/src/updater.rs:341-349`。
- 证据：
  ```rust
  let maintenance = self.runtime.begin_maintenance()?;   // 先置 Exclusive
  let prepared = maintenance.prepare_update(&version, &url, &sig).await?;  // 内部先 download 后 quiesce
  ```
- 触发：点「立即更新」后下载中的任意时刻（当前还被 R1-P1-1 的 20s 封顶）。
- 影响：`Msg::Quit`/托盘退出被拒（「已有更新或退出正在进行」，隐藏窗口时连 toast 都看不到）；vault 写入、
  自定义渠道增删被拒；`poll.rs:140` 睡 10s、`checkin_run.rs:327` 直接 return。修复 P1-1 放宽下载超时后，
  退出/写入锁会被放大到分钟级，必须同时把下载移出闸门。
- 期望 vs 实际：期望维护闸只在验签完成到退出之间持有；实际覆盖整个下载。复核确认 P2。

### R1-P2-07 关闭「同步远程访问链接」时撤销发布失败被吞，远端旧链接不失效【已知未修 P2-1 残余】

- 位置：`app/runtime/src/sync_flow/remote_links.rs:20-28`。
- 证据：
  ```rust
  if should_publish { let _ = self.sync_publish_now().await; let _ = self.sync_pull_remote_links(true).await; }
  ```
- 触发：关闭开关时 GitHub 401/网络失败/组缺 key；或自动同步暂停（`sync_enabled=false`）时打开该开关。
- 影响：UI 显示已关闭，但远端 gist 仍保留可被手机解密的链接（含账号/登录地址）；`last_remote_fp` 已清空且
  暂停态不再重试，撤销永不生效。反向：暂停态打开开关不会立即发布（关闭却会），行为不对称。
- 期望 vs 实际：期望撤销失败保留开关为开并报错，或持久化待清除状态重试；实际 `let _ =` 吞错。
  复核确认 P2；v0.4.4 已修“暂停不发空列表”，但持久重试仍未做。

### R1-P2-08 数据库打不开时启动 `expect` panic，release 无控制台静默消失【已知未修 P2-27】

- 位置：`app/desktop/src/app.rs:157`；`app/desktop/Cargo.toml:56`（panic = "abort"）；`main.rs:1`（windows_subsystem = "windows"）。
- 证据：
  ```rust
  let runtime = AppRuntime::open(&db_path).expect("无法打开本地数据库 tokenscope.db");
  ```
- 触发：`%APPDATA%\com.wacil.tokenscope\tokenscope.db` 损坏、权限拒绝、被安全软件占用、磁盘满。
- 影响：进程以 101 退出，无控制台、无 panic hook/MessageBox，用户双击后“没反应”；不会像配置损坏那样给
  banner/toast。期望捕获并提示或降级临时库。复核确认 P2。

### R1-P2-09 跌破红线系统通知整条链路未接线，默认值还与注释相反（新，parity 计划有记录）

- 位置：`app/core/src/config.rs:158-161`（注释“默认开”）、`:291`（实际 false）；`app/runtime/src/lib.rs:96-100`
  （只定义 `CritAlert`）；`app/desktop/src/handlers/mod.rs:416`（`=> {}` 忽略）；`app/runtime/src/notify.rs:9`。
- 证据：
  ```rust
  RuntimeEvent::CritAlert { .. } => {}
  ```
- 触发：任意渠道跌破红线，或用户尝试开启该通知。
- 影响：全仓无 `CritAlert` emit 点，`crit_notify_gate` 只有定义与单测，`Msg::ToggleNotifyCrit` 无 UI 发出；
  README/DESIGN 承诺的系统通知永远不响，设置页无入口。
- 期望 vs 实际：期望跌破时每天一次系统气泡；实际死代码。复核确认 P2（部分记录于 `native-gui-parity-plan-2026-12-03.md`）。

### R1-P2-10 `latest_snapshot` 不按账号/凭据分段，签到到账核对可能拿另一账号余额当基线【已知未修 P2-11/P2-2】

- 位置：`app/core/src/store/snapshots.rs:208-222`；调用方 `app/runtime/src/checkin_run.rs:182/211/420`。
- 证据：
  ```rust
  "SELECT ts, remaining FROM snapshots WHERE provider_id = ?1 AND remaining IS NOT NULL ORDER BY ts DESC LIMIT 1"
  ```
- 触发：Trae/WorkBuddy/Qoder 等多账号渠道换号；或新账号 claim 后刷新失败，最新快照仍属旧账号。
- 影响：`ArrivalInfo` 把跨账号余额差当成到账证据，误报“已到账/未见入账”。同文件 `last_snapshot_between`
  已有 `key_fp` 过滤，口径不一致。复核确认 P2。

### R1-P2-11 Google Cloud 赠金在正常 6 小时刷新周期内被首页判为“陈旧”（新）

- 位置：`app/core/src/google_cloud.rs:387-388`；`app/core/src/view.rs:395`；默认 900s 见 `view.rs:283-286`。
- 证据：
  ```rust
  let stale_after = cfg.stale_after_sec.max(REFRESH_INTERVAL_SEC);   // 6h
  if input.now - v.updated_at > input.stale_after_sec { return ViewState::Stale; }  // 900s
  ```
- 触发：默认配置，赠金快照超过 15 分钟（下次抓取在 6 小时后）。
- 影响：首页 GC 行 `state == Stale`，缩略卡数字变灰加 `~`、卡片副值改“N 分钟前”、胶囊/紧凑条同样标旧。
  v0.4.3 的“消除正常刷新间隔内误报陈旧”只改了 `ChannelView.valid/stale` 一半。
- 期望 vs 实际：期望 6 小时内新鲜；实际 15 分钟后多处 UI 灰显。复核确认 P2。

### R1-P2-12 Qoder 网页明细的合法“零积分包”响应被永久判为“结构未识别”（新）

- 位置：`app/core/src/qoderweb.rs:318-349`；`app/core/src/fetch_enrich.rs:60-70`；`app/core/src/fetch.rs:543`。
- 证据：
  ```rust
  let packs = packs_from_array(details);
  if !packs.is_empty() { return Some(packs); }   // 空数组直接落空
  ```
- 触发：会话有效、`details` 为空数组（当前没有未过期/未用完的积分包），或全部为 0 剩余/9999 哨兵。
- 影响：`parse_packs` 无法返回 `Some(vec![])` → `PacksErr::Unrecognized`；界面显示“积分明细接口返回结构未识别”，
  `expiry_complete` 恒 false，memo 不记 winner，每轮重复打 3–4 个候选端点。`fetch_enrich.rs:66` 的
  “当前没有待到期的积分包”分支因此不可达。
- 期望 vs 实际：期望空列表是成功（0 笔到期）；实际当结构变化。复核确认 P2。

### R1-P2-13 4SAPI 兜底分支不检查 `code`/`is_active`，失败或停用账户可渲染成有效余额（新）

- 位置：`app/core/src/providers/mod.rs:169-183`（兜底提前 return）；`:207-208`（主路径才检查）。
- 证据：
  ```rust
  let remaining = points.map(|v| round2(v / RATE)).filter(|v| *v <= 100_000.0);
  return FetchResult { valid: remaining.is_some(), ... };
  ```
- 触发：无 `total_granted` 的 4SAPI 部署返回 `{"code": false, "data": {"total_available": ...}}` 或
  `{"is_active": false, ...}`（停用账户仍有残留余额）。
- 影响：业务失败/停用被当成功，写快照、valid=true、参与提醒与排序；同一响应走主路径却会被判无效。
- 期望 vs 实际：期望兜底也 `valid = code_ok && active_ok && remaining.is_some()`。复核确认 P2。

### R1-P2-14 Android 单条坏链接/未知枚举使整个来源 `PAYLOAD_INVALID`【已知未修 P2-11】

- 位置：`android/app/src/main/java/com/wacil/grandettoken/sync/Merge.kt:100-108,72/83`；
  `GroupRepository.kt:215-217`；`Models.kt:28-32`。
- 证据：
  ```kotlin
  if (!isValidRemoteUrl(link.kind, link.url)) return false
  if (snap.source != source || !SyncMerge.validate(snap)) { failed.add("$source:${SyncCodes.PAYLOAD_INVALID}"); continue }
  ```
- 触发：PC 发布白名单外链接；未来新增 `RemoteLinkKind` 枚举（kotlinx 整段解码失败）；`remoteControlHostname`
  为 21+ emoji（Rust `chars().take(40)` 通过，Kotlin `length>40` 拒绝）。复核订正：渠道名 emoji 不成立
  （PC `sanitize_name` 按字节 ≤40，UTF-16 单元数 ≤ 字节数）。
- 影响：该 PC 全部渠道/签到/历史被跳过，手机与小组件缺数据，只报 `SYNC_PAYLOAD_INVALID`。
- 期望 vs 实际：期望逐条跳过坏链接/未知枚举；实际整源连坐。复核确认 P2，与 v0.4.1 P2-11 完全重复。

### R1-P2-15 Android `retainMissing` 复活对端已主动关闭/隐藏的链接与渠道【已知未修 P2-12】

- 位置：`android/.../sync/Merge.kt:207-229`；`GroupRepository.kt:256-266`；对照 `app/core/src/sync/merge.rs:164-190`。
- 证据：
  ```kotlin
  val missingLinks = previous.remoteLinks.filterNot { it.stableKey in presentLinks }.map { it.copy(stale = true) }
  ```
- 触发：PC-A 成功发布空列表（关闭远程链接）或删/隐藏渠道的同一轮，PC-B 解密/校验失败或水位跳过。
- 影响：已撤销的 capability URL 被重新加入并标 stale，可打开/复制并持久化；B38 要求“对端关闭后不复活”
  在 Android 端不满足。桌面已按 failed sources 过滤，Android 没有。
- 期望 vs 实际：期望只保留本轮失败来源的旧条目；实际保留所有缺失条目。复核确认 P2。

### R1-P2-16 Android Keystore 失效是死路，refresh 保存异常未收敛【已知未修 P2-13】

- 位置：`SyncStore.kt:23-37/102-113`、`SyncViewModel.kt:37-47/84-88`、`GroupRepository.kt:145-154/262-266/128-133`。
- 证据：
  ```kotlin
  (keyStore.getKey(ALIAS, null) as? SecretKey)?.let { return it } ... generator.generateKey()
  val group = store.loadGroup() ?: return if (store.hasGroup()) { RefreshResult.Error(KEY_INVALID, ...) } else NoGroup
  ```
- 触发：AndroidKeyStore 包装密钥永久失效（`KeyPermanentlyInvalidatedException`）或读失败。
- 影响：`loadGroup` 吞异常 → 回“加入同步组”页；`refresh()` 在 `group==null` 时直接 return，KEY_INVALID 文案
  冷启动不可达；重扫仍用同一失效 key，全仓无 `deleteEntry`/alias 重建入口，只能清数据/重装。
  `refreshLocked` 的 `store.saveCache(kept)` 在 per-file try 外，`KeystoreBox.encrypt` 异常会穿出 `viewModelScope`
  （前台崩溃/Worker 失败）。复核订正：会话中途失效时 KEY_INVALID 可达；`isRefreshing` 按 45s 截止自然过期，
  不会永久卡住。复核确认 P2。

### R1-P2-17 纯文档提交完全跳过凭据扫描【已知未修 P2-36/P2-15】

- 位置：`.github/workflows/ci.yml:5-12,122-126`；`.github/workflows/text-encoding.yml:10-14,27-36`。
- 触发：把真实 token/key 提交到 `README.md`、`docs/**` 或任意 `.md`。
- 影响：`ci.yml` 被 paths-ignore 整体跳过；`text-encoding.yml` 只跑 tracked-artifacts + encoding，不跑 scan-secrets。
  该提交没有任何 workflow 做凭据扫描。
- 期望 vs 实际：期望凭据扫描在无路径过滤的 workflow；实际只在带路径过滤的 ci.yml。复核确认 P2。

### R1-P2-18 原生 CDP 验收链指向已删除的 Tauri 路径与脚本（新，脚本链；文档部分见 P2-38）

- 位置：`build/lib/native-debug.ps1:24,33,42`；`build/run-native-checks.ps1:27,32,34`；`RELEASE.md:65`。
- 证据：
  ```powershell
  $tauriDir = Join-Path ... 'app\src-tauri'
  & powershell ... (Join-Path $script:NativeDebugBuildDir 'build.ps1') build
  $Exe = Join-Path $targetDir 'release\tokenscope.exe'
  ```
- 触发：按 RELEASE.md 跑 `run-native-checks.ps1` 或 `launch-debug.ps1`。
- 影响：`app/src-tauri/`、`build/build.ps1`、`tokenscope.exe` 均已删除；实际产物为 `app/desktop/target/release/tokenscope-desktop.exe`。
  无 `-Exe` 时在 build.ps1 处失败；传现成 exe 时默认清单里 `verify-home-priority.js`、`verify-ui-0923.js`、
  `verify-form.js` 不存在，必产生 3 个 FAIL。发版文档要求的 UI 回归链不可执行。
- 期望 vs 实际：期望改为 app/desktop + tokenscope-desktop.exe 并替换脚本。复核确认 P2。

### R1-P2-19 运行实例守卫匹配不到 `tokenscope-desktop`，回归可能并发写同一数据目录（新）

- 位置：`build/lib/native-debug.ps1:12-13`；`build/build-native.ps1:39`；`build/stop-app.ps1:4`。
- 证据：
  ```powershell
  Get-Process -Name @('Grandettoken', 'tokenscope') -ErrorAction SilentlyContinue
  ```
- 触发：已有 `tokenscope-desktop.exe` 调试实例在跑，再执行 run-native-checks/launch-debug。
- 影响：守卫认为“没有实例”并启动第二个；run-native-checks 随后备份/删除/恢复 `%APPDATA%\com.wacil.tokenscope`
  下 `*.db*`/`*.json`，活动实例同时读写，存在覆盖/损坏风险；stop-app.ps1 也漏杀。复核确认 P2。

### R1-P2-20 `CARGO_TARGET_DIR`/cargo target-dir 下会打包旧二进制或直接失败（新）

- 位置：`build/build-native.ps1:38-44`；`build/release-desktop.ps1:69-71`；`build/make-latest-json.js:22`。
- 触发：设置了 `CARGO_TARGET_DIR` 或 `~/.cargo/config.toml` 的 `build.target-dir`。
- 影响：cargo 写往自定义目录，脚本仍去 `app/desktop/target/release` 取 exe/DLL；默认目录若有上一版产物，
  会“构建成功”并把旧 exe/旧 DLL 打进安装包；没有则报 missing input。复核确认 P2。

### R1-P2-21 停止调试进程失败时跳过用户数据恢复（新）

- 位置：`build/run-native-checks.ps1:184-186,473-477`。
- 证据：
  ```powershell
  $proc | Stop-Process -Force
  if (-not $proc.WaitForExit(10000)) { throw 'Timed out waiting for debug app process exit before DB restore.' }
  ```
- 触发：Stop-Process 失败或 10s 未退出。
- 影响：异常发生在 finally 内，后续 `Restore-DataDir` 不执行；用户真实 APPDATA 停留在测试后状态，备份目录
  也不清理，脚本承诺的 SHA-256 还原失效。复核确认 P2。

### R1-P2-22 发版 Preflight 把 `GH_TOKEN` 暴露给整个门禁子进程树（新）

- 位置：`build/release-desktop.ps1:43,50`；`build/release-common.ps1:87-90`。
- 触发：`gh` 未登录，走 `git credential fill` 回退路径，随后跑 run-gates。
- 影响：token 被 run-gates 及其 cargo test/check、所有 node 门禁、第三方 crate build script 继承；与“凭据只给
  必要发版命令”的边界不符。复核确认 P2（仅回退路径触发）。

### R1-P2-23 `scan-secrets -SelfTest` 从未被任何门禁调用【已知未修 P2-36/P2-15】

- 位置：`build/scan-secrets.ps1:156-185`；调用点 `ci.yml:125`、`run-gates.ps1:46`、`release-android.ps1:62`、`AGENTS.md:103`。
- 触发：扫描器正则/allowlist/文件名判定回归。
- 影响：自检包含 JWT 坏样本、fixture 放行、`.dpapi` 文件名，但从未执行；扫描器若被改成永远 CLEAN，所有门禁仍全绿。
- 期望 vs 实际：期望正式扫描前跑 `-SelfTest`；实际自检代码存在但无人调用。复核确认 P2。

### R1-P2-24 `scan-secrets` 用 ANSI 读 UTF-8 内容，zh-CN 下可能漏掉紧贴中文的凭据（新，部分确认）

- 位置：`build/scan-secrets.ps1:235`。
- 证据：
  ```powershell
  $c = Get-Content $full -Raw -EA SilentlyContinue
  ```
- 触发：PowerShell 5.1（ACP=936）扫描 UTF-8 无 BOM 文件，凭据紧跟奇数个中文字符（如 `测sk-...`）。
- 影响：GBK 解码把中文字末字节与 `s` 组成双字节字符，`sk-...` 变成 `k-...`，正则不命中；实测 `测sk-` 漏检、
  `测试sk-`（偶数字节）仍命中。CI 在 en-US runner 不复现，本机发版路径更危险。复核部分确认（取决于字节对齐）P2。

### R1-P2-25 发版/构建文档仍指向已删除的 `build.ps1`、Tauri 签名流程和旧门禁脚本【已知未修 P2-38】

- 位置：`README.md:202-204`；`RELEASE.md:26,85,88`；`app/README.md:131-134,180`。
- 触发：维护者/新贡献者按文档构建或提交。
- 影响：`build/build.ps1`、`app/src-tauri/tauri.conf.json`、`check-ipc-contract.js`、`check-silent-failures.js`、
  `check-css-forms.js` 均已删除；实际 release-desktop.ps1 用 build-native.ps1 + makensis + native-installer.nsi，
  且主动 `Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY`，与文档相反。复核确认 P2（文档部分既有 P2-38）。

### R1-P2-26 远程访问覆盖层不随形态切换关闭，胶囊/紧凑条仍渲染整页远程面板（新）

- 位置：`app/desktop/src/handlers/update_part1.rs:278-287`；`app/desktop/src/main.rs:106-119`。
- 证据：
  ```rust
  Msg::SwitchForm(form) => { ... self.detail_id = None; self.show_promo = false; }  // 无 show_remote
  if self.show_remote { ... return self.panel_shell(t, u, body); }
  ```
- 触发：远程覆盖层打开时点顶栏胶囊/紧凑，或 Ctrl+2/Ctrl+3（ShortcutForm 只拦 manage_open）。
- 影响：窗口缩到 178×53 等胶囊尺寸仍渲染整页远程内容，只剩被裁的顶栏碎片；Esc 又能“恢复正常”。复核确认 P2。

### R1-P2-27 无焦点时 Enter/Space 默认激活第 0 个渠道，并且可穿透远程覆盖层（新）

- 位置：`app/desktop/src/handlers/mod.rs:275-282,308-326`；`app/desktop/src/main.rs:226-228`。
- 证据：
  ```rust
  let idx = self.focus_index.unwrap_or(0).min(targets.len() - 1);
  if self.detail_id.is_some() || self.show_promo || self.show_update_card { return Task::none(); }  // 无 show_remote
  ```
- 触发：首页未选中任何卡片（启动即如此）按 Enter/Space；或远程浮层打开时按 Enter/Space。
- 影响：前者打开第一个渠道详情但界面无焦点环；后者在远程页上叠开详情，且 `escape()` 先判 show_remote，
  第一次 Esc 关掉被详情盖住的远程页，层级与画面相反。复核确认 P2。

### R1-P2-28 `semibold`/`num` 全部按常规字重绘制，整站标题与主数字失去层级（新）

- 位置：`app/desktop/src/theme/typography.rs:78-89`。
- 证据：
  ```rust
  pub fn txt(...) -> Label { Label(Rich::with_spans(font_spans(content.into_fragment(), false))) }
  pub fn semibold(...) -> Label { txt(content).size(size) }
  ```
- 触发：始终。`run_font(_, true)` 的 Semibold/Bold 分支只被 `typography.rs:328` 测试直接调用；生产代码无
  `emphasized=true` 路径，全仓也无其它 `Font { weight }` 用法。
- 影响：品牌标题、卡片大数字、设置标题、强调按钮全部 Regular，视觉层级与可读性下降；单测测的是
  `font_spans` 而非 `semibold()`，掩盖了回归。复核确认 P2。

### R1-P2-29 全应用没有 Tab 焦点链，键盘用户无法到达顶栏/底栏/设置按钮（新）

- 位置：`app/desktop/src/hotkey.rs:377-399`；`app/desktop/src/subscriptions.rs:73-88`。
- 触发：只用键盘操作。
- 影响：Iced 0.13 `text_input` 对 Tab 明确返回 Ignored，项目也未自行处理 Tab；自定义方向键只覆盖首页渠道
  列表与设置索引。DESIGN.md:138/305/307 明确承诺“底栏设置/退出 Tab 可达、Enter/空格触发”，原生壳不满足。
- 期望 vs 实际：期望 Tab 在交互控件间移动焦点；实际 Tab 无作用。复核确认 P2。

### R1-P2-30 手机同步自动发布每轮触发一整轮渠道取数，隐藏到托盘后的 idle 降载被绕过（新）

- 位置：`app/runtime/src/sync_flow.rs:347`、`:458-466`；`app/core/src/fetch.rs:703-704`；`app/runtime/src/poll.rs:152`。
- 证据：
  ```rust
  let views = self.get_channels(false).await;
  if (0..5).contains(&now.saturating_sub(*ts)) { return views.clone(); }   // 5s 复用窗口
  ```
- 触发：开启自动同步且已建组（默认 `sync_publish_interval_sec=60`，最小 30s）。
- 影响：发布周期永远大于 5s 复用窗口，每轮发布都发起完整 `fetch_selected`；窗口隐藏时本应降到 300s，
  实际被拉回 60s。8 渠道估算每小时多约 48 轮、约 384 次渠道请求，放大限流与耗电。复核确认 P2。

### R1-P2-31 稳态轮询对每个渠道构建两次完整视图（含约 92 天覆盖扫描），进度结果被丢弃（新）

- 位置：`app/core/src/fetch.rs:1083`；`app/core/src/fetch_db.rs:115-127,278-296`；`app/core/src/fetch_view.rs:620-645`。
- 证据：
  ```rust
  self.publish_pending(reader, cfg, &fetched).await;   // 先 build_view 一次
  ...
  out[f.i] = Some(build_view(f.def, result, stale, ts, &s, ...));  // finish_db 再建一次
  ```
- 触发：每轮自动/手动取数，金额型渠道（4SAPI/DeepSeek/Hapi/自定义金额）。
- 影响：`build_view` 金额分支含 `history_between`（可回溯上月）与 `daily_coverage(now-92 天)`；同一渠道每轮
  完整建两次，而稳态进度 sink（`last_refresh != 0`）丢弃第一次结果。60s 轮询下每金额渠道每轮多读数万到十余万行；
  15s 轮询线性放大。复核确认 P2。

## 4. P3（低优，52 条）

### 4.1 安全与凭据（7）

| ID | 位置 | 问题与证据 | 触发/影响 | 复核/去重 |
|---|---|---|---|---|
| R1-P3-01 | `app/core/src/sync/model.rs` + `remote_links.rs:220-228` + `runtime/sync_flow/remote_links.rs` | 远程访问 `sid/mid`、Antigravity 链接随同步组加密上报 GitHub；README 未单独披露 | 默认关闭 + E2E 加密；UI 已明示加密；属文档口径 | 部分确认 P3；非 P2 |
| R1-P3-02 | `build/scan-secrets.ps1:76-97` | 模式表漏 PEM 头、`AIza`、裸 `gho_/ghs_`；实测 NO-HIT | 文件名规则仍拦 `.pem/.key`，嵌入 `.rs/.json` 会 CLEAN | 确认 P3；重复 P3-37 |
| R1-P3-03 | `app/core/src/gateway/http.rs:203,237-249` + `lifecycle.rs:116` | `/healthz` 不校验网关密钥，仅 Origin/peer；LAN 监听时私网可访问 | 仅暴露存活状态，无数据面 | 确认 P3；重复 P3-36 |
| R1-P3-04 | `README.md:140,173,43,189`；`app/core/src/backup_crypto.rs:12-14,62-89` | README 仍披露已删除的 inject/写入/回滚与 `--cleanup-inject`；`encrypt_legacy_backups` 不存在，`read_plain/write_sealed/encrypt_in_place` 仅测试引用 | 用户读到不存在的能力；旧明文 `backup-inject/` 无迁移清理 | 确认 P3 |
| R1-P3-05 | `app/core/src/minimax.rs:426-437` | `.json.grt-tmp` 写入/rename 间被杀会留下含新 access/refresh token 的明文副本；启动无清扫 | 同目录 auth.json 本就明文，增加持久副本 | 确认 P3 |
| R1-P3-06 | `app/webcapture/src/sites.rs:42-48` vs `app/core/src/weblogin.rs:227-232` | Qoder 国内版兜底域名 `qoder.cn` 与真源 `qoder.com.cn` 分叉 | 生产路径父进程总填满参数，兜底不可达；直接 CLI 空 loginUrl 才触发 | 部分确认 P3（死路径） |
| R1-P3-07 | `app/desktop/src/win32.rs:34-52` + `win32_wake.rs:23,80-101` | `Global\` 互斥体 + `Local\` 唤醒事件：同用户第二会话启动后静默退出 | RDP/快速切换双会话；用户看到“点了没反应” | 确认 P3（新） |

### 4.2 网关/同步（4，另 R1-P3-01 跨列）

| ID | 位置 | 问题与证据 | 触发/影响 | 复核/去重 |
|---|---|---|---|---|
| R1-P3-08 | `app/core/src/gateway/http/dispatch.rs:209-211` | 已收头后 body 读超时（read_timeout 150s 静默）映射 `DispatchError::protocol` → 502 `gateway_protocol`，未按 `is_timeout` 区分 504 | 错误码/重试语义；150s 本身是刻意设计，只有 502 映射是缺陷 | 部分确认 P3（新） |
| R1-P3-09 | `app/core/src/gateway/http/dispatch.rs:195-201` + `responses.rs:42-49` | `requested_stream=false` + 上游 `text/event-stream` 时直接透传 SSE；反向错配已有 `json_sse` 兜底 | 非流式 SDK 收到 SSE，解析失败 | 部分确认 P3（新） |
| R1-P3-10 | `app/core/src/gateway/http/dispatch.rs:150-164` + `gateway_proto/masking.rs` | sticky 脱敏在 `g.inner` 全局锁内做最多 5 遍全量字符串处理 | 默认脱敏关闭；开启后大 body 串行化请求并占 tokio worker | 确认 P3（默认关闭） |
| R1-P3-11 | `app/core/src/sync/model.rs:498-533` vs `:554-573` | `valid_decimal` 接受 `-.5`/`.5`，`parse_decimal_micros` 因空 int_part 返回 None；`build_totals` 静默跳过 | 异常同步载荷导致总额漏计、无错误标记 | 确认 P3（新） |

### 4.3 Android（9）

| ID | 位置 | 问题与证据 | 触发/影响 | 复核/去重 |
|---|---|---|---|---|
| R1-P3-12 | `res/xml/widget_*_info.xml:8`；`WidgetSyncBridge.kt:42-54`；`WidgetRefreshWorker.kt:21` | `updatePeriodMillis=1800000` + `refresh(force=true)` 绕过后台间隔、429 冷却与 ETag | 用户设 60 分钟仍约 30 分钟一请求 | 确认 P3（新） |
| R1-P3-13 | `AndroidManifest.xml:39-60`；`WidgetProviders.kt:33-48` | 导出 receiver 无 permission，外部显式广播 `ACTION_REFRESH` 可强制同步；30s 节流 | 最多 120 次/小时，可耗尽匿名 Gist 60/小时配额 | 确认 P3；重复 P3-27 |
| R1-P3-14 | `RemoteScreen.kt:130-146,161-170,271` | stale / `enabled=false` 链接仍可打开/复制 | 与产品规则“stale/停用禁用打开复制”不符 | 确认 P3（新） |
| R1-P3-15 | `WidgetProviders.kt:36-39`；`WidgetFormatter.kt:63,80,92` | 30s 节流把全局 `lastResult` 写成 "rate"，所有小组件显示“限流/稍后重试” | 未发请求却长期谎报限流 | 确认 P3（新） |
| R1-P3-16 | `GroupRepository.kt:284-288`；`SyncScheduler.kt:32`；`SyncViewModel.kt:182-185` | 断开 GitHub 登录强制 `scheduleAnonymous(15)`，设置页仍显示用户原值 | 实际周期 15 分钟，UI 不一致 | 确认 P3（新） |
| R1-P3-17 | `ChannelFreshness.kt:21`；`NotificationRules.kt:20-23`；`NotificationHelper.kt:142` | 刚失败（errorCode!=null）的渠道被计入“超过 2 小时未更新” | 通知陈述与事实不符 | 确认 P3（新） |
| R1-P3-18 | `SyncViewModel.kt:192-200,159-165` | 前台已睡 300s 时完成登录，不重算间隔，最长 5 分钟后才切 60s | 登录后立即 refresh 一次，仅轮询延迟 | 确认 P3（新） |
| R1-P3-19 | `MainActivity.kt:289-295,355-360` | 加入页 Column 无 `verticalScroll`，横屏/小屏/大字号下“关于与更新”不可达 | 真机横屏已观察 | 确认 P3；重复 P3-26 |
| R1-P3-20 | `WidgetUpdater.kt:52-59`；`WidgetFormatter.kt:176`；`WidgetSyncBridge.kt:49-54` | 已选窗口键消失（如 Codex 转免费）→ value “—”，`hasUnresolved` 恒真，持续 force 补刷 | 永久“不可用”+周期联网 | 确认 P3（新） |

### 4.4 构建/CI（2）

| ID | 位置 | 问题与证据 | 触发/影响 | 复核/去重 |
|---|---|---|---|---|
| R1-P3-21 | `build/verify-release.js:40-47,122-123` | update endpoint/version 先无条件 `ok` 再判 status；description/topics 无条件 ok、永不置 failed | 前两处仍会最终 FAIL，主要是日志误导；后两处空转 | 确认 P3（新） |
| R1-P3-22 | `build/check-encoding.js:22,161-179`；`check-file-size.js:37-41` | `TEXT_EXT` 不含 `.bat/.lock`（`gradlew.bat`、4 个 `Cargo.lock` 不受检）；`scanned==0` 仍 PASS；`BUDGETS` 为空（但 1500 软限与原生 500 行仍生效，android 本就不遍历） | 编码门覆盖比宣称窄、零文件假 PASS | 部分确认 P3；零文件与 P2-36 同类 |

### 4.5 desktop/runtime 与 UI（12）

| ID | 位置 | 问题与证据 | 触发/影响 | 复核/去重 |
|---|---|---|---|---|
| R1-P3-23 | `app/runtime/src/checkin_run.rs:148-153,351-355` | 凭据失败在 `checkin_now` 与 tick 各记一次 skip，attempts 一次 +2、退避跳档 | 流水/尝试次数与实际不符 | 确认 P3；重复 P3-11 |
| R1-P3-24 | `app/desktop/src/handlers/detail.rs:24-26` + `mod.rs:265-273` | 单列折叠组展开时 `focus_index` 基于滤掉 FoldGroup 的列表，与焦点序列差 1 | 关详情后高亮/Enter 落在相邻行 | 确认 P3（新） |
| R1-P3-25 | `app/desktop/src/handlers/update_part1.rs:185-187`；`mod.rs:308-310` | 远程浮层未纳入 KeyFocus/activate 守卫（与 R1-P2-27 同源，单列此条） | 浮层下可移动焦点/叠开详情 | 确认 P3（新） |
| R1-P3-26 | `app/desktop/src/app.rs:198`；`handlers/update_part1.rs:314` | 托盘 `build(...).ok()` 吞错，关窗仍隐藏，无提示 | 无托盘图标、进程后台，仅热键/二次启动可唤回 | 确认 P3；重复 P2-27 |
| R1-P3-27 | `app/desktop/src/handlers/update_part4.rs:427-441` | 停止代理无条件绿色“代理已停止”，与 Failed 快照矛盾；`stop()` 返回 `()` | 用户无法判断是否真停 | 确认 P3（新） |
| R1-P3-28 | `app/desktop/src/handlers/update_sync.rs:76-96,105-110`；`runtime/sync_oauth.rs:54-55` | 取消后迟到的 `SyncOauthStarted` 重新写回验证码并轮询；两次 start 无代际 | 取消失效/验证码重现 | 部分确认 P3；P3-32 残余 |
| R1-P3-29 | `app/desktop/src/handlers/update_dock.rs:70-76,104-108` | `overlay_open` 缺 `show_remote`；但 DockSnap/near_edge/ToggleDock 无生产入口（v0.4.0 已移除自动吸附） | 死路径，潜在 8×64 窗口渲染远程页 | 部分确认 P3（不可达） |
| R1-P3-30 | `ui/home/metrics.rs:40-42`；`ui/detail/expiry.rs:74,232`；`ui/home/cards_rail.rs:178,246,404` | 三/四套“近 7 天”边界：自然日窗口、滚动 168h、`days<7`、`days<=7`；DST 下 `+N*86400` 偏 1 小时 | 第 7 天/深夜时首页、卡片、详情结论相反 | 确认 P3（新） |
| R1-P3-31 | `ui/manage/checkin_sections.rs:408-424` | 签到流水四列固定 94/64/48/38，不乘字号倍率 `u` | 大字号日期换行、列错位 | 确认 P3（新） |
| R1-P3-32 | `ui/detail/google_cloud.rs:211,221,246-248` | 详情用未过滤 `remaining>0` 的 credits 计数与空态；首页按 >0 过滤 | 详情“共 N 笔可用”与首页“没有可用赠金”冲突 | 确认 P3（新） |
| R1-P3-33 | `handlers/update_part1.rs:266-276`；`update_dock.rs:138` | TogglePin 只看 `cfg.always_on_top` 并直接 `change_level(Normal)`，dock 强制置顶可被关掉 | dock 路径不可达；潜在竖条被覆盖 | 部分确认 P3（不可达） |
| R1-P3-34 | `handlers/mod.rs:344-346`；`update_part1.rs:352-353`；`detail.rs:267-270` | Esc/CloseDetail 直接关详情，未保存的套餐/订阅日期草稿静默丢失；聚焦输入框时 Esc 只会失焦 | 少量未保存输入丢失 | 部分确认 P3；相关 P2-25/P3-32 |

### 4.6 core 持久化与取数（11）

| ID | 位置 | 问题与证据 | 触发/影响 | 复核/去重 |
|---|---|---|---|---|
| R1-P3-35 | `app/core/src/store/vault.rs:234-240`；`runtime/poll.rs:109-123` | WAL checkpoint 忽略返回的 `busy` 列，未截断仍报成功 | `-wal` 长期不截断、无日志 | 确认 P3（新） |
| R1-P3-36 | `app/core/src/store/gateway.rs:79,270-274`；`gateway/ledger.rs:138` | 汇总用 `..Default::default()`，`dropped_records` 恒 0；UI 丢弃横幅永不出现 | 队列满丢记录只在 diag.log | 确认 P3（新） |
| R1-P3-37 | `app/core/src/store/gateway.rs:123-127` | `uses_4sapi_pricing` 用 base_url 子串匹配 `4sapi.com`，路径/查询串/相似域名均可命中 | 非 4SAPI 上游被套价目并计 `estimated_cost_cny` | 确认 P3（新） |
| R1-P3-38 | `app/core/src/config.rs:347-351` vs `desktop/handlers/run_admin.rs:138,158,178` | sanitize clamp 下限 15s/60s/0.5% 比 UI 校验 10s/30s/0% 更窄；保存后 UI 不回读 | 显示 10s 实际 15s，重启回跳 | 确认 P3（新） |
| R1-P3-39 | `store/vault.rs:40,216,230`；`store/checkin.rs:70,98,128`；`store/snapshots.rs:1017` | `filter_map(|r| r.ok())`/`and_then(|r| r.ok())` 静默丢解码失败行 | 坏行表现为条目消失/不存在，用户无从排查 | 确认 P3（新） |
| R1-P3-40 | `store/snapshots.rs:884-890` vs `:705` | 归档 LAG 的 WINDOW 只按 `ts`，无 `remaining/id` tie-break；同秒两条快照顺序不确定 | 日级消耗可能算反、不可复现 | 确认 P3（新） |
| R1-P3-41 | `app/core/src/config.rs:343-346`；`runtime/config.rs:82`；`runtime/lib.rs:343-354` | `sanitize()` 内 `minimax::set_writeback_enabled` 进程级副作用；落库失败回滚配置后全局标志仍为新值 | UI 与 MiniMax 行为短暂不一致，下次保存自愈 | 确认 P3（新） |
| R1-P3-42 | `app/core/src/fetch.rs:408-414,526-528`；`fetch_once.rs:22-24` | MiniMax 非 cn 区域无 url_memo 时首轮/立即刷新先打 cn，401 归 Auth，60s 后才换 io | 冷启动误报“登录失效”约 60s；有 memo 后自愈 | 部分确认 P3（下调） |
| R1-P3-43 | `app/core/src/providers/mod.rs:698,724`（另 `:707-718`） | WorkBuddy `Status` 缺失默认 0（有效）、`RemainPrecise` 缺失默认 0（已用完）；与模块“取不到用 None”约定相反 | 上游缺字段时余额偏高/偏低 | 部分确认 P3（SkipPeriod 名称订正） |
| R1-P3-44 | `app/core/src/codex_reset.rs:604-606`；`codex_reset_decision.rs:35-36`；`codex_reset.rs:409-411` | 满额提前返回早于 `gap_h<=0` 守卫；重置点刚过且周窗满额时 patient 输出“约 -N 分钟” | 文案自相矛盾，不改等待判定 | 确认 P3（新） |
| R1-P3-45 | `app/core/src/fetch_once.rs:82-90,263-266` | `same_origin_header` 对 Origin/Referer 一律只保留 scheme+host，Referer 路径被抹掉 | 豆包等配置的 Referer 路径从未发出，可能影响风控放行 | 确认 P3（新） |

### 4.7 性能（7，另 sticky 脱敏见 R1-P3-10）

| ID | 位置 | 问题与证据 | 触发/影响 | 复核/去重 |
|---|---|---|---|---|
| R1-P3-46 | `store/snapshots.rs:814-836,875-895`；`schema.rs:190-191`；`runtime/poll.rs:104-106` | prune `DELETE WHERE ts<?` 无 ts 前导索引，实测全表扫描，在写锁内每日执行；覆盖聚合/窗口查询本身走 `idx_snap_fp_cover` | 实测库 47.5 万行、约 1.5 万行/天；每日一次一次性写锁停顿 | 部分确认 P3（“窗口排序”不成立） |
| R1-P3-47 | `runtime/web_google_cloud.rs:149-185`；`core/google_cloud.rs:341-351` | GC 抓取失败只写 error、不推进 updated_at → 每 30 分钟拉隐藏 WebView2 失败后再全量刷新，无退避 | 失败态资源尖峰，成功路径 6h 内不触发 | 确认 P3（下调） |
| R1-P3-48 | `desktop/handlers/update_part4.rs:388`；`app.rs:331`；`runtime/lib.rs:357-358`；`checkin.rs:123-124` | UI 事件线程同步 SQLite 读；`gateway_save_masking` 在 UI 线程直接写库，与后台共享 std Mutex | 撞上 prune/长取数时秒级冻结 | 确认 P3；部分重复 P3-32 |
| R1-P3-49 | `runtime/sync_flow.rs:349-358`；`core/sync/builder.rs:60-63,180-196,355-358`；`sync/publish.rs:181` | 发布持写库锁构建快照、逐渠道 7 次查询、`probe_local` 文件读；锁内 `crypto::seal` | 默认每 60s 一次持续性锁内重活 | 确认 P3；部分重复 P3-15/P3-1 |
| R1-P3-50 | `store/gateway.rs:296-313,352-371`；`gateway.rs:204` | 台账汇总每次 6 次整窗口扫描 + `first_value` 窗口排序；索引在 `gateway.rs:204`（非 schema.rs） | 打开用量页/切天数时慢 | 确认 P3（订正索引位置） |
| R1-P3-51 | `core/fetch.rs:397` | `Fetcher::cached` 在 async worker 同步 SQLite 读并等 Mutex；与 `publish_pending` 的 spawn_blocking 争用 | 多 worker 阻塞在 std Mutex | 确认 P3（新） |
| R1-P3-52 | `gateway/http/responses.rs:139,230-240`；`gateway_proto/stream.rs:638`；`vertex/stream.rs:39` | 每 chunk 克隆 `StreamStats`、每帧克隆整棵 JSON、Vertex 每 chunk 克隆 usage map；`stream.rs:564` 只是 model 字符串克隆（订正） | 长流持续小额分配 | 确认 P3（新） |

## 5. 误报与降级清单

| 初审候选 | 复核结论 |
|---|---|
| 构建 CI：成对 self-test 失败覆盖（初审 P0） | 确认，但正式检查仍会判红，下调 P1（R1-P1-2） |
| 安全：WorkBuddy 任意盘符执行（初审 P1） | 确认，需本地可写路径，下调 P2（R1-P2-03） |
| 安全：远程链接同步未披露（初审 P2） | 部分确认，默认关闭 + E2E 加密 + UI 明示，降 P3（R1-P3-01） |
| 安全：scan-secrets 模式缺口（初审 P2） | 确认，但文件名规则仍拦 `.pem/.key`，降 P3（R1-P3-02） |
| 安全：`/healthz` 未鉴权（初审 P2） | 确认，仅存活状态，降 P3（R1-P3-03） |
| 网关：150s vs 300s 冲突（初审 P2） | 150s 是刻意设计；仅 body 静默超时映射 502 成立，降 P3（R1-P3-08） |
| 网关：masking 持全局锁（初审 P2） | 确认但默认关闭、8 MiB 上限，降 P3（R1-P3-10） |
| 网关：非流式收到 SSE（初审 P2） | 确认但需上游违反 `stream:false`，降 P3（R1-P3-09） |
| Android：Keystore 失效（初审 P2） | 部分确认；KEY_INVALID 会话中途可达，`isRefreshing` 不卡死；维持 P2（R1-P2-16） |
| Android：小组件 30 分钟强制刷新（初审 P2） | 确认但频率受系统批量限制，降 P3（R1-P3-12） |
| Android：导出 receiver（初审 P2） | 确认，无数据外泄，降 P3（R1-P3-13） |
| desktop：签到双记（初审 P2） | 确认，仅重试节奏/流水条数，降 P3（R1-P3-23） |
| desktop：折叠组焦点差 1（初审 P2） | 确认，影响面窄，降 P3（R1-P3-24） |
| UI：吸附相关 show_remote/TogglePin（初审 P2） | 代码缺口成立，但 dock 无生产入口，降 P3（R1-P3-29/33） |
| UI：Esc 丢草稿（初审 P2） | 部分确认：聚焦输入框时 Esc 只失焦；仅 ×/无焦点 Esc 丢草稿，降 P3（R1-P3-34） |
| core 取数：MiniMax 区域（初审 P2） | 部分确认：url_memo 存在时自愈，降 P3（R1-P3-42） |
| core 取数：WorkBuddy 缺省（初审 P3） | 部分确认：SkipPeriod 名称不存在，缺片语义订正；维持 P3（R1-P3-43） |
| 性能：prune 全表扫描（初审 P2） | 部分确认：全表扫描/写锁成立，“窗口排序”不成立；降 P3（R1-P3-46） |
| 性能：GC 失败无退避（初审 P2） | 确认，30 分钟上限约束，降 P3（R1-P3-47） |
| 性能：流式分配（初审 P3） | 确认但 `stream.rs:564` 订正为 model 字符串克隆；维持 P3（R1-P3-52） |

## 6. 未覆盖区域与限制

- 未运行 `cargo test/check`、Gradle、发版脚本与真机 CDP：以上均为源码静态证据，未以运行结果佐证。
- 真机/在线场景（真实账号、真实上游、多显示器与 DPI、Android 真机、GitHub 真实授权）未复测；
  相关结论标注了触发条件与置信度。
- `app/desktop/vendor/`（iced 第三方 vendored 代码）未做逐行审查；`android` 的 Gradle/资源构建未运行。
- 本轮未覆盖：安装包 NSIS 脚本逐行、签名/证书链细节、DB schema 全量迁移路径、网页登录真实页面结构。
- P3 清单为“有源码证据的低优问题”，不等同于全部可改进点；修复优先级建议见最终报告。

## 7. 与既有报告的关系

- 既有基线：`full-code-review-2026-12-06.md`（v0.4.0，P1 6 / P2 39 / P3 40+）与
  `full-code-and-device-test-v0.4.1-2026-12-06.md`（v0.4.1，P2 20 / P3 25+）。
- 本轮标记【已知未修】的条目：R1-P2-01（P2-4/P2-17）、R1-P2-07（P2-1 残余）、R1-P2-08（P2-27）、
  R1-P2-10（P2-11/P2-2）、R1-P2-14（P2-11）、R1-P2-15（P2-12）、R1-P2-16（P2-13）、
  R1-P2-17（P2-36/P2-15）、R1-P2-23（P2-36/P2-15）、R1-P2-25（P2-38），以及 R1-P3-02/03/13/19/23/26 等。
- 其余 P2 为本轮新发现；P3 中标注“新”的条目此前两份报告未记录。
