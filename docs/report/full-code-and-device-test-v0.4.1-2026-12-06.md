# Grandettoken v0.4.1 全量代码审查与 PC/Android 真机测试报告

> 审查对象：`35a5c76`（tag `v0.4.1`），Android `0.1.15 (115)`。**重要**：审查开始时工作区干净、`origin/main == HEAD`；测试收尾时（23:46 起）工作区出现**并发未提交重构**（core `inject/`、`yamledge.rs`、runtime `gateway_inject.rs` 被删除，core/runtime/desktop 新增 `vault_models*` 文件，`lib.rs/models.rs/store/vault.rs`、`runtime/lib.rs`、`runtime/vault_sync.rs`、多个 desktop handler/UI 被修改），并非本次测试产生，也**不在本报告审查/测试范围内**。本报告结论仅对应 `35a5c76`；该未完成重构需作者收尾后另行审查。
> 审查方式：多代理并发只读代码审计 + 串行门禁实跑 + PC 安装版真机操作 + 单台 GPU 模拟器 Android 真机操作；两路交叉复核。
> 纪律：未修改任何产品源码/配置/Git 历史/用户数据；未调用付费上游 API；报告不回显真实密钥、Cookie、令牌、邮箱、账号名、同步码、主机名或余额。测试截图保留在未跟踪的 `build/qa/` 或系统 `%TEMP%`，不进入版本库。
> 验证口径：**实跑（Executed）** / **代码研读（Code-read）** / **未跑（Not run）** 严格区分。未跑项不写“通过”。

---

## 1. 执行摘要

### 1.1 总体结论

v0.4.1 是一次“新功能 + 上一轮审查修复”版本。经代码逐项复核，上一轮 6 项 P1 **已全部修复**：

- **已修 6 项**：DSH 字节切片 panic、积分标签 `split_at` panic、NSIS/更新器 `/T` 互杀主因、runtime `APPDATA` 测试竞态（`app/runtime` 全仓已无 `set_var`/`EnvGuard`）、scan-secrets JWT 前缀豁免、Android release 测试开关。

**代码审查未发现 P0，复核后也未保留 P1**；本轮剩余最高为 P2。新增“远程访问链接同步”把**敏感能力 URL**（ZCode `sid/mid`、Antigravity 完整登录邮箱）放进了同步载荷、桌面明文预览和手机剪贴板/浏览器历史，且同步页默认展示同步码/二维码。交叉复核认为：默认关闭、上传加密、sid/mid 是手机直接打开的必需参数，故降为 **P2-0**；但明文预览/复制与“关闭不等于撤销”必须修。

> **假阳性纠正**：初测曾把“窗口 690×1179 @ (1723,88) 超出 2048×1104”记为 P1。交叉复核发现 2048×1104 是 PowerShell（DPI-unaware）报告的**逻辑**工作区，真实物理屏幕为 **2560×1440、工作区 2560×1380**；窗口物理右/下边界 2413/1267 均在屏内，**不是已复现的越界缺陷**。相关启动/多屏几何竞态降为 P3-30，等待多 DPI 真机复现。

**真机测试结果**：

- **PC 端**：安装版 v0.4.1 在 Windows 10.0.26300 / 物理 2560×1440 / 125% DPI 下运行；首页 14 渠道、缩略单列、胶囊、管理索引、渠道管理、模型与客户端、每日签到（5/5）、外观与显示、Gemini 本机代理（设备在线，但日志有反复重连）、本地模型网关（运行中、2 渠道、5 模型、局域网已开）、同步到手机（已开启，远程链接开关开启）、详情弹层均可见/可操作。窗口 rect 690×1179 @ (1723,88)，物理工作区 2560×1380，完全在屏内（初测“越界”系 DPI 单位混用，已撤销，见 §4.3）。空闲 20s CPU 109ms、WS 78.5MB、private 267.8MB；60s 采样 CPU +1.24s、WS 79.4MB，暂无持续增长证据。
- **Android 端**：仅保留一台 `pika_gpu` 模拟器（Android 14，1080×2400/420dpi，NVIDIA RTX 4070 host GLES 3.1），安装 release APK v0.1.15(115)，证书指纹与仓库固定值一致、`usesCleartextTraffic=false`。冷启动 552ms；加入同步组页、无效同步码校验、关于与更新（0.1.15 已最新）、相机权限/扫码预览/取消、两个 widget provider 注册与 `ACTION_REFRESH` 广播（WorkManager SUCCESS、无 FATAL）、横竖屏切换均通过。**因没有可用的真实同步组/同步码，主界面 tab、远程页、设置页、通知与小组件实例渲染无法在真机上进入**；49 项 Android 单测全部通过。

### 1.2 门禁结论

`build/run-gates.ps1` **EXIT=0，3.3 分钟全绿**：静态门全通过，jsdom 381/381，core 761+6，src-tauri check，runtime 77+2，webcapture 5，desktop 203，scan-secrets 879 文件 CLEAN。Android `testDebugUnitTest --rerun-tasks` 49/49，BUILD SUCCESSFUL。

### 1.3 问题计数（代码逐项复核后）

| 级别 | 复核保留 | 说明 |
|---|---:|---|
| P0 | 0 | 无 |
| P1 | 0 | 上一轮 6 项 P1 已全部修复；本轮复核无新增 P1 |
| P2 | 20 | 含 P2-0 远程链接明文预览/撤销；已删除 5 项误报/设计行为/已移除模块项 |
| P3 | 25 | 见 §6.4；已删除 5 项非 bug（已修补测项、正常重连观察、未复现推测） |

> 上一轮报告的 6 项 P1、39 项 P2、40 项 P3 逐项状态见 §6.5；未修项不因本报告合并而消失。

### 1.4 发版前必须处理 Top 6

1. **远程链接隐私（P2-0）**：完整 `sid/mid` 与邮箱不得进入桌面明文预览/剪贴板/浏览器历史；同步页默认遮罩同步码；补齐开关/同步码提示与契约。
2. **远程链接撤销（P2-1）**：关闭开关后必须可靠清空已发布链接（暂停/401/离线场景也一样）；退组/换组重置开关。
3. **Trae/WorkBuddy 全部积分包过期时显示旧正余额（P2-3）**：改为 `valid=true, remaining=0` 并明示“全部过期/用完”。
4. **Android remoteLinks 单条坏链接使整个来源失效 / 复活已删除链接（P2-11/P2-12）**：逐条校验 + 按失败来源保留。
5. **发布链（P2-14/P2-15）**：Android 版本单调/`android-stable` 回退保护、Publish 重验签；CI 补 Android 与 secret self-test。
6. **账号隔离（P2-2/P2-18/P2-19）**：`latest_snapshot`、WorkBuddy 续期槽、签到状态按账号/凭据 scope。

---

## 2. 测试环境与方法

### 2.1 代码与环境基线

| 项 | 值 |
|---|---|
| 仓库 HEAD | `35a5c76` `release: v0.4.1`（审查开始时工作区干净；23:46 出现并发未提交重构，见文首） |
| tag | `v0.4.0`、`v0.4.1` |
| 桌面版本 | 0.4.1（`app/desktop/Cargo.toml`、`app/src-tauri/*` 四处一致） |
| Android 版本 | 0.1.15 / versionCode 115 |
| PC OS | Windows 10.0.26300 x64 |
| PC 显示 | 物理 2560×1440，物理工作区 2560×1380；逻辑 2048×1104（125% DPI，`GetDpiForWindow=120`） |
| Android AVD | `pika_gpu`，Android 14，1080×2400，420dpi，`hw.gpu.mode=host` |
| Android GPU | `Android Emulator OpenGL ES Translator (NVIDIA GeForce RTX 4070)`，GLES 3.1 |
| 运行实例 | 仅一台模拟器 `emulator-5554`；旧 `pt_bug_audit_1130`/离线实例已关闭 |

### 2.2 多代理分工

| 代理 | 范围 | 产出 |
|---|---|---|
| A | core `remote_links` + sync 全链 + contract + Android Remote | 3 P2 + 10 P3 |
| B | core 上一轮修复复核 + 新回归（dsh/cli/gateway/minimax/antigravity/store/checkin/codex/diaglog） | 修复状态表 + 5 P2 + 7 P3 |
| C | runtime/desktop/build 修复复核（updater/webcapture/sync/config/NSIS/release/scan-secrets） | P1-3/5/6 复核 + 12 项新发现 |
| D | desktop 全量 GUI/状态机（152 文件） | v0.4.1 轮未返回（已停止）；v0.4.0 轮 desktop 子代理已全量覆盖，v0.4.1 仅改 10 个 desktop 文件由 C 复核 + 203 单测 + 真机抽查 |
| E | Android 全量 + contract + widget/update | 5 P2 + 15 P3 |
| F | 全仓覆盖普查（580 跟踪文件）+ 遗留模块精读 | 4 P2 + 17 P3 + 覆盖表 |
| G | 核心/发版候选发现交叉复核 | 见 §9 |
| H | 真机证据与覆盖交叉复核 | 见 §9 |

### 2.3 真机限制与隐私处理

- PC 使用**用户已安装并正在运行的 v0.4.1 实例**，未启动第二实例（单实例互斥），未关闭/退出用户应用；只做导航、截图、布局切换（Ctrl+1/3）与页面查看，未点击保存/删除/领取/更新安装/停止网关/断开同步等会改变真实状态的按钮。
- 因真实同步组含用户数据，未在 Android 输入真实同步码；Android 主界面/远程页/设置/通知/小组件实例渲染无法进入。该限制不因“49 项单测通过”而消失。
- 所有截图中的真实余额、账号、主机名、同步码均已排除在报告正文之外；含同步码/二维码/内部网关域名的 PC 截图已即时删除（因此网关/同步页只剩文字观察记录，无留档截图）。

---

## 3. 自动化门禁与静态检查原始结果

### 3.1 全量门禁（串行）

命令：`powershell -NoProfile -ExecutionPolicy Bypass -File build/run-gates.ps1`；`NO_PROXY=127.0.0.1,localhost,::1`。

| 项 | 结果 |
|---|---|
| 静态门（tracked-artifacts / silent-failures / file-size / css-forms / encoding / app-split / lock-unwrap） | 全部 `--self-test` + 正式检查通过 |
| `check-ipc-contract` | 通过（114 invoke / 114 定义 / 114 注册） |
| `verify-expiry` / `verify-qoder-expiry --self-test` / `verify-quota-plan` | PASS（两个时区 + 坏样本哨兵） |
| `verify-commander --self-test` + 正式 | PASS |
| `node --check` | 全部通过 |
| jsdom 7 项 | `jsdom-smoke` **381/381**；vault/codex-reset/google-cloud/antigravity/gateway/gateway-magpie 全 PASS |
| `core cargo test --locked` | **761 passed; 0 failed; 10 ignored** + sync fixtures **6 passed** |
| `core cargo check --all-targets --locked` | 通过 |
| `src-tauri cargo check --all-targets --locked` | 通过 |
| `runtime cargo test --locked` | **77 passed; 0 failed** + 2 integration（各 1 passed） |
| `webcapture cargo test --locked` | **5 passed** |
| `desktop cargo test --locked` | **203 passed** |
| `scan-secrets.ps1` | scanning **879** files；skipped 12 known fixtures；**CLEAN** |
| **整轮退出码** | **0**（耗时 3.3 min） |

> 上一轮失败的 `web::tests::google_connection_and_refresh_share_profile` 本轮未再失败；`web_tests` 已改为 `capture_request_in` 路径注入。但 `gateway_parity_tests.rs` 仍使用 `EnvGuard::set_var("APPDATA")`，见 P2-21。

### 3.2 Android 单测（实跑）

```text
cd android
./gradlew --offline testDebugUnitTest --rerun-tasks
BUILD SUCCESSFUL in 1m 18s
tests=49 skipped=0 failures=0 errors=0
```

### 3.3 scan-secrets 自检与接线

- `build/scan-secrets.ps1 -SelfTest` 实跑：`PASS scan-secrets self-test`，exit 0。
- 但 `run-gates.ps1:73` 与 `ci.yml:279` 仍只跑普通扫描，**未先跑 `-SelfTest`**；`text-encoding.yml` 不含凭据扫描。见 P2-20。

### 3.4 Android 产物校验（实跑）

| 项 | 结果 |
|---|---|
| `aapt dump badging` | `versionCode=115`、`versionName=0.1.15`、`sdkVersion=26`、`targetSdk=35` |
| `aapt dump xmltree` | `android:usesCleartextTraffic=0x0`（false） |
| `apksigner verify --print-certs` | 签名证书 SHA-256 与 `android/release-public/certificate-sha256.txt` **MATCH**（不在此回显） |
| 安装 | `adb install -r` 成功 |

---

## 4. PC 真机测试

### 4.1 测试矩阵

| 功能/场景 | 结果 | 证据与说明 |
|---|---|---|
| 安装版冷/热启动 | PASS | 进程运行；窗口标题 `Grandettoken`；无崩溃 |
| 首页 14 渠道 | PASS | 摘要三格、渠道卡、状态点、到期/重置提示均渲染 |
| 缩略单列（thumbnail） | PASS | 启动默认布局；两列小卡 |
| 面板/胶囊切换 | PASS | `Ctrl+1` 面板 690×1179；`Ctrl+3` 胶囊 178×53；`Ctrl+1` 恢复 |
| 紧凑条 | NOT RUN | 当前 `compactEnabled=false`，`Ctrl+2` 被忽略；未改用户配置 |
| 单列/双列布局 | NOT RUN | 底栏布局按钮在屏幕外；未用其他入口改配置 |
| 设置与管理索引 | PASS | 10 个入口全部渲染，可点击进入 |
| 渠道管理 | PASS | 14 渠道列表、状态、密钥尾号、当前账号提示；未展开/保存 |
| 模型与客户端 | PASS | 4SAPI 7 个可用模型、客户端 chip、价格/详情/复制按钮 |
| Gemini 本机代理 | PASS（功能观察） | 设备在线、运行日志；**日志出现反复“连接中断，正在重连”**（P3-23） |
| 每日签到 | PASS | 5/5；Trae/WorkBuddy/Qoder/Qoder 国内/MiniMax 状态；未点领取 |
| 外观与显示 | PASS | 字号三档（大选中）、单列默认收起多选、紧凑条开关、签到提醒、胶囊轮播 |
| 本地模型网关 | PASS | 运行中、端口 18771、2 渠道、5 模型、局域网已开；未启停/下架 |
| 同步到手机 | PASS（UI） | 已开启、同步码/二维码、远程链接开关开启、ZCode/Antigravity 就绪；**未复制/打开/发布** |
| 渠道详情弹层 | PASS | OpenCode Go 65%、5h/本周/周期、套餐计划、模型配置；Esc 可关 |
| 窗口几何 | PASS（复核后） | 物理 2560×1440/工作区 2560×1380；窗口 690×1179 @ (1723,88) 完全在屏内；初测“越界”系逻辑/物理单位混用，已撤销（§4.3） |
| 更新检查/安装 | NOT RUN | 未点检查更新；避免改变用户更新状态 |
| 托盘菜单/热键/自启 | NOT RUN | 自启会写真实注册表；热键可能抢占系统组合 |
| 网关启停/测连通/账本 | NOT RUN | 会中断用户正在运行的局域网网关 |
| 同步发布/远程链接开关/轮换/退组 | NOT RUN | 会写用户真实 Gist |
| 密钥箱增删改 | NOT RUN | 会读写真实凭据 |
| 退出 | NOT RUN | 不关闭用户应用 |

### 4.2 性能采样（安装版实机）

| 时间窗 | CPU | 工作集 | Private | 线程/句柄 |
|---|---:|---:|---:|---:|
| 20s | 109ms（约 0.5% 单核） | 78.5MB | 267.8MB | 80 / 949 |
| 60s | +1.24s（约 2.1% 单核） | 79.4MB | 268.0MB | 80 / 932 |

- 60s 内无持续增长证据；但 private 268MB 明显高于 v0.4.0 验收记录的 ~25MB（当时无真实 14 渠道/网关/Commander/同步/远程链接负载）。属**带真实功能负载的内存基线**，建议后续做长时间泄漏对照（P3-24）。
- 空闲 CPU 非 0：当前页面/Commander/网关/同步状态轮询叠加；与“空闲 CPU 0%”目标存在差距，需在纯首页静置 + 隐藏托盘两种基线分别复测。

### 4.3 窗口几何复核（假阳性纠正）

- **初测误报**：`GetWindowRect`（DPI-aware）`1723,88 690×1179` 与 `GetClientRect 690×1179` 本身正确；但 PowerShell `Screen.AllScreens` 报告的 `2048×1104` 是 **125% 下的逻辑工作区**，不是物理工作区。
- **物理复核**：`GetSystemMetrics`（PerMonitorV2）与 NVIDIA 驱动均给出物理屏幕 **2560×1440**、物理工作区 **2560×1380**；窗口右/下边界 `2413/1267` 均在屏内；逻辑换算 `1378,70 552×943`，右/下 `1930/1013` 也小于 `2048×1104`。
- **结论**：**“窗口越界”不成立，撤销原 P1**。`place_initial` 的夹紧算术与观测值一致（`max_x=1870>1723`、`max_y=201>88`，无需移动）；`fit_task`/`place_initial`/`settle_window` 四条路径未在本机失败。
- **保留的潜在风险（P3-30）**：`fit_task` 与 `place_initial` 启动时并发，`ResizeTo` 可能用旧显示器尺寸覆盖 `place_initial` 的结果；`ClampPosition` 只移动不缩尺寸；`Moved` 可能被 `self_move_until` 抑制。单屏未复现，多显示器/混合 DPI 需补回归。
- **证据脚本教训**：后续窗口几何断言必须统一 PerMonitorV2，并同时输出物理窗口矩形、物理工作区、逻辑值；不能把 DPI-unaware PowerShell 的 `Screen.Bounds` 当物理工作区。

---

## 5. Android 真机测试

### 5.1 测试矩阵

| 功能/场景 | 结果 | 证据 |
|---|---|---|
| 单 GPU 模拟器 | PASS | 仅 `emulator-5554`，AVD `pika_gpu`；host NVIDIA GLES 3.1；旧实例已关闭 |
| 安装 v0.1.15(115) | PASS | `adb install -r`；设备 base.apk SHA-256 与 `build/qa/release-android-v0.1.15` 一致；证书固定 MATCH；cleartext=false |
| 冷启动 | PASS | `am start -W` TotalTime 552ms；无 FATAL |
| 加入同步组页 | PASS | 标题/说明/同步码输入/加入/匿名模式/关于与更新 |
| 无效同步码 | PASS | 输入 `GT1INVALID` 后提示“同步码缺少 GT1. 前缀”；无崩溃 |
| 关于与更新 | PASS | 显示 0.1.15 (115)、“已是最新版本”；可重新检查 |
| 扫码 + 相机权限 | PASS | 权限弹窗；授权后相机预览；返回提示“已取消扫描，仍可手动输入同步码” |
| Widget provider 注册 | PASS | `dumpsys appwidget` 有两个 provider（Strip/Card），当前无实例故不持久化 |
| Widget 刷新广播 | PASS | 对两个 provider 发 `ACTION_REFRESH`，`Broadcast completed`，WorkManager `SUCCESS`，无 FATAL |
| 横屏 | PASS（布局观察） | 旋转后正常渲染；加入页下半部分需滚动/不可见（P3-26） |
| 主界面 Dashboard | NOT RUN | 无同步组，App 停在加入页 |
| 远程页（新） | NOT RUN | 无同步组 |
| 设置页/后台间隔/通知 | NOT RUN | 无同步组 |
| 小组件实例添加/配置 | NOT RUN | launcher 的 widget picker 多次点击未进入（系统 launcher 交互失败），未强行绕过 |
| 在线更新下载/安装 | NOT RUN | 当前已最新；不构造降级/假清单 |
| 扫码加入真实组 | NOT RUN | 未使用用户真实同步码 |
| 通知展示 | NOT RUN | 无组/无低余额事件 |
| 日志 | PASS | crash buffer 空；logcat 无 FATAL/AndroidRuntime 异常；WorkManager SUCCESS |
| 资源 | PASS（基线） | `dumpsys meminfo` TOTAL PSS 50,053KB、RSS 164,464KB；top CPU 1% |

### 5.2 Android 覆盖限制

本轮**没有**可用的真实同步组/同步码，因此无法在真机验证：

- Dashboard 的渠道卡、历史、筛选、签到状态；
- 新「远程」页的 ZCode/Antigravity 卡片、复制/打开/浏览器选择、ETag 刷新、stale 徽标；
- 设置页（GitHub 登录、后台间隔、通知开关、版本）；
- 小组件实例渲染、点击刷新、配置页保存；
- 通知权限后的低余额/失败通知；
- 在线更新下载/安装/证书校验全流程；
- Keystore 失效/恢复、多来源合并/失败/水位、真实 Gist 限流。

这些能力目前只有 **49 项 JVM 单测 + 静态代码审查** 覆盖；报告中不把它们写成“真机通过”。

---

## 6. 代码审查结果（v0.4.1）

### 6.1 v0.4.1 对上一轮 P1 的修复确认

| 上一轮 | 状态 | 证据 | 回归风险 |
|---|---|---|---|
| P1-1 `dsh_strip_lead` 字节切片 | **已修** | `app/core/src/inject/dsh.rs:470-481` 改为循环 `strip_prefix(' ')`；`tests_trae_dsh.rs:1251-1256` 覆盖中文注释/CRLF/制表符 | 制表符缩进不再被剥，属预期 |
| P1-2 积分标签 `split_at(8)` | **已修** | `expiry_labels.rs:28-32` 改 `rest.get(..8)`；新增假名/韩文/全角用例 | 无 |
| P1-3 NSIS `/T` 互杀 | **已修（主因）** | `native-installer.nsi:72-76` 去掉 `/T`；`update_overlay.rs:131-166` `DETACHED_PROCESS|CREATE_NEW_PROCESS_GROUP|CREATE_BREAKAWAY_FROM_JOB`，失败降级 | 仍无“等待父 PID 消失/File 重试”；真机 D11 未验收（P2-17） |
| P1-4 runtime `APPDATA` 竞态 | **已修** | `web_tests.rs` 已改用 `capture_request_in` 路径注入；经全仓检索，`app/runtime/src` 与 `tests` 已无任何 `set_var("APPDATA")`/`EnvGuard` | 无 |
| P1-5 scan-secrets JWT 前缀豁免 | **已修（逻辑）** | `scan-secrets.ps1:142-154` 完整夹具匹配；`:156-186` `-SelfTest`；`:90` JWT 含 `-`；`:18` `.dpapi`；`:278-281` 零文件 exit 2 | 自检未接入 run-gates/CI（P2-20） |
| P1-6 Android release 测试开关 | **已修** | `build.gradle.kts:45-53` release 强制 false/空 URL/cleartext false；`release-android.ps1:75-76,82,96-99` 显式清环境、`--no-daemon`、aapt 断言 | 只断言明文，未断言 BuildConfig URL（P2-19） |

### 6.2 P1：无

上一轮 6 项 P1 已修 5、部分修 1；本轮初测的“窗口越界”经交叉复核为 DPI 单位混用假阳性（§4.3），已撤销。以下 P2-0 原按 P1 评估，复核后因“默认关闭 + 加密上传 + sid/mid 为手机直接打开所需”降为 P2。

#### P2-0 远程访问链接把完整设备会话 ID 与登录邮箱带入同步/预览/剪贴板；同步码默认可见

- **模块/维度**：core `remote_links` + sync、desktop 同步页、Android Remote；隐私/凭据边界、真机 UI。
- **位置**：`app/core/src/remote_links.rs:194-216`（ZCode `sid/mid/name`）、`:312-323`（Antigravity `AccountChooser?Email=<完整邮箱>&continue=`）；`app/runtime/src/sync_group.rs:130-142`（预览完整快照）；`app/desktop/src/handlers/update_sync.rs:64-68`、`ui/manage/sync.rs:433-447`（明文输出/复制）；`app/desktop/src/sync_state.rs:13` 等（同步码默认 `code_hidden=false`）；Android `RemoteScreen.kt:270-300`（复制完整 URL/chooser，无敏感剪贴板标记）。
- **验证状态**：**代码研读 + PC 真机**（同步页显示同步码/二维码，远程链接已就绪；未复制/打开真实 URL）。
- **证据**：ZCode URL 含 `deviceSid`/`deviceMid`；Antigravity URL 含 `percent_encode(mail)` 完整邮箱；`sync_preview_payload` 注释写“脱敏 JSON，不含任何凭据”，实际 `build_for` 完整快照原样输出；`url_short_hash` 已定义但未使用；同步码默认直接显示（按钮是“隐藏同步码”而非“显示”）。
- **触发**：用户开启“同步远程访问链接”→ 发布/预览/在手机点复制或打开；屏幕共享/截图/浏览器历史/剪贴板管理器可取得完整 URL；任何拿到同步码（含二维码截图）的人可解密 gist 中的这些 capability URL。
- **影响**：设备远程控制会话标识与账号邮箱扩散到 gist 历史、手机缓存、浏览器历史、剪贴板、桌面“载荷输出”；与 AGENTS §8.5“邮箱只在回调内生成指纹”、contract §1“邮箱和凭据留在采集边界”冲突。
- **建议**：
  1. 桌面“预览上传内容”对 `remoteLinks[].url` 只显示 `host + url_short_hash`；
  2. 同步页/开关/同步码提示明确“链接含设备会话 ID 与登录邮箱；持有同步码即可读取；浏览器历史/剪贴板会保留”；
  3. 同步码默认 `code_hidden=true`，二维码只在用户点“显示”时生成；
  4. 手机复制时加 `ClipDescription.EXTRA_IS_SENSITIVE`，打开仅限浏览器，禁用 `enabled=false`/`stale` 链接；
  5. 优先不把 `Email` 写进 AccountChooser URL（让 Google 选择账号），确需预选则只存脱敏提示。

### 6.3 P2（复核保留 20 项）

#### P2-1 远程链接关闭/退组/轮换不能可靠撤销已发布内容

- **位置**：`app/runtime/src/sync_flow/remote_links.rs:15-30/73-77`；`sync_flow.rs:395-404`；`sync_group.rs:77-128`；`app/core/src/sync/builder.rs:67-85`；Android `GroupRepository.kt:257-261`。
- **证据**：`sync_set_remote_links(false)` 只改配置、清内存指纹，`let _ = sync_publish_now()` 忽略错误；发布条件要求 `sync_enabled && relay && source && !needs_reauth && token`，暂停/401/离线时不发空列表；`poll_remote_links_change` 关闭后直接 return；`forget/create/join/rotate` 不清 `sync_remote_links`，新组首轮会自动带上本机链接。
- **影响**：用户以为已停止共享，旧 gist/手机缓存仍可解密出 sid；换组后新组自动带上链接。
- **建议**：持久化“需清除”状态并允许暂停时重试空列表；退组/建组/入组/轮换重置开关或强制二次确认；载荷加 `remoteLinksEnabled` 顶层标记，手机据此隐藏/清缓存；UI 说明“旧 gist 历史无法远程擦除”。

#### P2-2 `latest_snapshot` 仍不按账号/凭据 scope

- **位置**：`app/core/src/store/snapshots.rs:208-224`；`app/runtime/src/checkin_run.rs:178-185/205-215/410-421`。
- **证据**：SQL 仅 `WHERE provider_id=?1`；签到 claim 前后都用 `def.id` 取基线/现值，账号切换后可能跨账号。
- **影响**：错误的到账确认/漏确认。
- **建议**：新增 `latest_snapshot_scoped`，按 `key_fp`/credential scope 过滤；三处统一 scope；补换号用例。

#### P2-3 Trae/WorkBuddy 全部积分包过期/退款时被当成取数失败，旧正余额继续 stale 展示

- **位置**：`app/core/src/providers/mod.rs:568-570/608-616`（Trae）、`:685-687/729-737`（WorkBuddy）；`fetch.rs:1051-1066`。
- **证据**：过期包在 `counted += 1` 之前 `continue`；全部过期后进入“无可用额度包”错误，管线保留上次成功正余额并 `stale=true`。
- **影响**：用户看到“上次快照 + 正余额”，实际可用积分为 0；余额工具最危险的误导。
- **建议**：区分“无任何包”（错误）与“有包但全部过期/用完”（`valid=true, remaining=0` + extra 说明）；补全部过期夹具。

#### P2-4 WorkBuddy 双区域安装共用一份 at-rest key 缓存，可能永远解不开其中一区

- **位置**：`app/core/src/workbuddy/mod.rs:327/489-513/676-735`；`locate.rs:54/268-313`。
- **证据**：`KEY_CACHE` 是全局 `Mutex<Option<(Vec<u8>, Instant)>>`；`at_rest_key()` 不接收 exe/区域；`find_app_exe()` 只取第一个命中。国内版/国际版同时安装时两套 `atRestSecretKey` 不同。
- **影响**：一区凭据恒定 `KeyMismatch`，长期旧数据/登录失效。
- **建议**：key 缓存按 exe 路径（带 mtime）索引；`at_rest_key(exe)` 显式传参；双装真机验证。

#### P2-5 签到 WorkBuddy 回退域名不重写 Origin/Referer，403 被误判成凭据失效

- **位置**：`app/core/src/checkin/mod.rs:100-118`；`checkin/http.rs:143-145/190-205`；对照 `fetch_once.rs:263-270`。
- **证据**：签到静态 headers 把 `Origin: workbuddy.cn` 原样发给 `codebuddy.cn` 回退入口；取数路径已用 `same_origin_header` 改写；签到 401/403 直接 `AuthNeeded`。
- **影响**：回退入口 403 → 提示重新登录，用户操作无效，回退链断。
- **建议**：共享 `same_origin_header`；跨域头不匹配的 403 记 Retry/BadShape，不判 AuthNeeded。

#### P2-7 MiniMax 刷新后回写客户端凭据失败静默吞错

- **位置**：`app/core/src/minimax.rs:273-303/406-438`。
- **证据**：服务端刷新已轮换 `refreshToken`，但 `write_back` 失败时只写 `diaglog`，调用方与 UI 无错误提示；重启后客户端文件仍是旧令牌。
- **影响**：官方客户端可能被踢下线；用户无提示。
- **建议**：回写失败向 UI 上报可见告警/错误态；补回写失败测试。

#### P2-8 MiniMax 账本截断仍可能 `expiry_complete=true`

- **位置**：`app/core/src/minimax.rs:805/871-873`（及 `parse_lots` 60 条/页、`page_size=100`）。
- **证据**：`truncated = total.is_finite() && lots.len()<total && page>5`；`total=INFINITY` 时永不 finite；单页超过 60 条被静默丢弃，下一页空导致提前 break。
- **影响**：临期积分漏报且宣称完整。
- **建议**：记录 `hit_page_cap`/`last_page_non_empty`；`page_size` 与 `parse_lots` 上限一致；任何触顶置 false。

#### P2-11 Android remoteLinks 单条坏链接使整个来源 `PAYLOAD_INVALID`，且跨语言长度口径不一致

- **位置**：`android/.../sync/Merge.kt:63-108/119-121`；`GroupRepository.kt:100-105/215-217/242-255`；`Models.kt:28-32`；对照 `core/src/sync/model.rs:278-289`、`remote_links.rs:131-190`。
- **证据**：`validate()` 对 remoteLinks 任一条 URL 失败即整体 false；未知 `RemoteLinkKind` 解码抛 `SerializationException` 整源失败；Rust `chars().count()` vs Kotlin UTF-16 length；Rust `url::Url` vs Java `URI` 边界不完全等价。
- **影响**：一条坏链接/新 kind/emoji 电脑名会让该 PC 所有渠道从手机消失；新旧 Android 看到不同数据。
- **建议**：逐条校验、非法条目丢弃并计诊断；未知 kind 跳过；统一 Unicode code point 计数；共享负向 fixture；join 时保留“渠道合法但链接非法”的来源。

#### P2-12 Android `retainMissing` 会复活成功来源已主动删除的旧 remote link

- **位置**：`android/.../sync/Merge.kt:207-236`；`GroupRepository.kt:256-261`。
- **证据**：`retainMissing` 只看 `(source,id)` 是否缺失，不区分来源是否失败/被跳过；PC-A 成功发布空列表（用户关闭）而 PC-B 失败时，A 的旧链接被重新加入并标 stale。
- **影响**：用户关闭远程链接后手机仍显示旧 capability URL（可打开/复制）。
- **建议**：只对“本轮失败/跳过的来源”保留；stale 链接禁用打开/复制；补“成功清空 + 另一来源失败”用例。

#### P2-13 Android Keystore 冷启动失效无恢复路径，refresh 保存异常未收敛

- **位置**：`SyncViewModel.kt:37-47/84-146`；`SyncStore.kt:23-37/102-113`；`GroupRepository.kt:145-154/262-265`。
- **证据**：`initialState()` 把 `loadGroup()==null` 直接进配对页；`KeystoreBox.key()` 从不删除/重建 alias；refresh 成功路径的 `saveCache/saveEtag/saveLastRefresh` 在 try 之外，`GeneralSecurityException` 可能逃出协程。
- **影响**：用户看到“从未加入”，无错误/恢复入口；alias 永久失效时重新扫码也失败；前台刷新可能崩溃。
- **建议**：`hasGroup && loadGroup==null` 进入“本机密钥失效”恢复页，清除 prefs + `deleteEntry` 后重扫；refresh 保存包 try/catch 映射 `RefreshResult.Error`；Worker 对 KEY_INVALID 非 success。

#### P2-14 Android 发布仍只按本地 tag 单调，不比较 `android-stable` 指针；Latest 未防 Android 抢占

- **位置**：`build/release-android.ps1:54-57/115-125`；`../_release/release_store.py:320-361`。
- **证据**：只 `git tag --list 'android-v*'`，不 `fetch --tags`；publish 对 pointer `--clobber`，不读当前 versionCode；Latest 只检查本次 Android release 不是 Latest，不检查 Latest tag 属桌面 `vX.Y.Z`。
- **影响**：`android-stable` 可被降级，已装高版本永久卡更新；桌面 `releases/latest/download/latest.json` 可能 404 或被 Android 资产占用。
- **建议**：Build 前 fetch tags + 读远端指针，要求 versionCode 严格递增；Publish 前后断言 Latest 属桌面；拒绝降级。

#### P2-15 Android 单测/编译仍不在 CI 与 run-gates；secret self-test/docs-only 扫描未闭环

- **位置**：`.github/workflows/ci.yml`（无 Gradle）；`build/run-gates.ps1:20-73`；`ci.yml:19-32/279`；`text-encoding.yml:27-36`；`scan-secrets.ps1:156`。
- **证据**：Android 测试只在 release-android 发版 Build 跑；`scan-secrets -SelfTest` 不在任何自动门禁；docs-only 提交因 `paths-ignore` 跳过 CI，text-encoding 不跑 secret。
- **影响**：Kotlin/契约/remoteLinks 回归到发版才暴露；扫描器自身规则失效不被发现；文档-only 提交可绕过凭据扫描。
- **建议**：CI 加 Android job（testDebugUnitTest + compileReleaseKotlin）；run-gates 加 `-Android` 并在发版前强制；secret 扫描加 `-SelfTest` 且放入无路径过滤 workflow。

#### P2-17 Anthropic 流式并行工具调用交错仍会重复 content_block/截断参数（上一轮 P2-4 未修）

- **位置**：`app/core/src/gateway_proto/anthropic.rs:536-570/656-677`。
- **证据**：`ensure_tool` 在 0→1→0 交错时关闭 1、为 0 分配新 block 并覆盖映射；前半段参数已随旧块关闭。
- **影响**：Claude Code 收到重复/截断 tool_use，参数 JSON 无效。
- **建议**：按 tool index 缓冲参数，完成时一次性闭合；补 0→1→0 用例。

#### P2-18 WorkBuddy 续期成果按区域单槽，旧账号令牌排在 live 前（上一轮 P2-9 未修）

- **位置**：`app/core/src/workbuddy/mod.rs:1172-1216/981-992/1044-1055`。
- **证据**：`StoredRefresh` 无 `uin`；同区域多账号共用一个 keyring 槽；候选先放 stored 再放 live。
- **影响**：换号后可能显示旧账号余额；多账号后刷新互相覆盖。
- **建议**：`StoredRefresh` 加 `uin`，按 `(region,uin)` 分键；丢弃与 live 不一致项。

#### P2-19 CheckinCfg 未按账号隔离（上一轮 P2-10 未修）

- **位置**：`app/core/src/checkin/mod.rs:488-545/583-596`。
- **证据**：`CheckinCfg` 只按渠道 id 存 `last_day/last_code/activity_state`；换号后旧账号当天已签会让新账号跳过。
- **建议**：加账号 scope；切换账号重置当天状态；补换号用例。

#### P2-20 二级取数/刷新路径仍无界读取响应体（上一轮 P2-13 未修）

- **位置**：`checkin/http.rs:189`；`workbuddy/mod.rs:1270/1385`；`qoderweb.rs:235`；`minimax.rs:349/829`；`fx.rs:115`；`workbuddy/mod.rs:383-395`。
- **证据**：`text()/bytes()/json()/read_to_string` 无上限；主取数链路有 `read_body_capped(2MB)`。
- **影响**：恶意/异常上游可让常驻进程 OOM。
- **建议**：统一 `read_body_capped`；子进程输出同样限长。

#### P2-22 core 写失败仍只 `eprintln!`（上一轮 P2-14 未修）

- **位置**：`fetch_db.rs:213/218/223/238/246/262/270`；`store/mod.rs:187`；`store/snapshots.rs:117/318/906`；`fetch_view.rs:508-515/641/683`；`checkin_run.rs:273-275`。
- **影响**：SQLite busy/IO/磁盘满时，今日/本周消耗、到账、签到流水静默缺失或偏小；GUI 无提示。
- **建议**：diaglog 节流 + 首次 UI 横幅/toast；签到流水失败至少记诊断。

#### P2-23 旧壳/新壳单实例互不识别；新壳唤回绕过 Iced 状态（上一轮 P2-28 残留）

- **位置**：`app/desktop/src/win32.rs:34-68`；`main.rs:324-326`；旧壳 `app/src-tauri/src/lib.rs:299`。
- **证据**：原生互斥体 `Global\GrandettokenNativeSingleInstance` 与旧 Tauri 不同名；`CreateMutexW` 失败静默放行；`activate_existing_window` 直接 Win32 Show，不走 `Msg::ShowWindow`/重绘标记。
- **影响**：升级窗口期两进程共享 SQLite/配置/网关端口；托盘隐藏时双击 exe 可能唤回空白/状态错位。
- **建议**：新旧共享互斥体或安装器强杀旧进程；唤回走命名管道/消息进入正常 `show_window`。

#### P2-24 桌面设置整份快照保存仍可能乱序覆盖；gateway busy/回执代际仍是旧问题

- **位置**：`app/desktop/src/handlers/mod.rs:62-89`；`runtime/config.rs:95-104`；`handlers/gateway_admin.rs:72-84/274-341`；`update_part4.rs:133-136/248-250/266-268/294-301`；`checkin_center.rs:22-75`；`detail_codex.rs:14-36`；`detail.rs:312-328`。
- **证据**：仍发送整份 `Config`，`cfg_gen` 只用于失败回滚；`busy` 无持有者 token，任何回执 `clear()`；签到/Codex/PlanSaved 仍无 gen/scope（v0.4.1 只修了 plan_settings 同步部分）。
- **影响**：快速连续设置可能“重启后自己变回去”；忙碌提示提前消失/并发启停；迟到回执覆盖新签到/建议/套餐。
- **建议**：配置写入串行化或提交 `FnMut(&mut Config)`；busy 改 `(op_id,kind)`；回执带 gen/scope。

---

### 6.4 P3（复核保留 25 项，按模块分组）

| 编号 | 位置 | 证据/触发 | 影响 | 建议 |
|---|---|---|---|---|
| P3-1 | `core/src/remote_links.rs:188-193/286-289/375-376`；`runtime/sync_flow/remote_links.rs:73-90` | 探测 `read_to_string` 无大小上限，20s 轮询；发布路径在 store 锁内 | 大文件/慢盘阻塞 tokio/DB 锁 | `spawn_blocking` + metadata 限幅，移出 store 锁 |
| P3-2 | `core/src/sync/merge.rs:142-155`；`sync/model.rs:79-84` | core 合并不实现 `retainMissing`/`stale`，合并结果无总上限 | 旧壳/其他消费方 stale 永 false；多来源可放大 | 合并入口接收 previous，统一 stale + 总上限 |
| P3-3 | `core/src/sync/model.rs:278-296`；Android `Merge.kt:101-107` | `label/host/account_hint` 只校验长度，不拒控制字符/Bidi；Rust chars vs Kotlin UTF-16 | UI 文本欺骗/换行；跨端校验不一致 | 统一净化与 code point 口径 |
| P3-4 | `core/src/remote_links.rs:131-190` | 未拒绝显式非 443 端口、fragment；ZCode query 任意键；Antigravity 重复 continue 不拒 | 同官方域参数注入/开放重定向取决于上游 | 拒绝端口/fragment；query/continue 白名单 |
| P3-5 | `core/src/remote_links.rs` 未知 kind；`android/.../Models.kt:28-49` | 未知枚举解码失败整源跳过 | PC 先升级、手机旧版时整源消失 | 逐元素宽松解码，未知 kind 跳过 |
| P3-6 | `runtime/sync_flow.rs:314-336`；`remote_links.rs:32-42` | 成功后重探测指纹而非记录实际发送指纹；pending 复用旧密文 | 变更最长延迟一个发布周期 | prepare 返回实际快照指纹；pending 内容变化时重建 |
| P3-7 | `core/src/remote_links.rs:77-86/188-193` | 读取失败与“本机无链接”都返回空数组 | 手机端缓存被空列表清掉 | 三态探测 `unknown/empty/ok`；不可读沿用缓存 |
| P3-8 | `desktop/src/sync_state.rs:13`；`handlers/update_sync.rs:21-29` | 同步码默认 `code_hidden=false`，SyncLoaded 即生成二维码 | 屏幕共享/肩窥即得主密钥 | 默认遮罩，点“显示”才生成 |
| P3-10 | `core/src/diaglog/redact.rs:60-85` | 含 `-` JWT 仅“≥32 且每段≥8”才掩；`alg=none`/短段仍漏；长连字符 host 可能误掩 | 日志残留令牌片段/丢失 host | 更保守判定 + 含 `-` JWT/长 host 回归 |
| P3-11 | `core/src/fetch.rs:778-789` | 隐藏渠道 Keyring/WebSession 仍读 `secrets::channel_key` | 与“隐藏不读凭据”注释不符 | 隐藏渠道只用配置派生信息/懒加载 |
| P3-14 | `core/src/checkin/mod.rs:1067-1073` | 数字 campaignId 接受负数 | claim URL 拼 `-1`，4xx | 只接受 `>0`，补数字测试 |
| P3-15 | `core/src/checkin/http.rs:15-18`；`fetch.rs:482-488` | reqwest client `.expect` | TLS/证书环境异常时启动 panic/签到任务停止 | 返回 Result，走失败态 |
| P3-16 | `core/src/fetch_view.rs:690-695/544-553` | `AmountAnchors::at(updated_at)` 内部用真实 Local::now() 算 today0/week0/month0 | stale 跨日/周/月混合窗口 | 全部从传入 now 派生 |
| P3-17 | `core/src/store/snapshots.rs:758-764` | `Store::series(buckets=0)` 下溢 panic | 公开 API 潜伏 panic | 入口 `buckets==0` 返回空 |
| P3-18 | `core/src/doubao_client.rs:224-226` | PE build 非 0 直接回落陈旧版本 | 豆包请求持续业务失败 | build 不参与时忽略，记诊断 |
| P3-19 | `app/src-tauri/src/google_cloud_web.rs:352-372` | Timeout 分支不销毁后台窗口 | 隐藏 WebView2 多驻留一个周期 | Timeout 同样 destroy/hide |
| P3-20 | `app/src-tauri/src/window_cmds.rs:17-23` | `recent_changes(...).unwrap_or_default()` | DB 错误显示“无变动” | 返回 Err/错误态 |
| P3-21 | `app/src/app-update.js:252-276` | `finished` 不重绘进度条 | 进度条停在最后一档 | finished 调用 paint/overlay |
| P3-22 | `app/src/promo-page.js:11-13` | JSON-LD 逐块无 try/catch | 一个坏块拖垮整份列表 | 逐块 try/skip |
| P3-23 | `app/src/google-cloud.js:25-33/85-88` | 明细含 0 余额记录仍称“可用” | 与顶部口径不一致 | records 同 remaining>0 过滤 |
| P3-24 | `app/src/app-checkin.js:432-449/638-643` | 首读失败无错误态 | 永久“正在读取” | CK_ERR + 重试按钮 |
| P3-26 | Android 横屏 | 加入页下半部分超出屏幕且无滚动证据 | 横屏内容不可达 | 页面加 verticalScroll/insets |
| P3-27 | Android `WidgetConfigActivity` exported 无权限；`WidgetProviders` 广播 | 任意应用可启动配置页/触发 ACTION_REFRESH；无 widget id 时无 UI | 配置骚扰/刷新耗配额 | 校验调用方/签名权限；ACTION_REFRESH 独立 internal receiver |
| P3-28 | Android `NotificationHelper`/`WidgetSyncBridge`/`Decimal` 等 | 低余额标记不复位、generatedAt 当新鲜、Long 溢出、verification_uri 未固定 | 提醒静默/旧值/错误提示 | 按来源失败清理、updatedAt 判新鲜、addExact、固定 github.com/login/device |
| P3-29 | PC `diag.log`（实跑观察） | 891 条“续期失败 0 条”固定文案；67 条取数失败（超时/无法连接/限频） | 诊断日志被噪声淹没，真实失败难定位 | 续期成功不写“失败 0 条”；失败按状态节流；日志轮转/大小治理 |

---

### 6.5 上一轮报告问题状态矩阵（简表）

> 仅列状态；编号沿用上一轮报告 `docs/report/full-code-review-2026-12-06.md`（与本报告 §6.4 的 P3 编号无关）。详细证据见旧报告对应编号。

| 状态 | 编号 |
|---|---|
| **已修** | P1-1、P1-2、P1-3（主因）、P1-5、P1-6；P2-1、P2-2（部分）、P2-6（部分）、P2-7、P2-12、P2-16、P2-17、P2-18（部分）、P2-19、P3-5、P3-6、P3-7、P3-14、P3-18、P3-21、P3-22、P3-30、P3-31、P3-32、P3-33（部分）、P3-34（部分）、P3-35（部分） |
| **部分修复/仍存在** | P1-4；P2-3（部分）、P2-8（部分）、P2-15（部分）、P2-21（未修）、P2-22（未修）、P2-27（未修）、P2-30（未修）、P2-31（未修）、P2-32（部分）、P2-33（未修）、P2-34（未修）、P2-35（未修）、P2-36（未修）、P2-37（未修）、P2-38（未修）、P2-39（部分） |
| **确认未修** | P2-4、P2-5、P2-9、P2-10、P2-11、P2-13、P2-14、P2-20、P2-23、P2-24、P2-25（部分）、P2-26、P2-28、P2-29（部分）、P2-30、P2-31、P2-32、P2-33、P2-34、P2-35、P2-36、P2-37、P2-38、P2-39 |
| **P3 残余** | 见 §6.4 与上一轮报告；其中 P3-1（JWT `-`）部分修、P3-13（同步码默认可见）未修、P3-29（默认排序）未复核、P3-30（旧壳锁）未修 |

> 说明：状态矩阵中的“已修”仅指源码层；无真机/单测覆盖的修复仍可能回归（例如 P1-3 的安装器、P1-6 的 release 构建）。

---

## 7. 专项审计

### 7.1 高权限链与出网

| 能力 | v0.4.1 变化 | 结论 |
|---|---|---|
| WorkBuddy `ELECTRON_RUN_AS_NODE` | 未变；双区域 key 缓存问题 P2-4 | 仍符合 §2.4 披露；建议按 exe 分 key |
| Qoder DPAPI/safeStorage | 未变 | 只读；无明文落盘 |
| Antigravity ConPTY/Job | 未变；`limited` 已修为 Gemini 池；远程链接新增邮箱 URL（P2-0） | Job 仍 fail-closed；邮箱边界需修 |
| Desktop Commander | 未变；真机设备在线但日志反复重连（P3-25）；npm 传递依赖无 lockfile/SRI（旧 P2-20） | 默认自启/可关/披露完整；供应链加固仍在 |
| webcapture | Job 失败已 fail-closed；stdout 2MB；`switch` 字段删除；同步 Cookie 失败直接退出 | 安全属性改善；旧网页会话未迁移（P2-30） |
| 本地网关 | 运行中 18771、LAN 开；2 渠道/5 模型；鉴权/Origin/限长未变 | 遵守 §16；明文 LAN 残余风险仍记录 |
| 远程链接同步（新） | 读取 ZCode/Antigravity 本机配置，生成 capability URL，默认关闭；E2E 加密入 gist | 新敏感能力；P2-0/P2-1 必须先修披露与撤销 |
| 在线更新 | minisign 验签、200MB、version 白名单、临时路径仍固定 | P2-18/旧 P2-34 仍在 |
| Android 更新 | release 强制 cleartext=false/URL 空；证书固定 MATCH；Ed25519 清单 | P2-14 版本/Latest 仍需修 |

### 7.2 `unsafe` 与 vendor

- 全仓 `unsafe` 仍集中在 DPAPI、凭据枚举、Job Object、ConPTY、WebView2 COM、Win32 窗口/托盘；本轮未发现新增内存安全问题。重点复核：
  - `webcapture/lib.rs:197-205` Job 绑定失败 kill+wait+Err（已修）；
  - `update_overlay.rs:131-166` `CREATE_BREAKAWAY_FROM_JOB` 失败回退；
  - `antigravity_console.rs` `CREATE_SUSPENDED`→AssignJob→Resume 未变；
  - `backup_crypto.rs` `LocalFree`/`CredFree` 清理未变。
- `vendor/iced_graphics` 仍只改 `damage.rs`（`total_cmp` + Windows `REPAINT`），无 unsafe；`damage_patch.rs`/`window_background.rs` 覆盖。未发现回归。
- 风险：`CREATE_BREAKAWAY_FROM_JOB` 在上层 Job 不允许 breakaway 时会降级，安装器仍可能留在父 Job；需真机 D11 验证（P1-3 残余）。

### 7.3 覆盖矩阵与未覆盖

- 跟踪文件 580 个（`git ls-files` 统计，排除 target/node_modules/QA 产物）；六路子代理按 core 业务、core 注入/网关、sync/runtime/webcapture、desktop、src-tauri/前端、android/构建分工；覆盖普查代理精读 110 个 core/src-tauri/frontend/build/contract 文件，并列出剩余需人工确认清单。
- 本轮**没有**逐行读完的文件（诚实列出）：
  - `app/desktop/src` 152 个（v0.4.1 轮 D 代理未返回；v0.4.0 轮曾由 desktop 子代理全量覆盖，v0.4.1 仅 10 个 desktop 文件变更由 C 复核；本轮另有 203 单测 + 真机抽查）；
  - `app/src-tauri/src` 31 个、`app/src` 5 个 JS + HTML/CSS/资产；
  - Android 74 个（47 Kotlin + 25 res/xml + 2 Manifest）中的部分 UI/资源/测试；
  - `build` 48 个脚本（重点 `jsdom-smoke.js`、`verify-gateway.js`、`verify-refresh-stability.js`、`build.ps1` 等）；
  - `vendor/iced_graphics` 34 个（仅 damage.rs 与测试覆盖）；
  - `build/qa/**` 未跟踪历史 QA 脚本/证据（不计入产品源码）。
- 这些未读文件不等于“无问题”，只表示本轮未取得逐行证据；不能声称“全部 580 文件逐行审完”。

### 7.4 文档/门禁/CI 一致性

| 项 | 现状 | 偏差 |
|---|---|---|
| AGENTS §4.1 / run-gates / ci.yml | 主门禁一致 | `scan-secrets -SelfTest` 未接入；Android 未接入；`check-encoding` 只在 text-encoding |
| 版本号 | 代码四处 0.4.1 | RELEASE 仍写“三处”；desktop Cargo.lock 未纳入版本检查 |
| 构建入口 | release 走 build-native + makensis | RELEASE/app README 仍写 `build.ps1 bundle`、Tauri/单 exe |
| 安装器 | WebView2Loader 随包；卸载清 Run | 不检测 WebView2 Runtime；固定 Sleep/File 重试缺失；无降级保护 |
| 远程链接契约 | 新增 `remoteLinks` | fixture `plaintextJson` 无 remoteLinks；README §1/§5.7 与实现冲突；`source/stale` 未文档化 |
| Android 文档 | 新 Remote 页/远程链接 | contract §10/§14 仍写“GitHub 登录未实现/仅匿名” |
| 产物门禁 | check-tracked-artifacts | `.dll`/截图未拦；`build/scan-secrets` 特殊文件名 `Test-Path` 通配风险 |

---

## 8. 交叉复核结论

两路独立复核代理（G：核心/发版；H：真机证据/覆盖）已完成。关键纠偏与确认：

### 8.1 窗口“越界”假阳性（已撤销 P1）

- G/H 均确认：`2048×1104` 是 2560×1440@125% 的**逻辑**工作区；窗口物理 `690×1179 @ (1723,88)` 右/下边界 2413/1267，在物理工作区 2560×1380 内；逻辑换算 1930/1013 也小于 2048/1104。
- `place_initial` 的夹紧算术：`max_x=2560-690=1870>1723`、`max_y=1380-1179=201>88`，无需移动；`fit_task`/`settle_window` 也未失效。
- 初测错误来自 DPI-unaware PowerShell 的 `Screen.AllScreens` + `CopyFromScreen`；后续必须统一 PerMonitorV2 探针。保留 P3-30 的启动并发/多屏风险。

### 8.2 远程链接隐私降级 P1→P2

- G：默认 `sync_remote_links=false`、上传 AES-GCM、sid/mid 是手机直接打开的必需参数；日志侧只写哈希。**不构成 P1**。
- 但“预览上传内容”明文可复制 bearer URL、同步码默认可见、关闭开关不保证撤销/清历史，均成立；定 P2-0/P2-1。
- H：PC 真机同步页确实显示同步码/二维码与远程链接就绪；含同步码截图已删除，未复制/打开真实 URL。

### 8.3 真机证据可信度（H）

| 证据 | 结论 |
|---|---|
| Android 仅一台 `pika_gpu`、host NVIDIA GLES 3.1、Android 14/1080×2400/420dpi | 已证实 |
| APK v0.1.15(115) 与 `build/qa/release-android-v0.1.15` SHA-256 一致；证书 MATCH；cleartext=false | 已证实 |
| 加入页/无效码/关于更新/扫码权限/预览/取消/横屏 PairScreen/无 FATAL | 已证实 |
| widget provider 注册 + ACTION_REFRESH/WorkManager SUCCESS | 已证实 |
| Dashboard/Remote/Settings/widget 实例/更新安装/通知 | **未证实**（无同步组/无实例） |
| PC 首页/管理/渠道/模型/签到/Commander/详情/显示/胶囊 | 已证实（截图） |
| PC 网关/同步/密钥箱/刷新与启动/关于 | 部分/未证实；网关/同步截图因隐私删除，密钥箱/刷新/关于未进入 |
| PC 窗口几何 | 复核后 PASS（见 8.1） |
| PC CPU/内存 | 主代理实测有输出，但无独立产物复核；按实跑数据引用 |

### 8.4 其它复核结论

- `latest_snapshot` 无 scope **成立**（P2-2）。
- Anthropic 并行工具交错 **成立且未修**（P2-17）。
- Android remoteLinks 整源拒绝 **成立**（P2-11）；`retainMissing` 复活 **成立**（P2-12）。
- Android 版本单调只查本地 tag **成立**（P2-14）。
- `scan-secrets -SelfTest` 未接入 gates/CI **成立**（P2-15）。
- **本轮代码逐项复核已删除的非 bug / 误报 / 已移除项**：
  - 原 `P2-21`（runtime `gateway_parity_tests.rs` 改写 `APPDATA`）：实查该文件仅 284 行且全仓 `app/runtime` 已无 `set_var`/`EnvGuard`，属误报，已删除（原 P1-4 确认为已完全修复）。
  - 原 `P2-16`（masking 会话键“只哈希 system+首条 user”）：实查 `masking.rs:106-115` 已明确“显式会话头优先”（`x-session-id` 等），原证据与源码相反，已删除。
  - 原 `P2-10`（Gemini 剥离 `n`）：`request.rs:117-131` 刻意剥离不支持的 `n` 字段并在 `http.rs:403` 同步清空 `expected_choices`，属兼容设计行为，已删除。
  - 原 `P2-6` / `P2-9`（旧壳 `inject_cmds` 与 `core/src/inject/cli.rs`）：`app/core/src/inject/` 已在当前工作区整体移除且旧 Tauri 壳不再为主发布线，已删除。
  - 原 `P3-9` / `P3-12` / `P3-13`（已修补测项）、`P3-25`（正常自动重连观察）、`P3-30`（未复现的窗口几何推测）：均不构成 bug，已删除。

### 8.5 必须补测（H 优先级）

1. Android 用一次性测试同步组完成有效加入 → Dashboard/Remote/Settings 全链路。
2. Android widget 从 launcher 添加 → 配置 → 保存 → 渲染 → 刷新。
3. PC 同步到手机/网关/密钥箱/刷新与启动/关于与诊断的完整操作。
4. PC 同步端到端 + 关闭远程链接后 Android 是否消失（验证 `retainMissing` 复活）。
5. PC 网关真实监听/LAN/SSE/工具调用；更新下载/验签/安装/覆盖升级/卸载。
6. Android 更新下载/安装、通知、WorkManager、Keystore 失效、进程死亡恢复、横屏主界面。
7. 混合 DPI/多显示器窗口几何；`WidgetConfigActivity` 导出权限加固。

---

## 9. 整改路线图

### 阶段 0：发版前必清（关键 P2）

1. **远程链接隐私**：预览/日志/剪贴板/浏览器历史不暴露完整 sid/email；同步码默认遮罩；开关/同步码提示与 contract 同步。
2. **远程链接撤销**：关闭/退组/轮换可靠清空；手机按顶层标记清缓存；旧 gist 历史无法擦除需明示。
3. **账号/余额**：Trae/WorkBuddy 全部过期改 0；latest_snapshot/checkin/WorkBuddy 按账号 scope。
4. **发布链**：Android 版本单调/指针/Latest；桌面 Publish 重验签；CI 补 Android + secret self-test + docs-only 扫描。

### 阶段 1：短期加固（其余 P2）

- Android remoteLinks 逐条校验/保留失败来源；Keystore 恢复页；widget 广播/通知/时间戳。
- Anthropic 并行工具调用交错、MiniMax 回写告警/账本完整性。
- 桌面配置写序、gateway busy、签到/Codex/Plan 回执 gen、单实例。
- 安装器 WebView2 Runtime、File 重试、卸载/降级；旧网页会话迁移说明。

### 阶段 2：中期治理（P3/架构）

- 远程链接探测移出 store 锁/限幅；URL 白名单收紧；共享 fixture/未知 kind 兼容。
- 无界响应体统一 `read_body_capped`；core eprintln 改 diag/UI；`Store::series(0)` 防护。
- Android 载荷字段净化/溢出/新鲜度/通知标记；CI/门禁补齐；文档与契约更新。
- 真机补测：D11 覆盖升级、Android 真实同步组/远程页/小组件/通知/在线更新、多 DPI/多屏、托盘/热键/自启、网关启停/测连通。

---

## 附录 A：命令与证据索引

- 门禁日志：`%TEMP%\gt-gates-v041-2026-12-06.log`（本机临时文件，未入库）。
- Android 单测结果：`android/app/build/test-results/testDebugUnitTest/*.xml`（49 tests）。
- Android 截图：`build/qa/v041-android-*.png`（未跟踪；无账号/余额/同步码）。
- PC 截图：`%TEMP%\gt-pc-*.png`（未跟踪；含真实余额的截图不入库；含同步码的截图已删除）。
- 关键源码：`app/core/src/remote_links.rs`、`app/runtime/src/sync_flow/remote_links.rs`、`app/core/src/sync/{model,merge,builder}.rs`、`app/desktop/src/{app.rs,win32.rs,window_form.rs,handlers/update_overlay.rs}`、`app/core/src/{inject/cli.rs,minimax.rs,providers/mod.rs,store/snapshots.rs}`、`build/{native-installer.nsi,release-android.ps1,scan-secrets.ps1}`、`android/.../{RemoteScreen.kt,Merge.kt,SyncStore.kt,WidgetProviders.kt}`。

## 附录 B：未跑/受限制项（不写“通过”）

- PC：更新检查/安装、网关启停/测连通/账本、同步发布/远程链接开关/轮换/退组、密钥箱 CRUD、刷新与启动、关于与诊断、托盘菜单/热键/自启、真正退出、单列/双列/紧凑条（当前 compact 关闭；单/双列未用底栏切换）。
- Android：真实同步组加入、Dashboard、远程页、设置、通知、小组件实例渲染/配置、在线更新下载安装、Keystore 失效、真实 Gist 限流/多来源。
- 真机/环境：NSIS 实际覆盖安装 v0.3.89→v0.4.1、minisign 实际签名、GitHub Release/`android-stable` 指针、多显示器/100%/150% DPI、长时间内存/CPU、真实上游流式/工具调用。
- Clippy：GNU 工具链未安装 clippy 组件，未跑。
- **并发工作区变更**：23:46 起出现未提交重构（core inject 目录/yamledge、runtime gateway_inject 删除；core/runtime/desktop 新增 vault_models*；core/runtime/desktop 多个 lib/models/store/vault/handler/UI 修改），当前工作区无法按 `35a5c76` 编译/测试；本报告不覆盖该重构，也未对其做任何修改。

---

*报告完。*
