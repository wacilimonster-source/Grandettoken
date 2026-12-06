use super::*;

#[test]
fn four_sapi_catalog_lists_only_usable_models_with_cny_prices() {
    let raw = serde_json::json!({
        "pricing_version": "v-test",
        "auto_groups": ["default-grp"],
        "group_ratio": { "default-grp": 2.0 },
        "vendors": [{ "id": 1, "name": "Anthropic" }],
        "data": [
            {
                "model_name": "claude-sonnet-5",
                "description": "coding",
                "tags": "1M,多模态,文本",
                "vendor_id": 1,
                "quota_type": 0,
                "model_ratio": 1.5,
                "completion_ratio": 5.0,
                "model_price": 0,
                "enable_groups": ["default-grp"],
                "supported_endpoint_types": ["openai", "anthropic"]
            },
            {
                "model_name": "unusable-model",
                "description": "not allowed for this key",
                "tags": "文本",
                "vendor_id": 1,
                "quota_type": 0,
                "model_ratio": 10.0,
                "completion_ratio": 5.0,
                "model_price": 0,
                "enable_groups": ["default-grp"],
                "supported_endpoint_types": ["openai"]
            }
        ]
    });
    let pricing = models::parse_catalog(&raw).expect("parse pricing");
    let cat = build_4sapi_catalog(
        "v-4sapi",
        1_700_000_000,
        "4sapi.com".into(),
        "https://4sapi.com/v1".into(),
        &["claude-sonnet-5".to_string()],
        Some(&pricing),
        None,
        &[],
    );
    assert!(cat.has_price);
    assert_eq!(cat.rows.len(), 1, "严格只列当前密钥可用模型，不得包含不可用模型");
    assert_eq!(cat.rows[0].id, "claude-sonnet-5");
    assert_eq!(cat.rows[0].vendor, "Anthropic");
    assert_eq!(cat.rows[0].context.as_deref(), Some("1M"));
    assert_eq!(cat.rows[0].multimodal, Some(true));
    assert_eq!(cat.rows[0].price_input, Some(6.0));
    assert_eq!(cat.rows[0].price_output, Some(30.0));
}

#[test]
fn opencode_go_and_manual_models_merge_without_duplicates() {
    let cat = build_id_catalog(
        "v-go",
        VaultModelAdapter::OpenCodeGo,
        1_700_000_000,
        "opencode.ai".into(),
        "https://opencode.ai/inference/go/openai/v1".into(),
        &["claude-haiku-5-5".into(), "gpt-6-luna".into()],
        &["gpt-6-luna".into(), "custom-manual".into()],
        None,
    );
    assert_eq!(cat.rows.len(), 3);
    let claude = cat.rows.iter().find(|r| r.id == "claude-haiku-5-5").unwrap();
    assert_eq!(claude.api_protocol, Some(ApiProtocol::AnthropicMessages));
    assert_eq!(claude.base_url, "https://opencode.ai/inference/go/anthropic/v1");
    let manual = cat.rows.iter().find(|r| r.id == "custom-manual").unwrap();
    assert!(manual.manual);
    assert!(manual.api_protocol.is_none());
}

#[tokio::test]
async fn vault_models_rejects_when_secret_is_missing() {
    let path = std::env::temp_dir().join(format!(
        "gt-runtime-vault-models-{}.db",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);
    let rt = AppRuntime::open(&path).expect("open runtime");
    {
        let s = lock_rw(&rt.store);
        s.vault_upsert(&VaultItem {
            id: "v-no-secret".into(),
            platform: "4SAPI".into(),
            label: "无密文".into(),
            api_endpoint: "https://4sapi.com/v1".into(),
            ..Default::default()
        })
        .expect("upsert");
    }
    let err = rt.vault_models("v-no-secret".into(), true).await.unwrap_err();
    assert!(err.contains("未配置密钥"), "unexpected error: {err}");
    let _ = std::fs::remove_file(&path);
}
