//! 本地模型网关的纯协议与适配逻辑（不依赖 Tauri / Axum，便于 `cargo test` 单测）。
//!
//! 职责：
//! - 三类上游接入定义（`openai_compat` / `agent_platform` / `gemini_aistudio`）与旧配置兼容；
//! - 请求体兼容清洗与 400 自动修复（支持 Agent `tools` / `tool_calls`、Google `thinking_config`、
//!   Agent Platform penalty 白名单）；
//! - 响应与 SSE 流式归一化（统一输出 PocketTavern / SillyTavern 自定义源及主流 Agent 兼容的
//!   OpenAI `reasoning_content`，支持 `<think>` 增量切分与 `extra_content.google.thought` 剥离）；
//! - 密钥脱敏与标准化错误信封。

pub mod anthropic;
pub mod error;
pub mod masking;
pub mod request;
pub mod responses;
pub mod sources;
pub mod stream;
pub mod thinking;
pub(crate) mod vertex;

use serde::{Deserialize, Serialize};

/// 网关接收 Chat Completions 请求时可选择的上游协议。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum OpenAiWire {
    #[default]
    ChatCompletions,
    Responses,
    VertexNative,
}

impl OpenAiWire {
    pub fn default_for_channel(source: GatewaySourceKind, base_url: &str) -> Self {
        if source == GatewaySourceKind::AgentPlatform && sources::vertex_models_root(base_url).is_some() {
            Self::VertexNative
        } else {
            Self::ChatCompletions
        }
    }

    pub fn validate_channel(self, source: GatewaySourceKind, base_url: &str) -> Result<(), String> {
        match self {
            Self::Responses if source != GatewaySourceKind::OpenAiCompat => {
                Err("Responses 协议仅适用于 OpenAI 兼容渠道".into())
            }
            Self::VertexNative if source != GatewaySourceKind::AgentPlatform => {
                Err("Vertex 原生协议仅适用于 Agent Platform 渠道".into())
            }
            Self::VertexNative if sources::vertex_models_root(base_url).is_none() => {
                Err("Vertex 原生协议需要官方项目的 /endpoints/openapi 地址，自定义地址请选择 OpenAI 兼容".into())
            }
            _ => Ok(()),
        }
    }

    pub(crate) fn request_url(self, base_url: &str, model: &str, stream: bool) -> Result<String, String> {
        let base_url = base_url.trim_end_matches('/');
        match self {
            Self::ChatCompletions => Ok(format!("{base_url}/chat/completions")),
            Self::Responses => Ok(format!("{base_url}/responses")),
            Self::VertexNative => vertex::request_url(base_url, model, stream),
        }
    }

    pub fn base_url_input(self, url: &str) -> &str {
        let url = url.trim().trim_end_matches('/');
        let authority_and_path = url.split_once("://").map_or(url, |(_, rest)| rest);
        if self == Self::Responses && authority_and_path.ends_with("/responses") {
            return url.strip_suffix("/responses").unwrap_or(url);
        }
        url
    }
}

/// 三类网关接入源。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GatewaySourceKind {
    OpenAiCompat,
    AgentPlatform,
    GeminiAiStudio,
}

impl GatewaySourceKind {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "openai_compat" | "openai" | "custom" | "hapi" | "inkstone" => Some(Self::OpenAiCompat),
            "agent_platform" => Some(Self::AgentPlatform),
            "gemini_aistudio" | "gemini" => Some(Self::GeminiAiStudio),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::OpenAiCompat => "openai_compat",
            Self::AgentPlatform => "agent_platform",
            Self::GeminiAiStudio => "gemini_aistudio",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::OpenAiCompat => "OpenAI 兼容端点",
            Self::AgentPlatform => "Agent Platform",
            Self::GeminiAiStudio => "Gemini AI Studio",
        }
    }
}

/// 响应端思维链归一策略。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThinkingMode {
    /// 自动归一：字段统一到 `reasoning_content`，剥离 `google.thought`，并自动切分开头 `<think>`/`<thinking>`/`<thought>` 标签。
    #[default]
    Auto,
    /// 仅转换结构化字段（`reasoning`/`thinking`/`google.thought` → `reasoning_content`），不切分正文标签。
    FieldsOnly,
    /// 仅改写 `model` 与标准 SSE 帧，思维链原样透传。
    Passthrough,
}

impl ThinkingMode {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "fields_only" => Self::FieldsOnly,
            "passthrough" => Self::Passthrough,
            _ => Self::Auto,
        }
    }
}

/// Google 系（Gemini AI Studio / Agent Platform）思考摘要请求策略。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThoughtRequestPolicy {
    /// 跟随客户端传入的 `include_reasoning` 或 `reasoning_effort`。
    #[default]
    FollowClient,
    /// 对不支持传 `include_reasoning` 的通用 Agent 客户端，除非 `reasoning_effort == "none"`，默认请求思考摘要。
    ForceInclude,
}

impl ThoughtRequestPolicy {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "force_include" => Self::ForceInclude,
            _ => Self::FollowClient,
        }
    }
}

/// Vertex 原生渠道安全过滤阈值策略。
///
/// 仅对可配置安全类别生效；Google 硬性 `PROHIBITED_CONTENT` 等底线拦截仍由上游决定。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum VertexSafetyPolicy {
    /// 不主动下发 `safetySettings`（跟随 Vertex 上游默认阈值；若客户端显式传入则原样透传）。
    #[default]
    Default,
    /// 对 5 类可配置安全类别下发 `OFF` 阈值（不覆盖客户端显式传入的 `safetySettings`）。
    Off,
}

impl VertexSafetyPolicy {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "off" => Self::Off,
            _ => Self::Default,
        }
    }
}

/// 剥离从网页/聊天软件复制密钥或请求头时混入的换行、零宽字符与 NBSP。
pub fn strip_paste_artifacts(raw: &str) -> String {
    raw.trim()
        .chars()
        .filter(|&c| {
            !matches!(
                c,
                '\r' | '\n' | '\t' | '\u{00A0}' | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{FEFF}'
            )
        })
        .collect()
}

/// 检查 HTTP 请求头值是否只包含合法可见 ASCII / 空白字符（防止 reqwest / Node 报错）。
pub fn validate_header_value(name: &str, value: &str) -> Result<(), String> {
    if let Some(bad) = value
        .chars()
        .find(|&c| c < ' ' && c != '\t' || c as u32 > 0x7E)
    {
        return Err(format!(
            "请求头「{name}」包含非法字符（U+{:04X}），请检查是否复制了中文或不可见控制符",
            bad as u32
        ));
    }
    Ok(())
}

const RETIRED_GROUP_ALIAS: &str = "group";

pub fn retired_model_hint(model_id: &str) -> Option<&'static str> {
    let (alias, _) = model_id.split_once('/')?;
    alias.eq_ignore_ascii_case(RETIRED_GROUP_ALIAS)
        .then_some("旧路由组模型已停用，请从模型目录选择「渠道别名/模型」")
}

/// 校验并规范化调用别名：小写英文字母、数字、连字符、下划线，1..=32 字符。
pub fn normalize_alias(raw: &str) -> Result<String, String> {
    let alias = raw.trim().to_ascii_lowercase();
    // 避免旧客户端的 group/<id> 请求误发到新渠道。
    if alias == RETIRED_GROUP_ALIAS {
        return Err("别名 group 保留给已停用的模型 ID，请换一个别名".into());
    }
    if alias.is_empty()
        || alias.len() > 32
        || !alias
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-' || c == b'_')
    {
        return Err("别名只能包含英文字母、数字、连字符和下划线（1 到 32 字）".into());
    }
    Ok(alias)
}
