//! MVU 单元测试：配置回滚、Toast、事件驱动基线。

mod pill;
mod damage_patch;
mod click_targets;
mod toolbar_alignment;
mod compact_bar;
mod window_background;
mod detail_flow;
mod diag_log;
mod hotkey_record;
mod interaction;
mod layout_overflow;
mod maintenance;
mod wave1;
mod wave1_ui;
mod wave2;
mod wave2_ui;
mod wave3;
mod wave3_ui;
mod wave4;
mod wave4_gateway_save;
mod wave4_ui;
mod ux_wave1;
mod ux_wave2;
mod ux_wave3;

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use tokio::sync::broadcast;
use tokenscope_runtime::commander::CommanderService;
use tokenscope_runtime::AppRuntime;

use crate::toast::ToastQueue;
use crate::ui::manage::channels::ChannelFormState;
use crate::ui::manage::ManageTab;
use crate::window_form::WindowMachine;
use crate::{DesktopApp, Msg};

fn test_db_path(name: &str) -> std::path::PathBuf {
    std::env::temp_dir()
        .join(format!("gt-desktop-{name}-{}", std::process::id()))
        .join("tokenscope.db")
}

fn test_app(name: &str) -> DesktopApp {
    static KEYRING: std::sync::Once = std::sync::Once::new();
    KEYRING.call_once(|| {
        keyring::set_default_credential_builder(keyring::mock::default_credential_builder());
    });
    let db = test_db_path(name);
    std::fs::create_dir_all(db.parent().expect("test database directory"))
        .expect("create test database directory");
    let _ = std::fs::remove_file(&db);
    let runtime = AppRuntime::open(&db).expect("open test db");
    let cfg = runtime.get_config();
    let commander = Arc::new(CommanderService::default());
    let commander_snap = commander.status();
    let sync_brief = runtime.sync_brief();
    let snapshot = runtime.subscribe_snapshot().borrow().clone();
    let (tray_tx, _) = broadcast::channel(4);
    DesktopApp {
        runtime,
        snapshot,
        snapshot_rev: 0,
        cfg,
        cfg_gen: 0,
        win: WindowMachine::default(),
        detail_id: None,
        expiry_only: false,
        codex_advice: None,
        codex_status: String::new(),
        codex_profile: tokenscope_core::codex_reset::Profile::default(),
        codex_subs: Default::default(),
        codex_subs_rev: 0,
        ledger_cache: Default::default(),
        detail: crate::detail_state::DetailState::default(),
        manage_tab: ManageTab::Index,
        manage_return: crate::handlers::ManageReturn::Index,
        channel_form: ChannelFormState::default(),
        refreshing: false,
        update_msg: String::new(),
        log_tail: String::new(),
        vault_query: String::new(),
        vault_form: crate::ui::manage::vault::VaultFormState::default(),
        vault_sort: 0,
        vault_delete_pending: None,
        vault_items: Vec::new(),
        vault_models: crate::vault_models_state::VaultModelsState::default(),
        channel_model_counts: Default::default(),
        vault_revealed: None,
        vault_reveal_until: None,
        vault_reveal_gen: 0,
        commander,
        commander_snap,
        sync_brief,
        promo: crate::overlay_state::PromoUiState::default(),
        plan_settings: Default::default(),
        plan_settings_rev: 0,
        plan_events_cache: std::cell::RefCell::new(crate::app::PlanEventsCache::default()),
        checkin_days: Vec::new(),
        checkin_history: Vec::new(),
        checkin_first_ts: Default::default(),
        checkin_month_credits: 0.0,
        checkin_error: None,
        checkin_filter: String::new(),
        checkin_busy: None,
        checkin_note: String::new(),
        gateway: crate::gateway_state::GatewayState::default(),
        sync: crate::sync_state::SyncUiState::default(),
        run: crate::run_state::RunState::default(),
        visible_flag: Arc::new(AtomicBool::new(true)),
        tray: None,
        tray_tx,
        toast: ToastQueue::default(),
        startup_note: None,
        banner_dismissed: false,
        win_move_pending: false,
        win_move_gen: 0,
        focus_index: None,
        manage_focus: None,
        show_promo: false,
        show_remote: false,
        remote: crate::remote_state::RemoteUiState::default(),
        show_update_card: false,
        folded: Vec::new(),
        fold_open: false,
        refresh_flash: false,
        refresh_gen: 0,
        quitting: false,
        update: None,
        update_phase: crate::overlay_state::UpdatePhase::Idle,
        update_progress: None,
        ag_names: Default::default(),
        ag_path: String::new(),
        pill_index: 0,
        pill_next: std::time::Instant::now(),
        pill_peek_gen: 0,
        dock_hover_gen: 0,
        dock_preview: None,
        dock_hover_pending: false,
        dock_collapse_pending: false,
        dock_collapse_gen: 0,
        dock_ignore_exit_until: std::time::Instant::now(),
        self_move_until: std::time::Instant::now(),
        _instance_guard: None,
    }
}

#[test]
fn save_failure_rolls_back_memory_and_shows_error_toast() {
    let mut app = test_app("rollback");
    let prev = Arc::new(app.cfg.clone());
    // 任意一个配置字段的乐观更新（这里借 theme 字段当样本）。
    app.cfg.theme = "light".into();
    app.cfg_gen += 1;
    let gen = app.cfg_gen;

    let _ = app.update(Msg::CfgSaved {
        result: Err("disk full".into()),
        prev,
        gen,
    });

    assert_eq!(app.cfg.theme, "dark", "内存配置必须回滚");
    let toast = app.toast.current.as_ref().expect("错误 Toast");
    assert!(toast.is_error);
    assert!(toast.message.contains("保存设置失败"));
}

#[test]
fn stale_save_failure_does_not_clobber_newer_save() {
    let mut app = test_app("stale-rollback");
    let prev = Arc::new(app.cfg.clone());
    app.cfg.theme = "light".into();
    app.cfg_gen += 1;
    let stale_gen = app.cfg_gen;
    // 之后的保存成功了，内存里是新值。
    app.cfg.font_scale = "lg".into();
    app.cfg_gen += 1;

    let _ = app.update(Msg::CfgSaved {
        result: Err("late failure".into()),
        prev,
        gen: stale_gen,
    });

    assert_eq!(app.cfg.theme, "light");
    assert_eq!(app.cfg.font_scale, "lg");
    assert!(app.toast.current.as_ref().unwrap().is_error);
}

#[test]
fn toast_expiry_only_clears_matching_message() {
    let mut app = test_app("toast");
    let _ = app.update(Msg::ShowToast {
        message: "第一条".into(),
        is_error: false,
    });
    let first = app.toast.current.as_ref().unwrap().id;
    let _ = app.update(Msg::ShowToast {
        message: "第二条".into(),
        is_error: true,
    });
    let _ = app.update(Msg::ToastExpired(first));
    assert!(app.toast.current.is_some());
    let second = app.toast.current.as_ref().unwrap().id;
    let _ = app.update(Msg::ToastExpired(second));
    assert!(app.toast.current.is_none());
}

#[test]
fn idle_tick_is_not_high_frequency() {
    let app = test_app("tick");
    assert!(
        app.tick_ms() >= 1000,
        "空闲时不得回到 250ms 级别的高频轮询"
    );
}

#[test]
fn banner_dismiss_and_navigation_still_work() {
    let mut app = test_app("nav");
    app.startup_note = Some("测试启动错误".into());
    let _ = app.update(Msg::DismissBanner);
    assert!(app.banner_dismissed);
    let _ = app.update(Msg::OpenManage);
    assert!(app.win.manage_open);
    let _ = app.update(Msg::CloseManage);
    assert!(!app.win.manage_open);
}

#[test]
fn vault_reveal_deadline_is_set() {
    let mut app = test_app("vault");
    let _ = app.update(Msg::RevealVaultSecret("k1".into()));
    let gen = app.vault_reveal_gen;
    let _ = app.update(Msg::VaultRevealed(gen, Ok(("k1".into(), "secret".into()))));
    assert!(app.vault_revealed.is_some());
    assert!(app.vault_reveal_until.is_some());
    let _ = app.update(Msg::VaultRevealExpired(gen - 1));
    assert!(app.vault_revealed.is_some());
    let _ = app.update(Msg::VaultRevealExpired(gen));
    assert!(app.vault_revealed.is_none());
}

#[test]
fn closed_vault_row_rejects_a_late_reveal_after_reopening() {
    let mut app = test_app("vault-late-reveal");
    app.win.manage_open = true;
    app.manage_tab = ManageTab::Vault;
    let row = "k1".to_string();
    let _ = app.update(Msg::VaultToggleRow(row.clone()));
    let _ = app.update(Msg::RevealVaultSecret(row.clone()));
    let gen = app.vault_reveal_gen;
    let _ = app.update(Msg::VaultToggleRow(row.clone()));
    let _ = app.update(Msg::VaultToggleRow(row.clone()));
    let _ = app.update(Msg::VaultRevealed(gen, Ok((row, "fixture-private".into()))));
    assert!(app.vault_revealed.is_none(), "重新展开不能恢复上一次请求的明文");
    assert!(app.vault_reveal_until.is_none());
}

#[test]
fn escape_walks_the_full_stack_in_order() {
    use crate::window_form::{PanelLayout, WindowForm, WindowMachine};
    let mut app = test_app("escape");
    app.win = WindowMachine::default();

    // 1. 优惠浮层
    app.show_promo = true;
    let _ = app.update(Msg::KeyEscape);
    assert!(!app.show_promo);

    // 2. 渠道详情
    app.detail_id = Some("codex".into());
    let _ = app.update(Msg::KeyEscape);
    assert!(app.detail_id.is_none());

    // 3. 密钥箱页 -> 设置索引
    app.win.manage_open = true;
    app.manage_tab = ManageTab::Vault;
    let _ = app.update(Msg::KeyEscape);
    assert_eq!(app.manage_tab, ManageTab::Index);

    // 4. 更新卡
    app.show_update_card = true;
    let _ = app.update(Msg::KeyEscape);
    assert!(!app.show_update_card);

    // 5. 设置子页 -> 索引
    app.manage_tab = ManageTab::Channels;
    let _ = app.update(Msg::KeyEscape);
    assert_eq!(app.manage_tab, ManageTab::Index);

    // 6. 关闭设置
    let _ = app.update(Msg::KeyEscape);
    assert!(!app.win.manage_open);

    // 7. 面板 -> 胶囊 -> 面板
    app.win.form = WindowForm::Panel;
    let _ = app.update(Msg::KeyEscape);
    assert_eq!(app.win.form, WindowForm::Pill);
    let _ = app.update(Msg::KeyEscape);
    assert_eq!(app.win.form, WindowForm::Panel);
    let _ = PanelLayout::Single;
}

#[test]
fn ctrl_number_switches_forms_and_compact_respects_gate() {
    use crate::window_form::{WindowForm, WindowMachine};
    let mut app = test_app("ctrl-forms");
    app.win = WindowMachine::default();
    app.cfg.compact_enabled = false;

    let keys = iced::keyboard::Modifiers::CTRL;
    let msg = crate::msg::key_message(&iced::keyboard::Key::Character("2".into()), keys)
        .expect("ctrl+2");
    let _ = app.update(msg);
    assert_eq!(app.win.form, WindowForm::Panel, "紧凑条关闭时 Ctrl+2 无效");

    app.cfg.compact_enabled = true;
    let msg = crate::msg::key_message(&iced::keyboard::Key::Character("2".into()), keys)
        .expect("ctrl+2");
    let _ = app.update(msg);
    assert_eq!(app.win.form, WindowForm::Compact);

    let msg = crate::msg::key_message(&iced::keyboard::Key::Character("3".into()), keys)
        .expect("ctrl+3");
    let _ = app.update(msg);
    assert_eq!(app.win.form, WindowForm::Pill);
}

#[test]
fn dock_snap_and_hover_expand_then_undock() {
    use crate::window_form::DockSide;
    let mut app = test_app("dock");
    let gen;
    let _ = app.update(Msg::DockSnap(DockSide::Left));
    assert_eq!(app.win.docked, Some(DockSide::Left));
    assert!(!app.win.dock_open);

    let _ = app.update(Msg::DockHover(true));
    assert!(app.dock_hover_pending);
    gen = app.dock_hover_gen;
    let _ = app.update(Msg::DockExpand(gen));
    assert!(app.win.dock_open, "悬停 150ms 后展开");

    let _ = app.update(Msg::DockUndock);
    assert!(app.win.docked.is_none());
    assert!(!app.win.dock_open);
    assert!(app.dock_preview.is_none());
}

fn app_cfg() -> tokenscope_core::config::Config {
    tokenscope_core::config::Config::default()
}

#[test]
fn auto_hidden_channel_toggle_restores_without_blacklisting() {
    use tokenscope_core::fetch::ChannelView;
    use tokenscope_runtime::UiSnapshot;
    let mut app = test_app("auto-hidden");
    let ch = ChannelView {
        id: "doubao".into(),
        name: "豆包".into(),
        has_key: false,
        hidden: true,
        auto_hidden: true,
        ..Default::default()
    };
    app.snapshot = Arc::new(UiSnapshot {
        channels: Arc::from(vec![ch].into_boxed_slice()),
        ..Default::default()
    });
    app.cfg.hidden_channels = vec!["doubao".into()];
    let _ = app.update(Msg::ToggleChannelHidden("doubao".into()));
    assert!(!app.cfg.hidden_channels.iter().any(|x| x == "doubao"));
    assert!(app.cfg.user_touched_channels.iter().any(|x| x == "doubao"));
}

#[test]
fn vault_delete_with_referrers_waits_for_confirmation() {
    let mut app = test_app("vault-ref");
    let res = tokenscope_runtime::vault::VaultDeleteResult {
        deleted: false,
        referrers: vec!["codex".into(), "trae".into()],
        gateway_referrers: vec![],
    };
    let _ = app.update(Msg::VaultDeleted("v1".into(), Ok(res)));
    let pending = app.vault_delete_pending.as_ref().expect("等待确认");
    assert_eq!(pending.0, "v1");
    assert_eq!(pending.1.len(), 2);
    assert!(app.toast.current.as_ref().unwrap().is_error);
}

#[test]
fn gateway_wire_strings_map_to_protocols() {
    use tokenscope_core::gateway_proto::OpenAiWire;
    let mut st = crate::gateway_state::GatewayState::default();
    st.wire = "responses".into();
    assert_eq!(st.wire_of(), Some(OpenAiWire::Responses));
    st.wire = "vertex_native".into();
    assert_eq!(st.wire_of(), Some(OpenAiWire::VertexNative));
    st.wire = "unknown".into();
    assert_eq!(st.wire_of(), None);
}

#[test]
fn promo_unread_is_per_url() {
    let mut app = test_app("promo-unread");
    app.promo.items = vec![
        tokenscope_runtime::promo::PromoItem {
            title: "A".into(),
            summary: String::new(),
            url: "https://a".into(),
        },
        tokenscope_runtime::promo::PromoItem {
            title: "B".into(),
            summary: String::new(),
            url: "https://b".into(),
        },
    ];
    assert_eq!(app.promo_new(), 2);
    app.promo.read.insert("https://a".into());
    assert_eq!(app.promo_new(), 1);
    app.promo.read.insert("https://b".into());
    assert_eq!(app.promo_new(), 0);
}

#[test]
fn quota_plan_events_reuses_cache_across_frames_and_invalidates_on_change() {
    let mut app = test_app("plan-cache");
    let t0 = 1_764_720_000;
    let _ = app.quota_plan_events_at(t0);
    let _ = app.quota_plan_events_at(t0 + 15);
    assert_eq!(app.plan_events_cache.borrow().computes, 1, "同快照同分钟重复重绘不得重算");

    // 1. 跨分钟槽失效
    let _ = app.quota_plan_events_at(t0 + 60);
    assert_eq!(app.plan_events_cache.borrow().computes, 2);
    // 2. 新快照代际失效
    let next_snap = std::sync::Arc::clone(&app.snapshot);
    let _ = app.update(Msg::Snapshot(next_snap));
    let _ = app.quota_plan_events_at(t0 + 60);
    assert_eq!(app.plan_events_cache.borrow().computes, 3);
    // 3. 套餐设置变更失效
    app.set_plan_settings(Default::default());
    let _ = app.quota_plan_events_at(t0 + 60);
    assert_eq!(app.plan_events_cache.borrow().computes, 4);
    // 4. Codex 订阅截止日变更失效
    app.codex_subs_rev = app.codex_subs_rev.wrapping_add(1);
    let _ = app.quota_plan_events_at(t0 + 60);
    assert_eq!(app.plan_events_cache.borrow().computes, 5);
    // 5. stale_after_sec 变更失效
    app.cfg.stale_after_sec = app.cfg.stale_after_sec.saturating_add(60);
    let _ = app.quota_plan_events_at(t0 + 60);
    assert_eq!(app.plan_events_cache.borrow().computes, 6);
}
