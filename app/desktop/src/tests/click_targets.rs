//! 点击回归：用 iced 自己的 `UserInterface` 走真实事件流（光标移动 → 左键按下 → 松开），
//! 并且专门点在按钮的**文字**上。
//!
//! 应用里的文字是带字体片段的富文本。Iced 0.13 的富文本只要左键落在文字上就自己捕获按下
//! （不看是不是链接），而按钮先把事件交给内容、内容捕获了就不再处理：点在标签文字上的点击全部
//! 失效，只有落在内边距空白处的才管用。顶栏按钮几乎点不动、底栏与详情的按钮时灵时不灵，
//! 都是这个原因；修法见 `theme::typography::Label`。
use std::sync::Arc;

use iced::advanced::clipboard;
use iced::advanced::layout::{Layout, Limits};
use iced::advanced::renderer;
use iced::advanced::widget::Tree;
use iced::mouse;
use iced::{event, Event, Point, Rectangle, Size};
use iced_runtime::user_interface::{Cache, UserInterface};
use tokenscope_core::fetch::ChannelView;
use tokenscope_core::providers::{Kind, Window};
use tokenscope_runtime::UiSnapshot;

use super::test_app;
use crate::{DesktopApp, Msg};

/// 按钮和它的标签文字（内容节点）的位置。
#[derive(Debug, Clone, Copy)]
struct Target {
    name: &'static str,
    bounds: Rectangle,
    /// 标签文字自身的位置；点它才算点在字上。
    text: Rectangle,
}

pub(super) fn at<'b>(node: Layout<'b>, path: &[usize]) -> Option<Layout<'b>> {
    let mut node = node;
    for &i in path {
        node = node.children().nth(i)?;
    }
    Some(node)
}

fn visible(b: Rectangle) -> bool {
    b.width > 0.5 && b.height > 0.5
}

pub(super) fn walk<'b>(node: Layout<'b>, f: &mut dyn FnMut(Layout<'b>)) {
    f(node);
    for child in node.children() {
        walk(child, f);
    }
}

/// 从根布局节点出发，按视图代码里已知的层级找到要点的按钮。
/// 根 → 更新卡 → 贴边预览 → 贴边收起 → 浮层槽 → 外框 → 内容列 → 页面列。
/// 记下一个按钮；没有内容节点的（外框、分段器）文字位置就是它自己。
fn add(out: &mut Vec<Target>, name: &'static str, node: Layout<'_>) {
    let bounds = node.bounds();
    if visible(bounds) {
        out.push(Target {
            name,
            bounds,
            text: node.children().next().map(|c| c.bounds()).unwrap_or(bounds),
        });
    }
}

fn targets(root: Layout<'_>) -> Vec<Target> {
    let mut out = Vec::new();
    let Some(content) = at(root, &[0, 0, 0, 0]) else {
        return out;
    };
    let Some(page) = content.children().last() else {
        return out;
    };
    let count = page.children().count();
    if count >= 3 {
        // 顶栏：外框 → 行。从右往左依次是隐藏、胶囊、置顶、刷新。
        if let Some(row) = at(page, &[0, 0]) {
            let kids = row.children().count();
            for (i, node) in row.children().enumerate() {
                let name = match kids - i {
                    1 => Some("hide"),
                    2 => Some("pill"),
                    3 => Some("pin"),
                    4 => Some("refresh"),
                    _ => None,
                };
                if let Some(name) = name {
                    add(&mut out, name, node);
                }
            }
        }
        // 底栏：外框 → 居中容器 → 行 → 右侧行。
        if let Some(right) = at(page, &[count - 1, 0, 0, 1]) {
            let kids = right.children().count();
            for (i, node) in right.children().enumerate() {
                match kids - i {
                    1 => add(&mut out, "quit", node),
                    2 => add(&mut out, "settings", node),
                    3 => {
                        // 分段器：外框 → 行 → 单列 / 双列 / 缩略
                        for (j, seg) in node
                            .children()
                            .next()
                            .into_iter()
                            .flat_map(|r| r.children())
                            .enumerate()
                        {
                            add(&mut out, ["single", "double", "thumb"].get(j).copied().unwrap_or("seg?"), seg);
                        }
                    }
                    _ if i == 0 => add(&mut out, "commander", node),
                    _ if i == 1 => add(&mut out, "gateway", node),
                    _ => {}
                }
            }
        }
        // 第一张卡片：页面列第 3 项（滚动区）里宽过半窗、高 60~240 的节点；取它里面第一段文字。
        if let Some(center) = page.children().nth(2) {
            let width = root.bounds().width;
            let viewport = center.bounds();
            let mut first: Option<Layout<'_>> = None;
            walk(center, &mut |node| {
                let b = node.bounds();
                if first.is_none()
                    && b.x < 24.0
                    && b.width > width * 0.7
                    && (60.0..=240.0).contains(&b.height)
                    && b.y >= viewport.y - 1.0
                    && b.y + b.height <= viewport.y + viewport.height + 1.0
                {
                    first = Some(node);
                }
            });
            if let Some(card) = first {
                let mut title: Option<Rectangle> = None;
                walk(card, &mut |node| {
                    let b = node.bounds();
                    // 叶子节点（文字）：比图标宽、一行高。
                    if title.is_none()
                        && node.children().count() == 0
                        && b.width > 34.0
                        && (10.0..=26.0).contains(&b.height)
                    {
                        title = Some(b);
                    }
                });
                if let Some(text) = title {
                    add(&mut out, "card", card);
                    if let Some(last) = out.last_mut() {
                        last.text = text;
                    }
                }
            }
        }
    }
    // 浮层槽（根 → 更新卡 → 浮层）：里层堆叠 → 面板盒 → 面板 → 列 → 头部 → 外框 → 行 → 第 3 项。
    if let Some(sheet) = at(root, &[0, 0, 1]).filter(|s| visible(s.bounds())) {
        if let Some(close) = at(sheet, &[0, 1, 0, 0, 0, 0, 0, 2]) {
            add(&mut out, "detail_close", close);
        }
    }
    out
}

fn name_of(message: &Msg) -> String {
    format!("{message:?}")
        .split(['(', '{'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// 和 `iced_winit` 的主循环一样：每个事件先用上一帧的控件状态树重建界面再分发，
/// 事件产生的消息交给 `update`，随后重建。
struct Sim {
    app: DesktopApp,
    renderer: iced::Renderer,
    cache: Cache,
    size: Size,
    cursor: mouse::Cursor,
    targets: Vec<Target>,
    published: Vec<String>,
}

impl Sim {
    fn new(name: &str) -> Self {
        let mut app = test_app(name);
        app.snapshot = Arc::new(UiSnapshot {
            channels: (0..4).map(channel).collect::<Vec<_>>().into(),
            home: None,
            services: Default::default(),
        });
        app.refreshing = false;
        let size = app.form_logical_size();
        let mut sim = Self {
            app,
            renderer: crate::theme::test_renderer(),
            cache: Cache::default(),
            size,
            cursor: mouse::Cursor::Unavailable,
            targets: Vec::new(),
            published: Vec::new(),
        };
        sim.rebuild();
        sim
    }

    fn rebuild(&mut self) {
        let layout = {
            let view = self.app.view();
            let node = view.as_widget().layout(
                &mut Tree::new(&view),
                &self.renderer,
                &Limits::new(Size::ZERO, self.size),
            );
            targets(Layout::new(&node))
        };
        self.targets = layout;

        let mut ui = UserInterface::build(
            self.app.view(),
            self.size,
            std::mem::take(&mut self.cache),
            &mut self.renderer,
        );
        ui.draw(
            &mut self.renderer,
            &iced::Theme::Dark,
            &renderer::Style {
                text_color: iced::Color::WHITE,
            },
            self.cursor,
        );
        self.cache = ui.into_cache();
    }

    fn event(&mut self, event: Event) -> event::Status {
        match &event {
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                self.cursor = mouse::Cursor::Available(*position)
            }
            Event::Mouse(mouse::Event::CursorLeft) => self.cursor = mouse::Cursor::Unavailable,
            _ => {}
        }
        let mut messages = Vec::new();
        let mut ui = UserInterface::build(
            self.app.view(),
            self.size,
            std::mem::take(&mut self.cache),
            &mut self.renderer,
        );
        let (_, statuses) = ui.update(
            &[event],
            self.cursor,
            &mut self.renderer,
            &mut clipboard::Null,
            &mut messages,
        );
        self.cache = ui.into_cache();
        let status = statuses[0];
        self.deliver(messages);
        self.rebuild();
        status
    }

    fn deliver(&mut self, messages: Vec<Msg>) {
        for message in messages {
            self.published.push(name_of(&message));
            // 窗口改尺寸后主循环会补一个尺寸事件，这里同步模拟窗口大小。
            if let Msg::ResizeTo(width, height) = message {
                self.size = Size::new(width, height);
                let _ = self.app.update(message);
                self.event(Event::Window(iced::window::Event::Resized(self.size)));
            } else {
                let _ = self.app.update(message);
            }
        }
    }

    fn point(&self, name: &str, on_text: bool) -> Option<Point> {
        let target = self.targets.iter().find(|t| t.name == name)?;
        let b = if on_text { target.text } else { target.bounds };
        // 单行标签取四分之一处：落在第一个字上，而不是两字之间的空隙。
        Some(Point::new(b.x + b.width * 0.25, b.y + b.height / 2.0))
    }

    /// 点一下 `name`：先移动过去，再按下、松开；`between` 在按下和松开之间执行。
    fn click(
        &mut self,
        name: &str,
        on_text: bool,
        between: impl FnOnce(&mut Self),
    ) -> (event::Status, event::Status) {
        let Some(point) = self.point(name, on_text) else {
            panic!("界面里找不到要点的 {name}");
        };
        self.event(Event::Mouse(mouse::Event::CursorMoved { position: point }));
        let pressed = self.event(Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)));
        between(self);
        let released = self.event(Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)));
        (pressed, released)
    }

    fn published(&self, name: &str) -> bool {
        self.published.iter().any(|m| m == name)
    }
}

pub(super) fn channel(i: usize) -> ChannelView {
    ChannelView {
        id: format!("chan-{i}"),
        name: format!("渠道 {i}"),
        short: "合成".into(),
        kind: Kind::Percent,
        has_key: true,
        valid: true,
        remaining: Some(63.5),
        used: Some(36.5),
        total: Some(100.0),
        windows: vec![Window {
            key: "5h".into(),
            label: "5 小时".into(),
            percent: 36.5,
            remain_percent: 63.5,
            status: "ok".into(),
            resets_at: None,
            main: true,
        }],
        updated_at: 1_764_720_000,
        ..Default::default()
    }
}

fn click_on_text(name: &str, expect: &[&str]) {
    let mut sim = Sim::new(&format!("click-text-{name}"));
    let (pressed, released) = sim.click(name, true, |_| {});
    for message in expect {
        assert!(
            sim.published(message),
            "点在 {name} 的文字上：没有发出 {message}（按下 {pressed:?}，松开 {released:?}）"
        );
    }
}

#[test]
fn top_bar_buttons_fire_when_clicked_on_their_label() {
    click_on_text("pin", &["TogglePin"]);
    click_on_text("refresh", &["RefreshNow"]);
    click_on_text("pill", &["SwitchForm"]);
    click_on_text("hide", &["HideToTray"]);
}

#[test]
fn footer_buttons_fire_when_clicked_on_their_label() {
    click_on_text("single", &["PickHomeLayout"]);
    click_on_text("double", &["PickHomeLayout"]);
    click_on_text("thumb", &["PickHomeLayout"]);
    click_on_text("settings", &["ToggleManage"]);
    click_on_text("commander", &["ToggleManageTab"]);
    click_on_text("gateway", &["ToggleManageTab"]);
}

#[test]
fn layout_picker_changes_the_layout_and_keeps_working_right_after_a_switch() {
    let mut sim = Sim::new("click-layout-sequence");
    for (name, expect) in [
        ("double", crate::window_form::PanelLayout::Double),
        ("thumb", crate::window_form::PanelLayout::Thumbnail),
        ("single", crate::window_form::PanelLayout::Single),
    ] {
        let before = sim.size;
        sim.click(name, true, |_| {});
        assert_eq!(sim.app.win.layout, expect, "点 {name} 之后布局没切换");
        // 换布局会改窗口高度；紧接着再点下一个，位置按新尺寸重新取。
        assert!(
            sim.point(name, true).is_some(),
            "切到 {name} 之后界面里找不到 {name}"
        );
        let _ = before;
    }
}

#[test]
fn clicks_survive_a_tick_between_press_and_release() {
    // 按下和松开之间界面照常刷新（每秒的定时），按压状态不能丢。
    let mut sim = Sim::new("click-with-tick");
    let pinned = sim.app.cfg.always_on_top;
    sim.click("pin", true, |sim| {
        let _ = sim.app.update(Msg::Tick);
        sim.rebuild();
    });
    assert_ne!(sim.app.cfg.always_on_top, pinned, "置顶没有切换");

    sim.click("card", true, |_| {});
    assert!(sim.app.detail_id.is_some(), "点卡片标题没有打开详情");
    sim.click("detail_close", true, |sim| {
        let _ = sim.app.update(Msg::Tick);
        sim.rebuild();
    });
    assert!(sim.app.detail_id.is_none(), "详情没有关掉");
}

#[test]
fn card_opens_detail_from_its_title_and_the_sheet_closes_from_its_glyph() {
    let mut sim = Sim::new("click-card-detail");
    sim.click("card", true, |_| {});
    assert!(sim.published("OpenDetail"), "点在卡片标题上没有打开详情");
    assert_eq!(sim.app.detail_id.as_deref(), Some("chan-0"));

    let (pressed, released) = sim.click("detail_close", true, |_| {});
    assert!(
        sim.published("CloseDetail"),
        "点在关闭按钮的 × 上没有关掉详情（按下 {pressed:?}，松开 {released:?}）"
    );
    assert!(sim.app.detail_id.is_none());
}

#[test]
fn a_press_outside_any_button_publishes_nothing() {
    // 反向样本：光标没落在控件上时，同样的按下 / 松开不能凭空发出消息。
    let mut sim = Sim::new("click-empty");
    let empty = Point::new(sim.size.width - 3.0, 1.0);
    sim.event(Event::Mouse(mouse::Event::CursorMoved { position: empty }));
    let pressed = sim.event(Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)));
    let released = sim.event(Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)));
    assert_eq!(pressed, event::Status::Ignored);
    assert_eq!(released, event::Status::Ignored);
    assert!(sim.published.is_empty(), "空白处点击发出了 {:?}", sim.published);
}
