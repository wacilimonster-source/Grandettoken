//! Encode a completed JSON reply for a caller that requested SSE.
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};

pub(super) fn completion_frames(
    value: &Value,
    include_usage: bool,
    expected_choices: Option<u64>,
) -> Result<Vec<String>, String> {
    static NEXT_ID: AtomicU64 = AtomicU64::new(0);
    let choices = value["choices"]
        .as_array()
        .ok_or("上游 JSON 缺少 choices")?;
    let mut deltas = Vec::with_capacity(choices.len());
    let mut finishes = Vec::with_capacity(choices.len());
    let mut indices = std::collections::BTreeSet::new();
    for (ordinal, choice) in choices.iter().enumerate() {
        let index = choice["index"].as_u64().unwrap_or(ordinal as u64);
        if !indices.insert(index) {
            return Err("上游 JSON 含重复的 choice 索引".into());
        }
        let reason = choice["finish_reason"]
            .as_str()
            .filter(|r| !r.is_empty())
            .ok_or("上游 JSON 补全缺少结束原因")?;
        let mut delta = choice["message"].clone();
        if let Some(calls) = delta.get_mut("tool_calls").and_then(Value::as_array_mut) {
            for (index, call) in calls.iter_mut().enumerate() {
                let call = call.as_object_mut().ok_or("上游 JSON 工具调用不是对象")?;
                call.insert("index".into(), json!(index));
            }
        }
        deltas.push(json!({"index":index,"delta":delta,"finish_reason":null}));
        finishes.push(json!({"index":index,"delta":{},"finish_reason":reason}));
    }
    // Compare against the contiguous range rather than allocating from the request's n.
    if let Some(n) = expected_choices {
        if (choices.len() as u64) < n || !indices.iter().take(n as usize).copied().eq(0..n) {
            return Err("上游 JSON 补全缺少请求的 choice".into());
        }
    }
    let now = super::now_unix();
    let id = value["id"]
        .as_str()
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| format!("chatcmpl-{now}-{}", NEXT_ID.fetch_add(1, Ordering::Relaxed)));
    let mut chunk = json!({"id":id,"object":"chat.completion.chunk","model":value["model"],
        "created":value["created"].as_u64().unwrap_or(now as u64)});
    if let Some(fingerprint) = value.get("system_fingerprint") {
        chunk["system_fingerprint"] = fingerprint.clone();
    }
    if include_usage {
        chunk["usage"] = Value::Null;
    }
    let mut frames = Vec::with_capacity(4);
    for rows in [deltas, finishes] {
        chunk["choices"] = Value::Array(rows);
        frames.push(format!("data: {chunk}\n\n"));
    }
    if include_usage && value["usage"].is_object() {
        chunk["choices"] = json!([]);
        chunk["usage"] = value["usage"].clone();
        frames.push(format!("data: {chunk}\n\n"));
    }
    frames.push("data: [DONE]\n\n".into());
    Ok(frames)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_tool_identity_choice_order_and_optional_usage() {
        let value = json!({"id":"fixture","model":"model", "choices":[
            {"index":0,"message":{"tool_calls":[{"id":"call_fixture","type":"function","function":{"name":"sample","arguments":"{}"}}]},"finish_reason":"tool_calls"},
            {"index":1,"message":{"content":"answer"},"finish_reason":"stop"}
        ],"usage":{"total_tokens":9}});
        assert!(completion_frames(&value, true, Some(3)).is_err());
        let frames = completion_frames(&value, true, Some(2)).unwrap();
        let decode = |frame: &str| {
            serde_json::from_str::<Value>(frame.strip_prefix("data: ").unwrap()).unwrap()
        };
        let delta = decode(&frames[0]);
        assert_eq!(
            delta["choices"][0]["delta"]["tool_calls"][0]["id"],
            "call_fixture"
        );
        assert_eq!(delta["choices"][0]["delta"]["tool_calls"][0]["index"], 0);
        assert_eq!(delta["choices"][1]["delta"]["content"], "answer");
        assert_eq!(
            decode(&frames[1])["choices"][0]["finish_reason"],
            "tool_calls"
        );
        assert_eq!(decode(&frames[2])["usage"]["total_tokens"], 9);
        assert_eq!(frames.last().unwrap(), "data: [DONE]\n\n");
        assert!(!completion_frames(&value, false, None)
            .unwrap()
            .concat()
            .contains("total_tokens"));
    }
}
