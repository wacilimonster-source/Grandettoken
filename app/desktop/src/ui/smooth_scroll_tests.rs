use std::time::Duration;

use iced::advanced::clipboard;
use iced::widget::Space;

use super::*;
use crate::theme::DARK;

fn close(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 0.02, "{actual} != {expected}");
}

#[test]
fn one_notch_starts_immediately_and_settles_without_losing_distance() {
    let mut pending = accumulate_lines(0.0, -1.0);
    let first = advance_step(&mut pending, 1.0 / 120.0);
    assert!((-10.0..-4.0).contains(&first), "first step {first}");
    assert_eq!(first.fract(), 0.0, "step must snap to integer pixels");
    let mut total = first;
    for _ in 0..30 {
        let step = advance_step(&mut pending, 1.0 / 60.0);
        assert!(step <= 0.0);
        total += step;
    }
    close(pending, 0.0);
    close(total, -60.0);
    close(accumulate_lines(-200.0, 1.0), 60.0);
    close(accumulate_lines(0.0, 0.25), 15.0);
    close(accumulate_lines(890.0, 1.0), MAX_PENDING_PX);
}

#[test]
fn redraw_step_uses_elapsed_time_and_finishes_on_a_slow_frame() {
    let mut pending = 30.0;
    assert_eq!(advance_step(&mut pending, 0.0), 0.0);
    let mut fast_pending = 30.0;
    let fast: f32 = (0..4).map(|_| advance_step(&mut fast_pending, 0.004)).sum();
    let mut pending = 30.0;
    let one = advance_step(&mut pending, 0.016);
    assert!((fast - one).abs() <= 2.0, "fast={fast} one={one}");
    let mut pending = 30.0;
    assert!(advance_step(&mut pending, 0.049) < 30.0);
    let rest = pending;
    close(advance_step(&mut pending, 0.05), rest);
    close(pending, 0.0);
}

struct List {
    widget: Element<'static, f32>,
    tree: Tree,
    renderer: iced::Renderer,
    node: layout::Node,
    y: f32,
}

impl List {
    fn new(smooth: bool, height: f32) -> Self {
        let scroll = vertical(DARK, Space::with_height(height))
            .height(Length::Fill)
            .on_scroll(|view| view.absolute_offset().y);
        let widget = if smooth {
            wrap(scroll, None)
        } else {
            scroll.into()
        };
        let mut tree = Tree::new(&widget);
        let renderer = crate::theme::test_renderer();
        let size = Size::new(480.0, 640.0);
        let node =
            widget
                .as_widget()
                .layout(&mut tree, &renderer, &layout::Limits::new(size, size));
        Self {
            widget,
            tree,
            renderer,
            node,
            y: 0.0,
        }
    }

    fn send(&mut self, input: Event, at: Point) -> (event::Status, Option<window::RedrawRequest>) {
        let mut offsets = Vec::new();
        let mut shell = Shell::new(&mut offsets);
        let bounds = self.node.bounds();
        let status = self.widget.as_widget_mut().on_event(
            &mut self.tree,
            input,
            Layout::new(&self.node),
            mouse::Cursor::Available(at),
            &self.renderer,
            &mut clipboard::Null,
            &mut shell,
            &bounds,
        );
        let redraw = shell.redraw_request();
        if let Some(y) = offsets.last() {
            self.y = *y;
        }
        (status, redraw)
    }

    fn last_frame(&self) -> Option<Instant> {
        self.tree.state.downcast_ref::<SmoothState>().last_frame
    }

    fn wheel(
        &mut self,
        delta: mouse::ScrollDelta,
    ) -> (event::Status, Option<window::RedrawRequest>) {
        self.send(
            Event::Mouse(mouse::Event::WheelScrolled { delta }),
            self.node.bounds().center(),
        )
    }

    fn redraw(&mut self, instant: Instant) -> Option<window::RedrawRequest> {
        self.send(
            Event::Window(window::Event::RedrawRequested(instant)),
            self.node.bounds().center(),
        )
        .1
    }
}

fn lines(y: f32) -> mouse::ScrollDelta {
    mouse::ScrollDelta::Lines { x: 0.0, y }
}
fn pixels(y: f32) -> mouse::ScrollDelta {
    mouse::ScrollDelta::Pixels { x: 0.0, y }
}

#[test]
fn scrollable_moves_before_redraw_and_one_late_frame_catches_up() {
    let mut list = List::new(true, 1500.0);
    assert_eq!(
        list.wheel(lines(-1.0)),
        (
            event::Status::Captured,
            Some(window::RedrawRequest::NextFrame)
        )
    );
    assert!((4.0..10.0).contains(&list.y), "first step {}", list.y);
    let start = list.last_frame().unwrap();
    let first = list.y;
    list.redraw(start);
    close(list.y, first);
    assert_eq!(list.redraw(start + Duration::from_millis(80)), None);
    close(list.y, 60.0);
    assert_eq!(list.last_frame(), None);

    list.wheel(pixels(-790.0));
    list.wheel(lines(-1.0));
    close(list.y, 850.0 + first);
    let start = list.last_frame().unwrap();
    assert_eq!(list.redraw(start + Duration::from_millis(80)), None);
    close(list.y, 860.0);

    let mut fits = List::new(true, 300.0);
    assert_eq!(fits.wheel(lines(-1.0)), (event::Status::Ignored, None));
    assert_eq!(fits.last_frame(), None);
}

#[test]
fn precise_wheel_and_drag_cancel_the_old_wheel_tail() {
    let mut wrapped = List::new(true, 1500.0);
    let mut native = List::new(false, 1500.0);
    wrapped.wheel(pixels(-260.0));
    wrapped.wheel(lines(-1.0));
    let start = wrapped.last_frame().unwrap();
    let before_pixel = wrapped.y;
    wrapped.wheel(pixels(-30.0));
    close(wrapped.y, before_pixel + 30.0);
    assert_eq!(wrapped.redraw(start + Duration::from_millis(30)), None);
    close(wrapped.y, before_pixel + 30.0);

    wrapped.wheel(lines(-1.0));
    let start = wrapped.last_frame().unwrap();
    native.wheel(pixels(-wrapped.y));
    let before_drag = wrapped.y;
    let grab = Point::new(476.0, 240.0);
    let down = Point::new(grab.x, grab.y + 110.0);
    for (input, at) in [
        (mouse::Event::ButtonPressed(mouse::Button::Left), grab),
        (mouse::Event::CursorMoved { position: down }, down),
        (mouse::Event::ButtonReleased(mouse::Button::Left), down),
    ] {
        wrapped.send(Event::Mouse(input), at);
        native.send(Event::Mouse(input), at);
        close(wrapped.y, native.y);
    }
    assert!(wrapped.y > before_drag);
    assert_eq!(wrapped.redraw(start + Duration::from_millis(30)), None);
    close(wrapped.y, native.y);
}
