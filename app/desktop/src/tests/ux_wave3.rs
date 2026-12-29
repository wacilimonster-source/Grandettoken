//! Wave 3 回归测试：Antigravity 组/账号排序、自定义渠道编辑与外观编辑免重测、
//! 网关 350ms 白名单防抖/网络撤销/账本诊断展开、签到分页、外观清空、快捷键拒绝提示与关于页收起。

use tokenscope_core::config::Config;
use tokenscope_core::custom::CustomChannel;
use tokenscope_core::fetch::ChannelView;
use tokenscope_core::gateway::{Published, Settings as GwSettings};
use tokenscope_runtime::gateway_svc::GatewayStatus;

use super::test_app;
use crate::ui::manage::channels_order::move_in_order;
use crate::ui::manage::ManageUiMsg;
use crate::Msg;

fn ch(id: &str) -> ChannelView {
    ChannelView {
        id: id.into(),
        name: id.into(),
        has_key: true,
        valid: true,
        ..Default::default()
    }
}

#[test]
fn antigravity_account_move_stays_inside_group_and_group_moves_as_block() {
    let mut cfg = Config::default();
    cfg.channel_order = vec![
        "codex".into(),
        "antigravity:a1".into(),
        "antigravity:a2".into(),
        "qoder".into(),
    ];
    let list = vec![
        ch("codex"),
        ch("antigravity:a1"),
        ch("antigravity:a2"),
        ch("qoder"),
    ];

    // 账号 a1 已是组内第一个，再上移应返回 None（不得漂出分组压到 codex 上方）
    assert_eq!(move_in_order(&cfg, &list, "antigravity:a1", -1), None);
    // 账号 a1 下移 -> 与 a2 互换
    let swapped = move_in_order(&cfg, &list, "antigravity:a1", 1).expect("组内互换");
    assert_eq!(
        swapped,
        vec!["codex", "antigravity:a2", "antigravity:a1", "qoder"]
    );
    // 账号 a2 已是组内最后一个，再下移返回 None
    assert_eq!(move_in_order(&cfg, &list, "antigravity:a2", 1), None);

    // 整个 Antigravity 分组上移 -> 整组越过 codex
    let group_up = move_in_order(&cfg, &list, "antigravity", -1).expect("分组整组上移");
    assert_eq!(
        group_up,
        vec!["antigravity:a1", "antigravity:a2", "codex", "qoder"]
    );
}

#[test]
fn custom_channel_cosmetic_edits_preserve_tested_rev_and_edit_prefills() {
    let mut app = test_app("ux-w3-custom");
    app.cfg.custom_channels.push(CustomChannel {
        id: "custom-1".into(),
        name: "我的站".into(),
        short: "自".into(),
        color: "#5b8def".into(),
        url: "https://api.example.com/quota".into(),
        method: "GET".into(),
        body: None,
        path: "data.balance".into(),
        scale: 1.0,
        unit: "CNY".into(),
        probe_only: false,
        probe_url: None,
    });

    let _ = app.update(Msg::Manage(ManageUiMsg::CustomEdit("custom-1".into())));
    assert_eq!(app.channel_form.custom_editing_id.as_deref(), Some("custom-1"));
    assert!(app.channel_form.custom_box_open);
    let rev_after_edit = app.channel_form.custom_rev;
    assert_eq!(app.channel_form.custom_tested_rev, Some(rev_after_edit));

    // 外观字段修改不失效测试签名
    let _ = app.update(Msg::CustomName("新名称".into()));
    let _ = app.update(Msg::CustomShort("新".into()));
    let _ = app.update(Msg::CustomColor("#88aa33".into()));
    assert_eq!(app.channel_form.custom_tested_rev, Some(rev_after_edit));

    // 取数 URL 修改必须要求重新测试
    let _ = app.update(Msg::CustomUrl("https://api.example.com/v2".into()));
    assert_eq!(app.channel_form.custom_tested_rev, None);

    let _ = app.update(Msg::Manage(ManageUiMsg::CustomCancelEdit));
    assert!(app.channel_form.custom_editing_id.is_none());
    assert!(!app.channel_form.custom_box_open);
}

#[test]
fn gateway_whitelist_debounce_updates_optimistically_and_handles_failure() {
    let mut app = test_app("ux-w3-gw-wl");
    let mut st = GatewayStatus {
        running: true,
        revision: 1,
        startup_error: None,
        settings: GwSettings::default(),
        lan_ips: vec![],
        sync_pending: false,
        sync_error: None,
    };
    st.settings.channels.push(Published {
        channel_id: "ch1".into(),
        vault_id: String::new(),
        no_upstream_key: true,
        source: "openai_compat".into(),
        wire: Default::default(),
        template: String::new(),
        base_url: "https://example.com/v1".into(),
        alias: "s4".into(),
        host: "example.com".into(),
        models: vec!["m1".into(), "m2".into()],
        manual_models: vec![],
        updated_at: 1,
        allowed_models: None,
        system_proxy: false,
        custom_headers: Default::default(),
        thinking_mode: Default::default(),
        thought_policy: Default::default(),
        safety_policy: Default::default(),
        vertex_location: String::new(),
        last_status: "ok".into(),
        last_error: None,
        last_checked_at: None,
    });
    app.gateway.apply_status(st);

    // 点击切换白名单：即时乐观生效，不弹 Toast，进入 350ms 防抖待落盘队列
    let _ = app.update(Msg::GatewayChannelWhitelistToggle("ch1".into(), "m1".into()));
    assert!(app.gateway.whitelist_debounce_pending);
    assert!(app.toast.current.is_none());
    let ch_ref = &app.gateway.status.as_ref().unwrap().settings.channels[0];
    assert_eq!(app.gateway.effective_allowed(ch_ref), Some(["m2".to_string()].as_slice()));

    // 过期的代际刷新消息必须被忽略
    let stale_gen = app.gateway.whitelist_debounce_gen - 1;
    let _ = app.update(Msg::Manage(ManageUiMsg::GatewayWhitelistFlush(stale_gen)));
    assert!(app.gateway.whitelist_debounce_pending);

    // 正常触发防抖 flush：进入飞行态并递增 flush_gen；飞行期间新 flush 不重入
    let cur_gen = app.gateway.whitelist_debounce_gen;
    let _ = app.update(Msg::Manage(ManageUiMsg::GatewayWhitelistFlush(cur_gen)));
    assert!(!app.gateway.whitelist_debounce_pending);
    assert!(app.gateway.whitelist_in_flight);
    let fg1 = app.gateway.whitelist_flush_gen;

    // 过期代际的迟到回执必须被直接忽略
    let _ = app.update(Msg::Manage(ManageUiMsg::GatewayWhitelistFlushed(
        fg1 - 1,
        vec!["ch1".into()],
        Err("stale receipt".into()),
    )));
    assert!(app.gateway.whitelist_in_flight);
    assert!(app.gateway.pending_whitelists.contains_key("ch1"));
    assert!(app.toast.current.is_none());

    // 若渠道在落盘飞行期间已被下架，回执 Ok 须清理其残留 pending，且无多余待写项
    let empty_st = GatewayStatus {
        running: true,
        revision: 2,
        startup_error: None,
        settings: GwSettings::default(),
        lan_ips: vec![],
        sync_pending: false,
        sync_error: None,
    };
    let _ = app.update(Msg::Manage(ManageUiMsg::GatewayWhitelistFlushed(
        fg1,
        vec!["ch1".into()],
        Ok(empty_st),
    )));
    assert!(!app.gateway.whitelist_in_flight);
    assert!(!app.gateway.pending_whitelists.contains_key("ch1"));

    // 再次模拟落盘失败：必须清除乐观条目并弹出错误 Toast
    app.gateway.pending_whitelists.insert("ch1".into(), Some(vec!["m2".into()]));
    app.gateway.whitelist_in_flight = true;
    let fg2 = app.gateway.whitelist_flush_gen;
    let _ = app.update(Msg::Manage(ManageUiMsg::GatewayWhitelistFlushed(
        fg2,
        vec!["ch1".into()],
        Err("db locked".into()),
    )));
    assert!(!app.gateway.whitelist_in_flight);
    assert!(!app.gateway.pending_whitelists.contains_key("ch1"));
    assert!(app.toast.current.as_ref().is_some_and(|t| t.is_error));
}

#[test]
fn manage_ui_helpers_cover_network_discard_usage_row_display_run_and_about() {
    let mut app = test_app("ux-w3-misc");
    let mut st = GatewayStatus {
        running: false,
        revision: 1,
        startup_error: None,
        settings: GwSettings::default(),
        lan_ips: vec![],
        sync_pending: false,
        sync_error: None,
    };
    st.settings.port = 18771;
    app.gateway.apply_status(st);

    // 网关网络修改撤销 + 账本行展开切换
    let _ = app.update(Msg::GatewayPort("19999".into()));
    assert!(app.gateway.dirty_network);
    let _ = app.update(Msg::Manage(ManageUiMsg::GatewayDiscardNetwork));
    assert!(!app.gateway.dirty_network);
    assert_eq!(app.gateway.port, "18771");

    let _ = app.update(Msg::Manage(ManageUiMsg::GatewayUsageToggleRow(42)));
    assert_eq!(app.gateway.usage_expanded_row, Some(42));
    let _ = app.update(Msg::Manage(ManageUiMsg::GatewayUsageToggleRow(42)));
    assert_eq!(app.gateway.usage_expanded_row, None);

    // 签到分页与外观一键清空
    let _ = app.update(Msg::Manage(ManageUiMsg::CheckinLoadMoreHistory));
    assert_eq!(app.run.ck_hist_limit, 40);
    app.folded = vec!["codex".into()];
    let _ = app.update(Msg::Manage(ManageUiMsg::DisplayClearFolded));
    assert!(app.folded.is_empty());

    // 快捷键录制拒绝提示 & 关于页收起/取消清空
    app.run.hotkey_recording = true;
    let _ = app.update(Msg::Manage(ManageUiMsg::HotkeyRecordRejected("需修饰键".into())));
    assert_eq!(app.run.hotkey_reject_hint, "需修饰键");
    let _ = app.update(Msg::HotkeyRecordCancel);
    assert!(app.run.hotkey_reject_hint.is_empty());

    app.run.clear_confirm = true;
    app.run.report = "ok".into();
    app.log_tail = "tail".into();
    app.sync.diag_output = "payload".into();
    let _ = app.update(Msg::Manage(ManageUiMsg::AboutCancelClearLog));
    let _ = app.update(Msg::Manage(ManageUiMsg::AboutCloseReport));
    let _ = app.update(Msg::Manage(ManageUiMsg::AboutCloseLogTail));
    let _ = app.update(Msg::Manage(ManageUiMsg::SyncClearDiagOutput));
    assert!(!app.run.clear_confirm);
    assert!(app.run.report.is_empty());
    assert!(app.log_tail.is_empty());
    assert!(app.sync.diag_output.is_empty());
}
