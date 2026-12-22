//! 网关请求前缀稳定度追踪与上游缓存命中归因（仅存 SHA-256 与估算字节长度，严禁保存消息原文）。
//!
//! 按 `(channel_id, upstream_model)` 记录上一轮请求的分段哈希（如 `systemInstruction`、
//! `tools`、`contents[0..k]`），与本轮逐段比对后生成：
//! - 客户端前缀稳定占比（`stable_pct`）；
//! - 首个发生变化的位置（`first_diff`，纯尾部追加或完全一致时为 `None`）；
//! - 结合上游实际 `cached_prompt_tokens` 的归因标签，一眼区分「客户端前缀被破坏」与「前缀未变但上游副本未命中」。

use crate::gateway_proto::OpenAiWire;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

const MAX_TRACKED_KEYS: usize = 128;
/// 触发「前缀稳定但上游未命中」告警归因的最小 prompt token 门槛（过短请求上游本就不触发隐式缓存）。
pub(crate) const CACHE_ATTRIBUTION_MIN_PROMPT_TOKENS: u64 = 2048;

#[derive(Clone, Debug, PartialEq, Eq)]
struct SegmentDigest {
    label: String,
    sha256: [u8; 32],
    weight_bytes: usize,
}

#[derive(Clone, Debug)]
struct PrefixSnapshot {
    segments: Vec<SegmentDigest>,
    total_bytes: usize,
    updated_at: i64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PrefixComparison {
    pub stable_pct: Option<f64>,
    pub first_diff: Option<String>,
    pub pure_append: bool,
    pub total_bytes: usize,
}

#[derive(Default)]
pub struct PrefixStabilityTracker {
    entries: BTreeMap<(String, String), PrefixSnapshot>,
}

impl PrefixStabilityTracker {
    /// 提取当前请求的分段哈希，与同 `(channel_id, upstream_model)` 上一轮快照比对并更新内存基线。
    pub fn observe(
        &mut self,
        channel_id: &str,
        upstream_model: &str,
        wire: OpenAiWire,
        body: &Value,
        now: i64,
    ) -> PrefixComparison {
        let curr = build_snapshot(wire, body, now);
        let key = (channel_id.to_string(), upstream_model.to_string());
        let comparison = match self.entries.get(&key) {
            Some(prev) => compare_snapshots(prev, &curr),
            None => PrefixComparison {
                stable_pct: None,
                first_diff: None,
                pure_append: false,
                total_bytes: curr.total_bytes,
            },
        };
        if !self.entries.contains_key(&key) && self.entries.len() >= MAX_TRACKED_KEYS {
            if let Some(oldest_key) = self
                .entries
                .iter()
                .min_by_key(|(_, snap)| snap.updated_at)
                .map(|(k, _)| k.clone())
            {
                self.entries.remove(&oldest_key);
            }
        }
        self.entries.insert(key, curr);
        comparison
    }

    pub fn clear_channel(&mut self, channel_id: &str) {
        self.entries.retain(|(cid, _), _| cid != channel_id);
    }
}

fn hash_value(label: String, value: &Value) -> SegmentDigest {
    let bytes = serde_json::to_vec(value).unwrap_or_default();
    let digest: [u8; 32] = Sha256::digest(&bytes).into();
    SegmentDigest {
        label,
        sha256: digest,
        weight_bytes: bytes.len(),
    }
}

fn build_snapshot(wire: OpenAiWire, body: &Value, now: i64) -> PrefixSnapshot {
    let mut segments = Vec::new();
    match wire {
        OpenAiWire::VertexNative => {
            if let Some(sys) = body.get("systemInstruction").filter(|v| !v.is_null()) {
                segments.push(hash_value("systemInstruction".into(), sys));
            }
            let tools = body.get("tools").filter(|v| !v.is_null());
            let tool_cfg = body.get("toolConfig").filter(|v| !v.is_null());
            if tools.is_some() || tool_cfg.is_some() {
                let combined = json!({"tools": tools, "toolConfig": tool_cfg});
                segments.push(hash_value("tools".into(), &combined));
            }
            if let Some(contents) = body.get("contents").and_then(Value::as_array) {
                for (i, item) in contents.iter().enumerate() {
                    segments.push(hash_value(format!("contents[{i}]"), item));
                }
            }
        }
        OpenAiWire::ChatCompletions => {
            if let Some(tools) = body.get("tools").filter(|v| !v.is_null()) {
                segments.push(hash_value("tools".into(), tools));
            }
            if let Some(messages) = body.get("messages").and_then(Value::as_array) {
                for (i, item) in messages.iter().enumerate() {
                    segments.push(hash_value(format!("messages[{i}]"), item));
                }
            }
        }
        OpenAiWire::Responses => {
            if let Some(inst) = body.get("instructions").filter(|v| !v.is_null()) {
                segments.push(hash_value("instructions".into(), inst));
            }
            if let Some(tools) = body.get("tools").filter(|v| !v.is_null()) {
                segments.push(hash_value("tools".into(), tools));
            }
            if let Some(input) = body.get("input").filter(|v| !v.is_null()) {
                if let Some(arr) = input.as_array() {
                    for (i, item) in arr.iter().enumerate() {
                        segments.push(hash_value(format!("input[{i}]"), item));
                    }
                } else {
                    segments.push(hash_value("input".into(), input));
                }
            }
        }
    }
    let total_bytes = segments.iter().map(|s| s.weight_bytes).sum();
    PrefixSnapshot {
        segments,
        total_bytes,
        updated_at: now,
    }
}

fn compare_snapshots(prev: &PrefixSnapshot, curr: &PrefixSnapshot) -> PrefixComparison {
    let common = prev.segments.len().min(curr.segments.len());
    let mut matched_count = 0usize;
    let mut matched_bytes = 0usize;
    while matched_count < common {
        let p = &prev.segments[matched_count];
        let c = &curr.segments[matched_count];
        if p.label == c.label && p.sha256 == c.sha256 {
            matched_bytes = matched_bytes.saturating_add(c.weight_bytes);
            matched_count += 1;
        } else {
            break;
        }
    }
    let stable_pct = if curr.total_bytes == 0 {
        if prev.total_bytes == 0 {
            100.0
        } else {
            0.0
        }
    } else {
        (((matched_bytes as f64 / curr.total_bytes as f64) * 1000.0).round() / 10.0)
            .clamp(0.0, 100.0)
    };

    if matched_count == prev.segments.len() {
        PrefixComparison {
            stable_pct: Some(stable_pct),
            first_diff: None,
            pure_append: true,
            total_bytes: curr.total_bytes,
        }
    } else if matched_count == curr.segments.len() {
        PrefixComparison {
            stable_pct: Some(stable_pct),
            first_diff: Some(format!("{}(truncated)", prev.segments[matched_count].label)),
            pure_append: false,
            total_bytes: curr.total_bytes,
        }
    } else {
        let p_label = &prev.segments[matched_count].label;
        let c_label = &curr.segments[matched_count].label;
        let diff_label = if p_label == c_label {
            c_label.clone()
        } else if p_label == "systemInstruction" || c_label == "systemInstruction" {
            "systemInstruction".into()
        } else if p_label == "instructions" || c_label == "instructions" {
            "instructions".into()
        } else if p_label == "tools" || c_label == "tools" {
            "tools".into()
        } else {
            c_label.clone()
        };
        PrefixComparison {
            stable_pct: Some(stable_pct),
            first_diff: Some(diff_label),
            pure_append: false,
            total_bytes: curr.total_bytes,
        }
    }
}

/// 综合客户端前缀稳定度与上游实际缓存命中，生成可读归因结论（不含任何原文）。
pub fn attribute_cache_outcome(
    status: u16,
    finish_reason: Option<&str>,
    prompt_tokens: Option<u64>,
    cached_prompt_tokens: Option<u64>,
    prefix_stable_pct: Option<f64>,
    prefix_first_diff: Option<&str>,
) -> Option<String> {
    if status >= 400 {
        return None;
    }
    if finish_reason == Some("content_filter") {
        return Some(
            "安全拦截（秒拒不写热缓存，易致后续缓存断链；Vertex 原生渠道可检查安全过滤设置）"
                .into(),
        );
    }
    let hit_pct = prompt_tokens
        .filter(|&p| p > 0)
        .map(|p| (cached_prompt_tokens.unwrap_or(0).min(p) as f64 / p as f64) * 100.0);

    let stable = prefix_stable_pct?;
    if let Some(diff) = prefix_first_diff {
        if hit_pct.is_some_and(|h| h >= 50.0) {
            Some(format!(
                "客户端前缀部分变动（首个变化 {diff}，稳定 {stable:.1}%），上游仍命中"
            ))
        } else {
            Some(format!(
                "客户端前缀被破坏（首个变化 {diff}，稳定 {stable:.1}%）"
            ))
        }
    } else if prompt_tokens.unwrap_or(0) >= CACHE_ATTRIBUTION_MIN_PROMPT_TOKENS
        && stable >= 60.0
        && hit_pct.is_some_and(|h| h < 50.0)
    {
        Some(format!(
            "前缀未变（稳定 {stable:.1}%），但上游缓存未命中（疑似副本漂移或缓存过期）"
        ))
    } else if hit_pct.is_some_and(|h| h >= 50.0) {
        Some(format!("前缀稳定（{stable:.1}%），上游缓存命中"))
    } else {
        None
    }
}

/// 判定该条请求是否应向 `diag.log` 额外落一条前缀/缓存归因诊断行（避免短请求或正常高命中刷屏）。
pub fn should_log_cache_diag(
    status: u16,
    prompt_tokens: Option<u64>,
    cached_prompt_tokens: Option<u64>,
    prefix_stable_pct: Option<f64>,
    prefix_first_diff: Option<&str>,
) -> bool {
    if status >= 400 || prefix_stable_pct.is_none() {
        return false;
    }
    let Some(prompt) = prompt_tokens.filter(|&p| p >= CACHE_ATTRIBUTION_MIN_PROMPT_TOKENS) else {
        return false;
    };
    let hit_ratio = cached_prompt_tokens.unwrap_or(0).min(prompt) as f64 / prompt as f64;
    hit_ratio < 0.5 || prefix_first_diff.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn vertex_prefix_tracker_detects_pure_append_mid_mutation_and_model_isolation() {
        let mut tracker = PrefixStabilityTracker::default();
        let req1 = json!({
            "systemInstruction": {"parts": [{"text": "固定系统设定"}]},
            "contents": [
                {"role": "user", "parts": [{"text": "第0轮很长的背景上下文".repeat(20)}]},
                {"role": "model", "parts": [{"text": "第1轮回复"}]}
            ]
        });
        let c1 = tracker.observe("ch1", "google/gemini-4-neon", OpenAiWire::VertexNative, &req1, 100);
        assert_eq!(c1.stable_pct, None);
        assert_eq!(c1.first_diff, None);

        // 纯尾部追加：前缀完全未变，first_diff 为 None，stable_pct 高
        let req2 = json!({
            "systemInstruction": {"parts": [{"text": "固定系统设定"}]},
            "contents": [
                {"role": "user", "parts": [{"text": "第0轮很长的背景上下文".repeat(20)}]},
                {"role": "model", "parts": [{"text": "第1轮回复"}]},
                {"role": "user", "parts": [{"text": "新追问"}]}
            ]
        });
        let c2 = tracker.observe("ch1", "google/gemini-4-neon", OpenAiWire::VertexNative, &req2, 110);
        assert!(c2.pure_append);
        assert_eq!(c2.first_diff, None);
        assert!(c2.stable_pct.unwrap() > 80.0);

        // 中段 contents[1] 发生变化：精准定位 contents[1]
        let req3 = json!({
            "systemInstruction": {"parts": [{"text": "固定系统设定"}]},
            "contents": [
                {"role": "user", "parts": [{"text": "第0轮很长的背景上下文".repeat(20)}]},
                {"role": "model", "parts": [{"text": "被改写的第1轮回复"}]},
                {"role": "user", "parts": [{"text": "新追问"}]}
            ]
        });
        let c3 = tracker.observe("ch1", "google/gemini-4-neon", OpenAiWire::VertexNative, &req3, 120);
        assert!(!c3.pure_append);
        assert_eq!(c3.first_diff.as_deref(), Some("contents[1]"));
        assert!(c3.stable_pct.unwrap() > 50.0);

        // systemInstruction 变化：精准定位 systemInstruction，稳定度归 0
        let req4 = json!({
            "systemInstruction": {"parts": [{"text": "改动了时间戳的系统设定"}]},
            "contents": req3["contents"].clone()
        });
        let c4 = tracker.observe("ch1", "google/gemini-4-neon", OpenAiWire::VertexNative, &req4, 130);
        assert_eq!(c4.first_diff.as_deref(), Some("systemInstruction"));
        assert_eq!(c4.stable_pct, Some(0.0));

        // 不同模型相互隔离，首轮为 None
        let other = tracker.observe("ch1", "google/gemini-4-hydrogen", OpenAiWire::VertexNative, &req4, 140);
        assert_eq!(other.stable_pct, None);
    }

    #[test]
    fn attribution_distinguishes_client_break_vs_upstream_drift_vs_safety() {
        let drift = attribute_cache_outcome(200, Some("stop"), Some(60000), None, Some(96.5), None)
            .expect("drift");
        assert!(drift.contains("前缀未变") && drift.contains("副本漂移"));

        let broken = attribute_cache_outcome(
            200,
            Some("stop"),
            Some(60000),
            Some(664),
            Some(12.0),
            Some("contents[4]"),
        )
        .expect("broken");
        assert!(broken.contains("客户端前缀被破坏") && broken.contains("contents[4]"));

        let hit = attribute_cache_outcome(
            200,
            Some("stop"),
            Some(60000),
            Some(56000),
            Some(95.0),
            None,
        )
        .expect("hit");
        assert!(hit.contains("上游缓存命中"));

        let safety = attribute_cache_outcome(
            200,
            Some("content_filter"),
            Some(60000),
            None,
            Some(95.0),
            None,
        )
        .expect("safety");
        assert!(safety.contains("安全拦截") && safety.contains("缓存断链"));

        assert!(should_log_cache_diag(200, Some(60000), Some(0), Some(95.0), None));
        assert!(should_log_cache_diag(200, Some(60000), Some(50000), Some(40.0), Some("contents[4]")));
        assert!(!should_log_cache_diag(200, Some(60000), Some(55000), Some(95.0), None));
        assert!(!should_log_cache_diag(200, Some(500), Some(0), Some(95.0), None));
    }
}
