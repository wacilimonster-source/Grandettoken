# Grandettoken 全量审查第 3 轮报告（2026-12-08 · 终审）

> 基线：`c107dca`（v0.4.5）。只读审查，未修改任何业务代码。
> 第 3 轮由两部分组成：
> 1. **逐条复查前两轮全部 P1/P2**（51 条：P1 2 + P2 49），由 4 个独立子代理重读源码确认；
> 2. **4 个新角度终审**：并发/时序、v0.3.x→v0.4.5 端到端升级、测试/门禁有效性、跨模块数据流一致性。
> 结果：前两轮 P1/P2 **51/51 仍存在**（0 已修复、0 误报）；新增 **7 条 P2**、**22 条 P3**；
> 撤回 2 条误报（R2-P3-45、并发方向“首轮 prune”）；2 条 P2 终审下调为 P3（drain、字重）。

## 1. 前两轮 P1/P2 复查结论

51 条全部仍存在。需要记录在案的订正/补充：

| 条目 | 结论 | 终审订正 |
|---|---|---|
| R1-P1-1 updater 20s 下载 | 仍存在 P1 | 更新主链无降级；慢网必失败 |
| R1-P1-2 CI self-test 覆盖 | 仍存在 | 仅 4 个 pwsh step；终审认为按“负向控制失效”可评 P2，正式检查仍拦真实违规 |
| R1-P2-02 Responses 键冲突 | 仍存在 P2 | 以第 2 轮“SSE error 事件”为准，不是 502 |
| R1-P2-03 WorkBuddy 执行 exe | 仍存在 P2 | Qoder 固定目录；WorkBuddy 需 live info 文件 |
| R1-P2-05 drain 空等待 | 仍存在，**P3** | 无在途写计数、15s 超时不可达；损失仅“在途异步写” |
| R1-P2-07 远程撤销失败 | 仍存在 P2 | 风险限于暂停/需重授权/无令牌分支 |
| R1-P2-13 4SAPI 兜底 | 仍存在 P2 | 兜底块行号以 :169-195 为准 |
| R1-P2-16 Android Keystore | 仍存在 P2 | isRefreshing 按 45s 过期，不永久卡死 |
| R1-P2-28 semibold/num | 仍存在，**P3** | 纯视觉，生产 57 处 semibold/40 处 num 全常规 |
| R2-P2-09 Antigravity 首页 | 仍存在 P2 | 依据是 DESIGN §8.1（2026-11-15），非 §16/§8.5 |
| R2-P2-11 config_broken 签到 | 仍存在 P2 | `save_config_off_main` 先 refuse，闸门完全不生效 |
| R2-P2-13 安装器失败停机 | 仍存在 P2 | 与 R2-P3-3（退出超时）同根 |
| R2-P3-05 重复 toast | 仍存在 P3 | Google Cloud 是 2 条而非 3 条 |
| R2-P3-06 豆包 seed_of | 仍存在 P3 | 仅缺 `sessionid_ss` 时退化为 anonymous |

### 撤回与终审误报

- **R2-P3-45 撤回**：`i64::saturating_sub` 只在溢出饱和，`now<ts` 得到负数，`(0..5).contains(-100)` 为 false；时钟回拨会触发刷新而非命中缓存。第 2 轮报告已加撤回标注。
- **并发方向“轮询首轮 prune 早于取数”撤回**：轮询循环先睡 60/300s，启动首屏 `refresh_now` 独立先行，只有首屏异常超过 15s 才可能重叠。

## 2. 新发现 P2（7 条）

### R3-P2-01 取数 invalidate 对在途轮次无效，登录/换 key 后立即刷新仍复用旧结果

- 位置：`app/core/src/fetch.rs:521-523,696,708-710`；`app/runtime/src/config.rs:130`；`app/desktop/src/handlers/mod.rs:74-78`。
- 证据：
  ```rust
  *crate::lockx::lock(&self.last_run) = None;              // invalidate 不取 gate
  ...
  *self.last_run.lock()... = Some((now_ts(), views.clone())); // 在途完成时无条件写回
  ```
- 时序：poll 在 t0 进入取数 → t1 登录成功/保存新 key，`invalidate()` 置 None → t2 `refresh_now()` 排到在途轮次后 → t3 旧轮次完成写回 `(now, 旧 views)` → t4 刷新命中 5s 窗口直接返回旧 views，仍提示“已更新”。
- 影响：换 key/网页登录后的第一次立即刷新不生效，卡片仍显示未登录/旧余额/auth 失败，最长到下一轮 60s；签到 claim 后的到账核对也可能复用 claim 前轮次。
- 期望 vs 实际：期望 invalidate/force 对已开始轮次生效（epoch）；实际无代际。复核确认 P2。

### R3-P2-02 远程链接缓存不绑定同步组代际，换组/撤销后仍展示旧组链接

- 位置：`app/runtime/src/sync_flow/remote_pull.rs:53,114`；`app/runtime/src/sync_flow.rs:405-410`；`sync_group.rs:226-249,77-130`。
- 证据：
  ```rust
  *lock_rw(&self.sync_flow.remote_links_cache) = next.clone();   // 不校验 gist/etag/epoch
  ```
- 触发：后台 5 分钟拉取在途时执行 restore/rotate，或关闭开关触发强制撤销；迟到响应无条件覆盖缓存。
- 影响：旧组 capability URL 被当作新组“同组其他 PC”展示、可复制/打开；关闭开关后的空快照也可能被迟到 pull 在内存里回滚。join 要求无组，不涉及。
- 期望 vs 实际：期望缓存写入带 gist/etag/epoch 并由组变化作废。复核确认 P2。

### R3-P2-03 Android `RemoteLinksMergeTest` 把“复活已撤销链接”钉成正确行为

- 位置：`android/app/src/test/java/com/wacil/grandettoken/sync/RemoteLinksMergeTest.kt:86-91`；`Merge.kt:207-229`；对照 `app/core/src/sync/merge.rs:170-181`。
- 证据：测试用无 failed 标记的 `merge(listOf(snapA))` 调 `retainMissing` 并断言保留 2 条；Android 实现没有 failed_sources 过滤，桌面只保留 failed 来源。
- 影响：R1-P2-15（成功来源清空也被复活）被绿色测试固化，正确修复会先撞红该测试；撤销的 capability URL 在任一来源失败后重新出现且可复制。
- 期望 vs 实际：期望测试只覆盖 failed 来源的保留。复核确认 P2。

### R3-P2-04 WorkBuddy 刷新槽位不绑账号，换号后旧余额记进新账号账本

- 位置：`app/core/src/workbuddy/mod.rs:923-929,981-991,1181-1192`；`app/core/src/fetch.rs:841-846`；`workbuddy_cycle.rs:28-31`；`fetch_db.rs:191,228-235`。
- 证据：`StoredRefresh` 无 uin 且排在文件凭据前；`f.fp` 来自文件账号集合（`accounts_fp`），本轮实际成功的 token 可属旧账号。
- 影响：换国际版账号后旧 accessToken 未过期时仍按旧账号取数，而快照/到账基线写“文件新账号”的指纹；旧 token 到期切新账号时余额下降记消耗、上升被 `tracks_grants("workbuddy-ai")` 记成到账，最长 30 天。多份 live 凭据时集合指纹不变也不分段。
- 期望 vs 实际：期望刷新槽位绑定 uin、指纹绑定本轮实际使用的账号。复核确认 P2。

### R3-P2-05 隐藏处于限流冷却中的渠道后，轮询进入约 1 Hz 空转

- 位置：`app/core/src/fetch.rs:424-441,526-528,775-805`；`app/core/src/fetch_db.rs:298-302`；`app/runtime/src/poll.rs:161-186`。
- 证据：`next_retry_at` 只排除 webview_deferred、不排除 hidden；隐藏分支不 `recovery.remove`；`until_retry` 被 `.max(1)` 固定为 1s。
- 影响：冷却到期后 `due` 恒含隐藏渠道，每秒 `fetch_selected + finish_db + push_views`，持续耗 CPU/DB/UI 重绘，直到下一次 invalidate。
- 期望 vs 实际：期望隐藏渠道从重试计划剔除。复核确认 P2。

### R3-P2-06 未配置渠道被发布成“失败/1970”，手机置顶并计入过期通知

- 位置：`app/core/src/sync/builder.rs:50-58,154-160,179`；`app/core/src/fetch.rs:906-909`；`app/core/src/google_cloud.rs:374-399`；Android `ChannelFreshness.kt:20-26`、`ChannelSort.kt:43-48`、`NotificationRules.kt:18-24`。
- 证据：发布只过滤 hidden/auto_hidden/sync_channels，不过滤 `has_key=false`；无凭据占位 `error=Some(reason)`、`updated_at.max(1)`。
- 影响：默认“同步全部渠道”时，只配了少数渠道的 PC 会把其余内置渠道（含未连接 Google Cloud）发给手机；手机永久标旧/失败、排最前，并让“N 个渠道超过 2 小时未更新”成立。PC 首页直接过滤未配置渠道，两端结论相反。
- 终审订正：未连接 GC 的文案是“数据较旧”而非“取数失败”；PC 是过滤而非“排最后”。复核确认 P2。

### R3-P2-07 渠道自引用默认密钥箱条目：升级后首次打开设置会删掉唯一密钥

- 位置：`app/runtime/src/vault_sync.rs:99-110`；`app/core/src/vault/transaction.rs:26-28`；旧 `v0.3.89:key_ref_cmds.rs:100-101`、`app-channel-cards.js:558`。
- 证据：`Resolved::Vault` 落入 `_` 分支后按“清除冗余默认副本”执行 `commit(..., None, ...)`（即 delete），不比较 `id == existing.id`；v0.3.89 旧 UI 允许引用自己的默认条目，且引用时已删除手填值。
- 触发：v0.3.89 自引用 → 覆盖升级 v0.4.5 → 首次打开密钥箱/渠道/网关页触发 `LoadVault→sync_channel_defaults`。
- 影响：渠道唯一密钥被删，变为 Dangling，取数与网关渠道全部失败；旧版已删手填值，用户无第二份时不可恢复。v0.4.x 新壳自引用不会再删 inline，属升级路径回归。
- 复核确认 P2（触发面窄但不可逆；若视为常规操作可升 P1）。

## 3. 新发现 P3（22 条）

### 3.1 并发/时序（7）

| ID | 位置 | 问题 | 触发/影响 |
|---|---|---|---|
| R3-P3-01 | `desktop/handlers/update_part1.rs:243-246`；`maintenance.rs:70-79`；`gateway_svc.rs:395-399` | 退出 20s 超时后 phase 复位 Idle、弹“已取消退出”，但网关可能已停且 `gateway_running` 仍 true | 需 shutdown 卡满 20s；Commander 尚未执行 |
| R3-P3-02 | `handlers/detail.rs:316-318`；`detail_plan.rs:114` | PlanSaved 回执用“当前”草稿清 dirty，写盘的是提交时 settings | 保存期间继续编辑，未落盘修改被标记已保存 |
| R3-P3-03 | `handlers/update_part4.rs:129-136`；`gateway_admin.rs:269-270` | GatewayOpDone 按共享 busy 前缀关表单 | 保存 A 期间打开 B，A 回执关闭并清空 B |
| R3-P3-04 | `runtime/gateway_svc.rs:292-308`；`handlers/update_part4.rs:244-258` | `test_chat_abort` 全局单槽，第二次探测 abort 第一次并记为失败 | 并发测连通出现“已取消”假阴性 |
| R3-P3-05 | `handlers/update_settings.rs:36-44` | FoldedSaved 失败回执无代际 | 迟到失败回滚更晚的成功状态 |
| R3-P3-06 | `runtime/poll.rs:63-64`；`gateway_svc.rs:133-138`；`lib.rs:269-272` | UiSnapshot 两线程读-改-写 | push_views 可用旧 services 覆盖新网关状态（或反向） |
| R3-P3-07 | `runtime/gateway_svc.rs:181-183`；`core/gateway/ledger.rs:103-105` | gateway_stop 因 flush_ledger 返回旧 last_error 提前返回 | 监听器已释放但 running 不复位，需再点停止自愈 |

### 3.2 测试/门禁有效性（9，另 R3-P2-03）

| ID | 位置 | 问题 |
|---|---|---|
| R3-P3-08 | `core/fetch_tests_view.rs:234-239` | 单测只调一次 build_view 并断言“每轮一次”，生产每轮两次（掩盖 R1-P2-31） |
| R3-P3-09 | `runtime/web_tests.rs:26-27` | GC 登录测试只传 None expected，生产已连接时必传 Some（R2-P2-02 无覆盖） |
| R3-P3-10 | `runtime/vault.rs:419` | find_unavailable_defaults 测试自造 predicate，生产 `Resolved::Vault` 分支未测（R2-P2-16 无覆盖） |
| R3-P3-11 | `core/providers/tests.rs:32-35` | 4SAPI code:false 测试只带 total_granted，兜底分支未覆盖（R1-P2-13） |
| R3-P3-12 | `contract/fixtures/sync-v1.json:19-25` | expect 错误码无读取者；两端各自硬编码；fixture 的 tooLargeCode/载荷上限无覆盖 |
| R3-P3-13 | Android `NotificationRulesTest.kt:57-62` | 把 60 秒前刚失败断言进“超过 2 小时未更新”，固化 R1-P3-17 |
| R3-P3-14 | `build/check-encoding.js:82-84,104-143,179` | 自检不测 isTextFile/listTrackedFiles；scanned==0 仍 PASS |
| R3-P3-15 | `core/gateway/http/tests.rs:84-89` | HttpFixture 对未登记模型默认返回 200 成功，违反 AGENTS §6.2 |
| R3-P3-16 | `build/verify-signature.js:141,211` | --self-test 存在，但 run-gates/ci/release 均不调用 |

### 3.3 跨模块数据流（3，另 R3-P2-04/05/06）

| ID | 位置 | 问题 |
|---|---|---|
| R3-P3-17 | `core/sync/builder.rs:134-135`；`sync/model.rs:136-139` | `windows[].reset_at` 恒 None，手机显示原始 RFC3339 文本 |
| R3-P3-18 | `store/schema.rs:110-122`；`snapshots.rs:295-298`；`fetch_view.rs:671-683` | `credit_grants` 无 key_fp，换账号后今日/7 天到账仍含旧账号（保留 30 天） |
| R3-P3-19 | `runtime/sync_group.rs:184,40`；`sync_flow.rs:252-255` | 找回硬编码 epoch 0、预览用当前组 epoch；非 0 epoch 当前生产不可达，前向兼容缺陷 |

### 3.4 升级路径（3，另 R3-P2-07）

| ID | 位置 | 问题 |
|---|---|---|
| R3-P3-20 | 旧 `app/src/*.js`；`runtime/lib.rs:357-358`；`desktop/app.rs:266,440` 等 | v0.3.89 localStorage 五键（套餐计划/折叠组/优惠已读/密钥箱排序/网关网卡）无迁移；旧值在 EBWebView LevelDB 中但新壳不读 |
| R3-P3-21 | 旧 `EBWebView`/`google-cloud-profile`；`runtime/web.rs:326-333`；`native-installer.nsi:106-118` | 旧 WebView2 profile 成孤儿（本机 318MB+580MB，含 Cookie），清除登录/卸载都不触及 |
| R3-P3-22 | `runtime/lib.rs:192-203` | config_broken 时连完好的 `sync:profile:v1` 也不 load；同步组/自动发布消失且保存被暂停 |

## 4. 终审统计

- 前两轮 P1/P2：51/51 仍存在；0 已修复、0 误报。
- 第 3 轮新增：P2 7、P3 22。
- 撤回：R2-P3-45、并发“首轮 prune”共 2 条。
- 终审下调：R1-P2-05、R1-P2-28 → P3。
- 三轮合计（去重后，见 final）：P1 2、P2 54、P3 约 124。
- 未运行 cargo/Gradle/发版/真机；全部为源码级证据。

## 5. 未覆盖与限制

- 未做真实升级（v0.3.89 → v0.4.5）、真实登录、真实上游、真机；升级路径结论基于源码与旧版本 `git show` 对照及本机残留目录核查。
- `app/desktop/vendor/` 第三方代码未逐行审查；Android 资源/Gradle 未运行。
- 终审的 4 个新角度只覆盖本轮指定范围，不代表全部潜在问题已穷尽。
