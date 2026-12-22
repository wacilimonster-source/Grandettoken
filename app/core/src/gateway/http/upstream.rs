use crate::{
    gateway::Published,
    gateway_proto::{
        request::prepare_upstream_body_with_safety, responses, vertex, GatewaySourceKind,
        OpenAiWire,
    },
};
use serde_json::{json, Value};

const DSH_CONTINUATION_PROMPT: &str = "Continue.";

#[cfg(test)]
pub(super) fn prepare_request(
    channel: &Published,
    model: &str,
    stream: bool,
    body: &mut Value,
) -> Result<(String, Vec<String>), String> {
    prepare_request_with_base(channel, &channel.base_url, model, stream, body)
}

pub(super) fn prepare_request_with_base(
    channel: &Published,
    effective_base_url: &str,
    model: &str,
    stream: bool,
    body: &mut Value,
) -> Result<(String, Vec<String>), String> {
    let agent = super::REQ_AGENT.try_with(|a| *a).ok().flatten();
    prepare_request_for_agent(channel, effective_base_url, model, stream, body, agent)
}

fn prepare_request_for_agent(
    channel: &Published,
    effective_base_url: &str,
    model: &str,
    stream: bool,
    body: &mut Value,
    agent: Option<&str>,
) -> Result<(String, Vec<String>), String> {
    let kind = channel.kind();
    channel.wire.validate_channel(kind, effective_base_url)?;
    let url = channel.wire.request_url(effective_base_url, model, stream)?;
    let mut transforms = match channel.wire {
        OpenAiWire::ChatCompletions => prepare_upstream_body_with_safety(
            kind,
            effective_base_url,
            model,
            channel.thought_policy,
            channel.safety_policy,
            body,
        )
        .transforms,
        OpenAiWire::Responses => {
            let (converted, transforms) = responses::from_chat_request(body)?;
            *body = converted;
            transforms
        }
        OpenAiWire::VertexNative => vertex::from_chat_request(
            body,
            effective_base_url,
            model,
            channel.thought_policy,
            channel.safety_policy,
        )?,
    };
    if agent == Some("dsh")
        && matches!(
            kind,
            GatewaySourceKind::GeminiAiStudio | GatewaySourceKind::AgentPlatform
        )
    {
        append_dsh_user_turn_if_model_tail(channel.wire, body, &mut transforms);
    }
    Ok((url, transforms))
}

/// DeepSeek Harness 在部分续写/恢复场景下可能发出以 `assistant`/`model` 结尾的请求，
/// Gemini/Vertex 上游会直接返回 400（Requests ending with a model turn are not supported）。
/// 仅在 dsh 调用 Google 渠道时，向末尾追加极短 user 轮次，不改动前序历史以保住前缀缓存命中率。
fn append_dsh_user_turn_if_model_tail(
    wire: OpenAiWire,
    body: &mut Value,
    transforms: &mut Vec<String>,
) {
    match wire {
        OpenAiWire::VertexNative => {
            let Some(contents) = body.get_mut("contents").and_then(Value::as_array_mut) else {
                return;
            };
            if contents.last().and_then(|c| c["role"].as_str()) == Some("model") {
                contents.push(json!({
                    "role": "user",
                    "parts": [{"text": DSH_CONTINUATION_PROMPT}]
                }));
                transforms.push("append:user_turn(dsh-trailing-model)".into());
            }
        }
        OpenAiWire::ChatCompletions => {
            let Some(messages) = body.get_mut("messages").and_then(Value::as_array_mut) else {
                return;
            };
            let last_effective = messages.iter().rev().find(|msg| {
                let role = msg["role"].as_str();
                if role != Some("user") {
                    return true;
                }
                !is_empty_message_content(&msg["content"])
            });
            let ends_with_plain_assistant = last_effective.is_some_and(|msg| {
                msg["role"].as_str() == Some("assistant")
                    && msg["tool_calls"]
                        .as_array()
                        .is_none_or(|calls| calls.is_empty())
            });
            if ends_with_plain_assistant {
                messages.push(json!({"role": "user", "content": DSH_CONTINUATION_PROMPT}));
                transforms.push("append:user_turn(dsh-trailing-assistant)".into());
            }
        }
        OpenAiWire::Responses => {}
    }
}

fn is_empty_message_content(content: &Value) -> bool {
    match content {
        Value::Null => true,
        Value::String(s) => s.trim().is_empty(),
        Value::Array(parts) => parts.is_empty(),
        _ => false,
    }
}

pub(super) fn repair_paths(
    wire: OpenAiWire,
    params: Vec<String>,
    transforms: &[String],
) -> Vec<String> {
    match wire {
        OpenAiWire::ChatCompletions => params,
        OpenAiWire::Responses => params
            .into_iter()
            .filter(|p| matches!(p.as_str(), "temperature" | "top_p"))
            .collect(),
        OpenAiWire::VertexNative => {
            if params
                .iter()
                .any(|p| p == "extra_body.google.safety_settings")
                && transforms.iter().any(|t| t == "set:safety_settings(off)")
            {
                vec!["safetySettings".into()]
            } else {
                Vec::new()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gateway::http::agent_ua::{agent_of_ua, REQ_AGENT};

    fn channel(source: &str, wire: OpenAiWire, base_url: &str) -> Published {
        let mut ch: Published = serde_json::from_value(json!({
            "source": source,
            "alias": "test"
        }))
        .expect("valid Published fixture");
        ch.wire = wire;
        ch.base_url = base_url.to_string();
        ch
    }

    fn vertex_channel() -> Published {
        channel(
            "agent_platform",
            OpenAiWire::VertexNative,
            "https://aiplatform.googleapis.com/v1/projects/p/locations/global/endpoints/openapi",
        )
    }

    fn agent_chat_channel() -> Published {
        channel(
            "agent_platform",
            OpenAiWire::ChatCompletions,
            "https://aiplatform.googleapis.com/v1/projects/p/locations/global/endpoints/openapi",
        )
    }

    fn openai_compat_channel() -> Published {
        channel(
            "openai_compat",
            OpenAiWire::ChatCompletions,
            "https://api.example.com/v1",
        )
    }

    #[test]
    fn dsh_vertex_native_appends_user_turn_on_trailing_model() {
        let ch = vertex_channel();
        let mut body = json!({
            "messages": [
                {"role": "user", "content": "hi"},
                {"role": "assistant", "content": "partial reply"}
            ]
        });
        let (_, transforms) =
            prepare_request_for_agent(&ch, &ch.base_url, "google/gemini-4-neon", false, &mut body, Some("dsh"))
                .expect("prepare succeeds");
        let contents = body["contents"].as_array().unwrap();
        assert_eq!(contents.len(), 3);
        assert_eq!(contents[0]["role"], "user");
        assert_eq!(contents[1]["role"], "model");
        assert_eq!(contents[1]["parts"][0]["text"], "partial reply");
        assert_eq!(contents[2]["role"], "user");
        assert_eq!(contents[2]["parts"][0]["text"], DSH_CONTINUATION_PROMPT);
        assert!(transforms.iter().any(|t| t == "append:user_turn(dsh-trailing-model)"));
    }

    #[test]
    fn dsh_vertex_native_appends_user_turn_when_trailing_user_is_empty() {
        let ch = vertex_channel();
        let mut body = json!({
            "messages": [
                {"role": "user", "content": "hi"},
                {"role": "assistant", "content": "partial reply"},
                {"role": "user", "content": null}
            ]
        });
        let (_, transforms) =
            prepare_request_for_agent(&ch, &ch.base_url, "google/gemini-4-neon", false, &mut body, Some("dsh"))
                .expect("prepare succeeds");
        let contents = body["contents"].as_array().unwrap();
        assert_eq!(contents.last().unwrap()["role"], "user");
        assert_eq!(
            contents.last().unwrap()["parts"][0]["text"],
            DSH_CONTINUATION_PROMPT
        );
        assert!(transforms.iter().any(|t| t == "append:user_turn(dsh-trailing-model)"));
    }

    #[test]
    fn dsh_google_chat_completions_appends_user_turn_on_trailing_assistant() {
        let ch = agent_chat_channel();
        let mut body = json!({
            "messages": [
                {"role": "user", "content": "hi"},
                {"role": "assistant", "content": "partial reply"}
            ]
        });
        let (_, transforms) =
            prepare_request_for_agent(&ch, &ch.base_url, "google/gemini-4-neon", false, &mut body, Some("dsh"))
                .expect("prepare succeeds");
        let messages = body["messages"].as_array().unwrap();
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[1]["role"], "assistant");
        assert_eq!(messages[2]["role"], "user");
        assert_eq!(messages[2]["content"], DSH_CONTINUATION_PROMPT);
        assert!(transforms.iter().any(|t| t == "append:user_turn(dsh-trailing-assistant)"));
    }

    #[test]
    fn dsh_google_chat_completions_skips_assistant_with_pending_tool_calls() {
        let ch = agent_chat_channel();
        let mut body = json!({
            "messages": [
                {"role": "user", "content": "hi"},
                {
                    "role": "assistant",
                    "content": null,
                    "tool_calls": [{"id": "c1", "type": "function", "function": {"name": "ping", "arguments": "{}"}}]
                }
            ]
        });
        let (_, transforms) =
            prepare_request_for_agent(&ch, &ch.base_url, "google/gemini-4-neon", false, &mut body, Some("dsh"))
                .expect("prepare succeeds");
        assert_eq!(body["messages"].as_array().unwrap().len(), 2);
        assert!(!transforms.iter().any(|t| t.starts_with("append:user_turn")));
    }

    #[test]
    fn non_dsh_or_non_google_or_normal_user_tail_is_untouched() {
        // 1. 非 dsh 客户端不触发
        let ch = vertex_channel();
        for agent in [None, Some("sillytavern"), Some("claude-code")] {
            let mut body = json!({
                "messages": [
                    {"role": "user", "content": "hi"},
                    {"role": "assistant", "content": "prefill"}
                ]
            });
            let (_, transforms) =
                prepare_request_for_agent(&ch, &ch.base_url, "google/gemini-4-neon", false, &mut body, agent)
                    .expect("prepare succeeds");
            assert_eq!(body["contents"].as_array().unwrap().last().unwrap()["role"], "model");
            assert!(!transforms.iter().any(|t| t.starts_with("append:user_turn")));
        }

        // 2. dsh 调用非 Google 渠道不触发
        let compat = openai_compat_channel();
        let mut body = json!({
            "messages": [
                {"role": "user", "content": "hi"},
                {"role": "assistant", "content": "prefill"}
            ]
        });
        let (_, transforms) =
            prepare_request_for_agent(&compat, &compat.base_url, "deepseek-chat", false, &mut body, Some("dsh"))
                .expect("prepare succeeds");
        assert_eq!(body["messages"].as_array().unwrap().len(), 2);
        assert!(!transforms.iter().any(|t| t.starts_with("append:user_turn")));

        // 3. dsh 正常以 user 结尾不触发
        let mut normal = json!({
            "messages": [
                {"role": "user", "content": "hi"},
                {"role": "assistant", "content": "hello"},
                {"role": "user", "content": "next"}
            ]
        });
        let (_, transforms) =
            prepare_request_for_agent(&ch, &ch.base_url, "google/gemini-4-neon", false, &mut normal, Some("dsh"))
                .expect("prepare succeeds");
        assert_eq!(normal["contents"].as_array().unwrap().len(), 3);
        assert!(!transforms.iter().any(|t| t.starts_with("append:user_turn")));
    }

    #[tokio::test]
    async fn prepare_request_reads_dsh_from_req_agent_task_local() {
        let ch = vertex_channel();
        let dsh_ua = agent_of_ua("deepseek-harness/1.7.36 (+https://github.com/deepseek-ai/deepseek-harness)");
        assert_eq!(dsh_ua, Some("dsh"));
        let mut body = json!({
            "messages": [
                {"role": "user", "content": "hi"},
                {"role": "assistant", "content": "partial"}
            ]
        });
        let (_, transforms) = REQ_AGENT
            .scope(dsh_ua, async {
                prepare_request(&ch, "google/gemini-4-neon", false, &mut body)
            })
            .await
            .expect("prepare succeeds");
        assert_eq!(body["contents"].as_array().unwrap().last().unwrap()["role"], "user");
        assert!(transforms.iter().any(|t| t == "append:user_turn(dsh-trailing-model)"));
    }
}
