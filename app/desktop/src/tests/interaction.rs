//! 界面交互回归：深色兼容、后台竞态与浮层导航。

mod promo_navigation;

use tokenscope_core::inject::ClientState;
use tokenscope_runtime::sync_svc::SyncBrief;

use super::test_app;
use crate::inject_context::InjectContext;
use crate::Msg;

#[test]
fn legacy_light_preference_cannot_change_native_theme() {
    let mut app = test_app("dark-only");
    app.cfg.theme = "light".into();
    assert_eq!(crate::theme::iced_theme(&app), iced::Theme::Dark);
    assert_eq!(app.cfg.theme, "light", "不改写原版能读到的主题偏好");
}

#[test]
fn late_client_scan_does_not_replace_newer_data_or_clear_loading() {
    let mut app = test_app("inject-context");
    let response = |client: &str| Box::new(InjectContext {
        states: vec![ClientState { client: client.into(), ..Default::default() }],
        ..Default::default()
    });
    let _first = app.update(Msg::GatewayInjectStates);
    let old_gen = app.inject_gen;
    let _second = app.update(Msg::GatewayInjectStates);
    let new_gen = app.inject_gen;

    let _ = app.update(Msg::InjectContextLoaded(old_gen, Ok(response("old"))));
    assert!(app.inject_loading);
    assert!(app.inject_states.is_empty());
    let _ = app.update(Msg::InjectContextLoaded(new_gen, Ok(response("fresh"))));
    assert!(!app.inject_loading);
    assert_eq!(app.inject_states[0].client, "fresh");

    let _retry = app.update(Msg::GatewayInjectStates);
    let _ = app.update(Msg::InjectContextLoaded(app.inject_gen, Err("读取失败".into())));
    assert!(!app.inject_loading);
    assert_eq!(app.inject_states[0].client, "fresh");
    assert!(app.toast.current.as_ref().is_some_and(|toast| toast.is_error));
}

#[test]
fn late_sync_summary_cannot_restore_expired_authorization_status() {
    let mut app = test_app("sync-brief");
    let _first = app.update(Msg::SyncRefresh);
    let old_gen = app.sync.brief_gen;
    let _second = app.update(Msg::SyncRefresh);
    let new_gen = app.sync.brief_gen;
    assert_ne!(old_gen, new_gen);
    let latest = SyncBrief { configured: true, has_github: true, ..Default::default() };
    let outdated = SyncBrief { needs_reauth: true, ..Default::default() };
    let _ = app.update(Msg::SyncRefreshed(new_gen, Ok(latest)));
    let _ = app.update(Msg::SyncRefreshed(old_gen, Ok(outdated)));
    assert!(!app.sync_brief.needs_reauth);
    assert!(app.sync_brief.has_github);

    let _ = app.update(Msg::SyncRefresh);
    let _ = app.update(Msg::SyncRefreshed(app.sync.brief_gen, Err("读取失败".into())));
    assert!(app.sync_brief.has_github);
    assert_eq!(app.sync_brief.load_error.as_deref(), Some("读取失败"));
}

#[test]
fn business_window_events_exclude_layout_and_redraw() {
    use iced::window::Event;

    let window_message = crate::msg::window_message;
    assert!(window_message(Event::RedrawRequested(std::time::Instant::now())).is_none());
    // 尺寸事件同时覆盖跨屏与系统改缩放：位图图标要按新的物理像素重采样，不能沿用旧值。
    assert!(matches!(
        window_message(Event::Resized(iced::Size::new(400.0, 800.0))),
        Some(Msg::RefreshScaleFactor)
    ));
    assert!(matches!(window_message(Event::Unfocused), Some(Msg::WindowEvent(Event::Unfocused))));
    assert!(matches!(window_message(Event::CloseRequested), Some(Msg::WindowEvent(Event::CloseRequested))));
}

#[test]
fn settings_shortcut_opens_a_visible_panel_from_small_forms() {
    use iced::keyboard::{key::Named, Key, Modifiers};

    use crate::{ui::manage::ManageTab, window_form::WindowForm};

    let cases = [
        (WindowForm::Compact, Key::Named(Named::F2), Modifiers::empty()),
        (WindowForm::Pill, Key::Character(",".into()), Modifiers::CTRL),
    ];
    for (form, key, mods) in cases {
        let mut app = test_app(form.as_str());
        app.cfg.compact_enabled = true;
        app.cfg.form = form.as_str().into();
        app.win.form = form;
        app.win.peek_open = form == WindowForm::Pill;
        app.manage_focus = Some(3);

        let _ = app.update(crate::msg::key_message(&key, mods).expect("设置快捷键"));
        assert_eq!(app.win.active_surface(), "manage", "从 {form:?} 必须打开可见设置");
        assert_eq!(app.manage_tab, ManageTab::Index);
        assert_eq!(app.manage_focus, None);
        assert!(!app.win.peek_open);
        assert_eq!(app.cfg.form, form.as_str(), "不把临时展开写成默认形态");

        let _ = app.update(Msg::KeyEscape);
        assert!(!app.win.manage_open);
        let _ = app.update(Msg::ShortcutForm(WindowForm::Pill));
        assert_eq!(app.win.active_surface(), "pill");
    }
}

#[test]
fn settings_shortcut_expands_a_collapsed_dock() {
    use crate::window_form::DockSide;

    let mut app = test_app("settings-dock");
    app.win.docked = Some(DockSide::Right);
    app.dock_hover_pending = true;

    let _ = app.update(Msg::ToggleManage);
    assert_eq!(app.win.active_surface(), "manage", "不能把设置开在吸附竖条后面");
    assert_eq!(app.win.docked, Some(DockSide::Right));
    assert!(!app.dock_hover_pending);
}

#[test]
fn channel_plaintext_does_not_return_after_reopening_the_settings_page() {
    use crate::ui::manage::ManageTab;

    let mut app = test_app("channel-reopen");
    let id = "deepseek".to_string();
    app.win.manage_open = true;
    app.manage_tab = ManageTab::Channels;
    let _ = app.update(Msg::ToggleChannelCard(id.clone()));
    let _read = app.update(Msg::RevealChannelKey(id.clone()));
    let old = app.channel_form.reveal_gen;
    let _ = app.update(Msg::SelectManageTab(ManageTab::Index));
    let _ = app.update(Msg::SelectManageTab(ManageTab::Channels));

    let _ = app.update(Msg::ChannelKeyRevealed(old, Ok((id.clone(), "fixture-only".into()))));
    assert!(app.channel_form.revealed.is_none(), "迟到结果不能重新显示明文");
    assert!(app.channel_form.reveal_until.is_none());

    let _read = app.update(Msg::RevealChannelKey(id.clone()));
    let current = app.channel_form.reveal_gen;
    let _ = app.update(Msg::ChannelKeyRevealed(old, Err("old read failed".into())));
    assert!(app.toast.current.is_none());
    let _ = app.update(Msg::ChannelKeyRevealed(current, Ok((id, "fresh-fixture".into()))));
    let _ = app.update(Msg::HideChannelKey(old));
    assert!(app.channel_form.revealed.is_some(), "主动读到的新结果不受旧计时器影响");
    assert!(app.channel_form.reveal_until.is_some());
    let _ = app.update(Msg::HideChannelKey(current));
    assert!(app.channel_form.revealed.is_none());
}

#[test]
fn channel_plaintext_does_not_return_after_reopening_a_card() {
    use crate::ui::manage::ManageTab;

    let mut app = test_app("channel-card-reopen");
    let id = "deepseek".to_string();
    app.win.manage_open = true;
    app.manage_tab = ManageTab::Channels;
    let _ = app.update(Msg::ToggleChannelCard(id.clone()));
    let _read = app.update(Msg::RevealChannelKey(id.clone()));
    let old = app.channel_form.reveal_gen;
    let _ = app.update(Msg::ToggleChannelCard(id.clone()));
    let _ = app.update(Msg::ToggleChannelCard(id.clone()));

    let _ = app.update(Msg::ChannelKeyRevealed(old, Ok((id, "fixture-only".into()))));
    assert!(app.channel_form.revealed.is_none(), "收起卡片应取消未完成的明文显示");
}
