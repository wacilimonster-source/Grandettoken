//! 优惠打开时只构建当前页面，保留底层控件状态但不派发输入。

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{self, Tree};
use iced::advanced::{overlay, renderer, Clipboard, Shell, Widget};
use iced::keyboard::{self, key::Named, Key};
use iced::{event, mouse, Element, Event, Length, Rectangle, Renderer, Size, Theme, Vector};

use crate::Msg;

pub(crate) fn retain_panel(open: bool, inner: Element<'_, Msg>) -> Element<'_, Msg> {
    Element::new(PromoLayer { open, inner })
}

struct PromoLayer<'a> {
    open: bool,
    inner: Element<'a, Msg>,
}

impl PromoLayer<'_> {
    fn slot(&self) -> usize {
        usize::from(self.open)
    }
}

impl Widget<Msg, Theme, Renderer> for PromoLayer<'_> {
    fn tag(&self) -> widget::tree::Tag {
        widget::tree::Tag::of::<PromoLayer<'static>>()
    }

    fn children(&self) -> Vec<Tree> {
        let mut slots = vec![Tree::empty(), Tree::empty()];
        slots[self.slot()] = Tree::new(&self.inner);
        slots
    }

    fn diff(&self, tree: &mut Tree) {
        // 只更新可见槽位。关闭优惠后丢掉它的焦点，底层滚动和焦点原样恢复。
        if !self.open {
            tree.children[1] = Tree::empty();
        }
        tree.children[self.slot()].diff(&self.inner);
    }

    fn size(&self) -> Size<Length> {
        self.inner.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.inner.as_widget().size_hint()
    }

    fn layout(
        &self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.inner
            .as_widget()
            .layout(&mut tree.children[self.slot()], renderer, limits)
    }

    fn operate(
        &self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        self.inner.as_widget().operate(
            &mut tree.children[self.slot()],
            layout,
            renderer,
            operation,
        );
    }

    fn on_event(
        &mut self,
        tree: &mut Tree,
        event: Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Msg>,
        viewport: &Rectangle,
    ) -> event::Status {
        // 搜索框聚焦时会消费 Esc；此处先关优惠，避免同一按键又触发全局退栈。
        if self.open
            && matches!(
                &event,
                Event::Keyboard(keyboard::Event::KeyPressed {
                    key: Key::Named(Named::Escape),
                    ..
                })
            )
        {
            shell.publish(Msg::ClosePromoOverlay);
            return event::Status::Captured;
        }
        let slot = self.slot();
        self.inner.as_widget_mut().on_event(
            &mut tree.children[slot],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        )
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.inner.as_widget().mouse_interaction(
            &tree.children[self.slot()],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.inner.as_widget().draw(
            &tree.children[self.slot()],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn overlay<'a>(
        &'a mut self,
        tree: &'a mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        translation: Vector,
    ) -> Option<overlay::Element<'a, Msg, Theme, Renderer>> {
        let slot = self.slot();
        self.inner
            .as_widget_mut()
            .overlay(&mut tree.children[slot], layout, renderer, translation)
    }
}
