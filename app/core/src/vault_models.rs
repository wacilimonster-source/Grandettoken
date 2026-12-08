//! 密钥箱统一模型目录：按密钥条目的接入源路由、协议端点解析与复制文本格式化。

use serde::{Deserialize, Serialize};

use crate::gateway_proto::sources::{
    normalize_base_url, AGENT_PLATFORM_DEFAULT_BASE_URL, GEMINI_AISTUDIO_OPENAI_BASE_URL,
};
use crate::models::{self, ApiProtocol, Price};
use crate::providers::four_s_api_hosts;
use crate::store::VaultItem;

/// 单把密钥对应的模型目录适配器类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VaultModelAdapter {
    FourSapi,
    OpenCodeGo,
    GeminiAiStudio,
    AgentPlatform,
    OpenAiCompat,
}

impl VaultModelAdapter {
    pub fn label(self) -> &'static str {
        match self {
            Self::FourSapi => "4SAPI（含单价）",
            Self::OpenCodeGo => "OpenCode Go（按模型区分协议）",
            Self::GeminiAiStudio => "Gemini AI Studio",
            Self::AgentPlatform => "Agent Platform (Vertex)",
            Self::OpenAiCompat => "OpenAI 兼容",
        }
    }
}

/// 根据密钥箱条目的接入类型、端点域名和平台名自动识别适配器。
pub fn detect_adapter(item: &VaultItem) -> VaultModelAdapter {
    match item.api_kind.trim().to_ascii_lowercase().as_str() {
        "gemini_aistudio" | "gemini" => return VaultModelAdapter::GeminiAiStudio,
        "agent_platform" | "vertex" => return VaultModelAdapter::AgentPlatform,
        _ => {}
    }
    let ep = item.api_endpoint.trim();
    let host = extract_host(ep);
    if !host.is_empty() {
        if four_s_api_hosts()
            .iter()
            .any(|h| host == h.to_ascii_lowercase() || host.ends_with(&format!(".{}", h.to_ascii_lowercase())))
        {
            return VaultModelAdapter::FourSapi;
        }
        if host == "opencode.ai" || host.ends_with(".opencode.ai") {
            return VaultModelAdapter::OpenCodeGo;
        }
        if host == "generativelanguage.googleapis.com" {
            return VaultModelAdapter::GeminiAiStudio;
        }
        if host == "aiplatform.googleapis.com" || host.ends_with("-aiplatform.googleapis.com") {
            return VaultModelAdapter::AgentPlatform;
        }
    }
    let p = item.platform.trim().to_ascii_lowercase();
    if p == "4sapi" {
        VaultModelAdapter::FourSapi
    } else if p == "opencode go" || p == "opencode-go" {
        VaultModelAdapter::OpenCodeGo
    } else if p == "gemini ai studio" || p == "gemini aistudio" {
        VaultModelAdapter::GeminiAiStudio
    } else if p == "agent platform" || p == "vertex" || p == "vertex ai" {
        VaultModelAdapter::AgentPlatform
    } else {
        VaultModelAdapter::OpenAiCompat
    }
}

/// 推导条目用于拉取/展示的有效 Base URL；OpenAI 兼容且未填端点时返回 None。
pub fn effective_base_url(item: &VaultItem) -> Option<String> {
    let ep = item.api_endpoint.trim();
    if !ep.is_empty() {
        return normalize_base_url(ep).ok().or_else(|| Some(ep.trim_end_matches('/').to_string()));
    }
    match detect_adapter(item) {
        VaultModelAdapter::FourSapi => Some("https://4sapi.com/v1".into()),
        VaultModelAdapter::OpenCodeGo => Some("https://opencode.ai/inference/go/openai/v1".into()),
        VaultModelAdapter::GeminiAiStudio => Some(GEMINI_AISTUDIO_OPENAI_BASE_URL.into()),
        VaultModelAdapter::AgentPlatform => Some(AGENT_PLATFORM_DEFAULT_BASE_URL.into()),
        VaultModelAdapter::OpenAiCompat => None,
    }
}

/// 按适配器与模型 ID 解析协议、接入地址（Base URL）与完整请求端点（Endpoint）。
pub fn resolve_model_endpoint(
    adapter: VaultModelAdapter,
    base_url: &str,
    model: &str,
) -> (Option<ApiProtocol>, String, String) {
    if adapter == VaultModelAdapter::OpenCodeGo {
        return match models::api_protocol("opencode-go", model) {
            Some(p) => {
                let base = p.base_url().to_string();
                let ep = p.endpoint(&base, model);
                (Some(p), base, ep)
            }
            None => (None, String::new(), String::new()),
        };
    }
    let base = base_url.trim().trim_end_matches('/').to_string();
    let proto = ApiProtocol::OpenAiChatCompletions;
    let ep = if base.is_empty() {
        String::new()
    } else {
        proto.endpoint(&base, model)
    };
    (Some(proto), base, ep)
}

/// 单行可用模型视图（可序列化缓存到 SQLite settings）。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct VaultModelRow {
    pub id: String,
    #[serde(default)]
    pub vendor: String,
    #[serde(default)]
    pub context: Option<String>,
    #[serde(default)]
    pub multimodal: Option<bool>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub api_protocol: Option<ApiProtocol>,
    /// 该模型对应的接入地址（Base URL）
    #[serde(default)]
    pub base_url: String,
    /// 该模型对应的完整请求端点
    #[serde(default)]
    pub endpoint: String,
    /// 4SAPI 单价（仅确定可折算时有值，绝不编造 0）
    #[serde(default)]
    pub price_input: Option<f64>,
    #[serde(default)]
    pub price_output: Option<f64>,
    #[serde(default)]
    pub price_per_call: Option<f64>,
    #[serde(default)]
    pub price_tiered: bool,
    /// 是否来自用户手动补充
    #[serde(default)]
    pub manual: bool,
}

impl VaultModelRow {
    pub fn apply_price(&mut self, p: &Price) {
        self.price_input = p.input;
        self.price_output = p.output;
        self.price_per_call = p.per_call;
        self.price_tiered = p.tiered;
    }

    pub fn price_rank(&self) -> f64 {
        if let Some(i) = self.price_input {
            i
        } else if let Some(pc) = self.price_per_call {
            pc
        } else {
            -1.0
        }
    }
}

/// 单把密钥缓存的可用模型目录（严格只包含当前密钥可用模型 ∪ 手动补充模型）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultModelCatalog {
    pub vault_id: String,
    pub adapter: VaultModelAdapter,
    pub fetched_at: i64,
    pub host: String,
    pub base_url: String,
    pub has_price: bool,
    #[serde(default)]
    pub key_fp: String,
    #[serde(default)]
    pub note: Option<String>,
    pub rows: Vec<VaultModelRow>,
}

/// 格式化「复制三件套」（协议 / 接入地址 / 完整端点 / 模型名称 / API Key）。
pub fn format_triple(
    proto: ApiProtocol,
    base_url: &str,
    endpoint: &str,
    model: &str,
    key: &str,
) -> String {
    format!(
        "接口协议:{}\n接入地址:{base_url}\n完整端点:{endpoint}\n模型名称:{model}\nAPI Key:{key}",
        proto.label()
    )
}

/// 格式化「复制全部（不含密钥）」。
pub fn format_config_no_key(
    proto: Option<ApiProtocol>,
    base_url: &str,
    endpoint: &str,
    model: &str,
) -> String {
    let proto_label = proto
        .map(ApiProtocol::label)
        .unwrap_or("官网未标注协议，暂停自动接入");
    format!(
        "模型名: {model}\n接口协议: {proto_label}\n接口地址: {base_url}\n完整端点: {endpoint}"
    )
}

fn extract_host(url: &str) -> String {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let rest = trimmed.split_once("://").map(|(_, r)| r).unwrap_or(trimmed);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    let host_port = authority.rsplit('@').next().unwrap_or(authority);
    host_port
        .split(':')
        .next()
        .unwrap_or(host_port)
        .to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_item(platform: &str, ep: &str, kind: &str) -> VaultItem {
        VaultItem {
            id: "v1".into(),
            platform: platform.into(),
            label: "主号".into(),
            api_endpoint: ep.into(),
            api_kind: kind.into(),
            ..Default::default()
        }
    }

    #[test]
    fn detects_adapter_by_explicit_kind_host_and_platform() {
        assert_eq!(
            detect_adapter(&mk_item("任意", "https://4sapi.cn/v1", "")),
            VaultModelAdapter::FourSapi
        );
        assert_eq!(
            detect_adapter(&mk_item("OpenCode Go", "https://opencode.ai/inference/go/openai/v1", "")),
            VaultModelAdapter::OpenCodeGo
        );
        assert_eq!(
            detect_adapter(&mk_item("Gemini", "https://generativelanguage.googleapis.com/v1beta/openai", "")),
            VaultModelAdapter::GeminiAiStudio
        );
        assert_eq!(
            detect_adapter(&mk_item("自定义", "https://my-proxy.example.com/v1", "agent_platform")),
            VaultModelAdapter::AgentPlatform
        );
        assert_eq!(
            detect_adapter(&mk_item("DeepSeek", "https://api.deepseek.com/v1", "")),
            VaultModelAdapter::OpenAiCompat
        );
    }

    #[test]
    fn opencode_go_resolves_per_model_protocol_and_rejects_unknown() {
        let (p, base, ep) = resolve_model_endpoint(
            VaultModelAdapter::OpenCodeGo,
            "https://opencode.ai/inference/go/openai/v1",
            "claude-haiku-5-5",
        );
        assert_eq!(p, Some(ApiProtocol::AnthropicMessages));
        assert_eq!(base, "https://opencode.ai/inference/go/anthropic/v1");
        assert_eq!(ep, "https://opencode.ai/inference/go/anthropic/v1/messages");

        let (p2, base2, ep2) = resolve_model_endpoint(
            VaultModelAdapter::OpenCodeGo,
            "https://opencode.ai/inference/go/openai/v1",
            "unknown-future-model",
        );
        assert!(p2.is_none());
        assert!(base2.is_empty() && ep2.is_empty());
    }

    #[test]
    fn formats_triple_and_no_key_text_cleanly() {
        let t = format_triple(
            ApiProtocol::OpenAiChatCompletions,
            "https://api.deepseek.com/v1",
            "https://api.deepseek.com/v1/chat/completions",
            "deepseek-chat",
            "sk-test-1234",
        );
        assert!(t.contains("接口协议:OpenAI Chat Completions"));
        assert!(t.contains("接入地址:https://api.deepseek.com/v1"));
        assert!(t.contains("模型名称:deepseek-chat"));
        assert!(t.contains("API Key:sk-test-1234"));

        let nk = format_config_no_key(
            None,
            "",
            "",
            "unknown-model",
        );
        assert!(nk.contains("官网未标注协议"));
        assert!(!nk.contains("sk-test-1234"));
    }
}
