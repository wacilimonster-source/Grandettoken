//! 网关上架/编辑校验与客户端接入语义的 Rust 对等回归。
//!
//! 本文件同时提供 `gateway_publish` 复用的纯校验函数与对应单测：非法表单必须在
//! 探测上游和落盘之前被拒绝，错误信息统一为中文。

use std::collections::{BTreeMap, BTreeSet};

use tokenscope_core::gateway_proto::{
    normalize_alias,
    sources::{find_preset, normalize_base_url},
    strip_paste_artifacts, validate_header_value, GatewaySourceKind, OpenAiWire,
};

/// 别名校验：非空、1..=32 字、仅小写字母/数字/连字符/下划线，且拒绝保留别名 group。
pub fn validate_alias(raw: &str) -> Result<String, String> {
    normalize_alias(raw)
}

fn sensitive_header(name: &str) -> bool {
    let name = name.trim().to_ascii_lowercase().replace('_', "-");
    matches!(name.as_str(), "authorization" | "proxy-authorization" | "cookie" | "set-cookie")
        || ["api-key", "apikey", "token", "secret", "password"]
            .iter()
            .any(|suffix| name.ends_with(suffix))
}

/// 自定义 Header 键名按 HTTP token 校验，拒绝换行注入与认证头；值只允许可见 ASCII。
pub fn validate_custom_headers(headers: &BTreeMap<String, String>) -> Result<(), String> {
    let mut seen = BTreeSet::new();
    for (raw_name, raw_value) in headers {
        let name = raw_name.trim();
        if name.is_empty() {
            return Err("自定义请求头名称不能为空".into());
        }
        if !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
        {
            return Err(format!(
                "自定义请求头「{name}」名称含非法字符，只允许字母、数字与 -_. 等 HTTP 记号"
            ));
        }
        let lower = name.to_ascii_lowercase();
        if !seen.insert(lower.replace('_', "-")) {
            return Err(format!("自定义请求头「{name}」重复（名称不区分大小写）"));
        }
        if sensitive_header(&lower) {
            return Err(format!("自定义请求头「{name}」含认证信息，请改用密钥箱"));
        }
        if raw_value.contains(['\r', '\n', '\0']) {
            return Err(format!("自定义请求头「{name}」的值不允许包含换行或空字符"));
        }
        let cleaned = strip_paste_artifacts(raw_value);
        if cleaned.trim().is_empty() {
            return Err(format!("自定义请求头「{name}」的值不能为空"));
        }
        validate_header_value(name, &cleaned)?;
    }
    Ok(())
}

/// 模型白名单：去掉渠道别名前缀、去重、拒绝空白/控制符/通配符；空列表表示全部停用。
pub fn parse_model_whitelist(
    raw: Option<Vec<String>>,
    alias: &str,
) -> Result<Option<Vec<String>>, String> {
    let Some(list) = raw else { return Ok(None) };
    let prefix = format!("{}/", alias.trim().to_ascii_lowercase());
    let mut out: Vec<String> = Vec::new();
    for raw_model in list {
        let mut model = raw_model.trim();
        if model.to_ascii_lowercase().starts_with(&prefix) {
            model = &model[prefix.len()..];
        }
        if model.is_empty() {
            return Err("模型白名单包含空项".into());
        }
        if model.len() > 200
            || model
                .chars()
                .any(|c| c.is_control() || c.is_whitespace())
        {
            return Err(format!(
                "模型名「{model}」不合法（不能含空白或控制字符，最多 200 字）"
            ));
        }
        if model.contains(['*', '?', '\\']) {
            return Err(format!("模型名「{model}」不支持通配符或反斜杠"));
        }
        if !out.iter().any(|m| m == model) {
            out.push(model.to_string());
        }
    }
    Ok(Some(out))
}

/// 上架/编辑表单的协议、模板、Base URL 与 Header 校验（别名与白名单单独校验）。
pub fn validate_channel_form(
    kind: GatewaySourceKind,
    template: &str,
    base_url: &str,
    wire: OpenAiWire,
    headers: &BTreeMap<String, String>,
) -> Result<(), String> {
    if !template.trim().is_empty() && find_preset(template).is_none() {
        return Err(format!("未知的 OpenAI 兼容模板：{template}"));
    }
    let url = normalize_base_url(base_url)?;
    wire.validate_channel(kind, &url)?;
    validate_custom_headers(headers)
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use tokenscope_core::gateway_proto::error::{parse_upstream_error_summary, redact_secrets};

    use super::*;
    use crate::gateway_svc::UpdateInput;

    #[test]
    fn channel_form_accepts_valid_publish_and_edit_payloads() {
        let headers = BTreeMap::from([
            ("X-Trace".to_string(), "on".to_string()),
            ("x-user-agent".to_string(), "parity/1.0".to_string()),
        ]);
        assert_eq!(validate_alias("  DeepSeek-Main_1  ").unwrap(), "deepseek-main_1");
        validate_channel_form(
            GatewaySourceKind::OpenAiCompat,
            "deepseek",
            "https://api.deepseek.com/v1/",
            OpenAiWire::ChatCompletions,
            &headers,
        )
        .unwrap();
        validate_channel_form(
            GatewaySourceKind::AgentPlatform,
            "",
            "https://aiplatform.googleapis.com/v1/projects/project-1/locations/global/endpoints/openapi",
            OpenAiWire::VertexNative,
            &BTreeMap::new(),
        )
        .unwrap();
        // 编辑已有渠道：换协议/换地址同样走同一套校验。
        validate_channel_form(
            GatewaySourceKind::OpenAiCompat,
            "custom",
            "https://api.example.com/v1",
            OpenAiWire::Responses,
            &headers,
        )
        .unwrap();
    }

    #[test]
    fn channel_form_rejects_bad_alias_url_template_protocol_and_headers() {
        assert!(validate_alias("").is_err());
        assert!(validate_alias("bad alias").is_err());
        assert!(validate_alias("group").is_err());
        let empty = BTreeMap::new();
        let url_err = validate_channel_form(
            GatewaySourceKind::OpenAiCompat,
            "custom",
            "ftp://example.com/v1",
            OpenAiWire::ChatCompletions,
            &empty,
        )
        .unwrap_err();
        assert!(url_err.contains("协议") || url_err.contains("http"));
        let tpl_err = validate_channel_form(
            GatewaySourceKind::OpenAiCompat,
            "not-a-template",
            "https://api.example.com/v1",
            OpenAiWire::ChatCompletions,
            &empty,
        )
        .unwrap_err();
        assert!(tpl_err.contains("模板"));
        let wire_err = validate_channel_form(
            GatewaySourceKind::OpenAiCompat,
            "custom",
            "https://api.example.com/v1",
            OpenAiWire::VertexNative,
            &empty,
        )
        .unwrap_err();
        assert!(wire_err.contains("Vertex"));
        let mut headers = BTreeMap::new();
        headers.insert("X-Bad\r\nInjected".into(), "yes".into());
        assert!(validate_channel_form(
            GatewaySourceKind::OpenAiCompat,
            "custom",
            "https://api.example.com/v1",
            OpenAiWire::ChatCompletions,
            &headers,
        )
        .is_err());
        headers.clear();
        headers.insert("Authorization".into(), "Bearer leak".into());
        assert!(validate_custom_headers(&headers).is_err());
    }

    #[test]
    fn custom_headers_reject_injection_duplicates_and_bad_values() {
        let mut headers = BTreeMap::new();
        headers.insert("X-Ok".into(), "value".into());
        validate_custom_headers(&headers).unwrap();
        headers.insert("X-Ok".into(), "line\r\nbreak".into());
        assert!(validate_custom_headers(&headers).is_err());
        headers.clear();
        headers.insert("X-Token".into(), "abc".into());
        assert!(validate_custom_headers(&headers).is_err());
        headers.clear();
        headers.insert("X-Dup".into(), "a".into());
        headers.insert("x-dup".into(), "b".into());
        assert!(validate_custom_headers(&headers).is_err());
        headers.clear();
        headers.insert("X-Empty".into(), "  \u{200B} ".into());
        assert!(validate_custom_headers(&headers).is_err());
        headers.clear();
        headers.insert("X-中文".into(), "值".into());
        assert!(validate_custom_headers(&headers).is_err());
    }

    #[test]
    fn model_whitelist_strips_alias_prefix_dedupes_and_rejects_invalid() {
        let parsed = parse_model_whitelist(
            Some(vec![
                " ds/deepseek-chat ".into(),
                "ds/deepseek-chat".into(),
                "deepseek-reasoner".into(),
            ]),
            "ds",
        )
        .unwrap()
        .unwrap();
        assert_eq!(parsed, vec!["deepseek-chat", "deepseek-reasoner"]);
        assert!(parse_model_whitelist(Some(vec!["ds/".into()]), "ds").is_err());
        assert!(parse_model_whitelist(Some(vec!["bad model".into()]), "ds").is_err());
        assert!(parse_model_whitelist(Some(vec!["bad\nmodel".into()]), "ds").is_err());
        assert!(parse_model_whitelist(Some(vec!["gpt-*".into()]), "ds").is_err());
        assert_eq!(parse_model_whitelist(None, "ds").unwrap(), None);
        assert_eq!(parse_model_whitelist(Some(vec![]), "ds").unwrap(), Some(vec![]));
    }

    #[test]
    fn update_input_reads_allowed_models_and_model_whitelist_aliases() {
        let camel: UpdateInput = serde_json::from_value(json!({
            "channelId": "ch_1",
            "allowedModels": ["a", "a"]
        }))
        .unwrap();
        assert_eq!(camel.allowed_models, Some(Some(vec!["a".into(), "a".into()])));
        let snake: UpdateInput = serde_json::from_value(json!({
            "channelId": "ch_1",
            "model_whitelist": ["b"]
        }))
        .unwrap();
        assert_eq!(snake.allowed_models, Some(Some(vec!["b".into()])));
        let clear: UpdateInput = serde_json::from_value(json!({
            "channelId": "ch_1",
            "allowedModels": null,
            "vertexLocation": "asia-southeast1"
        }))
        .unwrap();
        assert_eq!(clear.allowed_models, Some(None));
        assert_eq!(clear.vertex_location.as_deref(), Some("asia-southeast1"));
    }

    #[test]
    fn upstream_errors_are_redacted_and_truncated() {
        let secret = format!("sk-{}", "a".repeat(80));
        let long = format!("{secret} {}", "x".repeat(600));
        let body = json!({ "error": { "message": long, "code": "bad_request" } }).to_string();
        let (msg, code) = parse_upstream_error_summary(400, &body);
        assert!(msg.contains("上游返回 400"));
        assert!(msg.contains("sk-***"));
        assert!(!msg.contains(&secret));
        assert!(msg.chars().count() <= 400 + "上游返回 400 · ".chars().count());
        assert_eq!(code.as_deref(), Some("bad_request"));
        let masked = redact_secrets("Bearer gw_abcdef123456 and AIzaSyDummySecret123456");
        assert!(!masked.contains("gw_abcdef123456"));
        assert!(!masked.contains("AIzaSyDummySecret123456"));
        assert!(masked.contains("Bearer ***"));
    }

    #[tokio::test]
    async fn gateway_autostart_respects_config_and_broken_flag() {
        let dir = std::env::temp_dir().join(format!("gt-gw-auto-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let rt = crate::AppRuntime::open(&dir.join("tokenscope.db")).unwrap();

        let probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = probe.local_addr().unwrap().port();
        drop(probe);
        rt.gateway_configure(port, false, false).unwrap();

        // 默认关闭：不拉起
        assert!(!rt.get_config().gateway_autostart);
        rt.spawn_gateway_autostart();
        tokio::time::sleep(std::time::Duration::from_millis(80)).await;
        assert!(!rt.gateway_running());

        // 开启但配置损坏：不拉起
        let mut next = rt.get_config();
        next.gateway_autostart = true;
        rt.save_config_exact(next).await.unwrap();
        rt.config_broken
            .store(true, std::sync::atomic::Ordering::Relaxed);
        rt.spawn_gateway_autostart();
        tokio::time::sleep(std::time::Duration::from_millis(80)).await;
        assert!(!rt.gateway_running());

        // 开启且配置正常：自动拉起
        rt.config_broken
            .store(false, std::sync::atomic::Ordering::Relaxed);
        rt.spawn_gateway_autostart();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while !rt.gateway_running() && std::time::Instant::now() < deadline {
            tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        }
        assert!(rt.gateway_running(), "gateway_autostart=true 时应自动拉起网关");
        rt.gateway_shutdown().await;
        let _ = std::fs::remove_dir_all(&dir);
    }
}
