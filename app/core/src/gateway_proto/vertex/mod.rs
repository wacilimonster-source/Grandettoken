//! Vertex GenerateContent ↔ Chat Completions. The configured project stays the same across wires.

mod output;
mod request;
mod stream;
#[cfg(test)]
mod tests;

pub use output::to_chat_completion;
pub(crate) use output::REFUSAL_PREFIX;
pub use request::from_chat_request;
pub use stream::VertexChatStream;

use super::sources::vertex_models_root;

pub(super) fn request_url(base_url: &str, model: &str, stream: bool) -> Result<String, String> {
    let model = model.strip_prefix("google/").unwrap_or(model);
    if !model.starts_with("gemini-")
        || !model
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    {
        return Err("Vertex 原生协议需要 Gemini 模型 ID".into());
    }
    let root = vertex_models_root(base_url)
        .ok_or("Vertex 原生协议需要官方项目的 /endpoints/openapi Base URL")?;
    let method = if stream {
        "streamGenerateContent?alt=sse"
    } else {
        "generateContent"
    };
    Ok(format!("{root}/{model}:{method}"))
}
