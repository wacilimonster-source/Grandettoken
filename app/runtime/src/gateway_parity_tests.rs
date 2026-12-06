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
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};

    use serde_json::{json, Value};
    use tokenscope_core::gateway_proto::error::{parse_upstream_error_summary, redact_secrets};
    use tokenscope_core::inject::{
        apply_gateway, blocked_by_running, remove_gateway, Client, GatewayInjectSpec, Opts,
        ProcessSnapshot, Site,
    };

    use super::*;
    use crate::gateway_svc::UpdateInput;

    static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    struct EnvGuard {
        saved: Vec<(&'static str, Option<OsString>)>,
    }

    impl EnvGuard {
        fn set(pairs: &[(&'static str, &Path)]) -> Self {
            let mut saved = Vec::new();
            for (key, value) in pairs {
                saved.push((*key, std::env::var_os(key)));
                std::env::set_var(key, value);
            }
            Self { saved }
        }
    }

    impl Drop for EnvGuard {
        fn drop(&mut self) {
            for (key, value) in self.saved.drain(..) {
                match value {
                    Some(value) => std::env::set_var(key, value),
                    None => std::env::remove_var(key),
                }
            }
        }
    }

    fn temp_root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "gt-gw-parity-{name}-{}",
            tokenscope_core::vault::new_id()
        ));
        std::fs::create_dir_all(&root).unwrap();
        root
    }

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
            "allowedModels": null
        }))
        .unwrap();
        assert_eq!(clear.allowed_models, Some(None));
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

    #[test]
    fn opencode_desktop_process_names_all_count_as_running() {
        let names = Client::OpenCode.processes();
        for expected in ["opencode.exe", "opencode-cli.exe", "opencode-pty.exe"] {
            assert!(names.contains(&expected), "缺少进程名 {expected}");
            let snapshot = ProcessSnapshot::from_names([expected]);
            assert!(names.iter().any(|p| snapshot.has(p)), "{expected} 应判在跑");
        }
        let idle = ProcessSnapshot::from_names(["opencode-helper.exe"]);
        assert!(!names.iter().any(|p| idle.has(p)));
        let site = Site {
            client: Client::OpenCode,
            label: "OpenCode".into(),
            running: true,
            process: "opencode-cli.exe".into(),
            root: std::env::temp_dir(),
            files: Vec::new(),
        };
        assert!(blocked_by_running(&site).unwrap().contains("opencode-cli.exe"));
    }

    #[test]
    fn claude_code_injection_writes_top_level_model_and_stash_keeps_no_secret() {
        let _env_lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let root = temp_root("claude");
        let appdata = root.join("appdata");
        std::fs::create_dir_all(&appdata).unwrap();
        std::fs::write(
            root.join("settings.json"),
            r#"{"theme":"dark","model":"user-main","env":{"KEEP_VAR":"yes","ANTHROPIC_MODEL":"user-env","ANTHROPIC_BASE_URL":"https://api.deepseek.com/anthropic","ANTHROPIC_AUTH_TOKEN":"user-secret"}}"#,
        )
        .unwrap();
        let _env = EnvGuard::set(&[("CLAUDE_CONFIG_DIR", &root), ("APPDATA", &appdata)]);
        let spec = GatewayInjectSpec::new(18771, "gw_parity_secret_123456", "ds/deepseek-chat");
        let reports = apply_gateway(Client::ClaudeCode, &spec, &Opts::default()).unwrap();
        assert!(!reports.is_empty());
        let written: Value = serde_json::from_str(
            &std::fs::read_to_string(root.join("settings.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(written["model"], "ds/deepseek-chat");
        assert_eq!(written["env"]["ANTHROPIC_BASE_URL"], "http://127.0.0.1:18771");
        assert_eq!(written["env"]["ANTHROPIC_AUTH_TOKEN"], "gw_parity_secret_123456");
        for key in [
            "ANTHROPIC_DEFAULT_OPUS_MODEL",
            "ANTHROPIC_DEFAULT_SONNET_MODEL",
            "ANTHROPIC_DEFAULT_HAIKU_MODEL",
            "ANTHROPIC_SMALL_FAST_MODEL",
            "CLAUDE_CODE_SUBAGENT_MODEL",
        ] {
            assert_eq!(written["env"][key], "ds/deepseek-chat", "{key}");
        }
        assert!(written["env"].get("ANTHROPIC_MODEL").is_none());
        assert_eq!(written["env"]["KEEP_VAR"], "yes");
        assert_eq!(written["theme"], "dark");

        let stash_path = appdata.join("com.wacil.tokenscope").join("inject-stash.json");
        let stash = std::fs::read_to_string(&stash_path).unwrap();
        assert!(stash.contains("user-main"));
        assert!(stash.contains("user-env"));
        assert!(stash.contains("https://api.deepseek.com/anthropic"));
        assert!(!stash.contains("gw_parity_secret_123456"));
        assert!(!stash.contains("user-secret"));

        remove_gateway(Client::ClaudeCode, &spec).unwrap();
        let restored: Value = serde_json::from_str(
            &std::fs::read_to_string(root.join("settings.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(restored["model"], "user-main");
        assert_eq!(restored["env"]["ANTHROPIC_MODEL"], "user-env");
        assert_eq!(
            restored["env"]["ANTHROPIC_BASE_URL"],
            "https://api.deepseek.com/anthropic"
        );
        assert!(
            restored["env"].get("ANTHROPIC_AUTH_TOKEN").is_none(),
            "AUTH_TOKEN 不记入 stash，断开按删除处理"
        );
        assert_eq!(restored["env"]["KEEP_VAR"], "yes");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn codex_disconnect_keeps_managed_table_and_restores_model_provider() {
        let _env_lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let root = temp_root("codex");
        let appdata = root.join("appdata");
        std::fs::create_dir_all(&appdata).unwrap();
        std::fs::write(
            root.join("config.toml"),
            concat!(
                "# 顶部个人注释\n",
                "model_provider = \"openai\" # 保留行内注释\n",
                "model = \"gpt-5\"\n\n",
                "[model_providers.custom_other]\n",
                "name = \"Other\"\n",
                "base_url = \"https://other.example/v1\"\n",
            ),
        )
        .unwrap();
        let _env = EnvGuard::set(&[("CODEX_HOME", &root), ("APPDATA", &appdata)]);
        let spec = GatewayInjectSpec::new(18771, "gw_parity_secret_123456", "ds/deepseek-chat");
        apply_gateway(Client::Codex, &spec, &Opts::default()).unwrap();
        let written = std::fs::read_to_string(root.join("config.toml")).unwrap();
        assert!(written.contains("[model_providers.grandettoken]"));
        assert!(written.contains("model_provider = \"grandettoken\""));
        assert!(written.contains("# 顶部个人注释"));
        assert!(written.contains("[model_providers.custom_other]"));

        remove_gateway(Client::Codex, &spec).unwrap();
        let restored = std::fs::read_to_string(root.join("config.toml")).unwrap();
        assert!(
            restored.contains("# grandettoken-managed-start"),
            "托管表保留供旧线程打开"
        );
        assert!(restored.contains("model_provider = \"openai\" # 保留行内注释"));
        assert!(restored.contains("model = \"gpt-5\""));
        assert!(restored.contains("[model_providers.custom_other]"));
        assert!(!restored.contains("model_provider = \"grandettoken\""));
        let _ = std::fs::remove_dir_all(&root);
    }
}
