# Agent Platform 响应延迟排查

## 本机观测

从 v0.3.82 SQLite 台账只读统计了 89 条历史 Agent Platform 请求。渠道使用 Google `global` 端点和系统代理，这批请求全部走 SSE。下表的首包是网关读到首个上游响应体片段的时间，可能包含思考摘要或协议帧。

| 模型 | 成功数 | 首包 P50 | 首包 P95 | 等响应头超时 |
|---|---:|---:|---:|---:|
| Gemini 4 Carbon | 35 | 9.83 s | 80.50 s | 8 |
| Gemini 4 Hydrogen | 34 | 3.49 s | 8.92 s | 0 |
| Gemini 4 Neon | 1 | 14.31 s | 14.31 s | 0 |

- Carbon 的 8 次 `504` 都发生在等待上游响应头约 150 秒后，诊断对应网关 HTTP 客户端的读取超时。这批记录还包括 10 次客户端取消及 1 次 Carbon 流传输中断。Carbon 和 Hydrogen 的成功请求输入中位数均在数万 token。部分 Hydrogen 请求首包仅约 3.5 秒，总耗时超过 100 秒，输出超过一万 token。
- 无凭据访问 Google 主机，系统代理收到预期 HTTP `404` 用时 1.31–1.75 秒，直连三次均在 4 秒内未能建立连接。这个探测测的是取到普通 HTTP 响应，推理排队和代理偶发卡顿仍需各自的观测数据才能确认。
- 用安装版的流式联调发送三次相同固定短句。Carbon 默认档首包 4.16 秒，低档 3.91 秒，Hydrogen 低档 1.65 秒，均成功完成。每种条件只跑一次，长上下文和高峰期的效果仍待对照。

## 影响因素与修复

Google 文档把首 token 和完成输出的时间分别衡量。输入长度、思考深度会影响开始时间，输出量会影响总耗时，共享容量高负载可能增加排队。Hydrogen 的产品定位更偏向日常交互，而 Carbon 偏向复杂任务。模型清单的 `countTokens` 探测位于上架和刷新路径，常规推理从已保存清单路由。 [延迟优化](https://docs.cloud.google.com/gemini-enterprise-agent-platform/models/deploy/consumption-options#latency) · [标准按量计费与共享容量](https://docs.cloud.google.com/gemini-enterprise-agent-platform/models/standard-paygo) · [Gemini 4 模型定位](https://docs.cloud.google.com/gemini-enterprise-agent-platform/models/start/get-started-with-gemini-4)

路由组新增「响应头等待上限」，按秒配置并默认关闭。采用顺序优先，可把 Carbon 设为首选、Hydrogen 设为候补。启用且存在下一候选时，HTTP 响应头等待超限触发现有切换和冷却，组面板显示具体超限原因。若上游已收到请求，尝试可能产生用量。已收到响应头的流继续按原有传输规则读取。

正常路径从 OpenAI Chat Completions 或 Anthropic Messages 进入同一调度器。回归用回环上游分别延迟响应头和 SSE 响应体，核对切换、冷却、最后候选与流式结果。界面冒烟核对新建、刷新保留草稿与焦点、带候补保存、回填及写入失败。

回环用例在接入限时前会误用首选，接入后通过。网关界面冒烟与坏样本、核心测试、核心和桌面全目标编译检查、凭据扫描均通过。工作区已有 `app/src/app*.js` 分组超预算，仓库门禁在该项报错，其余项目逐项运行。

## Vertex 原生 SSE 对照

在同一个 Agent Platform 项目、密钥和系统代理下直接对比 OpenAI Chat Completions 与 Vertex 原生 `streamGenerateContent`。两边都用 Gemini 4 Carbon 的中思考档、流式和相同的合成文本。每轮请求只要求短答，记录首次收到正文的时间。

| 输入与次序 | Chat Completions 首正文 | 原生 SSE 首正文 |
|---|---:|---:|
| 28,055 token，兼容先发 | 9.12 秒，未上报缓存 | 5.42 秒，缓存 92.7% |
| 56,567 token，原生先发 | 3.92 秒，缓存 96.4% | 4.88 秒，未上报缓存 |
| 重复 56,567 token，兼容先发 | 8.11 秒，缓存 96.4% | 24.74 秒，缓存 96.4% |

六次均返回 HTTP `200` 和正文。后发请求的缓存数据与两条入口之间可复用前缀一致。热缓存复测中原生接口更慢，现有样本能验证原生接口可接通，仍不足以估计更换接口对历史 150 秒长尾的效果。Hermes 的公开对照从 AI Studio Interactions API 切到了原生 SSE。本机对照的两条入口均属于同一个 Vertex 项目。 [Hermes 报告](https://github.com/NousResearch/hermes-agent/issues/157372) · [Vertex 原生流式接口](https://docs.cloud.google.com/gemini-enterprise-agent-platform/reference/rest/v1/projects.locations.publishers.models/streamGenerateContent)

## Hydrogen 对照与原生协议拆分方案

1. 用固定合成长文本比较两条接口，并按相反顺序发送和复测热缓存。分别记录响应头、首正文和输入缓存量。
2. 复用渠道的上游协议设置。官方 Vertex 端点共用项目定位和模型清单路径，请求与响应转换拆到独立模块。用户侧沿用 Chat Completions 请求、SSE 和用量字段。
3. 用回环夹具验证两种协议切换、长上下文、JSON、SSE、错误与取消。界面沿用上架和保存入口，官方项目新建与首次升级默认 Vertex 原生，手动选择写入渠道配置。

### Hydrogen 实测

开发前复用 Carbon 对照的项目、系统代理和固定中思考档。每轮用相同合成长文本和 1,024 token 输出上限直接请求两个官方接口。表中为首次收到正文的时间。

| 输入与次序 | Chat Completions 首正文 | 原生 SSE 首正文 |
|---|---:|---:|
| 28,732 token，兼容先发 | 3.56 秒，未上报缓存 | 2.03 秒，缓存 92.9% |
| 56,565 token，原生先发 | 1.87 秒，缓存 96.4% | 2.00 秒，未上报缓存 |
| 重复 56,565 token，兼容先发 | 1.36 秒，缓存 96.4% | 1.25 秒，缓存 96.4% |

六次均为 HTTP `200`。前两轮均为先发未上报缓存、后发命中，第三轮双方命中。开发后通过本地网关使用相同合成消息实测 97,017 token 输入，两种方式都返回正文、用量与结束帧。原生先发首正文 3.60 秒，兼容首正文 2.79 秒，两边均未上报缓存。原生 JSON 回复、函数调用及携带思考签名的续轮也通过真实上游。当前样本用来判断接通与短时表现，长尾变化仍待连续对照。 [Hydrogen 开发指南](https://docs.cloud.google.com/gemini-enterprise-agent-platform/models/guides/gemini-4-hydrogen) · [Google 思考签名](https://docs.cloud.google.com/gemini-enterprise-agent-platform/models/thinking/thought-signatures)

两种模式保存到同一 Agent Platform 渠道。SillyTavern 仍发送 Chat Completions，原生模式在网关中转换消息、生成设置和 SSE。回环测试核对相同模型地址、长上下文原文、末帧正文、缓存与思考用量，以及拒绝、断流和取消的台账状态。真实原生接口另通过了角色先开场、随后插入世界书的短对话。界面冒烟覆盖新建及同一渠道切换，注入隐藏选择框的坏样本时触发指定断言。

首轮工作区的 `app/src/app*.js` 分组超预算，其他门禁按原顺序补跑通过。发布候选通过独立检出验证。数据库回归以旧版官方项目的兼容协议起步，覆盖首次升级默认、写入失败和两种选择保存后重新打开同一数据库的结果。

### 客户端模型发现

入口 `/v1/models` 与 `/models` 共用渠道与路由组模型目录。OpenAI 格式包含 `created`，Anthropic SDK 发 `anthropic-version` 时读取自己的列表与单模型格式。Bearer、`x-api-key` 和 PocketTavern 发送的 `x-goog-api-key` 都按同一个网关密钥授权。回环测试在两种上游协议下并发发起三类请求，核对启用模型、分页、模型详情、错误凭据、浏览器 Origin 拒绝，以及请求列表期间无上游调用。 [OpenAI 模型列表](https://developers.openai.com/api/reference/python/resources/models/methods/list) · [Anthropic 模型列表](https://platform.claude.com/docs/en/api/models/list)

可自定义 OpenAI Base URL 的客户端可读通用目录。Claude Code 等 Anthropic 客户端可用 Messages 发请求，固定配置模型的客户端填完整模型 ID。当前 Codex 的自定义 provider 仅接受 `wire_api = "responses"`，模型发现与该生成入口分别验证。 [Codex 配置参考](https://learn.chatgpt.com/docs/config-file/config-reference)

隔离桌面候选实测从旧配置启动默认原生，保存兼容后重启，切回原生后再重启。原生 WebView2 回归通过。OpenAI 和 Anthropic 官方 Python SDK 并发读取真实网关路由的目录，并用完整模型 ID 查询详情。Android 模拟器通过 `adb reverse` 访问同一回环网关，在 PocketTavern 的 Agent Platform 设置页取得并保存 `agent/google/gemini-4-hydrogen`。
