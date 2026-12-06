//! Wave 4 MVU 状态与动作回归测试（模型与客户端、本地网关、Gemini 本机代理、同步到手机）。

use std::collections::HashSet;

use serde_json::json;
use tokenscope_core::fetch::ChannelView;
use tokenscope_core::gateway::http::ChatTestResult;
use tokenscope_core::gateway::Settings as GwSettings;
use tokenscope_core::inject::Report;
use tokenscope_core::models::ApiProtocol;
use tokenscope_core::store::VaultItem;
use tokenscope_core::sync::device_flow::{OAuthPoll, OAuthStart};
use tokenscope_runtime::gateway_svc::GatewayStatus;
use tokenscope_runtime::gateway_test::ChannelTestResult;
use tokenscope_runtime::sync_flow::SyncCreateResult;

use super::test_app;
use crate::gateway_state::GatewayField;
use crate::handlers::gateway_helpers::{
    apply_field_prefill, filter_custom_patterns, format_env_snippet, format_test_chat_summary,
    parse_headers, parse_port,
};
use crate::handlers::models_admin::resolve_model_endpoint;
use crate::handlers::sync_admin::{
    is_sync_channel_selected, sync_eligible_channel, sync_error_text,
};
use crate::ui::manage::ManageTab;
use crate::Msg;

#[test]
fn opencode_go_protocol_endpoints_and_unknown_protocol_blocks_spec() {
    let (p1, b1, e1) = resolve_model_endpoint("opencode-go", "claude-haiku-5-5", None);
    assert_eq!(p1, Some(ApiProtocol::AnthropicMessages));
    assert_eq!(b1, "https://opencode.ai/inference/go/anthropic/v1");
    assert_eq!(e1, "https://opencode.ai/inference/go/anthropic/v1/messages");

    let (p2, b2, e2) =
        resolve_model_endpoint("opencode-go", "gemini-4-argon-contributor", None);
    assert_eq!(p2, Some(ApiProtocol::GoogleGenerative));
    assert_eq!(b2, "https://opencode.ai/inference/go/google/v1beta");
    assert_eq!(
        e2,
        "https://opencode.ai/inference/go/google/v1beta/models/gemini-4-argon-contributor:generateContent"
    );

    let (p3, b3, e3) = resolve_model_endpoint("opencode-go", "gpt-6-luna", None);
    assert_eq!(p3, Some(ApiProtocol::OpenAiResponses));
    assert_eq!(b3, "https://opencode.ai/inference/go/openai/v1");
    assert_eq!(e3, "https://opencode.ai/inference/go/openai/v1/responses");

    let (p4, b4, e4) = resolve_model_endpoint("opencode-go", "unlisted-unknown-model", None);
    assert_eq!(p4, None);
    assert!(b4.is_empty());
    assert!(e4.is_empty());

    let mut app = test_app("wave4-go-block");
    app.models.source = "opencode-go".into();
    app.models.selected = "unlisted-unknown-model".into();
    let err = app.model_spec().expect_err("unknown opencode-go protocol must block");
    assert_eq!(err, "该模型协议待确认，暂不支持自动写入");
}

#[test]
fn models_rows_filters_unusable_sorts_by_price_and_caches_per_source() {
    let mut app = test_app("wave4-mdl-filter");
    let cat_unknown_usable = json!({
        "source": "4sapi",
        "hasPrice": true,
        "hasKey": false,
        "usableAt": 0,
        "rows": [
            { "id": "m-cheap", "usable": false, "price": { "input": 1.0, "output": 2.0, "tiered": false } },
            { "id": "m-exp", "usable": false, "price": { "input": 100.0, "output": 200.0, "tiered": false } },
            { "id": "m-cfg", "usable": false, "price": { "input": 5.0, "output": 10.0, "tiered": false } }
        ]
    });
    let _ = app.update(Msg::ModelsLoaded(Ok(cat_unknown_usable)));
    assert!(!app.models.source_counts.contains_key("4sapi"));
    assert!(app.models.catalogs.contains_key("4sapi"));

    let mut configured = HashSet::new();
    configured.insert("m-cfg".to_string());
    let visible = app.models.rows(&configured);
    assert_eq!(visible.len(), 1, "usableAt==0 must ONLY show configured models");
    assert_eq!(visible[0]["id"], "m-cfg");

    // usableAt > 0: only usable || configured, sorted by price.input desc + id asc
    let cat_usable = json!({
        "source": "4sapi",
        "hasPrice": true,
        "hasKey": true,
        "usableAt": 1_700_000_000,
        "rows": [
            { "id": "m-b", "usable": true, "price": { "input": 10.0, "output": 20.0, "tiered": false } },
            { "id": "m-a", "usable": true, "price": { "input": 10.0, "output": 20.0, "tiered": false } },
            { "id": "m-top", "usable": true, "price": { "input": 50.0, "output": 80.0, "tiered": false } },
            { "id": "m-unusable", "usable": false, "price": { "input": 999.0, "output": 999.0, "tiered": false } }
        ]
    });
    let _ = app.update(Msg::ModelsLoaded(Ok(cat_usable)));
    assert_eq!(app.models.source_counts.get("4sapi"), Some(&3));
    let sorted = app.models.rows(&HashSet::new());
    let ids: Vec<&str> = sorted.iter().filter_map(|r| r["id"].as_str()).collect();
    assert_eq!(ids, vec!["m-top", "m-a", "m-b"]);

    // Unpriced source (hapi): configured first, then id asc; switching back to 4sapi hits cache
    let hapi_cat = json!({
        "source": "hapi",
        "hasPrice": false,
        "hasKey": true,
        "usableAt": 1_700_000_000,
        "rows": [
            { "id": "z-model", "usable": true },
            { "id": "a-model", "usable": true }
        ]
    });
    app.models.source = "hapi".into();
    let _ = app.update(Msg::ModelsLoaded(Ok(hapi_cat)));
    let mut cfg_hapi = HashSet::new();
    cfg_hapi.insert("z-model".into());
    let hapi_rows = app.models.rows(&cfg_hapi);
    let hapi_ids: Vec<&str> = hapi_rows
        .iter()
        .filter_map(|r| r["id"].as_str())
        .collect();
    assert_eq!(hapi_ids, vec!["z-model", "a-model"]);

    let _ = app.update(Msg::ModelsSource("4sapi".into()));
    assert!(!app.models.loading, "switching to cached source must not refetch");
    assert!(app.models.catalog.is_some());
}

#[test]
fn models_removed_toast_and_source_key_auto_hide() {
    let mut app = test_app("wave4-mdl-rm");
    let _ = app.update(Msg::ModelsRemoved(vec![Report {
        label: "Trae".into(),
        error: Some("权限拒绝".into()),
        ..Default::default()
    }]));
    assert!(app.toast.current.as_ref().is_some_and(|t| t.is_error));

    let _ = app.update(Msg::ModelsRemoved(vec![Report {
        label: "Trae".into(),
        removed: 0,
        ..Default::default()
    }]));
    let msg = app.toast.current.as_ref().map(|t| t.message.as_str());
    assert_eq!(msg, Some("本来就没有这条配置"));

    let _ = app.update(Msg::ModelsOpenDetail(Some("fixture-model".into())));
    let _ = app.update(Msg::ModelsRevealSourceKey);
    let gen = app.models.source_key_reveal_gen;
    let _ = app.update(Msg::ModelsSourceKeyRevealed(gen, Ok("fixture-only".into())));
    assert_eq!(app.models.source_key_revealed.as_deref(), Some("fixture-only"));
    assert!(app.models.source_key_reveal_until.is_some());
    let _ = app.update(Msg::HideModelsSourceKey(gen + 99));
    assert!(app.models.source_key_revealed.is_some(), "wrong gen must not hide");
    let _ = app.update(Msg::HideModelsSourceKey(gen));
    assert!(app.models.source_key_revealed.is_none());
}

#[test]
fn late_model_source_key_cannot_reopen_closed_detail() {
    let mut app = test_app("wave4-mdl-late-key");
    app.win.manage_open = true;
    app.manage_tab = ManageTab::Models;
    let _ = app.update(Msg::ModelsOpenDetail(Some("fixture-model".into())));
    let _ = app.update(Msg::ModelsRevealSourceKey);
    let gen = app.models.source_key_reveal_gen;
    let _ = app.update(Msg::KeyEscape);
    assert!(app.models.detail_id.is_none());
    assert_ne!(app.models.source_key_reveal_gen, gen);
    let _ = app.update(Msg::ModelsOpenDetail(Some("fixture-model".into())));
    let _ = app.update(Msg::ModelsSourceKeyRevealed(gen, Ok("fixture-only".into())));
    assert!(app.models.source_key_revealed.is_none());
    assert!(app.models.source_key_reveal_until.is_none());

    let _ = app.update(Msg::ModelsRevealSourceKey);
    let gen = app.models.source_key_reveal_gen;
    let _ = app.update(Msg::ModelsSource("hapi".into()));
    let _ = app.update(Msg::ModelsOpenDetail(Some("fixture-model".into())));
    let _ = app.update(Msg::ModelsSourceKeyRevealed(gen, Err("late read failed".into())));
    assert!(app.toast.current.is_none(), "旧来源的读取失败不应覆盖当前页面");
}

#[test]
fn gateway_port_headers_masking_and_prefill_validation() {
    assert_eq!(parse_port("18771"), Ok(18771));
    assert!(parse_port("0").is_err());
    assert!(parse_port("70000").is_err());
    assert!(parse_port("abc").is_err());

    let h = parse_headers("X-A: 1; X-B: 2\nX-C: 3").expect("valid headers");
    assert_eq!(h.get("X-A").map(String::as_str), Some("1"));
    assert_eq!(h.get("X-B").map(String::as_str), Some("2"));
    assert_eq!(h.get("X-C").map(String::as_str), Some("3"));
    assert!(parse_headers("InvalidHeaderNoColon").is_err());
    assert!(parse_headers("X-Empty:").is_err());
    assert!(parse_headers(":no-key").is_err());

    assert_eq!(filter_custom_patterns("ab, xyz, 12, secret-token"), vec!["xyz", "secret-token"]);

    let mut app = test_app("wave4-gw-val");
    app.gateway.port = "0".into();
    let _ = app.update(Msg::GatewayApplyNetwork);
    assert!(app.toast.current.as_ref().is_some_and(|t| t.is_error));

    app.gateway.headers = "BrokenLine".into();
    let _ = app.update(Msg::GatewayPublish);
    assert!(app.toast.current.as_ref().is_some_and(|t| t.is_error));

    // Auto-prefill on Source / Template / Vault
    let vault = vec![VaultItem {
        id: "v1".into(),
        platform: "My Relay!".into(),
        label: "main".into(),
        hint: "****1234".into(),
        api_endpoint: "https://relay.example.com/v1".into(),
        website: String::new(),
        note: String::new(),
        created_at: 100,
        updated_at: 100,
    }];
    app.gateway.set_field(GatewayField::Source, "agent_platform".into());
    apply_field_prefill(&mut app.gateway, GatewayField::Source, &vault);
    assert_eq!(app.gateway.alias, "agent");
    assert!(app.gateway.base_url.contains("aiplatform.googleapis.com"));

    app.gateway.set_field(GatewayField::Source, "openai_compat".into());
    apply_field_prefill(&mut app.gateway, GatewayField::Source, &vault);
    app.gateway.set_field(GatewayField::Vault, "v1".into());
    apply_field_prefill(&mut app.gateway, GatewayField::Vault, &vault);
    assert_eq!(app.gateway.base_url, "https://relay.example.com/v1");
    assert_eq!(app.gateway.alias, "my-relay");

    app.gateway.set_field(GatewayField::Template, "hapi".into());
    apply_field_prefill(&mut app.gateway, GatewayField::Template, &vault);
    assert_eq!(app.gateway.base_url, "https://ai.yuchuantest.com/v1");
}

#[test]
fn gateway_top_start_ignores_unapplied_port() {
    let mut app = test_app("wave4-gw-start-saved");
    let _ = app.update(Msg::GatewayPort("0".into()));
    let _ = app.update(Msg::GatewayStart);
    assert!(!app.gateway.busy.is_empty(), "普通启动不应被未保存的无效端口草稿挡住");
    assert!(app.toast.current.is_none());
    assert!(app.gateway.dirty_network);

    let status = GatewayStatus {
        running: true,
        revision: 1,
        startup_error: None,
        settings: GwSettings::default(),
        lan_ips: vec![],
        sync_pending: false,
        sync_error: None,
    };
    let _ = app.update(Msg::GatewayNetworkDone(false, Ok(status.clone())));
    assert_eq!(app.gateway.port, "0", "普通启动保留尚未保存的草稿");
    let _ = app.update(Msg::GatewayPort("28773".into()));
    let _ = app.update(Msg::GatewayNetworkDone(true, Ok(status)));
    assert_eq!(app.gateway.port, "28773", "保存回执不能覆盖后续修改");
    assert!(app.gateway.dirty_network);
}

#[test]
fn gateway_empty_allowlist_survives_form_edit() {
    use crate::handlers::gateway_helpers::form_allowed_models;

    let mut app = test_app("wave4-gw-empty-allowlist");
    let channel = serde_json::from_value(json!({
        "channelId": "fixture",
        "source": "openai_compat",
        "alias": "fixture",
        "models": ["fixture-model"],
        "allowedModels": []
    }))
    .unwrap();
    let mut settings = GwSettings::default();
    settings.channels.push(channel);
    app.gateway_apply_status(GatewayStatus {
        running: false,
        revision: 1,
        startup_error: None,
        settings,
        lan_ips: vec![],
        sync_pending: false,
        sync_error: None,
    });
    let _ = app.update(Msg::GatewayEdit("fixture".into()));
    let _ = app.update(Msg::GatewayField(GatewayField::Alias, "renamed".into()));
    assert_eq!(form_allowed_models(&app.gateway), Some(vec![]), "编辑别名不能重新放行模型");

    let _ = app.update(Msg::GatewayToggleWhitelistModel("fixture-model".into()));
    assert_eq!(form_allowed_models(&app.gateway), Some(vec!["fixture-model".into()]));
    let _ = app.update(Msg::GatewayToggleWhitelistModel("fixture-model".into()));
    assert_eq!(form_allowed_models(&app.gateway), Some(vec![]));
    let _ = app.update(Msg::GatewayWhitelistAll(true));
    assert_eq!(form_allowed_models(&app.gateway), Some(vec!["fixture-model".into()]));
    let _ = app.update(Msg::GatewayWhitelistAll(false));
    assert_eq!(form_allowed_models(&app.gateway), Some(vec![]));
    let _ = app.update(Msg::GatewaySetWhitelistLimited(false));
    assert_eq!(form_allowed_models(&app.gateway), None);
    let _ = app.update(Msg::GatewayToggleWhitelistModel("fixture-model".into()));
    assert_eq!(form_allowed_models(&app.gateway), Some(vec![]), "取消最后一个模型应停用全部");
    let _ = app.update(Msg::GatewaySetWhitelistLimited(false));
    let _ = app.update(Msg::GatewaySetWhitelistLimited(true));
    assert_eq!(form_allowed_models(&app.gateway), Some(vec![]));
    let _ = app.update(Msg::GatewayField(GatewayField::ModelWhitelist, " fixture-model， fixture-model ".into()));
    assert_eq!(form_allowed_models(&app.gateway), Some(vec!["fixture-model".into()]));
    let _ = app.update(Msg::GatewayCancelEdit);
    assert_eq!(form_allowed_models(&app.gateway), None);
}

#[test]
fn gateway_dirty_drafts_protected_probe_isolated_and_clean_test_chat_format() {
    let mut app = test_app("wave4-gw-dirty");
    let _ = app.update(Msg::GatewayPort("19999".into()));
    let _ = app.update(Msg::GatewayField(GatewayField::CustomPatterns, "my-secret".into()));
    assert!(app.gateway.dirty_network);
    assert!(app.gateway.dirty_masking);

    let st = GatewayStatus {
        running: true,
        revision: 1,
        startup_error: None,
        settings: GwSettings::default(),
        lan_ips: vec!["192.168.1.10".into()],
        sync_pending: false,
        sync_error: None,
    };
    app.gateway_apply_status(st);
    assert_eq!(app.gateway.port, "19999", "dirty port must survive refresh");
    assert_eq!(app.gateway.custom_patterns, "my-secret", "dirty masking must survive refresh");
    assert_eq!(app.gateway.selected_lan_ip, "192.168.1.10");

    // Probe must NOT overwrite test_result / test_thinking / test_content
    app.gateway.test_result = "existing-chat-result".into();
    app.gateway.test_thinking = "existing-think".into();
    app.gateway.test_content = "existing-body".into();
    let _ = app.update(Msg::GatewayProbeDone(
        "ch1".into(),
        Ok(ChannelTestResult {
            ok: true,
            mode: "models_probe".into(),
            status: Some(200),
            ms: 88,
            latency_ms: 88,
            fetched_count: Some(5),
            model: Some("gpt-4o".into()),
            note: None,
            error: None,
        }),
    ));
    assert_eq!(app.gateway.test_result, "existing-chat-result");
    assert_eq!(app.gateway.test_thinking, "existing-think");
    assert_eq!(app.gateway.test_content, "existing-body");
    assert!(app.gateway.probe_results.get("ch1").is_some_and(|(ok, m)| *ok && m.contains("5 个模型")));

    // Clear diag shows toast
    let _ = app.update(Msg::GatewayClearDiag);
    assert_eq!(
        app.toast.current.as_ref().map(|t| t.message.as_str()),
        Some("诊断记录已清空")
    );

    // Clean test chat formatting (never Rust Debug Some/None or 0ms TTFT)
    let summary = format_test_chat_summary(&ChatTestResult {
        ok: true,
        status: 200,
        latency_ms: 350,
        first_byte_ms: None,
        frame_count: 1,
        requested_model: "m/a".into(),
        upstream_model: "a".into(),
        thinking: String::new(),
        content: "hello".into(),
        refusal_chars: 0,
        tool_call_count: 0,
        tool_call_chars: 0,
        finish_reason: Some("stop".into()),
        transforms: vec!["strip_penalty".into()],
        prompt_tokens: Some(12),
        completion_tokens: None,
        diag_note: Some("note-1".into()),
        error: None,
    });
    assert!(!summary.contains("Some("));
    assert!(!summary.contains("None"));
    assert!(!summary.contains("首字 0ms"));
    assert!(summary.contains("tokens: 12 / ?"));
    assert!(summary.contains("strip_penalty"));
    assert!(summary.contains("note-1"));
    assert!(summary.contains("未返回思维链"));

    // Env snippet embeds real secret, never placeholder
    let env = format_env_snippet("18771", "gt_real_secret_xyz", "hapi/gpt-5", false);
    assert!(env.contains("OPENAI_API_KEY=gt_real_secret_xyz"));
    assert!(!env.contains("<你的网关密钥>"));
}

#[test]
fn sync_reauth_channels_conceal_and_no_plaintext_leak_in_note() {
    let mut app = test_app("wave4-sync");
    // Error prefix stripping
    assert_eq!(sync_error_text("SYNC_AUTH: 授权过期"), "授权过期");
    assert_eq!(sync_error_text("普通错误"), "普通错误");

    // SyncCreated & SyncRotated must NEVER put plaintext sync_code into note
    let _ = app.update(Msg::SyncCreated(Ok(SyncCreateResult {
        gist_id: "00112233445566778899aabbccddeeff".into(),
        sync_code: "GT1.SECRET_DO_NOT_LEAK".into(),
        seq: 1,
        bytes: 128,
    })));
    assert!(!app.sync.note.contains("GT1.SECRET_DO_NOT_LEAK"));

    let _ = app.update(Msg::SyncRotated(Ok(SyncCreateResult {
        gist_id: "ffeeddccbbaa99887766554433221100".into(),
        sync_code: "GT1.ROTATED_SECRET".into(),
        seq: 1,
        bytes: 128,
    })));
    assert!(!app.sync.note.contains("GT1.ROTATED_SECRET"));

    // OAuth poll network error keeps session and schedules retry with Chinese note
    app.sync.oauth = Some(OAuthStart {
        user_code: "ABCD-1234".into(),
        verification_uri: "https://github.com/login/device".into(),
        expires_in: 900,
        interval: 5,
    });
    let _ = app.update(Msg::SyncOauthPolled(Err("timeout".into())));
    assert!(app.sync.oauth.is_some());
    assert_eq!(app.sync.note, "轮询失败，稍后重试");

    // Authorized clears oauth & load_error and refreshes cfg/brief
    app.sync.load_error = Some("stale err".into());
    let _ = app.update(Msg::SyncOauthPolled(Ok(OAuthPoll::Authorized {
        login: "alice".into(),
        user_id: 1,
    })));
    assert!(app.sync.oauth.is_none());
    assert!(app.sync.load_error.is_none());

    // Entering Sync shows code, leaving conceals code and clears drafts
    let _ = app.update(Msg::SelectManageTab(ManageTab::Sync));
    assert!(!app.sync.code_hidden);
    app.sync.restore_code = "GT1.draft".into();
    let _ = app.update(Msg::SelectManageTab(ManageTab::Index));
    assert!(app.sync.code_hidden);
    assert!(app.sync.restore_code.is_empty());

    // Eligible channels use !hidden && !auto_hidden (NOT has_key)
    let web_ch = ChannelView {
        id: "codex".into(),
        has_key: false,
        hidden: false,
        auto_hidden: false,
        ..Default::default()
    };
    let hidden_ch = ChannelView {
        id: "h1".into(),
        has_key: true,
        hidden: false,
        auto_hidden: true,
        ..Default::default()
    };
    assert!(sync_eligible_channel(&web_ch));
    assert!(!sync_eligible_channel(&hidden_ch));
    assert!(is_sync_channel_selected(
        "antigravity:acc1",
        &["antigravity".to_string()]
    ));

    // Commander busy guard
    let _ = app.update(Msg::CommanderStart);
    assert_eq!(app.run.commander_busy, Some("启动中…"));
    let _ = app.update(Msg::CommanderStartDone(Ok(())));
    assert_eq!(app.run.commander_busy, None);
    let _ = app.update(Msg::CommanderStop);
    assert_eq!(app.run.commander_busy, Some("停止中…"));
    let _ = app.update(Msg::CommanderStopDone);
    assert_eq!(app.run.commander_busy, None);
}
