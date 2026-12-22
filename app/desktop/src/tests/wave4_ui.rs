//! Wave 4 UI 辅助口径与视图渲染回归测试（密钥箱模型区、网关四页签、Gemini 代理、同步到手机）。

use std::collections::BTreeMap;

use tokenscope_core::config::Config;
use tokenscope_core::fetch::ChannelView;
use tokenscope_core::gateway::http::GatewayDiagEntry;
use tokenscope_core::gateway::{Published, Settings as GwSettings};
use tokenscope_core::store::gateway::{GatewayUsageByKey, GatewayUsageRecent, GatewayUsageSummary};
use tokenscope_core::store::VaultItem;
use tokenscope_core::vault_models::{VaultModelAdapter, VaultModelCatalog, VaultModelRow};
use tokenscope_runtime::commander::CommanderSnapshot;
use tokenscope_runtime::gateway_svc::GatewayStatus;
use tokenscope_runtime::sync_flow::SyncPreview;

use crate::gateway_state::GatewayState;
use crate::sync_state::SyncUiState;
use crate::theme::DARK;
use crate::ui::manage::advanced::{commander_description, commander_view};
use crate::ui::manage::gateway::{self, GatewayCtx};
use crate::ui::manage::gateway_channels::is_channel_stale;
use crate::ui::manage::gateway_diag::format_diag_meta;
use crate::ui::manage::sync::{self, SyncCtx};
use crate::ui::manage::vault_models_ui::models_section;
use crate::vault_models_state::VaultModelsState;

#[test]
fn vault_models_section_renders_priced_and_unpriced_states() {
    let mut state = VaultModelsState::default();
    state.catalogs.insert(
        "v1".into(),
        VaultModelCatalog {
            vault_id: "v1".into(),
            adapter: VaultModelAdapter::FourSapi,
            fetched_at: 1_700_000_000,
            host: "4sapi.com".into(),
            base_url: "https://4sapi.com/v1".into(),
            has_price: true,
            key_fp: String::new(),
            note: None,
            rows: vec![
                VaultModelRow {
                    id: "gpt-5".into(),
                    api_protocol: Some(tokenscope_core::models::ApiProtocol::OpenAiChatCompletions),
                    base_url: "https://4sapi.com/v1".into(),
                    endpoint: "https://4sapi.com/v1/chat/completions".into(),
                    price_input: Some(10.0),
                    price_output: Some(20.0),
                    context: Some("256K".into()),
                    multimodal: Some(true),
                    manual: false,
                    ..Default::default()
                },
                VaultModelRow {
                    id: "custom-manual".into(),
                    api_protocol: Some(tokenscope_core::models::ApiProtocol::OpenAiChatCompletions),
                    base_url: "https://4sapi.com/v1".into(),
                    endpoint: "https://4sapi.com/v1/chat/completions".into(),
                    manual: true,
                    ..Default::default()
                },
            ],
        },
    );
    let item = VaultItem {
        id: "v1".into(),
        platform: "4SAPI".into(),
        label: "主账号".into(),
        api_endpoint: "https://4sapi.com/v1".into(),
        ..Default::default()
    };
    let _el = models_section(DARK, 1.0, &item, false, "", &state, None, None);
}

#[test]
fn gateway_helpers_and_all_four_tabs_render_cleanly() {
    let vault = vec![VaultItem {
        id: "v1".into(),
        platform: "4SAPI".into(),
        label: "主账号".into(),
        hint: "****9999".into(),
        api_endpoint: "https://4sapi.com/v1".into(),
        website: String::new(),
        note: String::new(),
        created_at: 100,
        updated_at: 200,
        ..Default::default()
    }];
    let ch = Published {
        channel_id: "ch1".into(),
        vault_id: "v1".into(),
        no_upstream_key: false,
        source: "openai_compat".into(),
        wire: Default::default(),
        template: "4sapi".into(),
        base_url: "https://4sapi.com/v1".into(),
        alias: "s4".into(),
        host: "4sapi.com".into(),
        models: vec!["gpt-5".into(), "claude-5".into()],
        manual_models: vec![],
        updated_at: 100, // differs from vault.updated_at (200) -> stale!
        allowed_models: Some(vec!["gpt-5".into()]),
        system_proxy: true,
        custom_headers: BTreeMap::new(),
        thinking_mode: Default::default(),
        thought_policy: Default::default(),
        safety_policy: Default::default(),
        vertex_location: String::new(),
        last_status: "ok".into(),
        last_error: None,
        last_checked_at: None,
    };
    assert!(is_channel_stale(&ch, &vault));

    let diag = GatewayDiagEntry {
        id: 1,
        timestamp: 1_700_000_000,
        channel_id: "ch1".into(),
        channel_alias: "s4".into(),
        source: "openai_compat".into(),
        model: "gpt-5".into(),
        upstream_model: None,
        masked_count: 2,
        protocol: "chat".into(),
        stream: true,
        status: 200,
        latency_ms: 420,
        first_byte_ms: Some(90),
        frame_count: 14,
        transforms: vec!["strip_top_p".into()],
        thinking_chars: 120,
        content_chars: 45,
        refusal_chars: 0,
        tool_call_count: 1,
        tool_call_chars: 30,
        finish_reason: Some("stop".into()),
        prompt_tokens: Some(100),
        cached_prompt_tokens: Some(50),
        cache_creation_tokens: None,
        completion_tokens: Some(20),
        reasoning_tokens: None,
        estimated_cost_cny: Some(0.0123),
        prefix_stable_pct: Some(96.0),
        prefix_first_diff: None,
        cache_attribution: Some("前缀稳定（96.0%），上游缓存命中".into()),
        diag_note: Some("diag-hint".into()),
        error: None,
        agent: Some("Codex".into()),
    };
    let meta = format_diag_meta(&diag);
    assert!(meta.contains("SSE 14帧"));
    assert!(meta.contains("思考 120字 / 正文 45字"));
    assert!(meta.contains("工具 1次(30字)"));
    assert!(meta.contains("结束 stop"));
    assert!(meta.contains("tok 100/20"));
    assert!(meta.contains("缓存命中 50%"));
    assert!(meta.contains("前缀稳 96%"));
    assert!(meta.contains("脱敏 2"));

    // 长上下文 0 命中且中段变动时，明确显示 0% 与首个变化位置
    let miss_diag = GatewayDiagEntry {
        prompt_tokens: Some(60000),
        cached_prompt_tokens: None,
        prefix_stable_pct: Some(12.0),
        prefix_first_diff: Some("contents[4]".into()),
        cache_attribution: Some("客户端前缀被破坏（首个变化 contents[4]，稳定 12.0%）".into()),
        ..diag.clone()
    };
    let miss_meta = format_diag_meta(&miss_diag);
    assert!(miss_meta.contains("缓存命中 0%"));
    assert!(miss_meta.contains("前缀稳 12% (首变 contents[4])"));

    let mut gw = GatewayState::default();
    gw.lan = true;
    gw.source = "agent_platform".into();
    gw.wire = "vertex_native".into();
    gw.vertex_location = "asia-southeast1".into();
    gw.publish_form_open = true;
    gw.open_channels.insert("ch1".into());
    gw.diag_entries = vec![diag, miss_diag];
    gw.usage_summary = Some(GatewayUsageSummary {
        since_ts: 1_700_000_000,
        dropped_records: 3,
        total_requests: 10,
        ok_requests: 9,
        error_requests: 1,
        prompt_tokens: 1000,
        cached_prompt_tokens: 400,
        cache_creation_tokens: 100,
        completion_tokens: 500,
        reasoning_tokens: 200,
        cache_hit_rate: Some(0.4),
        ttft_p50_ms: Some(120),
        ttft_p95_ms: Some(300),
        estimated_cost_cny: Some(0.0456),
        priced_requests: 8,
        by_channel: vec![GatewayUsageByKey {
            key: "ch1".into(),
            label: "s4".into(),
            requests: 10,
            errors: 1,
            prompt_tokens: 1000,
            cached_prompt_tokens: 400,
            completion_tokens: 500,
            estimated_cost_cny: Some(0.0456),
            ..Default::default()
        }],
        by_model: vec![GatewayUsageByKey {
            key: "s4/gpt-5".into(),
            label: "s4/gpt-5".into(),
            requests: 10,
            prompt_tokens: 1000,
            cached_prompt_tokens: 400,
            reasoning_tokens: 200,
            estimated_cost_cny: Some(0.0456),
            ..Default::default()
        }],
        recent: vec![GatewayUsageRecent {
            id: 1,
            ts: 1_700_000_000,
            channel_id: "ch1".into(),
            channel_alias: "s4".into(),
            model: "gpt-5".into(),
            protocol: "chat".into(),
            stream: true,
            status: 200,
            latency_ms: 300,
            first_byte_ms: Some(80),
            prompt_tokens: Some(100),
            cached_prompt_tokens: Some(40),
            completion_tokens: Some(50),
            reasoning_tokens: Some(10),
            masked_count: 1,
            estimated_cost_cny: Some(0.0012),
            error_code: None,
            agent: Some("Claude Code".into()),
        }],
    });
    let mut gw_settings = GwSettings::default();
    gw_settings.channels = vec![ch];
    gw.apply_status(GatewayStatus {
        running: true,
        revision: 1,
        startup_error: None,
        settings: gw_settings,
        lan_ips: vec!["192.168.1.5".into()],
        sync_pending: false,
        sync_error: None,
    });
    for tab in 0..=3u8 {
        gw.tab = tab;
        let _el = gateway::view(
            DARK,
            1.0,
            GatewayCtx {
                state: &gw,
                vault_items: &vault,
            },
        );
    }
}

#[test]
fn commander_and_sync_views_cover_all_wave4_states() {
    let pairing_waiting = CommanderSnapshot {
        phase: "pairing".into(),
        status: "raw english status".into(),
        code: None,
        verification_url: None,
        active: true,
        direct_mode: false,
        elapsed_secs: None,
        logs: vec![],
    };
    assert_eq!(commander_description(&pairing_waiting), "正在获取配对码和验证地址。");
    let failed = CommanderSnapshot {
        phase: "failed".into(),
        status: "端口被占用".into(),
        ..pairing_waiting.clone()
    };
    assert_eq!(commander_description(&failed), "端口被占用");
    let retrying = CommanderSnapshot {
        phase: "reconnecting".into(),
        status: "网络连接失败（fetch failed），5 秒后第 1/3 次自动重试…".into(),
        ..pairing_waiting.clone()
    };
    assert!(commander_description(&retrying).contains("fetch failed"));
    let online = CommanderSnapshot {
        phase: "online".into(),
        status: "raw online".into(),
        ..pairing_waiting.clone()
    };
    assert!(commander_description(&online).contains("托盘"));
    let _c1 = commander_view(DARK, 1.0, &online, false, None);
    let _c2 = commander_view(DARK, 1.0, &online, true, Some("停止中…"));
    let _c3 = commander_view(DARK, 1.0, &pairing_waiting, false, None);

    // Sync view: configured with keyError (empty code) must stay in configured mode
    let mut cfg = Config::default();
    cfg.sync_relay_id = Some("00112233445566778899aabbccddeeff".into());
    let mut st = SyncUiState::default();
    st.preview = Some(SyncPreview {
        code: String::new(),
        qr_svg: String::new(),
        channels: 1,
        last_upload_at: None,
        github_login: Some("alice".into()),
        enabled: false,
        remote_links_enabled: false,
        remote_links: vec![],
        interval_sec: 60,
        pending_seq: None,
        next_allowed_at: None,
        last_error: None,
        key_error: Some("keyring missing".into()),
    });
    st.more_open = true;
    st.recovery_open = true;
    st.recovery_scanned = true;
    st.forget_confirm = cfg.sync_relay_id.clone();
    st.disconnect_confirm = true;
    st.restore_confirm = Some((None, Some("GT1.sample".into())));
    st.diag_output = "x".repeat(1200);
    let chs = vec![
        ChannelView {
            id: "codex".into(),
            name: "Codex".into(),
            has_key: false,
            hidden: false,
            auto_hidden: false,
            ..Default::default()
        },
        ChannelView {
            id: "custom-1".into(),
            name: "自建".into(),
            has_key: false,
            hidden: false,
            auto_hidden: false,
            ..Default::default()
        },
    ];
    let _s1 = sync::view(DARK, 1.0, SyncCtx { state: &st, cfg: &cfg, channels: &chs });

    // Load error card when preview is None
    let err_st = SyncUiState {
        load_error: Some("数据库忙".into()),
        ..Default::default()
    };
    let default_cfg = Config::default();
    let _s2 = sync::view(DARK, 1.0, SyncCtx { state: &err_st, cfg: &default_cfg, channels: &chs });
}
