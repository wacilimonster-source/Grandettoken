//! 本地网关纯逻辑辅助：端口校验、请求头解析、预设自动预填、联调结果规范格式化与白名单工具。

use std::collections::BTreeMap;

use tokenscope_core::gateway::http::ChatTestResult;
use tokenscope_core::gateway_proto::sources::{
    AGENT_PLATFORM_DEFAULT_BASE_URL, GEMINI_AISTUDIO_OPENAI_BASE_URL, OPENAI_PRESETS,
};
use tokenscope_core::store::VaultItem;
use tokenscope_runtime::gateway_test::ChannelTestResult;

use crate::gateway_state::{GatewayField, GatewayState};

pub fn parse_port(raw: &str) -> Result<u16, String> {
    raw.trim()
        .parse::<u16>()
        .ok()
        .filter(|&p| p >= 1)
        .ok_or_else(|| "请输入 1 到 65535 的端口".to_string())
}

pub fn split_models(raw: &str) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for part in raw.split([',', '，', '\n', '\r']) {
        let t = part.trim();
        if !t.is_empty() && seen.insert(t.to_string()) {
            out.push(t.to_string());
        }
    }
    out
}

pub fn form_allowed_models(g: &GatewayState) -> Option<Vec<String>> {
    g.model_whitelist.as_deref().map(split_models)
}

/// 严格校验自定义请求头：支持换行或 `;` 分隔，每条必须为 `Name: Value` 且名/值均非空。
pub fn parse_headers(raw: &str) -> Result<BTreeMap<String, String>, String> {
    let mut out = BTreeMap::new();
    for seg in raw.split(['\n', '\r', ';']) {
        let t = seg.trim();
        if t.is_empty() {
            continue;
        }
        let Some((k, v)) = t.split_once(':') else {
            return Err(format!("自定义请求头格式无效（应为 Name: Value）：{t}"));
        };
        let k = k.trim();
        let v = v.trim();
        if k.is_empty() || v.is_empty() {
            return Err(format!("自定义请求头名称或值为空：{t}"));
        }
        out.insert(k.to_string(), v.to_string());
    }
    Ok(out)
}

pub fn filter_custom_patterns(raw: &str) -> Vec<String> {
    split_models(raw)
        .into_iter()
        .filter(|s| s.chars().count() >= 3)
        .collect()
}

pub fn slugify_platform(platform: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in platform.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !out.is_empty() && !prev_dash {
            out.push('-');
            prev_dash = true;
        }
    }
    let trimmed = out.trim_matches('-');
    trimmed.chars().take(16).collect()
}

/// 切 Source / Template / Vault 时自动预填 Base URL 与别名。
pub fn apply_field_prefill(g: &mut GatewayState, field: GatewayField, vault_items: &[VaultItem]) {
    match field {
        GatewayField::Source => match g.source.as_str() {
            "agent_platform" => {
                g.base_url = AGENT_PLATFORM_DEFAULT_BASE_URL.into();
                if g.alias.trim().is_empty() || g.alias == "gemini" {
                    g.alias = "agent".into();
                }
                g.wire = "vertex_native".into();
                g.no_key = false;
            }
            "gemini_aistudio" => {
                g.base_url = GEMINI_AISTUDIO_OPENAI_BASE_URL.into();
                if g.alias.trim().is_empty() || g.alias == "agent" {
                    g.alias = "gemini".into();
                }
                g.wire.clear();
                g.no_key = false;
            }
            _ => {
                if g.base_url == AGENT_PLATFORM_DEFAULT_BASE_URL
                    || g.base_url == GEMINI_AISTUDIO_OPENAI_BASE_URL
                {
                    g.base_url.clear();
                }
                if g.alias == "agent" || g.alias == "gemini" {
                    g.alias.clear();
                }
                g.wire.clear();
            }
        },
        GatewayField::Template => {
            if let Some(p) = OPENAI_PRESETS.iter().find(|x| x.id == g.template) {
                if !p.base_url.is_empty() {
                    g.base_url = p.base_url.into();
                }
                let cur_alias = g.alias.trim();
                let is_preset_alias = OPENAI_PRESETS.iter().any(|x| x.default_alias == cur_alias);
                if cur_alias.is_empty() || is_preset_alias {
                    g.alias = p.default_alias.into();
                }
            }
        }
        GatewayField::Vault => {
            if let Some(item) = vault_items.iter().find(|v| v.id == g.vault_id) {
                if g.source == "openai_compat" && !item.api_endpoint.trim().is_empty() {
                    g.base_url = item.api_endpoint.trim().to_string();
                }
                if g.alias.trim().is_empty() {
                    let slug = slugify_platform(&item.platform);
                    if !slug.is_empty() {
                        g.alias = slug;
                    }
                }
            }
        }
        _ => {}
    }
}

pub fn format_probe_result(res: &ChannelTestResult) -> (bool, String) {
    if res.ok {
        let mut msg = format!("✓ 连通正常 · {}ms", res.latency_ms);
        if let Some(n) = res.fetched_count {
            msg.push_str(&format!(" · {n} 个模型"));
        } else if let Some(m) = res.model.as_deref() {
            msg.push_str(&format!(" · {m}"));
        }
        if let Some(note) = res.note.as_deref().filter(|s| !s.is_empty()) {
            msg.push_str(&format!(" · {note}"));
        }
        (true, msg)
    } else {
        let err = res.error.as_deref().unwrap_or("未知错误");
        (false, format!("✗ 连通异常：{err}"))
    }
}

/// 联调结果规范格式化（绝不输出 Rust Debug `{:?}`；缺 `first_byte_ms` 不写 `0ms`）。
pub fn format_test_chat_summary(res: &ChatTestResult) -> String {
    let mut line1 = vec![
        if res.ok {
            "✓ 通过".to_string()
        } else {
            "✗ 失败".to_string()
        },
        format!("HTTP {}", res.status),
        match res.first_byte_ms {
            Some(ms) => format!("耗时 {}ms（首字 {ms}ms）", res.latency_ms),
            None => format!("耗时 {}ms", res.latency_ms),
        },
        format!("帧 {}", res.frame_count),
    ];
    if let Some(fin) = res.finish_reason.as_deref().filter(|s| !s.is_empty()) {
        line1.push(format!("finish_reason: {fin}"));
    }
    let mut line2 = vec![format!("模型 {} → {}", res.requested_model, res.upstream_model)];
    if res.tool_call_count > 0 {
        line2.push(format!(
            "工具调用 {} 次 ({} 字)",
            res.tool_call_count, res.tool_call_chars
        ));
    }
    if res.prompt_tokens.is_some() || res.completion_tokens.is_some() {
        let pin = res
            .prompt_tokens
            .map(|n| n.to_string())
            .unwrap_or_else(|| "?".into());
        let pout = res
            .completion_tokens
            .map(|n| n.to_string())
            .unwrap_or_else(|| "?".into());
        line2.push(format!("tokens: {pin} / {pout}"));
    }
    let mut lines = vec![line1.join(" · "), line2.join(" · ")];
    if !res.transforms.is_empty() {
        lines.push(format!("参数转换：{}", res.transforms.join(", ")));
    }
    if let Some(note) = res.diag_note.as_deref().filter(|s| !s.is_empty()) {
        lines.push(format!("诊断提示：{note}"));
    }
    if res.thinking.is_empty() && res.ok {
        lines.push("本次响应未返回思维链（reasoning_content 为空）".into());
    }
    if let Some(err) = res.error.as_deref().filter(|s| !s.is_empty()) {
        lines.push(format!("错误：{err}"));
    }
    lines.join("\n")
}

pub fn format_env_snippet(port: &str, key: &str, sample_model: &str, is_claude: bool) -> String {
    let p = port.trim();
    if is_claude {
        format!(
            "ANTHROPIC_BASE_URL=http://127.0.0.1:{p}\nANTHROPIC_AUTH_TOKEN={key}\nANTHROPIC_MODEL={sample_model}"
        )
    } else {
        format!(
            "OPENAI_BASE_URL=http://127.0.0.1:{p}/v1\nOPENAI_API_KEY={key}\n# 模型 ID {sample_model}"
        )
    }
}
