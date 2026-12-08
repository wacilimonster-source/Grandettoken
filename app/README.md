# Grandettoken 开发者说明

> 产品早期叫 **TokenScope**,2026-09 下旬改名 Grandettoken。凭据服务名(`TokenScope`)
> 与 bundle identifier(`com.wacil.tokenscope`)仍沿用旧名 —— 改了会让已装用户收不到更新、
> 凭据条目全丢。**新代码一律写 Grandettoken,旧名只在这两处出现。**

常驻 Windows 桌面的多平台 AI Token 余额与用量监控小组件。支持三级折叠:完全展开 → 胶囊 → 吸附屏幕边缘;紧凑条(380×46)是可选形态,默认关,在设置 → 显示里启用。

安装 / 使用 / 下载入口看[根 README](../README.md),产品设计看 [DESIGN.md](../DESIGN.md),
进展与踩坑看 [PROGRESS.md](../PROGRESS.md),本文只讲代码内部的事。

面板底部提供单列、双列、缩略三种布局。缩略复用单列窗口尺寸，以两列小卡展示渠道，
配置值为 `panelLayout: thumbnail`。布局选择、状态摘要和可用高度适配位于
`src/panel-layout.js`，样式位于 `src/panel-layout.css`，详情和余额继续使用现有渲染。
详细规格与浏览器验证步骤见 [缩略详细设计](../docs/design/design-thumbnail-mode-2026-11-15.md)。

## 当前渠道

Google Cloud 赠金渠道另由 `core/src/google_cloud.rs`、`src-tauri/src/google_cloud_web.rs`、
`src-tauri/src/google_cloud_capture.js` 与 `src/google-cloud.js` 接入。用户主动连接后读取独立网页窗口的
赠金表，按结算账号保存每笔赠金余额及自动提取的结束日期，并在状态轨绑定最早到期批次金额展示。测试入口为 `node build/verify-google-cloud.js`，
需通过 `npm install jsdom --no-save` 安装开发依赖；真实 Google 登录与页面读取需另做在线验证。

首页临期筛选由 `src/expiry-ui.js` 统一判断：今天起七个本地自然日内的逐笔积分计入金额，
Qoder 账户额度到期单独进入筛选而不折算积分；旧逐笔快照不算作当前已确认金额。
`node build/verify-expiry.js` 覆盖时间边界及反向哨兵，界面交互由 jsdom 冒烟覆盖。

| 渠道 | 接口 | 类型 | 说明 |
|---|---|---|---|
| 4SAPI | `GET https://4sapi.com/api/usage/token` | 金额型 | 积分制,500000 积分 = ¥1 |
| OpenCode Go | `GET https://opencode.ai/zen/go/v1/usage` | 配额型 | **未公开接口**,只返回百分比 |
| DeepSeek | `GET https://api.deepseek.com/user/balance` | 金额型 | 充值型,无月限额 |
| Hapi | `GET https://ai.yuchuantest.com/v1/usage` | 金额型 | 积分制,20 积分 = ¥1 |
| Gemini · Google Cloud | Google Cloud 控制台赠金表格 | 金额型 | 独立网页登录，按结算账号自动读取逐笔余额与结束日期，首页按最早到期批次展示 |
| Trae | `POST https://api.trae.cn/.../user_current_entitlement_list` | 积分型 | 读本机登录态;两端点互为备份 |
| WorkBuddy | `POST https://www.codebuddy.cn/v2/billing/meter/get-user-resource` | 积分型 | 读桌面端凭据,accessToken 到期自动 refresh |
| Codex | `GET https://chatgpt.com/backend-api/wham/usage` + `rate-limit-reset-credits` | 配额型 | 读本机 Codex 登录态;按服务端时长显示窗口、准确重置时间、重置卡数量与到期日 |
| Qoder | `GET https://openapi.qoder.sh/api/v2/quota/usage` | 积分型 | 国际版;读桌面端 `auth.v1.dat`(Electron safeStorage) |
| Qoder 国内版 | `GET https://openapi.qoder.com.cn/api/v2/quota/usage` | 积分型 | 国内版;**与上一行是两套账号**,不互通 |
| MiniMax | `POST https://agent.minimax.cn/matrix/api/v1/commerce/get_membership_info` + `GET …/credit/details` | 积分型 | 读 MiniMax Code 桌面端凭据(`~/.minimax` 明文 OAuth,区域 cn/io/com 跟凭据目录走);**账户端点要官方客户端签名**(x-signature/yy,见 `core/src/minimax.rs`);逐笔账本 + 每日签到 |
| 豆包工作 | `POST https://www.doubao.com/alice/commerce/sale/subscription/quota/summary/` | 积分型 | doubao.com **网页会话**(挂件内登录窗捕获,不落盘;手动粘贴 Cookie 兜底);官方客户端启动时自调的**订阅额度汇总**(`window_type 4` 套餐 / `3` 活动赠送 / `1·2` 旧版短窗),旧任务面板响应仍兼容解析(自动签到已于 v0.3.47 移除,见 `docs/report/doubao-checkin-710010702-2026-11-14.md`);登录窗与取数用同一份桌面版 UA,网页 Cookie 配另一套身份是 710022004 风控的典型触发;收到 710022004 停止自动重试 30 分钟,由用户在官方客户端完成验证(`core/src/doubao.rs`) |
| Antigravity | 本机官方 `agy` 的 `statusLine` 回调 (`core/src/antigravity_console.rs` / `antigravity_accounts.rs`) | 配额型 | 当前登录账号逐次采集，账号独立成卡与保留快照；隐藏账号卡冻结记录并保留会话识别，隐藏整个分组停止 CLI；共享单飞、成功/失败 ≥120s 冷却、35s 超时与 Job Object 进程树清理；statusLine 失败时用官方 headless `agy -p "/usage"`（只读、`num_turns=0` 才采用）兜底判登录态，结果不写账号账本；重置时间优先 `reset_time`、缺失时按 `reset_in_seconds` 换算；主窗锁定 `gemini-weekly`，Android 账号与窗口分别选卡 |

> Qoder 两版是**两个独立渠道**,不是"一个渠道两个域名":账号体系不互通
> (官方明确不支持跨区迁移),余额无法合并。判定**不要**看 `product.json` 的下载域名 ——
> 本机明明是 global,那个字段却写着 `*.qoder.com.cn`;要看"哪个数据目录读到了凭据"。

### 三类渠道的区别

**金额型**有 `remaining` / `used` / `total`,可以算钱、推"预计可用天数"、画进度条。
**配额型**(OpenCode Go / Codex)接口只给已消耗百分比和重置时间,无法折算金额,所以:

- 卡片主数值显示百分比而非金额
- 行内三格换成限流窗口(OpenCode Go 是 5 小时/本周/本月,Codex 是 5 小时/周)的剩余配额
- **不参与底部消耗合计** —— 百分比与金额不能相加

**积分型**(Trae / WorkBuddy / Qoder)有剩余量,但每一笔各有到期日,量最大的风险是"过期"而非"花完",
所以核心信息是逐笔到期列表(升序),"还剩多少"只是总数。
WorkBuddy / Trae / WorkBuddy AI 共用同一个积分到期组件:最近一笔到期卡 + 逐笔明细,
卡片状态轨常驻最近到期,不需要先触发告警。**Qoder 目前只有账户级 `expiresAt`**,
详情把「账户额度到期」与「逐笔积分到期」严格分开:账户卡可以显示精确时间或"长期有效",
逐笔仍如实写「当前未提供逐笔明细」,不能用账户有效期冒充每一笔积分的到期时间。
结构化字段是 `ChannelView.accountExpiry`(`state: dated | never | unknown` + `at`),
老快照只回退 `extra` 里的 `YYYY-MM-DD`,不补时间或倒计时。

### 充值型渠道的消耗是推算值

DeepSeek 和 Hapi 的接口只返回当前余额,不含累计消耗。今日/本周/本月消耗由本地
SQLite 快照的余额差值推算:

```
consumption(t0,t1) = Σ max(0, remaining[i-1] - remaining[i])
```

负差值(充值、配额重置)被 clamp 成 0。**代价是程序未运行的时段形成数据空洞,
数字会偏小**;窗口起点无基线时返回 `null` 而非 `0`,界面显示"—— / 数据不足",
绝不把缺失数据渲染成"没花钱"或"已耗尽"。

## 取数不消耗 token

这些接口都是账务/元数据接口,不是推理接口 —— 查询余额不产生任何 token 计费。
所以可以放心定时轮询,唯一约束是对方的限流礼貌性而非费用。

轮询策略(可在设置里调):

- 面板展开:1 分钟
- 折叠 / 托盘:5 分钟
- 连续失败 3 次后:退避到 15 分钟
- 带 5 秒抖动,避免多渠道同秒并发

设置中的「托盘省内存模式」默认关闭。开启后，主窗口隐藏满 5 分钟会释放 WebView2。托盘图标、轮询、签到、系统通知和本地网关继续运行。托盘或热键唤回时从内存快照恢复数据。登录窗口打开时，或可见渠道仍依赖 WorkBuddy、豆包、Qoder 的网页登录会话时，应用保留主窗口以继续读取会话。

## 密钥存储

界面明文输入,不做二次确认、不设主密码。落盘写入 **Windows 凭据管理器**
(服务名 `TokenScope`,账户名为渠道 id),由当前 Windows 账户的登录凭据保护。

密钥**永不**写入 JSON、SQLite、日志或导出文件,配置可以随便备份或分享。
出网请求只发往渠道自身域名,无遥测、无云同步。

## 界面(PC 视觉 V2)

- 主题：纯 Rust 原生桌面端（`app/desktop` + `app/runtime` + `app/webcapture` + `app/core`）固定深石墨主题。旧版 Tauri 前端（`app/src`、`app/src-tauri`）已于 2026-12-06 退役删除。
- 密钥箱与可用模型：统一在设置 → 密钥箱管理 API Key、端点与当前密钥可用模型（含 4SAPI 单价、OpenCode Go 按模型协议映射、Gemini AI Studio、Vertex Agent Platform 及自建 OpenAI 兼容端点，支持手动补充模型），提供模型名、接入地址、完整端点、不含密钥配置与三件套一键复制，不再写入外部客户端配置文件。
- 首页:标题栏下直接是三格摘要(未来 7 天临期积分 / 最先到期 / 每日签到),
  不再放页面头、筛选芯片、搜索或同步标记,减少高度占用;渠道卡单列 / 双列按
  `内容宽 / 字号倍率 >= 720` 切换,卡片底部状态轨常驻到期或重置信息。
- 渠道详情:单例底部弹层。点击任意卡片、或摘要里的「最先到期」打开同一个 dialog;
  Esc / 遮罩 / 关闭按钮逐层退出,焦点收拢在弹层并回到触发卡片。
- 面板改为两个固定尺寸:**单列 480×820**(一列,4 个渠道一屏可见)与
  **双列 860×820**(两列);设置 → 显示或底栏可切换,不再支持拖动缩放。

## 构建

```powershell
.\build\install-toolchain.ps1      # 一次性:装 Rust GNU 工具链 + MinGW(免管理员)
.\build\run-gates.ps1              # 跑全量门禁与四 crate 单测
.\build\build-native.ps1           # 出纯 Rust release 二进制 + WebView2Loader.dll
.\build\release-desktop.ps1 -Stage Preflight  # 发版前门禁检查
```
```

工具链装在用户目录,不需要管理员权限。Windows 上走系统 SChannel 做 TLS,
避免 rustls 的 ring/aws-lc 汇编依赖在 GNU 工具链下需要 nasm 的问题。

## 提交前门禁

完整清单与"为什么需要它"见仓库根 `AGENTS.md` 第 4 节。零依赖、可独立跑的静态门（均通过 `build/run-gates.ps1` 串行执行）：

```bash
node build/check-tracked-artifacts.js --self-test && node build/check-tracked-artifacts.js
node build/check-file-size.js --self-test && node build/check-file-size.js
node build/check-encoding.js --self-test && node build/check-encoding.js
node build/check-lock-unwrap.js --self-test && node build/check-lock-unwrap.js
```

以上四道静态门均带 `--self-test` 自检:它先证明自己**会变红**,再去判定代码。
这不是形式主义 —— 2026-11-12 出现过两次"门禁报错但代码是对的",照报错改会制造真 bug。

## 结构

```
app/
  core/                   纯逻辑层,不依赖 Tauri(可独立跑测试)
    src/
      lib.rs              核心模块入口
      providers.rs        9 个内置渠道定义 + 响应解析(万元组测试)
      store/              SQLite 快照、消耗推算、365 天归档、变动台账
      secrets.rs          Windows 凭据管理器封装(渠道密钥 + 密钥箱两个服务名)
      vault.rs            密钥箱的校验/去重/搜索/排序
      config.rs           设置项(含申请制额度、胶囊渠道、自定义排序、签到默认开)
      fetch.rs            取数、失败降级、峰谷、计划成本、视图组装
      appauth.rs          本机已登录应用的凭据(Trae tc 容器解密 / Codex OAuth / Qoder)
      qoder.rs            Qoder 桌面端凭据(DPAPI 解密钥 + AES-256-GCM safeStorage)
      workbuddy.rs        WorkBuddy 桌面端凭据信封(AES-256-GCM)+ refresh 续期
      weblogin.rs         WorkBuddy 网页会话(兜底路径)
      checkin.rs          每日签到的纯逻辑(周期日、退避、幂等、状态机)
      inject/             客户端写入契约(备份/校验/回滚/幂等)
      models.rs           模型页多来源(价目表、可用集合、单价换算、缓存)
      yamledge.rs         极小 YAML 子集解析与行范围编辑(DSH 的 cordis.patch.yml)
      peak.rs             DeepSeek 峰谷时段与法定节假日表
      fx.rs               公开汇率接口解析(OpenCode Go 按天摊费用)
      custom.rs           自定义渠道的字段与校验
  src/                    前端(纯静态,无打包器)
    index.html
    styles.css
    app-core.js … app-boot.js  主应用按加载序拆分的 14 个普通脚本(由 build/check-app-split.js 守护)
    vault-view.js / vault-view.css  密钥箱紧凑列表、详情与明文显示状态
    logos/                渠道官方图标(来源与版权见该目录 README)
  src-tauri/
    src/
      lib.rs              命令注册、托盘、轮询调度、开机自启、置顶
      main.rs             入口
    capabilities/         Tauri 2 ACL:窗口尺寸/位置/置顶等权限
    build.rs              链接静态 WebView2 加载器 + 断言两处版本号一致
    tauri.conf.json
    icons/
build/
  install-toolchain.ps1   免管理员工具链安装
  build.ps1               构建入口(check/test/dev/build/bundle,含单 exe 静态加载器准备)
  run-gates.ps1           发版前串行全量门禁(静态门 + jsdom + Rust + 凭据扫描)
  release-common.ps1      NW 共享发版库(`../_release/`)接入辅助函数
  release-desktop.ps1     桌面本机发版入口(Preflight / Build / Publish / Accept / Prune)
  release-android.ps1     Android 本机发版入口(Build / Publish / Release / Accept / Prune)
  make-webview2-static.ps1 把 MSVC 静态加载器 + CRT 垫片重打成 GNU 归档
  make-latest-json.js     生成更新清单(校验版本/tag/.sig/安装包四件事)
  gen-icons.js            图标生成(手写 PNG/ICO,无依赖)
  shot-panel.js           给 README 截三形态图(仿真数据注入 + 还原现场)
  verify-form.js          三形态 / 固定尺寸 / 圆角透明的 CDP 断言
  verify-ui-0923.js       2026-09-23 UI 轮的运行时断言
  win-style.ps1           读运行中窗口的 Win32 样式位
  launch-debug.ps1        带调试端口启动,stdout/stderr 落盘
  cdp-probe.js            读运行中实例的 DOM 状态
  probe-frontend.js       假 DOM 里跑 app.js,看 body 最终 class
  scan-secrets.ps1        推送前扫凭据(文件名 + 内容 + minisign 三条)
  verify-push.js          验证推送结果,并确认 token 没落到本地文件
  stop-app.ps1            停掉运行中的实例
  webview2-static/        垫片源码(msvc-shim.c / msvc-alias.S)
tool/
  release.json            渠道声明、NW 共享工具链选择与本地/远端保留数量
.github/workflows/
  ci.yml                  push/PR:core cargo test + 两个 crate 的 check + 静态与 jsdom 门禁
  text-encoding.yml       纯文档改动亦覆盖的 UTF-8 / U+FFFD 与产物门禁
```

## 加新渠道

1. 在 `app/core/src/providers.rs` 写一个 `extract_xxx(&Value) -> FetchResult`
2. 加一条 `ProviderDef` 到 `PROVIDERS` 数组
3. 加一个 `#[test]` 覆盖正常返回和错误分支

前端会按 `kind` 自动选择渲染方式,无需改动。

## 模型页(多来源)+ 一键配置到客户端

### 三个来源

| 来源 | 列表接口 | 价格 | 列表公开 |
|---|---|---|---|
| 4SAPI | `/v1/models` + `/api/pricing` | 有 | 价目表公开 |
| Hapi | `/v1/models` | 无(站点不提供) | 否(要密钥) |
| OpenCode Go | `/inference/go/v1/models` | 无(订阅制) | 是 |

来源定义在 `core/src/models.rs` 的 `SOURCES`。加一个来源 = 加一条 `SourceDef`
(列表路径 / 是否有价目表 / 写进客户端的 base_url / 判定用的域名),前端芯片是后端返回的,不用改。

端点按官网协议区分:4SAPI 的模型配置仍使用 `https://4sapi.com/v1`,
OpenAI Chat Completions 请求落到 `/chat/completions`；OpenCode Go 的公开模型表只返回模型 ID,
协议按[官方端点表](https://dev.opencode.ai/v2/docs/console/go/)匹配,分别使用
`/openai/v1/chat/completions`、`/openai/v1/responses`、`/anthropic/v1/messages` 或
`/google/v1beta/models/<model>:generateContent`。官网文档未标注协议的新模型会暂停自动接入,
并显示“协议待确认”,不猜通用 Chat API。

**「已配置」按来源判定**:客户端条目里的 `url` 命中哪个来源的域名就属于哪个来源 ——
同一个模型名可能在多个来源里都有,只看 id 会串台。



「模型」页签列出 4SAPI 的可用模型,并把选中的模型写进本机的 Trae / WorkBuddy / WorkBuddy AI / ZCode。

两个**元数据接口**(不产生 token 计费):`GET /api/pricing` 是公开价目表(160 个模型,含说明、
标签、厂商、倍率、支持分组),`GET /v1/models` 带密钥返回**这把 key 真能调**的集合。写进客户端的
接入地址优先用"实测接受过这把密钥"的域名。

单价口径与站点自己的前端逐行一致(见 `DESIGN.md` 12.2):

```text
输入单价(元/百万 token) = 2 × model_ratio × 分组倍率
输出单价                = 输入单价 × completion_ratio
```

### 写入四条共同前提(缺一不写)

1. **目标进程不在运行** —— 它们的配置是内存态落盘,边跑边写会被覆盖(Trae 的 SQLite 还可能写坏);
2. **先备份** —— `<配置目录>/backup-inject/<时间戳>/`,含 `-wal/-shm`,保留最近 5 份;
3. **只增改自己写的那条** —— 不碰账号、登录态、内置模型、别人的 provider;
4. **写完读回校验** —— 不过就自动回滚到备份并如实报错。

**取消写入**(写入的逆操作)走同一套规矩:`inject::remove()` 只把这一条删掉 ——
其余条目与用户的手改都不动(这与「回滚这次写入」把整个文件盖回备份是两件事,两个都保留)。
Trae 是每个 agent 组各一条;客户端的选中项若正指向这条模型会一并清掉并在预告里说明;
ZCode 删到最后一个模型时连 provider 与它的 providerRule 一起收走。

客户端契约在 `core/src/inject/`,每个客户端一张表:WorkBuddy 是明文 JSON 数组(带 BOM、2 空格),
ZCode 是两份 JSON(`schemaVersion` 不是 1 就放弃),Trae 是 SQLite 的 `ItemTable`(按后缀找键名,
键前缀是区域/租户号,会随版本变)。

### 第五个写入目标:DeepSeek Harness(两份 YAML)

落点是 `~/.dsh/profiles/<profile>/cordis.patch.yml` 里 `llm-pi-ai` 条目的 `config.providers.<route>`
与 `~/.dsh/.credentials.yaml` 的 `refs.<ROUTE>_API_KEY`(一次备份、一起校验)。

- **route 键与显示名**:`4sapi` → `foursapi`、`hapi` → `hapi`、`opencode-go` → 同名;
  模型显示名按来源分前缀 `4S-` / `HP-` / `OG `(如 `OG DeepSeek V4.1 Flash`)。
- **目录内外按模型分派**:pi-ai 已安装目录里有的模型留在目录 route(不写 `api`/`baseURL`,能力照目录抄);
  目录里没有的 OpenCode Go 模型按官网协议写入自建 route:Chat Completions 用
  `<route>-custom`,Responses 用 `<route>-custom-responses`,Anthropic Messages 用
  `<route>-custom-anthropic`,并写入匹配的 `api` 与端点。当前 DSH 自建 route 不支持 Google
  Generative API,协议未知时也会拦截,避免写出无法调用的配置。OpenCode Go 官网目前还将 DSH
  列为会话标识支持不完整的客户端;写入预览会提示部分请求可能缺少 `x-opencode-session`。
- **引用名必须合法**:DSH 的凭据引用名要匹配 `^[A-Za-z_][A-Za-z0-9_]*$`,否则整份凭据文件
  连同 pi-ai 全部 route 一起失效 —— 所以 route 键不能以数字开头。
- 它是唯一**允许在运行中写入**的客户端;`agent-default-model` 只读不写。

### 加一个新客户端

1. `core/src/inject/` 的 `Client` 枚举加一项(短标签 / 名字 / id / 进程名);
2. `sites()` 里加落点检测(配置目录存在才返回);
3. 写一个 `write_xxx_site(&Site, &ModelSpec, ...) -> Result<SiteOutcome, String>`,
   落盘走 `commit()`(备份 → 写 → 读回校验 → 失败回滚),不要自己拼;
4. `preview()` / `state()` 各加一个分支(预告要说清"改哪个文件的哪一条");
5. 前端的 `CLIENT_NAME` 加一行,模型行上的按钮是**按 `CLIENTS` 状态动态渲染**的,不用改。

**规矩**:认不出来的结构就放弃(不写、不改、不猜);密钥只从凭据管理器现读现写,
不落盘、不进日志、不进备份。

## 每日签到(Trae / WorkBuddy / Qoder / MiniMax)

五个渠道的活动状态每小时检查一次，监测与自动领取分开控制。沿用每渠道原有的监测开关；
关闭监测后不再发状态查询或领取请求。监测开启、自动领取关闭时仍会读状态，并在可领取时提供手动入口。
豆包工作的自动签到已于 v0.3.47 移除(服务端拒绝直连领取,见 `docs/report/doubao-checkin-710010702-2026-11-14.md`),渠道保留额度取数。

- **纯逻辑**在 `core/src/checkin.rs`(Trae / WorkBuddy / Qoder)与 `core/src/minimax.rs`(MiniMax):
  签到周期日、抖动的触发时刻、退避序列、幂等(先查后领、领后回查)、
  以及把平台的响应解读成状态机的 `parse_trae` / `parse_workbuddy` / `parse_qoder` / `parse_minimax`
  (MiniMax 的解析在 core/src/minimax.rs)。
- **跨日时刻逐渠道配**(`CheckinDef::day_roll_hour`):Trae / WorkBuddy 是自然日 00:00(抖动落在 00:23–00:43),
  **Qoder 是 10:00**(抖动 10:00–10:20)—— 官方活动描述原文「每日 10:00（UTC+8）刷新」,实测
  `startAt`/`endAt` 正好是 10:00:00 → 次日 09:59:00。幂等键用 `cycle_day()` 算的**周期日**,
  不是自然日:否则 09:59 与 10:01 会混成一天,当天那一期永远领不到。
- **HTTP 方法逐渠道声明**(`CheckinDef::status_method` / `claim_method`):Trae / WorkBuddy 全是 POST;
  **Qoder 查状态是 GET**(POST 会 404);MiniMax 与官方卡片一致(状态 GET / 领取 POST)。
- **MiniMax 的「今天」由请求里的 `timezone_id`(系统 IANA 名)决定**:带 `timezone_offset`
  会被拒(`invalid timezone_id`,dsh-connect 实证),所以它的查询串与账务端点不同构(无 offset)。
  7 天一轮(第 4、7 天 1000 分),签到积分 30 天到期;账户端点一律要官方客户端签名
  (算法与 Golden 向量见 `core/src/minimax.rs`)。**真机实证(2026-11-13)**:签名被生产 API
  接受,签到状态返回与官方客户端一致。
- **判因只看 `code` / HTTP / 字段结构 / 请求域名,不看 message 文案**:Trae `9095` 表示本设备今日名额已用；
  WorkBuddy `10001` 按实际请求域名解释(国区已签、国际版活动未开启)，未知区域不猜状态。
- **Qoder 的 `actionType` 真机拼写是 `CLAIM_BENEFIT`(带 E)**:写成少一个 E 的 `CLAIM_BEFIT`
  会让"今天可领"被静默判成"本期无打卡活动",用户当天丢 100 分(真机用例抓到过,已留回归用例)。
- **统一活动状态**保留活动 ID / 周期 / 区域 / 账号或设备范围；活动列表区分可领取、客户端参与、已领取、设备名额已用、无活动与暂时无法确认。
  新活动与待处理状态按稳定键去重，不按每次轮询重复提醒。Qoder 多活动保留快照并分别展示。
- **结果回查**是领取成功的唯一证据。领取后状态暂时不可确认时保存为 `confirming` 并退避回查；
  不提前报成功，也不因未知响应继续写入。明确未领取时回到可重试状态。
- **请求强制直连**(`direct_client`,`no_proxy`):平台按出口 IP 限流,代理 IP 更容易被拒。
- **凭据**:
  - Trae:本机登录态(令牌 + `iCubeAuthInfo://icube-dc:` 键名里的设备号);
  - WorkBuddy:**桌面端凭据优先,网页会话兜底**(与取数同口径 —— 见下方"凭据来源必须与取数一致");
  - Qoder:本机桌面端 `auth.v1.dat`(Electron safeStorage:DPAPI 解密钥 + AES-256-GCM,见 `core/src/qoder.rs`);
  - MiniMax:本机 `~/.minimax` 明文 OAuth 文件(**与取数同一条链** `minimax::blocking_credential`,
    含临近过期托管续期,可在设置关成只读,见根 README 披露节)。
  都不落盘、不进日志。
- **流水**在 SQLite 的 `checkin_log`:渠道 / 周期日 / 结果码 / 数额 / 次数 / 说明。
  **拿不到凭据也会留一条**(结果码 `no_cred:…`)—— 否则"今天一次都没试"在流水里是空白,
  与"还没到点"无法区分(2026-10-20 排查 WorkBuddy 时踩到)。

### 凭据来源必须与取数一致

WorkBuddy 的取数与签到**必须用同一套凭据候选顺序**(桌面端凭据优先、网页会话兜底)。
2026-10-20 之前签到只读网页 Cookie,而取数已改成桌面端优先 —— 结果是
**余额天天出数、打卡连续三天报 `auth`**(网页会话失效了,而桌面端凭据明明可用)。
签到侧的修复在 `src-tauri` 的 `checkin_credential()`,两边共用同一份
`workbuddy::desktop_tokens()`。**注意别把 `desktop:` 前缀带进请求头**(那是取数层的标记,
带进去会变成 `Bearer desktop:xxx`,必然 401)。

## 排查日志

用户报"某渠道取不到数"时,唯一能把现场带回来的东西。

- **落在哪**:`%APPDATA%\com.wacil.tokenscope\diag.log`(与 SQLite 同一个文件夹)。
  设置 → 关于 → 「排查日志」里有路径、大小,以及「复制最近日志 / 打开目录 / 清空」。
- **记什么**:取数链路的每一步 —— 启动环境(盘符、数据目录、相关环境变量)→ 找桌面端 exe
  (命中哪个目录 / 整条候选链)→ 扫到的凭据文件 → 是否加密、keyId 是否匹配 → 解出的令牌
  (长度 + 指纹前 8 位)→ 续期结果 → 每个取数入口的 HTTP 状态与业务 code。
- **不记什么**:任何令牌、Cookie、`atRestSecretKey`、API Key。要区分时用
  「长度 + sha256 前 8 位」;写入前还有一道 `redact()` 兜底(连 `session=` 的值一起掩)。
- **不会写满磁盘**:单文件 1 MB,超过滚成 `diag.log.1`(只留一代),写失败静默并熔断一分钟。
- **重复的失败不会刷屏**:同一状态 5 分钟内只落一次,之后补一行"又重复了 N 次";
  状态一变(错误不同)立刻落新行。
- **关掉**:设环境变量 `TOKENSCOPE_NODIAG=1`(设置页会如实显示"已关闭")。
- 单元测试默认**不写**这个文件(`diaglog` 的测试闸门),只有显式 `set_dir` 的用例才落盘。

### WorkBuddy 装在 D 盘 / 自定义目录

`core/src/workbuddy.rs` 的 `find_app_exe()` 解析顺序:

1. `WORKBUDDY_APP_EXECUTABLE`(可给 exe 或目录,最高优先);
2. **注册表** —— `App Paths\WorkBuddy.exe`(HKCU/HKLM/32 位视图)与卸载项的
   `InstallLocation` / `DisplayIcon`。这是**唯一不靠猜**的来源:
   官方安装器无论装到哪个盘都会写在这儿(本机实测 5.8.3 的 `InstallLocation` 为空,
   只有 `DisplayIcon` 给出路径,所以两种都要读);
3. `LOCALAPPDATA` / `APPDATA` / `PROGRAMFILES` / `PROGRAMFILES(X86)` 下的默认位置;
4. **每个盘符**(A–Z 里真实存在的)× 常见目录名:`WorkBuddy`、`Programs\WorkBuddy`、
   `Program Files\WorkBuddy`、`Apps\WorkBuddy` 等。

数据目录(`workbuddy-desktop*.info`)同样兼容非默认位置:除了三个环境变量,
还认 `WORKBUDDY_AUTH_DIR`,并从找到的 exe 位置反推 `<exe 目录>\CodeBuddyExtension\...`
与 `<盘根>\CodeBuddyExtension\...`。

> 装到别的盘、找不到 exe 时,以前只会说"没装桌面端"(明明装着)。现在失败原因分档
> (找不到 exe / 问不出密钥 / keyId 不匹配 / 凭据过期 / 401),并且**整条探测链进日志**。

## 已知限制

- OpenCode Go 的接口未公开,无稳定性保证,响应结构变化时该渠道会显示取数失败。
  渠道定义里标了 `unstable: true`,便于界面上区分。
- OpenCode Zen 的按量付费 credits 余额没有公开接口,只能在网页控制台查看。
- 开机自启已接通系统 API(winreg 写 HKCU Run 键,启动时按当前 exe 路径重写);
  贴边吸附也已落地(拖到屏幕左/右边缘松手即吸附,鼠标移入展开、移出 1 秒收回)。
- 单 exe 交付:exe 静态链接 WebView2 加载器,不再需要旁边的 `WebView2Loader.dll`
  (见 `app/src-tauri/build.rs` 与 `build/make-webview2-static.ps1`)。
