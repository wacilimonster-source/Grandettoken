use iced::advanced::widget::{operation::Scrollable, Id, Operation};
use iced::widget::{scrollable::AbsoluteOffset, Space};
use iced::{Length, Rectangle, Size, Vector};
use iced_runtime::user_interface::{Cache, UserInterface};

use super::{manage_scroll, manage_scroll_key, ManageTab};
use crate::theme::DARK;

#[derive(Default)]
struct ScrollProbe {
    set_y: Option<f32>,
    observed_y: Option<f32>,
}

impl Operation for ScrollProbe {
    fn container(
        &mut self,
        _id: Option<&Id>,
        _bounds: Rectangle,
        children: &mut dyn FnMut(&mut dyn Operation),
    ) {
        children(self);
    }

    fn scrollable(
        &mut self,
        state: &mut dyn Scrollable,
        _id: Option<&Id>,
        _bounds: Rectangle,
        _content_bounds: Rectangle,
        translation: Vector,
    ) {
        self.observed_y = Some(translation.y);
        if let Some(y) = self.set_y {
            state.scroll_to(AbsoluteOffset { x: 0.0, y });
        }
    }
}

#[test]
fn switching_pages_resets_scroll_immediately_but_same_page_refresh_does_not() {
    let mut renderer = crate::theme::test_renderer();
    let bounds = Size::new(480.0, 640.0);
    let page = |tab, sub| {
        manage_scroll(
            DARK,
            manage_scroll_key(tab, sub),
            Space::with_height(Length::Fixed(1500.0)).into(),
        )
    };
    let mut ui = UserInterface::build(
        page(ManageTab::Channels, 0),
        bounds,
        Cache::default(),
        &mut renderer,
    );
    let mut do_scroll = ScrollProbe {
        set_y: Some(260.0),
        ..ScrollProbe::default()
    };
    ui.operate(&renderer, &mut do_scroll);

    for (tab, sub, expected) in [
        (ManageTab::Channels, 0, 260.0),
        (ManageTab::Display, 0, 0.0),
        (ManageTab::Channels, 0, 0.0),
    ] {
        ui = UserInterface::build(page(tab, sub), bounds, ui.into_cache(), &mut renderer);
        let mut offset = ScrollProbe::default();
        ui.operate(&renderer, &mut offset);
        assert_eq!(offset.observed_y, Some(expected), "{tab:?}/{sub}");
    }

    // 网关 3 个子页切换也须立即归零，不串偏移。
    ui = UserInterface::build(
        page(ManageTab::Gateway, 0),
        bounds,
        ui.into_cache(),
        &mut renderer,
    );
    ui.operate(
        &renderer,
        &mut ScrollProbe {
            set_y: Some(180.0),
            ..ScrollProbe::default()
        },
    );
    ui = UserInterface::build(
        page(ManageTab::Gateway, 1),
        bounds,
        ui.into_cache(),
        &mut renderer,
    );
    let mut offset = ScrollProbe::default();
    ui.operate(&renderer, &mut offset);
    assert_eq!(offset.observed_y, Some(0.0), "网关子页切换须归顶");
}
