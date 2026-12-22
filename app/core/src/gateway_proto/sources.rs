//! 三类上游接入定义、模板预设、Base URL 规范化与鉴权头策略。

use super::{strip_paste_artifacts, validate_header_value, GatewaySourceKind};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// PocketTavern 同款 Agent Platform 默认端点（Google Vertex AI OpenAI 兼容入口）。
pub const AGENT_PLATFORM_DEFAULT_BASE_URL: &str =
    "https://aiplatform.googleapis.com/v1/projects/project-11ce9e7c-f85d-4842-951/locations/global/endpoints/openapi";

/// Agent Platform 常用 Vertex 优先区域预设（空/global 表示默认全球端点）。
pub const VERTEX_LOCATION_PRESETS: &[(&str, &str)] = &[
    ("", "global（默认）"),
    ("us-central1", "us-central1"),
    ("us-east4", "us-east4"),
    ("europe-west4", "europe-west4"),
    ("asia-northeast1", "asia-northeast1"),
    ("asia-southeast1", "asia-southeast1"),
];

/// 校验并规范化 Vertex 优先区域：留空或 `global` 统一归一为空串（沿用默认/地址内区域）；
/// 区域名仅允许小写 ASCII 字母、数字与连字符（1..=32 字，首尾为字母或数字）。
pub fn normalize_vertex_location(raw: &str) -> Result<String, String> {
    let loc = raw.trim().to_ascii_lowercase();
    if loc.is_empty() || loc == "global" {
        return Ok(String::new());
    }
    let valid = loc.len() <= 32
        && loc
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && loc.bytes().next().is_some_and(|b| b.is_ascii_alphanumeric())
        && loc.bytes().last().is_some_and(|b| b.is_ascii_alphanumeric());
    if !valid {
        return Err(
            "Vertex 优先区域格式无效（请填写如 us-central1 / asia-southeast1 或留空使用 global）"
                .into(),
        );
    }
    Ok(loc)
}

struct VertexOpenApiParts {
    origin: String,
    version: String,
    project: String,
    location: String,
    #[allow(dead_code)]
    loopback_fixture: bool,
}

fn parse_vertex_openapi_url(base_url: &str) -> Option<VertexOpenApiParts> {
    let url = reqwest::Url::parse(base_url).ok()?;
    let segments: Vec<_> = url.path().trim_matches('/').split('/').collect();
    let [version, "projects", project, "locations", location, "endpoints", "openapi"] =
        segments.as_slice()
    else {
        return None;
    };
    let host = url.host_str()?;
    let official_https = url.scheme() == "https"
        && url.port().is_none()
        && (host == "aiplatform.googleapis.com"
            || host.strip_suffix("-aiplatform.googleapis.com") == Some(*location));
    #[cfg(test)]
    // The wire integration fixture uses the real HTTP listener without a live Google key.
    let loopback_fixture = url.scheme() == "http" && host == "127.0.0.1";
    #[cfg(not(test))]
    let loopback_fixture = false;
    let valid_segment = |value: &str| {
        !value.is_empty()
            && value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    };
    if !(official_https || loopback_fixture)
        || !matches!(*version, "v1" | "v1beta1")
        || !valid_segment(project)
        || !valid_segment(location)
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    Some(VertexOpenApiParts {
        origin: url.origin().ascii_serialization(),
        version: (*version).to_string(),
        project: (*project).to_string(),
        location: (*location).to_string(),
        loopback_fixture,
    })
}

/// 官方 Vertex 兼容地址与原生模型方法共享项目、区域和 API 版本。
pub(crate) fn vertex_models_root(base_url: &str) -> Option<String> {
    let p = parse_vertex_openapi_url(base_url)?;
    Some(format!(
        "{}/{}/projects/{}/locations/{}/publishers/google/models",
        p.origin, p.version, p.project, p.location
    ))
}

/// 提取官方 Vertex 地址中的当前区域名（如 `global`、`us-central1`）。
pub fn vertex_url_location(base_url: &str) -> Option<String> {
    parse_vertex_openapi_url(base_url).map(|p| p.location)
}

/// 将官方 Vertex OpenAPI Base URL 改写到目标区域（同步调整主机名与 `/locations/<loc>/`）。
pub fn vertex_base_url_for_location(base_url: &str, location: &str) -> Option<String> {
    let p = parse_vertex_openapi_url(base_url)?;
    let target = normalize_vertex_location(location).ok()?;
    let loc = if target.is_empty() {
        "global"
    } else {
        target.as_str()
    };
    let origin = if p.loopback_fixture {
        p.origin
    } else if loc == "global" {
        "https://aiplatform.googleapis.com".to_string()
    } else {
        format!("https://{loc}-aiplatform.googleapis.com")
    };
    Some(format!(
        "{origin}/{}/projects/{}/locations/{loc}/endpoints/openapi",
        p.version, p.project
    ))
}

/// 结合渠道配置的 `preferred_location` 计算实际发往 Vertex 的 Base URL。
pub fn effective_vertex_base_url(base_url: &str, preferred_location: &str) -> String {
    let loc = preferred_location.trim();
    if loc.is_empty() {
        return base_url.to_string();
    }
    vertex_base_url_for_location(base_url, loc).unwrap_or_else(|| base_url.to_string())
}

/// 若当前 Vertex Base URL 指向非 `global` 区域，返回其对应的 `global` 回落地址；否则返回 `None`。
pub fn vertex_global_fallback_url(base_url: &str) -> Option<String> {
    let p = parse_vertex_openapi_url(base_url)?;
    if p.location.eq_ignore_ascii_case("global") {
        return None;
    }
    vertex_base_url_for_location(base_url, "global")
}

/// Agent Platform 内置 Gemini 对话模型清单（2026-12-19 官方目录）。
///
/// Vertex OpenAI 兼容端点不提供 `/models`；`publishers.google.models.list` 只接受 OAuth，
/// API Key 会得到 401/404（见 `docs/report/agent-platform-models-2026-11-28.md`）。
/// 因此这里维护完整的候选清单，运行时再用 `countTokens` 按密钥/项目筛出真正可用的模型；
/// 前 5 项保持旧顺序，避免刷新后「测连通」选中的首个模型发生变化。
pub const AGENT_PLATFORM_PRESET_MODELS: &[&str] = &[
    "google/gemini-3.8-flash",
    "google/gemini-3.5-flash-lite",
    "google/gemini-3.1-flash-lite",
    "google/gemini-4-argon",
    "google/gemini-4-hydrogen",
    "google/gemini-4-carbon",
    "google/gemini-4-neon",
    "google/gemini-helium",
    "google/gemini-3.7-flash",
    "google/gemini-3.6-flash",
    "google/gemini-3.5-flash",
    "google/gemini-3.1-pro-preview",
    "google/gemini-3.1-pro-preview-customtools",
    "google/gemini-3-flash-preview",
    "google/gemini-2.5-pro",
    "google/gemini-2.5-flash",
    "google/gemini-2.5-flash-lite",
];

/// Gemini AI Studio OpenAI 兼容端点。
pub const GEMINI_AISTUDIO_OPENAI_BASE_URL: &str =
    "https://generativelanguage.googleapis.com/v1beta/openai";

/// Gemini AI Studio 原生模型列表端点。
pub const GEMINI_AISTUDIO_MODELS_URL: &str =
    "https://generativelanguage.googleapis.com/v1beta/models?pageSize=1000";

/// 网关访问上游的默认 User-Agent（对齐官方 OpenAI SDK，避免空 UA 被中转站 WAF 拦截且不暴露特殊指纹）。
pub const DEFAULT_UPSTREAM_USER_AGENT: &str = "OpenAI/JS 4.77.0";

/// 供前端展示的 OpenAI 兼容快捷模板。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenAiPreset {
    pub id: &'static str,
    pub name: &'static str,
    pub base_url: &'static str,
    pub default_alias: &'static str,
    pub hint: &'static str,
}

pub const OPENAI_PRESETS: &[OpenAiPreset] = &[
    OpenAiPreset {
        id: "custom",
        name: "自定义 OpenAI 端点",
        base_url: "",
        default_alias: "custom",
        hint: "填写任意 /v1 兼容地址，或从密钥箱自动带入",
    },
    OpenAiPreset {
        id: "hapi",
        name: "Hapi",
        base_url: "https://ai.yuchuantest.com/v1",
        default_alias: "hapi",
        hint: "Hapi 官方 OpenAI 兼容入口",
    },
    OpenAiPreset {
        id: "inkstone",
        name: "书生端砚",
        base_url: "https://discovery-api.intern-ai.org.cn/v1",
        default_alias: "inkstone",
        hint: "书生浦语 / 端砚平台 OpenAI 兼容入口",
    },
    OpenAiPreset {
        id: "4sapi",
        name: "4SAPI",
        base_url: "https://4sapi.com/v1",
        default_alias: "4sapi",
        hint: "4SAPI 聚合网关入口",
    },
    OpenAiPreset {
        id: "opencode-go",
        name: "OpenCode Go",
        base_url: "https://opencode.ai/inference/go/openai/v1",
        default_alias: "go",
        hint: "OpenCode Go OpenAI 兼容入口",
    },
    OpenAiPreset {
        id: "deepseek",
        name: "DeepSeek 官方",
        base_url: "https://api.deepseek.com/v1",
        default_alias: "deepseek",
        hint: "DeepSeek 官方接口，原生支持 reasoning_content",
    },
    OpenAiPreset {
        id: "openrouter",
        name: "OpenRouter",
        base_url: "https://openrouter.ai/api/v1",
        default_alias: "openrouter",
        hint: "OpenRouter 多模型聚合入口",
    },
    OpenAiPreset {
        id: "siliconflow",
        name: "硅基流动 SiliconFlow",
        base_url: "https://api.siliconflow.cn/v1",
        default_alias: "siliconflow",
        hint: "SiliconFlow OpenAI 兼容入口",
    },
    OpenAiPreset {
        id: "openai",
        name: "OpenAI 官方",
        base_url: "https://api.openai.com/v1",
        default_alias: "openai",
        hint: "OpenAI 官方 Chat Completions 入口",
    },
    OpenAiPreset {
        id: "ollama",
        name: "本地 Ollama",
        base_url: "http://127.0.0.1:11434/v1",
        default_alias: "ollama",
        hint: "本机 Ollama（可勾选无需上游密钥）",
    },
];

pub fn find_preset(id: &str) -> Option<&'static OpenAiPreset> {
    let id = id.trim().to_ascii_lowercase();
    OPENAI_PRESETS.iter().find(|p| p.id == id)
}

/// 规范化上游 Base URL：
/// - 去掉首尾空白与尾斜杠；
/// - 去掉误填的 `/chat/completions` 或 `/models` 后缀；
/// - 缺协议时：私网 / 回环地址补 `http://`，其余补 `https://`；
/// - 仅在路径为空时默认补 `/v1`；已有 `/v1`、`/v1beta/openai`、`/api/paas/v4`、`/endpoints/openapi` 等路径时保持原样。
pub fn normalize_base_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("API 地址不能为空".into());
    }
    let with_scheme = if trimmed.contains("://") {
        trimmed.to_string()
    } else if is_private_host_prefix(trimmed) {
        format!("http://{trimmed}")
    } else {
        format!("https://{trimmed}")
    };

    let url = reqwest::Url::parse(&with_scheme).map_err(|_| format!("API 地址格式无效：{trimmed}"))?;
    match url.scheme() {
        "http" | "https" => {}
        s => return Err(format!("不支持的协议 {s}，仅支持 http / https")),
    }
    if url.host_str().unwrap_or("").is_empty() {
        return Err("API 地址缺少主机名".into());
    }

    let mut clean = with_scheme.trim_end_matches('/').to_string();
    for suffix in ["/chat/completions", "/models"] {
        if let Some(stripped) = clean.strip_suffix(suffix) {
            clean = stripped.trim_end_matches('/').to_string();
        }
    }

    // 重新解析确认 path 是否为空
    let parsed = reqwest::Url::parse(&clean).map_err(|_| format!("API 地址格式无效：{trimmed}"))?;
    let path = parsed.path().trim_end_matches('/');
    if path.is_empty() {
        clean.push_str("/v1");
    }
    Ok(clean)
}

fn is_private_host_prefix(s: &str) -> bool {
    let authority = s.split(['/', '?', '#']).next().unwrap_or(s);
    let host = if let Some(rest) = authority.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        authority.split(':').next().unwrap_or(authority)
    };
    let lower = host.to_ascii_lowercase();
    if lower == "localhost" || lower == "::1" || lower.ends_with(".local") {
        return true;
    }
    if let Ok(ip) = lower.parse::<std::net::Ipv4Addr>() {
        return ip.is_loopback() || ip.is_private() || ip.is_link_local();
    }
    false
}

/// 从规范化 URL 提取主机名用于界面展示。
pub fn host_of_url(base_url: &str) -> String {
    reqwest::Url::parse(base_url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .unwrap_or_default()
}

/// 解析历史渠道配置或兼容别名：返回 `(kind, template, base_url)`。
pub fn resolve_source_defaults(
    source_raw: &str,
    template_raw: &str,
    base_url_raw: &str,
) -> Result<(GatewaySourceKind, String, String), String> {
    let kind = GatewaySourceKind::parse(source_raw)
        .ok_or_else(|| format!("不支持的接入类型：{source_raw}"))?;
    let template = if !template_raw.trim().is_empty() {
        template_raw.trim().to_ascii_lowercase()
    } else if matches!(source_raw.trim().to_ascii_lowercase().as_str(), "hapi" | "inkstone") {
        source_raw.trim().to_ascii_lowercase()
    } else {
        String::new()
    };

    let base_url = match kind {
        GatewaySourceKind::GeminiAiStudio => {
            if base_url_raw.trim().is_empty() {
                GEMINI_AISTUDIO_OPENAI_BASE_URL.to_string()
            } else {
                normalize_base_url(base_url_raw)?
            }
        }
        GatewaySourceKind::AgentPlatform => {
            if base_url_raw.trim().is_empty() {
                AGENT_PLATFORM_DEFAULT_BASE_URL.to_string()
            } else {
                normalize_base_url(base_url_raw)?
            }
        }
        GatewaySourceKind::OpenAiCompat => {
            if !base_url_raw.trim().is_empty() {
                normalize_base_url(base_url_raw)?
            } else if let Some(preset) = find_preset(&template) {
                if preset.base_url.is_empty() {
                    return Err("请填写 OpenAI 兼容端点地址（或先在密钥箱填写调用端点）".into());
                }
                preset.base_url.to_string()
            } else {
                return Err("请填写 OpenAI 兼容端点地址（或先在密钥箱填写调用端点）".into());
            }
        }
    };
    Ok((kind, template, base_url))
}

/// 构造发往上游的请求头：
/// - `AgentPlatform`：**仅使用 `x-goog-api-key`**，严格禁止附带 `Authorization: Bearer`（实测必 401）；
/// - `GeminiAiStudio`（OpenAI 兼容接口）：使用 `Authorization: Bearer`；
/// - `OpenAiCompat`：有密钥时使用 `Authorization: Bearer`，无上游密钥时跳过该头；
/// - 所有头值先经粘贴伪影剥离并做 HTTP 头字符合法性校验。
pub fn build_upstream_headers(
    kind: GatewaySourceKind,
    api_key: Option<&str>,
    custom_headers: &BTreeMap<String, String>,
) -> Result<Vec<(String, String)>, String> {
    let mut map: BTreeMap<String, (String, String)> = BTreeMap::new();

    for (k, v) in custom_headers {
        let name = k.trim();
        if name.is_empty() {
            continue;
        }
        let lower = name.to_ascii_lowercase();
        // 安全防线：Agent Platform 绝不透传 Authorization 头；其余源保留用户覆盖权
        if kind == GatewaySourceKind::AgentPlatform && lower == "authorization" {
            continue;
        }
        if lower == "content-type" || lower == "content-length" || lower == "host" {
            continue;
        }
        let cleaned = strip_paste_artifacts(v);
        validate_header_value(name, &cleaned)?;
        map.insert(lower, (name.to_string(), cleaned));
    }

    if !map
        .get("user-agent")
        .is_some_and(|(_, v)| !v.trim().is_empty())
    {
        map.insert(
            "user-agent".into(),
            ("User-Agent".into(), DEFAULT_UPSTREAM_USER_AGENT.into()),
        );
    }

    if let Some(raw_key) = api_key {
        let cleaned_key = strip_paste_artifacts(raw_key);
        if !cleaned_key.is_empty() {
            match kind {
                GatewaySourceKind::AgentPlatform => {
                    validate_header_value("x-goog-api-key", &cleaned_key)?;
                    map.insert(
                        "x-goog-api-key".into(),
                        ("x-goog-api-key".into(), cleaned_key),
                    );
                }
                GatewaySourceKind::GeminiAiStudio | GatewaySourceKind::OpenAiCompat => {
                    let bearer = format!("Bearer {cleaned_key}");
                    validate_header_value("Authorization", &bearer)?;
                    map.insert("authorization".into(), ("Authorization".into(), bearer));
                }
            }
        } else if kind == GatewaySourceKind::AgentPlatform {
            return Err("Agent Platform 密钥为空".into());
        }
    } else if kind == GatewaySourceKind::AgentPlatform {
        return Err("Agent Platform 必须配置密钥".into());
    }

    Ok(map.into_values().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_base_url_handles_variants() {
        assert_eq!(
            normalize_base_url("https://api.openai.com/v1/").unwrap(),
            "https://api.openai.com/v1"
        );
        assert_eq!(
            normalize_base_url("https://api.openai.com/v1/chat/completions").unwrap(),
            "https://api.openai.com/v1"
        );
        assert_eq!(
            normalize_base_url("api.deepseek.com").unwrap(),
            "https://api.deepseek.com/v1"
        );
        assert_eq!(
            normalize_base_url("127.0.0.1:11434").unwrap(),
            "http://127.0.0.1:11434/v1"
        );
        assert_eq!(
            normalize_base_url("https://generativelanguage.googleapis.com/v1beta/openai/").unwrap(),
            "https://generativelanguage.googleapis.com/v1beta/openai"
        );
        assert!(normalize_base_url("").is_err());
        assert!(normalize_base_url("ftp://example.com").is_err());
    }

    #[test]
    fn agent_platform_headers_use_x_goog_api_key_and_strip_bearer() {
        let mut custom = BTreeMap::new();
        custom.insert("Authorization".into(), "Bearer leak".into());
        custom.insert("X-Test".into(), "ok\u{200B}".into());
        let hdrs = build_upstream_headers(
            GatewaySourceKind::AgentPlatform,
            Some("AIzaTest123\n "),
            &custom,
        )
        .unwrap();
        assert!(!hdrs.iter().any(|(k, _)| k.eq_ignore_ascii_case("authorization")));
        assert!(hdrs
            .iter()
            .any(|(k, v)| k == "x-goog-api-key" && v == "AIzaTest123"));
        assert!(hdrs.iter().any(|(k, v)| k == "X-Test" && v == "ok"));
        assert!(hdrs
            .iter()
            .any(|(k, v)| k.eq_ignore_ascii_case("user-agent") && v == DEFAULT_UPSTREAM_USER_AGENT));
    }

    #[test]
    fn upstream_headers_default_user_agent_and_allow_custom_override() {
        let default_hdrs = build_upstream_headers(
            GatewaySourceKind::OpenAiCompat,
            Some("sk-test123456"),
            &BTreeMap::new(),
        )
        .unwrap();
        assert_eq!(
            default_hdrs
                .iter()
                .filter(|(k, _)| k.eq_ignore_ascii_case("user-agent"))
                .map(|(_, v)| v.as_str())
                .collect::<Vec<_>>(),
            vec![DEFAULT_UPSTREAM_USER_AGENT]
        );

        let mut custom = BTreeMap::new();
        custom.insert("user-agent".into(), "CustomClient/2.0\n".into());
        let overridden = build_upstream_headers(
            GatewaySourceKind::OpenAiCompat,
            Some("sk-test123456"),
            &custom,
        )
        .unwrap();
        assert_eq!(
            overridden
                .iter()
                .filter(|(k, _)| k.eq_ignore_ascii_case("user-agent"))
                .map(|(_, v)| v.as_str())
                .collect::<Vec<_>>(),
            vec!["CustomClient/2.0"]
        );
    }

    #[test]
    fn header_validation_rejects_non_ascii_characters() {
        let mut custom = BTreeMap::new();
        custom.insert("X-Custom".into(), "中文密钥".into());
        assert!(build_upstream_headers(GatewaySourceKind::OpenAiCompat, None, &custom).is_err());
        assert!(build_upstream_headers(
            GatewaySourceKind::AgentPlatform,
            Some("密钥错误"),
            &BTreeMap::new()
        )
        .is_err());
    }

    /// Agent Platform 内置清单必须覆盖官方目录里的 Gemini 对话模型，且不能有重复项。
    #[test]
    fn agent_platform_catalog_covers_gemini_chat_models() {
        let models = AGENT_PLATFORM_PRESET_MODELS;
        assert!(models.len() >= 17, "候选清单要覆盖全部 Gemini 对话模型");
        assert!(models.iter().all(|m| m.starts_with("google/")), "统一使用 publisher/model 形式");
        let unique: std::collections::BTreeSet<_> = models.iter().collect();
        assert_eq!(unique.len(), models.len(), "内置清单不能有重复模型");
        for expected in [
            "google/gemini-3.8-flash",
            "google/gemini-4-argon",
            "google/gemini-4-carbon",
            "google/gemini-4-neon",
            "google/gemini-4-hydrogen",
            "google/gemini-helium",
            "google/gemini-3.7-flash",
            "google/gemini-3.6-flash",
            "google/gemini-3.5-flash",
            "google/gemini-3.1-pro-preview",
            "google/gemini-3.1-pro-preview-customtools",
            "google/gemini-3.1-flash-lite",
            "google/gemini-3-flash-preview",
            "google/gemini-2.5-pro",
            "google/gemini-2.5-flash",
            "google/gemini-2.5-flash-lite",
        ] {
            assert!(models.contains(&expected), "缺少 {expected}");
        }
    }

    #[test]
    fn legacy_sources_resolve_cleanly() {
        let (kind, _, url) = resolve_source_defaults("gemini", "", "").unwrap();
        assert_eq!(kind, GatewaySourceKind::GeminiAiStudio);
        assert_eq!(url, GEMINI_AISTUDIO_OPENAI_BASE_URL);

        let (kind, tpl, url) = resolve_source_defaults("hapi", "", "").unwrap();
        assert_eq!(kind, GatewaySourceKind::OpenAiCompat);
        assert_eq!(tpl, "hapi");
        assert_eq!(url, "https://ai.yuchuantest.com/v1");

        let (kind, _, url) = resolve_source_defaults("agent_platform", "", "").unwrap();
        assert_eq!(kind, GatewaySourceKind::AgentPlatform);
        assert_eq!(url, AGENT_PLATFORM_DEFAULT_BASE_URL);
    }

    #[test]
    fn vertex_location_normalization_and_url_rewriting() {
        assert_eq!(normalize_vertex_location("").unwrap(), "");
        assert_eq!(normalize_vertex_location("  GLOBAL ").unwrap(), "");
        assert_eq!(normalize_vertex_location(" US-Central1 ").unwrap(), "us-central1");
        assert_eq!(normalize_vertex_location("asia-southeast1").unwrap(), "asia-southeast1");
        for bad in ["-us", "us-", "us/central", "us..central", "us central", "a".repeat(33).as_str()] {
            assert!(normalize_vertex_location(bad).is_err(), "should reject {bad}");
        }

        let global = AGENT_PLATFORM_DEFAULT_BASE_URL;
        assert_eq!(vertex_url_location(global).as_deref(), Some("global"));
        assert_eq!(vertex_global_fallback_url(global), None);

        let regional = effective_vertex_base_url(global, "asia-southeast1");
        assert_eq!(
            regional,
            "https://asia-southeast1-aiplatform.googleapis.com/v1/projects/project-11ce9e7c-f85d-4842-951/locations/asia-southeast1/endpoints/openapi"
        );
        assert_eq!(vertex_url_location(&regional).as_deref(), Some("asia-southeast1"));
        assert_eq!(vertex_global_fallback_url(&regional).as_deref(), Some(global));
        assert_eq!(
            vertex_models_root(&regional).as_deref(),
            Some("https://asia-southeast1-aiplatform.googleapis.com/v1/projects/project-11ce9e7c-f85d-4842-951/locations/asia-southeast1/publishers/google/models")
        );

        // 自定义非官方地址不被误改写
        let custom = "https://proxy.example.com/v1";
        assert_eq!(effective_vertex_base_url(custom, "us-central1"), custom);
        assert_eq!(vertex_global_fallback_url(custom), None);
    }
}
