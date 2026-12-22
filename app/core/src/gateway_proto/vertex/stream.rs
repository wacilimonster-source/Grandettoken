use super::output::{chat_id, chat_usage, created, prompt_block_reason, refusal_choice, ChoiceState};
use crate::gateway_proto::{
    error::openai_error_value,
    stream::{SseEventBuffer, SseLineReader},
};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

pub struct VertexChatStream {
    lines: SseLineReader,
    events: SseEventBuffer,
    model: String,
    id: Option<String>,
    created: u64,
    choices: BTreeMap<u64, ChoiceState>,
    refused: bool,
    usage: Map<String, Value>,
    send_usage: bool,
    terminal: bool,
}

impl VertexChatStream {
    pub fn new(model: &str, send_usage: bool) -> Self {
        Self {
            lines: SseLineReader::default(),
            events: SseEventBuffer::default(),
            model: model.into(),
            id: None,
            created: created(),
            choices: BTreeMap::new(),
            usage: Map::new(),
            refused: false,
            send_usage,
            terminal: false,
        }
    }

    pub fn usage(&self) -> Option<Value> {
        (!self.usage.is_empty()).then(|| Value::Object(self.usage.clone()))
    }

    pub fn is_terminal(&self) -> bool {
        self.terminal
    }

    pub fn push_bytes(&mut self, bytes: &[u8]) -> Vec<Value> {
        let mut frames = Vec::new();
        for chunk in bytes.chunks(16 * 1024) {
            if self.terminal {
                break;
            }
            let lines = self.lines.feed_bytes(chunk);
            self.read_lines(lines, &mut frames);
        }
        frames
    }

    pub fn finish(&mut self) -> Vec<Value> {
        let mut frames = Vec::new();
        if !self.terminal {
            let lines = self.lines.flush();
            self.read_lines(lines, &mut frames);
            if let Some(event) = self.events.take_event() {
                self.event(&event, &mut frames);
            }
        }
        self.terminal = true;
        if std::mem::take(&mut self.send_usage) {
            if let Some(usage) = self.usage() {
                let mut frame = self.frame(Vec::new());
                frame["usage"] = usage;
                frames.push(frame);
            }
        }
        frames
    }

    fn frame(&self, choices: Vec<Value>) -> Value {
        json!({"id":self.id,"object":"chat.completion.chunk","created":self.created,"model":self.model,"choices":choices})
    }

    fn read_lines(&mut self, lines: Vec<String>, frames: &mut Vec<Value>) {
        for line in lines {
            if self.terminal {
                break;
            }
            if let Some(event) = self.events.feed_line(&line) {
                self.event(&event, frames);
            }
        }
        if !self.terminal && (self.lines.limit_exceeded() || self.events.limit_exceeded()) {
            self.error(
                "上游 Vertex SSE 单行或单事件超过缓冲限制",
                "stream_buffer_limit",
                frames,
            );
        }
    }

    fn event(&mut self, payload: &str, frames: &mut Vec<Value>) {
        if self.terminal {
            return;
        }
        if payload == "[DONE]" {
            self.terminal = true;
            return;
        }
        let Ok(response) = serde_json::from_str::<Value>(payload) else {
            self.error("上游 Vertex SSE 数据不是 JSON", "gateway_protocol", frames);
            return;
        };
        if let Some(usage) = chat_usage(&response["usageMetadata"]) {
            merge_usage(&mut self.usage, usage);
        }
        if response.get("error").is_some_and(|value| !value.is_null()) {
            self.terminal = true;
            frames.push(response);
            return;
        }
        self.id.get_or_insert_with(|| chat_id(&response));
        let mut choices = Vec::new();
        if self.refused {
            return;
        }
        if let Some(candidates) = response["candidates"].as_array() {
            for (position, candidate) in candidates.iter().enumerate() {
                let index = candidate["index"].as_u64().unwrap_or(position as u64);
                if index >= 8 {
                    self.error("上游 Vertex 返回无效的候选索引", "gateway_protocol", frames);
                    return;
                }
                match self.choices.entry(index).or_default().convert(
                    candidate,
                    index,
                    self.id.as_deref().unwrap_or_default(),
                    true,
                ) {
                    Ok(Some(choice)) => choices.push(choice),
                    Ok(None) => {}
                    Err(error) => {
                        self.error(&error, "gateway_protocol", frames);
                        return;
                    }
                }
            }
        }
        if choices.is_empty() && self.choices.is_empty() {
            if let Some(reason) = prompt_block_reason(&response) {
                choices.push(refusal_choice(0, true, Some(reason)));
                self.refused = true;
            }
        }
        if !choices.is_empty() {
            frames.push(self.frame(choices));
        }
    }

    fn error(&mut self, message: &str, code: &str, frames: &mut Vec<Value>) {
        self.terminal = true;
        frames.push(openai_error_value(
            message,
            "gateway_protocol",
            Some(code),
            None,
        ));
    }
}

/// 合并多帧 Vertex `usageMetadata`：保留非递减的最大值，确保前序帧已收到的
/// `cachedContentTokenCount` 不会被后续不含该字段或返回 0 的帧（如 `content_filter`/断流尾帧）覆盖。
fn merge_usage(target: &mut Map<String, Value>, incoming: Map<String, Value>) {
    for (key, value) in incoming {
        match (target.get_mut(&key), value) {
            (Some(Value::Object(existing)), Value::Object(next_obj)) => {
                merge_usage(existing, next_obj);
            }
            (Some(Value::Number(existing)), Value::Number(next_num)) => {
                if let (Some(prev), Some(next)) = (existing.as_u64(), next_num.as_u64()) {
                    if next > prev {
                        *existing = next_num;
                    }
                } else {
                    target.insert(key, Value::Number(next_num));
                }
            }
            (_, next) => {
                target.insert(key, next);
            }
        }
    }
}
