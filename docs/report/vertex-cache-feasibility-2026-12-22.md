# Vertex 显式上下文缓存（Explicit Context Caching）与区域端点可行性实测报告（2026-12-22）

## 1. 测试环境与范围

- **测试渠道**：本机已上架 Agent Platform 渠道（`ch_5c27187a2c0406c1` / 别名 `agent`，`wire=vertex_native`，认证方式 `x-goog-api-key`）
- **测试目的**：
  1. **【P0】** 实测常用 Gemini 模型是否支持通过 API Key 调用 Vertex 原生 `cachedContents` API 创建/复用/续期显式上下文缓存；
  2. **【P1】** 实测多个 Vertex 区域端点（`us-central1`、`us-east1`、`us-west1`、`us-east4`、`us-east5`、`europe-west1`、`europe-west4`、`asia-northeast1`、`asia-southeast1`）对不同模型的可用性分布，以指导区域配置与自动回落 `global` 策略。

---

## 2. 【P0】Vertex 原生 `cachedContents` API 实测结果

构造约 5k tokens 的稳定前缀，依次测试 `POST .../cachedContents`：

| 区域 | API 版本 | 认证方式 | 测试模型 | HTTP 状态 | 上游返回摘要 |
|---|---|---|---|---|---|
| `global` | `v1` | `x-goog-api-key` | `gemini-4-hydrogen` / `gemini-4-neon` / `gemini-4-argon` / `gemini-3.1-pro-preview` / `gemini-3.8-flash` / `gemini-2.5-flash` | **401** | `API keys are not supported by this API. Expected OAuth2 access token or other authentication credentials that assert a principal.` |
| `global` | `v1beta1` | `x-goog-api-key` | 同上 6 个模型 | **401** | 同上（明确要求 OAuth2 / Service Account 身份凭据） |
| `us-central1` | `v1` / `v1beta1` | `x-goog-api-key` | 同上 6 个模型 | **401** | 同上 |
| `asia-southeast1` | `v1` | `x-goog-api-key` | `gemini-4-argon`（该区 `:generateContent` 正常 200） | **401** | 同上 |
| `global` | `v1` | `?key=` 查询参数 | `gemini-4-neon` | **401** | 同上 |
| Vertex Express 路径 | `v1` / `v1beta1` | `x-goog-api-key` | `gemini-4-neon` | **404** | 无此无项目路径资源 |

### P0 结论与工程决策

1. **Vertex 原生 `cachedContents` 资源管理接口不支持 API Key 鉴权**（与 `publishers.google.models.list` 一致，Google 侧强制要求 OAuth2 access token / IAM principal），在当前 Agent Platform（API Key 模式）渠道上全部返回 `HTTP 401`。
2. 因此**不在当前网关中引入注定 401 失败的 API Key 显式缓存创建开关**，避免增加无效 UI 与每次请求额外往返开销；继续保留 `app/core/src/gateway_proto/vertex/request.rs` 中既有的客户端 `extra_body.google.cached_content` / `cachedContent` 原样透传能力（供未来若接入 OAuth2 凭据或外部代理时使用）。
3. 改善长上下文缓存命中的实际有效手段聚焦在：
   - **【P1】区域端点配置 + 按模型自动回落 `global`**（在支持区域部署的模型上消除 `global` 跨副本漂移）；
   - **【P2】前缀稳定度 vs 上游命中率归因可观测性**（一眼区分客户端前缀破坏 vs 上游副本漂移）；
   - **【核对项】关闭可配置 `SAFETY` 过滤提示 + 流式 `usageMetadata` 防覆盖合并**（避免 `SAFETY` 频繁秒拒导致整段热缓存断链，并确保已收到的 `cachedContentTokenCount` 不被后续帧覆盖或丢失）。

---

## 3. 【P1】Vertex 区域端点可用性实测矩阵

使用 `:countTokens`（并对 `asia-southeast1` 的 `gemini-4-argon` 追加实测 `:generateContent`）实测结果：

| 模型 | `global` | `us-central1` | `us-east1` | `us-west1` | `us-east4` | `us-east5` | `europe-west1` | `europe-west4` | `asia-northeast1` | `asia-southeast1` |
|---|---|---|---|---|---|---|---|---|---|---|
| `gemini-4-hydrogen` | **200** | 404 | 404 | 404 | 404 | 404 | 404 | 404 | 404 | 404 |
| `gemini-4-neon` | **200** | 404 | 404 | 404 | 404 | 404 | 404 | 404 | 404 | 404 |
| `gemini-4-argon` | **200** | 404 | 404 | 404 | 404 | 404 | 404 | 404 | 404 | **200**（`:generateContent` **200**） |
| `gemini-4-carbon` | **200** | 404 | 404 | — | — | — | — | 404 | — | 404 |
| `gemini-helium` | **200** | 404 | 404 | — | — | — | — | 404 | — | 404 |
| `gemini-3.1-pro-preview` | **200** | 404 | 404 | 404 | 404 | 404 | 404 | 404 | 404 | 404 |
| `gemini-3.8-flash` | **200** | 404 | 404 | 404 | 404 | 404 | 404 | 404 | **200** | 404 |
| `gemini-3.5-flash` | — | — | — | 404 | 404 | 404 | 404 | — | **200** | **200** |
| `gemini-3-flash-preview` | **200** | 404 | 404 | — | — | — | — | 404 | — | 404 |
| `gemini-2.5-pro` / `flash` | 404 | 404 | 404 | — | — | — | — | 404 | — | 404 |

### P1 关键发现

- **不同模型开放的区域完全不同**：例如当前项目下 `gemini-4-argon` 在 `asia-southeast1` 可直接推理（200），`gemini-3.8-flash` 在 `asia-northeast1` 可用（200），`gemini-3.5-flash` 在 `asia-northeast1` 与 `asia-southeast1` 均可用（200），而 `gemini-4-hydrogen`、`gemini-4-neon`、`gemini-3.1-pro-preview`、`gemini-4-carbon`、`gemini-helium` 仅在 `global` 开放（区域端点一律 404）。
- 因此区域端点必须支持**渠道级优先区域配置 + 按 `(channel_id, location, model)` 遇 404 自动无感回落 `global` 并带 TTL 缓存**，同时模型探测需兼顾 `global` 补查，避免配置区域后隐藏仅在 `global` 开放的模型。
