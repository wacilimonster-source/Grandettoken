# Grandettoken 全量审查第 2 轮报告（2026-12-08）

> 基线：`c107dca`（v0.4.5），工作树仅第 1 轮报告未跟踪。只读审查，未修改任何业务代码。
> 第 2 轮由两部分组成：
> 1. **逐条复查第 1 轮全部 P1/P2**（33 条：P1 2 + P2 31），由 3 个独立子代理重读源码确认；
> 2. **6 个新角度独立全量审查**（安装/更新/卸载链、DB/配置/迁移、Antigravity/签到、网页会话、
>    设置/渠道/密钥箱、契约/跨端/文档），每个方向完成后由独立子代理交叉复核。
> 结果：第 1 轮 P1/P2 **全部仍存在**（0 条已修复、0 条误报）；新增 **18 条 P2**、**约 49 条 P3**；
> 另有 10 余条与既有 2026-12-06 报告完全重复，已在 §5 标注、不重复计数。

## 1. 第 1 轮 P1/P2 复查结论

33 条全部仍存在。订正/补充如下（详细证据见第 1 轮报告对应条目）：

| 第 1 轮条目 | 结论 | 本轮订正/补充 |
|---|---|---|
| R1-P1-1 updater 20s 下载超时 | 仍存在 P1 | 无订正；下载路径无 Range/重试 |
| R1-P1-2 CI self-test 覆盖 | 仍存在 P1，范围收窄 | 仅 4 个 `shell: pwsh` 步骤（ci.yml:92-94/97-100/103-106/109-112）；`ci.yml:125` 有显式 `$LASTEXITCODE` 检查，`text-encoding.yml` 跑在 bash `-e` 下不受影响 |
| R1-P2-01 Anthropic 并行工具交错 | 仍存在 P2 | 无订正；既知 P2-4/P2-17 两次未修 |
| R1-P2-02 Responses reasoning 键冲突 | 仍存在 P2 | 失败发生在 SSE 阶段（OpenAI error 事件）并截断流，不是 502 |
| R1-P2-03 WorkBuddy 任意盘符执行 | 仍存在 P2 | Qoder 并非按盘符猜测（固定 `%LOCALAPPDATA%\Programs\Qoder`）；WorkBuddy 还需存在 `workbuddy-desktop*.info` 凭据文件，仍属“本地可写即执行” |
| R1-P2-04 找回同步组硬编码成功 | 仍存在 P2 | 无订正 |
| R1-P2-05 drain 空等待 | 仍存在 P2 | 不会截断事务，是“丢失在途写”；真实丢失窗口窄，可按 P3 处理 |
| R1-P2-06 下载期持 maintenance 闸 | 仍存在 P2 | 无订正 |
| R1-P2-07 远程链接撤销失败被吞 | 仍存在 P2 | 风险集中在暂停/需重授权/无令牌分支；自动同步正常时下一周期会用空列表覆盖 |
| R1-P2-08 DB panic | 仍存在 P2 | `panic=abort` 下退出码为 0xC0000409，不是 101 |
| R1-P2-09 CritAlert 未接线 | 仍存在 P2 | 无订正 |
| R1-P2-10 latest_snapshot 跨账号 | 仍存在 P2 | 无订正 |
| R1-P2-11 GC 15 分钟误判陈旧 | 仍存在 P2 | 无订正 |
| R1-P2-12 Qoder 空积分包 | 仍存在 P2 | 无订正 |
| R1-P2-13 4SAPI 兜底不校验状态 | 仍存在 P2 | 兜底块实际行号 :169-195 |
| R1-P2-14 Android 单条坏链接整源作废 | 仍存在 P2 | 渠道名 emoji 不触发（PC 按字节 ≤40）；host emoji 仍可触发 |
| R1-P2-15 Android retainMissing 复活 | 仍存在 P2 | 无订正 |
| R1-P2-16 Android Keystore 死路 | 仍存在 P2 | KEY_INVALID 会话中途可达；`isRefreshing` 按 45s 自然过期，不永久卡住 |
| R1-P2-17 纯文档跳过凭据扫描 | 仍存在 P2 | 无订正 |
| R1-P2-18 原生 CDP 链失效 | 仍存在 P2 | 无订正 |
| R1-P2-19 实例守卫漏 tokenscope-desktop | 仍存在 P2 | 无订正 |
| R1-P2-20 CARGO_TARGET_DIR 旧产物 | 仍存在 P2 | 无订正 |
| R1-P2-21 停止失败跳过数据恢复 | 仍存在 P2 | 无订正 |
| R1-P2-22 GH_TOKEN 暴露 | 仍存在 P2 | 仅 `gh` 未登录的 credential fallback 路径 |
| R1-P2-23 scan-secrets 自检未调用 | 仍存在 P2 | 无订正 |
| R1-P2-24 scan-secrets ANSI 解码 | 仍存在 P2 | 取决于奇数/偶数字节对齐 |
| R1-P2-25 发版文档指向旧流程 | 仍存在 P2 | 另含 app/README:176/392 的 Tauri 残留 |
| R1-P2-26 远程浮层不随形态关闭 | 仍存在 P2 | 无订正 |
| R1-P2-27 Enter 默认激活/穿透浮层 | 仍存在 P2 | 无订正 |
| R1-P2-28 semibold/num 常规字重 | 仍存在 P2 | 纯视觉，可按 P3 处理 |
| R1-P2-29 无 Tab 焦点链 | 仍存在 P2 | 无订正 |
| R1-P2-30 同步发布绕过 idle | 仍存在 P2 | 无订正 |
| R1-P2-31 每轮两次 build_view | 仍存在 P2 | 补充：进度阶段 `accounts=1`，多密钥标记在首屏渐进渲染时错误 |

第 1 轮报告本身需按上表订正的条目：R1-P1-2 范围、R1-P2-02 错误阶段、R1-P2-03 Qoder 描述、
R1-P2-08 退出码、R1-P2-16 的 isRefreshing 说法、R1-P2-31 的 accounts=1 补充。

## 2. 新发现 P2（18 条）

### R2-P2-01 网页登录窗不置顶，默认置顶面板会把它压住

- 位置：`app/webcapture/src/browser.rs:100-108`；默认 `always_on_top: true`（`app/core/src/config.rs:263`、`app/desktop/src/app.rs:203-219`）。
- 证据：`WindowBuilder::new().with_title(...).with_inner_size(...)`，无 `.with_always_on_top`。
- 触发：任意网页登录且主面板与登录窗重叠。
- 影响：登录页被 topmost 面板遮挡，用户以为窗口没开；再点登录得到“已在进行中”，180 秒后超时。旧 Tauri 链路所有登录窗均显式置顶。
- 期望 vs 实际：期望登录窗始终在面板之上；实际普通窗口。复核确认 P2。

### R2-P2-02 Google Cloud「连接/切换结算账号」在新链路必然被拒

- 位置：`app/runtime/src/web.rs:122-125`；`app/runtime/src/web_google_cloud.rs:200-205`；`app/core/src/google_cloud.rs:278-279`。
- 证据：交互登录把当前结算账号传给 `expected`；不匹配即 `Err("结算账号已变化，请重新连接")`。旧链路交互登录 `expected=None`。
- 触发：已连接账号 A，点“连接/切换结算账号”，在登录窗换成账号 B。
- 影响：B 的结果被丢弃并提示重新连接，但再点仍是 expected=A；WebView2 profile 已是 B，账本仍选 A，下一轮自动刷新以 B 身份访问 A 的赠金页失败，直到先“停止连接”。旧版切换可用。
- 期望 vs 实际：期望交互登录不受旧 selected 约束。复核确认 P2。

### R2-P2-03 WorkBuddy 网页复登不再解除当天 `auth` 签到封锁

- 位置：`app/runtime/src/web.rs:209-229`；`app/runtime/src/checkin_run.rs:129-133,344`；`app/core/src/checkin/mod.rs:583-596`。
- 证据：复登成功只写 `web_session_v1`/`web_session_at`，不回写签到状态；`done_for_day` 把 `auth` 视为当天已处理。
- 触发：当天先以 auth 失败，随后“重新登录 WorkBuddy 账号”成功。
- 影响：手动/自动签到当天继续报“今天已处理过（auth…）”，白丢一天积分；旧 `weblogin_cmds.rs:123-148` 显式重置 `last_code/attempts/next_try_at`。复核确认 P2（回归）。

### R2-P2-04 「清除登录」不删除 WebView2 会话 Cookie，无法真正退出/换号

- 位置：`app/runtime/src/config.rs:136-146`；`app/runtime/src/web.rs:127-135`；`app/desktop/src/ui/manage/channels_keyring.rs:93-99`。
- 证据：只 `delete_key` + `delete_setting("web_session_v1:…")`；profile 目录只有 Qoder switch 分支 `remove_dir_all`。
- 触发：WorkBuddy/豆包“清除登录”后再“登录 X 账号”。
- 影响：登录窗带旧 profile 打开，服务端 302 立即落地，捕获的仍是上一账号；这两个渠道无“切换账号”按钮，无法从 UI 换号。旧版调 `webview_cookies::clear` 并读回确认。复核确认 P2。

### R2-P2-05 豆包登录窗不冒充桌面端 UA，与取数 UA 分叉

- 位置：`app/webcapture/src/browser.rs:121-146`；`app/core/src/doubao.rs:200`；`app/core/src/fetch_once.rs:267`。
- 证据：登录窗 `WebViewBuilder` 无 `with_user_agent`，用 WebView2 默认 Edge UA；取数侧发 `DoubaoDesktop/...`。旧 `doubao_web.rs:44-46` 显式同一 UA 并注明这是 710022004 的典型触发形态。
- 触发：每次用网页会话取豆包额度。
- 影响：Cookie 在 Edge UA 签发、在桌面 UA 使用，命中风控后静默 30 分钟。复核确认 P2。

### R2-P2-06 网页登录收尾不再校验会话，旧 Cookie 可能被报“登录成功”

- 位置：`app/core/src/fetch.rs:502-560`（`probe`/`probe_qoder_web` 无生产调用）；`app/core/src/google_cloud.rs:500-511`（`gc_tick` 仅测试）；`app/core/src/weblogin.rs:144-146`（`is_post_login` 仅测试）。
- 触发：登录窗捕获到旧会话 Cookie（豆包 `/chat` 立即落地、Qoder 旧会话）。
- 影响：登录成功只凭 Cookie 形状/落地路径，不再真打接口验证；旧 Cookie 被报成功，下一轮取数失败。旧链路在收尾前调用 probe/probe_qoder_web 真验证；GC 的 90 秒超时提示（acceptance C6）也随之丢失。
- 复核：由 P3 上调为 P2（死代码导致校验链整体消失）。

### R2-P2-07 Qoder 往期 `CLAIMED` 被当成“今天已领”，可吞掉本期奖励

- 位置：`app/core/src/checkin/mod.rs:1075-1076,1153-1159`。
- 证据：`"CLAIMED" => { pick.already = true; }`，不按活动 `startAt/endAt` 与当前周期窗口过滤；`tests.rs:482-492` 自述“上一期已领、这一期可领”是常态。
- 触发：10:00–10:20 抖动窗口内本期活动尚未发布，列表仍有上一期 CLAIMED；或本期只有 `VIEW_DETAILS + CLAIMABLE`。
- 影响：`Already` 被 `done_for_day` 算当天完结，自动/手动不再重试，本期积分静默丢失。与 R2-P2-08 叠加可在跨周期首个检查撞上旧 CLAIMED 时整天丢分。复核 P2（单看 P3）。

### R2-P2-08 Qoder 活动监测不写 `activity_state`，可领活动永远不触发重试

- 位置：`app/runtime/src/checkin_activity.rs:121-185`；`app/runtime/src/checkin.rs:28-33`；UI `checkin_sections.rs:35-38,199-203`。
- 证据：监测只写 `activity_history/latest_activity/last_activity_check_at`；`activity_ready_today` 只读 `activity_state`。
- 触发：当天首次签到得出 inactive/already/manual，随后每小时监测发现新的 CLAIMABLE 活动。
- 影响：`activity_ready_today` 恒 false，`blocks_today && !ready` 一直成立；活动详情显示“可领取”但按钮 `on_press_maybe(None)`，当天积分仍丢，且会发“有可领取奖励”的 toast 却没有入口。复核确认 P2。

### R2-P2-09 Antigravity 首页标准卡仍按 Claude/GPT 窗口判限流

- 位置：`app/core/src/view.rs:330-331,389`；测试 `view.rs:1222-1235`。
- 证据：`is_limited` 仍 `v.limited || v.windows.iter().any(|w| w.status == "rate-limited")`；Antigravity producer 的 `limited` 已只算 Gemini（`antigravity.rs:805-808`），但首页标准卡直接用全量 windows。
- 触发：3p-5h/3p-weekly 打满，Gemini 周窗与 5h 健康。
- 影响：首页状态点变红、Tone Bad、绑定窗显示 Claude/GPT，违反 DESIGN §16 与 AGENTS §8.5；缩略卡已按 Gemini 过滤，两形态结论相反。测试还钉住旧行为。复核维持 P2（2026-12-06 P2-7 的 view 层残留）。

### R2-P2-10 自定义渠道删后复用 id 且同 key 改定义，旧账被新定义当成本账

- 位置：`app/runtime/src/config.rs:12-21,259-263`；`app/core/src/fetch_db.rs:265-271`；`app/core/src/fetch_view.rs:947-953`；`app/core/src/fetch.rs:456-470`。
- 证据：`next_custom_id` 取“最小空号”；快照只按 `(provider_id, key_fp)` 记录；`forget_channel` 只清 settings/内存，不删 snapshots。
- 触发：删除自定义渠道后新增，复用同一 id，填同一把 key 但改 URL/path/scale/unit。
- 影响：旧定义余额进入新渠道的 `consumption_since`/`consumed_in_window`，单次日/周消耗可数量级失真，7 日燃烧与 shortage 判定被放大。复核确认 P2。

### R2-P2-11 配置损坏/持续写失败时签到闸门不落盘，约 2.9k 请求/天

- 位置：`app/runtime/src/checkin_run.rs:231-265,321,336-350`；`app/runtime/src/checkin.rs:73`；`app/core/src/store/checkin.rs:117-129`。
- 证据：`let _ = self.save_config_off_main(...)`；`refuse_if_config_broken()` 时直接跳过保存；`checkin_of_day` 无生产调用者。
- 触发：`Config::try_load` 解析失败（config_broken）或 `set_setting("config")` 持续失败。
- 影响：`last_day/last_code/next_try_at` 无法持久化，每 300s 全量重试；config_broken 下默认 5 个签到渠道全开，监控+签到约 2.9k 请求/天，并持续写 already/no_cred 流水。复核确认 P2（比初审描述更严重：不是“只留内存”，是闸门完全不生效）。

### R2-P2-12 README 承诺的 MiniMax 回写开关不存在，只能靠环境变量关闭

- 位置：`README.md:171,109`；`app/desktop/src/ui/manage/run.rs:2`；`app/desktop/src/msg.rs:139-146`。
- 证据：README 称“设置 → 刷新与启动 → MiniMax 凭据可关”“轮询可在设置里改”；实际该页只渲染自启/更新/热键，`ToggleMinimaxWriteback/SetActiveInterval/...` 只剩 msg/handler，UI 零构造点。
- 触发：用户按 README 想关闭 MiniMax 令牌回写或修改轮询。
- 影响：`minimax_writeback` 默认 true，会把轮换后的明文 token 回写客户端 `auth.json`；AGENTS §2.4“可关闭”在 UI 层不成立，只能 `MINIMAX_NOWRITEBACK=1`。复核确认 P2。

### R2-P2-13 更新安装器启动失败后网关/Commander 已停机且不恢复，状态仍显示运行

- 位置：`app/runtime/src/updater.rs:341-350,244-248,359-364`；`app/runtime/src/maintenance.rs:70-79`；`app/runtime/src/gateway_svc.rs:395-399`；`app/desktop/src/handlers/update_overlay.rs:128-168`。
- 证据：`quiesce()` 先 `stop_services_for_exit()`；随后 `launch(&path)?` 失败时 `PreparedUpdate` Drop 把 phase 复位 Idle，但服务不回滚；`gateway_shutdown` 不调用 `set_gateway_running(false)`。
- 触发：下载/验签成功，`Command::spawn` 两次失败（AppLocker/SRP/Defender 阻止 `%TEMP%` exe、文件被隔离）。
- 影响：应用继续运行并显示 Failed，但网关/Commander 已停；`gateway_running` 仍 true，底栏显示运行，外部客户端静默连不上；无自动恢复。
- 复核确认 P2（启动失败概率低，但后果持续）。

### R2-P2-14 自定义渠道 URL 允许内嵌凭据，凭据进明文配置/界面/诊断日志

- 位置：`app/core/src/custom.rs:73-87,196-202`；`app/desktop/src/ui/manage/channels_custom.rs:162-174`；对照 `app/core/src/vault.rs:10-22`。
- 证据：只校验 `http(s)://` 前缀；`https://user:pass@host` 或 `?key=...` 原样存 SQLite；测试成功行把 `url_used` 展示到界面；失败时 reqwest Display 写入 diag.log（userinfo 不被 redact）。
- 触发：用户粘贴带 userinfo/token 的余额接口 URL。
- 影响：违背该模块“密钥只进 Windows 凭据管理器”的自述；日志可能泄露 userinfo。复核确认 P2。

### R2-P2-15 可用模型目录缓存不绑定密钥指纹，换 key 后仍展示旧 key 模型

- 位置：`app/runtime/src/models_svc.rs:28-46,74-86,96-101`；`app/desktop/src/handlers/vault_models.rs:23-27,81-85`；`vault_admin.rs:200`。
- 证据：缓存命中只校验 `fresh && same_adapter && same_base && manual_matches`；4SAPI 连 base 都不比；切页签从 SQLite `or_insert` 回灌，`clear_for` 只清内存。
- 触发：换 key/换账号后展开模型或点拉取。
- 影响：最长 24h 展示上一把 key 的模型/单价，复制三件套用错模型名；UI 不显示 `fetched_at`。复核确认 P2。

### R2-P2-16 渠道改为「引用密钥箱」后默认条目被误标“渠道未配置密钥”

- 位置：`app/runtime/src/vault.rs:85-90,328-339`；`app/runtime/src/vault_sync.rs:99-115`；`app/desktop/src/ui/manage/vault.rs:240,266,281-283,321,420`。
- 证据：`find_unavailable_defaults` 只把 `Resolved::Inline` 当可用，`Resolved::Vault` 被判未配置；同一卡片头部 `linked_channel_badge` 仍按 `has_key` 显示绿色余量徽标。
- 触发：渠道卡“引用密钥箱…”选任意自建条目后进入密钥箱。
- 影响：红色“渠道未配置密钥”，复制/显示明文/模型按钮全部禁用，模型区提示回渠道配置；用户可能被引导粘贴内联 key，反而破坏引用。复核确认 P2。

### R2-P2-17 「全部签到」把 Outcome 失败计成功、把已处理计失败

- 位置：`app/desktop/src/handlers/checkin_center.rs:148-193`；对照 `checkin_text.rs:419-459`、`runtime/checkin_run.rs:129-132`。
- 证据：`Ok(_) => ok += 1`；`Failed/Retry/AuthNeeded/BadShape` 都返回 `Ok(Outcome)` 被计完成；Gate“今天已处理”返回 `Err` 被计入 failed。
- 触发：点“全部签到”（该按钮只在 `!all_done` 时显示，通常包含已签渠道）。
- 影响：可能全部渠道都没签成功仍报“N 个渠道签到完成”；已签渠道被列进失败名单；与单渠道 `outcome_toast` 判定相反。复核确认 P2（与 Antigravity 方向 C5 合并为本条）。

### R2-P2-18 密钥引用 SQLite 索引只在启动时重建，会话内新引用不生效

- 位置：`app/runtime/src/vault.rs:76-81,275-296`；`app/runtime/src/config.rs:155-171`；`app/core/src/store/vault.rs:141-196`；`app/desktop/src/app.rs:175`；`handlers/vault_models.rs:95-121`。
- 证据：`spawn_vault_ref_rebuild` 仅启动后 3 秒一次；`set_key_ref` 只写 keyring；`vault_ref_set` 生产零调用。
- 触发：渠道卡设置/清除“引用密钥箱”后不重启。
- 影响：`referrers` 是启动快照，卡片不显示“正被使用”、不显示渠道余量徽标；首页“模型与端点”会打开默认卡或报“尚未关联”；解除引用后旧“正被使用”残留到重启。复核确认 P2。

## 3. 新发现 P3（约 49 条）

### 3.1 网页会话（6）

| ID | 位置 | 问题 | 触发/影响 | 复核 |
|---|---|---|---|---|
| R2-P3-01 | `core/fetch.rs:477-480`；`runtime/web.rs:170-172` | `forget_qoder_web` 零调用，Qoder 换网页账号后失败沿用旧逐包缓存 | 旧账号到期被挂新会话名下 | 确认 |
| R2-P3-02 | `README.md:81`；`runtime/web.rs:73-89,220-225` | 称豆包网页会话“不落盘”，实际 DPAPI seal 后写 SQLite settings | 披露口径不符 | 确认（P2-30 相关） |
| R2-P3-03 | `runtime/web.rs:298`；`web_google_cloud.rs:56-59`；`webcapture/browser.rs:123-140` | GC nonce 用时间戳且父进程不校验；导航白名单全放行（旧版随机 nonce+校验+仅 https） | 伪造/过期 payload；http/file 页面可加载 | 确认 |
| R2-P3-04 | `webcapture/browser.rs:180-193` | Cookie 异步回调 Err 只设 error 不退出，最终被“登录超时”覆盖 | 真实 WebView2 错因丢失 | 确认（P3-18 同症状） |
| R2-P3-05 | `runtime/web.rs:163-169`；`handlers/mod.rs:417-432` 等 | 网页登录成功弹 2 条 toast（GC 3 条），首条带裸渠道 id | 提示重复/暴露内部 id | 确认 |
| R2-P3-06 | `core/doubao.rs:123-136`；`fetch_once.rs:196-200` | `seed_of` 未剥离 `cookie:` 前缀，首对为 sessionid 时指纹退化为 anonymous | 多账号共用设备指纹 | 确认 |

### 3.2 Antigravity / 签到（9）

| ID | 位置 | 问题 | 触发/影响 | 复核 |
|---|---|---|---|---|
| R2-P3-07 | `core/checkin/mod.rs:396-397` | Qoder `due_now` 用当天分钟数，10:00 前开机不补签上一周期 | 窄窗丢一天奖励 | 部分确认，P2→P3 |
| R2-P3-08 | `runtime/checkin_run.rs:196-202,238-242` | 回查 AuthNeeded/Inactive/BadShape 被 `_ => Confirming` 吞，写“平台已收到领取请求” | 凭据失效/结构变化被延迟且无告警 | 确认，P2→P3 |
| R2-P3-09 | `core/checkin/mod.rs:592,646-671` | `shape` 计入 done_for_day 但不按版本失效 | 升级修好解析后当天仍被挡，无手动重试 | 确认 |
| R2-P3-10 | `handlers/checkin_center.rs:42`；`ui/manage/checkin_sections.rs:401,434` | 90 天流水每渠道只查/展示 120 条；单渠道筛选时截断提示不可达 | 较早日志静默缺失 | 部分确认 |
| R2-P3-11 | `core/antigravity_accounts.rs:279-280,45-52` | 自定义 CLI 路径错误被吞成“未检测到 agy CLI”；路径变更在冷却期报“冷却结束后生效” | 误导排查，最长 2 小时 | 确认 |
| R2-P3-12 | `core/antigravity_accounts.rs:235-251` | `-p /usage` 兜底在 async 上下文同步阻塞 35s 并持全局 GATE | 阻塞 tokio worker 与后台取数 | 确认 |
| R2-P3-13 | `core/antigravity_accounts.rs:100-103` | 账本全局单水位，时钟回拨后新观测被静默丢弃 | 当前账号/配额冻结到墙钟追过 | 确认 |
| R2-P3-14 | `core/minimax.rs:628-635`；`core/checkin/mod.rs:182-184` | 服务端按本地 timezone_id 定“今天”，幂等键用北京日 | 非 UTC+8 期间误报“今天已处理”，监测链约 1 小时自愈 | 部分确认 |
| R2-P3-15 | `core/view.rs:1222-1235` | 测试仍断言 Antigravity 首页标准卡按 Claude/GPT 限流变红 | 与 R2-P2-09 同源，测试钉住错误行为 | 确认 |

### 3.3 DB / 配置 / 迁移（7）

| ID | 位置 | 问题 | 触发/影响 | 复核 |
|---|---|---|---|---|
| R2-P3-16 | `core/fetch_db.rs:191-206,228-239` | `insert_grant` 与 `record_fp` 两次 autocommit | 中断/失败落在两句间会重复或漏记一笔到账 | 确认 |
| R2-P3-17 | `core/store/snapshots.rs:46-61`；`fetch_db.rs:166-178` | `adopt_orphan_snapshots` 把全部空指纹行认领给当前 key | 升级前换过 key 的用户两本账合并，首日假消耗 | 确认 |
| R2-P3-18 | `core/store/mod.rs:132-137`；`snapshots.rs:699-709` | 同秒快照 `remaining ASC` 与注释/测试写的 `id ASC` 不一致 | 实际为性能改造的有意确定性排序；属注释腐烂，不会重复计跌幅 | 部分确认 |
| R2-P3-19 | `core/store/snapshots.rs:814,820-821,887-893` | 归档要求 `ts < before_ts+86400`，关机跨过 90 天清理线多日的那一跳永久丢失 | 长期趋势静默偏小 | 部分确认（触发条件订正） |
| R2-P3-20 | `core/fetch_view.rs:694-756`；对照 `:130` | 降级/复用快照时 peak/claim/expiry/web-session 用 `updated_at`，窗口起点与套餐摊销用真实 now | 同一卡片混用两个时间基准 | 部分确认（P3-9/P3-16 相关） |
| R2-P3-21 | `runtime/lib.rs:311-327,194-197`；`core/sync/profile.rs:79-95` | 主配置与 sync profile 两次独立提交，“原子”注释不成立 | 中断后重启旧档案覆盖新同步组 | 确认 |
| R2-P3-22 | `core/fetch_view.rs:728-738`；`core/weblogin.rs:122`；`runtime/web.rs:213-215` | 网页会话年龄提示读全局 WorkBuddy key | Doubao 卡片显示 WorkBuddy 的会话年龄 | 确认 |

### 3.4 契约 / 跨端 / 文档（9）

| ID | 位置 | 问题 | 触发/影响 | 复核 |
|---|---|---|---|---|
| R2-P3-23 | `README.md:34`；`desktop/main.rs:349`；`window_form.rs:131-135` | README 承诺可缩放 360×480–760×940、720 自动双列、“默认大小”按钮；实际 `resizable:false`、固定 480/860×820、无按钮 | 文档失实 | 确认，P2→P3 |
| R2-P3-24 | `contract/README.md:340-342`；`runtime/sync_group.rs:80,121` | 重生成同步码缺“迁移未完成”判定/旧中继处理；旧 Gist ID 取后 `let _ = expected` | UI 已提示“旧中继未删除”，但其他 PC 仍写旧组无提示 | 部分确认 |
| R2-P3-25 | `core/sync/crypto.rs:203-207`；`Crypto.kt:126-131` | 外壳版本不符返回 `SYNC_UNSUPPORTED_VERSION`，契约要求 `SYNC_ENVELOPE_INVALID` | 错误码契约漂移（两端一致，互操作不受影响） | 确认 |
| R2-P3-26 | `core/sync/builder.rs:265-268` | 同步 history 用当前 UTC 偏移推 7 天窗口，DST 下非本地自然日 | 历史日边界错 1 小时 | 确认（R1-P3-30 同类） |
| R2-P3-27 | `contract/README.md:324-326,403,408-409` | 契约仍称 Android GitHub 登录/检查更新未实现，实际已实现 | 验收范围误判 | 确认 |
| R2-P3-28 | `contract/README.md:350-373`；`core/sync/error.rs:26,28`；`SyncException.kt:30` | 错误码表缺 `SYNC_EMPTY_GROUP/SYNC_LIMIT/SYNC_QR` | 状态码契约不完整 | 确认 |
| R2-P3-29 | `README.md:234-236`；`DESIGN.md:29,448` | README 技术栈仍写 Tauri + 纯静态 HTML；DESIGN 仍承诺“无云同步/不做汇率”，与 gist 同步/汇率/优惠矛盾 | 文档自相矛盾 | 确认（P2-38 相关） |
| R2-P3-30 | `core/sync/model.rs:634,640` | `sanitize_name` 用 `len()>40`（字节）判敏感，14 个中文字符即回退“自定义渠道” | 同步端显示名丢失 | 确认 |
| R2-P3-31 | `runtime/lib.rs:58-60,77`；`gateway_svc.rs:124-137`；`handlers/mod.rs:478` | `ServiceStatusChanged` 从未 emit，`commander_phase` 从未写入 | 死事件/死字段，底栏暂用独立快照 | 确认 |

### 3.5 安装 / 更新 / 卸载（7，另 R2-P2-13）

| ID | 位置 | 问题 | 触发/影响 | 复核 |
|---|---|---|---|---|
| R2-P3-32 | `desktop/handlers/update_overlay.rs:172-177`；`native-installer.nsi:63-67,78-79` | spawn 成功后应用立即退出；安装器 File 失败/中止不重启旧版、无 exe 备份 | 条件性无可运行版本 | 确认，P2→P3；与 P1-3/P2-32 部分重复 |
| R2-P3-33 | `handlers/update_overlay.rs:78-81`；`handlers/mod.rs:66-75`；`runtime/config.rs:28-30` | 失败检查 `checked_now=true` 被 UI 镜像进 `last_check_at` 并随设置落库 | 24h 自动更新被静默停掉 | 确认 |
| R2-P3-34 | `handlers/update_overlay.rs:77-78`；`subscriptions.rs:91-96`；`ui/manage/about.rs:96-99` | `UpdateChecked` 无条件复位 `about_update_dismissed`，10 分钟节流空响应也复位 | 用户关闭的更新提示反复出现 | 确认 |
| R2-P3-35 | `native-installer.nsi:106-109`；`runtime/commander.rs:190-193` | 卸载只删 3 个文件，非空目录 RMDir 静默失败；Commander npm 树（本机 228MB）与旧快捷方式残留 | 卸载残留 | 确认（P2-32 部分重复） |
| R2-P3-36 | 旧 `hooks.nsh`（v0.3.89）；当前 `desktop/main.rs:321-330`；`native-installer.nsi` | `--cleanup-inject` 钩子与命令已删除，升级/卸载不再摘除写进外部 CLI 的托管配置 | 第三方 CLI 指向已消失网关 | 确认 |
| R2-P3-37 | `runtime/updater.rs:257-263,287` | 安装包下载无 `error_for_status()`，404/5xx/登录页被当安装包验签 | 误报“签名校验未通过” | 确认（R1 补充 S2 同源） |
| R2-P3-38 | `runtime/updater.rs:289-296` | 安装包写 `%TEMP%` 后无清理；本机残留 0.4.1/0.4.2/0.4.4/0.4.5 | 每版约 5.6MB 长期累积 | 确认 |

### 3.6 设置 / 渠道 / 密钥箱（6，另 R2-P2-14~18）

| ID | 位置 | 问题 | 触发/影响 | 复核 |
|---|---|---|---|---|
| R2-P3-39 | `handlers/vault_models.rs:30-60`；`vault_models_state.rs:87-100` | 拉取模型回执无代际，编辑密钥/端点后旧回执写入新卡片 | 显示旧端点模型，需再刷新 | 确认 |
| R2-P3-40 | `handlers/channels_admin.rs:150-174` | 保存渠道密钥成功回执无条件清空当前草稿 | 保存期间新输入被静默丢弃 | 确认（P3-32 重复） |
| R2-P3-41 | `ui/manage/gateway_publish_form.rs:194-203`；`handlers/gateway_admin.rs:144-159`；`runtime/gateway_svc.rs:45-76` | 编辑已上架渠道时“回写端点”开关可点，但 `UpdateInput` 无该字段 | 切换被静默丢弃并复位 | 确认 |
| R2-P3-42 | `handlers/update_part4.rs:197-211`；`gateway_admin.rs:334-363`；`runtime/gateway_publish.rs:275-277` | 模型白名单单项点击基于旧 status 计算整份覆盖 | 快速连点丢前一次勾选/取消 | 确认 |
| R2-P3-43 | `handlers/update_part3.rs:192-194`；`ui/manage/vault_form.rs:346-368` | 删除确认首屏传空引用，先显示“密文无法恢复” | 危险后果推迟到第二次确认才披露 | 确认 |
| R2-P3-44 | `handlers/channels_claim.rs:184-186`；`ui/manage/channels_order.rs:341-346` | 积分记录读取失败写空列表，toast 消失后显示“近 30 天暂无记录” | 把读取失败伪装成无记录 | 确认 |

### 3.7 第 1 轮复查补充（3）

| ID | 位置 | 问题 | 触发/影响 | 复核 |
|---|---|---|---|---|
| R2-P3-45 | `core/fetch.rs:698-705`；`runtime/poll.rs:89-97` | ~~5s 复用/唤回新鲜度用 `saturating_sub`，时钟回拨被当成“刚刚更新”~~ | **第 3 轮终审判定为误报并撤回**：`i64::saturating_sub` 只在溢出时饱和，普通负数不会被钳到 0，`(0..5).contains(&-100)` 为 false，时钟回拨仍会触发刷新 | 误报 |
| R2-P3-46 | `runtime/sync_flow.rs:320-332` | 自动发布失败的 `save_sync_fields` 被 `let _` 吞掉 | 错误/退避不落盘，用户看不到失败 | 确认 |
| R2-P3-47 | `build/win-style.ps1:11,38,49` | 仍按 `Grandettoken/tokenscope` 进程名与 `Tauri Window` 类找主窗，现役 iced/winit 必然报 0 个窗口 | AGENTS/DESIGN 仍要求用它做窗口样式断言 | 确认 |
| R2-P3-48 | `build/release-android.ps1:61` | Android 发版只跑正式检查，不跑 `--self-test`，也不调 run-gates | 负向控制未验证 | 确认 |
| R2-P3-49 | `.github/workflows/ci.yml` 等 | 无任何 Gradle/Kotlin 编译或测试 job | Android 编译回归只在本地发版暴露 | 确认（P2-37 重复） |

## 4. 与既有报告的完全重复项（不重复计数）

- Android 测试不在 CI：2026-12-06 P2-37。
- Android 未来载荷版本归 PAYLOAD_INVALID：P3-33。
- 快照/到账/签到写失败只 `eprintln`/`let _`：P2-14 / v0.4.1 P2-22（已知 P2，未修）。
- 渠道密钥草稿只按 id 清：P3-32。
- 安装器失败不重启/无备份：P1-3 / P2-32 的残余。
- 发版文档 Tauri 残留：P2-38 / R1-P2-25。
- Android 登录页无滚动：P3-26（第 1 轮已列 R1-P3-19）。

## 5. 误报与降级

| 第 2 轮候选 | 复核结论 |
|---|---|
| README 可缩放面板（初审 P2） | 纯文档失实，降 P3（R2-P3-23） |
| 安装器失败无回滚（初审 P2） | 条件性后果，降 P3（R2-P3-32） |
| Qoder 10:00 前不补签（初审 P2） | 窄窗，降 P3（R2-P3-07） |
| 领取回查被压成 Confirming（初审 P2） | 未谎报成功，降 P3（R2-P3-08） |
| 全部签到“Gate 计失败与单渠道不一致”（初审后半句） | 不成立；Gate 计失败与单渠道 Err 口径一致；仅 Ok(Outcome) 全计完成成立（R2-P2-17） |
| 同秒 `remaining ASC` 导致消耗重复计入（初审） | 不成立；属注释腐烂（R2-P3-18） |
| DB 写失败（初审 P3） | 与既有 P2-14/P2-22 完全重复 |
| Android 测试不进 CI（初审 P3） | 与 P2-37 完全重复 |
| Android 未来载荷版本错误码（初审 P3） | 与 P3-33 完全重复 |
| 渠道密钥草稿清空（初审 P3） | 与 P3-32 完全重复 |

## 6. 未覆盖区域与限制

- 未运行 `cargo test/check`、Gradle、发版、真机与在线账号；全部为源码级证据。
- 未做真实安装/卸载/覆盖升级、真实 GitHub 授权、真实豆包/WorkBuddy/Qoder 登录。
- 安装器 NSIS 的失败分支、杀软交互、AppLocker 行为未实测。
- `app/desktop/vendor/`（iced 第三方）未逐行审查；Android 资源/构建未运行。
- 第 3 轮将复核本报告全部 P1/P2，并补系统性盲区与最终合并。

## 7. 轮次统计

- 第 1 轮：P1 2、P2 31、P3 52；P1/P2 复查后 33/33 仍存在。
- 第 2 轮新增：P2 18、P3 49；另有 7 类完全重复项、10 条降级/误报修正。
- 合计（去重后，待第 3 轮终审）：P1 2、P2 约 49、P3 约 101。
