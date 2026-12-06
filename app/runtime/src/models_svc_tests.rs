use super::*;

#[test]
fn priced_catalog_payload_emits_row_views_with_cny_prices() {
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
                "model_name": "image-once",
                "description": "per call",
                "tags": "图像",
                "vendor_id": 1,
                "quota_type": 1,
                "model_ratio": 0,
                "completion_ratio": 1,
                "model_price": 0.25,
                "enable_groups": ["default-grp"],
                "supported_endpoint_types": ["openai"]
            }
        ]
    });
    let mut cat = models::parse_catalog(&raw).expect("parse catalog");
    cat.mark_usable(&["claude-sonnet-5".to_string()]);
    let def = models::find_source("4sapi").expect("4sapi source");
    let payload = build_priced_catalog_payload(
        def,
        &cat,
        "default-grp",
        "4sapi.com",
        "https://4sapi.com/v1",
        1_700_000_000,
        1_700_000_010,
        true,
        None,
        raw,
    );
    assert_eq!(payload["source"], "4sapi");
    assert_eq!(payload["endpoint"], "https://4sapi.com/v1");
    assert_eq!(payload["siteGroup"], "default-grp");
    assert_eq!(payload["fetchedAt"], 1_700_000_000);
    assert_eq!(payload["usableAt"], 1_700_000_010);
    assert_eq!(payload["hasKey"], true);
    assert!(payload["usableError"].is_null());

    for rows in [
        payload["rows"].as_array().expect("top rows"),
        payload["catalog"]["rows"].as_array().expect("catalog.rows"),
    ] {
        assert_eq!(rows.len(), 2);
        let chat = &rows[0];
        assert_eq!(chat["id"], "claude-sonnet-5");
        assert_eq!(chat["vendor"], "Anthropic");
        assert_eq!(chat["context"], "1M");
        assert_eq!(chat["multimodal"], true);
        assert_eq!(chat["usable"], true);
        assert!(chat["price"]["input"].as_f64().is_some_and(|v| v > 0.0));
        assert!(chat["price"]["output"].as_f64().is_some_and(|v| v > 0.0));
        assert_eq!(chat["price"]["tiered"], false);
        let img = &rows[1];
        assert_eq!(img["usable"], false);
        assert!(img["price"]["perCall"].as_f64().is_some_and(|v| v > 0.0));
    }
}

#[test]
fn id_catalog_payload_and_endpoint_override_work() {
    let def = models::find_source("opencode-go").expect("opencode-go");
    let payload = build_id_catalog_payload(
        def,
        1_700_000_000,
        "opencode.ai".into(),
        &["kimi-k2.5".into()],
        false,
    );
    assert_eq!(payload["source"], "opencode-go");
    assert_eq!(payload["endpoint"], def.base_url);
    assert_eq!(payload["rows"].as_array().expect("rows").len(), 1);
    assert_eq!(payload["catalog"]["rows"][0]["id"], "kimi-k2.5");
    assert!(payload["catalog"]["rows"][0]["price"].is_object());

    let mut cfg = tokenscope_core::config::Config::default();
    cfg.model_base_url = Some("https://custom.4sapi.example/v1/".into());
    let s4 = models::find_source("4sapi").expect("4sapi");
    assert_eq!(
        resolve_source_endpoint(&cfg, s4, "4sapi.com", Some("fast.4sapi.com"), 100),
        "https://custom.4sapi.example/v1"
    );
    cfg.model_base_url = None;
    assert_eq!(
        resolve_source_endpoint(&cfg, s4, "4sapi.com", Some("fast.4sapi.com"), 100),
        "https://fast.4sapi.com/v1"
    );
}

#[tokio::test]
async fn injecting_guard_rejects_during_update_and_clears_on_drop() {
    let path = std::env::temp_dir().join(format!(
        "gt-runtime-inject-{}.db",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);
    let rt = AppRuntime::open(&path).expect("open runtime");
    let update = rt.begin_maintenance().expect("reserve update");
    assert!(rt.acquire_injecting().is_err());
    drop(update);
    {
        let _guard = rt.acquire_injecting().expect("acquire injecting");
        assert!(rt.acquire_injecting().is_err());
    }
    assert!(rt.acquire_injecting().is_ok());
    let _ = std::fs::remove_file(&path);
}
