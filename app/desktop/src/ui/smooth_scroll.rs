//! 平滑滚轮容器与统一细浮层滚动条。
//!
//! Windows 轮一格送来 `Lines { y: ±1 }`。首步立即走一半，余量按实际重绘间隔衰减；
//! 不发 MVU 消息或重建 `view()`，停下后不再请求重绘。`Pixels` 与滑块拖拽原样直通。

use std::time::Instant;

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{self, Tree};
use iced::advanced::{overlay, renderer, Clipboard, Shell, Widget};
use iced::widget::{scrollable, Scrollable};
use iced::{event, mouse, window, Element, Event, Length, Point, Rectangle, Size};

use crate::theme::Tokens;
use crate::ui::widgets::scroll_style;

const PIXELS_PER_LINE: f32 = 60.0;
const MAX_PENDING_PX: f32 = 900.0;
const DECAY_RATE: f32 = 14.0;
const MAX_FRAME_GAP: f32 = 0.05;
const STOP_EPSILON: f32 = 0.8;

fn thin_vertical() -> scrollable::Direction {
    scrollable::Direction::Vertical(
        scrollable::Scrollbar::new()
            .width(4.0)
            .scroller_width(4.0)
            .margin(2.0),
    )
}

fn vertical<'a, M: 'a>(t: Tokens, content: impl Into<Element<'a, M>>) -> Scrollable<'a, M> {
    Scrollable::new(content)
        .direction(thin_vertical())
        .style(scroll_style(t))
        .width(Length::Fill)
}

/// 全高平滑垂直滚动区（列表、详情、设置页共用）。
pub fn vscroll<'a, M: 'a>(t: Tokens, content: impl Into<Element<'a, M>>) -> Element<'a, M> {
    wrap(vertical(t, content).height(Length::Fill), None)
}

pub fn vscroll_page<'a, M: 'a>(
    t: Tokens,
    page: u16,
    content: impl Into<Element<'a, M>>,
) -> Element<'a, M> {
    wrap(vertical(t, content).height(Length::Fill), Some(page))
}

/// 带固定 `Id` 的全高平滑垂直滚动区（支持 `scrollable::scroll_to`）。
pub fn vscroll_id<'a, M: 'a>(
    t: Tokens,
    id: scrollable::Id,
    content: impl Into<Element<'a, M>>,
) -> Element<'a, M> {
    wrap(vertical(t, content).id(id).height(Length::Fill), None)
}

/// 同时带页键复位与固定 `Id` 的全高平滑垂直滚动区（供设置页跨页复位 + 深链定位使用）。
pub fn vscroll_page_id<'a, M: 'a>(
    t: Tokens,
    id: scrollable::Id,
    page: u16,
    content: impl Into<Element<'a, M>>,
) -> Element<'a, M> {
    wrap(vertical(t, content).id(id).height(Length::Fill), Some(page))
}

/// 自适应高度的平滑垂直滚动区（限高弹窗说明用）。
pub fn vscroll_shrink<'a, M: 'a>(t: Tokens, content: impl Into<Element<'a, M>>) -> Element<'a, M> {
    wrap(vertical(t, content), None)
}

fn wrap<'a, M: 'a>(inner: Scrollable<'a, M>, page: Option<u16>) -> Element<'a, M> {
    Element::new(SmoothScroll {
        inner: inner.into(),
        page,
    })
}

fn accumulate_lines(pending: f32, lines_y: f32) -> f32 {
    let add = lines_y * PIXELS_PER_LINE;
    let base = if pending * add < 0.0 { 0.0 } else { pending };
    (base + add).clamp(-MAX_PENDING_PX, MAX_PENDING_PX)
}

fn advance_step(pending: &mut f32, dt_secs: f32) -> f32 {
    if dt_secs <= 0.0 {
        return 0.0;
    }

    let raw = *pending * -(-dt_secs * DECAY_RATE).exp_m1();
    let remaining = *pending - raw;
    if dt_secs >= MAX_FRAME_GAP || remaining.abs() <= STOP_EPSILON {
        // 掉帧时赶上输入；不要再花几帧补已经落后的这段滚动。
        return std::mem::take(pending);
    }

    // 步长向零取整到整像素（小数余量留在 pending 里，由后续帧累计），避免 1px 细边框与中文发虚/残影。
    let mut step = raw.trunc();
    if step == 0.0 {
        if dt_secs < 0.012 {
            return 0.0;
        }
        step = pending.signum();
    }
    let snapped = if step.abs() >= pending.abs() {
        std::mem::take(pending)
    } else {
        *pending -= step;
        step
    };
    snapped
}

#[derive(Debug, Default)]
struct SmoothState {
    page: Option<u16>,
    pending_y: f32,
    last_frame: Option<Instant>,
    last_cursor: Option<Point>,
}

struct SmoothScroll<'a, Message> {
    inner: Element<'a, Message>,
    page: Option<u16>,
}

impl<'a, Message> Widget<Message, iced::Theme, iced::Renderer> for SmoothScroll<'a, Message> {
    fn tag(&self) -> widget::tree::Tag {
        widget::tree::Tag::of::<SmoothState>()
    }

    fn state(&self) -> widget::tree::State {
        widget::tree::State::new(SmoothState {
            page: self.page,
            ..SmoothState::default()
        })
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.inner)]
    }

    fn diff(&self, tree: &mut Tree) {
        if tree.state.downcast_ref::<SmoothState>().page != self.page {
            // 换页时连同滚轮惯性和输入焦点一起重置；同页刷新保留滚动位置。
            tree.state = self.state();
            tree.children = self.children();
        } else {
            tree.diff_children(std::slice::from_ref(&self.inner));
        }
    }

    fn size(&self) -> Size<Length> {
        self.inner.as_widget().size()
    }

    fn layout(
        &self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.inner
            .as_widget()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        self.inner
            .as_widget()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn on_event(
        &mut self,
        tree: &mut Tree,
        event: Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) -> event::Status {
        let state = tree.state.downcast_mut::<SmoothState>();
        let bounds = layout.bounds();
        if let Some(pos) = cursor.position_over(bounds) {
            state.last_cursor = Some(pos);
        }

        match &event {
            Event::Mouse(mouse::Event::WheelScrolled {
                delta: mouse::ScrollDelta::Lines { x, y },
            }) if x.abs() == 0.0 && y.abs() > 0.0 && cursor.position_over(bounds).is_some() => {
                state.pending_y = accumulate_lines(state.pending_y, *y);
                let step = advance_step(&mut state.pending_y, 1.0 / 120.0);
                state.last_frame = (state.pending_y != 0.0).then(Instant::now);
                let synth = Event::Mouse(mouse::Event::WheelScrolled {
                    delta: mouse::ScrollDelta::Pixels { x: 0.0, y: step },
                });
                let status = self.inner.as_widget_mut().on_event(
                    &mut tree.children[0],
                    synth,
                    layout,
                    cursor,
                    renderer,
                    clipboard,
                    shell,
                    viewport,
                );
                if status == event::Status::Ignored {
                    state.pending_y = 0.0;
                    state.last_frame = None;
                    return event::Status::Ignored;
                }
                if state.pending_y != 0.0 {
                    shell.request_redraw(window::RedrawRequest::NextFrame);
                }
                return event::Status::Captured;
            }
            Event::Window(window::Event::RedrawRequested(now)) if state.pending_y != 0.0 => {
                let dt = state
                    .last_frame
                    .map(|prev| now.saturating_duration_since(prev).as_secs_f32())
                    .unwrap_or(1.0 / 60.0);
                let step = advance_step(&mut state.pending_y, dt);
                if step != 0.0 {
                    state.last_frame = Some(*now);
                    let synth = Event::Mouse(mouse::Event::WheelScrolled {
                        delta: mouse::ScrollDelta::Pixels { x: 0.0, y: step },
                    });
                    let scroll_cursor = if cursor.position_over(bounds).is_some() {
                        cursor
                    } else {
                        mouse::Cursor::Available(
                            state.last_cursor.unwrap_or_else(|| bounds.center()),
                        )
                    };
                    if self.inner.as_widget_mut().on_event(
                        &mut tree.children[0],
                        synth,
                        layout,
                        scroll_cursor,
                        renderer,
                        clipboard,
                        shell,
                        viewport,
                    ) == event::Status::Ignored
                    {
                        state.pending_y = 0.0;
                    }
                }
                if state.pending_y != 0.0 {
                    shell.request_redraw(window::RedrawRequest::NextFrame);
                } else {
                    state.last_frame = None;
                }
            }
            Event::Mouse(mouse::Event::WheelScrolled {
                delta: mouse::ScrollDelta::Pixels { .. },
            })
            | Event::Mouse(mouse::Event::ButtonPressed(_))
            | Event::Touch(_) => {
                state.pending_y = 0.0;
                state.last_frame = None;
            }
            _ => {}
        }

        self.inner.as_widget_mut().on_event(
            &mut tree.children[0],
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
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.inner.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.inner.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        translation: iced::Vector,
    ) -> Option<overlay::Element<'b, Message, iced::Theme, iced::Renderer>> {
        self.inner
            .as_widget_mut()
            .overlay(&mut tree.children[0], layout, renderer, translation)
    }
}

#[cfg(test)]
#[path = "smooth_scroll_tests.rs"]
mod tests;
