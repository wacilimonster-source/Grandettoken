<div align="center">

# Grandettoken

**常驻 Windows 桌面的多平台 AI Token 余额与用量监控小组件**

看一眼托盘,就知道哪个 API Key 快没钱了。

</div>

![面板形态](docs/assets/panel.png)

纯 Rust 原生 Windows 桌面挂件（Iced + wgpu GPU 渲染，tiny-skia 兜底，零常驻 WebView2），支持单列 / 双列 / 缩略三种面板布局，并可一键收起为胶囊或贴边竖条；另提供**可选的紧凑条**（380×46 横条，默认关，在设置 → 显示开启后可用 `Ctrl+2` 切换）。标题栏固定四枚入口（刷新 / 置顶 / 隐藏 / 胶囊），托盘右键菜单支持一键刷新、形态切换与本地网关 / Gemini 本机代理直达启停。

| 紧凑条(可选) | 胶囊 |
|---|---|
| ![紧凑条](docs/assets/compact.png) | ![胶囊](docs/assets/pill.png) |

---

## 这是什么

同时用多个 AI 服务的开发者,余额散在四五个网页控制台里。单渠道的告警邮件容易被忽略,
为了看一眼余额去开四个网页更麻烦。Grandettoken 把这些余额搬到桌面上:

- **13 个内置渠道**，金额型 / 配额型 / 积分型三种口径分开渲染
- **多形态低打扰**：单列（480×820）/ 双列（860×820）/ 缩略双列三种面板布局，随时收起为胶囊或贴边竖条，按需启用紧凑条
- **标题栏固定四枚入口** —— 刷新 / 置顶 / 隐藏 / 胶囊；退出保留在底栏与托盘，设置页按「核心监控 / 本机扩展 / 偏好与系统」三段分组索引并带实时服务状态点
- **跌破红线发系统通知**,只在跌破的那一刻响一次、一天最多一次
- **取数失败绝不渲染成"余额归零"** —— 沿用上次成功快照 + 标注时间 + 真实错误原因
- **密钥只进 Windows 凭据管理器**,不进配置文件、数据库、日志或导出文件
- **Android 配套应用（可选）**：统一深石墨视觉、端到端加密 GitHub Gist 同步、4×1 / 4×2 桌面小组件、多 PC 远程访问链接按设备分组查看与直达打开
- 无遥测；可选同步到手机（默认关闭，只写你自己的 GitHub secret gist，端到端加密）；除渠道接口、用户配置的端点和 GitHub 外，汇率换算会请求 open.er-api.com 或 api.frankfurter.dev，AI 优惠列表来自 www.aipromonow.com

WorkBuddy 桌面凭据取数会以 `ELECTRON_RUN_AS_NODE=1` 启动本机已安装的客户端，读取其内部存储以解开登录凭据。超时时用系统 `taskkill /T /F` 终止本次启动的子进程树。Qoder 桌面凭据由当前 Windows 账户通过 DPAPI 解开 Electron safeStorage 密钥后读取。在渠道设置中隐藏对应渠道可停止该渠道的自动取数与签到。

顺带两件事:**密钥箱与可用模型**（设置第 2 位）统一管理 API Key、端点与当前密钥实测可用模型，提供模型名、完整端点、不含密钥配置与接入三件套一键复制（**不自动改写外部客户端/Agent 配置文件**）；
**每日签到**能替你去领 Trae / WorkBuddy / Qoder / MiniMax 的积分(**默认开**,可在设置里逐渠道关掉)。

## 下载

去 [Releases](https://github.com/wacilimonster-source/Grandettoken/releases/latest) 下
**NSIS 安装包**(per-user,装到 `%LOCALAPPDATA%\Grandettoken`,**不需要管理员权限**)。

装了之后点「检查更新」就能收到新版 —— 更新走
`releases/latest/download/latest.json`,该地址永远指向最新可用版。
数据与密钥都在安装目录之外,**覆盖安装、升级、重装都不丢**。
Qoder 的逐笔到期明细另用挂件内的网页会话；升级不会主动清除此会话，但平台会话可能失效，
此时需在对应区域的渠道卡重新登录。桌面端余额凭据与网页会话彼此独立。

```
installer   Grandettoken_<版本>_x64-setup.exe
签名       Grandettoken_<版本>_x64-setup.exe.sig
更新清单   latest.json
```

三个文件都要从 Release 里下到,少一个自动更新链路就断。

## 支持哪些渠道

| 渠道 | 类型 | 说明 |
|---|---|---|
| **4SAPI** | 金额型 · 申请制 | 积分制,500000 积分 = ¥1;分母是**单次额度**(默认 ¥200),不是累计发放 |
| **OpenCode Go** | 配额型 | $10/期包月,**未公开接口**只回百分比,不折算金额也不参与合计 |
| **DeepSeek** | 金额型 · 充值型 | 充值型,无月限额,不画进度条 |
| **Hapi** | 金额型 · 充值型 | 积分制,20 积分 = ¥1 |
| **Gemini · Google Cloud** | 金额型 · 赠金 | 主动登录 Google Cloud 后读取结算账号剩余赠金，并从网页表格自动提取每笔赠金的结束日期 |
| **Trae** | 积分型 | 每笔积分各有到期日,重点显示"哪一笔什么时候过期" |
| **WorkBuddy** | 积分型 | 读桌面端凭据(含 refresh 续期),没装桌面端时回落到网页会话 |
| **Codex** | 配额型 | 收起同显周与 5 小时额度（周优先）,展开查看准确重置时间、重置卡数量与逐卡到期日 |
| **Qoder** | 积分型 | 国际版;读桌面端凭据,每日 10:00(UTC+8)刷新 |
| **Qoder 国内版** | 积分型 | 与上一行是**两套账号**,不互通;国内站 `qoder.cn` |
| **MiniMax** | 积分型 | 读 MiniMax Code 桌面端凭据(`~/.minimax`,明文文件);逐笔到期积分 + 每日签到;免费积分每天发、30 天到期 |
| **豆包工作** | 积分型 | doubao.com 网页会话(挂件内登录窗捕获,不落盘;也可手动粘贴 Cookie 自救);体验额度读数(自动签到已于 v0.3.47 移除:服务端拒绝直连领取,连官方客户端都报错,复盘见 `docs/report/doubao-checkin-710010702-2026-11-14.md`) |
| **Antigravity** | 配额型 | 官方 `agy` 状态栏回调识别当前账号与配额；账号分别成卡，历史账号保留最后记录；主数字锁定 Gemini 周池，可展开其他分组；先在官方客户端完成登录 |

还有**自定义渠道**:填一个地址、字段路径和换算倍数,就能接任何没内置支持的中转站
余额接口(测试通过才让保存)。

### 两条口径要记住

| **百分比和金额不能相加。** 配额型渠道(OpenCode Go / Codex / Antigravity)只给已消耗/剩余百分比,
所以不画进度条、不参与底部消耗合计,行内换成三个限流窗口的剩余量。

**充值型渠道的消耗是推算值。** DeepSeek / Hapi 的接口只返回当前余额,不含累计消耗;
今日 / 本周 / 本月消耗由本地 SQLite 快照的余额差值算出:

```
consumption(t0,t1) = Σ max(0, remaining[i-1] - remaining[i])
```

负差值(充值、配额重置)按 0 算。**代价是程序未运行的时段会形成数据空洞,数字偏小** ——
详情面板会说明快照差值口径与统计起点，窗口起点没有基线时显示
"—— / 数据不足",**绝不把缺失数据渲染成"没花钱"或"已耗尽"**。

### 取数不消耗 token

首页倒计时、临期排序和已加载的摘要使用本地快照。详情显示该渠道上次成功取数的时间。余额读取通常不调用推理模型，登录会话仍可能失效，服务端也可能限流。

常规 Key 渠道按面板设置轮询。使用登录态或标为未公开接口的内置渠道，自动轮询至少间隔五分钟复用同账号成功快照；Antigravity 由官方 CLI 采集模块单独管理冷却。手动刷新可以提前更新余额，已触发的限流仍需等待。Codex 重置卡遇到 429 时单独暂停，期间继续更新主额度；旧卡片仅供查看。

| 场景 | 间隔（内置默认值） |
|---|---|
| 面板展开 | 1 分钟 |
| 折叠 / 托盘 | 5 分钟 |
| 连续失败 3 次后 | 退避到 15 分钟 |

带 5 秒抖动,避免多渠道同秒并发。

## 本地模型网关

设置 → 本地模型网关 → 添加上游渠道 → OpenAI 兼容。按上游选择 **Chat Completions** 或 **Responses**。
只提供 `/v1/responses` 的上游可以填写 Base URL（例如 `https://agentrouter.org/v1`），选择密钥箱条目，
并在高级选项中填写模型 ID（例如 `gpt-6.1-sol`）。Responses 渠道填写手动模型后使用这份清单，可直接保存。
点击「测连通」或「模型与联调」可实际验证请求，联调可能消耗上游额度。

Agent Platform 官方项目默认使用 **Vertex 原生**，已有官方渠道升级时自动采用该默认值。在「配置与模型」的「上游 API 协议」中可切换 **OpenAI 兼容**或 **Vertex 原生**，点击「保存渠道配置」后所选协议会跨重启保留。自定义中转地址使用 OpenAI 兼容。Vertex 原生从官方 `/endpoints/openapi` 地址定位项目，流式走 `streamGenerateContent`，非流式走 `generateContent`。SillyTavern 继续使用下方的本地地址和原模型 ID。
原生流式请求每次生成一个候选，图片使用 base64 data URL。函数工具续轮需要客户端在消息历史里保留 `extra_content.google.thought_signature`。后置的 system 或 developer 消息在原生对话中作为用户消息保留原来的插入位置。

客户端使用 OpenAI Chat Completions（`POST /v1/chat/completions`），Base URL 填
`http://127.0.0.1:18771/v1`，密钥使用界面复制的**网关密钥**，模型填完整 ID，例如 `ar/gpt-6.1-sol`。
支持模型发现的客户端可用 `GET /v1/models` 拉取已启用的模型，例如 `agent/google/gemini-4-hydrogen`。OpenAI SDK 和自定义源使用 Bearer，带 `anthropic-version` 的客户端读取 Anthropic 格式，网关也接受 PocketTavern Agent Platform 源发送的 `x-goog-api-key`。三种请求头使用同一个网关密钥。手机连接时，在网关开启局域网监听并填写电脑的局域网地址。
网关为 Responses 上游双向转换多轮消息、JSON、SSE 和函数工具调用。Responses 渠道支持单个候选输出，
会跳过没有直接对应字段的 `stop`、`top_k`、惩罚参数、`seed` 和 `logit_bias`，可在诊断中查看。
后续请求根据客户端提交的 Chat 消息历史重建上下文，Responses 特有的加密推理状态不在这份历史中。
停止网关可关闭监听，启用局域网时必须使用网关密钥。联调面板显示首字耗时、帧数、工具调用与 token 用量，
上游返回空流或零输出时给出诊断说明；请求进行中可随时取消。

每个模型 ID 对应一个上游。旧 `group/<id>` 已停用，使用过这类 ID 的客户端需改填「模型与联调」中复制的具体模型 ID。升级后已有渠道配置和历史用量可继续使用。

本地模型网关新装**默认关闭**，按用户最后一次显式启停自动记忆（配置损坏时跳过自启）。界面收敛为 3 个页签：

- **渠道**：添加、内联编辑、刷新、下架上游，并支持对已发布模型右键测试连通性。
- **接入设置**：集中提供本机/局域网地址、网关访问密钥、网络监听开关（启用局域网时必须使用网关密钥）、Sticky Prompt 脱敏开关（默认关闭）与接入参数复制；Anthropic 客户端可使用本机根地址调用 `/v1/messages` 与 `/v1/messages/count_tokens`。**不自动改写外部客户端/Agent 配置文件**。
- **用量账本**：统计近 1、7 或 30 天的请求、缓存命中率、P50/P95 首字耗时、按 4SAPI 价目表估算的费用与入站 UA 归因（仅展示不作鉴权）。SQLite 保存最近 90 天的请求元数据，可手动清空。

Codex 的自定义 provider 使用入站 Responses API。现有通用模型目录和 Chat、Messages 入口供支持这些协议的客户端使用。

## 安全与隐私

### Google Cloud 赠金渠道

设置 → 渠道管理 → Gemini · Google Cloud → 连接 Google Cloud，主动登录并选择结算账号。
赠金页面需显示全部记录并清除过滤条件。渠道显示状态为可用的赠金余额，并从网页表格的「结束日期」列自动读取每笔自然日到期时间（缺列时照常更新余额并提示日期未提供）。金额沿用结算币种，余额是结算账号共享额度，首页按最早到期日汇总该批次金额展示，适用范围见每笔赠金说明。

连接后通过按需拉起的隔离 WebView2 窗口（`app/webcapture`）读取 `console.cloud.google.com` 的赠金表格，后台按周期更新并在完成后销毁抓取窗口。
Google 登录会话由本机 `google-cloud-profile` 浏览器配置保存；应用只提取结算账号、赠金标识、名称、
状态、金额、结束日期及适用范围，不把 Cookie 或令牌搬进 SQLite、日志或同步载荷。
表格结果通过本机拦截并取消的 `grandettoken.invalid` 导航桥交给应用。
隐藏渠道或点击「停止连接」即可停止后台读取。停止连接保留本机登录及历史赠金记录，重新连接可复用登录。
页面结构变化、登录失效或过滤条件导致读取不完整时保留旧余额并显示失败；到期后只更新提示状态，
金额由下一次 Google 页面刷新核对。

| 项 | 做法 |
|---|---|
| 密钥 | 界面明文输入,落盘写入 **Windows 凭据管理器**(服务名 `TokenScope`),由当前 Windows 账户的登录凭据保护 |
| 密钥**永不** | 写入 JSON、SQLite、日志或导出文件 —— 配置文件可以随便备份或分享 |
| 同步凭据 | GitHub OAuth token 存 Windows 凭据管理器;同步载荷端到端加密后才写入你自己的 secret gist |
| 网络 | 请求只发往渠道自身域名;可选同步只发往你自己的 GitHub。无遥测;应用本身无账号体系,同步使用你自己的 GitHub 授权 |
| 开机自启 | 默认关闭；在「设置 → 刷新与启动」显式开启后写入当前用户注册表 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\Grandettoken`（仅影响当前 Windows 账户，关闭即移除） |
| 数据库 | `%APPDATA%\com.wacil.tokenscope\tokenscope.db`(本地 SQLite,90 天明细 + 365 天归档) |
| 体检报告 | 逐渠道真打一次接口 + 本机四项检查,结果可复制的纯文本 —— 里面只有域名、状态与数值,**没有任何密钥** |
| MiniMax 凭据 | 读本机 MiniMax Code 客户端的**明文**登录文件(`~/.minimax/auth/prod/<区域>/mcode-public/auth.json`,与其它客户端登录态同一信任级别)。**令牌托管默认开**:MiniMax 的 access token 只有约 1 小时寿命,临近过期时挂件自动续期,并把轮换后的新令牌**原子回写**进同一份文件(保留 `generation` 字段,不会让客户端误判"在别处登录过")。如需只读模式（不刷新也不回写，令牌过期后渠道显示“需重新登录”），可通过环境变量 `MINIMAX_NOWRITEBACK=1` 硬关。令牌只进内存与该文件本身,不进日志(排查日志只记长度 + 指纹前 8 位) |
| Antigravity CLI | 启用渠道后，以 Windows 隐式 ConPTY 临时会话调用本机官方 `agy`，通过单次 `--settings` 配置官方 `statusLine` 回调，取得同一会话的账号身份与配额；过程保持空输入。回调用系统 PowerShell 在内存解析白名单，仅保存邮箱指纹、额度和采集时间。带 `AGY_CLI_DISABLE_AUTO_UPDATE=true`、`BROWSER=NUL` 与独立空临时目录，完成或超时后通过 Job Object 清理整棵子进程树。成功、失败和手动刷新共用至少 120 秒启动冷却。CLI 路径支持自动探测及手填。历史账号显示最后快照。隐藏账号卡冻结其记录并保留当前会话识别，隐藏整个 Antigravity 分组后停止 CLI 采集。第三方查询受 [Google 服务条款](https://antigravity.google/terms) 约束，账号风控风险仍存在 |
| Sticky Prompt 脱敏与网关台账 | Request 级 Prompt 脱敏**默认关闭**（`MaskingSettings.enabled = false`）；仅当用户在「网关 → 接入与安全」显式开启时，才在内存中按会话做占位符映射并在响应 JSON / 跨分片 SSE 流还原，映射表随 TTL 清理，**绝不写入数据库或排查日志**。本地 SQLite 表 `gateway_usage_log` 仅保存时间戳、渠道/模型名、状态码、耗时、Token 数（含缓存命中/思考 Token）、估算费用与按入站 User-Agent 归因的 agent 名（**仅展示、不作鉴权，UA 可伪造**），保留 90 天并支持一键清空 |

## 已知边界(不是 bug,是设计或上游限制)

- **OpenCode Go 的接口未公开**,无稳定性保证,响应结构一变该渠道就显示取数失败
  (渠道定义里标了 `unstable`,界面上可与稳定渠道区分)。
- **OpenCode Zen 的按量付费 credits 余额没有公开接口**,只能在网页控制台查看。
- **外部客户端/Agent 配置不自动改写**：自 v0.4.2 起已全量移除外部客户端配置写入功能，密钥箱与本地网关仅提供模型名、端点地址、不含密钥配置与三件套一键复制。历史版本遗留的 DPAPI 加密备份（如存在）绑定当前 Windows 账户，换账户或重装系统后无法解密。
- **MiniMax 的积分 / 签到接口非公开**(账务端点按官方客户端协议带签名访问),
  响应结构一变该渠道就显示取数失败。账号按凭据目录分区域(cn / io / com),
  哪个目录里有登录态就走哪套域名,同一台机器只认先找到的一个。
- **没有降级通道**。更新插件判断依据是"线上版本号 > 当前版本号",把 `latest.json`
  指回旧版本号不会让任何人降级。发坏了只能删 release 或转 prerelease 止损,
  然后发一个版本号更高的修复版。

## 从源码构建

```powershell
.\build\run-gates.ps1            # 跑全量门禁 + 四个 Rust crate (core/runtime/webcapture/desktop) 单测、检查与 clippy
.\build\build-native.ps1         # 编译纯 Rust 原生桌面端 release 二进制 (Iced + wgpu GPU 渲染，tiny-skia 兜底)
.\build\release-desktop.ps1 -Stage Build   # 打包并签名 NSIS 安装包
```

工具链装在用户目录,不需要管理员权限。Windows 上走系统 SChannel 做 TLS,
避免 rustls 的 ring/aws-lc 汇编依赖在 GNU 工具链下需要 nasm 的问题;
主界面采用纯 Rust 原生渲染（零常驻 WebView2），仅在网页登录时按需拉起隔离抓包进程。

CI 在每次 push 上跑零依赖静态门禁、四个 Rust crate 的 `cargo test` 与 `cargo check --all-targets`；
正式打包与签名发版在本机通过 `build/release-desktop.ps1` / `build/release-android.ps1` 完成(共用 `../_release/` 工具链),详见 `RELEASE.md`。

## 文档

| 文档 | 内容 |
|---|---|
| [DESIGN.md](DESIGN.md) | 产品设计:定位、渠道模型、形态系统、信息架构、已开发功能清单 |
| [PROGRESS.md](PROGRESS.md) | 开发进展与踩坑记录(新条目追加在文末;v0.3.50 之前的条目已原样归档到 `docs/report/progress-archive-2026-11-22.md`) |
| [app/README.md](app/README.md) | 开发者向:模块划分、加新渠道 / 新客户端的步骤、内部口径 |
| [RELEASE.md](RELEASE.md) | 发版流程、签名私钥、更新链路硬依赖、回滚预案 |
| [docs/design/](docs/design/) | 设计稿(交互可点的 HTML,含每项的裁决记录) |
| [docs/report/](docs/report/) | 体检报告(每轮体检抓到的缺陷、根因、修法与复测证据) |
| [docs/prototype/](docs/prototype/) | 视觉原型稿与三形态按钮对照 |
| [docs/research/](docs/research/) | 技术研究(Codex 渠道接入取证) |

文档里带日期的 HTML 是当时的设计稿 / 体检报告,**记录的是"那一刻的判断与证据"**,
后续实现可能已经变了 —— 已实现的口径以 `DESIGN.md` 为准。

## 技术栈

| 项 | 选择 | 理由 |
|---|---|---|
| 桌面 GUI | 纯 Rust 原生 (`app/desktop`, Iced 0.13 + wgpu / tiny-skia 兜底) | 零常驻 WebView2，GPU 渲染保障列表滚动流畅，无显卡环境自动回退软渲染 |
| 逻辑与运行层 | `tokenscope-core` + `tokenscope-runtime` + `tokenscope-webcapture` | 核心逻辑无 GUI 依赖、`cargo test` 秒级跑完；仅网页登录/赠金抓取时按需拉起隔离 WebView2 |
| 手机配套端 | Android 原生 (Kotlin + Jetpack Compose + AppWidget) | 零 BouncyCastle 依赖、R8 裁剪，与桌面端共享深石墨设计与 E2E 同步契约 |
| HTTP | reqwest + native-tls | 走系统 SChannel;rustls 的 ring/aws-lc 在 GNU 工具链下要 nasm |
| 数据库 | rusqlite (bundled) | 单文件 SQLite，存用量快照、365 天归档与网关台账 |
| 密钥 | Windows 凭据管理器 / Android Keystore | keyring + windows-native；Android 使用硬件 Keystore 保护 AES 密钥 |

## 许可证

[MIT](LICENSE) —— 保留版权声明,可自由使用 / 参考 / 分发。

> 产品早期叫 TokenScope,后改名 Grandettoken。仓库里的凭据服务名、bundle identifier
> (`com.wacil.tokenscope`)与部分文档标题仍沿用旧名 —— 那是为了不破坏已装用户的
> 更新链路与凭据条目,不是笔误。

### Gemini 本机代理（Windows）

从「设置与管理 → Gemini 本机代理」查看状态（也可通过系统托盘右键菜单快捷启停）。代理新装**默认关闭**，按用户最后一次显式启停自动记忆（配置损坏时跳过自启）。运行需要 Node.js 22.12+ 和 npm，首次启动会从 npm 安装固定版本 Desktop Commander 0.3.4，设备配对和工具调用经过 Desktop Commander 的远程服务；子进程树纳入 Windows kill-on-close Job 托管。授权后，连接器可访问当前 Windows 用户的文件和终端。

1. 在代理页（或托盘菜单）启动代理。浏览器打开验证页后，核对网页中的配对码与代理页一致，再确认验证。
2. 设备在线后点「打开 Gemini」并展开「首次连接 Gemini」。复制服务器地址，在 Gemini 网页版添加自定义连接器，使用配对时的 Desktop Commander 账号授权并保存。 [连接步骤](https://desktopcommander.app/help/getting-started/connect-to-gemini) · [Gemini 使用条件](https://support.google.com/gemini/answer/17209137?hl=en)
3. 在 Gemini 新对话输入 `@`，选择 Desktop Commander Remote MCP，再请它列出已连接的设备。

隐藏面板或回到托盘后代理继续运行。要结束本次运行，点「停止代理」（或托盘菜单停止）或退出程序；运行详情仅保留白名单状态行于内存中，配对码不写日志。
