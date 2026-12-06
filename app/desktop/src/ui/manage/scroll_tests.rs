use iced::advanced::widget::{operation::Scrollable, Id, Operation};
use iced::widget::{scrollable::AbsoluteOffset, Space};
use iced::{Length, Rectangle, Size, Vector};
use iced_runtime::user_interface::{Cache, UserInterface};

use super::{manage_scroll, ManageTab};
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
    let page = |tab| manage_scroll(DARK, tab, Space::with_height(Length::Fixed(1500.0)).into());
    let mut ui = UserInterface::build(page(ManageTab::Channels), bounds, Cache::default(), &mut renderer);
    let mut do_scroll = ScrollProbe { set_y: Some(260.0), ..ScrollProbe::default() };
    ui.operate(&renderer, &mut do_scroll);

    for (tab, expected) in [(ManageTab::Channels, 260.0), (ManageTab::Display, 0.0), (ManageTab::Channels, 0.0)] {
        ui = UserInterface::build(page(tab), bounds, ui.into_cache(), &mut renderer);
        let mut offset = ScrollProbe::default();
        ui.operate(&renderer, &mut offset);
        assert_eq!(offset.observed_y, Some(expected), "{tab:?}");
    }
}
