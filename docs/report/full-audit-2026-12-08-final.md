# Grandettoken 全量审查最终报告（2026-12-08 · 三轮合并）

> 基线：`c107dca`（v0.4.5）。**修复进度（2026-12-08）：全部 2 条 P1 + 47 条 P2（共 49 条）已按 [`docs/plan/full-audit-2026-12-08-fix-plan.md`](../plan/full-audit-2026-12-08-fix-plan.md) 全部修复并通过 `build/run-gates.ps1` 全量门禁（958 Rust 测试 + 静态门禁 + 凭据扫描全绿），未提交、未发版。**
> 方法：三轮独立审查，每轮均为「多子代理并行初审 → 全新子代理逐条交叉复核」；第 2、3 轮先复查上一轮全部 P1/P2，
> 并用新角度补盲区。三轮共使用 30+ 个独立子代理（含初审、复查、交叉复核），全部结论以源码 `file:line` 为证据。
> 过程报告：
> - [round1](full-audit-2026-12-08-round1.md)：9 方向初审 + 9 复核，P1 2 / P2 29 / P3 54
> - [round2](full-audit-2026-12-08-round2.md)：51 条 P1/P2 复查 + 6 新角度，新增 P2 18 / P3 48
> - [round3](full-audit-2026-12-08-round3.md)：51 条 P1/P2 终审 + 4 新角度，新增 P2 7 / P3 22

## 1. 执行摘要

- **未发现 P0**（无必现数据损坏、远程可利用漏洞或启动即崩的主路径）。
- **P1 2 条**：更新包下载复用 20 秒总超时（慢网自动更新必失败）；CI 的 `--self-test` 负向控制被后续正式检查覆盖
  （终审建议按 P2 看待，正式检查仍会拦真实违规，但不是发版阻断）。
- **P2 47 条**（经 2026-12-08 二次源码复核，原表实为 53 条，已剔除 6 条非 bug/重复/误报项）：集中在更新/安装链、账号/凭据归属、Android 同步与 Keystore、网页登录/换号、签到状态机、
  设置/密钥箱交互、CI 与发版脚本、性能放大。
- **P3 124 条**：边界、文案、注释腐烂、测试钉错行为、死代码与低概率时序问题；完整清单见三份过程报告。
- **既有问题占比高**：约 10 类 P2 与 2026-12-06 两份报告完全重复且 v0.4.5 仍未修（见 §6），说明上一轮审查后的
  修复覆盖不足；本轮也确认上一轮的少数描述需要订正（§5）。
- **验证质量**：前两轮 51 条 P1/P2 在第 3 轮逐条重读源码，**51/51 仍存在**；三轮共撤回 2 条误报
  （R2-P3-45、并发“首轮 prune”），2 条 P2 终审下调为 P3（drain、字重）。

## 2. 门禁与静态证据（本机实跑，第 1 轮）

- `check-tracked-artifacts --self-test` + 正式：PASS。
- `check-file-size --self-test` + 正式：PASS（184 个原生 `.rs`，最大 499 行）。
- `check-encoding --self-test` + 正式：PASS（619 个受版本控制文本文件，无 U+FFFD）。
- `check-lock-unwrap --self-test` + 正式：PASS（279 个生产源码文件，0 处锁 unwrap/expect）。
- `verify-qoder-expiry --self-test`：PASS；`verify-antigravity-capture`：PASS。
- 未运行 `cargo test/check`、Gradle、发版与真机；以上结论不依赖测试通过，均为源码级证据。

## 3. P1（2 条）

### P1-1 更新安装包下载复用 20 秒总超时 HTTP 客户端，慢网自动更新必失败

- 位置：`app/runtime/src/updater.rs:257-263`；客户端 `app/core/src/fetch.rs:484-488`（`.timeout(20s)`）。
- 证据：安装包约 5.6–6.1 MB，下载直接走 `fetcher.http`，reqwest client timeout 覆盖到响应体读完；无 Range/重试/独立下载客户端。
- 影响：下行低于约 2.3 Mbps（含 GitHub 限速、移动网络）时 20 秒必中断，失败直接进 `UpdatePhase::Failed`，自动更新不可用。
- 期望 vs 实际：期望仅小请求限 20s，安装包用独立客户端或空闲超时；实际共用总超时。
- 复核：三轮一致确认 P1；修复仅需单列下载客户端。

### P1-2 CI 中成对 `--self-test` 失败被后续正式检查覆盖

- 位置：`.github/workflows/ci.yml:92-94,97-100,103-106,109-112`。
- 证据：同一 pwsh step 内先跑 `--self-test` 再跑正式检查，最后一条 `node` 的 0 成为 step 退出码；GitHub Actions 只在末尾 `exit $LASTEXITCODE`。
- 影响：自检回归不会让 CI 变红，“先证红”的负向控制失效（正式检查仍拦真实违规）；`run-gates.ps1` 用 `Invoke-Native` 不受影响。
- 期望 vs 实际：期望 `&&` 或逐条检查 `$LASTEXITCODE`。
- 复核：三轮确认；第 3 轮建议按 P2 看待，本报告保留 P1（AGENTS §2.1/§6.6 的门禁完整性）。

## 4. P2（47 条，按模块）

> “状态”列：`新` = 本轮首次记录；`已知` = 与 `full-code-review-2026-12-06.md`（v0.4.0）或
> `full-code-and-device-test-v0.4.1-2026-12-06.md`（v0.4.1）完全重复且未修。详细证据见对应轮次报告。

### 4.1 更新 / 安装 / 卸载（4）

| ID | 位置 | 问题 | 触发/影响 | 状态 |
|---|---|---|---|---|
| R1-P2-06 | `handlers/update_overlay.rs:118-130`；`runtime/updater.rs:341-349` | 下载阶段就持 maintenance Exclusive | 期间拒绝退出/密钥写入、暂停轮询签到；放宽下载超时后会放大 | 新 |
| R2-P2-13 | `updater.rs:341-364`；`maintenance.rs:70-79`；`gateway_svc.rs:395-399` | 安装器 spawn 失败后网关/Commander 已停且不恢复，`gateway_running` 仍 true | 外部客户端静默连不上 | 新 |
| R1-P2-18 | `build/lib/native-debug.ps1:24,33,42`；`run-native-checks.ps1:27,32,34` | 原生 CDP 链指向已删除的 `app/src-tauri`/`build.ps1`/`tokenscope.exe` 与 3 个不存在脚本 | Tauri/WebView2 已退役，旧 CDP 脚本应清理或重写 | 新 |
| R1-P2-20 | `build-native.ps1:38-44`；`release-desktop.ps1:69-71`；`make-latest-json.js:22` | 硬编码 `app/desktop/target/release`，`CARGO_TARGET_DIR` 下打包旧产物或失败 | 可能发出旧 exe/DLL | 新 |

### 4.2 构建 / CI / 发版 / 文档（6）

| ID | 位置 | 问题 | 触发/影响 | 状态 |
|---|---|---|---|---|
| R1-P2-17 | `ci.yml:5-12,122-126`；`text-encoding.yml:10-14,27-36` | 纯文档提交跳过全部凭据扫描 | 文档中提交 token 无人拦 | 已知 P2-36/P2-15 |
| R1-P2-19 | `native-debug.ps1:12-13`；`stop-app.ps1:6`（`build-native.ps1` 未做实例守卫） | 实例守卫只匹配 `Grandettoken/tokenscope`，漏 `tokenscope-desktop` | 与活动实例并发改 APPDATA | 新 |
| R1-P2-22 | `release-desktop.ps1:43,50`；`release-common.ps1:87-90` | 先设 `GH_TOKEN` 再跑全量门禁，token 被子进程继承 | 凭据暴露面 | 新 |
| R1-P2-23 | `scan-secrets.ps1:156-185`；`ci.yml:125`、`run-gates.ps1:46` 等 | `-SelfTest` 从未被门禁调用 | 扫描器退化仍全绿 | 已知 P2-36/P2-15 |
| R1-P2-24 | `scan-secrets.ps1:235` | PS 5.1 按 ANSI 读 UTF-8，奇数中文字节对齐时 `sk-` 漏检 | 本机发版路径假 CLEAN | 新 |
| R1-P2-25 | `README.md:109,171,202-204`；`RELEASE.md:26,85,88`；`app/README.md:131-134,180` | 仍指向已删除的 `build.ps1`、Tauri 签名流程、旧门禁及已精简的 MiniMax/轮询 UI 入口 | 按文档执行必失败或找不到开关 | 已知 P2-38 |

### 4.3 网关 / 同步协议（5）

| ID | 位置 | 问题 | 触发/影响 | 状态 |
|---|---|---|---|---|
| R1-P2-01 | `gateway_proto/anthropic.rs:543-561` | 并行工具参数交错时重复开 content_block、丢 id/name、参数残缺 | Claude Code/SDK 后续回合失败 | 已知 P2-4/P2-17 |
| R1-P2-02 | `gateway_proto/responses/stream.rs:196-202,216-221` | reasoning summary 与 raw 共用 `(index,"reasoning_content",n)` 键 | 前缀校验失败，SSE error 截断流 | 新 |
| R1-P2-07 | `runtime/sync_flow/remote_links.rs:27-31` | 关闭远程链接同步时撤销失败被 `let _` 吞 | 暂停/需重授权/无令牌时远端旧链接不失效 | 已知 v0.4.1 P2-1 残余 |
| R2-P2-18 | `runtime/vault.rs:76-81,275-296`；`desktop/app.rs:175` | 密钥引用 SQLite 索引只在启动 3s 后重建 | 会话内新引用不生效，首页“模型与端点”找错 | 新 |
| R3-P2-02 | `sync_flow/remote_pull.rs:53,114`；`sync_flow.rs:405-410` | 远程链接缓存不校验 gist/etag/epoch，restore/rotate 不清 | 旧组链接被当新组展示，迟到 pull 覆盖撤销 | 新 |

### 4.4 账号 / 凭据 / 数据归属（7）

| ID | 位置 | 问题 | 触发/影响 | 状态 |
|---|---|---|---|---|
| R1-P2-09 | `config.rs:158-161,291`；`runtime/lib.rs:96-100`；`handlers/mod.rs:416` | CritAlert 通知整条链未接线，默认值还与注释相反 | 跌破红线通知永不响 | 新（parity 计划） |
| R1-P2-10 | `store/snapshots.rs:208-216`；`checkin_run.rs:182,211,420` | `latest_snapshot` 只按 provider，不按账号 scope | 到账核对拿另一账号余额当基线 | 已知 P2-11/P2-2 |
| R2-P2-07 | `core/checkin/mod.rs:1075-1076,1153-1159` | Qoder 任一往期 CLAIMED 即判今天已领，不按活动窗口过滤 | 本期奖励静默丢失 | 新 |
| R2-P2-10 | `runtime/config.rs:12-21,259-263`；`fetch_db.rs:265-271` | 自定义渠道 id 复用，同 key 改定义后旧账被当本账 | 消耗/7 日燃烧数量级失真 | 新 |
| R2-P2-15 | `runtime/models_svc.rs:74-101`；`vault_admin.rs:200` | 模型缓存只校验 adapter/base/manual，不绑密钥指纹 | 换 key 后最长 24h 展示旧模型 | 新 |
| R3-P2-04 | `workbuddy/mod.rs:923-929,981-991`；`fetch.rs:841-846`；`fetch_db.rs:191,228-235` | 刷新槽位无 uin 且排在文件凭据前，指纹却按文件账号 | 换号后旧余额记进新账号账本/到账 | 新 |
| R3-P2-07 | `runtime/vault_sync.rs:99-110`；`core/vault/transaction.rs:26-28` | 渠道自引用默认密钥箱条目时，首次打开设置按“冗余副本”删除唯一密文 | 升级后渠道变 Dangling，不可恢复 | 新（升级回归） |

### 4.5 取数 / 刷新 / 性能（7）

| ID | 位置 | 问题 | 触发/影响 | 状态 |
|---|---|---|---|---|
| R1-P2-11 | `core/google_cloud.rs:387-388`；`view.rs:395` | GC 自身 stale 下限 6h，首页仍按 900s 判陈旧 | 15 分钟后多处 UI 灰显/“N 分钟前” | 新 |
| R1-P2-12 | `qoderweb.rs:318-349`；`fetch_enrich.rs:60-70` | 合法空积分包被判 `Unrecognized` | 显示“结构未识别”，每轮重复打候选端点 | 新 |
| R1-P2-13 | `providers/mod.rs:169-195` | 4SAPI 兜底分支不检查 code/is_active | 失败/停用账户仍 valid=true 写快照 | 新 |
| R1-P2-30 | `runtime/sync_flow.rs:347`；`core/fetch.rs:703` | 自动发布每轮触发完整取数，绕过隐藏态 idle 降载 | 托盘驻留时请求量约 ×5 | 新 |
| R1-P2-31 | `fetch.rs:1083`；`fetch_db.rs:115-127,278-296` | 每渠道每轮构建两次完整视图（含 92 天覆盖扫描） | DB 读放大；进度阶段 accounts=1 标错多密钥 | 新 |
| R3-P2-01 | `core/fetch.rs:521-523,696,708-710` | invalidate 对在途轮次无效，旧轮次完成无条件写回 | 登录/换 key 后首次刷新仍用旧结果 | 新 |
| R3-P2-05 | `core/fetch.rs:424-441,526-528,775-805`；`poll.rs:161-186` | 隐藏限流渠道不从重试表移除，`max(1)` 秒后重试 | 约 1 Hz 全量视图重建 | 新 |

### 4.6 同步载荷 / Android（7）

| ID | 位置 | 问题 | 触发/影响 | 状态 |
|---|---|---|---|---|
| R1-P2-14 | Android `Merge.kt:100-108`；`GroupRepository.kt:215-217` | 单条坏链接/未知枚举使整源 `PAYLOAD_INVALID` | 该 PC 全部渠道/签到/历史消失 | 已知 P2-11 |
| R1-P2-15 | `Merge.kt:207-229`；`GroupRepository.kt:256-266` | `retainMissing` 不按失败来源过滤 | 对端已撤销链接/渠道被 stale 复活 | 已知 P2-12 |
| R1-P2-16 | `SyncStore.kt:23-37,102-113`；`GroupRepository.kt:145-154,262-266` | Keystore 失效死路，无 alias 重建；refresh 保存异常未收敛 | 重扫也失败，只能清数据/重装 | 已知 P2-13 |
| R2-P2-17 | `handlers/checkin_center.rs:148-193` | “全部签到”把 Ok(Outcome) 失败计成功、Gate 已处理计失败 | 可能全失败仍报“N 个完成” | 新 |
| R3-P2-03 | Android `RemoteLinksMergeTest.kt:86-91` | 测试把“无失败标记的缺失也复活”断言成正确 | 正确修复会先撞红测试 | 新 |
| R3-P2-06 | `sync/builder.rs:50-58,154-160,179`；`fetch.rs:906-909`；Android `ChannelFreshness.kt` 等 | 未配置渠道以 `SYNC_UPSTREAM`/`updatedAt=1` 发布 | 手机永久标旧/失败、置顶并计入过期通知 | 新（部分确认） |
| R1-P2-04 | `handlers/sync_admin.rs:176-183`；`runtime/sync_group.rs:185` | 找回旧同步组硬编码 `has_local_source=true` | 来源缺失仍报绿色成功，随后开启同步自相矛盾 | 新 |

### 4.7 网页登录 / 换号（6）

| ID | 位置 | 问题 | 触发/影响 | 状态 |
|---|---|---|---|---|
| R2-P2-01 | `webcapture/browser.rs:100-108` | 登录窗无 `always_on_top`，默认置顶主面板遮挡 | 用户以为窗口没开，180s 超时 | 新（旧链有置顶） |
| R2-P2-02 | `runtime/web.rs:122-125`；`web_google_cloud.rs:200-205` | 交互登录把当前结算账号当 expected | “连接/切换结算账号”必被拒 | 新（旧链 expected=None） |
| R2-P2-03 | `runtime/web.rs:209-229`；`checkin_run.rs:129-133,344` | WorkBuddy 网页复登不清当天 `auth` 封锁 | 当天签到继续被挡，丢一天积分 | 新（旧链有重置） |
| R2-P2-04 | `runtime/config.rs:136-146`；`web.rs:127-135` | 清除登录只删 SQLite 密文，不删 WebView2 Cookie | WorkBuddy/豆包无法真正退出/换号 | 新（旧链清 Cookie） |
| R2-P2-05 | `browser.rs:121-146`；`doubao.rs:200`；`fetch_once.rs:267` | 豆包登录窗用 Edge UA，取数用桌面 UA | 可能触发 710022004 风控 | 新（旧链同一 UA） |
| R2-P2-06 | `core/fetch.rs:533-563`；`google_cloud.rs:500-511`；`weblogin.rs:144-146` | 登录收尾不再真打接口校验会话（probe/gc_tick 死代码） | 旧 Cookie 可能被报“登录成功” | 新 |

### 4.8 设置 / 密钥箱 / 签到状态（4）

| ID | 位置 | 问题 | 触发/影响 | 状态 |
|---|---|---|---|---|
| R2-P2-08 | `runtime/checkin_activity.rs:121-185`；`runtime/checkin.rs:28-33` | Qoder 监测不写 `activity_state` | 可领活动永远不重试，领取按钮死键 | 新 |
| R2-P2-09 | `core/view.rs:330-331,389`；测试 `:1222-1235` | Antigravity 首页仍按 Claude/GPT 窗口判限流 | 首页变红，与缩略卡/裁决相反 | 已知 P2-7 的 view 层残留 |
| R2-P2-11 | `checkin_run.rs:231-265,321,336-350`；`runtime/checkin.rs:73` | config_broken/持续写失败时签到闸门完全不落盘 | 默认 5 渠道全开，约 2.9k 请求/天 | 新 |
| R2-P2-16 | `runtime/vault.rs:85-90,328-339`；`vault_sync.rs:99-115` | 引用密钥箱后默认投影条目被误标“未配置” | 复制/显示/模型按钮被禁用，余量徽标却正常 | 新 |

### 4.9 UI / 交互（2）

| ID | 位置 | 问题 | 触发/影响 | 状态 |
|---|---|---|---|---|
| R1-P2-26 | `handlers/update_part1.rs:278-287`；`main.rs:106-119` | 远程浮层不随形态切换关闭 | 胶囊/紧凑条里渲染整页远程内容 | 新 |
| R1-P2-27 | `handlers/mod.rs:275-282,308-326` | 无焦点 Enter 默认激活第 0 卡，且可穿透远程浮层 | 无焦点环误开详情；层叠状态错乱 | 新 |

## 5. 误报、撤回与订正

| 项 | 结论 |
|---|---|
| R2-P3-45「5s 缓存 saturating_sub 时钟回拨」 | **误报，撤回**：`i64::saturating_sub` 只在溢出饱和，负差不被钳到 0，回拨会触发刷新 |
| 并发「轮询首轮 prune 早于首屏取数」 | **误报，撤回**：循环先睡 60/300s，首屏 refresh 独立先行；仅首屏 >15s 才可能重叠 |
| R1-P1-2 CI self-test 范围 | 订正为仅 4 个 pwsh step；`ci.yml:125` 有显式检查，`text-encoding.yml` 在 bash `-e` 下不受影响 |
| R1-P2-02 Responses 键冲突 | 失败发生在 SSE `error` 事件并截断流，不是 HTTP 502 |
| R1-P2-03 Qoder 盘符猜测 | Qoder 固定 `%LOCALAPPDATA%\Programs\Qoder`；WorkBuddy 才按盘符，且需 live info 文件 |
| R1-P2-08 DB panic 退出码 | `panic=abort` 下为 0xC0000409，不是 101 |
| R1-P2-16 Keystore | `isRefreshing` 按 45s 自然过期，不永久卡死；主结论不变 |
| R1-P2-05 drain / R1-P2-28 字重 | 终审下调为 P3 |
| R2-P2-09 依据 | 应为 DESIGN §8.1（2026-11-15），非 §16/§8.5；缺陷成立 |
| R2-P3-05 GC toast | 是 2 条，不是 3 条 |
| R2-P3-06 豆包 seed_of | 仅缺 `sessionid_ss` 时退化为 anonymous |
| R2-P2-11 config_broken | 不是“只留内存”，而是 `save_config_off_main` 先 refuse，闸门完全不生效 |
| R3-P2-06 未配置渠道 | 未连接 GC 文案是“数据较旧”；PC 首页是直接过滤，不是“排最后” |
| R1-P2-03 本地 helper 执行 | **非 bug，删除**：非提权用户进程调用安装在当前用户目录的第三方官方 helper，不存在权限边界跨越 |
| R1-P2-21 `run-native-checks.ps1` finally | **非 bug/过时，删除**：旧 Tauri+WebView2 CDP 脚本已随架构退役废弃，与 `R1-P2-18` 重复 |
| R1-P2-29 全应用无 Tab 焦点链 | **非 bug，删除**：Iced 0.13 框架边界（非 WebView DOM），已有方向键/Enter/Esc/快捷键体系 |
| R2-P2-12 MiniMax/轮询无 UI | **非代码 bug，删除**：`ui/manage/run.rs:2` 明确为有意精简；过时文档部分已并入 `R1-P2-25` |
| R2-P2-14 自定义 URL 允许 query | **非 bug，删除**：自定义 API 余额接口常依赖 query 参数，禁止会破坏合法接入 |
| R3-P2-03 `RemoteLinksMergeTest.kt` | **非独立 bug，删除**：为 `R1-P2-15` 既有行为的配套单测，已并入 `R1-P2-15` 备注 |
| R1-P2-19 行号订正 | `build-native.ps1:39` 并无实例守卫，实际漏匹配在 `native-debug.ps1:13` 与 `stop-app.ps1:6` |

## 6. 与既有报告的关系（已知未修）

以下与 2026-12-06 两份报告完全重复，v0.4.5 仍未修，修复时应优先清理：

- Anthropic 并行工具交错：P2-4 / P2-17（两轮记录）。
- latest_snapshot 账号 scope：P2-11 / P2-2。
- Android 坏链接整源作废 / retainMissing 复活 / Keystore 死路：P2-11 / P2-12 / P2-13。
- 纯文档提交跳过凭据扫描、scan-secrets 自检未接线：P2-36 / P2-15。
- 发版/构建文档指向旧 Tauri 流程：P2-38。
- 数据库打开失败 panic、托盘静默吞错：P2-27。
- 签到凭据失败双记：P3-11。
- Android 测试不进 CI、未来载荷版本错误码：P2-37 / P3-33。
- 渠道密钥草稿只按 id 清：P3-32。
- 安装器失败不重启/无备份：P1-3 / P2-32 残余。

## 7. 修复优先级建议（只建议，未修复）

1. **更新链**：P1-1（独立下载客户端/空闲超时）、R2-P2-13（launch 失败恢复服务或退出）、R1-P2-06（下载移出维护闸）。
2. **升级数据安全**：R3-P2-07（自引用删除密钥）、R3-P3-20/21（localStorage/旧 profile 迁移与清理）。
3. **账号归属**：R1-P2-10、R3-P2-04、R2-P2-10、R3-P3-18（快照/到账/自定义渠道按账号或定义指纹分段）。
4. **同步可靠性**：R1-P2-14/15/16（Android 合并与 Keystore）、R2-P2-17（全部签到统计）、R3-P2-06（未配置渠道不发布失败态）、R3-P2-02（远程链接缓存代际）。
5. **网页登录**：R2-P2-01~06（置顶、GC 换号、WorkBuddy 复登、清 Cookie、豆包 UA、会话校验）。
6. **网关协议**：R1-P2-01（并行工具交错）、R1-P2-02（Responses reasoning 键）。
7. **签到状态机**：R2-P2-07/08/11（Qoder 活动窗口与 activity_state、config_broken 循环）。
8. **性能**：R1-P2-31（视图双建）、R1-P2-30（发布绕过 idle）、R3-P2-05（隐藏渠道 1 Hz）。
9. **密钥箱/设置**：R2-P2-15/16/18。
10. **工程门禁**：P1-2（CI 自检）、R1-P2-18/19/20/22/23/24（旧 CDP 清理/实例守卫/TOKEN/自检/编码）、R3-P3-16（verify-signature 自检）。

## 8. 覆盖范围与残余风险

- 覆盖：四个 Rust crate、Android、build/CI/发版脚本、contract、文档与实现一致性；维度含正确性、并发/时序、
  安全与凭据、性能、视觉/布局、交互与键盘、升级迁移、测试与门禁有效性。
- 未覆盖：真实安装/卸载/覆盖升级、真实账号与上游、真机多 DPI/多屏、真实 GitHub/豆包/WorkBuddy/Qoder 登录、
  `app/desktop/vendor/` 第三方代码逐行、NSIS/杀软/AppLocker 交互。
- 残余风险：安卓真机行为、网页会话服务端策略变化、第三方上游接口变动、多实例/多会话场景仍未实测；
  本报告为静态审查结论，不替代真机验收。
- 已于 2026-12-08 完成全部 49 条有效缺陷（P1 2 条 + P2 47 条）的方案设计与修复，并通过 `build/run-gates.ps1`（958 Rust 测试 + 静态门禁 + 凭据扫描）及 Android `:app:testDebugUnitTest` 全量验证（详单见 `docs/plan/full-audit-2026-12-08-fix-plan.md`）。
