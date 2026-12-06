//! Anthropic `/v1/messages` 与 `/v1/messages/count_tokens` HTTP 入口。

use super::dispatch::{attach_upstream_header, execute_dispatched, stream_response, DispatchedSuccess};
use super::responses::{ChatSse, DiagnosticGuard};
use super::{next_stream_chunk, stream_timeout_error_frames, NextChunk, StreamTimeouts};
use crate::gateway::{peer_allowed, Gateway};
use crate::gateway_proto::{
    anthropic::{
        anthropic_error_value, anthropic_to_openai_request, estimate_anthropic_input_tokens,
        openai_to_anthropic_response, AnthropicSseTranslator,
    },
    error::redact_known,
    retired_model_hint,
};
use axum::{
    body::{Body, Bytes},
    extract::{ConnectInfo, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::{json, Value};
use std::{collections::VecDeque, net::SocketAddr, time::Instant};

pub(super) fn anthropic_json_error(status: StatusCode, err_type: &str, message: &str) -> Response {
    (status, Json(anthropic_error_value(err_type, message))).into_response()
}

async fn check_auth(
    g: &Gateway,
    peer: SocketAddr,
    headers: &HeaderMap,
) -> Result<(), Response> {
    let settings = g.access_settings();
    if !peer_allowed(peer, &settings) {
        return Err(anthropic_json_error(
            StatusCode::FORBIDDEN,
            "permission_error",
            "仅允许本机或局域网访问",
        ));
    }
    if !g.is_authorized(headers, &settings).await {
        return Err(anthropic_json_error(
            StatusCode::UNAUTHORIZED,
            "authentication_error",
            "网关密钥无效",
        ));
    }
    Ok(())
}

fn parse_json_body(headers: &HeaderMap, body: &Bytes) -> Result<Value, Response> {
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
        return Err(anthropic_json_error(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "invalid_request_error",
            "需要 application/json",
        ));
    }
    serde_json::from_slice(body).map_err(|_| {
        anthropic_json_error(
            StatusCode::BAD_REQUEST,
            "invalid_request_error",
            "请求必须是 JSON",
        )
    })
}

fn new_msg_id() -> String {
    let mut b = [0u8; 8];
    let _ = getrandom::getrandom(&mut b);
    format!(
        "msg_{}",
        b.iter().map(|x| format!("{x:02x}")).collect::<String>()
    )
}

pub(super) async fn count_tokens(
    State(g): State<Gateway>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if let Err(resp) = check_auth(&g, peer, &headers).await {
        return resp;
    }
    let data = match parse_json_body(&headers, &body) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    if let Some(model) = data.get("model").and_then(Value::as_str) {
        if let Some(message) = retired_model_hint(model) {
            // 兼容 v0.3.73 之前可能存在的 alias=group 渠道；只有不是已发布模型时才按旧路由组拒绝。
            if !g.has_published_model(model) {
                return anthropic_json_error(StatusCode::NOT_FOUND, "not_found_error", message);
            }
        }
    }
    let input_tokens = estimate_anthropic_input_tokens(&data);
    Json(json!({ "input_tokens": input_tokens })).into_response()
}

pub(super) async fn messages(
    State(g): State<Gateway>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    if let Err(resp) = check_auth(&g, peer, &headers).await {
        return resp;
    }
    let data = match parse_json_body(&headers, &body) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let (openai_req, meta) = match anthropic_to_openai_request(&data) {
        Ok(v) => v,
        Err(msg) => {
            return anthropic_json_error(StatusCode::BAD_REQUEST, "invalid_request_error", &msg);
        }
    };

    let msg_id = new_msg_id();
    match execute_dispatched(&g, &headers, openai_req, &meta.requested_model, "anthropic_messages")
        .await
    {
        Err(err) => {
            let err_type = match err.status {
                StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => "authentication_error",
                StatusCode::TOO_MANY_REQUESTS => "rate_limit_error",
                StatusCode::NOT_FOUND => "not_found_error",
                StatusCode::BAD_REQUEST => "invalid_request_error",
                _ => "api_error",
            };
            let mut resp = anthropic_json_error(err.status, err_type, &err.message);
            if let Some(ra) = err.retry_after {
                resp.headers_mut().insert(header::RETRY_AFTER, ra);
            }
            resp
        }
        Ok(DispatchedSuccess::Json {
            value,
            status,
            channel,
        }) => match openai_to_anthropic_response(&value, &meta.requested_model, &msg_id) {
            Ok(anthropic_body) => {
                let mut resp = (status, Json(anthropic_body)).into_response();
                attach_upstream_header(resp.headers_mut(), &channel);
                resp
            }
            Err(msg) => anthropic_json_error(StatusCode::BAD_GATEWAY, "api_error", &msg),
        },
        Ok(DispatchedSuccess::BufferedStream { frames, channel }) => {
            let mut translator = AnthropicSseTranslator::new(&meta.requested_model, &msg_id);
            let mut events = String::new();
            for frame in frames {
                events.extend(translator.push_openai_frame(&frame));
            }
            events.extend(translator.finish());
            stream_response(Body::from(events), &channel)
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
            struct AnthropicStreamState<S> {
                stream: S,
                normalizer: ChatSse,
                translator: AnthropicSseTranslator,
                pending: VecDeque<String>,
                finished: bool,
                sensitive: Vec<String>,
                guard: DiagnosticGuard,
                started: Instant,
                timeouts: StreamTimeouts,
            }

            let state = AnthropicStreamState {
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
                translator: AnthropicSseTranslator::new(&requested_model, &msg_id),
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
                                for oai_frame in st.normalizer.push_bytes(&chunk) {
                                    st.pending.extend(st.translator.push_openai_frame(&oai_frame));
                                }
                                st.guard.observe(st.normalizer.stats(), !chunk.is_empty());
                                if !st.normalizer.is_terminal() {
                                    continue;
                                }
                                (None, false)
                            }
                            NextChunk::TransportError(e) => {
                                (Some(redact_known(&format!("流式传输中断：{e}"), &st.sensitive)), false)
                            }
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
                    let tail_frames = if timed_out && st.normalizer.stats().frame_count == 0 {
                        transport_error
                            .as_deref()
                            .map(stream_timeout_error_frames)
                            .unwrap_or_default()
                    } else {
                        st.normalizer.finish()
                    };
                    for oai_frame in tail_frames {
                        st.pending.extend(st.translator.push_openai_frame(&oai_frame));
                    }
                    st.pending.extend(st.translator.finish());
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
