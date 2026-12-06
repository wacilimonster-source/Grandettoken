//! Wave 1 MVU 状态机回归测试：临期自动退出、更新浮层、优惠缓存、贴边延迟收回、快捷键与焦点。

use super::*;
use crate::handlers::FocusTarget;
use crate::overlay_state::UpdatePhase;
use crate::window_form::{DockSide, PanelLayout, WindowForm, WindowMachine};
use tokenscope_core::fetch::ChannelView;
use tokenscope_core::providers::Kind;
use tokenscope_runtime::promo::PromoItem;
use tokenscope_runtime::updater::UpdateState;
use tokenscope_runtime::UiSnapshot;

fn sample_update(ver: &str) -> UpdateState {
    UpdateState {
        current: "0.4.0".into(),
        available: true,
        version: ver.into(),
        notes: "修复若干问题".into(),
        date: Some("2026-12-04".into()),
        checked_now: true,
        error: None,
        download_url: Some("https://example.invalid/setup.exe".into()),
        signature: Some("sig".into()),
    }
}

#[test]
fn snapshot_auto_exits_expiry_filter_when_nothing_confirmed() {
    let mut app = test_app("expiry-auto-exit");
    app.expiry_only = true;
    let ch = ChannelView {
        id: "deepseek".into(),
        name: "DeepSeek".into(),
        kind: Kind::Amount,
        has_key: true,
        valid: true,
        remaining: Some(50.0),
        ..Default::default()
    };
    let snap = Arc::new(UiSnapshot {
        channels: Arc::from(vec![ch].into_boxed_slice()),
        ..Default::default()
    });
    let _ = app.update(Msg::Snapshot(snap));
    assert!(!app.expiry_only, "无任何已确认临期项时应自动退出临期筛选");
}

#[test]
fn refresh_now_guards_reentrancy_and_refresh_done_toasts_status() {
    let mut app = test_app("refresh-guard");
    app.refreshing = true;
    let _ = app.update(Msg::RefreshNow);
    assert!(app.refreshing);

    let ok_ch = ChannelView {
        id: "deepseek".into(),
        name: "DeepSeek".into(),
        has_key: true,
        valid: true,
        ..Default::default()
    };
    let bad_ch = ChannelView {
        id: "trae".into(),
        name: "Trae".into(),
        has_key: true,
        valid: false,
        ..Default::default()
    };
    let hidden_bad = ChannelView {
        id: "qoder".into(),
        name: "Qoder".into(),
        has_key: true,
        hidden: true,
        valid: false,
        ..Default::default()
    };
    app.snapshot = Arc::new(UiSnapshot {
        channels: Arc::from(vec![ok_ch.clone(), bad_ch, hidden_bad].into_boxed_slice()),
        ..Default::default()
    });
    let _ = app.update(Msg::RefreshDone);
    assert!(!app.refreshing);
    let toast = app.toast.current.as_ref().expect("应弹异常 Toast");
    assert!(toast.is_error);
    assert_eq!(toast.message, "1 个渠道暂时无法更新");

    app.snapshot = Arc::new(UiSnapshot {
        channels: Arc::from(vec![ok_ch].into_boxed_slice()),
        ..Default::default()
    });
    let _ = app.update(Msg::RefreshDone);
    let toast = app.toast.current.as_ref().expect("应弹成功 Toast");
    assert!(!toast.is_error);
    assert_eq!(toast.message, "已更新 · 刚刚");
}

#[test]
fn update_checked_preserves_available_on_error_and_throttle() {
    let mut app = test_app("upd-preserve");
    let _ = app.update(Msg::UpdateChecked(sample_update("0.4.1")));
    assert_eq!(app.update_phase, UpdatePhase::Ready);
    assert!(app.cfg.last_check_at.is_some());
    assert_eq!(app.update.as_ref().map(|u| u.version.as_str()), Some("0.4.1"));

    // 网络失败不能抹掉已发现的新版本。
    let err_st = UpdateState {
        checked_now: true,
        error: Some("network timeout".into()),
        ..UpdateState::idle("0.4.0")
    };
    let _ = app.update(Msg::UpdateChecked(err_st));
    assert!(app.update.as_ref().is_some_and(|u| u.available && u.version == "0.4.1"));
    assert_eq!(app.update_phase, UpdatePhase::Ready);

    // 24h 节流返回 idle（checked_now = false）也不能抹掉新版本。
    let _ = app.update(Msg::UpdateChecked(UpdateState::idle("0.4.0")));
    assert!(app.update.as_ref().is_some_and(|u| u.available && u.version == "0.4.1"));
    assert_eq!(app.update_phase, UpdatePhase::Ready);
}

#[test]
fn update_skip_blocks_while_busy_and_only_clears_after_persist() {
    let mut app = test_app("upd-skip");
    app.update = Some(sample_update("0.4.2"));
    app.show_update_card = true;
    app.update_phase = UpdatePhase::Downloading;

    // 下载中跳过必须被拦截。
    let _ = app.update(Msg::SkipUpdateVersion);
    assert!(app.show_update_card);
    assert!(app.update.is_some());

    // 落盘失败保留更新卡并弹错误 Toast。
    app.update_phase = UpdatePhase::Ready;
    let _ = app.update(Msg::SkipUpdateVersionDone(Err("disk full".into())));
    assert!(app.show_update_card);
    assert!(app.update.is_some());
    assert!(app.toast.current.as_ref().is_some_and(|t| t.is_error));

    // 落盘成功才清状态并关弹层。
    let _ = app.update(Msg::SkipUpdateVersionDone(Ok("0.4.2".into())));
    assert!(!app.show_update_card);
    assert!(app.update.is_none());
    assert_eq!(app.update_phase, UpdatePhase::Idle);
}

#[test]
fn promo_background_fetch_keeps_unread_and_failure_retains_snapshot() {
    let mut app = test_app("promo-bg");
    let items = vec![
        PromoItem {
            title: "Deal A".into(),
            summary: "desc a".into(),
            url: "https://www.aipromonow.com/promos/a".into(),
        },
        PromoItem {
            title: "Deal B".into(),
            summary: "desc b".into(),
            url: "https://www.aipromonow.com/promos/b".into(),
        },
    ];
    app.promo_refreshing = true;
    let _ = app.update(Msg::PromoItemsLoaded(Ok(items)));
    assert!(!app.promo_refreshing);
    assert!(!app.promo_failed);
    assert_eq!(app.promo_new(), 2, "后台静默刷新不得自动标已读");

    // 拉取失败保留旧快照并标 promo_failed。
    app.promo_refreshing = true;
    let _ = app.update(Msg::PromoItemsLoaded(Err("HTTP 500".into())));
    assert!(!app.promo_refreshing);
    assert!(app.promo_failed);
    assert_eq!(app.promo_items.len(), 2, "失败时须保留上次快照");

    // 重试不沿用上一轮的失败徽标，也不清空缓存或自动标已读。
    let _ = app.update(Msg::FetchPromo);
    assert!(app.promo_refreshing);
    assert!(!app.promo_failed);
    assert_eq!(app.promo_new(), 2);

    // 搜索、分页与展开状态正常切换。
    let _ = app.update(Msg::PromoLoadMore);
    assert_eq!(app.promo_shown, 48);
    let _ = app.update(Msg::PromoQuery("Deal A".into()));
    assert_eq!(app.promo_query, "Deal A");
    assert_eq!(app.promo_shown, 24);
    let _ = app.update(Msg::PromoToggleExpand("https://www.aipromonow.com/promos/a".into()));
    assert!(app.promo_expanded.contains("https://www.aipromonow.com/promos/a"));
    let _ = app.update(Msg::PromoToggleExpand("https://www.aipromonow.com/promos/a".into()));
    assert!(!app.promo_expanded.contains("https://www.aipromonow.com/promos/a"));
}

#[test]
fn dock_hover_exit_schedules_deferred_collapse_and_respects_overlays() {
    let mut app = test_app("dock-defer");
    app.win.docked = Some(DockSide::Right);
    app.win.dock_open = true;
    app.dock_ignore_exit_until = std::time::Instant::now() - std::time::Duration::from_secs(1);

    // 浮层打开时移出不得触发收回。
    app.detail_id = Some("codex".into());
    let _ = app.update(Msg::DockHover(false));
    assert!(!app.dock_collapse_pending);
    app.detail_id = None;

    // 正常移出进入 1000ms 延迟收回，重新移入立刻取消。
    let _ = app.update(Msg::DockHover(false));
    assert!(app.dock_collapse_pending);
    let stale_gen = app.dock_collapse_gen;
    let _ = app.update(Msg::DockHover(true));
    assert!(!app.dock_collapse_pending);
    let _ = app.update(Msg::DockCollapseDeferred(stale_gen));
    assert!(app.win.dock_open, "已取消的旧 gen 不得收回");

    // 新移出计时到期后收回。
    let _ = app.update(Msg::DockHover(false));
    let cur_gen = app.dock_collapse_gen;
    let _ = app.update(Msg::DockCollapseDeferred(cur_gen));
    assert!(!app.win.dock_open);
}

#[test]
fn pill_peek_ignored_when_docked_and_widens_window_when_open() {
    let mut app = test_app("pill-peek");
    app.win.form = WindowForm::Pill;
    app.cfg.peek_on_click = true;
    app.win.docked = Some(DockSide::Left);
    let _ = app.update(Msg::TogglePillPeek);
    assert!(!app.win.peek_open, "吸附态下应忽略胶囊速览切换");

    app.win.docked = None;
    let _ = app.update(Msg::TogglePillPeek);
    assert!(app.win.peek_open);
    let sz = app.form_logical_size();
    assert!(sz.width >= 220.0, "速览展开时胶囊宽度应放宽至 >= 220，实际 {}", sz.width);
}

#[test]
fn escape_model_sheet_form_cycle_and_shortcuts_focus_guards() {
    let mut app = test_app("esc-focus");
    app.win = WindowMachine::default();
    app.win.manage_open = true;
    app.manage_tab = ManageTab::Models;
    app.models.detail_id = Some("gpt-5".into());

    // 管理页内 Ctrl+1/2/3 被屏蔽。
    let _ = app.update(Msg::ShortcutForm(WindowForm::Pill));
    assert_eq!(app.win.form, WindowForm::Panel);

    // 模型弹层先关弹层，不关模型页本身。
    let _ = app.update(Msg::KeyEscape);
    assert!(app.models.detail_id.is_none());
    assert_eq!(app.manage_tab, ManageTab::Models);

    // 退出管理页后验证 Compact -> Panel 与 Pill -> Compact/Panel。
    app.win.manage_open = false;
    app.cfg.compact_enabled = true;
    app.win.form = WindowForm::Compact;
    let _ = app.update(Msg::KeyEscape);
    assert_eq!(app.win.form, WindowForm::Panel);

    app.win.form = WindowForm::Pill;
    let _ = app.update(Msg::KeyEscape);
    assert_eq!(app.win.form, WindowForm::Compact);

    // 浮层打开时 KeyFocus 不穿透。
    app.win.form = WindowForm::Panel;
    app.show_promo = true;
    app.focus_index = None;
    let _ = app.update(Msg::KeyFocus(1));
    assert_eq!(app.focus_index, None);
    app.show_promo = false;

    // 单列折叠组头纳入键盘焦点，Space 可切换展开。
    let ch1 = ChannelView { id: "a".into(), name: "A".into(), has_key: true, valid: true, ..Default::default() };
    let ch2 = ChannelView { id: "b".into(), name: "B".into(), has_key: true, valid: true, ..Default::default() };
    app.snapshot = Arc::new(UiSnapshot {
        channels: Arc::from(vec![ch1, ch2].into_boxed_slice()),
        ..Default::default()
    });
    app.win.layout = PanelLayout::Single;
    app.folded = vec!["b".into()];
    assert_eq!(
        app.visible_focus_targets(),
        vec![FocusTarget::Channel("a".into()), FocusTarget::FoldGroup]
    );
    app.focus_index = Some(1);
    let space = crate::msg::key_message(
        &iced::keyboard::Key::Named(iced::keyboard::key::Named::Space),
        iced::keyboard::Modifiers::empty(),
    )
    .expect("Space -> KeyActivate");
    let _ = app.update(space);
    assert!(app.fold_open, "聚焦折叠组头按 Space 应展开折叠组");
    assert_eq!(
        app.visible_focus_targets(),
        vec![
            FocusTarget::Channel("a".into()),
            FocusTarget::FoldGroup,
            FocusTarget::Channel("b".into()),
        ]
    );
}

#[test]
fn startup_hotkey_failure_records_startup_note_and_toast() {
    let mut app = test_app("hotkey-fail");
    let _ = app.update(Msg::StartupHotkeyResult(Err(crate::hotkey::BindingError {
        active: Some(String::new()),
        message: "已被其它应用占用".into(),
    })));
    assert!(app.startup_note.as_deref().is_some_and(|s| s.contains("已被其它应用占用")));
    assert!(app.toast.current.as_ref().is_some_and(|t| t.is_error));
}
