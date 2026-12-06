use serde_json::{json, Map, Value};
use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

pub(super) fn created() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub(super) fn chat_id(response: &Value) -> String {
    if let Some(id) = response["responseId"].as_str().filter(|id| !id.is_empty()) {
        return format!("chatcmpl-{id}");
    }
    format!(
        "chatcmpl-vertex-{}-{}",
        created(),
        NEXT_ID.fetch_add(1, Ordering::Relaxed)
    )
}

pub(super) fn chat_usage(metadata: &Value) -> Option<Map<String, Value>> {
    let mut usage = Map::new();
    let prompt = metadata["promptTokenCount"].as_u64();
    let tool_prompt = metadata["toolUsePromptTokenCount"]
        .as_u64()
        .unwrap_or_default();
    let thought = metadata["thoughtsTokenCount"].as_u64();
    if let Some(prompt) = prompt {
        usage.insert(
            "prompt_tokens".into(),
            json!(prompt.saturating_add(tool_prompt)),
        );
    }
    if let Some(count) = metadata["candidatesTokenCount"]
        .as_u64()
        .or(thought.map(|_| 0))
    {
        usage.insert(
            "completion_tokens".into(),
            json!(count.saturating_add(thought.unwrap_or_default())),
        );
    }
    if let Some(total) = metadata["totalTokenCount"].as_u64() {
        usage.insert("total_tokens".into(), json!(total));
    }
    if let Some(cached) = metadata["cachedContentTokenCount"].as_u64() {
        usage.insert(
            "prompt_tokens_details".into(),
            json!({"cached_tokens": cached}),
        );
    }
    if let Some(thought) = thought {
        usage.insert(
            "completion_tokens_details".into(),
            json!({"reasoning_tokens": thought}),
        );
    }
    (!usage.is_empty()).then_some(usage)
}

pub(crate) const REFUSAL_PREFIX: &str = "上游 Gemini 拒绝了本次生成";

pub(super) fn prompt_block_reason(response: &Value) -> Option<&str> {
    response
        .pointer("/promptFeedback/blockReason")
        .and_then(Value::as_str)
        .filter(|reason| !matches!(*reason, "" | "BLOCK_REASON_UNSPECIFIED"))
}

fn format_refusal(reason: Option<&str>, prompt_level: bool) -> String {
    match reason.map(str::trim).filter(|s| !s.is_empty()) {
        Some(code) if prompt_level => format!("{REFUSAL_PREFIX}（prompt:{code}）"),
        Some(code) => format!("{REFUSAL_PREFIX}（{code}）"),
        None => REFUSAL_PREFIX.to_string(),
    }
}

pub(super) fn refusal_choice(index: u64, stream: bool, reason: Option<&str>) -> Value {
    let mut choice = json!({"index": index, "finish_reason":"content_filter"});
    let mut output = json!({"role":"assistant","refusal":format_refusal(reason, true)});
    if !stream {
        output["content"] = Value::Null;
    }
    choice[if stream { "delta" } else { "message" }] = output;
    choice
}

#[derive(Default)]
pub(super) struct ChoiceState {
    next_call: usize,
    started: bool,
    finished: bool,
}

impl ChoiceState {
    pub(super) fn convert(
        &mut self,
        candidate: &Value,
        index: u64,
        id: &str,
        stream: bool,
    ) -> Result<Option<Value>, String> {
        let parts = candidate
            .pointer("/content/parts")
            .and_then(Value::as_array);
        if self.finished {
            return if parts.is_some_and(|parts| !parts.is_empty()) {
                Err("上游 Vertex 在候选结束后继续发送正文".into())
            } else {
                Ok(None)
            };
        }
        let mut content = String::new();
        let mut thinking = String::new();
        let mut signature = None;
        let mut tools = Vec::new();
        for part in parts.into_iter().flatten() {
            if let Some(call) = part.get("functionCall") {
                let name = call["name"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .ok_or("Vertex 工具调用缺少名称")?;
                let args = call.get("args").cloned().unwrap_or_else(|| json!({}));
                if !args.is_object()
                    || call.get("partialArgs").is_some()
                    || call["willContinue"] == true
                {
                    return Err("Vertex 返回了未完成或格式无效的函数参数".into());
                }
                let call_id = call["id"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("call_{id}_{index}_{}", self.next_call));
                let mut tool = json!({"id":call_id,"type":"function","function":{"name":name,"arguments":args.to_string()}});
                if stream {
                    tool["index"] = json!(self.next_call);
                }
                copy_signature(&mut tool, part["thoughtSignature"].as_str());
                self.next_call += 1;
                tools.push(tool);
            } else if let Some(text) = part["text"].as_str() {
                if part["thought"] == true {
                    thinking.push_str(text);
                } else {
                    content.push_str(text);
                    signature = part["thoughtSignature"].as_str().or(signature);
                }
            } else if let Some(sig) = part["thoughtSignature"].as_str() {
                signature = Some(sig);
            } else if part.as_object().is_some_and(|fields| !fields.is_empty()) {
                return Err("Vertex 原生模式收到不支持的响应内容".into());
            }
        }

        let reason = candidate["finishReason"]
            .as_str()
            .map(|s| s.strip_prefix("FINISH_REASON_").unwrap_or(s));
        let finish = match reason {
            None | Some("" | "UNSPECIFIED") if stream => None,
            Some("STOP") if self.next_call > 0 => Some("tool_calls"),
            Some("STOP" | "OTHER" | "LANGUAGE") => Some("stop"),
            Some(
                "MALFORMED_FUNCTION_CALL"
                | "UNEXPECTED_TOOL_CALL"
                | "TOO_MANY_TOOL_CALLS"
                | "MISSING_THOUGHT_SIGNATURE",
            ) => Some(if self.next_call > 0 { "tool_calls" } else { "stop" }),
            Some("MAX_TOKENS" | "CONTINUATION") => Some("length"),
            Some(
                "SAFETY"
                | "RECITATION"
                | "BLOCKLIST"
                | "PROHIBITED_CONTENT"
                | "SPII"
                | "MODEL_ARMOR"
                | "NO_IMAGE"
                | "IMAGE_OTHER"
                | "IMAGE_SAFETY"
                | "IMAGE_PROHIBITED_CONTENT"
                | "IMAGE_RECITATION",
            ) => Some("content_filter"),
            _ => return Err("Vertex 响应未正常完成或返回了未知结束原因".into()),
        };
        let mut output = json!({});
        if !content.is_empty() {
            output["content"] = json!(content);
        }
        if !thinking.is_empty() {
            output["reasoning_content"] = json!(thinking);
        }
        if !tools.is_empty() {
            output["tool_calls"] = json!(tools);
        }
        if finish == Some("content_filter") {
            output["refusal"] = json!(format_refusal(reason, false));
        }
        copy_signature(&mut output, signature);
        if finish.is_none() && output.as_object().is_some_and(Map::is_empty) {
            return Ok(None);
        }
        if !self.started {
            output["role"] = json!("assistant");
            self.started = true;
        }
        if !stream && output.get("content").is_none() {
            output["content"] = Value::Null;
        }
        let mut choice = json!({"index": index, "finish_reason": finish});
        choice[if stream { "delta" } else { "message" }] = output;
        self.finished = finish.is_some();
        Ok(Some(choice))
    }
}

fn copy_signature(output: &mut Value, signature: Option<&str>) {
    if let Some(signature) = signature {
        output["extra_content"] = json!({"google":{"thought_signature":signature}});
    }
}

pub fn to_chat_completion(response: &Value, model: &str) -> Result<Value, String> {
    let id = chat_id(response);
    let mut choices = Vec::new();
    if let Some(candidates) = response["candidates"].as_array() {
        for (position, candidate) in candidates.iter().enumerate() {
            let index = candidate["index"].as_u64().unwrap_or(position as u64);
            if let Some(choice) = ChoiceState::default().convert(candidate, index, &id, false)? {
                choices.push(choice);
            }
        }
    }
    if choices.is_empty() {
        if let Some(reason) = prompt_block_reason(response) {
            choices.push(refusal_choice(0, false, Some(reason)));
        }
    }
    let mut result = json!({"id":id,"object":"chat.completion","created":created(),"model":model,"choices":choices});
    if let Some(usage) = chat_usage(&response["usageMetadata"]) {
        result["usage"] = Value::Object(usage);
    }
    Ok(result)
}
