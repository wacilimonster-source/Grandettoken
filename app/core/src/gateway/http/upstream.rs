use crate::{
    gateway::Published,
    gateway_proto::{
        request::prepare_upstream_body_with_safety, responses, vertex, OpenAiWire,
    },
};
use serde_json::Value;

pub(super) fn prepare_request(
    channel: &Published,
    model: &str,
    stream: bool,
    body: &mut Value,
) -> Result<(String, Vec<String>), String> {
    let kind = channel.kind();
    channel.wire.validate_channel(kind, &channel.base_url)?;
    let url = channel.wire.request_url(&channel.base_url, model, stream)?;
    let transforms = match channel.wire {
        OpenAiWire::ChatCompletions => prepare_upstream_body_with_safety(
            kind,
            &channel.base_url,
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
            &channel.base_url,
            model,
            channel.thought_policy,
            channel.safety_policy,
        )?,
    };
    Ok((url, transforms))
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
