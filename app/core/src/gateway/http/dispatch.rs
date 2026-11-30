//! 按已发布的模型 ID 转发请求，处理诊断与脱敏。

use super::{
    infer_zero_output_note, json_error, now_unix,
    responses::{self, ChatSse, DiagnosticGuard},
    send_upstream_with_repair, UpstreamReady,
};
use crate::gateway::{lock, Gateway, Published};
use crate::gateway_proto::{
    masking::{derive_session_hash, mask_openai_request, unmask_openai_response, SessionMaskMap, SseFrameUnmasker},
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
use futures::StreamExt;
use serde_json::Value;
use std::{collections::{BTreeMap, VecDeque}, time::Instant};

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
    if let Some(message) = retired_model_hint(requested_model) {
        return Err(DispatchError::model_not_found(message));
    }
    let vault = g.vault_index().map_err(DispatchError::vault)?;
    let lookup = |id: &str| -> Result<Option<(Published, String)>, DispatchError> {
        let Some((alias, model)) = id.split_once('/') else { return Ok(None); };
        if model.is_empty() || retired_model_hint(id).is_some() {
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
    if let Some(stand_in) = crate::inject::agent_stand_in(requested_model) {
        if let Some(model) = lookup(&stand_in)? {
            return Ok(model);
        }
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

    let (upstream, transforms, requested_stream, include_usage, expected_choices, sensitive) =
        match send_upstream_with_repair(g, &channel, &upstream_model, data).await {
            UpstreamReady::Ok { resp, transforms, requested_stream, include_usage, expected_choices, sensitive } =>
                (resp, transforms, requested_stream, include_usage, expected_choices, sensitive),
            UpstreamReady::Err { status, message, code, retry_after, transforms } => {
                guard.finish_error(status.as_u16(), transforms, &message);
                let err_type = if matches!(code.as_deref(), Some("responses_conversion" | "vertex_conversion")) {
                    "invalid_request_error"
                } else {
                    "upstream_error"
                };
                return Err(DispatchError { status, message, code, err_type, param: None, retry_after });
            }
        };
    let content_type = upstream.headers().get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok()).unwrap_or_default().to_ascii_lowercase();
    let is_sse = requested_stream || content_type.contains("text/event-stream");
    guard.update(&transforms, is_sse);
    if is_sse {
        return Ok(DispatchedSuccess::Stream {
            upstream, channel, requested_model: requested_model.to_string(),
            include_usage, expected_choices, sensitive, mask_reverse, guard,
        });
    }

    let first_byte_ms = Some(started.elapsed().as_millis() as u64);
    let status = upstream.status();
    let mut value = match responses::read_chat_json(upstream, channel.wire, requested_model, &sensitive).await {
        Ok(value) => value,
        Err(message) => {
            guard.finish_error(502, transforms, &message);
            return Err(DispatchError {
                status: StatusCode::BAD_GATEWAY,
                message,
                code: Some("gateway_protocol".into()),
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
    let choices = value.get("choices").and_then(Value::as_array);
    let finish_reason = choices.and_then(|items| items.first())
        .and_then(|choice| choice.get("finish_reason"))
        .and_then(Value::as_str).map(str::to_string);
    let usage = extract_usage_details(&value["usage"]);
    let frame_count = usize::from(choices.is_some_and(|items| !items.is_empty()));
    let diag_note = infer_zero_output_note(
        status.as_u16(), thinking_chars, content_chars, refusal_chars, tool_call_count,
        frame_count, finish_reason.as_deref(), None, None,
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
        stream: false,
        status: status.as_u16(),
        latency_ms: started.elapsed().as_millis() as u64,
        first_byte_ms,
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
        diag_note,
        error: None,
    });
    guard.disarm();
    Ok(DispatchedSuccess::Json { value, status, channel })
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
                unmasker: SseFrameUnmasker,
                pending: VecDeque<String>,
                finished: bool,
                sensitive: Vec<String>,
                guard: DiagnosticGuard,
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
                .with_sensitive_values(sensitive.clone()),
                unmasker: SseFrameUnmasker::new(mask_reverse),
                pending: VecDeque::new(),
                finished: false,
                sensitive,
                guard,
            };

            let body_stream = futures::stream::unfold(state, |mut st| async move {
                loop {
                    if let Some(next_frame) = st.pending.pop_front() {
                        return Some((Ok::<Bytes, std::io::Error>(Bytes::from(next_frame)), st));
                    }
                    if st.finished {
                        return None;
                    }
                    let transport_error = match st.stream.next().await {
                        Some(Ok(chunk)) => {
                            for frame in st.normalizer.push_bytes(&chunk) {
                                st.pending.push_back(st.unmasker.process_sse_frame(&frame));
                            }
                            st.guard.observe(st.normalizer.stats(), !chunk.is_empty());
                            if !st.normalizer.is_terminal() {
                                continue;
                            }
                            None
                        }
                        Some(Err(e)) => Some(crate::gateway_proto::error::redact_known(
                            &format!("流式传输中断：{e}"),
                            &st.sensitive,
                        )),
                        None => None,
                    };
                    st.finished = true;
                    for frame in st.normalizer.finish() {
                        st.pending.push_back(st.unmasker.process_sse_frame(&frame));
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

            let mut response = Response::new(Body::from_stream(body_stream));
            *response.status_mut() = StatusCode::OK;
            response.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/event-stream; charset=utf-8"),
            );
            response
                .headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
            attach_upstream_header(response.headers_mut(), &channel);
            response
        }
    }
}
