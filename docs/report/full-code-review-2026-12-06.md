# Grandettoken 全量代码审查报告（2026-12-06）

> **v0.4.1 后续**：本报告基于 `3fda11f`（v0.4.0）。2026-12-06 晚间的 v0.4.1 复审、PC 安装版与 Android GPU 模拟器真机测试、交叉复核见 [`full-code-and-device-test-v0.4.1-2026-12-06.md`](full-code-and-device-test-v0.4.1-2026-12-06.md)；本报告中的 P1-1/P1-2/P1-3/P1-5/P1-6 已在 v0.4.1 修复或部分修复。

> 审查角色：首席架构与安全审查（只读）。
> 审查对象：仓库工作区磁盘上的最新全量代码。审查开始时 `HEAD=a8336ac`（v0.3.89）且工作区含未提交的 v0.4.0 改动与未跟踪文件；审查期间外部进程于 2026-12-06 15:57 将工作区提交并推送为 `3fda11f release: v0.4.0`。本报告行号与结论以 `3fda11f` 的工作区内容为准，内容与审查时读取的文本一致；截至报告落盘，工作树干净、`origin/main == 3fda11f`、尚未创建 `v0.4.0` tag。
> 审查纪律：未修改任何产品源码/配置/文档/Git 历史/注册表/用户数据；未调用任何付费上游 API；报告不包含真实密钥、Cookie、令牌、邮箱、账号名或余额。门禁命令严格串行执行，回环夹具设置 `NO_PROXY=127.0.0.1,localhost,::1`。
> 验证口径：**实跑（Executed）** 指本机实际执行并记录退出码；**代码研读（Code-read）** 指静态阅读/调用链交叉核对；**未跑（Not run）** 指环境或风险限制未执行。没有跑过的门禁一律不写“通过”。

---

## 1. 执行摘要

**总体健康度**：架构分层（core / runtime / webcapture / desktop）清晰，凭据走 Windows 凭据管理器与 DPAPI，同步载荷端到端加密，网关鉴权/Origin 拒绝/回环校验、SSE 缓冲与超时、注入备份加密与回滚守卫、Commander/Antigravity 的 Job Object 绑定等关键安全属性整体扎实。本次**未发现 P0**（未发现可直接利用的凭据/PII 外泄、必现升级损坏或必现数据丢失）。

历史对照：`docs/report/code-review-2026-11-26.md` 的 P0（公开仓库 QA 截图含真实手机号/账户）已通过产物门禁移出索引；`docs/report/native-acceptance-2026-12-03.md` 记录的 `WebView2Loader.dll` 未随 exe 分发、抓包子进程无父侧超时已修复；`docs/report/native-full-test-2026-12-03.md` 的多轮 UI/更新/同步修复仍在。本次未发现这些历史项回归。

但 v0.4.0 是一次“新壳 + 新安装器 + 新网关协议”的大改动，审查发现 **6 项 P1、39 项 P2、40 项 P3**，其中三类问题最接近发版阻断：

1. **两处可稳定触发的 UTF-8 字节切片 panic**（`dsh_strip_lead`、`expiry_labels::pack_label_zh`）。release 配置为 `panic = "abort"`，一旦命中即整进程无提示退出；前者可在“预览写入 DSH”阶段触发，后者可在打开积分详情时由上游标签触发。
2. **原生自更新安装器存在“taskkill /T 杀死安装器自身”的竞态**：原生更新器把 setup.exe 作为子进程启动，安装器又对 `Grandettoken.exe` 执行 `taskkill /T /F`；父进程退出稍慢就会把安装器一起杀掉。该路径正是 v0.4.0 的 D11 覆盖升级验收对象，尚未真机验收。
3. **门禁并非一次全绿**：串行 `build/run-gates.ps1` 在 runtime 测试处真实失败一次（`web::tests::google_connection_and_refresh_share_profile`），原因是 `Environ` 进程级 `APPDATA` 被同进程另一组测试改写；单测串行复跑与 10 次并行复跑均通过，属**偶发假红**，但足以让 CI/发版门禁随机失败。

**最优先处理的 Top 10**：

| 顺序 | 事项 | 级别 | 位置 |
|---|---|---|---|
| 1 | 修复 `dsh_strip_lead` 字节切片 panic | P1 | `app/core/src/inject/dsh.rs:469` |
| 2 | 修复积分标签 `split_at(8)` panic | P1 | `app/desktop/src/ui/detail/expiry_labels.rs:29` |
| 3 | 修复原生更新器/NSIS 互相杀进程竞态 | P1 | `update_overlay.rs:131`、`native-installer.nsi:73` |
| 4 | 消除 runtime 测试的 `APPDATA` 进程级竞态 | P1 | `web_tests.rs:22`、`gateway_parity_tests.rs:361/430` |
| 5 | 修正 scan-secrets 的 JWT 夹具 24 字符前缀豁免 | P1 | `build/scan-secrets.ps1:150` |
| 6 | release 构建显式关闭 Android 测试开关并校验 APK | P1 | `android/app/build.gradle.kts:20`、`release-android.ps1:69` |
| 7 | 修正 Vertex 安全策略在 ChatCompletions 被忽略 | P2 | `gateway_proto/request.rs:149` |
| 8 | 修正 Claude Code 断开时误删用户既有配置 | P2 | `inject/cli.rs:241/322` |
| 9 | 修正 Antigravity 把 Claude/GPT 限流混入状态（违反 §16） | P2 | `antigravity.rs:804` |
| 10 | 补齐安装器 WebView2 Runtime、卸载自启/清理顺序与文档 | P2 | `native-installer.nsi:73/102`、`RELEASE.md:50/85` |

**门禁结论一句话**：静态门、jsdom 381/381、core 755+6、src-tauri check、runtime/webcapture/desktop 的 test/check（单独复跑）与 scan-secrets 均通过；但 `run-gates.ps1` 整轮退出码为 **1**（runtime 单测真实失败一次），不能写“全量门禁一次通过”。

---

## 2. 审查范围与验证矩阵

| 子系统 | 代码覆盖度 | 实跑门禁 | 未跑项与原因 |
|---|---|---|---|
| `app/core` 渠道/凭据/签到/存储/诊断 | 逐文件抽查 + 六个子代理交叉阅读；重点覆盖 providers/fetch/appauth/workbuddy/qoder/minimax/doubao/codex/antigravity/google_cloud/store/secrets/vault/backup_crypto/diaglog | `cargo test --locked`：755 passed / 10 ignored + sync_fixtures 6 passed；`cargo check --all-targets --locked` 通过 | 真实账号/真实上游接口、DPAPI 换账户、真机 Cookie 读取未跑 |
| `app/core` inject + gateway/gateway_proto | 全部适配器、网关路由/鉴权/限长/超时、SSE 归一化、OpenAI/Anthropic/Responses/Vertex 转换 | 同上 core test/check；core 内回环夹具通过 | 真实上游流式/工具调用、Vertex 原生安全阈值真机、真实 LAN 客户端未跑 |
| `app/runtime` | config/poll/checkin/gateway/commander/sync/updater/web/promo 全量阅读 + 子代理复核 | `cargo test --locked` 首轮 75/76（1 failed），`--test-threads=1` 76/76 + 2 integration；`cargo check --all-targets --locked` 通过 | 真机 Commander 配对、真实 OAuth/Gist、真实网页登录、自动更新安装未跑 |
| `app/webcapture` | lib/browser/sites 全量阅读 | `cargo test --locked` 5/5；`cargo check --all-targets --locked` 通过 | 真实 WebView2 登录/Cookie 行为、Job 失败分支未构造 |
| `app/desktop` | main/app/handlers 重点路径 + ui 全目录抽查；vendor 补丁逐文件比对 | `cargo test --locked` 202/202；`cargo check --all-targets --locked` 通过 | 真机 GUI/DPI/多显示器/托盘/热键/裸机启动未跑；本机无法以测试进程验证 Iced 窗口 |
| `app/src-tauri` + `app/src` | 命令注册/IPC 契约/CSP/ACL/update 路径抽查 | `cargo check --all-targets --locked` 通过；IPC 114/114；jsdom 381/381；node --check 全通过 | `cargo test` 在本机因 WebView2 静态加载器限制不可跑（AGENTS §6.7）；旧壳真机未跑 |
| `android/` + `contract/` | Crypto/SyncCode/Merge/GistClient/SyncWorker/GitHubDeviceFlow/SyncStore/update/widget/Manifest 全量抽查 | `./gradlew --offline testDebugUnitTest --rerun-tasks` BUILD SUCCESSFUL；测试结果 46 tests / 0 failures / 0 errors | 真机安装、扫码、Keystore 失效、WebView、小组件、在线更新未跑 |
| `build/` + `.github/` + `tool/` | 全部 `check-*`/`verify-*`/NSIS/release 脚本/CI 阅读 | 静态门 + jsdom + scan-secrets 实跑；NSIS 未实际编译/安装 | 未执行 `makensis`、未签名、未发布、未跑 GitHub Actions；Gradle 发布构建未跑 |
| Clippy | 全仓 | 未跑：`stable-x86_64-pc-windows-gnu` 未安装 clippy 组件（`cargo-clippy.exe is not installed for the toolchain`） | 需安装 `rustup component add clippy` 后再跑 |
| 真实额度/隐私数据 | — | 未跑，按纪律禁止 | — |

**覆盖说明**：六个只读子代理分别覆盖“core 渠道与存储”“core 注入与网关”“sync/runtime/webcapture”“desktop GUI 与 unsafe”“src-tauri 与旧前端”“android/契约/构建发版”；所有构建/测试命令由主代理串行执行，未在子代理内运行。

---

## 3. 自动化门禁与静态检查原始摘要

### 3.1 串行全量门禁

命令：`powershell -NoProfile -ExecutionPolicy Bypass -File build/run-gates.ps1`，`NO_PROXY=127.0.0.1,localhost,::1`。

| 阶段 | 结果 | 关键输出 |
|---|---|---|
| 静态门（`check-tracked-artifacts`/`check-silent-failures`/`check-file-size`/`check-css-forms`/`check-encoding`/`check-app-split`/`check-lock-unwrap`） | 全部 `--self-test` + 正式检查通过 | `check-silent-failures`：33 个前端脚本、132 处 catch 全部处理/认领；`check-encoding`：755 个受控文本文件合法 UTF-8；`check-app-split`：15 个脚本、423 个顶层声明；`check-lock-unwrap`：341 个生产源码文件、0 处锁 unwrap/expect |
| `check-ipc-contract` | 通过 | 前端 114 处 invoke / 114 个唯一命令；Rust 114 个定义 / 114 个注册项；未定义/未注册 0 |
| `verify-expiry` / `verify-qoder-expiry --self-test` / `verify-quota-plan` | 通过 | 两个时区（Asia/Shanghai、America/New_York）与坏样本哨兵均 PASS |
| `verify-commander --self-test` + 正式 | 通过 | 握手顺序、版本钉死、隐藏窗口、哨兵接线、自启接线、开关三件套；坏样本逐项判红 |
| `node --check` | 全部通过 | `app/src/*.js` 与 `google_cloud_capture.js` |
| jsdom 冒烟 7 项 | 全部通过 | `jsdom-smoke` **381/381**；`verify-vault`、`verify-codex-reset`、`verify-google-cloud`、`verify-antigravity-capture`、`verify-gateway`、`verify-gateway-magpie` 均 PASS |
| `core cargo test` | 通过 | `755 passed; 0 failed; 10 ignored` + sync fixtures `6 passed` |
| `core cargo check --all-targets` | 通过 | 0 error；本次输出未出现 warning |
| `src-tauri cargo check --all-targets` | 通过 | 0 error；本次输出未出现 warning |
| `runtime cargo test` | **失败（exit 101）** | `75 passed; 1 failed`：`web::tests::google_connection_and_refresh_share_profile`；随后 `error: test failed`，`run-gates.ps1` 抛出 `runtime cargo test failed (exit 101)`，整轮 **EXIT=1** |
| 其余 runtime/webcapture/desktop test/check、scan-secrets | 门禁脚本未执行到 | 由主代理在失败后按同一串行口径单独补跑（见 3.2） |

> 说明：审查期间曾出现一个更早启动、卡在 jsdom 的重复门禁进程；其在 Rust 阶段前已被终止，未与本次 Rust 测试并发。失败日志中的真实用户目录已在本报告替换为 `%APPDATA%` / `%TEMP%` 占位。

**失败原文（脱敏）**：

```text
thread 'web::tests::google_connection_and_refresh_share_profile' panicked at src\web_tests.rs:27:5:
assertion `left == right` failed
  left: "%APPDATA%\\com.wacil.tokenscope\\webcapture\\google-cloud-login"
 right: "%TEMP%\\gt-gw-parity-codex-...\\appdata\\com.wacil.tokenscope\\webcapture\\google-cloud-login"
test result: FAILED. 75 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out
```

### 3.2 失败后的单独复跑与补跑

| 命令 | 退出码 | 结果 |
|---|---|---|
| `cargo test --locked web::tests::google_connection_and_refresh_share_profile -- --test-threads=1`（runtime） | 0 | 1 passed |
| `cargo test --locked -- --test-threads=1`（runtime） | 0 | 76 passed + 2 个 integration（各 1 passed） |
| `cargo test --locked` 默认并行复跑 1 次 | 0 | 76 passed |
| 默认并行 stress 10 次 | 0 | 0/10 失败（说明是低概率竞态，不是稳定失败） |
| `cargo check --all-targets --locked`（runtime） | 0 | 通过，无 warning 输出 |
| `cargo test --locked`（webcapture） | 0 | 5 passed |
| `cargo check --all-targets --locked`（webcapture） | 0 | 通过 |
| `cargo test --locked`（desktop） | 0 | 202 passed |
| `cargo check --all-targets --locked`（desktop） | 0 | 通过（等待 build 锁 1m13s，期间无失败） |
| `powershell -File build/scan-secrets.ps1` | 0 | scanning 874 files；skipped 13 known fixtures；**CLEAN** |
| `./gradlew --offline testDebugUnitTest --rerun-tasks`（android） | 0 | BUILD SUCCESSFUL；46 tests / 0 failures / 0 errors（由 test-results XML 统计） |

### 3.3 静态检查/编译告警

- 本次 `core/runtime/webcapture/desktop/src-tauri` 的 `cargo check --all-targets --locked` 输出未出现 `warning:`；但部分 crate 命中缓存，cargo 不会重放历史告警，故只能表述为“本次输出无告警”，不能推断“全仓零历史告警”。
- Clippy **未运行**：GNU 工具链未安装 clippy 组件；不编造告警数。
- `node --check` 全通过；`scan-secrets` 的规则盲区见 P1-5/P2-36，不因本次 CLEAN 而豁免。

---

## 4. 分级问题清单

### P0（发版阻断：安全漏洞/凭据或 PII 泄漏/数据损坏或丢失/必现崩溃或升级损坏）

**无。** 本次未发现可直接利用的凭据/PII 外泄、必现升级损坏或必现数据丢失。

> 注：P1-1/P1-2 是“给定输入必现 panic”，P1-3 是“升级竞态”，均未达到“所有用户必现”的 P0 口径；但它们应作为发版前必清项。

---

### P1（高优：核心功能缺陷/严重竞态/资源泄漏/高风险边界失效）

#### P1-1 DSH 模型合并按字节裁切，低缩进中文/多字节注释可致整进程 abort

- **模块/维度**：core / inject（DSH）；功能正确性、稳定性、UTF-8 边界。
- **位置**：`app/core/src/inject/dsh.rs:469-473`；调用点 `:456`、`:462`（`dsh_model_merged` 遍历旧字段行）。
- **验证状态**：代码研读（字节边界可证）；未构造运行用例。
- **证据**：
  ```rust
  pub(super) fn dsh_strip_lead(raw: &str, n: usize) -> String {
      let c = raw.trim_end_matches('\n').trim_end_matches('\r');
      let cut = c.len().min(n);
      c[cut..].to_string()          // cut 不是 char 边界时 panic
  }
  ```
  `yamledge::parse_mapping` 会把注释行跳过但不排除在父节点 `start..end` 行范围内；`dsh_model_merged` 对该范围内每一行调用 `dsh_strip_lead(line, old.indent)`。当注释行缩进为 0、内容含中文（例如 `# 中文注释`），而模型条目 `indent=10` 时，`c[10..]` 落在“注”的第 3 个字节上。
- **触发路径**：用户已有该 DSH 模型（上次注入或手写），其自定义字段块内存在低缩进中文注释 → 点“预览”或“写入 DSH” → `dsh_plan → dsh_patch_apply → dsh_put_model → dsh_model_merged → dsh_strip_lead`。
- **影响**：`app/desktop` 与 `app/src-tauri` 的 release 均为 `panic = "abort"`；预览阶段即整进程退出。若发生在多站点 apply 循环中途，此前已写入的站点可能尚未生成 Report，外壳无法 push_log，留下“已改客户端但无台账/无回滚入口”的配置。
- **修复建议**：不要用字节数裁切；改为只剥离“最多 n 个前导 ASCII 空格”（循环 `strip_prefix(' ')` 或 `char_indices`），非空格行原样保留。补夹具：低缩进中文注释、CRLF、制表符、嵌套 sequence；并加 `catch_unwind`/进程级 panic 兜底只作为最后防线，不能替代边界修复。

#### P1-2 积分包标签 `split_at(8)` 按字节切分，假名/韩文/全角标签可致整进程 abort

- **模块/维度**：desktop / 详情页；功能正确性、稳定性。
- **位置**：`app/desktop/src/ui/detail/expiry_labels.rs:27-29`；调用点 `app/desktop/src/ui/detail/expiry.rs:291-293`。
- **验证状态**：代码研读（字节边界可证）；未构造运行用例。
- **证据**：
  ```rust
  if let Some(rest) = upper.strip_prefix("ACT-") {
      if rest.len() >= 8 {
          let (date, _) = rest.split_at(8);   // 未保证 char boundary
  ```
  前一行只对 CJK 统一汉字（`3400..=9FFF`）提前返回；日文假名（3040–309F）、韩文（AC00–D7AF）、全角字母（FF21–FF3A）等不命中。`ACT-あああ` 的 `rest.len()==9`，UTF-8 边界为 0/3/6/9，`split_at(8)` 直接 panic。
- **触发路径**：`Kind::Points` 详情页把上游 `Expiring.label` 交给 `pack_label_zh`；上游（或本地合成数据）返回 `ACT-` + 非 CJK 多字节文本。
- **影响**：release `panic="abort"`，打开渠道详情即整进程退出；同一标签也可能来自同步载荷，影响面不限于单机。
- **修复建议**：改用 `rest.get(..8)` / `rest.chars().take(8)` / `split_at_checked`；补假名、韩文、全角、混合文本回归；对所有“按字节截断展示文本”的同类代码做一次全仓 grep（`[..N]`、`split_at`）。

#### P1-3 原生自更新：安装器 `taskkill /T` 可能杀死安装器自身（v0.4.0 覆盖升级竞态）

- **模块/维度**：build/desktop / 发版与升级链。
- **位置**：`app/desktop/src/handlers/update_overlay.rs:130-136`；`build/native-installer.nsi:73-75`。
- **验证状态**：代码研读（进程父子关系可证）；未真机执行安装。
- **证据**：
  ```rust
  // update_overlay.rs
  std::process::Command::new(path).arg("/S").spawn()
  ```
  ```nsi
  ; native-installer.nsi
  nsExec::ExecToLog 'taskkill /IM "${MAINEXE}" /T /F'
  nsExec::ExecToLog 'taskkill /IM "tokenscope-desktop.exe" /T /F'
  Sleep 800
  File "/oname=${MAINEXE}" "${EXE_SRC}"
  ```
  原生更新器把 setup.exe 作为**子进程**启动，然后 `iced::exit()`；安装器在父进程尚未完全退出时按镜像名杀 `Grandettoken.exe` 并带 `/T`（连子进程树），当前安装器自身就在该树中。
- **触发路径**：v0.4.x 应用内“检查更新→下载→安装”；父进程退出慢于安装器进入 Install section（杀软扫描、磁盘慢、WebView/服务收尾慢）。
- **影响**：安装器在覆盖 `File` 前被杀，更新中止；应用已退出，用户需重新打开再更新。属主更新链路间歇失败，直接威胁 `acceptance-backlog.md` D11（v0.3.89→v0.4.0 覆盖升级）的验收。
- **修复建议**：安装器只杀主进程（去掉 `/T`，或按 PID 精确杀）；或原生更新器用 `ShellExecuteW`/`CREATE_BREAKAWAY_FROM_JOB` 启动安装器后再退出；安装器先等待父 PID 消失再 `File`，并对 `File` 失败重试。补一次“安装器作为子进程运行”的集成夹具。

#### P1-4 runtime 单测进程级 `APPDATA` 竞态：门禁真实失败一次，CI/发版随机假红

- **模块/维度**：runtime / 测试有效性与门禁。
- **位置**：`app/runtime/src/web_tests.rs:22-29`；`app/runtime/src/gateway_parity_tests.rs:128`、`:361`、`:430`。
- **验证状态**：**实跑**（`run-gates.ps1` 失败一次；串行/并行复跑通过）。
- **证据**：
  ```rust
  // web_tests.rs：两次读取进程级 APPDATA
  let login = rt.capture_request(CaptureMode::GoogleCloudLogin, None);
  let refresh = rt.capture_request(CaptureMode::GoogleCloudRefresh, None);
  ```
  ```rust
  // gateway_parity_tests.rs：只在模块内用 ENV_LOCK 串行，仍会改写进程级 APPDATA
  static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
  let _env = EnvGuard::set(&[("CLAUDE_CONFIG_DIR", &root), ("APPDATA", &appdata)]);
  ```
  `ENV_LOCK` 只覆盖 `gateway_parity` 的两个用例，不覆盖 `web_tests`；Rust 测试默认并行，`web_tests` 可能在两次 `capture_request` 之间被另一测试改写 `APPDATA`，导致“同一 profile 目录”断言失败。
- **触发路径**：`cargo test` 默认并行调度（CI 与本机均可能）；首轮全量门禁实际命中。
- **影响**：门禁偶发退出 1（已实测），CI 随机红、发版 Preflight 随机被卡；失败信息像产品 bug，实际是测试隔离缺陷，容易误导修复方向。
- **修复建议**：测试不要读进程级环境：给 `capture_root` 注入路径（构造参数/测试专用 setter），或让 `web_tests` 与 `EnvGuard` 共用同一把进程级锁；更彻底的是禁止测试 `set_var`。CI 可加 `--test-threads=1` 作为兜底，但不能替代注入。补“并发两组测试”回归。

#### P1-5 scan-secrets 用 JWT 夹具前 24 字符做包含豁免，标准 HS256 JWT 全部漏报

- **模块/维度**：build / 凭据扫描门禁。
- **位置**：`build/scan-secrets.ps1:115-119`（夹具）、`:148-155`（`Test-KnownFixture`）。
- **验证状态**：代码研读（匹配逻辑可证）；未提交真实样本验证（按只读纪律）。
- **证据**：
  ```powershell
  $fixtureHead = 24
  function Test-KnownFixture([string]$value) {
      foreach ($f in $knownFixtures) {
          $head = $f.Substring(0, [Math]::Min($fixtureHead, $f.Length))
          if ($v.Contains($head) -or $f.Contains($v)) { return $true }
      }
  }
  ```
  第一条夹具是 jwt.io 的 HS256 示例，前 24 字符为 `eyJhbGciOiJIUzI1NiIsInR5`；任何使用标准 `{"alg":"HS256","typ":"JWT"}` 头部的真实 JWT 都会命中该前缀并被整体跳过。
- **触发路径**：真实 GitHub/会话 JWT 被提交进任意受跟踪文本文件（含文档），扫描报 CLEAN。
- **影响**：凭据门禁的假阴性；`scan-secrets` 是仓库唯一的推送前凭据门，不能以“本次 CLEAN”推断没有 JWT 泄漏。
- **修复建议**：夹具改为**完整值精确相等**（或至少匹配完整签名/载荷段），禁止用通用 JWT 头部前缀做包含匹配；为扫描器增加 `--self-test`（真实形状 JWT 必须判红、夹具必须放行）。

#### P1-6 Android release 构建可能继承测试用明文/测试清单环境变量，发布 APK 无最终断言

- **模块/维度**：android / 构建与更新安全。
- **位置**：`android/app/build.gradle.kts:20-30`；`build/release-android.ps1:69-80`。
- **验证状态**：代码研读（Gradle 配置 + 发版脚本）；未跑 release 构建。
- **证据**：
  ```kotlin
  val updateManifestUrl = System.getenv("GRANDETTOKEN_ANDROID_UPDATE_MANIFEST_URL").orEmpty()
  val allowTestUpdateUrl =
      System.getenv("GRANDETTOKEN_ANDROID_ALLOW_TEST_UPDATE_URL")?.equals("true", true) == true
  buildConfigField("boolean", "ALLOW_TEST_UPDATE_URL", allowTestUpdateUrl.toString())
  manifestPlaceholders["usesCleartextTraffic"] = allowTestUpdateUrl.toString()
  ```
  `release-android.ps1` 只设置版本/公钥/证书/密钥，**没有**显式清空 `GRANDETTOKEN_ANDROID_ALLOW_TEST_UPDATE_URL` 与 `GRANDETTOKEN_ANDROID_UPDATE_MANIFEST_URL`；Gradle daemon 会继承/复用启动时的环境（脚本未加 `--no-daemon`）。发布后的 aapt 校验只查包名/versionCode/versionName，不检查 `usesCleartextTraffic`/BuildConfig。
- **触发路径**：本机曾用 `ALLOW_TEST_UPDATE_URL=true` 跑更新测试后，同一 daemon 或同一 shell 发起 release；release APK 允许明文 HTTP、放宽清单 URL；若 `UPDATE_MANIFEST_URL` 残留，更新源指向测试地址。
- **影响**：发布物安全属性回退；已装用户更新失败或走测试源。属发布链 P1。
- **修复建议**：release 构建强制 `--no-daemon` 或改用 `-P` 参数；脚本显式设 `..._ALLOW_TEST_UPDATE_URL=false`、清空/校验 `..._UPDATE_MANIFEST_URL`；发布前从 APK manifest/BuildConfig 断言 `usesCleartextTraffic=false` 且 URL 为空/正式值。

---

### P2（中优：非核心边界 bug/架构耦合/可维护性/门禁盲区/文档与代码实质漂移）

> 每条均为代码研读，除非另行标注。P2 条目较多，按子系统分组；每条保留位置、证据/触发、影响、修复建议。

#### P2-1 Vertex 原生“安全过滤=上游默认”在 ChatCompletions wire 被后端忽略

- **位置**：`app/core/src/gateway_proto/request.rs:149-151`；`gateway_proto/vertex/request.rs:64-74`；`gateway/http/upstream.rs:26-33`；UI `app/desktop/src/ui/manage/gateway_publish_form.rs:239-267`。
- **证据**：`if is_vertex && bare_model.starts_with("gemini") { apply_vertex_safety_off(obj, out); }` 无条件写入 4 类 `safety_settings=OFF`；`safety_policy` 只在 `VertexNative` 分支传给转换器。UI 在 `agent_platform` 或 `vertex_native` 时都显示“上游默认/关闭 (OFF)”。
- **触发**：AgentPlatform 自定义/兼容端点（默认 ChatCompletions）或用户显式切 `chat_completions`，UI 选“上游默认”。
- **影响**：用户以为跟随上游默认，实际 4 类安全阈值被关闭；安全策略与选择相反。
- **建议**：把 `safety_policy` 传入 `prepare_upstream_body`，仅 `Off` 时调用 `apply_vertex_safety_off`；客户端显式 `safety_settings` 仍优先；加“compat + default 不下发 / off 下发”的回环断言。

#### P2-2 Gemini 兼容层剥掉 `n`，完成判定仍按原 `n` 要求，导致“有内容却 502”

- **位置**：`app/core/src/gateway/http.rs:391`；`gateway_proto/request.rs:97-110`；`gateway_proto/stream.rs:336-343/490-526`；`gateway/http/json_sse.rs:37-41`。
- **证据**：`expected_choices = data.get("n")` 在 `prepare_request` 之前读取；`sanitize_google_body` 无条件 `obj.remove("n")` 并记录 `strip:n`。上游只回 1 个 choice 时，SSE 的 `all_choices_finished` 要求 `choice_finished.len()==n`，`[DONE]` 分支发 `upstream_incomplete_stream` 并把诊断记 502；客户端要 stream 但上游回 JSON 时 `completion_frames` 报“缺少请求的 choice”。
- **触发**：`POST /v1/chat/completions {"stream":true,"n":2}` 到 Gemini/AgentPlatform ChatCompletions。
- **影响**：客户端已收到正文，流尾变成错误；SillyTavern 等会重试/报错，台账记 502；非流式静默只给 1 条。
- **建议**：`prepare_request` 返回 transforms 后，如含 `strip:n` 则把 `expected_choices` 置 `None`/1；`Some(0)` 尽早 400；补 n=2 的 SSE/JSON 测试。

#### P2-3 Claude Code 断开时可能误删用户既有配置，且顶层 `model` 不还原

- **位置**：`app/core/src/inject/cli.rs:97-112`（`claude_matches_target`）、`:241-271`（仅 `!prev_ours` 才 capture）、`:283`（写顶层 model）、`:322-349`（移除）；`inject/stash.rs:66-77`（capture 忽略 save_all 错误）、`:86-93`（take）。
- **证据**：`claude_matches_target` 把“同厂商任意地址”或“任意本地网关 URL”当成“我们写的”；`prev_ours=true` 时完全不记原值；移除只删 env 托管键，`restore_json` 在空 stash 时是 no-op，顶层 `model` 保持注入值；读回校验只检查 `env.ANTHROPIC_BASE_URL`。
- **触发**：用户 Claude Code 已指向 magpie 等其它 `127.0.0.1` 网关，或已手工使用同厂商官方域名 → 挂件接入 → 取消写入/断开；也覆盖 stash 写失败（静默）。
- **影响**：删除用户的 BASE_URL/AUTH_TOKEN/分层 env，顶层 model 指向已删除的模型；与 README/AGENTS“断开按值级 stash 还原、只增改自己写的那条”承诺不符。
- **建议**：只要本次会覆盖 `model`/env 就无条件快照原值；“我们写的”用注入台账/显式标记判定，本地网关不要接受任意 localhost；空 stash 时按 OpenCode 做法仅当 `model==cfg.model` 才删；`capture` 失败中止写入并提示；补 magpie/同来源不同 endpoint/stash 写失败测试。

#### P2-4 Anthropic 流式翻译器在并行工具调用交错时重复开 content_block，参数截断/重复

- **位置**：`app/core/src/gateway_proto/anthropic.rs:536-570`（`ensure_tool`）、`:656-677`（工具增量）。
- **证据**：`ensure_tool` 发现 `tool_blocks` 已有 index 但当前 open block 不是它时，先 `close_open`，再分配新 block 并覆盖映射；已发出的前半段 `input_json_delta` 不会重放，新 block 只收到后半段。
- **触发**：`/v1/messages` 流式 + 上游 OpenAI 兼容端并行工具调用交错（0→1→0）。
- **影响**：Claude Code 等收到重复/截断的 tool_use，参数 JSON 无效；属协议兼容缺陷。
- **建议**：按 tool index 缓冲参数，等该调用完成再一次性闭合；或按索引保证块不复用已关闭 index；补 0→1→0 交错单测。

#### P2-5 Sticky 脱敏会话键过弱，跨客户端可回填他人密钥（默认脱敏关闭时不影响）

- **位置**：`app/core/src/gateway_proto/masking.rs:105-137`（会话键只取 system+首条 user，截 512 字）、`:45-68`（reverse 表按 secret 全量保存）；`gateway/http/dispatch.rs:154-170/225-228`。
- **证据**：`derive_session_hash` 只哈希 system 与首条 user；命中的会话把历史所有 secret 的 reverse 表克隆给本次请求；占位符编号可预测。
- **触发**：开启“请求脱敏”+sticky（默认开）+ 局域网多客户端共用同一网关密钥；两名用户 system 提示相同（同一客户端默认 prompt）且首条消息相同（“hi/continue”）。
- **影响**：攻击者发送 `[MASKED_KEY_01]`，上游回显即被还原成对方密钥；跨客户端机密泄露。
- **建议**：会话键加入不可预测的客户端侧随机 `x-session-id`（禁止用共享网关密钥）；每次请求只回填“本次新引入的占位符”；无显式会话头时禁用 sticky；补碰撞测试。

#### P2-6 Vertex 未知/常见 `finishReason` 被当成 502，正常内容被丢弃

- **位置**：`app/core/src/gateway_proto/vertex/output.rs:162-182`。
- **证据**：只映射 `STOP/MAX_TOKENS/CONTINUATION/SAFETY/RECITATION/BLOCKLIST/PROHIBITED_CONTENT/SPII/MODEL_ARMOR/IMAGE_*`，其余 `_ => Err("Vertex 响应未正常完成或返回了未知结束原因")`。Vertex 还存在 `OTHER/LANGUAGE/MALFORMED_FUNCTION_CALL/UNEXPECTED_TOOL_CALL/TOO_MANY_TOOL_CALLS/NO_IMAGE/MISSING_THOUGHT_SIGNATURE` 等。
- **触发**：工具格式异常/工具过多/模型以 OTHER 结束；流式直接变 error 帧并终止，非流式 `to_chat_completion` 返回 Err → 502。
- **影响**：已产生内容/思考被丢弃；Claude Code 等把模型侧错误当网关故障；台账记 502。
- **建议**：用穷举 `match` 映射（`OTHER/LANGUAGE`→`stop`；`MALFORMED_FUNCTION_CALL/TOO_MANY_TOOL_CALLS/UNEXPECTED_TOOL_CALL`→`tool_calls` 或 `stop` + `diag_note`；图像类→`content_filter`；未知枚举保留原文写诊断但仍正常结束）。

#### P2-7 Antigravity 渠道级 `limited` 混入 Claude/GPT 窗口，违反 DESIGN §16 / AGENTS §8.5

- **位置**：`app/core/src/antigravity.rs:804`；缩略卡 `app/desktop/src/ui/home/cards_thumb.rs:145-147`；测试 `antigravity.rs:905` 反而断言 3p-5h=0 必须 limited。
- **证据**：`let limited = windows.iter().any(|w| w.status == "rate-limited");` 对 Gemini/Claude/GPT/Argon 全部窗口求 any。
- **触发**：Claude/GPT 5h/周窗打满，Gemini 周窗与 5h 仍健康。
- **影响**：整渠道状态点/颜色/“限流·X 后恢复”变红，用户误以为 Gemini 池不可用；直接违反 2026-11-15 用户裁决“仅展示 Gemini 周窗与 5 小时窗，状态点/颜色/提示同池”。
- **建议**：渠道级 `limited` 只对 `gemini-weekly`/`gemini-5h`（及明确属于 Gemini 池的窗口）计算；Claude/GPT 仅保留在详情，不参与缩略/状态/告警；同步修正测试口径。

#### P2-8 MiniMax 凭据续期缺少单飞，可能丢掉轮换后的 refreshToken

- **位置**：`app/core/src/minimax.rs:266-296`、`:391-423`。
- **证据**：`blocking_credential` 读文件→判断到期→网络刷新→原子回写，全程无互斥；`write_back` 失败只写 diag 并返回 false，调用方忽略。取数与签到两条路都可能在 `spawn_blocking` 上并发进入。
- **触发**：MiniMax access token 临近过期时，轮询取数与签到并发调用；两边拿同一 refreshToken 刷新，服务端轮换后一方失败/两次回写竞争；回写失败时新 refreshToken 未落盘。
- **影响**：第三方官方客户端可能被踢下线；失败不可见。属高权限写路径的竞态。
- **建议**：对“读文件+刷新+回写”加进程级单飞；拿锁后重读确认已被别人刷新；`write_back` 失败返回 Err 并向用户提示；补并发测试。

#### P2-9 WorkBuddy 续期成果按“区域”单槽保存，旧账号令牌排在 live 账号前

- **位置**：`app/core/src/workbuddy/mod.rs:1172-1216`、`:981-992`、`:1044-1055`、`:1111-1142`。
- **证据**：`StoredRefresh` 不含 `uin`，同一区域多账号共用一个 keyring 槽；`plan_tokens` 先放未过期的 stored 令牌，再放 live 文件令牌；`REFRESH_FAIL_AT` 也按区域槽冷却。
- **触发**：同一区域内切换 WorkBuddy 账号；旧账号 refresh 成果未过期且平台未即时吊销。
- **影响**：余额/积分可能显示旧账号；多账号后刷新覆盖前一个；一个账号失败冷掉另一个账号的刷新。
- **建议**：`StoredRefresh` 增加 `uin`，按 `(region,uin)` 分键；候选排序丢弃与 live 文件 `uin` 不一致的 stored 项；冷却表同键拆细。

#### P2-10 签到状态未按账号隔离，换号后当天签到可能被跳过

- **位置**：`app/core/src/checkin/mod.rs:488-545`、`:583-596`。
- **证据**：`CheckinCfg` 只按渠道 id 存 `last_day/last_code/activity_state/last_credits`，无账号/凭据指纹；`done_for_day` 仅比较 `last_day`。
- **触发**：Qoder/Trae/WorkBuddy 在同一周期内切换账号：旧账号当天已签，新账号不再发起签到；旧活动状态挂在新账号名下。
- **影响**：新账号当天漏签、丢积分；活动卡片归属错误。
- **建议**：`CheckinCfg` 增加账号 scope（Qoder 用现有指纹，Trae/WorkBuddy 用账号 id/令牌指纹），`last_day/last_code/activity_state` 按 scope 判断；切换账号时重置当天状态。

#### P2-11 `latest_snapshot` 不按账号分段，到账核对可能拿另一账号余额当基线

- **位置**：`app/core/src/store/snapshots.rs:208-222`；调用 `app/runtime/src/checkin_run.rs:181/417`、`app/src-tauri/src/checkin_cmds.rs:376`。
- **证据**：SQL 只 `WHERE provider_id=?1`，无 `key_fp`/scope；App 型签到渠道写快照时 `fp` 为空。
- **触发**：切换账号后，最新快照仍属于旧账号（或旧账号余额更高），claim 后到账核对用错基线。
- **影响**：`ArrivalInfo` 误报 confirmed/unseen，界面把旧账号余额差当新账号到账证据。
- **建议**：`latest_snapshot` 增加账号/凭据 scope 过滤；签到保存并使用 claim 时的 credential scope；禁止跨 scope 取基线。

#### P2-12 `prune` 的归档与删除不在同一事务，删除失败重跑会把日摘要翻倍

- **位置**：`app/core/src/store/snapshots.rs:814-835`、`:842-920`。
- **证据**：`prune` 先 `archive_before()`（内部 `tx.commit()`），再单独 `DELETE FROM snapshots`；归档 upsert 使用 `count = daily_summary.count + excluded.count`、`consumed = consumed + delta`。
- **触发**：归档提交后、DELETE 前进程崩溃，或 DELETE 因 SQLITE_BUSY/IO 失败；下一轮再次归档同一批明细。
- **影响**：365 天日级摘要的消耗/条数静默翻倍，越往后越难纠正；现有单测只覆盖删除成功后的幂等。
- **建议**：归档与 DELETE 放进同一事务（archive 内部不提前 commit），或写归档水位并在同一事务推进；补删除失败故障注入测试。

#### P2-13 多个二级取数/刷新路径仍无界读取响应体

- **位置**：`app/core/src/checkin/http.rs:189`；`qoderweb.rs:235`；`minimax.rs:349/829`；`workbuddy/mod.rs:1270/1385`；`fx.rs:115`；`workbuddy/mod.rs:383-395` 子进程 stdout/stderr。
- **证据**：`resp.text().await`、`resp.json()`、`resp.bytes().await`、`read_to_string` 无长度上限；主取数链路已有 `read_body_capped(2MB)`（`fetch_once.rs:326-347`），这些路径没有。
- **触发**：渠道接口/系统代理/被劫持备用域名/本地子进程返回超大响应。
- **影响**：7×24 常驻进程一次性分配数百 MB/GB，OOM 或长时间卡死；签到、逐包明细、汇率、续期均可触发。
- **建议**：统一改用 `read_body_capped`（或 Content-Length 预检 + 分块累加）；子进程输出套同一上限并明确截断。

#### P2-14 core 的主快照/到账/归档写失败只 `eprintln!`，GUI 不可见

- **位置**：`app/core/src/fetch_db.rs:213/218/223/238/246/262/270`；`store/mod.rs:187`；`store/snapshots.rs:117/318/906`；`fetch_view.rs:508-515/641/683`。
- **证据**：多处 `eprintln!("...")` 后继续返回视图；release 是 GUI 子系统，stderr 无控制台；`checkin_run.rs:273-275` 用 `let _ = record_checkin(...)`。
- **触发**：SQLite busy/IO 错误、磁盘满、权限问题、WAL 损坏。
- **影响**：今日/本周消耗、积分到账、签到流水静默缺失或偏小；违反 AGENTS §2.1.6“写操作失败须用户可见/不得静默吞错”。
- **建议**：统一 `diaglog::write_keyed` 节流记录；首次失败向 UI 推一次“本地账本写入失败，数据可能不完整”的横幅/toast；签到流水失败至少记诊断。

#### P2-15 MiniMax 逐笔明细分页/条数截断后仍标记 `expiry_complete=true`

- **位置**：`app/core/src/minimax.rs:790`（循环条件）、`:761`（每页 60 上限）、`:855-857`（无条件置 true）。
- **证据**：`while lots.len() < total as usize && page <= LEDGER_MAX_PAGES`；`parse_lots` 每页最多 `LEDGER_MAX_LOTS=60`、`LEDGER_MAX_PAGES=5`；因页数上限退出时仍 `result.expiry_complete = true`。
- **触发**：逐笔积分批次超过 300 条（或单页 60 条且总页数 >5）。
- **影响**：首页“近 30 天将过期”只统计前 300 条且不再带“明细不完整”标记，临期积分漏报。
- **建议**：因页数/条数上限退出且 `lots.len() < total` 时置 `expiry_complete=false`；或把 `total_count` 上限显式告知 UI；补大量批次测试。

#### P2-16 同步主配置与独立 profile 双写不在同一临界区，旧 profile 可覆盖新同步组

- **位置**：`app/runtime/src/sync_flow.rs:124-137`；`app/runtime/src/config.rs:95-126`；`app/core/src/sync/profile.rs:116-120`。
- **证据**：`save_sync_fields` 先 `save_config_off_main(mutate).await?`（释放 `cfg_write`），再 `spawn_blocking` 写 profile；`set_config` 也先落主配置，再 `persist_sync_profile` 异步写同名 key；两处都不同步，store 锁最后到者赢。
- **触发**：自动发布成功/失败每 60s 调 `save_sync_fields`，同时 UI 改 `syncPlatformLabels`/`syncOAuthClientId` 走 `set_config`；或建组/找回/换组与普通设置保存交错。
- **影响**：较旧 profile（甚至换组前 relay/source/epoch）最后落盘；下次启动 `apply_to` 覆盖主配置，表现为同步组回退/旧组复活并发布到旧 Gist。
- **建议**：主配置写入 + profile 写入放进同一 `cfg_write` 临界区（或 profile 专用串行锁 + 同锁内从最新 config 重建）；profile 覆盖前比较代次；补并发回归。

#### P2-17 断开 GitHub 授权可被在途 OAuth 轮询“复活”

- **位置**：`app/runtime/src/sync_oauth.rs:64-78/80-96/203-233`。
- **证据**：`sync_disconnect_github` 只清配置字段并删 keyring token，没有清 `self.sync_flow.oauth`、没有递增 generation；`finalize_oauth_ready` 仅用 `is_current_oauth(session)`（比较 device_code），断开后该 session 仍被视作 current。
- **触发**：用户点“连接 GitHub”→页面完成授权→在桌面点“断开 GitHub 授权”的时间窗内，旧 `sync_oauth_poll` 返回 Ready。
- **影响**：明确的断开被撤销，OAuth token 重新写回凭据库并显示已连接。
- **建议**：断开时在 publish 锁内同时清 `oauth` 并递增 auth generation；finalize 校验 generation；断开后拒绝旧 session Ready。

#### P2-18 更新器 `version` 未清洗即拼入临时文件名，可目录穿越/降级

- **位置**：`app/runtime/src/updater.rs:88-95`（`parse_semver`）、`:247-255`（临时路径）。
- **证据**：`parse_semver` 只取 patch 第一个 `-` 前内容，`1.2.3-/../../evil` 解析为 `(1,2,3)`；`temp_dir().join(format!("Grandettoken_{version}_x64-setup.exe"))` 直接使用 manifest 的 `version`；验签只保证字节是合法签名安装包，不保证版本号/路径。
- **触发**：上游 `latest.json` 被篡改/发布流程被控，version 写成路径片段（正/反斜杠变体）。
- **影响**：验签通过的安装包被写到 `%TEMP%` 之外，可覆盖用户目录下同名文件；配合后续按路径启动存在 TOCTOU；版本号不受签名保护，可诱导降级。
- **建议**：version 严格白名单 `^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$`；文件名只取清洗字符；随机临时目录 + `create_new` + 写后 rename；启动前重新校验路径仍在预期目录。

#### P2-19 webcapture Job Object 绑定失败被静默忽略

- **位置**：`app/webcapture/src/lib.rs:199-201`、`:246-270`。
- **证据**：`let _job = assign_kill_on_close(&child);` 失败返回 None 仍继续写 stdin/等待；对比 `runtime/src/commander.rs:203-212` 在 Job 失败时 kill 并返回错误。
- **触发**：父进程已在不允许嵌套 Job 的 Job 中，或 `CreateJobObject`/`AssignProcessToJobObject` 失败；随后父进程崩溃/被杀。
- **影响**：WebView2 子进程树不受 kill-on-close 保护，登录窗/浏览器进程可能残留；违反“先入 Job 再放行”的安全属性。
- **建议**：与 Commander 一致，绑定失败立即终止子进程并返回错误；补绑定失败分支测试；超时路径加 `taskkill /T` 兜底。

#### P2-20 Commander 只钉顶层 npm 版本，未校验 lockfile/SRI，安装脚本会执行

- **位置**：`app/runtime/assets/commander-launch.cjs:9-10/50-53`；`app/runtime/src/commander.rs:284-294`。
- **证据**：`VERSION="0.3.4"`；`npm install --no-audit --no-fund --loglevel=error --no-save "${PKG}@${VERSION}"`；无 package-lock/`npm ci`/`--ignore-scripts`/SRI；verify 只检查字符串版本，不校验 tarball。
- **触发**：默认自启（`Config::default().commander_autostart=true`）首次启动、node_modules 缺失或版本不符时自动安装；任一传递依赖被投毒或 registry 元数据被篡改。
- **影响**：供应链 RCE（当前用户权限）；AGENTS §2.4 的“npm 取固定版本”未覆盖传递依赖与安装脚本。
- **建议**：随包内置 package-lock 并 `npm ci`（含 integrity）；或安装后对 lockfile/顶层 tarball 做 SRI；评估 `--ignore-scripts`；README 明确会执行 npm 安装脚本。

#### P2-21 桌面设置保存发送整份配置快照，异步回执乱序可丢更新

- **位置**：`app/desktop/src/handlers/mod.rs:62-89`；`app/runtime/src/config.rs:95-104`。
- **证据**：`save_cfg_opts` 克隆整份 `self.cfg` 发 `rt.set_config(next)`；运行时只合并少数 backend 字段，然后 `*cur = merged`；`cfg_gen` 只用于失败回滚，不参与写序。
- **触发**：快速连续切换两个设置（字号+布局/阈值），或设置保存与 `SyncLoaded` 的配置读回交错。
- **影响**：UI 显示新值、磁盘是旧值，重启后“自己变回去”，不弹错误。
- **建议**：UI 侧串行化配置写队列，或改为向运行时提交 `FnOnce(&mut Config)` 而不是整份快照；`cfg_gen` 做写序校验；补两次并发保存测试。

#### P2-22 网关 `busy` 不是持有者令牌，任何回执都会清空

- **位置**：`app/desktop/src/handlers/gateway_admin.rs:72-84/274-341`；`handlers/update_part4.rs:133-136/248-250/266-268/294-301`。
- **证据**：只有 `gateway_change_network` 检查 `busy.is_empty()`；停止/下架/刷新/探针/代理保存都直接覆盖 `busy`；`GatewayOpDone`/`GatewayProbeDone`/`GatewayProbeModelDone`/`GatewayTestDone` 无条件 `busy.clear()`。
- **触发**：网关页快速点“停止”再点某渠道“测连通/刷新模型”；较早的回执先返回清掉 `BUSY_PUBLISH`。
- **影响**：忙碌提示提前消失、按钮重新可点、可并发启停/上架；最终网关状态可能不是最后一次用户操作（例如已点停止但较早启动回执最后落地，LAN 网关仍在监听）。
- **建议**：`busy: Option<(op_id,kind)>`，每个操作带 token，仅匹配 token 的清；所有启停/探测按钮按 busy 禁用，handler 入口统一拒绝。

#### P2-23 签到中心回执无代际，迟到旧数据可覆盖刚签完的新数据

- **位置**：`app/desktop/src/handlers/checkin_center.rs:22-75/95-112`；`handlers/update_part2.rs:332-335`；`handlers/mod.rs:461`。
- **证据**：`load_checkin_center` 无 gen；`CheckinCenterLoaded` 无条件写 `checkin_days/history/month_credits`；`RuntimeEvent::CheckinUpdated` 会再次加载，`CheckinDone` 又发 `LoadCheckinCenter`+`RefreshNow`。
- **触发**：签到完成后连续两次加载，先发的旧读锁最后完成。
- **影响**：界面显示签到前旧数据，用户误以为没签到；同类 `loadCheckin` 事故已在 AGENTS §6.3 记录。
- **建议**：加 `checkin_load_gen` 并校验回执；busy 期间合并为一次最后加载。

#### P2-24 Codex 重置建议回执无代际/账号校验，旧结果或旧错误覆盖新建议

- **位置**：`app/desktop/src/handlers/detail_codex.rs:14-36/145-199`；`handlers/update_part3.rs:98-110`。
- **证据**：每次 snapshot 和每分钟 tick 都可能发起 `load_codex_advice`；`CodexAdviceLoaded` 直接写 `self.codex_advice`；无 gen/scope/输入指纹。
- **触发**：账号切换/速度档位变化/连续 snapshot 时两个建议计算并发，较旧一次最后返回；迟到 `Err("Codex 账号已变化")` 清掉已成功的新建议。
- **影响**：显示错误账号或旧输入的建议；违反 AGENTS §8.2 账号隔离。
- **建议**：回执带 `(gen,scope)`，只有当前 gen/scope 才写；Err 不清已成功建议。

#### P2-25 套餐采样只更新详情副本，首页长期用启动时的 `plan_settings`；`PlanSaved` 无 scope

- **位置**：`app/desktop/src/handlers/detail_plan.rs:53-94/171-181`、`:13-50`；`app/desktop/src/app.rs:330-343`；`handlers/detail.rs:312-328`；`detail_state.rs:102-128`。
- **证据**：`sample_plan`/`load_plan_settings` 只改 `self.detail.plan_settings`；首页 `quota_plan_events()` 用 `self.plan_settings`；`PlanSaved(Result<(),String>)` 不带 scope，Ok 把当前草稿标已保存，Err 用 `plan_prev_settings` 回滚全局；`reset_for_channel` 不清这些字段。
- **触发**：打开详情自动采样后回首页；或保存渠道 A 计划后立即切到渠道 B，A 的回执到达。
- **影响**：首页持续“样本不足”或按旧速率排程；B 的未落盘草稿被标记已保存而静默丢失，或 A 的旧设置写进 B。
- **建议**：采样/加载后同步 `self.plan_settings`；`PlanSaved` 携带 scope/gen；切渠道清 `plan_prev_settings`；长期只保留一份 PlanSettings。

#### P2-26 更新卡在 Esc 栈中位于详情之后，与画面层级相反

- **位置**：`app/desktop/src/handlers/mod.rs:330-356`；`app/desktop/src/main.rs:259-277`。
- **证据**：`panel_layers` 先 stack base+sheet（详情），再 stack base+update card；`escape()` 先判 `detail_id` 再判 `show_update_card`。
- **触发**：打开渠道详情（顶栏仍可点）→ 点顶栏“新版本”→ 按 Esc。
- **影响**：第一次 Esc 关闭被卡片遮住的详情，画面无变化；第二次才关更新卡；多层隐藏状态被意外清掉。
- **建议**：Esc 顺序按视觉层级（优惠→更新卡→详情→模型层→设置），或打开更新卡时主动关详情。

#### P2-27 数据库打开失败直接 `expect` panic；启动期 autostart/托盘/热键错误被静默吞掉

- **位置**：`app/desktop/src/app.rs:156/197-198/243-244`；`hotkey.rs:58-72`。
- **证据**：`AppRuntime::open(&db_path).expect("无法打开本地数据库 tokenscope.db")`；`let _ = autostart::apply(...)`；`DesktopTray::build(...).ok()`；`hotkey::init` 内 `.spawn(...).ok()`。
- **触发**：DB 被占用/损坏/磁盘满/权限异常；注册表写入失败；托盘/热键线程创建失败。
- **影响**：`windows_subsystem` 下直接消失，无错误框；自启实际未注册、托盘/热键不可用均无提示，违反 §2.1“不许静默吞错”。
- **建议**：DB open 失败弹原生错误并退出（或进入只读修复模式）；启动错误汇总进 `startup_note`/toast；托盘/热键失败至少提示一次。

#### P2-28 单实例：唤回绕过 Iced 状态/重绘；互斥体失败静默放行多实例；新旧进程互不识别

- **位置**：`app/desktop/src/win32.rs:34-50/55-68`；`app/desktop/src/main.rs:324-326`；旧壳 `app/src-tauri/src/lib.rs:299`。
- **证据**：`CreateMutexW` 失败返回 `Some(InstanceGuard{_handle:0})`；`ERROR_ALREADY_EXISTS` 时直接 `ShowWindow/SetForegroundWindow`，不经过 `Msg::ShowWindow`/`finish_window_reveal`，`visible_flag` 仍为 false；原生互斥体 `Global\GrandettokenNativeSingleInstance` 与旧 Tauri `tauri-plugin-single-instance` 不同名。
- **触发**：已有实例隐藏到托盘，用户再次双击 exe；或升级窗口期旧实例未关闭。
- **影响**：旧实例可能空白/不重绘或 Iced 状态错位；互斥体失败时两个进程共享同一 SQLite/配置/网关端口。
- **建议**：通过命名管道/消息把“显示”请求交给运行中实例，走正常 `show_window()`+`repaint_next_frame()`；互斥体失败回退到另一单实例机制或报错；新旧壳共享同名互斥体或安装器确保旧进程先退出。

#### P2-29 全局热键允许注册系统常用组合，输入框聚焦时仍会切窗

- **位置**：`app/desktop/src/hotkey.rs:106-139/58-72`；`hotkey_record.rs:22-72`；`subscriptions.rs:73-88`。
- **证据**：`parse`/`recorded_accel` 只要求“至少一个修饰键”，允许 `Ctrl+C/V/X/A/Z` 等；`GlobalHotKeyEvent` 线程无条件广播 `ToggleWindow`，不检查窗口焦点/输入框。
- **触发**：用户录制 `Ctrl+C`；此后在任何程序（含本应用输入框）复制都会切换本应用显隐。
- **影响**：系统级输入被劫持；应用内输入时窗口突然隐藏。
- **建议**：录制/保存时黑名单常用组合并要求二次确认；应用内聚焦输入框时对全局热键做 debounce/忽略一次。

#### P2-30 从 v0.3.89 覆盖升级后旧网页登录会话不会迁移到原生壳

- **位置**：旧壳 `app/src-tauri/src/weblogin_cmds.rs:64/235`（从主 WebView2 Cookie 罐现读，Cookie 只在 profile）；新壳 `app/runtime/src/web.rs:211-230/319-326`（新 profile `%APPDATA%\com.wacil.tokenscope\webcapture` + `web_session_v1:<id>` 密封进 Store）。
- **证据**：两套 profile 根不同；无一次性迁移代码。
- **触发**：v0.3.89 用户曾用网页登录/网页明细（WorkBuddy 兜底、豆包、Qoder、Google Cloud）→ 覆盖安装 v0.4.0。
- **影响**：新壳读不到旧 Cookie，界面显示未登录/需重新登录；发版说明未提示。
- **建议**：做一次性迁移（从旧 WebView2 profile 读 Cookie 并封存）或发版说明明确“网页登录类渠道升级后需重新登录一次”，并纳入 D11 验收。

#### P2-31 原生安装器不再检测/安装 WebView2 Runtime，干净机器网页登录会失效

- **位置**：`app/src-tauri/tauri.conf.json:56`（旧壳 `embedBootstrapper`）；`build/native-installer.nsi:77-78`（只写 exe+DLL）；`app/webcapture/Cargo.toml:13-16`（tao/wry/webview2-com）。
- **触发**：未预装 Evergreen WebView2 Runtime 的 Windows 10/Server 安装 v0.4.0。
- **影响**：Iced 主界面正常，但 WorkBuddy/豆包/Qoder 网页登录、Google Cloud 登录与后台抓包无法创建 WebView2。
- **建议**：NSIS 安装前检测 Runtime，缺失时调用 Evergreen bootstrapper；至少在 README/安装说明明确“需预装 WebView2 Runtime”。

#### P2-32 NSIS 卸载先清理后杀进程、不删自启项、固定 Sleep 无重试

- **位置**：`build/native-installer.nsi:73-78/99-118`；`app/desktop/src/autostart.rs:53-74`。
- **证据**：卸载段先 `nsExec` 跑 `--cleanup-inject`，再 `taskkill /T /F` + `Sleep 500`；安装段 `taskkill` + `Sleep 800` 后直接 `File`；Uninstall 只删文件/快捷方式/卸载键，未删 `HKCU\...\Run\Grandettoken`（应用会写该键并清理旧 `TokenScope`）。
- **触发**：应用正在运行时卸载/覆盖升级；慢退出/杀软拦截；用户开启自启后卸载。
- **影响**：清理后、被杀前运行实例可重写托管块；`File`/`Delete` 失败；卸载残留自启项指向已删除 exe；旧 Tauri 根级快捷方式可能残留。
- **建议**：先 `taskkill` 并轮询 PID 消失，再 `--cleanup-inject`，最后删文件；`File`/`Delete` 失败重试；卸载删 `Run\Grandettoken`/`Run\TokenScope`；清理旧 `$SMPROGRAMS\Grandettoken.lnk`/桌面快捷方式。

#### P2-33 Android 发布只按本地 tag 判断版本单调，且不校验桌面 Latest 未被抢占

- **位置**：`build/release-android.ps1:54-57`；`../_release/release_store.py:344-361`；`RELEASE.md:114`。
- **证据**：单调性只取 `git tag --list 'android-v*'`；`Assert-ReleasableHead` 只 fetch `origin main` 不取 tags；`release_store` 只检查“本次 Android 版本 release 不是 Latest”，不检查 `android-stable` 指针 release 是否被标成 Latest，也不检查 Latest tag 是否属于桌面 `^vX.Y.Z$`。
- **触发**：干净 clone/浅克隆（本地无 tag）或本地 tag 被清理后以较低版本发布；`android-stable` 被人工/GitHub 标为 Latest。
- **影响**：`android-stable` 被降级，已装高版本判定“已是最新”而卡住更新；桌面 `releases/latest/download/latest.json` 404 或取到 Android 资产，所有桌面端更新中断。
- **建议**：发布前 `git fetch --tags origin` 并查询远端最新 android tag 与 `android-stable` 清单，要求 versionCode/语义版本严格大于当前指针；发布后断言 `releases/latest` tag 匹配桌面版本模式，否则硬失败。

#### P2-34 原生更新器硬编码公钥与 `tauri.conf.json` 公钥没有一致性门禁

- **位置**：`app/runtime/src/updater.rs:22-24/105-120`；`build/verify-signature.js:75-90`；`app/src-tauri/tauri.conf.json:62`。
- **证据**：原生更新器用常量 `UPDATER_PUBKEY_B64` 验签；发版脚本只验证 `tauri.conf.json` 的公钥；仓库内没有脚本比较两者。本次人工核对两者解码后一致。
- **触发**：轮换 minisign 密钥或复制错常量，只改 `tauri.conf.json`/私钥，未同步 runtime 常量。
- **影响**：v0.3.x 旧 Tauri 更新器仍能验签，已升级到 v0.4.x 的用户拒绝所有后续安装包；本地发版门禁仍全绿，属“静默断更”。
- **建议**：公钥作为单一构建产物（构建期生成到 runtime），或在 release/gates 增加解码后逐字节比较。

#### P2-35 Android Keystore 解密/写入失败被吞或未捕获

- **位置**：`android/.../sync/SyncStore.kt:62-69/93-113/126-129/171-173`；`GroupRepository.kt:116-136/238-247`；`SyncViewModel.kt:47-144`；`SyncWorker.kt:13-18`。
- **证据**：`KeystoreBox.decrypt` 抛 `SYNC_KEY_INVALID`，但 `loadGroup()` `catch (_: Exception){null}`，`refreshLocked()` 把 null 当 `NoGroup`，`GroupRepository` 的 `KEY_INVALID` 分支不可达；`saveGroup/saveCache/saveToken` 的 `box.encrypt` 异常未在 `joinLocked/refreshLocked` 转换，`viewModelScope.launch` 无 try/catch。
- **触发**：锁屏/生物识别变更、系统恢复导致 Keystore 密钥失效；Keystore 生成/解密失败时加入/刷新/保存 token。
- **影响**：UI 回到配对页并清空展示，Worker 每轮 NoGroup 且算成功，不提示重新配对；前台可能未捕获异常崩溃。
- **建议**：区分“确实没有组”和“有组但解密失败”，把 `SYNC_KEY_INVALID` 传到 ViewModel/Worker 并提示重新扫码；存储异常收敛为 `JoinResult.Error`/`RefreshResult.Error`；Worker 记诊断并保留缓存。

#### P2-36 凭据扫描的其它盲区：docs-only 提交绕过、无自检、零文件 CLEAN、`.dpapi` 未识别

- **位置**：`.github/workflows/ci.yml:19-30/276-280`；`text-encoding.yml:27-36`；`build/scan-secrets.ps1:15-38/46-70/248-252`。
- **证据**：`ci.yml` 对 `**.md`/`docs/**` 设 `paths-ignore`，`scan-secrets` 只在主任务；`text-encoding.yml` 不跑凭据扫描。扫描器没有 `--self-test`；`git ls-files` 失败且递归 walk 为空时 `scanning 0 files` 后 CLEAN 退出 0；`$keyExt` 不含 `.dpapi`，名称正则不匹配 `release-password.dpapi`。
- **触发**：只改 Markdown/文档但贴入 token；git 不可用/权限错误/错误工作目录；误提交发布口令材料。
- **影响**：公开仓库的凭据扫描可被完全绕过；门禁静默失效；`release-password.dpapi`（同机/同账户可直接解密）可能入库。
- **建议**：把 `scan-secrets` 移到无路径过滤的 workflow 或独立 workflow；增加 `--self-test`；`git ls-files` 失败 exit 2，而不是空集通过；`.dpapi` 加入 `$keyExt` 并补 `password|passwd|pwd` 名称规则；补 `gho_/ghu_/ghs_/ghr_`、PEM、`AIza` 等模式。

#### P2-37 Android 单测/编译完全不在 CI 与 run-gates

- **位置**：`.github/workflows/ci.yml`（无 Android/Gradle 步骤）；`build/run-gates.ps1:21-73`。
- **证据**：Android 的 `testDebugUnitTest` 只在 `build/release-android.ps1:80` 发版时执行；`SyncFixtureTest`、`SignedUpdateManifestVerifierTest` 等契约/安全测试不在推送门禁内。
- **触发**：任何只改 `android/` 或 `contract/` 的 push/PR。
- **影响**：Kotlin 编译错误、契约夹具不一致、更新验签回归要等到发版 Build 才暴露。
- **建议**：CI 增加 Android SDK 缓存并跑 `:app:testDebugUnitTest` 与 `:app:compileReleaseKotlin`；本机 run-gates 至少提供 `-Android` 开关，发版前强制跑。

#### P2-38 发版/架构文档仍指向旧 Tauri 壳、三处版本号与旧构建入口

- **位置**：`RELEASE.md:50/85/106/114/143`；`app/README.md:120`；`README.md:209/234`；`docs/report/acceptance-backlog.md:20`。
- **证据**：RELEASE 仍写“版本号三处”、Build 调 `build/build.ps1 bundle`；实际 `release-desktop.ps1:69` 调 `build-native.ps1` 并用 `app/desktop/target/release/tokenscope-desktop.exe` 打包，版本校验还查 `app/desktop/Cargo.toml`；README 仍写“Tauri 2”“exe 静态链接 WebView2 加载器，单文件交付”；acceptance-backlog 指向已变化的 RELEASE 章节。
- **触发**：维护者按文档执行手工构建/验收。
- **影响**：可能构建/验收版本号同为 0.4.0 的旧 Tauri 壳，而不是实际发布的原生壳；版本同步清单遗漏 desktop Cargo.lock；用户对交付形态的认知过时。
- **建议**：RELEASE 改为“四处版本号”（desktop Cargo.toml + 由 `--locked` 校验 desktop Cargo.lock）；Build 描述改为 `build-native.ps1 + native-installer.nsi + makensis`；README 更新技术栈/交付形态/固定尺寸；删除或标注旧 `build.ps1 bundle` 仅用于旧壳回归。

#### P2-39 `release-desktop -Stage Publish` 不重新验签归档，`release-android Publish` 不复核 HEAD/clean

- **位置**：`build/release-desktop.ps1:120-127`；`build/release-android.ps1:109-112/61`；`../_release/release_store.py:294-363`。
- **证据**：桌面 `verify-signature.js --local` 只在 Build 阶段；Publish 只 `verify_archive`（SHA-256 对 manifest）并上传。Android Publish 没有 `Assert-ReleasableHead`；Build 的 `check-tracked-artifacts`/`check-encoding` 未加 `--self-test`。
- **触发**：归档在 Build 后被替换且 manifest 一起被改；发布状态与操作者预期分离。
- **影响**：发布链缺少纵深防御；门禁单边变绿。
- **建议**：Publish 前对归档 setup.exe+.sig 再跑一次离线验签；Android 同理再跑 `verify-android-release.py`；Publish 复用 `Assert-ReleasableHead`/`Assert-TagFree`；发版路径的 `--self-test` 门禁先证红。

---

### P3（低优/观察项：小优化、代码整洁、非阻断建议）

> 以下为分组表；每条含位置、证据/触发、影响、建议。均为代码研读，除非标注实跑。

| 编号 | 位置 | 证据/触发 | 影响 | 建议 |
|---|---|---|---|---|
| P3-1 | `app/core/src/diaglog/redact.rs:42-52/61-91` | run 字符集不含 `-`，JWT 被拆成多段；`jwt_like` 虽允许 `-` 但已无完整段 | 含 `-` 的 JWT 可能只被部分掩码（短段 <32 字符原样保留），日志可能留下令牌片段 | 先对整段含 `-` 的连续 token 做 JWT 判定，或把 `-` 纳入 run 并用“≥2 个点且每段≥8”保护 UUID；补含 `-` 的 JWT 回归 |
| P3-2 | `app/core/src/appauth.rs:117-128`、`fetch_creds.rs:361-375`、`checkin/http.rs:137/178/198/213/240` | Qoder `source="Qoder · <user_name>"`（可回退 email）进日志；MiniMax 签到 URL 带 `user_id/unix/timezone_id` | 用户上传诊断日志即泄露账号名/邮箱/UID/时区 | `cred_desc` 改 `secret_brief`/账号指纹；URL 只记 host+path；redact 增加 email/uid/timezone 形态 |
| P3-3 | `providers/mod.rs:647-657`、`fetch.rs:1000-1004`、`diaglog/redact.rs:28-56` | 上游 `msg` 含换行被整段写入按行日志 | 可伪造日志行，误导排障 | 写入前把 `\r\n` 折叠为空格（与 `antigravity::safe_hint` 同口径） |
| P3-4 | `app/core/src/fetch.rs:778-789` | 注释写“隐藏=不读凭据”，Keyring/WebSession 仍 `secrets::channel_key` | 隐藏渠道每轮仍查凭据管理器/密钥箱，与裁决语义不符 | 隐藏渠道 `has_key` 只用配置派生信息，或懒加载到管理页 |
| P3-5 | `app/core/src/codex_reset_decision.rs:55-58` | `today_end_at.filter(|t| *t>=now).unwrap_or(now+24h)`；过去值退回 24h | 跨午夜旧输入可能等到明天，违反“今天截止 23:59:59” | `Some(t)` 且 `t<now` 按 `now` 处理或返回 stale；补过去时刻用例 |
| P3-6 | `app/core/src/reset_poll.rs:14-17`、`fetch_once.rs:756-758/553-557` | `Retry-After: 0` → `pause(0)` 立即失效；无 account_id 时 token 轮换换槽 | 重置卡 429 冷却可能被绕过，继续打接口 | `pause` 设最小冷却（5s/60s）；缺 account_id 用稳定账号字段或保留旧槽 |
| P3-7 | `app/core/src/checkin/mod.rs:1064-1072` | `campaignId` 只取 `as_str`，而 `qoder_activities` 同时接受 `as_i64` | 数字 campaignId 被误判 BadShape，丢当天积分 | 抽 `campaign_id_of` 同时接受 string/i64 |
| P3-8 | `app/core/src/checkin/http.rs:15-18`、`fetch.rs:482-488` | `reqwest::Client::builder().build().expect(...)` | TLS/证书环境异常时启动 panic 或签到任务静默停止 | `Fetcher::new` 返回 Result；签到 `direct_client` 失败走 Outcome::Failed/diag |
| P3-9 | `app/core/src/fetch_view.rs:690-695/544-553` | `AmountAnchors::at(updated_at)` 内部用真实 `Local::now()` 算 today0/week0/month0 | stale 跨日/跨周/跨月出现混合窗口，日/周/月消耗错窗口 | 全部从传入 `now` 派生窗口；补 stale 跨日/跨周用例 |
| P3-10 | `app/runtime/src/sync_group.rs:32-40/176-183/252-266` | `sync_read_group` 用当前配置 epoch 解密任意 gist；`sync_restore` 硬编码 epoch 0；`master_of` 不返回 epoch | epoch≠0 的组无法读取/找回，误报“没有变化” | 抽 `load_group_key(gist_id)->(master,relay,epoch)`，epoch 随 keyring/state 持久化 |
| P3-11 | `app/runtime/src/checkin_run.rs:145-156/349-354` | `checkin_now` 与 `checkin_tick_once` 对 `Credential` 错误各记一次 skip | 一次失败两条流水、attempts 双倍、退避跳档 | 只在一处记账；补流水数/attempts 断言 |
| P3-12 | `app/webcapture/src/lib.rs:210-217` | stdout reader `read_to_string` 无上限，随后整段保存 | 异常子进程/注入脚本可让父进程 OOM | `take(MAX_CAPTURE_RESULT_BYTES)`，超限 kill 并报错；按行限长 |
| P3-13 | `app/core/src/sync/qr.rs:3-4`；`app/desktop/src/sync_state.rs:13`；`handlers/update_sync.rs:21-29/228/257/419/444` | core 注释要求默认遮罩；`SyncUiState::default().code_hidden=false`，建组/入组/换码显式置 false，SyncLoaded 即生成二维码 | 同步码=组主密钥，屏幕共享/肩窥即得解密能力 | 默认 `code_hidden=true`；二维码仅在用户点“显示”时生成；进页面/切页自动遮罩 |
| P3-14 | `app/runtime/src/sync_group.rs:112-120` | `sync_rotate` 里 `c.sync_enabled=true`，不读旧值 | 用户已暂停自动同步，轮换后静默恢复上传 | 保持原 `sync_enabled`，或 UI 明确提示“将恢复自动同步” |
| P3-15 | `app/runtime/src/sync_flow.rs:153-156/207-210/347-350`；`core/src/sync/builder.rs:216-232` | 调用方持 Store 全局锁时 `build_for` 内访问 Windows 凭据管理器 | 凭据管理器慢/卡时阻塞轮询、签到、UI 读取 | 先在锁外收集 key fingerprint，再进 store 构建 |
| P3-16 | `app/webcapture/src/lib.rs:88-90`；`browser.rs` 全文无 `switch` | `CaptureRequest.switch` 反序列化后未使用；Qoder 换号由父进程删目录+注入脚本 | 协议语义与安全动作脱节，重构时易丢失清会话 | 删除字段，或在子进程实现清 Cookie/本地存储并读回确认 |
| P3-17 | `app/runtime/src/updater.rs:147-166/266-278` | `resp.json::<LatestManifest>()` / `.json::<Value>()` 未 `error_for_status()`，无 body 上限 | 错误页/超大 JSON 解析失败或内存膨胀，HTTP 错误不区分 | 先 `status.is_success()`，再用 `read_body_capped`（1MB）；notes 截断 |
| P3-18 | `app/webcapture/src/browser.rs:185-220` | `read_cookies` 同步 Err 后下一轮重新排队，直到总超时 | 已确定失败仍白等最多 180s 并反复调用 | 同步 Err 直接 `ControlFlow::Exit`，或 `state.error.is_some()` 时结束 |
| P3-19 | `app/runtime/src/updater.rs:142-145` | 请求前就写 `last_check_at=now`；失败也记 24h | 一次网络失败导致 24h 内不再自动检查 | 成功后再写，或失败按短退避 |
| P3-20 | `build/native-installer.nsi:55-61` | `.onInit` 不读旧 `DisplayVersion`，任何低版本 setup 可覆盖 | 桌面可被降级（功能/协议回退） | 读取旧版本并做语义比较，低于当前时提示/拒绝；给显式 `-AllowDowngrade` |
| P3-21 | `build/make-latest-json.js:75-81` | 仍把 bundle 目录出现 `WebView2Loader.dll` 视为“单 exe 交付被破坏”，提示跑已废弃的静态加载器脚本 | 旧构建残留 DLL 时以错误原因失败；维护者被引向过时流程 | 改为“bundle 目录只允许 setup.exe/.sig/latest.json”，同步 RELEASE |
| P3-22 | `build/check-encoding.js:22` | `TEXT_EXT` 不含 `.nsi/.nsh/.manifest` | 新增 `native-installer.nsi`、`app.manifest` 不在编码门内 | 扩展名加入 `nsi|nsh|manifest` |
| P3-23 | `build/check-tracked-artifacts.js:5-9`；`.gitignore:71-73` | 只拦 `build/qa/**` 与 `.apk/exe/msi/zip/har`；`build/shot-panel-0923.png` 已受跟踪；`.dll` 未拦 | 截图/DLL 仍可能误入库，与 AGENTS §2.2 不一致 | 增加 `.dll`、截图目录/命名规则；品牌图放明确白名单 |
| P3-24 | `build/build-native.ps1:38`；`app/desktop/src/main.rs:308`；`build.rs:34`；`release-desktop.ps1:22-32` | `cargo build --release` 无 `--locked`；原生壳 `include_bytes!("../../src-tauri/icons/32x32.png")`，版本检查不含 `app/desktop/Cargo.lock` | 手动构建可能改写 lock；所谓旧壳死代码仍被原生编译期引用，不能直接删 | 构建加 `--locked`；图标复制到 `app/desktop/assets` 自持；版本检查加 desktop Cargo.lock |
| P3-25 | `build/check-file-size.js:61-62/107-108` | 原生三 crate 只有单文件 500 行，无整组总量预算；`vendor/iced_graphics/src/text/editor.rs` 781 行被排除 | 持续拆 499 行文件可绕过棘轮；vendor 补丁无预算 | 给原生三 crate 加 group 总行数预算（只许下调）；vendor 明确豁免/单独上限 |
| P3-26 | `build/check-ipc-contract.js:23-26` | 只 `readdirSync(app/src)` 顶层；Rust 只扫 `app/src-tauri/src` | `app/src/foo/bar.js` 或 `window.__TAURI__.core.invoke` 会漏扫 | 递归 `app/src/**/*.js` 与 `app/src-tauri/**/*.js`，纳入 `window.__TAURI__.core.invoke` |
| P3-27 | `app/src-tauri/tauri.conf.json:30`；`capabilities/default.json:9/17-18` | CSP 缺 `object-src/base-uri/frame-ancestors/form-action`；`core:default` 含 `core:webview:default`（含 devtools），`updater:default`/`notification:default` 未被前端使用 | XSS 时获得不必要的 devtools/更新/通知能力 | CSP 追加收紧指令；用显式窗口权限替代 `core:default`；删除未使用权限 |
| P3-28 | `app/core/src/config.rs:297`；`README.md:36`；`app/src/index.html:247-248` | `notify_on_crit` 默认 true→false；README 宣传跌破通知；旧 UI 开关初始 aria-checked=true | 新用户默认收不到跌破通知，与文档/旧 UI 预期不一致 | 确认产品意图；保持 false 则更新 README/DESIGN 并说明理由，或改回 true |
| P3-29 | `app/core/src/config.rs:270`；`view.rs:718-724/746-750` | 默认 `sort=custom`，空 `channel_order` 时未列入渠道 `custom_rank=9999`，再按 id 字母序 | 首启首页按 id 字母序，与渠道定义/管理页顺序不一致 | 未列入项用 `vs`/provider 定义索引，或比较返回 Equal 保留稳定排序；补空 order 用例 |
| P3-30 | `app/src-tauri/src/custom_cmds.rs:108/133`、`config_cmds.rs:283/314`；`core/src/fetch.rs:448-454` | core 新增 `lock_catalog_change`，原生壳已接入；旧壳渠道增删/凭据变更直接 `forget_channel` | 旧壳在途取数晚到可写回已删除 id 的缓存/快照，`next_custom_id` 复用空号后串数据 | 旧壳同路径先取 `lock_catalog_change`，或把 gate 下沉到 `forget_channel`/AppState |
| P3-31 | `app/desktop/src/msg.rs:112-114`；`handlers/update_dock.rs:125-150`；`win32.rs:277-291`；`tests.rs:341` | `DockPreview/DockSnap/near_edge` 无生产生产者；测试直接注入 `Msg::DockSnap`；PROGRESS v0.4.0 写“移除自动吸附” | 贴边形态在 v0.4.0 实际不可达，测试是直调消息的假绿；代码/文档/产品口径不一致 | 若产品确认移除：删 Dock 消息/状态/handler/测试并同步 DESIGN/AGENTS；若保留：实现拖动停稳→near_edge→Dock 并加 UI 解除贴边 |
| P3-32 | `app/desktop/src/ui/overlays.rs:49-53`；`handlers/update_sync.rs:18/34/131/195`；`sync_admin.rs:130-140/201-205`；`app.rs:317-330`；`detail_plan.rs:13-24`；`channels_claim.rs:94/108/140`；`channels_admin.rs:150-177`；`update_part4.rs:66-83`；`gateway_admin.rs:381-399`；`update_part3.rs:251-256`；`run_admin.rs:39-50/130-205`；`win32.rs:305-314`；`window_form.rs:110-121/126-130`；`update_sync.rs:388`；`sync.rs:312`；`sync_recovery.rs:53`；`update_part1.rs:22-25`；`sync_admin.rs:52-72`；`update_sync.rs:76-95/177-190` | promo 搜索框是唯一未用 `input_style` 的输入框（默认蓝）；`SyncLoaded` 直接 `self.cfg=get_config()` 可能回退乐观设置；`sync_compare_code`/`sync_recovery_ids` 在 UI 线程做 DPAPI/keyring；Snapshot/详情打开同步读 SQLite；先 toast“已保存”再落盘；密钥草稿只按 id 清；`GatewayLoaded/GatewayUsageLoaded` 无 gen；Run 页大量无 UI 生产者；吸附收起尺寸 8×64 不随字号；`switch_form` 不 conceal 明文/草稿；`&id[..N]` 字节切片（当前 id 十六进制暂不 panic）；托盘 DPI 只在 build 读；`CheckinUpdated` 覆盖刚保存开关；OAuth Start 可重复/无 session gen | 主题不一致、设置回退、UI 卡顿、误报成功、迟到回执覆盖、死代码/功能缺口、潜在截断 | 按条目补 style/异步/gen/防重/统一 conceal/`get(..N)`/DPI 重建；确认产品口径后删除死 handler 或补 UI |
| P3-33 | `android/.../sync/Merge.kt:10-12/18-46/176-188`；`ChannelPresentation.kt:131/282/314`；`Decimal.kt:38-46/72-77` | `snap.v!=1` 返回 false→`SYNC_PAYLOAD_INVALID`，桌面为 `SYNC_UNSUPPORTED_VERSION`；未校验 `errorCode/unit/resetText/date/timeZone/itemId` 即上屏；`Decimal.sum` Long 无溢出检查（桌面 i128） | 载荷升级错误码失真；控制字符/Bidi/超长文本上屏；totals 回绕（当前 UI 未展示） | `validate` 返回错误码；复用桌面字段校验并净化显示字段；改 Long 溢出检查或 BigInteger |
| P3-34 | `android/.../GroupRepository.kt:224-231`；`GitHubDeviceFlow.kt:69-70`；`GitHubLoginDialog.kt:168-173`；`SyncStore.kt:102-113`；`NotificationHelper.kt:113-132`；`WidgetProviders.kt:33-46`；`WidgetSyncBridge.kt:49-51`；`SyncStore.kt:93-100` | 全部来源被水位跳过/来源文件消失被当 NotModified；`verification_uri` 直接 `ACTION_VIEW`；keystore 失效吞成 NoGroup（P2-35）；渠道消失后 low 标记不复位；widget 自定义 `ACTION_REFRESH` 未校验调用方；`generatedAt`（来源心跳）当快照新鲜；Keystore 写失败未捕获（P2-35） | 旧缓存永久保留；钓鱼授权页；低余额提醒永久静默；任意应用可触发刷新耗配额；widget 长期旧值 | 记录合法来源数，0 来源报 `SYNC_NOT_FOUND/PAYLOAD_INVALID`；固定打开 `https://github.com/login/device` 或严格校验；清理消失渠道 low 标记；刷新改显式组件/签名权限；用渠道 `updatedAt`/stale 判新鲜；存储异常收敛 |
| P3-35 | `build/release-android.ps1:109-112/61`；`../_release/release_store.py:294-363` | Android Publish 无 `Assert-ReleasableHead`；Build 的 `check-tracked-artifacts`/`check-encoding` 未 `--self-test`；Publish 不重验归档清单 | 发布状态与 HEAD 分离；门禁单边变绿 | Publish 复用 clean/tag 检查；`--self-test` 前置；Publish 重跑 Android verifier |
| P3-36 | `app/core/src/gateway/http.rs:231-240` | `/healthz` 不做 `is_authorized`，只做 peer_allowed + Origin 拒绝 | LAN 内任意主机可探测端口存在/运行 | 健康检查改为仅回环或要求密钥（或返回 404 不暴露） |
| P3-37 | `build/scan-secrets.ps1:73-94` | 模式只覆盖 `ghp_/github_pat_/sk-/AKIA/JWT/minisign`，缺 `gho_/ghu_/ghs_/ghr_`、PEM、`AIza`、AWS secret、GitLab/Slack token | 非 `ghp_` 形态真实 token 漏报 | 补常见 token/私钥形态；保留精确夹具豁免 |
| P3-38 | `android/app/src/main/AndroidManifest.xml:36-40` | `WidgetConfigActivity` `exported=true`，无权限；任意应用可启动配置页写 widget 配置 | UI 骚扰/错误配置（不泄露数据） | 加签名级权限或校验调用包；仅 launcher 可启动 |
| P3-39 | `build/release-desktop.ps1:120-127`；`../_release/release_store.py` | Publish 只校验归档 SHA-256 对 manifest，不重新用公钥验签 setup.exe | Build 后归档被替换且 manifest 一起改时，发布链无纵深防御 | Publish 前对归档 setup.exe+.sig 再跑 `verify-signature.js --local` |
| P3-40 | `app/desktop/src/tests.rs:341` 等 | 吸附测试直接注入 `docked/DockSnap`，生产入口不存在 | 测试假绿（P3-31） | 增加从拖动/窗口事件到 DockSnap 的端到端测试，或删除测试 |

---

## 5. 专项审计表

### 5.1 高权限链与出网/敏感行为核对表

| 能力 | 实现/出网目标 | 是否必要/受控 | README 披露 | 结论 |
|---|---|---|---|---|
| WorkBuddy 桌面凭据 | `ELECTRON_RUN_AS_NODE=1` 启动官方客户端读内部存储；15s 超时 `taskkill /T /F` | 用户隐藏渠道可停止；仅读本机已登录客户端；无 Job Object，父进程崩溃时子进程可能残留（P3） | 是（README 顶部） | 符合 §2.4；建议补 Job 或父进程退出兜底 |
| Qoder DPAPI/safeStorage | 读本机 `auth.v1.dat`，DPAPI 解密钥 + AES-256-GCM | 只读；失败分档 | 是 | 符合；未发现明文落盘 |
| Antigravity `agy` ConPTY | 系统 PowerShell `EncodedCommand`、单次 `--settings`、`CREATE_SUSPENDED`→Job→Resume、35s、`agy -p` 兜底 | 隐藏分组停止 CLI；Job 失败终止；输出 1MB 上限（P3 非硬上限） | 是 | 符合 §8.5；建议硬停读取 |
| Desktop Commander | 默认自启；npm 固定顶层 0.3.4 + 远程配对；stdio 先 Job 后放行；日志白名单 | 可关；固定版本；但传递依赖无 lockfile/SRI、npm 安装脚本会执行（P2-20） | 是（README 专节） | 符合“默认自启+可关”披露；供应链需加固 |
| webcapture WebView2 | 按需 `--capture` 子进程；独立 profile；Cookie 经匿名 pipe；父进程 DPAPI 密封入 SQLite | 子进程 Job 绑定失败被忽略（P2-19）；安装器不检测 WebView2 Runtime（P2-31） | 部分（Google Cloud 章节） | 需补 Job fail-closed 与 Runtime 部署 |
| 本地网关 LAN | `0.0.0.0:18771`（lan=true 默认）；Bearer/x-api-key/x-goog-api-key 同一 token；Origin 全拒；私网/链路本地限制 | 用户裁决保留 LAN；必须 auth；明文 HTTP 为残余风险 | 是 | 遵守 §16；建议 UI/README 明示“仅可信网络” |
| 注册表自启动 | `HKCU\...\Run\Grandettoken`，清理旧 `TokenScope` | 可关；安装版路径校验；卸载不删 Run（P2-32） | README/DESIGN 提及 | 需补卸载清理 |
| 客户端配置注入 | Trae/WorkBuddy/ZCode/DSH/Claude/Codex/OpenCode；DPAPI 备份；读回校验；值级 stash | 用户确认才写；同来源归属判定会误伤既有配置（P2-3/P3-30） | 是（README 安全表） | 需收紧“我们写的”判定与 stash |
| GitHub 同步 | 仅 `api.github.com`/Gist；token 仅 `bearer_auth`；E2E AES-GCM；401 共用锁 | 默认关；secret gist；无遥测 | 是 | 未发现外泄；P2-16/17 需修 |
| 在线更新 | GitHub Releases `latest.json`；minisign 验签后落盘；200MB 流式上限 | 验签通过才写；version 未清洗可路径穿越（P2-18）；pubkey 双处无门禁（P2-34） | 是 | 需版本白名单/临时目录/公钥门禁 |
| Android 更新 | 固定 `android-stable/android-latest.json`；Ed25519 清单验签；APK SHA-256/证书固定；HTTPS host 白名单 | release 禁明文；测试开关可被环境变量带入 release（P1-6） | README/RELEASE | 需 release 强制关测试开关 |
| 出网目标总览 | 渠道自身域名、GitHub、`open.er-api.com`/`api.frankfurter.dev`、`www.aipromonow.com`、Desktop Commander 远程服务、Google WebView2 | 无遥测；无远程脚本/eval；CSP 仅 self | 是 | 未发现新增可疑出网 |

### 5.2 全仓 `unsafe` 与 `vendor/iced_graphics` 补丁审计

- `unsafe` 出现约 109 处，集中在 18 个文件：`core/{secrets,backup_crypto,antigravity,antigravity_console,doubao_client,tray_icon,inject/process,inject/io}`、`runtime/commander`、`webcapture/{lib,browser}`、`desktop/{win32,hotkey,notify,tray}`、`src-tauri/{commander,window_cmds,webview_cookies}`。逐块审计结论：
  - DPAPI：`CryptProtectData/CryptUnprotectData` 输入/输出 blob 栈上存活，成功后 `LocalFree`；失败不碰 output；无泄漏。
  - 凭据枚举：`CredEnumerateW/CredFree` 有 `CredentialList` Drop；只读 TargetName。
  - Job Object：`CreateJobObjectW`+`SetInformationJobObject`+`AssignProcessToJobObject`，`OwnedHandle`/`Handle` Drop 关闭；Commander 失败会杀子进程并返回 Err；Antigravity 先 `CREATE_SUSPENDED` 再 assign 再 Resume。
  - ConPTY/管道：`InitializeProcThreadAttributeList` 用 `Vec<usize>` 对齐；`File::from_raw_handle` 接管管道；`ClosePseudoConsole` 有 Drop。
  - 进程枚举：`CreateToolhelp32Snapshot` 后 `CloseHandle`；GDI 托盘 `DcGuard/ObjGuard/SelectGuard` 在早退/失败时恢复/删除。
  - WebView2 COM：`CoreWebView2/CookieManager/GetCookies` 后 `take_pwstr` 复制释放；`GetCookiesCompletedHandler` 异步回调；未发现 UI 线程嵌套消息循环。
  - 单实例/窗口：`CreateMutexW` 句柄持有至进程退出；`FindWindowW/ShowWindow/SetWindowPos` 只传有效 HWND；`SetProcessDpiAwarenessContext(-4)` 为文档化常量。
  - 未发现悬垂指针、双重释放、未对齐指针或错误码未查导致的 UB；未覆盖的 FFI 不等于“无问题”，但本轮未发现证据。
- `vendor/iced_graphics`：与 crates.io 0.13.0 逐目录比对，仅 `src/damage.rs` 不同；补丁为 `f32::total_cmp`（避免 NaN 破坏全序导致标准库排序 panic）+ Windows `REPAINT` thread-local 标记（隐藏窗口唤回强制真实视口）。`Cargo.toml` 禁止 unsafe；`damage_patch.rs` 对拍上游、`window_background.rs` 覆盖唤回。未发现 NaN 排序/残影回归；维护成本为每次升级 iced 需重放补丁，PATCH.md 已记录移除条件与 MIT 许可。

### 5.3 新旧桌面端（v0.4.0 原生 vs v0.3.x Tauri）漂移与发版/安装器风险

| 项 | 旧 Tauri 壳 | v0.4.0 原生壳 | 风险/结论 |
|---|---|---|---|
| 构建/交付 | `build/build.ps1 bundle` → `cargo tauri build`，单 exe 静态加载器 | `build-native.ps1` + `makensis` + `native-installer.nsi`，exe + `WebView2Loader.dll` | 文档仍指旧入口（P2-38）；`make-latest-json` 旧 DLL 检查已腐烂（P3-21） |
| 版本号 | 三处（src-tauri Cargo.toml/tauri.conf/Cargo.lock） | 四处（+desktop Cargo.toml；desktop Cargo.lock 未查） | RELEASE 仍写三处（P2-38）；`build-native` 未 `--locked`（P3-24） |
| 更新器 | Tauri updater `ShellExecuteW` 分离启动安装器 | 自研 runtime：下载→minisign 验签→写 `%TEMP%`→`Command::new(path).arg("/S").spawn()` | NSIS `/T` 自杀竞态（P1-3）；version 未清洗（P2-18）；pubkey 双处（P2-34） |
| 安装/卸载 | Tauri NSIS；卸载清 Run | 自定义 NSIS：`%LOCALAPPDATA%\Grandettoken`、同注册表键、`/P`/`/S`、`--cleanup-inject` | 不检测 WebView2 Runtime（P2-31）；卸载顺序/Run/Sleep（P2-32）；无降级保护（P3-20） |
| 网页会话 | Cookie 在主 WebView2 profile，取数现读 | 独立 `webcapture` profile + DPAPI 密封 `web_session_v1` 入 Store | 升级不迁移，需重新登录（P2-30） |
| 单实例 | `tauri-plugin-single-instance` | `Global\GrandettokenNativeSingleInstance`；互斥体失败放行；Win32 唤回绕过 Iced | 新旧互不识别；升级窗口期可并发写（P2-28） |
| 配置注入 | 旧命令 `custom_cmds`/`config_cmds` 直接 `forget_channel` | runtime `custom_add/remove` 先取 `lock_catalog_change` | 旧壳仍有 core 已修的竞态（P3-30） |
| 设置并发 | 同左（整份 Config） | 整份快照 + 异步回执 | P2-21 |
| 主题 | 深/浅切换 | 固定深石墨（§16 2026-12-05 裁决） | 遵守；旧偏好不改写；原生无浅色入口 |
| 前端 | `app/src` 全量静态页 | Iced 原生 UI | 双壳并存；旧壳仍进 CI check，不进入 v0.4.0 安装包 |
| 安装包覆盖 | v0.3.89 已安装：`%LOCALAPPDATA%\Grandettoken`、`Grandettoken.exe`、`HKCU\Software\wacil\Grandettoken`、卸载键 | 同名目录/注册表键/exe 名 | **注册表/路径兼容已实测只读核对**；杀进程/文件替换竞态未真机验收（D11 待） |

### 5.4 文档、门禁脚本与 CI 一致性偏差

| 项 | 现状 | 偏差 | 建议 |
|---|---|---|---|
| AGENTS §4.1 vs `run-gates.ps1` vs `ci.yml` | 主门禁清单基本一致：静态门/jsdom/Rust 三 crate/scan-secrets 都在 | `check-encoding` 只在 `text-encoding.yml`（按设计）；`node --check` 范围三处不同；CI 额外查 build 脚本但漏 `gen-ui-icons.js`/`make-android-manifest.mjs` | 以脚本/workflow 为准回写 §4.1；三处同步新增脚本 |
| Android | `run-gates`/`ci.yml` 均无 Gradle | 仅 release-android Build 跑单测；契约/更新验签不在推送门禁 | CI/本机门禁加 `testDebugUnitTest` + `compileReleaseKotlin` |
| 凭据扫描 | `scan-secrets` 只在 `ci.yml` 主任务 | `paths-ignore` 使 docs-only 提交跳过；`text-encoding.yml` 不扫描 | 独立无路径过滤的 secret workflow；补 `--self-test` |
| 版本号 | 代码四处 0.4.0（desktop/src-tauri/tauri.conf/lock） | RELEASE 写“三处”；desktop Cargo.lock 未查 | 文档改四处；脚本加 desktop lock |
| 构建入口 | release 实际用 `build-native.ps1`/makensis | RELEASE/app README/README 仍写 `build.ps1 bundle`/Tauri/单 exe | 统一为原生构建；旧入口标注仅旧壳回归 |
| 安装器 | 新 NSIS 与旧 Tauri 键/目录兼容 | 文档未写 WebView2 Runtime 前提；未写卸载自启清理；未写旧网页会话需重登 | 更新 RELEASE/README/发版说明；补 D11 验收项 |
| 文件规模 | 前端预算 8855/8881、13664/13669、index 665/697；原生最大 499/500 | 原生无整组预算；vendor 781 行被排除；文件头注释“≤480”与门禁 500 不一致 | 加 group 预算；统一注释口径 |
| 产物门禁 | `check-tracked-artifacts` 拦 QA/安装包 | `.dll`/截图未拦；`build/shot-panel-0923.png` 已受跟踪 | 扩展规则或白名单 |
| 编码门 | 755 个受控文本 UTF-8 | `.nsi/.nsh/.manifest` 未覆盖 | 扩展 `TEXT_EXT` |

---

## 6. 分阶段整改路线图

### 阶段 0：发版前必清（P0/关键 P1，建议按顺序）

1. **修 panic**：`dsh_strip_lead` 改为按 ASCII 前导空格剥离；`expiry_labels` 改 `get(..8)`/`chars().take(8)`。回归：低缩进中文注释、假名/韩文/全角标签、CRLF、嵌套 YAML。
2. **修更新链**：NSIS 去掉对主进程的 `/T`，或改为按 PID 等待父进程退出；原生更新器用 `ShellExecuteW` 分离启动；`File` 失败重试。回归：v0.3.89→v0.4.0 `/P` 与 v0.4.0→v0.4.1 `/S` 两条真机路径（D11）。
3. **修测试隔离**：`capture_root` 改为可注入；`web_tests` 与 `EnvGuard` 共用进程级锁或禁止测试 `set_var`；CI/本机门禁至少加 `--test-threads=1` 兜底。回归：并发跑两组测试 100 次。
4. **修凭据门**：`scan-secrets` 夹具改完整值相等；加 `--self-test`；`git ls-files` 失败 exit 2；docs-only 提交也跑 secret scan；`.dpapi`/`gho_` 等补规则。
5. **修 Android release**：脚本显式关闭 `ALLOW_TEST_UPDATE_URL`、清空测试 manifest URL；`--no-daemon` 或 `-P`；发布前从 APK 断言 `usesCleartextTraffic=false` 与正式 URL。

### 阶段 1：短期加固（P2 高影响面）

1. **网关协议**：Vertex safety 策略在 ChatCompletions 生效；`strip:n` 同步 `expected_choices`；Anthropic 工具交错按 index 缓冲；Vertex finishReason 穷举映射；sticky masking 会话键加随机 session id/仅回填本次占位符。
2. **注入**：Claude Code 无条件快照原值、空 stash 时只在 `model==cfg.model` 时删、`capture` 失败中止；WorkBuddy/Trae/ZCode/DSH 同来源归属与值级 stash 复核。
3. **账号/账务**：Antigravity `limited` 只算 Gemini 池；CheckinCfg/latest_snapshot 加账号 scope；WorkBuddy refresh 槽加 `uin`；MiniMax refresh 单飞 + `expiry_complete` 截断标记；`prune` 归档+删除同事务。
4. **桌面状态**：配置写队列/`FnMut` 提交；gateway busy token；checkin/codex/plan 回执 gen+scope；Esc 栈按视觉层级；DB open 错误框；单实例唤回走 Iced 消息；全局热键黑名单。
5. **安装/升级**：NSIS 检测 WebView2 Runtime；卸载先杀进程再 `--cleanup-inject`、删 Run/旧快捷方式、轮询退出；旧网页会话迁移或发版说明；Android 发布版本/Latest 断言；runtime pubkey 与 tauri.conf 一致性门禁。
6. **文档**：RELEASE 改四处版本号与原生构建；README 更新技术栈/交付形态/固定尺寸；app/README 构建入口；acceptance D11 明确升级/网页会话/安装器项。

### 阶段 2：中期治理（P3/架构）

1. **门禁治理**：原生三 crate 加 group 总行数预算；vendor 豁免/上限；IPC 递归扫描；编码扩展名；产物门禁拦截 dll/截图；ci.yml 增加 build 脚本 node --check / py_compile / makensis 语法检查；Android 单测入 CI。
2. **双壳收敛**：明确旧 Tauri 壳只读维护或下线时间表；旧壳补齐 `lock_catalog_change`、CSP/ACL 最小权限；删除无生产者的 Dock/Run 字段/handler 或补 UI。
3. **诊断/隐私**：redact 修 `-`/换行/邮箱/UID/timezone；隐藏渠道不读 keyring；webcapture stdout 上限；250 条 P3 小项按模块清理。
4. **性能/资源**：secondary fetch 全部 `read_body_capped`；UI 线程 keyring/SQLite 移出；WAL/归档/台账容量回归；托盘 DPI 重建。
5. **验收**：D11/E4/B33/B36 等真机项按 `acceptance-backlog.md` 逐项闭环；发版前以 `run-gates.ps1` **单次退出码 0** 为准，禁止以“单独复跑通过”替代整轮门禁。

---

## 附录 A：本次未跑/受限制项

- `app/src-tauri` 的 `cargo test`：本机 WebView2 静态加载器限制（AGENTS §6.7），只跑 `cargo check --all-targets`。
- Clippy：GNU 工具链未安装 clippy 组件。
- 真机：Iced 六形态/DPI/多显示器/托盘/热键/裸机启动、WebView2 真实登录与 Cookie、NSIS 安装/覆盖升级/卸载、minisign/Ed25519 实际签名、GitHub Release/Android 指针、真实账号与真实上游接口均未跑。
- 未访问任何真实密钥/令牌/邮箱/余额；报告中的用户目录已替换为 `%APPDATA%`/`%TEMP%` 占位。
- GitHub Actions 未在本机触发；CI 结论来自 `ci.yml`/`text-encoding.yml` 静态核对与本机等价命令。

## 附录 B：审查证据索引

- 门禁日志（本机临时文件，未入库）：`%TEMP%\gt-gates-2026-12-06.log`；Android 测试结果：`android/app/build/test-results/testDebugUnitTest/*.xml`（46 tests）。
- 只读子代理报告：core 渠道/存储、core 注入/网关、sync/runtime/webcapture、desktop/unsafe、src-tauri/旧前端、android/契约/构建发版；本报告已对关键条目做源码复核与定级调整。
- 关键源码：`app/core/src/inject/dsh.rs`、`app/desktop/src/ui/detail/expiry_labels.rs`、`build/native-installer.nsi`、`app/desktop/src/handlers/update_overlay.rs`、`app/runtime/src/web_tests.rs`、`build/scan-secrets.ps1`、`android/app/build.gradle.kts`、`build/release-android.ps1`、`app/core/src/gateway_proto/{request,vertex/request,masking,anthropic}.rs`、`app/core/src/inject/cli.rs`、`app/core/src/antigravity.rs`、`app/core/src/store/snapshots.rs`、`app/runtime/src/{sync_flow,sync_oauth,updater,config}.rs`、`app/desktop/src/{app.rs,win32.rs,hotkey.rs,handlers/*}`。

---

*报告完。*
