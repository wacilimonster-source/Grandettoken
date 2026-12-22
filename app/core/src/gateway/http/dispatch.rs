//! 按已发布的模型 ID 转发请求，处理诊断与脱敏。

use super::{
    infer_zero_output_note, json_error, next_stream_chunk, now_unix,
    responses::{self, ChatSse, DiagnosticGuard},
    send_upstream_with_repair, stream_timeout_error_frames, NextChunk, StreamTimeouts,
    UpstreamReady, CHAT_TIMEOUT_SECS,
};
use crate::gateway::{lock, Gateway, Published};
use crate::gateway_proto::{
    masking::{derive_session_hash, mask_openai_request, unmask_openai_response, SessionMaskMap},
    retired_model_hint,
    stream::extract_usage_details,
    thinking::{normalize_non_stream_response, summarize_non_stream_tools},
};
use axum::{
    body::{Body, Bytes},
    http::{header, HeaderMap, HeaderName, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::Value;
use std::{
    collections::{BTreeMap, VecDeque},
    time::{Duration, Instant},
};

pub(super) struct DispatchError {
    pub status: StatusCode,
    pub message: String,
    pub code: Option<String>,
    pub err_type: &'static str,
    pub param: Option<&'static str>,
    pub retry_after: Option<HeaderValue>,
}

impl DispatchError {
    pub(super) fn vault(detail: String) -> Self {
        crate::diaglog::write_keyed("gateway", "vault-index", &detail);
        Self { status: StatusCode::SERVICE_UNAVAILABLE, message: "密钥箱索引暂不可用".into(),
            code: Some("vault_unavailable".into()), err_type: "gateway_error", param: None, retry_after: None }
    }

    fn model_not_found(message: &str) -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            message: message.into(),
            code: Some("model_not_found".into()),
            err_type: "invalid_request_error",
            param: Some("model"),
            retry_after: None,
        }
    }

    fn protocol(message: String) -> Self {
        Self {
            status: StatusCode::BAD_GATEWAY,
            message,
            code: Some("gateway_protocol".into()),
            err_type: "upstream_error",
            param: None,
            retry_after: None,
        }
    }

    pub fn into_openai_response(self) -> Response {
        let mut resp = json_error(
            self.status,
            &self.message,
            self.err_type,
            self.code.as_deref(),
            self.param,
        );
        if let Some(ra) = self.retry_after {
            resp.headers_mut().insert(header::RETRY_AFTER, ra);
        }
        resp
    }
}

pub(super) enum DispatchedSuccess {
    Stream {
        upstream: reqwest::Response,
        channel: Published,
        requested_model: String,
        include_usage: bool,
        expected_choices: Option<u64>,
        sensitive: Vec<String>,
        mask_reverse: BTreeMap<String, String>,
        guard: DiagnosticGuard,
    },
    BufferedStream {
        frames: Vec<String>,
        channel: Published,
    },
    Json {
        value: Value,
        status: StatusCode,
        channel: Published,
    },
}

pub(super) fn attach_upstream_header(headers: &mut HeaderMap, channel: &Published) {
    if let Ok(value) = HeaderValue::from_str(&channel.alias) {
        headers.insert(HeaderName::from_static("x-gateway-upstream-channel"), value);
    }
}

fn resolve_model(g: &Gateway, requested_model: &str) -> Result<(Published, String), DispatchError> {
    let vault = g.vault_index().map_err(DispatchError::vault)?;
    let lookup = |id: &str| -> Result<Option<(Published, String)>, DispatchError> {
        let Some((alias, model)) = id.split_once('/') else { return Ok(None); };
        if model.is_empty() {
            return Ok(None);
        }
        let inner = lock(&g.inner);
        let mut matches = inner.settings.channels.iter().filter(|channel| {
            channel.alias == alias
                && channel.live_with(&vault)
                && channel.models.iter().chain(&channel.manual_models).any(|m| m.trim() == model)
                && channel.allowed_models.as_ref().is_none_or(|allowed| allowed.iter().any(|m| m == model))
        });
        let Some(channel) = matches.next() else { return Ok(None); };
        if matches.next().is_some() {
            return Err(DispatchError {
                status: StatusCode::CONFLICT,
                message: "多个渠道的别名和模型相同，请调整渠道配置".into(),
                code: Some("duplicate_model".into()),
                err_type: "invalid_request_error",
                param: Some("model"),
                retry_after: None,
            });
        }
        Ok(Some((channel.clone(), model.to_string())))
    };
    if let Some(model) = lookup(requested_model)? {
        return Ok(model);
    }
    if let Some(message) = retired_model_hint(requested_model) {
        return Err(DispatchError::model_not_found(message));
    }
    Err(DispatchError::model_not_found("模型不存在、已下架或密钥已更新，请刷新模型列表"))
}

fn apply_masking_to_request(
    g: &Gateway,
    headers: &HeaderMap,
    data: &mut Value,
) -> (usize, BTreeMap<String, String>) {
    let settings = lock(&g.inner).settings.masking.clone();
    if !settings.enabled {
        return (0, BTreeMap::new());
    }
    if settings.sticky {
        if let Some(hash) = derive_session_hash(headers, data) {
            let mut inner = lock(&g.inner);
            let map = inner.mask_store.get_or_create(&hash, now_unix());
            let count = mask_openai_request(data, &settings, map);
            return (count, map.reverse.clone());
        }
    }
    let mut ephemeral = SessionMaskMap::default();
    let count = mask_openai_request(data, &settings, &mut ephemeral);
    (count, ephemeral.reverse)
}

pub(super) async fn execute_dispatched(
    g: &Gateway,
    headers: &HeaderMap,
    mut data: Value,
    requested_model: &str,
    protocol: &str,
) -> Result<DispatchedSuccess, DispatchError> {
    let started = Instant::now();
    let (channel, upstream_model) = resolve_model(g, requested_model)?;
    let (masked_count, mask_reverse) = apply_masking_to_request(g, headers, &mut data);
    let stream = data.get("stream").and_then(Value::as_bool).unwrap_or(false);
    let mut guard = DiagnosticGuard::new(g, &channel, requested_model, stream, started);
    guard.set_context(&upstream_model, masked_count, protocol);

    let (upstream, transforms, requested_stream, include_usage, expected_choices, sensitive, prefix_cmp) =
        match send_upstream_with_repair(g, &channel, &upstream_model, data, true).await {
            UpstreamReady::Ok { resp, transforms, requested_stream, include_usage, expected_choices, sensitive, prefix_cmp } =>
                (resp, transforms, requested_stream, include_usage, expected_choices, sensitive, prefix_cmp),
            UpstreamReady::Err { status, message, code, retry_after, transforms, prefix_cmp } => {
                guard.set_prefix(&prefix_cmp);
                guard.finish_error(status.as_u16(), transforms, &message);
                let err_type = if matches!(code.as_deref(), Some("responses_conversion" | "vertex_conversion")) {
                    "invalid_request_error"
                } else {
                    "upstream_error"
                };
                return Err(DispatchError { status, message, code, err_type, param: None, retry_after });
            }
        };
    guard.set_prefix(&prefix_cmp);
    let is_sse = responses::upstream_is_sse(upstream.headers(), requested_stream);
    guard.update(&transforms, is_sse || requested_stream);
    if is_sse {
        return Ok(DispatchedSuccess::Stream {
            upstream, channel, requested_model: requested_model.to_string(),
            include_usage, expected_choices, sensitive, mask_reverse, guard,
        });
    }

    let status = upstream.status();
    let json_fut = responses::read_chat_json(upstream, channel.wire, requested_model, &sensitive, &mut guard);
    let mut value = match tokio::time::timeout(Duration::from_secs(CHAT_TIMEOUT_SECS), json_fut).await {
        Ok(Ok(value)) => value,
        Ok(Err(message)) => {
            guard.finish_error(502, transforms, &message);
            return Err(DispatchError::protocol(message));
        }
        Err(_) => {
            let message = "读取上游响应超时".to_string();
            guard.finish_error(504, transforms, &message);
            return Err(DispatchError {
                status: StatusCode::GATEWAY_TIMEOUT,
                message,
                code: Some("upstream_timeout".into()),
                err_type: "upstream_error",
                param: None,
                retry_after: None,
            });
        }
    };
    let (thinking_chars, content_chars) =
        normalize_non_stream_response(&mut value, requested_model, channel.thinking_mode);
    unmask_openai_response(&mut value, &mask_reverse);
    let (tool_call_count, tool_call_chars) = summarize_non_stream_tools(&value);
    let refusal_chars = responses::refusal_chars(&value);
    let frames = if requested_stream {
        match super::json_sse::completion_frames(&value, include_usage, expected_choices) {
            Ok(frames) => Some(frames),
            Err(message) => {
                guard.finish_error(502, transforms, &message);
                return Err(DispatchError::protocol(message));
            }
        }
    } else {
        None
    };
    let choices = value.get("choices").and_then(Value::as_array);
    let finish_reason = choices.and_then(|items| items.first())
        .and_then(|choice| choice.get("finish_reason"))
        .and_then(Value::as_str).map(str::to_string);
    let usage = extract_usage_details(&value["usage"]);
    let frame_count = usize::from(choices.is_some_and(|items| !items.is_empty()));
    let refusal_note = responses::refusal_diag_note(&value);
    let diag_note = infer_zero_output_note(
        status.as_u16(), thinking_chars, content_chars, refusal_chars, tool_call_count,
        frame_count, finish_reason.as_deref(), refusal_note.as_deref(), None,
    );
    g.record_diag(super::GatewayDiagEntry {
        id: 0,
        agent: None,
        timestamp: now_unix(),
        channel_id: channel.channel_id.clone(),
        channel_alias: channel.alias.clone(),
        source: channel.kind().as_str().into(),
        model: requested_model.into(),
        upstream_model: Some(upstream_model),
        masked_count,
        protocol: protocol.into(),
        stream: requested_stream,
        status: status.as_u16(),
        latency_ms: started.elapsed().as_millis() as u64,
        first_byte_ms: guard.first_byte_ms,
        frame_count,
        transforms,
        thinking_chars,
        content_chars,
        refusal_chars,
        tool_call_count,
        tool_call_chars,
        finish_reason,
        prompt_tokens: usage.prompt_tokens,
        cached_prompt_tokens: usage.cached_prompt_tokens,
        cache_creation_tokens: usage.cache_creation_tokens,
        completion_tokens: usage.completion_tokens,
        reasoning_tokens: usage.reasoning_tokens,
        estimated_cost_cny: None,
        prefix_stable_pct: prefix_cmp.stable_pct,
        prefix_first_diff: prefix_cmp.first_diff,
        cache_attribution: None,
        diag_note,
        error: None,
    });
    guard.disarm();
    Ok(match frames {
        Some(frames) => DispatchedSuccess::BufferedStream { frames, channel },
        None => DispatchedSuccess::Json { value, status, channel },
    })
}

pub(super) fn stream_response(body: Body, channel: &Published) -> Response {
    let mut response = Response::new(body);
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/event-stream; charset=utf-8"),
    );
    response.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    attach_upstream_header(response.headers_mut(), channel);
    response
}

pub(super) async fn handle_openai_chat(
    g: &Gateway,
    headers: &HeaderMap,
    data: Value,
    requested_model: &str,
) -> Response {
    match execute_dispatched(g, headers, data, requested_model, "openai_chat").await {
        Err(err) => err.into_openai_response(),
        Ok(DispatchedSuccess::Json {
            value,
            status,
            channel,
        }) => {
            let mut resp = (status, Json(value)).into_response();
            attach_upstream_header(resp.headers_mut(), &channel);
            resp
        }
        Ok(DispatchedSuccess::BufferedStream { frames, channel }) => {
            stream_response(Body::from(frames.concat()), &channel)
        }
        Ok(DispatchedSuccess::Stream {
            upstream,
            channel,
            requested_model,
            include_usage,
            expected_choices,
            sensitive,
            mask_reverse,
            guard,
        }) => {
            struct OpenAiStreamState<S> {
                stream: S,
                normalizer: ChatSse,
                pending: VecDeque<String>,
                finished: bool,
                sensitive: Vec<String>,
                guard: DiagnosticGuard,
                started: Instant,
                timeouts: StreamTimeouts,
            }

            let state = OpenAiStreamState {
                stream: Box::pin(upstream.bytes_stream()),
                normalizer: ChatSse::new(
                    &requested_model,
                    channel.thinking_mode,
                    channel.wire,
                    include_usage,
                )
                .with_expected_choices(expected_choices)
                .with_sensitive_values(sensitive.clone())
                .with_unmasking(mask_reverse),
                pending: VecDeque::new(),
                finished: false,
                sensitive,
                guard,
                started: Instant::now(),
                timeouts: StreamTimeouts::default(),
            };

            let body_stream = futures::stream::unfold(state, |mut st| async move {
                loop {
                    if let Some(next_frame) = st.pending.pop_front() {
                        return Some((Ok::<Bytes, std::io::Error>(Bytes::from(next_frame)), st));
                    }
                    if st.finished {
                        return None;
                    }
                    let (transport_error, timed_out) =
                        match next_stream_chunk(&mut st.stream, st.started, st.timeouts).await {
                            NextChunk::Item(chunk) => {
                                st.pending.extend(st.normalizer.push_bytes(&chunk));
                                st.guard.observe(st.normalizer.stats(), !chunk.is_empty());
                                if !st.normalizer.is_terminal() {
                                    continue;
                                }
                                (None, false)
                            }
                            NextChunk::TransportError(e) => (
                                Some(crate::gateway_proto::error::redact_known(
                                    &format!("流式传输中断：{e}"),
                                    &st.sensitive,
                                )),
                                false,
                            ),
                            NextChunk::IdleTimeout => (
                                Some(format!(
                                    "流式传输空闲超时（超过 {} 秒未收到新数据）",
                                    st.timeouts.chunk_idle.as_secs()
                                )),
                                true,
                            ),
                            NextChunk::TotalTimeout => (
                                Some(format!(
                                    "流式传输超过最长时限（{} 分钟）",
                                    st.timeouts.max_total.as_secs() / 60
                                )),
                                true,
                            ),
                            NextChunk::Eof => (None, false),
                        };
                    st.finished = true;
                    if timed_out && st.normalizer.stats().frame_count == 0 {
                        if let Some(ref msg) = transport_error {
                            st.pending.extend(stream_timeout_error_frames(msg));
                        }
                    } else {
                        st.pending.extend(st.normalizer.finish());
                    }
                    let stats = st.normalizer.stats();
                    let error = transport_error.or_else(|| {
                        stats.saw_error.then(|| {
                            stats
                                .diagnostic_note
                                .clone()
                                .unwrap_or_else(|| "上游流式未正常完成".into())
                        })
                    });
                    st.guard.finish_stream(stats, error);
                }
            });

            stream_response(Body::from_stream(body_stream), &channel)
        }
    }
}
