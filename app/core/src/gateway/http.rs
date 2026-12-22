#[cfg(test)]
use axum::body::Body;
use axum::{
    body::Bytes,
    extract::{ConnectInfo, DefaultBodyLimit, State},
    http::{header, HeaderMap, HeaderName, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
mod anthropic;
mod dispatch;
mod json_sse;
mod responses;
mod upstream;
mod agent_ua;
mod agent_models;
mod model_catalog;
pub(crate) mod prefix_cache_diag;
pub(crate) mod vertex_region;
#[cfg(test)]
mod vertex_tests;
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    net::SocketAddr,
    str::FromStr,
    time::{Duration, Instant},
};
use crate::gateway_proto::{
    error::{openai_error_value, parse_upstream_error_summary, redact_known, redact_secrets},
    request::{apply_400_repairs, repairable_params_on_400},
    sources::{
        build_upstream_headers, effective_vertex_base_url, host_of_url, vertex_global_fallback_url,
        vertex_url_location, GEMINI_AISTUDIO_MODELS_URL,
    },
    stream::{extract_usage_details, StreamStats},
    thinking::{normalize_non_stream_response, summarize_non_stream_tools},
    GatewaySourceKind, OpenAiWire,
};

use crate::gateway::{lock, model_id, peer_allowed, Gateway, Published};

const MAX_GEMINI_MODEL_PAGES: usize = 5;
const MODELS_TIMEOUT_SECS: u64 = 25;
const CHAT_TIMEOUT_SECS: u64 = 300;
/// 流式请求等待上游首响头超时（不含后续正文传输）。
pub(super) const STREAM_HEAD_TIMEOUT_SECS: u64 = 300;
/// 流式请求相邻分片最大空闲时间（持续有字节到达即重置）。
pub(super) const STREAM_CHUNK_IDLE_TIMEOUT_SECS: u64 = 120;
/// 流式请求最长总时长兜底（15 分钟，防止上游死循环永不结束）。
pub(super) const STREAM_MAX_DURATION_SECS: u64 = 900;

#[derive(Clone, Copy, Debug)]
pub(super) struct StreamTimeouts {
    pub chunk_idle: Duration,
    pub max_total: Duration,
}

impl Default for StreamTimeouts {
    fn default() -> Self {
        Self {
            chunk_idle: Duration::from_secs(STREAM_CHUNK_IDLE_TIMEOUT_SECS),
            max_total: Duration::from_secs(STREAM_MAX_DURATION_SECS),
        }
    }
}

pub(super) enum NextChunk<T, E> {
    Item(T),
    Eof,
    TransportError(E),
    IdleTimeout,
    TotalTimeout,
}

/// 读取流式下一分片：每次收到字节自动重置空闲计时，同时受最长总时长兜底约束。
pub(super) async fn next_stream_chunk<S, T, E>(
    stream: &mut S,
    started: Instant,
    timeouts: StreamTimeouts,
) -> NextChunk<T, E>
where
    S: futures::Stream<Item = Result<T, E>> + Unpin,
{
    let Some(remaining) = timeouts.max_total.checked_sub(started.elapsed()) else {
        return NextChunk::TotalTimeout;
    };
    if remaining.is_zero() {
        return NextChunk::TotalTimeout;
    }
    let hit_total = remaining < timeouts.chunk_idle;
    let wait = if hit_total {
        remaining
    } else {
        timeouts.chunk_idle
    };
    match tokio::time::timeout(wait, stream.next()).await {
        Ok(Some(Ok(chunk))) => NextChunk::Item(chunk),
        Ok(Some(Err(err))) => NextChunk::TransportError(err),
        Ok(None) => NextChunk::Eof,
        Err(_) if hit_total => NextChunk::TotalTimeout,
        Err(_) => NextChunk::IdleTimeout,
    }
}

pub(super) fn stream_timeout_error_frames(message: &str) -> Vec<String> {
    let err = openai_error_value(
        message,
        "upstream_incomplete_stream",
        Some("incomplete_stream"),
        None,
    );
    vec![format!("data: {err}\n\n"), "data: [DONE]\n\n".to_string()]
}

pub(crate) use self::agent_ua::REQ_AGENT;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GatewayDiagEntry {
    pub id: u64,
    pub timestamp: i64,
    pub channel_id: String,
    pub channel_alias: String,
    pub source: String,
    pub model: String,
    #[serde(default)]
    pub upstream_model: Option<String>,
    #[serde(default)]
    pub masked_count: usize,
    #[serde(default)]
    pub protocol: String,
    pub stream: bool,
    pub status: u16,
    pub latency_ms: u64,
    #[serde(default)]
    pub first_byte_ms: Option<u64>,
    #[serde(default)]
    pub frame_count: usize,
    pub transforms: Vec<String>,
    pub thinking_chars: usize,
    pub content_chars: usize,
    #[serde(default)]
    pub refusal_chars: usize,
    #[serde(default)]
    pub tool_call_count: usize,
    #[serde(default)]
    pub tool_call_chars: usize,
    pub finish_reason: Option<String>,
    #[serde(default)]
    pub prompt_tokens: Option<u64>,
    #[serde(default)]
    pub cached_prompt_tokens: Option<u64>,
    #[serde(default)]
    pub cache_creation_tokens: Option<u64>,
    #[serde(default)]
    pub completion_tokens: Option<u64>,
    #[serde(default)]
    pub reasoning_tokens: Option<u64>,
    #[serde(default)]
    pub estimated_cost_cny: Option<f64>,
    #[serde(default)]
    pub prefix_stable_pct: Option<f64>,
    #[serde(default)]
    pub prefix_first_diff: Option<String>,
    #[serde(default)]
    pub cache_attribution: Option<String>,
    #[serde(default)]
    pub diag_note: Option<String>,
    pub error: Option<String>,
    /// 入站 User-Agent 归因（仅展示，不作鉴权；UA 可伪造）
    #[serde(default)]
    pub agent: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelFetchResult {
    pub fetched: Vec<String>,
    pub host: String,
    pub probe_note: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatTestResult {
    pub ok: bool,
    pub status: u16,
    pub latency_ms: u64,
    pub first_byte_ms: Option<u64>,
    pub frame_count: usize,
    pub requested_model: String,
    pub upstream_model: String,
    pub thinking: String,
    pub content: String,
    pub refusal_chars: usize,
    pub tool_call_count: usize,
    pub tool_call_chars: usize,
    pub finish_reason: Option<String>,
    pub transforms: Vec<String>,
    pub prompt_tokens: Option<u64>,
    pub completion_tokens: Option<u64>,
    pub diag_note: Option<String>,
    pub error: Option<String>,
}

pub fn build_router(g: Gateway) -> Router {
    Router::new()
        .route("/healthz", get(healthz))
        .route("/v1/models", get(model_catalog::list_models))
        .route("/v1/models/{*id}", get(model_catalog::get_model))
        .route("/v1/chat/completions", post(chat))
        .route("/v1/messages", post(anthropic::messages))
        .route("/v1/messages/count_tokens", post(anthropic::count_tokens))
        // 兼容未在 custom_url 末尾填写 `/v1` 的客户端（例如直接填 http://host:18771）
        .route("/models", get(model_catalog::list_models))
        .route("/models/{*id}", get(model_catalog::get_model))
        .route("/chat/completions", post(chat))
        .route("/messages", post(anthropic::messages))
        .route("/messages/count_tokens", post(anthropic::count_tokens))
        .layer(DefaultBodyLimit::max(8 * 1024 * 1024))
        .layer(axum::middleware::from_fn(self::agent_ua::agent_layer))
        .with_state(g)
}

pub fn json_error(
    status: StatusCode,
    msg: &str,
    err_type: &str,
    code: Option<&str>,
    param: Option<&str>,
) -> Response {
    (status, Json(openai_error_value(msg, err_type, code, param))).into_response()
}

pub fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

async fn healthz(
    State(g): State<Gateway>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Response {
    if headers.contains_key(header::ORIGIN) {
        return json_error(StatusCode::UNAUTHORIZED, "禁止浏览器跨域访问", "gateway_error", None, None);
    }
    if !peer_allowed(peer, &lock(&g.inner).settings) {
        return json_error(StatusCode::FORBIDDEN, "仅允许本机或局域网访问", "gateway_error", None, None);
    }
    Json(json!({ "ok": true, "running": true })).into_response()
}

async fn chat(
    State(g): State<Gateway>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let settings = g.access_settings();
    if !peer_allowed(peer, &settings) {
        return json_error(StatusCode::FORBIDDEN, "仅允许本机或局域网访问", "gateway_error", None, None);
    }
    if !g.is_authorized(&headers, &settings).await {
        return json_error(StatusCode::UNAUTHORIZED, "网关密钥无效", "gateway_error", None, None);
    }
    let is_json = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|s| {
            s.split(';')
                .next()
                .unwrap_or("")
                .trim()
                .eq_ignore_ascii_case("application/json")
        })
        .unwrap_or(false);
    if !is_json {
        return json_error(StatusCode::UNSUPPORTED_MEDIA_TYPE, "需要 application/json", "invalid_request_error", None, None);
    }
    let data: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(_) => return json_error(StatusCode::BAD_REQUEST, "请求必须是 JSON", "invalid_request_error", None, None),
    };
    let requested_model = match data.get("model").and_then(Value::as_str) {
        Some(s) if !s.trim().is_empty() => s.trim().to_string(),
        _ => {
            return json_error(
                StatusCode::BAD_REQUEST,
                "缺少 model",
                "invalid_request_error",
                Some("missing_model"),
                Some("model"),
            )
        }
    };

    dispatch::handle_openai_chat(&g, &headers, data, &requested_model).await
}

async fn load_upstream_key(g: &Gateway, channel: &Published) -> Result<Option<String>, String> {
    if channel.no_upstream_key && channel.kind() == GatewaySourceKind::OpenAiCompat {
        return Ok(None);
    }
    let vid = channel.vault_id.clone();
    if vid.trim().is_empty() {
        return Err("未关联密钥箱条目".into());
    }
    let credentials = g.credentials.clone();
    match tokio::task::spawn_blocking(move || credentials.get(&vid)).await {
        Ok(Ok(Some(k))) if !k.trim().is_empty() => Ok(Some(k)),
        _ => Err("上游密钥不可用（请在密钥箱确认已填写密钥）".into()),
    }
}

fn apply_headers(
    mut builder: reqwest::RequestBuilder,
    hdrs: &[(String, String)],
) -> Result<reqwest::RequestBuilder, String> {
    for (k, v) in hdrs {
        let name = HeaderName::from_str(k).map_err(|_| format!("请求头名称无效：{k}"))?;
        let val = HeaderValue::from_str(v).map_err(|_| format!("请求头 {k} 包含非法字符"))?;
        builder = builder.header(name, val);
    }
    Ok(builder)
}

enum UpstreamReady {
    Ok {
        resp: reqwest::Response,
        transforms: Vec<String>,
        requested_stream: bool,
        include_usage: bool,
        expected_choices: Option<u64>,
        sensitive: Vec<String>,
        prefix_cmp: prefix_cache_diag::PrefixComparison,
    },
    Err {
        status: StatusCode,
        message: String,
        code: Option<String>,
        retry_after: Option<HeaderValue>,
        transforms: Vec<String>,
        prefix_cmp: prefix_cache_diag::PrefixComparison,
    },
}

async fn send_upstream_with_repair(
    g: &Gateway,
    channel: &Published,
    upstream_model: &str,
    mut data: Value,
    track_prefix: bool,
) -> UpstreamReady {
    let kind = channel.kind();
    let api_key = match load_upstream_key(g, channel).await {
        Ok(k) => k,
        Err(msg) => {
            return UpstreamReady::Err {
                status: StatusCode::SERVICE_UNAVAILABLE,
                message: msg,
                code: Some("missing_upstream_key".into()),
                retry_after: None,
                transforms: vec![],
                prefix_cmp: Default::default(),
            };
        }
    };
    let sensitive = responses::sensitive_values(api_key.as_deref(), &channel.custom_headers);
    let hdrs = match build_upstream_headers(kind, api_key.as_deref(), &channel.custom_headers) {
        Ok(h) => h,
        Err(msg) => {
            return UpstreamReady::Err {
                status: StatusCode::BAD_REQUEST,
                message: redact_known(&msg, &sensitive),
                code: Some("invalid_upstream_header".into()),
                retry_after: None,
                transforms: vec![],
                prefix_cmp: Default::default(),
            };
        }
    };
    let client = match g.clients.client_async(channel.system_proxy).await {
        Ok(c) => c,
        Err(_) => {
            return UpstreamReady::Err {
                status: StatusCode::BAD_GATEWAY,
                message: "无法初始化上游代理连接".into(),
                code: Some("proxy_init_failed".into()),
                retry_after: None,
                transforms: vec![],
                prefix_cmp: Default::default(),
            };
        }
    };

    data["model"] = Value::String(upstream_model.to_string());
    let requested_stream = data.get("stream").and_then(Value::as_bool).unwrap_or(false);
    let include_usage = data.pointer("/stream_options/include_usage") == Some(&Value::Bool(true));
    let mut expected_choices = data.get("n").and_then(Value::as_u64);
    let wire = channel.wire;

    let preferred_base = if kind == GatewaySourceKind::AgentPlatform {
        effective_vertex_base_url(&channel.base_url, &channel.vertex_location)
    } else {
        channel.base_url.clone()
    };
    let mut region_note: Option<String> = None;
    let mut fallback_global: Option<(String, String)> = None;
    let active_base = if kind == GatewaySourceKind::AgentPlatform {
        if let (Some(loc), Some(global_base)) = (
            vertex_url_location(&preferred_base),
            vertex_global_fallback_url(&preferred_base),
        ) {
            let now = now_unix();
            let cached_global_only = lock(&g.inner)
                .vertex_region_fallbacks
                .is_global_only(&channel.channel_id, &loc, upstream_model, now);
            if cached_global_only {
                region_note = Some(format!("region:global(fallback-from-{loc})"));
                global_base
            } else {
                region_note = Some(format!("region:{loc}"));
                fallback_global = Some((loc, global_base));
                preferred_base
            }
        } else {
            preferred_base
        }
    } else {
        preferred_base
    };

    let (mut url, mut transforms) = match upstream::prepare_request_with_base(
        channel,
        &active_base,
        upstream_model,
        requested_stream,
        &mut data,
    ) {
        Ok(prepared) => prepared,
        Err(message) => return UpstreamReady::Err {
            status: StatusCode::BAD_REQUEST,
            message: redact_known(&message, &sensitive),
            code: Some(if wire == OpenAiWire::VertexNative { "vertex_conversion" } else { "responses_conversion" }.into()),
            retry_after: None,
            transforms: vec![],
            prefix_cmp: Default::default(),
        },
    };
    if let Some(note) = region_note {
        transforms.push(note);
    }
    if transforms.iter().any(|t| t == "strip:n") {
        expected_choices = None;
    }
    let prefix_cmp = if track_prefix {
        lock(&g.inner)
            .prefix_tracker
            .observe(&channel.channel_id, upstream_model, wire, &data, now_unix())
    } else {
        Default::default()
    };

    let mut repairs = 0u8;
    loop {
        // 非流式保持 300s 总超时；流式不挂 reqwest 总超时，改为仅约束等待首响头，避免误杀活跃长思考流。
        let base_req = if requested_stream {
            client.post(&url)
        } else {
            client.post(&url).timeout(Duration::from_secs(CHAT_TIMEOUT_SECS))
        };
        let req = match apply_headers(base_req, &hdrs) {
            Ok(b) => b.json(&data),
            Err(msg) => {
                return UpstreamReady::Err {
                    status: StatusCode::BAD_REQUEST,
                    message: redact_known(&msg, &sensitive),
                    code: Some("invalid_upstream_header".into()),
                    retry_after: None,
                    transforms,
                    prefix_cmp,
                };
            }
        };
        let send_res = if requested_stream {
            match tokio::time::timeout(Duration::from_secs(STREAM_HEAD_TIMEOUT_SECS), req.send()).await {
                Ok(res) => res.map_err(|e| (e.is_timeout(), e.to_string())),
                Err(_) => Err((true, "等待上游首响超时".to_string())),
            }
        } else {
            req.send().await.map_err(|e| (e.is_timeout(), e.to_string()))
        };
        let upstream = match send_res {
            Ok(r) => r,
            Err((is_timeout, detail)) => {
                let (status, code, msg) = classify_upstream_send_error(is_timeout, &detail);
                return UpstreamReady::Err {
                    status,
                    message: redact_known(&msg, &sensitive),
                    code: Some(code.into()),
                    retry_after: None,
                    transforms,
                    prefix_cmp,
                };
            }
        };
        let status = upstream.status();
        if status.is_success() {
            return UpstreamReady::Ok {
                resp: upstream,
                transforms,
                requested_stream,
                include_usage,
                expected_choices,
                sensitive,
                prefix_cmp,
            };
        }

        if status == StatusCode::NOT_FOUND {
            if let Some((from_loc, global_base)) = fallback_global.take() {
                if let Ok(global_url) = wire.request_url(&global_base, upstream_model, requested_stream) {
                    lock(&g.inner).vertex_region_fallbacks.mark_global_only(
                        &channel.channel_id,
                        &from_loc,
                        upstream_model,
                        now_unix(),
                    );
                    transforms.push(format!("fallback:location({from_loc}->global)"));
                    url = global_url;
                    continue;
                }
            }
        }

        let retry_after = upstream.headers().get(header::RETRY_AFTER).cloned()
            .and_then(|v| v.to_str().ok().and_then(|s| HeaderValue::from_str(&redact_known(s, &sensitive)).ok()));
        let err_body = match tokio::time::timeout(
            Duration::from_secs(CHAT_TIMEOUT_SECS),
            responses::read_error_body(upstream, &sensitive),
        )
        .await
        {
            Ok(Ok(body)) => body,
            Ok(Err(message)) => return UpstreamReady::Err {
                status: StatusCode::BAD_GATEWAY, message,
                code: Some("gateway_protocol".into()), retry_after: None, transforms, prefix_cmp,
            },
            Err(_) => return UpstreamReady::Err {
                status: StatusCode::GATEWAY_TIMEOUT,
                message: "读取上游错误响应超时".into(),
                code: Some("upstream_timeout".into()),
                retry_after: None,
                transforms,
                prefix_cmp,
            },
        };
        if status == StatusCode::BAD_REQUEST && repairs < 1 {
            if let Some(params) = repairable_params_on_400(kind, &err_body) {
                let params = upstream::repair_paths(wire, params, &transforms);
                let removed = apply_400_repairs(&mut data, &params);
                if !removed.is_empty() {
                    for r in removed {
                        transforms.push(format!("repair_400:{r}"));
                    }
                    repairs += 1;
                    continue;
                }
            }
        }
        let (msg, code) = parse_upstream_error_summary(status.as_u16(), &err_body);
        return UpstreamReady::Err {
            status,
            message: msg,
            code,
            retry_after,
            transforms,
            prefix_cmp,
        };
    }
}

fn infer_zero_output_note(
    status: u16,
    thinking_chars: usize,
    content_chars: usize,
    refusal_chars: usize,
    tool_call_count: usize,
    frame_count: usize,
    finish_reason: Option<&str>,
    stats_note: Option<&str>,
    error: Option<&str>,
) -> Option<String> {
    if let Some(note) = stats_note {
        return Some(redact_secrets(note));
    }
    if error.is_some() || status >= 400 {
        return None;
    }
    if content_chars == 0 && refusal_chars == 0 && tool_call_count == 0 {
        if thinking_chars > 0 {
            let reason = match finish_reason {
                Some("length") => "（达到输出上限）",
                _ => "",
            };
            return Some(format!("上游只返回了推理，未返回最终答复{reason}"));
        }
        return Some(match finish_reason {
            Some(fr) => format!("上游已结束（finish_reason={fr}，{frame_count} 帧），未返回文本或工具调用"),
            None if frame_count == 0 => "上游未返回任何有效数据帧".to_string(),
            None => format!("上游返回 {frame_count} 帧，但未解析出文本或工具调用"),
        });
    }
    None
}

fn record_error_diag(
    g: &Gateway,
    channel: &Published,
    requested_model: &str,
    upstream_model: Option<String>,
    masked_count: usize,
    protocol: &str,
    stream: bool,
    status: u16,
    started: Instant,
    first_byte_ms: Option<u64>,
    transforms: Vec<String>,
    prefix_stable_pct: Option<f64>,
    prefix_first_diff: Option<String>,
    message: &str,
) {
    g.record_diag(GatewayDiagEntry {
        id: 0,
        agent: None,
        timestamp: now_unix(),
        channel_id: channel.channel_id.clone(),
        channel_alias: channel.alias.clone(),
        source: channel.kind().as_str().to_string(),
        model: requested_model.to_string(),
        upstream_model,
        masked_count,
        protocol: protocol.to_string(),
        stream,
        status,
        latency_ms: started.elapsed().as_millis() as u64,
        first_byte_ms,
        frame_count: 0,
        transforms,
        thinking_chars: 0,
        content_chars: 0,
        refusal_chars: 0,
        tool_call_count: 0,
        tool_call_chars: 0,
        finish_reason: None,
        prompt_tokens: None,
        cached_prompt_tokens: None,
        cache_creation_tokens: None,
        completion_tokens: None,
        reasoning_tokens: None,
        estimated_cost_cny: None,
        prefix_stable_pct,
        prefix_first_diff,
        cache_attribution: None,
        diag_note: None,
        error: Some(redact_secrets(message)),
    });
}

pub(super) fn record_stream_diag_with_ctx(
    g: &Gateway,
    agent: Option<String>,
    channel: &Published,
    requested_model: &str,
    upstream_model: Option<String>,
    masked_count: usize,
    protocol: &str,
    transforms: &[String],
    started: Instant,
    first_byte_ms: Option<u64>,
    prefix_stable_pct: Option<f64>,
    prefix_first_diff: Option<String>,
    stats: &StreamStats,
    err_note: Option<String>,
) {
    let status = if err_note.is_some() { 502 } else { 200 };
    let error = err_note.map(|e| redact_secrets(&e));
    let diag_note = infer_zero_output_note(
        status,
        stats.thinking_chars,
        stats.content_chars,
        stats.refusal_chars,
        stats.tool_call_count,
        stats.frame_count,
        stats.finish_reason.as_deref(),
        stats.diagnostic_note.as_deref(),
        error.as_deref(),
    );
    g.record_diag(GatewayDiagEntry {
        id: 0,
        agent,
        timestamp: now_unix(),
        channel_id: channel.channel_id.clone(),
        channel_alias: channel.alias.clone(),
        source: channel.kind().as_str().to_string(),
        model: requested_model.to_string(),
        upstream_model,
        masked_count,
        protocol: protocol.to_string(),
        stream: true,
        status,
        latency_ms: started.elapsed().as_millis() as u64,
        first_byte_ms,
        frame_count: stats.frame_count,
        transforms: transforms.to_vec(),
        thinking_chars: stats.thinking_chars,
        content_chars: stats.content_chars,
        refusal_chars: stats.refusal_chars,
        tool_call_count: stats.tool_call_count,
        tool_call_chars: stats.tool_call_chars,
        finish_reason: stats.finish_reason.clone(),
        prompt_tokens: stats.prompt_tokens,
        cached_prompt_tokens: stats.cached_prompt_tokens,
        cache_creation_tokens: stats.cache_creation_tokens,
        completion_tokens: stats.completion_tokens,
        reasoning_tokens: stats.reasoning_tokens,
        estimated_cost_cny: None,
        prefix_stable_pct,
        prefix_first_diff,
        cache_attribution: None,
        diag_note,
        error,
    });
}

pub async fn run_test_chat(
    g: &Gateway,
    channel: Published,
    upstream_model: String,
    prompt: String,
    stream: bool,
    include_reasoning: bool,
    reasoning_effort: Option<String>,
) -> ChatTestResult {
    let started = Instant::now();
    let requested_model = model_id(&channel, &upstream_model);
    let mut guard = responses::DiagnosticGuard::new(g, &channel, &requested_model, stream, started);
    let mut body = json!({
        "messages": [{ "role": "user", "content": prompt }],
        "stream": stream,
        "max_tokens": 512,
        "include_reasoning": include_reasoning,
    });
    if let Some(eff) = reasoning_effort.filter(|s| !s.trim().is_empty()) {
        body["reasoning_effort"] = Value::String(eff);
    }
    if stream && channel.wire == OpenAiWire::Responses {
        body["stream_options"] = json!({"include_usage":true});
    }

    match send_upstream_with_repair(g, &channel, &upstream_model, body, false).await {
        UpstreamReady::Err {
            status,
            message,
            transforms,
            ..
        } => {
            guard.finish_error(status.as_u16(), transforms.clone(), &message);
            ChatTestResult {
                ok: false,
                status: status.as_u16(),
                latency_ms: started.elapsed().as_millis() as u64,
                first_byte_ms: None,
                frame_count: 0,
                requested_model,
                upstream_model,
                thinking: String::new(),
                content: String::new(),
                refusal_chars: 0,
                tool_call_count: 0,
                tool_call_chars: 0,
                finish_reason: None,
                transforms,
                prompt_tokens: None,
                completion_tokens: None,
                diag_note: None,
                error: Some(message),
            }
        }
        UpstreamReady::Ok {
            resp,
            transforms,
            requested_stream,
            include_usage,
            expected_choices,
            sensitive,
            ..
        } => {
            let status = resp.status().as_u16();
            let is_sse = responses::upstream_is_sse(resp.headers(), requested_stream);
            guard.update(&transforms, is_sse);
            if is_sse {
                let mut normalizer = responses::ChatSse::new(
                    &requested_model, channel.thinking_mode, channel.wire, include_usage,
                ).with_expected_choices(expected_choices).with_sensitive_values(sensitive.clone());
                let mut thinking = String::new();
                let mut content = String::new();
                let mut error_msg: Option<String> = None;
                let mut first_byte_ms: Option<u64> = None;
                let mut frames_text = Vec::new();
                let mut bytes_stream = Box::pin(resp.bytes_stream());
                let timeouts = StreamTimeouts::default();
                loop {
                    match next_stream_chunk(&mut bytes_stream, started, timeouts).await {
                        NextChunk::Item(chunk) => {
                            if first_byte_ms.is_none() && !chunk.is_empty() {
                                first_byte_ms = Some(started.elapsed().as_millis() as u64);
                            }
                            frames_text.extend(normalizer.push_bytes(&chunk));
                            guard.observe(normalizer.stats(), !chunk.is_empty());
                            if normalizer.is_terminal() {
                                break;
                            }
                        }
                        NextChunk::TransportError(e) => {
                            error_msg = Some(redact_known(&format!("读取流失败：{e}"), &sensitive));
                            break;
                        }
                        NextChunk::IdleTimeout => {
                            error_msg = Some(format!(
                                "流式传输空闲超时（超过 {} 秒未收到新数据）",
                                timeouts.chunk_idle.as_secs()
                            ));
                            break;
                        }
                        NextChunk::TotalTimeout => {
                            error_msg = Some(format!(
                                "流式传输超过最长时限（{} 分钟）",
                                timeouts.max_total.as_secs() / 60
                            ));
                            break;
                        }
                        NextChunk::Eof => break,
                    }
                }
                frames_text.extend(normalizer.finish());
                for frame in frames_text {
                    if let Some(json_str) = frame.strip_prefix("data: ") {
                        let payload = json_str.trim();
                        if payload == "[DONE]" {
                            continue;
                        }
                        if let Ok(v) = serde_json::from_str::<Value>(payload) {
                            if let Some(msg) = v
                                .pointer("/error/message")
                                .and_then(Value::as_str)
                            {
                                error_msg = Some(msg.to_string());
                            }
                            if let Some(delta) = v.pointer("/choices/0/delta") {
                                if let Some(rc) = delta.get("reasoning_content").and_then(Value::as_str) {
                                    thinking.push_str(rc);
                                }
                                if let Some(c) = delta.get("content").and_then(Value::as_str) {
                                    content.push_str(c);
                                }
                            }
                        }
                    }
                }
                let stats = normalizer.stats();
                let ok = error_msg.is_none() && stats.completed_cleanly;
                let final_error = error_msg.or_else(|| {
                    (!ok).then(|| {
                        stats
                            .diagnostic_note
                            .clone()
                            .unwrap_or_else(|| "上游流式未正常完成".into())
                    })
                });
                let diag_note = infer_zero_output_note(
                    if ok { status } else { 502 },
                    stats.thinking_chars,
                    stats.content_chars,
                    stats.refusal_chars,
                    stats.tool_call_count,
                    stats.frame_count,
                    stats.finish_reason.as_deref(),
                    stats.diagnostic_note.as_deref(),
                    final_error.as_deref(),
                );
                guard.finish_stream(stats, final_error.clone());
                ChatTestResult {
                    ok: ok && (stats.content_chars > 0 || stats.refusal_chars > 0 || stats.tool_call_count > 0),
                    status: if ok { status } else { 502 },
                    latency_ms: started.elapsed().as_millis() as u64,
                    first_byte_ms,
                    frame_count: stats.frame_count,
                    requested_model,
                    upstream_model,
                    thinking,
                    content,
                    refusal_chars: stats.refusal_chars,
                    tool_call_count: stats.tool_call_count,
                    tool_call_chars: stats.tool_call_chars,
                    finish_reason: stats.finish_reason.clone(),
                    transforms,
                    prompt_tokens: stats.prompt_tokens,
                    completion_tokens: stats.completion_tokens,
                    diag_note,
                    error: final_error,
                }
            } else {
                let mut val = match responses::read_chat_json(resp, channel.wire, &requested_model, &sensitive, &mut guard).await {
                    Ok(v) => v,
                    Err(msg) => {
                        guard.finish_error(502, transforms.clone(), &msg);
                        return ChatTestResult {
                            ok: false,
                            status: 502,
                            latency_ms: started.elapsed().as_millis() as u64,
                            first_byte_ms: guard.first_byte_ms,
                            frame_count: 0,
                            requested_model,
                            upstream_model,
                            thinking: String::new(),
                            content: String::new(),
                            refusal_chars: 0,
                            tool_call_count: 0,
                            tool_call_chars: 0,
                            finish_reason: None,
                            transforms,
                            prompt_tokens: None,
                            completion_tokens: None,
                            diag_note: None,
                            error: Some(msg),
                        };
                    }
                };
                let first_byte_ms = guard.first_byte_ms;
                let (tc, cc) = normalize_non_stream_response(
                    &mut val,
                    &requested_model,
                    channel.thinking_mode,
                );
                let (tool_call_count, tool_call_chars) = summarize_non_stream_tools(&val);
                let refusal_chars = responses::refusal_chars(&val);
                let msg = val.pointer("/choices/0/message").cloned().unwrap_or(Value::Null);
                let thinking = msg
                    .get("reasoning_content")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let content = msg
                    .get("content")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let finish_reason = val
                    .pointer("/choices/0/finish_reason")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                let usage = extract_usage_details(&val["usage"]);
                let prompt_tokens = usage.prompt_tokens;
                let completion_tokens = usage.completion_tokens;
                let frame_count = val
                    .get("choices")
                    .and_then(Value::as_array)
                    .map(|a| usize::from(!a.is_empty()))
                    .unwrap_or(0);
                let refusal_note = responses::refusal_diag_note(&val);
                let diag_note = infer_zero_output_note(
                    status,
                    tc,
                    cc,
                    refusal_chars,
                    tool_call_count,
                    frame_count,
                    finish_reason.as_deref(),
                    refusal_note.as_deref(),
                    None,
                );
                g.record_diag(GatewayDiagEntry {
                    id: 0,
                    agent: None,
                    timestamp: now_unix(),
                    channel_id: channel.channel_id.clone(),
                    channel_alias: channel.alias.clone(),
                    source: channel.kind().as_str().to_string(),
                    model: requested_model.clone(),
                    upstream_model: Some(upstream_model.clone()),
                    protocol: "openai_chat".into(),
                    stream: false,
                    status,
                    latency_ms: started.elapsed().as_millis() as u64,
                    first_byte_ms,
                    frame_count,
                    transforms: transforms.clone(),
                    thinking_chars: tc,
                    content_chars: cc,
                    refusal_chars,
                    tool_call_count,
                    tool_call_chars,
                    finish_reason: finish_reason.clone(),
                    prompt_tokens,
                    cached_prompt_tokens: usage.cached_prompt_tokens,
                    cache_creation_tokens: usage.cache_creation_tokens,
                    completion_tokens,
                    reasoning_tokens: usage.reasoning_tokens,
                    diag_note: diag_note.clone(),
                    error: None,
                    ..Default::default()
                });
                guard.disarm();
                ChatTestResult {
                    ok: cc > 0 || refusal_chars > 0 || tool_call_count > 0,
                    status,
                    latency_ms: started.elapsed().as_millis() as u64,
                    first_byte_ms,
                    frame_count,
                    requested_model,
                    upstream_model,
                    thinking,
                    content,
                    refusal_chars,
                    tool_call_count,
                    tool_call_chars,
                    finish_reason,
                    transforms,
                    prompt_tokens,
                    completion_tokens,
                    diag_note,
                    error: None,
                }
            }
        }
    }
}

pub async fn fetch_configured_models(
    client: &reqwest::Client,
    channel: &Published,
    api_key: Option<&str>,
) -> Result<ModelFetchResult, String> {
    let kind = channel.kind();
    if channel.wire == OpenAiWire::Responses && !channel.manual_models.is_empty() {
        let sensitive = responses::sensitive_values(api_key, &channel.custom_headers);
        build_upstream_headers(kind, api_key, &channel.custom_headers)
            .map_err(|e| redact_known(&e, &sensitive))?;
        return Ok(ModelFetchResult {
            fetched: vec![],
            host: host_of_url(&channel.base_url),
            probe_note: Some("使用手动模型，请通过「测连通」验证 Responses 接口".into()),
        });
    }
    let effective_base = if kind == GatewaySourceKind::AgentPlatform {
        effective_vertex_base_url(&channel.base_url, &channel.vertex_location)
    } else {
        channel.base_url.clone()
    };
    fetch_channel_models(client, kind, &effective_base, api_key, &channel.custom_headers).await
}

pub async fn fetch_channel_models(
    client: &reqwest::Client,
    kind: GatewaySourceKind,
    base_url: &str,
    api_key: Option<&str>,
    custom_headers: &BTreeMap<String, String>,
) -> Result<ModelFetchResult, String> {
    let host = host_of_url(base_url);
    let sensitive = responses::sensitive_values(api_key, custom_headers);
    match kind {
        GatewaySourceKind::AgentPlatform => {
            agent_models::fetch_agent_platform_models(
                client,
                base_url,
                api_key,
                custom_headers,
                host,
                &sensitive,
            )
            .await
        }
        GatewaySourceKind::GeminiAiStudio => {
            let is_official = host == "generativelanguage.googleapis.com";
            if is_official {
                let key = api_key
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| "Gemini AI Studio 密钥为空".to_string())?;
                let mut ids = Vec::new();
                let mut page_token: Option<String> = None;
                for _ in 0..MAX_GEMINI_MODEL_PAGES {
                    let url = match &page_token {
                        Some(tok) => format!("{GEMINI_AISTUDIO_MODELS_URL}&pageToken={tok}"),
                        None => GEMINI_AISTUDIO_MODELS_URL.to_string(),
                    };
                    let res = client
                        .get(&url)
                        .header("x-goog-api-key", key)
                        .timeout(Duration::from_secs(MODELS_TIMEOUT_SECS))
                        .send()
                        .await
                        .map_err(|e| redact_known(&format!("读取 Gemini 模型列表失败：{e}"), &sensitive))?;
                    let status = res.status();
                    if !status.is_success() {
                        let txt = responses::read_error_body(res, &sensitive).await?;
                        let (summary, _) = parse_upstream_error_summary(status.as_u16(), &txt);
                        return Err(summary);
                    }
                    let bytes = responses::read_body_capped(res, &sensitive).await?;
                    let body: Value = serde_json::from_slice(&bytes).map_err(|_| "Gemini 返回格式异常".to_string())?;
                    for item in body.get("models").and_then(Value::as_array).into_iter().flatten() {
                        let supports_gen = item
                            .get("supportedGenerationMethods")
                            .and_then(Value::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(Value::as_str)
                                    .any(|m| m == "generateContent")
                            })
                            .unwrap_or(false);
                        if supports_gen {
                            if let Some(name) = item.get("name").and_then(Value::as_str) {
                                ids.push(name.strip_prefix("models/").unwrap_or(name).to_string());
                            }
                        }
                    }
                    page_token = body
                        .get("nextPageToken")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string);
                    if page_token.is_none() {
                        break;
                    }
                }
                Ok(ModelFetchResult {
                    fetched: dedupe_nonempty(ids),
                    host,
                    probe_note: None,
                })
            } else {
                fetch_openai_models(client, kind, base_url, api_key, custom_headers, host).await
            }
        }
        GatewaySourceKind::OpenAiCompat => {
            fetch_openai_models(client, kind, base_url, api_key, custom_headers, host).await
        }
    }
}

async fn fetch_openai_models(
    client: &reqwest::Client,
    kind: GatewaySourceKind,
    base_url: &str,
    api_key: Option<&str>,
    custom_headers: &BTreeMap<String, String>,
    host: String,
) -> Result<ModelFetchResult, String> {
    let sensitive = responses::sensitive_values(api_key, custom_headers);
    let hdrs = build_upstream_headers(kind, api_key, custom_headers)
        .map_err(|e| redact_known(&e, &sensitive))?;
    let url = format!("{}/models", base_url.trim_end_matches('/'));
    let req = apply_headers(
        client.get(&url).timeout(Duration::from_secs(MODELS_TIMEOUT_SECS)),
        &hdrs,
    ).map_err(|e| redact_known(&e, &sensitive))?;
    let res = match req.send().await {
        Ok(r) => r,
        Err(e) => {
            return Err(redact_known(&format!("读取 /models 失败：{e}"), &sensitive));
        }
    };
    let status = res.status();
    if matches!(status.as_u16(), 404 | 405 | 501) {
        return Ok(ModelFetchResult {
            fetched: vec![],
            host,
            probe_note: Some(format!("上游未提供 /models（HTTP {}），请使用手动模型列表", status.as_u16())),
        });
    }
    if !status.is_success() {
        let txt = responses::read_error_body(res, &sensitive).await?;
        let (summary, _) = parse_upstream_error_summary(status.as_u16(), &txt);
        return Err(summary);
    }
    let bytes = responses::read_body_capped(res, &sensitive).await?;
    let body: Value = match serde_json::from_slice(&bytes) {
        Ok(v) => v,
        Err(_) => {
            return Ok(ModelFetchResult {
                fetched: vec![],
                host,
                probe_note: Some("上游 /models 返回非标准 JSON，请使用手动模型列表".into()),
            })
        }
    };
    let mut ids = Vec::new();
    let arr = body
        .get("data")
        .and_then(Value::as_array)
        .or_else(|| body.as_array())
        .or_else(|| body.get("models").and_then(Value::as_array));
    for item in arr.into_iter().flatten() {
        if let Some(s) = item.as_str() {
            ids.push(s.to_string());
        } else if let Some(id) = item
            .get("id")
            .or_else(|| item.get("name"))
            .and_then(Value::as_str)
        {
            ids.push(id.strip_prefix("models/").unwrap_or(id).to_string());
        }
    }
    Ok(ModelFetchResult {
        fetched: dedupe_nonempty(ids),
        host,
        probe_note: None,
    })
}

pub fn dedupe_nonempty(list: Vec<String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for raw in list {
        let t = raw.trim().to_string();
        if !t.is_empty() && seen.insert(t.clone()) {
            out.push(t);
        }
    }
    out
}

/// 区分连接失败(502 upstream_unreachable)与首字/响应等待超时(504 upstream_timeout),
/// 避免慢思考模型等待超过阈值时被误报成网络连不上上游。
fn classify_upstream_send_error(is_timeout: bool, err: &str) -> (StatusCode, &'static str, String) {
    if is_timeout {
        (
            StatusCode::GATEWAY_TIMEOUT,
            "upstream_timeout",
            format!("等待上游响应超时（模型首字耗时过长或网络卡顿）：{err}"),
        )
    } else {
        (
            StatusCode::BAD_GATEWAY,
            "upstream_unreachable",
            format!("无法连接上游服务：{err}"),
        )
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod magpie_tests;

