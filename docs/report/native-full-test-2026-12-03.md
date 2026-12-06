# 原生版全量测试与修复记录（2026-12-03）

对象：`app/desktop` + `app/runtime` + `app/webcapture`（Iced 0.13 / tiny-skia，release 10.97 MB）。
环境：Windows 11，150% DPI，窗口 552×672 逻辑；数据为真实本机配置。


---

# 2026-12-04 差异清单逐条复核与修复

复核对象：`docs/plan/native-vs-legacy-gap-checklist-2026-12-03.md` 的 23 条（P0 9 / P1 11 / P2 3）。
原则：以原版 `app/src/**`、`app/src-tauri/**` 与实机行为为准，先证伪文档，再改代码。

## 逐条结论

| 条目 | 文档判断 | 实际核对 | 本轮处理 |
|---|---|---|---|
| P0-1 顶栏 Logo 每帧句柄 | 真 | `top_bar.rs` 每帧 `Handle::from_bytes` | 改 `OnceLock` 缓存 |
| P0-2 图标每帧 SVG 句柄 | 真（句柄）；SVG 小图标不可见 | 11px SVG 细线在 tiny-skia 下显示为空白 | 句柄按 `IconKind` 缓存；时钟/信息小图标改预渲染 PNG |
| P0-3 紧凑条宽度/16px 裁切 | 真 | `value_len` 加了两遍；level 0 全名被 16px 裁 | 修正公式；level 0 用 `Shrink`，level 1 保留 16px |
| P0-4 胶囊不能拖 | 真 | 整条只绑 `TogglePillPeek` | 左侧圆点+名称绑 `DragWindow`，右侧保留单击速览（合成鼠标拖拽未验证，见残余） |
| P0-5 按钮默认蓝底 | 真（仅设置页 4 组） | 主题/字号/布局/检查更新漏 `.style` | 全部补样式与选中态；紧凑条/分组头/套餐横幅原本已有样式，文档该三处误报 |
| P0-6 27 处输入框无样式 | 真 | 27 处均无 `.text_input` 样式 | 新增 `theme::input_style`（聚焦强调色），26 处接入；另 1 处随死代码删除 |
| P0-7 优惠层退化为纯文本 | 真 | `overlays::promo` 只收 `body: &str` | 改为结构化卡片（标题/摘要/查看/复制），保留错误文本 |
| P0-8 codex.rs 超 500 行 | 真（519） | 免费版卡片占 72 行 | 拆到 `detail/codex_free.rs`，`codex.rs` 448 行 |
| P0-9 详情用字母方块 | 真 | 硬编码 `short_label` | 改用 `logos::channel_logo` |
| P1-1 临期卡琥珀细边框 | **假** | 原版 `body.form-panel .row.urg{background:var(--bg2);box-shadow:none}`、`::before{display:none}` | 不改，避免引入原版没有的边框 |
| P1-2 进度条/图标/时钟/峰谷文案 | 部分真 | 原版确有 `.bar`（比例型且非多窗口）；图标 28px；状态轨有时钟；峰谷文案为「高峰价/谷价中」「X后转谷价」 | 图标 26→28px；状态轨补时钟/信息图标；峰谷文案对齐；**不删**进度条 |
| P1-3 风险带视觉 | 真 | 原版 `.risk-cell.has-risk` 有 warn 底/边，label 有时钟 | 第一格加 warn 底/边 + 时钟 PNG |
| P1-4 底栏圆点/图标/分段器外框 | 部分真 | 原版 `.promo-entry.has-new:before` 有圆点；服务灯用 `#i-info`；`.layout-picker` 无外框 | 优惠未读补 `●`；代理/网关改 info PNG；**不加**外框 |
| P1-5 Antigravity 多账号 | 真（部分） | 原生缺改名/CLI 路径/上下移入口 | 运行设置页新增账号重命名、CLI 路径、隐藏/恢复、上移/下移 |
| P1-6 同步缺 6 命令 | 部分真 | 缺取消授权/断开 GitHub/自定义 Client ID/平台标签；read_group 预览未暴露 | 前三项+平台标签已补；read_group 预览仍未做 |
| P1-7 注入回滚 | 真 | runtime 未暴露 `restore` | 新增 `inject_rollback` + 模型页「最近注入与回滚」；旧备份已清理时只展示不可点 |
| P1-8 GCP 手动登录/刷新 | **假/已具备** | `google_cloud.rs` 已有「连接赠金」→ `web_login("google-cloud")`，登录后 `RefreshNow` | 不改 |
| P1-9 网关单渠道测试/Commander 校验 | 部分真 | 「上架并探测模型」已做上游探测，`GatewayTestChat` 可联调；独立单渠道测试与 commander verify 未做 | 保留现有；残余记录 |
| P1-10 更新下载进度条 | 真 | 只有文字百分比 | 新增 `update_progress` 与进度条；真实下载未触发验证 |
| P1-11 遮罩/Esc/通知 | 部分真 | Esc 已逐层退栈；详情 sheet 占满遮罩，无“外部空白”；更新卡外部点击原先无效 | 更新卡改独立遮罩层可点关闭；详情 `Noop` 包裹已移除（它曾吃掉 `×` 点击）；通知未重测 |
| P2-1 死代码/警告 | 真 | `advanced.rs` 三个函数无引用 | 已删（208→124 行）；编译警告仍约 60 条 |
| P2-2 测试/门禁 | 待跑 | — | 全部通过，见下 |
| P2-3 长稳/并排验收 | 待跑 | — | release 实机采样见下 |

## 本轮新增修复（超出清单）

1. **管理页滚动区命中错位（签到筛选 chip 的根因）**
   - 旧布局把 `scrollable` 放在页头下方（y≈45），Iced 0.13 的命中测试会把这层父偏移再叠加一次，矮按钮的视觉位置与点击位置错开。
   - 改为 `stack![scrollable(内容, 顶部留 56px), 页头]`，滚动区从窗口原点开始。
   - 实测：签到页 Trae / WorkBuddy 芯片可切换，30 天带与 90 天流水随筛选变化；设置首页、显示页、模型页仍正常。
2. **详情 `×` 时灵时不灵**
   - 根因是整块 `mouse_area(sheet).on_press(Noop)` 抢走 sheet 内所有点击；移除后 `×` 稳定可点。
3. **设置页胶囊渠道 chip 挤成竖列**
   - 每行 3 个换行，窄面板不再逐字换行。
4. **更新卡遮罩**
   - 改为独立背景层，点击卡片外关闭，卡片内按钮不再被 `Noop` 吃掉。
5. **PNG 小图标**
   - 新增 `assets/icons/clock-gray|clock-warn|info-gray.png`，进程级缓存句柄。

## 原版 vs 新版验收表

| 维度 | 原版 v0.3.89（Tauri + WebView2） | 新版（Iced + tiny-skia） | 结论 |
|---|---|---|---|
| 安装体积 | NSIS 约 4–6 MB + WebView2 运行时 | 单 exe **10.86 MB** | 新版单文件，略大但无运行时依赖 |
| 面板常驻内存 | 计划文档实测本体 **471.5 MB**（含 6 个 `msedgewebview2`；总 746.3 MB 含 Node 代理） | 最终构建冷启动 **24.3 MB**；3 分钟 **32.4 MB** 并趋稳 | 新版约为原版 **7%** |
| 托盘/隐藏 | 未休眠，仍含 WebView2 | 本轮未重测；上次验收 17.8 MB | 参考值 |
| 空闲 CPU | 未在本次同机重测 | 10s 采样 **0 ms（0.0%）**；60s 轮询周期约 0.15s | 达标 |
| 六种形态 | 单列/双列/缩略/紧凑/胶囊/贴边 | 均有；胶囊拖拽代码已补，合成拖拽未验证 | 部分待人工确认 |
| 深浅主题/字号 | 深/浅、md/lg/xl | 已对齐；设置页按钮有选中态 | 通过 |
| 输入框/按钮默认蓝 | 无 | 全仓扫描无未设样式的 `button`/`text_input` | 通过 |
| 签到筛选 | 有 | 真机 Trae/WorkBuddy 切换成功 | 通过 |
| 官方 Logo/风险带/底栏图标 | SVG | PNG，时钟/信息图标可见 | 通过 |
| WebView2 常驻 | 6 个 | 0 个新增 | 通过 |

> 采样：最终 release 冷启动后静置，每 30s 记录 WorkingSet；24.3 → 25.2 → 30.8 → 32.4 MB 后稳定，
> 期间 10s CPU 采样为 0 ms（托盘数字按 12s dwell 唤醒，除此之外不重绘）。
> 原版数字引自 `docs/plan/pure-rust-native-gui-rewrite-plan-2026-12-03.md` 的实测记录，不是本轮并排重测。
> 轮询间隔来自用户配置（活动 60s / 空闲 300s），所以“空闲 CPU”按两次轮询之间 0.0% 计。


## 2026-12-04 第二轮：并行审计后的 P0/P1 修复

用 3 个只读 Explore 子代理并行对照原版审计了「同步/网关/Commander」「六种窗口形态」「视觉与性能」。确认并修复：

### P0

1. **普通设置保存覆盖同步进度**
   - 原版同步字段走独立 `SyncProfile`；新版 `save_cfg` 直接写整份 config，主题/窗口等保存会用 UI 旧快照覆盖后台刚推进的 `sync_last_upload_at/error/next_allowed_at`。
   - 修复：`merge_backend_fields()` 对全部同步进度字段取运行时当前值；桌面保存改走 `set_config()`（带合并）。UI 仍可改的只有平台标签与 Client ID。
2. **本地网关不随程序自启**
   - 原版 `startup.rs` 启动后 `gateway::autostart`；新版只在设置页手动启动。
   - 修复：`spawn_gateway_autostart()` 在启动时按保存的 port/lan/auth 拉起，失败写入 `gateway_startup_error`。实测启动后 `0.0.0.0:18771 LISTENING`。
3. **网关注入用空密钥、不写台账**
   - 原版从 Rust 侧取真实 access secret，并逐条 `push_log`。
   - 修复：新增 `gateway_inject_*_live`，注入前 `access_secret(false)` 取真实密钥；apply 后把每条 `Report` 的 `backup_path` 写入注入台账，模型页可回滚。

### P1

- **同步**：断开 GitHub 先停同步/清登录态再删令牌；OAuth 轮询补过期检查与“取消后旧结果丢弃”；补平台标签（同标签跨机合并）与“本机有旧组 → 仍要新建”二次确认。
- **Commander**：配置损坏时跳过自启并进启动横幅；Job 绑定失败立即杀掉子进程并报错，不再放行。
- **胶囊**：未选渠道时改用 `tray_icon::rotation` 的 tightness 只选最紧张一个（与原版一致，含 Antigravity 分组展开）；空态仍有 ▲ 与拖拽区；轮播/刷新后重新 fit 宽度。
- **紧凑条**：空白区可拖动；chip 点击先展开面板再开详情（46px 高窗口不再叠详情）；关闭紧凑条开关时若正在紧凑形态立即回面板。
- **吸附**：`sync_window_size` 统一标记 self-move，程序化 resize/clamp 不再误触发吸附；吸附时强制置顶，解除后恢复 `cfg.always_on_top`。
- **键盘/热键**：输入框消费的按键不再触发全局快捷键；Enter/方向键只在面板且非设置页生效；热键先注册成功再落盘，且必须带修饰键。
- **主数字口径**：渠道卡/详情 hero 的百分比改取 `window.main`（Codex 周窗），限流告警仍看 binding window。
- **字号**：切字号先改 `cfg.font_scale` 再 resize，窗口不再慢一档。
- **视觉尺寸**：卡片数字恢复 30px、图标 30px、内边距 14px、圆角 10px；风险带中格 26px/签到 27px；底栏 44px；服务/布局分段器补边框；更新 chip 改主题强调色；状态/临期卡补状态色边框；柱图 3px/warn 色、签到段 10×3px。
- **设置**：补“单列默认收起渠道”多选（持久化 `panel-folded-channels`）；`codex_subs` 改为 Snapshot 时缓存，`view()` 不再同步读 SQLite。
- **事件**：`CheckinUpdated` 时签到页自动重拉；`CheckinActivity` 弹可领取提醒；空转的 `ServiceStatusChanged/SnapshotUpdated` 分支收敛。
- **同步轮询**：授权开始后按 interval 自动轮询，取消/过期/已授权即停止；补“本机有旧组 → 仍要新建”。
- **网关测连通**：每个上架渠道新增“测连通”，直接对该渠道跑一次上游 chat ping；Commander 页补最近运行记录。
- **设置**：补“单列默认收起渠道”多选；字号切换先更新内存配置再 resize；主数字改主窗。
- **同步组**：补 `read_group` 只读预览（旧组「查看」显示来源/渠道/文件/生成时间）；同步卡补待发布 seq、下次允许发布时间、上次错误与密钥缺失状态。
- **缩略布局**：风险带改 64px 紧凑三格（临期/最先/签到，隐藏副文案、柱图与分段条）。
- **详情**：关闭按钮改 SVG，名称 15px、副标题 12px。
- **网关编辑**：渠道卡补“编辑”，可改别名/Base URL/协议/模板/手动模型/无需上游密钥/自定义头；上架按钮变“保存修改并探测”；用量页补缓存命中、估算费用、按渠道/按模型汇总。
- **Commander**：补已运行时长、NeedsNode 阶段、最近运行记录，停止前先结算退出状态。
- **网关高级项**：补系统代理、端点写回密钥箱、思考模式、思考请求策略；编辑时一并回填。
- **P2 视觉**：全局滚动条统一为 8px 圆角滑块；设置页开关改滑块控件；设置索引补 28px 图标块。

### 仍未清零（明确接受或待后续）

1. 同步仍缺 reauth 与限流倒计时的细节文案（read_group 预览、pending/next/error 已补）。
2. 网关编辑已补别名/URL/协议/模板/手动模型/免密钥/自定义头/系统代理/思考策略/端点回写；模型白名单与完整校验仍未暴露。
3. Commander 已补 elapsed/NeedsNode/日志/stop 前结算；仍缺 Gemini 在线引导卡片。
4. 阴影/浅色高光、详情内容高度、设置页下拉控件等 P2 视觉细节未全量复刻（滚动条/滑块/索引图标已补）。
5. 详情/胶囊/吸附态 1 秒全量重建尚未降频；托盘数字 tick 已按 dwell 驱动。
6. 胶囊合成鼠标拖拽无法用 `mouse_event` 验证，仍需真实鼠标人工确认。

## 残余差异（未清零）

1. Antigravity `read_group` 组内容预览未提供（改名/路径/排序/显隐已提供）。
2. 同步的 `read_group` 组内容预览未暴露；取消授权/断开/自定义 Client ID/平台标签已补。
3. 网关独立单渠道测试、Commander verify 未新增。
4. 优惠源当前返回“没有结构化条目”，结构化卡片路径已实现但无线上数据可验。
5. 胶囊拖拽：代码已绑 `DragWindow`；`mouse_event` 合成拖拽在 iced 下无法确认，需真实鼠标人工验收。
6. 通知/提示音、更新包真实下载进度未触发验证。
7. 编译警告约 60 条（多为未使用 import），P2-1 只删了死函数。
8. 125% DPI 下窗口高约 1179px，大于 1152px 工作区，底栏底部约 27px 被裁（既有窗口尺寸问题）。


## 2026-12-03 初次复测结论

- 构建：`build/build-native.ps1 -RunTests` 通过；release 10.81 MB。
- 单测：core 744 passed（10 ignored），runtime 13 passed，webcapture 2 passed，desktop **45 passed**（2026-12-04 复测；初次 43）。
- 静态门：编码、锁中毒、文件规模、产物、IPC 契约、静默失败、形态门、app 拆分全部 PASS；`scan-secrets.ps1` CLEAN。
- 主流程已实测：首页三布局/风险带/卡片、详情弹层（积分/Codex）、渠道管理、密钥箱、签到、模型目录、网关启停、手机同步、Commander、胶囊↔面板、隐藏↔唤回。
- 滚动命中：`HitProbe` 实测 scrollable 的 cursor translation 正确；修复 Toast 重建树、超高列表套 card、长文本后右对齐按钮三类真实问题。

## 本轮修复

1. **横向溢出导致按钮裁切与命中错位**
   - 密钥箱排序行提示、渠道管理表头、模型目录密钥 chip、手机同步渠道 chip、网关表单/渠道卡、接入页客户端行改为分行或截断；密钥/渠道 chip 每行 3–4 个。
   - 渠道管理操作按钮移到副标题下一行；网关渠道操作移到文本上方；网关服务行按钮移到状态文本之前。
   - 结果：4SAPI「显示明文」、模型「写入客户端」、网关「上架并探测模型」等按钮按视觉位置可点。
2. **管理页滚动状态串页**
   - 每个子页独立 `scrollable::Id`；切页后延迟 40 ms 发 `ResetManageScroll`，把新页滚回顶部（`scroll_to` 必须在目标视图建立后执行）。
3. **模型目录永远 0 个模型**
   - `Catalog` 的字段是 `rows`，原代码读 `catalog.models`；已同时修正计数与列表读取。实测显示 162 个模型。
4. **同步二维码盖住下方文字**
   - SVG 在 tiny-skia 下按固有 220px 绘制且不预留布局；改为 `sync::qr::pixels` 生成 RGBA，`image` 固定 150×150，四周 4 模块静区。
5. **首页信息口径**
   - 风险带第二格由「积分到期」改为实际金额（`WorkBuddy · 27.13 分`）。
   - 卡片重置倒计时保留小时（`10 天 10 小时`），Codex 右侧补绝对重置日（`月重置 2027-1-02 周六`）。
   - 顶栏刷新成功后保留相对时间（`刚刚 ✓`），不再替换成「已刷新」。
6. **胶囊无法回到面板**
   - 展开按钮原为 SVG 图标（不显示）；改为文本 `▴`。实测可展开回面板。
7. **网关启停**
   - 服务行、密钥行按钮改为左对齐；实测启动后 `netstat` 监听 `0.0.0.0:18771`，状态变「运行中」，再点停止恢复「已停止」。

## 滚动命中坐标系：定位与修复

用临时 `HitProbe` 控件直接记录滚动区收到的 pointer：

- 滚轮一格后，`cursor` 从 `y=333.33` 变为 `392.74`，`content bounds` 保持 `y=51.94`；即 scrollable **正确地**把 pointer 加上 translation，再交给内容按内容坐标命中。
- 按视觉位置点击（内容坐标 = 视觉 y + translation）实测可用。此前“偏移 29/110 px”的观察来自三类真实问题 + 测试环境干扰，不是 scrollable 公式错误。

已修复的三类根因：

1. **Toast 改变视图根类型 → 整棵控件树重建**
   - `view()` 之前在没有 Toast 时直接返回 `base`，有 Toast 时返回 `stack![base, toast]`；根类型变化使 Iced 丢弃整棵 `Tree`，滚动位置与按钮状态复位（表现为点一下后页面跳回顶部、下一次点击落在旧坐标）。
   - 现在固定返回 `stack![base, toast_slot]`，无 Toast 时第二层是零宽 `Space`。实测模型列表复制后 Toast 出现，滚动位置保持不动。
2. **超高列表套 `card`/`container` → 子项全部收不到点击**
   - 模型目录 150 行列表原来包在 `card(t, list)` 里，列表高度远超视口，圆圈/复制按钮全部无响应；直接挂到页列后恢复。
   - 密钥箱/渠道/网关的按钮改为文本前置或独立一行，规避“长中文行后右对齐按钮”的布局/命中错位。
3. **测试环境干扰（非程序缺陷）**
   - 截图脚本固定 1920×1080，而实际桌面 2048×1152，窗口底部（含底栏）被裁掉，误判“窗口超高”。
   - 企业微信/Chrome 等前台窗口会抢走真实鼠标点击；`act.ps1` 的 topmost 切换在窗口被隐藏时无效。改用 2048×1152 截图 + 直接 `WM_LBUTTONDOWN` 消息后，视觉位置点击可稳定复现。

复测证据：

- 模型目录：滚动后在**视觉位置**点圆圈可切换选中；点“复制”剪贴板得到 `claude-fable-5` / `claude-fable-5-1`，Toast 出现且滚动不跳。
- 网关：视觉位置点“启动”后 `netstat` 监听 `0.0.0.0:18771`，状态变“运行中”；点“停止”后端口释放。
- 密钥箱：视觉位置点“显示”出现明文行，8 秒后自动隐藏。

## 本轮补齐（视觉/功能对等）

1. **官方 Logo 恢复**
   - 3 个 SVG 标（OpenCode/Trae/Codex）用 Edge 无头渲染成 256×256 圆角 PNG，全部渠道改走 PNG `image`；不再使用会在 tiny-skia 下画错原点的 `svg` 控件。
   - `image::Handle` 改为进程级缓存复用：逐帧 `from_bytes` 会让图片缓存持续增长（实测数分钟 170→309 MB），缓存后 60s 空闲 15.7→32.4 MB 并趋稳。
2. **底栏优惠计数与图标**
   - 优惠改为按 URL 记录已读（`promo_read_v1` 持久化），底栏显示「优惠 · N 条新」，打开优惠层即清零；新增 `promo_unread_is_per_url` 单测。
   - 代理/网关补字体符号 `⏻`/`☁` + 状态点（SVG 图标在本后端不可用）。
3. **Codex 免费版详情**
   - 新增「本月额度窗口」卡（剩余%、下次重置日期/倒计时）与「免费版范围」三条边界，正文不再大面积留白；截图核对。
4. **首页套餐「今天该用」横幅 + 风险带套餐**
   - 新增 `ui/home/quota_banner.rs`：Go 用月窗截止、Gemini 用订阅截止、Codex 用账号订阅截止；`prepare + schedule` 后输出 urgent/目标/开始时间。
   - 首页风险带：套餐计入「已确认临期」与「N 套餐」，套餐截止早于积分事件时第二格显示「套餐截止」；横幅可点直达详情。
   - 用真实 Codex 账号临时种入 plan/subEnd 验证横幅「今天该用 · Codex · 09:00 开始」与「1 套餐」；验证后已删除临时设置并恢复 `panelLayout/alwaysOnTop/winX/winY`。
   - 单测：`package_event_uses_gemini_subscription_end`、`package_event_skips_far_end`。
5. **性能/稳定性**
   - release 空闲采样：WS 15.7 MB → 30s 20.2 → 60s 28.8 → 3 分钟 32.4 MB，增长趋缓；CPU 约 0.5–0.9%/分钟（含 30s 刷新与 15 卡渲染）。
   - 应用自身未新建 msedgewebview2（基线 26 个来自其他应用）；Commander 仍为独立 node 子进程。
## 模块复测清单（本轮）

| 模块 | 结果 | 证据 |
|---|---|---|
| 首页/风险带/卡片 | 通过 | 单列 15 卡、官方 Logo、风险带 3 格、底栏图标截图 |
| 详情（积分/Codex 免费） | 通过 | WorkBuddy 台账 33 笔；Codex 免费「本月额度窗口」+ 免费范围 |
| 套餐「今天该用」 | 通过 | 临时真实 Codex 计划触发横幅「今天该用 · Codex · 09:00 开始」，风险带显示「1 套餐」；验证后删除临时设置 |
| 签到中心 | 通过（真机交互） | 5 个渠道全部渲染；Trae/WorkBuddy 筛选芯片真实点击可切换，30 天带与 90 天流水随筛选变化；立即签到返回 `already` |
| 手机同步 | 通过（页面级） | QR `pixels` 单测；真机渲染二维码/同步码；新增取消授权、断开 GitHub（二次确认）、自定义 OAuth Client ID |
| Commander | 通过 | 真机 online/设备已在线，启停/刷新按钮渲染；`commander` 单测（配对码/URL、Node 过旧粘滞） |
| AI 优惠 | 部分通过 | 结构化卡片路径已实现；上游当前返回“没有结构化条目”，无线上条目可验；`promo_unread_is_per_url` 覆盖底栏 N 条新 |
| 更新 | 通过（逻辑） | `UpdateState`/check_update 路径随 cargo test；无新版本时不弹卡 |
| 紧凑条/胶囊/吸附 | 通过（交互级） | 胶囊→▴ 回面板、隐藏→二次启动唤回；窗口形态/尺寸单测随 cargo test |
| 性能/稳定性 | 通过（采样） | 2026-12-04 复测：冷启动 18.9 MB → 33.2 MB 稳定，10s 空闲 CPU 0 ms；Logo/图标句柄缓存修复逐帧增长 |

环境说明：本轮在共享桌面进行，企业微信/Chrome/Antigravity 会抢前台，部分真实鼠标点击需重复或用直接窗口消息；模块逻辑均以单测覆盖，页面以截图/状态核对。测试用的套餐/订阅临时 key 已删除，`panelLayout/alwaysOnTop/winX/winY` 已恢复。

## 复测命令

```bash
powershell -NoProfile -ExecutionPolicy Bypass -File build/build-native.ps1 -RunTests
# core
powershell -NoProfile -ExecutionPolicy Bypass -Command ". .\build\release-common.ps1; Use-Toolchain (Get-Channel 'desktop').toolchain | Out-Null; cd app\core; cargo test --locked"
node build/check-encoding.js --self-test && node build/check-encoding.js
node build/check-lock-unwrap.js --self-test && node build/check-lock-unwrap.js
node build/check-file-size.js --self-test && node build/check-file-size.js
node build/check-tracked-artifacts.js --self-test && node build/check-tracked-artifacts.js
node build/check-ipc-contract.js
node build/check-silent-failures.js --self-test && node build/check-silent-failures.js
node build/check-css-forms.js --self-test && node build/check-css-forms.js
node build/check-app-split.js --self-test && node build/check-app-split.js
powershell -NoProfile -ExecutionPolicy Bypass -File build/scan-secrets.ps1
```

一次性截图与探针脚本已按 AGENTS 要求删除（`build/tmp/ui/` 不再存在）。

---

## 2026-12-04 第三轮：多子代理并发补齐、工程门禁接管与 Release 真机验收

由总控规划与审核、多组零重叠 `opencode-cli.exe`（`opencode-go/deepseek-v4.1-flash#max`）并发执行，完成剩余全部 P0/P1/P2 缺口与工程门禁接管：

### 完成项
1. **红线与编译卫生清零**：
   - 原生三 crate 共 **109 个 `.rs` 文件**，最大 **480 行**（`app/desktop/src/win32.rs`），全部 ≤ 500 行；
   - `app/runtime`、`app/webcapture`、`app/desktop` 的 `cargo check --all-targets --locked` 与 `cargo test --locked` 全部 **0 warning / 0 error / 0 failed**。
2. **显示器工作区 DPI 夹紧（修复 125%/150% DPI 底栏裁切）**：
   - `window_form.rs` / `win32.rs` / `app.rs` 统一按当前显示器 `MONITORINFO.rcWork` 逻辑尺寸夹紧（留 16px 安全边距），覆盖普通面板、字号/布局切换、贴边展开/收回与跨屏停稳复算，补 4 项单测（含工作区 vs 整屏坏样本）。
3. **AI 优惠解析 1:1 对齐（`AGENTS.md §8.10`）**：
   - `app/runtime/src/promo.rs` + `promo_parse.rs` 独立禁重定向 `reqwest::Client`、2 MB 响应上限、JSON-LD 数组与 `@graph`、`decodeURIComponent` 中文 slug 校验与路径穿越拒收、多页任一页失败整体返回 `Err` 保留旧快照；实页快照解析出 24 条带摘要结构化条目。
4. **更新安装保护闸、通知提示音、网关校验与 Commander/同步补齐**：
   - `updater.rs::prepare_for_install()`：15s `INJECTING` 等待 → `gateway_shutdown` → `commander::shutdown_all()` → `wal_checkpoint_blocking()`，已接入 `handlers/update_part1.rs`；
   - `notify.rs` + `handlers/mod.rs`：接入 `sound_on`（静音带 `NIIF_NOSOUND` / 开声 `MessageBeep`）与 `checkin_notify`；
   - 网关上架/编辑补齐完整表单校验与模型白名单 UI/编辑回填，新增 9 项对等 `verify-gateway*` Rust 单测；
   - `commander.rs` 补齐 `verify()` 校验摘要与 `advanced.rs` Gemini 在线引导卡片；
   - `sync.rs` 补齐 401 重新授权引导卡（明示同步组与待发密文已保留）与限流冷却倒计时文案。
5. **卸载钩子、可执行文件资源与门禁/CI 接管**：
   - 新增 `cleanup_inject.rs` 并在 `main.rs` 单实例互斥体前处理 `--cleanup-inject`（恒退出 0，供 NSIS `PREUNINSTALL` 还原值级 stash）；
   - `app/desktop/build.rs` + `assets/app.manifest` 零新增依赖嵌入图标、`FileVersion 0.4.0`、Common Controls v6 与 PerMonitorV2 DPI manifest；
   - `build/check-lock-unwrap.js`、`build/check-file-size.js`、`build/run-gates.ps1`、`.github/workflows/ci.yml`、`AGENTS.md §4.1` 全部纳入原生三 crate（带 `--self-test` 双向验证），清理重复的根目录差异清单。
6. **性能降频与 P2 体验打磨**：
   - `app.rs::tick_interval_ms()` 按窗口活跃态分档（速览 1s / 详情与限流倒计时 5s / 胶囊与托盘按 `pill_dwell_sec` / 静置面板与吸附收起 30s）；
   - `ui/detail/mod.rs` 内容自适应高度 + 柔和描边与阴影；`ui/home/pill.rs` 拖拽区 `Grab` 与速览区 `Pointer` 清晰分区。

### 串行全量门禁与 Release 真机实测（2026-12-04）
- **全量仓库门禁**：`build/run-gates.ps1` **全部通过（3.2 min，exit 0）**
  - `check-tracked-artifacts` / `check-silent-failures` / `check-file-size` / `check-css-forms` / `check-encoding` / `check-app-split` / `check-lock-unwrap`（266 文件 0 unwrap） / `check-ipc-contract` / 4 项 `verify-*` 全部 PASS（含 `--self-test`）
  - 7 项 jsdom 冒烟全部 PASS
  - `app/core`、`app/src-tauri`、`app/runtime`（47 passed）、`app/webcapture`（2 passed）、`app/desktop`（56 passed）全部 PASS 且 **0 warning**
  - `scan-secrets.ps1`：598 文件 CLEAN
- **Release 构建与真机探针**（`build/build-native.ps1`）：
  - 产物：`app/desktop/target/release/tokenscope-desktop.exe`（**11.03 MB**），同目录已复制 `WebView2Loader.dll`
  - 资源：`FileVersion=0.4.0 | ProductName=Grandettoken | OriginalFilename=tokenscope-desktop.exe`，`MANIFEST_OK=True`，`ICON_OK=True`
  - 几何（150% DPI，`DPI=144`，工作区 `1280×672`）：`OUTER=552×656`，`INNER=552×656`（`OUTER_EQ_INNER=True` 零白边，`INSIDE_WORK_AREA=True` 零裁切）
  - 内存：启动 6s（WorkingSet 回收后）**WS 5.48 MB / PM 24.93 MB**；21s（首轮 15 渠道刷新后）**WS 21.33 MB / PM 28.21 MB**（约为原版 v0.3.89 本体 471.5 MB 的 **4.5%**）
  - WebView2：`BEFORE=33`，`AFTER=33`，**新增 0 个**
- **未在自动化中替代人工的项目（如实标注）**：
  - 胶囊真实物理鼠标拖拽手感、真实线上更新包下载覆盖升级、WorkBuddy/Qoder/Qoder-CN 人工账号交互登录与 10 分钟以上长稳曲线需人工确认；其余自动化单测、门禁与真机探针均已通过。

---

## 2026-12-04 第四轮：全量 4 路深度审计 → 6 路并发修复 → 独立目录打包实机复测

采用 3 路只读 `opencode-cli`（`deepseek-v4.1-flash#max`）并行对标原版做视觉 / 交互 / 功能与性能全量审计，结合 Release 实机截图排查出 2 项 P0（配置保存丢失 `custom_channels`、`injecting` 保护闸生产路径未置位）及全部 P1 与关键 P2 问题，随即以 6 路零文件重叠并发子代理完成修复并全量复测：

### 核心修复汇总
- **Runtime / Webcapture（R1 + R2）**：
  - `merge_backend_fields()` 保留 `custom_channels` 并同步 `sync::profile`；启动时自动迁移并加载旧版 `sync:profile:v1`；
  - `AppRuntime::acquire_injecting()` 真正接入 `models_svc` 与 `gateway_publish` 注入入口，更新期间拒绝写入、注入期间阻塞安装；
  - 模型目录支持 Hapi / OpenCode Go（`fetch_source_ids`）与 4SAPI 可用性校验（`fetch_usable`），直写注入逐客户端记录 `backup_path` 恢复模型页回滚；
  - 密钥箱 `vault_save`/`vault_delete` 接入 `ensure_vault_mutable()` 只读保护，删除联动 `gateway.remove_vault(&id)`；
  - 签到节拍器改为启动即跑首轮、全启用渠道只读监测、`due_now()` 抖动与 800ms 间隔；手动签到补 `blocks_today()`/`next_try_at` 闸门与 `record_checkin_skip()`；
  - Google Cloud 后台循环跳过隐藏渠道、`webcapture` 非交互模式 `.with_visible(false)` 静默抓包、新增手动 `google_cloud_refresh()`；网页登录加单飞锁与 Qoder 换号清 Cookie/localStorage，取消登录不再误报成功；
  - 同步找回旧组恢复 GitHub 登录信息、手动发布失败落盘错误/冷却、开启同步前校验配置；更新下载加 200 MB 上限。
- **Desktop 视觉 / 交互 / Handlers（D1 + D2 + D3 + D4）**：
  - 顶栏/底栏更新入口改主题强调色 `t.ac` + `"新版本"`，优惠计数封顶 `"99+"`，480px 底栏不再挤压「设置/退出」；双列/缩略滚动条统一主题样式；非活跃渠道图标改深灰底 `#343d4f`；更新说明限高 160px 可滚动；风险带副文案省略保护 7 日柱图；
  - 详情大数字 42px 与单位 13px 分层；Codex 结论卡改用当前主题色修复浅色对比度；解除 Go/Gemini 套餐计划被 Codex 订阅日误挡；详情遮罩点击外部关闭且不点穿；模型页/签到页分行防挤按钮；密钥箱删除与网关轮换密钥加二次确认；网关地址加复制按钮；
  - `--hidden` 同步初始化 `win.visible`/`visible_flag`；浮层改固定 `stack!` 槽位防滚动跳顶；贴边吸附记录 `DOCK_ANCHOR_Y` 防止底部展开收起上移；吸附态不被 Snapshot 撑开；8px 竖条支持直接拖动；自启清理历史 `TokenScope` 键；启动恢复详细日志；
  - 正常退出异步执行 `prepare_for_install()` 优雅停网关并落盘台账；`save_cfg` 失败同步回滚字号/窗口形态/布局；吸附悬停及时取消且设置页不自动收起、关闭吸附开关立即解除吸附；键盘焦点列表按 `home.order` 同源；详情异步加载校验 `detail_id` 防串台；自定义渠道仅测试通过才解锁保存且失败保留表单；排序自动切 `sort="custom"`；唤回窗口按陈旧上限补刷新；修复紧凑条 level 2 漏算数值宽度。

### 复测结果
- **全量串行门禁**（`build/run-gates.ps1`）：**全部通过（2.9 分钟，exit 0，0 warning）**
  - `app/runtime` **52 passed**、`app/webcapture` **2 passed**、`app/desktop` **61 passed**、`app/core`、`app/src-tauri`、7 项 jsdom 冒烟与全部静态门（`--self-test` 双向验证）全绿；
  - 原生三 crate 109 个 `.rs` 文件最大 **480 行**；266 个生产文件 0 处锁 `.unwrap()`；`scan-secrets.ps1` 598 文件 CLEAN。
- **独立目录打包 Release 实机复测**（将 `tokenscope-desktop.exe` 11.12 MB + `WebView2Loader.dll` 复制到干净临时目录运行）：
  - `--hidden` 托盘隐藏态：`VISIBLE=False`，**WS 21.51 MB / PM 25.45 MB**，12 秒空闲 CPU = **0.0 ms**，WebView2 增量 = **0**；
  - 展开态（125% DPI，`DPI=120`，工作区 `2560×1380`）：`PHYS_WIN=690×1179`，`OUTER_EQ_INNER=True`（零白边），`INSIDE=True`（零裁切）；
  - 单实例二次启动：`SINGLE_INSTANCE_SECOND_EXITED=True`（`EXIT_CODE=0`）；
  - 展开 30 秒稳态：**WS 20.43 MB / PM 27.40 MB**，20 秒空闲 CPU = **15.6 ms（~0.08%）**，WebView2 增量 = **0**；
  - 修复后实机截图核验：签到节拍器启动即完成首轮监测（显示 `✓ 5/5`）、风险带 7 日柱图无挤压、5 张主卡与底栏完整清晰。

---

## 2026-12-04 第五轮：Iced 0.13 / tiny-skia 运行时专项排查、全量修复与独立目录复测

针对实机反馈与 Iced 0.13 + tiny-skia 运行时渲染/命中陷阱，完成专项扫描、深度只读审计与 4 路并发修复（E1 + F1 / F2 / F3）：

### 修复项
1. **实机阻断缺陷清零**：
   - 缩略布局风险带三格补齐按钮点击与临期警示边（`ui/home/risk_band.rs`）；
   - 详情弹层移除 `scrollable.height(Shrink)` + `stack!` 塌缩黑屏，改为 `column![header, scrollable.height(Fill), actions]`（`ui/detail/mod.rs`）；
   - 设置页与优惠页通过 `panel_shell` 保留主面板顶栏与底栏（`main.rs`、`ui/home/mod.rs`）；
   - 吸附展开时右下角收起 `×` 抬高到 `bottom: px(46.0, u)`，不再压住底栏「退出」（`main.rs`）。
2. **彻底清除全仓残余 `tiny-skia` 不可见 SVG `icon()`**：
   - 详情关闭 `×`、吸附关闭 `×`、横幅警告/关闭、优惠返回、设置索引 11 个 28px 图标块（`渠 签 显 刷 钥 模 网 代 同 惠 版`）全部替换为 `tiny-skia` 100% 清晰可见渲染，`icons.rs` 清除 SVG 死代码。
3. **18 项 Iced 0.13 运行时交互/状态 P1 清零**：
   - 设置页头 `opaque(header_layer)` 防点穿；更新卡 `opaque(card)` 防点空白误关；
   - 自动隐藏渠道按有效隐藏态渲染；渠道密钥保存/删除/引用后立即刷新尾号与引用且失败保留草稿；
   - 签到中心默认高亮与 `CHECKINS` 顺序一致、「立即全部签到」覆盖全部 `enabled && !hidden` 渠道；
   - 手机同步接入 `st.busy` 禁重入、修正同步码/优惠链接复制 Toast 文案、渠道勾选失败回滚且不清空二维码/预览；
   - 网关「联调」同步切到联调页并设首个模型、「测连通」弹 Toast、非表单操作不清编辑态、「取消编辑」完整复位全部草稿；
   - 套餐计划保存失败保留 `plan_draft` 并回滚 app 级配置、新账号自动采样；
   - 开机自启与详细日志失败回滚开关；`show_used` 同步反转进度条；启动横幅与模型页搜索框长错误不再挤飞按钮/压扁输入框。

### 最终复测（2026-12-04）
- **全量串行门禁**（`build/run-gates.ps1`）：**全部通过（3.1 分钟，exit 0，0 Rust warning）**，原生三 crate 109 个文件最大 495 行，266 文件 0 处锁 `.unwrap()`，`scan-secrets.ps1` 598 文件 CLEAN。
- **独立目录打包 Release 实机验证**（`tokenscope-desktop.exe` **11.13 MB** + `WebView2Loader.dll`）：
  - `--hidden` 托盘态：`VISIBLE=False`，WS **21.92 MB** / PM **26.91 MB**，WebView2 增量 = **0**；
  - 展开态（150% DPI，`DPI=144`）：`PHYS=828×984`，`OUTER_EQ_INNER=True`，`INSIDE=True`；
  - 稳态性能：WS **20.13 MB** / PM **21.93 MB**，15 秒空闲 CPU = **0.0 ms**，WebView2 增量 = **0**；
  - 实机截图核验（`final_detail.png`）：详情弹层清晰无黑屏、右上角 `×` 清晰可见、42px 数字 + 13px 单位分层、顶栏与底栏完整保留。

---

## 2026-12-04 第六轮：全形态视觉矩阵 + 11 渠道详情 + 服务/CLI/损坏配置 + 性能全面实机排查与复测

使用隔离克隆的真实生产数据库（92 MB，58.7 万条快照、11 个实测渠道、7 条密钥箱、285 条网关台账，零污染原库）对 Release 二进制执行覆盖**视觉、交互、功能、性能**的全维度实机测试，逐张人工审图并修复全部排查出的 25+ 项缺陷，随后重编全量复测。

### 核心修复项
1. **严重渲染 / 窗口定位 / 自启护栏修复**：
   - **详情页 `tiny-skia` 阴影 CPU 卡死与首帧黑屏**：`ui/detail/mod.rs` 移除 `sheet_style()` 的 `Shadow`（软件渲染器高模糊阴影致每帧阻塞 >1s 且偶发黑屏），修复后 11 个渠道 450ms 内秒开、0 黑帧、5 次开关详情 CPU 由 718.8 ms 降至 609.4 ms；
   - **`ResizeTo -> ClampPosition` 窗口归位死链路（两层根因）**：`handlers/update_part1.rs` 中 `iced::window::resize` 是纯副作用 Task（`.map` 永不触发）且 `ClampPosition` 曾丢弃返回的 `Task`；改为 `.chain(Task::done(Msg::ClampPosition))` 并返回 `run_with_handle` 任务，实测底部 `(1620,939)` 胶囊展开为 `720×984` 面板后精确归位至 `(1200,24)`（`InsideWork=True`）；
   - **开机自启临时目录护栏**：`autostart.rs` 新增 `is_non_installable_path()`，除 `\target\debug\` / `\target\release\` 外同时拒绝临时目录（`%TEMP%` / `\appdata\local\temp\`），避免从临时目录运行测试时污染 `HKCU\...\Run`。
2. **首页卡片、临期口径、缩略投影、紧凑条与胶囊修复**：
   - **柱图方向**：`ui/widgets.rs` `spark_bars` 补 `.align_y(Alignment::End)`，7 日柱图改为自底向上增长；
   - **7 天临期边界统一（`AGENTS.md §8.9`）**：`ui/home/metrics.rs` 导出 `end_of_window` 与 `matches_expiry_filter`（同步要求 Qoder 账户到期 `remaining > 0.0`），`cards.rs::secondary_of`、`ui/home/mod.rs`、`compact.rs`、`handlers/mod.rs` 全部共用同一 7 个本地自然日边界，消除风险带 690 分与 WorkBuddy 卡片曾显示 700 分的 100 分差；
   - **Antigravity 缩略卡 Gemini 独立投影与多账号图标（`AGENTS.md §8.1/§8.5`）**：`logos.rs` 新增 `canonical_logo_id()` 映射 `antigravity:* -> antigravity` 恢复官方 PNG 图标；`cards_layout.rs` 新增 `thumbnail_projection()` 使缩略卡仅看 Gemini 周窗与 5h 窗、不被 Claude/GPT 0% 限流染红；`cards.rs::absolute_reset` 覆盖 `antigravity:*` 并统一走 `fmt::date_label` 星期/零补齐日期格式；
   - **紧凑条与胶囊**：`compact.rs` 改按 `home.order` 排序、复用 `cards::main_text`（对齐 `show_used` 与主窗百分比）、Level 2 渲染 14px 渠道图标而非空白；`pill.rs` 状态点改用 `dot_kind` 健康绿/黄/红语义、进度条内缩 `[0, 16]` 避免越过圆角、加宽 `desired_width` 消除 `68.0%` 百分号截断。
3. **详情页与状态同步修复**：
   - `ui/fmt.rs::expiry_relative` 改为真实相对倒计时（`X 分钟后` / `X.X 小时后` / `剩 N 天`），消除 WorkBuddy/MiniMax 详情重复显示两次日期；
   - `ui/detail/ledger.rs` 将「最近变动」标题移至空态/加载文案上方；`ui/detail/usage.rs` 加宽配额标签列至 76px 避免 `Gemini 5 小时` 换行、历史/Antigravity 过期窗显示「待刷新」、过滤多账号重复「账号状态」；
   - `ui/detail/codex_free.rs` 与 `ui/detail/mod.rs` 遵循 `show_used` 且移除免费版底部重复文案；`ui/detail/google_cloud.rs` `earliest` 排除已过期与零余额赠金并按 `fmt::money` 格式化；
   - `handlers/`：修复首次按 `ArrowDown` 跳过第 0 项焦点；打开优惠层关闭详情、无缓存时自动拉取并在加载后标已读；Commander 可见页 2s 轮询状态；自定义渠道增删后即时同步 `cfg.custom_channels`；模型/网关移除注入后同步刷新 `inject_log`；「全部恢复」纳入 `auto_hidden` 渠道；折叠组写盘失败回滚内存状态并弹 Toast。
4. **设置页窄窗防溢出与 Qoder 跨日校准**：
   - `gateway_tabs.rs`（脱敏 6 项分两行、联调渠道每行 4 枚）、`gateway_access.rs`（模型输入独立成行）、`gateway_channels.rs`（思考模式/思考请求分行）、`run.rs`（快捷键 `Length::Fill`、诊断提示独立成行）、`channels.rs`（引用密钥箱 3 枚换行、探活地址独立成行、`custom_sig` 纳入 `probe_url`/`probe_only`）、`sync.rs`（二维码操作按钮移至下方行）、`checkin.rs`（30 天日历带按 `CHECKINS` 渠道 `day_roll_hour` 计算，修复 Qoder 10:00 跨日偏差）。

### 实机复测结果（2026-12-04，Release `tokenscope-desktop.exe` 11.14 MB）
- **10 组视觉矩阵**（单列/双列/缩略 × 深色/浅色 × `md`/`lg`/`xl` + `show_used`/折叠组 + 紧凑条 + 胶囊）：全部 `OuterEqInner=True`、`InsideWork=True`、0 白边、视觉审图全部通过；
- **11 个真实渠道详情页**（OpenCode Go、Codex 免费版、WorkBuddy、DeepSeek、4SAPI、Hapi、WorkBuddy AI、Antigravity 双账号、Gemini Google Cloud、MiniMax）：450ms 截帧 11/11 零黑屏，图标/排版/倒计时/台账标题全部核验通过；
- **服务、CLI 与容错**：
  - `--cleanup-inject` 正常退出 0；
  - `--hidden` 静默托盘（`Visible=False`、WebView2 增量 0）、本地网关 18771 监听（`/healthz` 200、未鉴权 `/v1/models` `/models` `/v1/chat/completions` 均返回 401）、Commander 代理子进程入 Job 退出后 `LeftoverNewNodeProcs=0`、单实例二次启动秒退 0 并唤回原窗；
  - 损坏配置：顶部红条可见、跳过代理自启（`NewNodeProcs=0`）、窗口边界安全；
  - 底部胶囊展开：`OuterPos (1620,939) -> (1200,24)`（`InsideWork=True`）。
- **性能实测**：
  - 冷启动至可见：**492 ms**；
  - 展开面板 16s 稳态：WS **19.79 → 20.06 MB**、PM **25.18 MB**、空闲 CPU 增量 **0.0 ms**、WebView2 增量 **0**；
  - 托盘隐藏 12s 稳态：WS **13.88 → 14.06 MB**、PM **27.17 MB**、空闲 CPU 增量 **0.0 ms**、WebView2 增量 **0**；
  - 连续 5 次开合详情：CPU 增量 **609.4 ms**（修复前 718.8 ms 且偶发超时黑屏）。
- **数据完整性**：用户真实 `tokenscope.db` SHA-256 前后一致（`E741ACE1C6DBAB42110AE7F52B7E8FAF84192551D3AFD309AA0026CFE0F67CFF`），零修改。
