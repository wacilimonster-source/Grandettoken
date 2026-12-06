use iced::advanced::widget::{
    operation::{Focusable, Scrollable},
    Id, Operation,
};
use iced::keyboard::{self, key, Key};
use iced::widget::scrollable::AbsoluteOffset;
use iced::{advanced::clipboard, mouse, touch, Event, Point, Rectangle, Size, Vector};
use iced_runtime::user_interface::{Cache, UserInterface};

use super::test_app;
use crate::{ui::manage::ManageTab, Msg};

#[derive(Default)]
struct PageProbe {
    set_y: Option<f32>,
    offset: Option<f32>,
    focus_first: bool,
    focus: Vec<bool>,
}

impl Operation for PageProbe {
    fn container(
        &mut self,
        _: Option<&Id>,
        _: Rectangle,
        children: &mut dyn FnMut(&mut dyn Operation),
    ) {
        children(self);
    }

    fn focusable(&mut self, state: &mut dyn Focusable, _: Option<&Id>) {
        self.focus.push(state.is_focused());
        if self.focus_first && self.focus.len() == 1 {
            state.focus();
        }
    }

    fn scrollable(
        &mut self,
        state: &mut dyn Scrollable,
        _: Option<&Id>,
        _: Rectangle,
        _: Rectangle,
        translation: Vector,
    ) {
        if self.offset.is_none() {
            self.offset = Some(translation.y);
            if let Some(y) = self.set_y {
                state.scroll_to(AbsoluteOffset { x: 0.0, y });
            }
        }
    }
}

fn pressed(key: Key, text: Option<&str>) -> Event {
    Event::Keyboard(keyboard::Event::KeyPressed {
        key: key.clone(),
        modified_key: key,
        physical_key: key::Physical::Unidentified(key::NativeCode::Unidentified),
        location: keyboard::Location::Standard,
        modifiers: keyboard::Modifiers::empty(),
        text: text.map(Into::into),
    })
}

fn typed(s: &str) -> Event {
    pressed(Key::Character(s.into()), Some(s))
}

#[test]
fn promo_navigation_escape_closes_even_when_search_is_focused() {
    let mut app = test_app("promo-search-escape");
    let _ = app.update(Msg::TogglePromoOverlay);
    let mut renderer = crate::theme::test_renderer();
    let mut ui = UserInterface::build(
        app.view(),
        Size::new(480.0, 360.0),
        Cache::default(),
        &mut renderer,
    );
    ui.operate(
        &renderer,
        &mut PageProbe {
            focus_first: true,
            ..PageProbe::default()
        },
    );

    let escape = Key::Named(key::Named::Escape);
    let mut messages = Vec::new();
    let (_, statuses) = ui.update(
        &[pressed(escape.clone(), None)],
        mouse::Cursor::Unavailable,
        &mut renderer,
        &mut clipboard::Null,
        &mut messages,
    );
    if statuses == [iced::event::Status::Ignored] {
        messages.extend(crate::msg::key_message(
            &escape,
            keyboard::Modifiers::empty(),
        ));
    }
    assert!(
        matches!(&messages[..], [Msg::ClosePromoOverlay | Msg::KeyEscape]),
        "一次 Esc 应退出优惠，而不是只让搜索框失焦"
    );
}

#[test]
fn promo_navigation_keeps_settings_scroll_and_focus_without_leaking_input() {
    let mut app = test_app("promo-navigation");
    app.win.manage_open = true;
    app.manage_tab = ManageTab::Channels;
    app.channel_form.custom_box_open = true;
    app.channel_form.custom_name = "隔离草稿".into();

    let bounds = Size::new(480.0, 360.0);
    let mut renderer = crate::theme::test_renderer();
    let mut ui = UserInterface::build(app.view(), bounds, Cache::default(), &mut renderer);
    ui.operate(
        &renderer,
        &mut PageProbe {
            set_y: Some(120.0),
            focus_first: true,
            ..PageProbe::default()
        },
    );
    let mut before = PageProbe::default();
    ui.operate(&renderer, &mut before);
    assert_eq!(before.offset, Some(120.0), "夹具需要可滚动的真实设置页");
    assert_eq!(before.focus.first(), Some(&true));
    let mut cache = ui.into_cache();

    for close in [Msg::ClosePromoOverlay, Msg::KeyEscape] {
        let _ = app.update(Msg::TogglePromoOverlay);
        let mut ui = UserInterface::build(app.view(), bounds, cache, &mut renderer);
        let pos = Point::new(200.0, 230.0);
        let end = Point::new(200.0, 185.0);
        let id = touch::Finger(0);
        let mut messages = Vec::new();
        let _ = ui.update(
            &[
                typed("x"),
                Event::Mouse(mouse::Event::WheelScrolled {
                    delta: mouse::ScrollDelta::Pixels { x: 0.0, y: -30.0 },
                }),
                Event::Touch(touch::Event::FingerPressed { id, position: pos }),
                Event::Touch(touch::Event::FingerMoved { id, position: end }),
                Event::Touch(touch::Event::FingerLifted { id, position: end }),
            ],
            mouse::Cursor::Available(pos),
            &mut renderer,
            &mut clipboard::Null,
            &mut messages,
        );
        assert!(messages.is_empty(), "输入不能落到被盖住的表单");

        let mut front = PageProbe {
            set_y: Some(20.0),
            focus_first: true,
            ..PageProbe::default()
        };
        ui.operate(&renderer, &mut front);
        assert_eq!(
            front.focus,
            [false],
            "操作只能看到优惠搜索，重新打开不继承旧焦点"
        );
        let _ = ui.update(
            &[typed("p")],
            mouse::Cursor::Unavailable,
            &mut renderer,
            &mut clipboard::Null,
            &mut messages,
        );
        assert!(matches!(&messages[..], [Msg::PromoQuery(q)] if q == "p"));
        cache = ui.into_cache();

        let _ = app.update(close);
        assert!(!app.show_promo);
        assert_eq!(app.manage_tab, ManageTab::Channels);
        assert_eq!(app.channel_form.custom_name, "隔离草稿");
        let mut ui = UserInterface::build(app.view(), bounds, cache, &mut renderer);
        let mut after = PageProbe::default();
        ui.operate(&renderer, &mut after);
        assert_eq!(after.offset, before.offset, "退出优惠应回到原滚动位置");
        assert_eq!(after.focus, before.focus, "退出优惠应恢复原来的表单焦点");
        cache = ui.into_cache();
    }
}

#[test]
fn promo_navigation_returns_to_detail_and_only_closes_one_layer() {
    let mut app = test_app("promo-detail");
    app.detail_id = Some("deepseek".into());
    app.show_update_card = true;
    let _ = app.update(Msg::TogglePromoOverlay);
    assert_eq!(app.detail_id.as_deref(), Some("deepseek"));
    let _ = app.update(Msg::KeyEscape);
    assert!(!app.show_promo);
    assert_eq!(app.detail_id.as_deref(), Some("deepseek"));
    assert!(app.show_update_card);
    // 更新卡在视觉层级上高于详情，第二次 Esc 应先关闭更新卡，第三次才关详情。
    let _ = app.update(Msg::KeyEscape);
    assert!(!app.show_update_card);
    assert_eq!(app.detail_id.as_deref(), Some("deepseek"));
    let _ = app.update(Msg::KeyEscape);
    assert!(app.detail_id.is_none());
}

#[test]
fn promo_navigation_cancels_hidden_hotkey_recording() {
    let mut app = test_app("promo-hotkey");
    let _ = app.update(Msg::HotkeyRecordToggle);
    let _ = app.update(Msg::TogglePromoOverlay);
    assert!(!app.run.hotkey_recording);
    let task = app.update(Msg::HotkeyRecorded("Ctrl+Alt+X".into()));
    assert!(
        iced_runtime::task::into_stream(task).is_none(),
        "迟到录制回执不能改热键"
    );
}

#[test]
fn footer_active_and_navigation_transitions_match_1a_2a_3a() {
    use crate::ui::home::footer::FooterActive;
    use crate::window_form::PanelLayout;

    let mut app = test_app("footer-nav-matrix");
    assert_eq!(app.footer_active(), FooterActive::Home);

    // 1. 打开设置索引/普通子页/代理/网关/优惠，底栏始终单选唯一高亮。
    let _ = app.update(Msg::ToggleManage);
    assert_eq!(app.footer_active(), FooterActive::Settings);
    let _ = app.update(Msg::SelectManageTab(ManageTab::Channels));
    assert_eq!(app.footer_active(), FooterActive::Settings);

    // 从设置子页打开优惠后，再点底栏「设置」应关优惠并回到原设置子页，而不是把底层设置关掉。
    let _ = app.update(Msg::TogglePromoOverlay);
    assert_eq!(app.footer_active(), FooterActive::Promo);
    let _ = app.update(Msg::ToggleManage);
    assert!(!app.show_promo);
    assert!(app.win.manage_open);
    assert_eq!(app.manage_tab, ManageTab::Channels);
    assert_eq!(app.footer_active(), FooterActive::Settings);

    // 2. 在设置页点底栏布局按钮：关设置、切布局并回首页；在「外观与布局」页内改布局不关设置。
    let _ = app.update(Msg::SelectManageTab(ManageTab::Display));
    let _ = app.update(Msg::SetLayout(PanelLayout::Double));
    assert!(app.win.manage_open, "外观设置页内改布局不应关闭设置页");
    assert_eq!(app.win.layout, PanelLayout::Double);
    assert_eq!(app.footer_active(), FooterActive::Settings);

    let _ = app.update(Msg::PickHomeLayout(PanelLayout::Thumbnail));
    assert!(!app.win.manage_open, "底栏点布局按钮应退出设置回首页");
    assert_eq!(app.win.layout, PanelLayout::Thumbnail);
    assert_eq!(app.footer_active(), FooterActive::Home);

    // 从优惠页点底栏布局按钮同样关闭优惠回首页。
    let _ = app.update(Msg::TogglePromoOverlay);
    assert_eq!(app.footer_active(), FooterActive::Promo);
    let _ = app.update(Msg::PickHomeLayout(PanelLayout::Single));
    assert!(!app.show_promo);
    assert_eq!(app.win.layout, PanelLayout::Single);
    assert_eq!(app.footer_active(), FooterActive::Home);

    // 3. 底栏「代理」「网关」：单独高亮，再点一次关闭回首页，切页同时清掉残留更新卡。
    app.show_update_card = true;
    let _ = app.update(Msg::ToggleManageTab(ManageTab::Commander));
    assert!(!app.show_update_card);
    assert_eq!(app.footer_active(), FooterActive::Commander);
    let _ = app.update(Msg::ToggleManageTab(ManageTab::Gateway));
    assert_eq!(app.footer_active(), FooterActive::Gateway);
    let _ = app.update(Msg::ToggleManageTab(ManageTab::Gateway));
    assert!(!app.win.manage_open);
    assert_eq!(app.footer_active(), FooterActive::Home);

    // 4. Esc 退栈保持 3A：网关子页 → 设置索引 → 首页。
    let _ = app.update(Msg::ToggleManageTab(ManageTab::Gateway));
    let _ = app.update(Msg::KeyEscape);
    assert!(app.win.manage_open && app.manage_tab == ManageTab::Index);
    assert_eq!(app.footer_active(), FooterActive::Settings);
    let _ = app.update(Msg::KeyEscape);
    assert!(!app.win.manage_open);
    assert_eq!(app.footer_active(), FooterActive::Home);
}
