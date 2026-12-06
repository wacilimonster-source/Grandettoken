//! 排版溢出冒烟：字号下限和小字加成调大后，任何页面都不得把内容挤出窗口或父容器。
//! 用真实渲染器给 `DesktopApp::view` 排版，通过控件遍历接口记下每个滚动区的可视矩形，
//! 再按几何规则检查全部布局节点：
//! ① 任何节点都落在窗口的左右边缘之内；
//! ② 滚动区之外，子节点不超出父节点（一行按钮放不下、后面的被挤出去时能发现）；
//! ③ 没有被挤成零宽的内容。Iced 排版时文字受父容器的上限约束，放不下不会越界，而是被
//!    夹成零宽、内容整个消失。零宽节点本身分不出「被挤没」和「空字符串占位 / 竖向留白」，
//!    所以只认三种没有歧义的形态：零宽且高度不小于两行文字，同时自身还有子节点（被饿死的
//!    容器），或直接上级已经零宽（连锁挤压），或直接上级窄得连两个字都放不下（被挤压的
//!    按钮只剩内边距的宽度）。空字符串文本是 0 宽 × 一行高，留白和分隔线内芯都挂在正常
//!    宽度的上级下，都不在其列。
//! 滚动区的内容纵向本来就可以任意长，只对它跳过 ② 的纵向部分。
//! 这是排版断言，不是窗口截图：验证不了颜色、抗锯齿和鼠标命中；也看不出被固定高度容器
//! 截短、或折成多行后仍留有宽度的文字，那类由顶栏、底栏等固定高度控件自己的测试量文字尺寸。

use std::sync::Arc;

use iced::advanced::layout::{Layout, Limits};
use iced::advanced::widget::{operation, Operation, Tree};
use iced::{Rectangle, Size, Vector};
use tokenscope_core::fetch::ChannelView;
use tokenscope_core::providers::{Expiring, Kind, Window};
use tokenscope_runtime::updater::UpdateState;
use tokenscope_runtime::UiSnapshot;

use super::test_app;
use crate::overlay_state::UpdatePhase;
use crate::theme;
use crate::ui::manage::ManageTab;
use crate::window_form::{PanelLayout, WindowForm};

const TABS: [ManageTab; 12] = [
    ManageTab::Index,
    ManageTab::Channels,
    ManageTab::Checkin,
    ManageTab::Display,
    ManageTab::Run,
    ManageTab::Vault,
    ManageTab::Models,
    ManageTab::Gateway,
    ManageTab::Commander,
    ManageTab::Sync,
    ManageTab::Promo,
    ManageTab::About,
];

const TAB_NAMES: [&str; 12] = [
    "索引",
    "渠道",
    "签到",
    "显示",
    "运行",
    "密钥箱",
    "模型",
    "网关",
    "代理",
    "同步",
    "优惠",
    "关于",
];

/// 真实里偏长的渠道名：内置渠道最长的是「Qoder 国内版」「WorkBuddy AI」，再加上自定义渠道
/// 常见的后缀。名字超过名称列的剩余宽度时会被截断、后面的徽章被挤出可视范围，这是原版
/// `.nm .n`（`nowrap` + `overflow:hidden`）的既定表现，所以不取无限长的名字。
const BUSY_NAMES: [&str; 6] = [
    "WorkBuddy AI 团队版",
    "Qoder 国内版专业版",
    "OpenCode Go 周期额度",
    "Antigravity · 团队账号",
    "豆包工作企业版",
    "4SAPI 申请制额度",
];

/// 内容偏长的渠道：窗口标签、到期说明都取真实里偏长的一档，专门用来挤窄窗口。
fn busy_channel(i: usize) -> ChannelView {
    let now = 1_764_720_000;
    ChannelView {
        id: format!("busy-{i}"),
        name: BUSY_NAMES[i].into(),
        short: "合成".into(),
        kind: Kind::Percent,
        has_key: true,
        valid: i != 1,
        remaining: Some(63.5),
        used: Some(36.5),
        total: Some(100.0),
        windows: vec![
            Window {
                key: "5h".into(),
                label: "Gemini 5 小时".into(),
                percent: 36.5,
                remain_percent: 63.5,
                status: "ok".into(),
                resets_at: None,
                main: false,
            },
            Window {
                key: "weekly".into(),
                label: "Gemini 本周".into(),
                percent: 12.0,
                remain_percent: 88.0,
                status: "rate-limited".into(),
                resets_at: None,
                main: false,
            },
        ],
        expiring: vec![Expiring {
            at: now + 3 * 86_400,
            amount: 50.0,
            label: "签到赠送".into(),
        }],
        expiry_complete: true,
        extra: vec![("最近到期".into(), "12-08 · 50 分".into())],
        error: (i == 1).then(|| "请求超时：这是一条偏长的失败原因说明文字".into()),
        updated_at: now,
        ..Default::default()
    }
}

/// 一个滚动区：可视矩形与内容矩形（排版阶段内容顶格，尚未滚动）。
type ScrollArea = (Rectangle, Rectangle);

/// 遍历控件树，记下每个滚动区的可视矩形与内容矩形。
#[derive(Default)]
struct ScrollAreas(Vec<ScrollArea>);

impl Operation for ScrollAreas {
    fn container(
        &mut self,
        _id: Option<&iced::advanced::widget::Id>,
        _bounds: Rectangle,
        children: &mut dyn FnMut(&mut dyn Operation),
    ) {
        children(self);
    }

    fn scrollable(
        &mut self,
        _state: &mut dyn operation::Scrollable,
        _id: Option<&iced::advanced::widget::Id>,
        bounds: Rectangle,
        content_bounds: Rectangle,
        _translation: Vector,
    ) {
        self.0.push((bounds, content_bounds));
    }
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 0.5
}

fn same_rect(a: Rectangle, b: Rectangle) -> bool {
    close(a.x, b.x) && close(a.y, b.y) && close(a.width, b.width) && close(a.height, b.height)
}

/// 记录最多 `6` 处越界，元素为 `(说明, [x, y, 宽, 高])`。
///
/// `areas`：遍历接口报出、尚未认领的滚动区。节点与它的子节点分别对上滚动区的可视矩形与
/// 内容矩形，就从该子节点起进入滚动区；之后的节点只检查 ① 的纵向部分。
/// `parent_width`：直接上级的宽度；根节点传 `f32::MAX`。
fn collect(
    node: Layout<'_>,
    width: f32,
    areas: &mut Vec<ScrollArea>,
    in_scroll: bool,
    out: &mut Vec<(String, [f32; 4])>,
    depth: usize,
    parent_width: f32,
) {
    let b = node.bounds();
    // 1px 分隔线和 0 宽占位不算；边缘留 1px 给亚像素取整与边框。
    if out.len() < 6 && b.width > 1.0 && (b.x < -1.0 || b.x + b.width > width + 1.0) {
        out.push(("超出窗口左右边缘".into(), [b.x, b.y, b.width, b.height]));
    }
    let zero = b.width < 0.5;
    // 两行最小字号（12px）的文字高 31.2。
    let two_lines = 2.0 * theme::line_height(theme::TEXT_MIN) - 0.5;
    // 最小字号下两个字的宽度：比这还窄的上级放不下任何文字。
    let no_room_for_text = parent_width < 2.0 * theme::TEXT_MIN;
    if out.len() < 6
        && zero
        && b.height >= two_lines
        && (no_room_for_text || node.children().next().is_some())
    {
        out.push(("内容被挤成零宽".into(), [b.x, b.y, b.width, b.height]));
    }
    for child in node.children() {
        let c = child.bounds();
        let scroll = areas
            .iter()
            .position(|(viewport, content)| same_rect(b, *viewport) && same_rect(c, *content));
        let inside = match scroll {
            Some(i) => {
                areas.swap_remove(i);
                true
            }
            None => in_scroll,
        };
        if !in_scroll && out.len() < 6 {
            let (left, top, right, bottom) = (
                (b.x - c.x).max(0.0),
                (b.y - c.y).max(0.0),
                (c.x + c.width - (b.x + b.width)).max(0.0),
                (c.y + c.height - (b.y + b.height)).max(0.0),
            );
            let horizontal = left.max(right) > 1.0;
            let vertical = !inside && top.max(bottom) > 1.0;
            if horizontal || vertical {
                out.push((
                    format!(
                        "子节点超出父节点（{}，深度 {depth}） 上{top:.1} 右{right:.1} 下{bottom:.1} 左{left:.1}",
                        if inside { "横向" } else { "横纵" }
                    ),
                    [c.x, c.y, c.width, c.height],
                ));
            }
        }
        collect(child, width, areas, inside, out, depth + 1, b.width);
    }
}

fn assert_fits(label: &str, app: &crate::DesktopApp, renderer: &mut iced::Renderer) {
    let size = app.form_logical_size();
    let root = app.view();
    let mut tree = Tree::new(&root);
    let node = root
        .as_widget()
        .layout(&mut tree, renderer, &Limits::new(Size::ZERO, size));
    // 遍历接口不改动控件类型标签；同一棵树先参与排版，再用来找滚动区。
    let mut areas = ScrollAreas::default();
    root.as_widget()
        .operate(&mut tree, Layout::new(&node), renderer, &mut areas);
    let mut over = Vec::new();
    collect(
        Layout::new(&node),
        size.width,
        &mut areas.0,
        false,
        &mut over,
        0,
        f32::MAX,
    );
    assert!(
        over.is_empty(),
        "{label}：窗口 {:.0}×{:.0}，排版溢出：{:?}",
        size.width,
        size.height,
        over
    );
}

#[test]
fn every_page_stays_inside_its_container_at_every_font_scale() {
    let channels: Vec<_> = (0..6).map(busy_channel).collect();
    let mut renderer = crate::theme::test_renderer();
    for scale in ["md", "lg", "xl"] {
        let mut app = test_app(&format!("layout-overflow-{scale}"));
        app.cfg.font_scale = scale.into();
        app.snapshot = Arc::new(UiSnapshot {
            channels: channels.clone().into(),
            home: None,
            services: Default::default(),
        });
        app.refreshing = false;

        // 首页三种布局（双列窗口是 860u 宽）
        for (layout, name) in [
            (PanelLayout::Single, "单列"),
            (PanelLayout::Double, "双列"),
            (PanelLayout::Thumbnail, "缩略"),
        ] {
            app.win.form = WindowForm::Panel;
            app.win.layout = layout;
            app.win.manage_open = false;
            assert_fits(&format!("{scale}/首页-{name}"), &app, &mut renderer);
        }

        // 详情浮层：有效渠道与取数失败渠道各一个
        for id in ["busy-0", "busy-1"] {
            app.win.form = WindowForm::Panel;
            app.win.layout = PanelLayout::Thumbnail;
            app.detail_id = Some(id.into());
            assert_fits(&format!("{scale}/详情-{id}"), &app, &mut renderer);
        }
        app.detail_id = None;

        // 设置的每一个页签；关于页带一段偏长的日志路径与日志尾巴
        app.run.log_path =
            "C:\\Users\\合成用户名较长的账户\\AppData\\Local\\Grandettoken\\logs\\grandettoken.log"
                .into();
        app.run.log_size = 1_234_567;
        app.run.log_session = "2026-12-05 09-30-00 · 会话标识偏长的一段说明文字".into();
        app.log_tail =
            "12:00:00 这是一行偏长的日志内容，用来确认日志尾巴不会把关于页撑宽\n".repeat(40);
        for (tab, name) in TABS.into_iter().zip(TAB_NAMES) {
            app.win.form = WindowForm::Panel;
            app.win.manage_open = true;
            app.manage_tab = tab;
            assert_fits(&format!("{scale}/设置-{name}"), &app, &mut renderer);
        }
        app.win.manage_open = false;

        // 优惠浮层与更新卡
        app.show_promo = true;
        assert_fits(&format!("{scale}/优惠浮层"), &app, &mut renderer);
        app.show_promo = false;
        let mut update = UpdateState::idle("0.4.0");
        update.available = true;
        update.version = "0.4.1".into();
        update.notes = "这是一段偏长的更新说明，用来确认更新卡不会把文字挤出窗口。".into();
        app.update = Some(update);
        app.update_phase = UpdatePhase::Ready;
        app.show_update_card = true;
        assert_fits(&format!("{scale}/更新卡"), &app, &mut renderer);
        app.show_update_card = false;

        // 紧凑条与胶囊
        app.cfg.compact_enabled = true;
        app.win.switch_form(WindowForm::Compact, true);
        assert_fits(&format!("{scale}/紧凑条"), &app, &mut renderer);
        app.win.switch_form(WindowForm::Pill, true);
        assert_fits(&format!("{scale}/胶囊"), &app, &mut renderer);
    }
}

#[cfg(test)]
mod self_test {
    //! 收集器自检：构造已知形状的布局树，证明三条规则该报的会报、不该报的不报，
    //! 滚动区豁免只给遍历接口认出的滚动区。
    use super::*;
    use iced::advanced::layout::Node;
    use iced::Point;

    fn run(node: Node, width: f32, mut areas: Vec<ScrollArea>) -> Vec<(String, [f32; 4])> {
        let mut out = Vec::new();
        collect(
            Layout::new(&node),
            width,
            &mut areas,
            false,
            &mut out,
            0,
            f32::MAX,
        );
        out
    }

    #[test]
    fn child_escaping_its_parent_is_reported() {
        // 父节点 150 宽已超出 100 宽的窗口；子节点 30 高又超出父节点的 20 高。
        let node = Node::with_children(
            Size::new(150.0, 20.0),
            vec![Node::new(Size::new(40.0, 30.0))],
        );
        let out = run(node, 100.0, Vec::new());
        assert_eq!(
            out.len(),
            2,
            "应同时报「超出窗口边缘」和「子节点超出父节点」：{out:?}"
        );
        assert!(
            out[0].0.contains("窗口") && out[1].0.contains("父节点"),
            "{out:?}"
        );
    }

    #[test]
    fn scroll_content_is_exempt_from_the_height_check_only_when_it_is_known() {
        // 滚动区：可视 100×40，内容 100×300；外面套一个 100×60 的容器。
        let scroll_node = |w: f32| {
            Node::with_children(Size::new(100.0, 40.0), vec![Node::new(Size::new(w, 300.0))])
        };
        let wrap = |inner: Node| Node::with_children(Size::new(100.0, 60.0), vec![inner]);
        let viewport = Rectangle::new(Point::ORIGIN, Size::new(100.0, 40.0));
        let content = |w: f32| Rectangle::new(Point::ORIGIN, Size::new(w, 300.0));

        // 遍历接口认出这个滚动区：内容纵向超出可视范围是正常的，不报。
        let node = wrap(scroll_node(100.0));
        assert!(run(node, 100.0, vec![(viewport, content(100.0))]).is_empty());

        // 没被认出的滚动区不享受豁免：内容超出可视矩形要照常报出。
        let node = wrap(scroll_node(100.0));
        let out = run(node, 100.0, Vec::new());
        assert_eq!(out.len(), 1, "{out:?}");
        assert!(out[0].0.contains("父节点"), "{out:?}");

        // 滚动区里的内容横向超宽仍然要报：越出窗口，也越出可视矩形。
        let node = wrap(scroll_node(120.0));
        let out = run(node, 100.0, vec![(viewport, content(120.0))]);
        assert_eq!(out.len(), 2, "{out:?}");
        assert!(
            out.iter().any(|(m, _)| m.contains("窗口"))
                && out.iter().any(|(m, _)| m.contains("横向")),
            "{out:?}"
        );
    }

    #[test]
    fn scrollables_report_their_viewport_to_the_traversal() {
        use crate::theme::txt as text;

        // 真实滚动区：40 行文字放进 100×80 的可视范围（内容撑满宽度，与本应用的用法一致）。
        let lines: Vec<iced::Element<'_, crate::Msg>> =
            (0..40).map(|i| text(format!("第 {i} 行")).into()).collect();
        let scroller: iced::Element<'_, crate::Msg> =
            iced::widget::scrollable(iced::widget::column(lines).width(iced::Length::Fill))
                .width(iced::Length::Fill)
                .into();
        let mut tree = Tree::new(&scroller);
        let mut renderer = crate::theme::test_renderer();
        let node = scroller.as_widget().layout(
            &mut tree,
            &mut renderer,
            &Limits::new(Size::ZERO, Size::new(100.0, 80.0)),
        );
        let mut areas = ScrollAreas::default();
        scroller
            .as_widget()
            .operate(&mut tree, Layout::new(&node), &renderer, &mut areas);
        assert_eq!(areas.0.len(), 1, "遍历接口应报出一个滚动区");
        let (view, content) = areas.0[0];
        assert_eq!((view.width, view.height), (100.0, 80.0));
        assert_eq!(content.width, 100.0, "纵向滚动区的内容宽度应等于可视宽度");
        assert!(
            content.height > 80.0,
            "内容高 {} 应超过可视高度",
            content.height
        );

        // 用遍历结果排版整棵树：内容纵向超出可视范围不报。
        let mut out = Vec::new();
        collect(
            Layout::new(&node),
            100.0,
            &mut areas.0,
            false,
            &mut out,
            0,
            f32::MAX,
        );
        assert!(out.is_empty(), "{out:?}");
    }

    #[test]
    fn squeezed_content_is_reported_but_placeholders_are_not() {
        use crate::theme::txt as text;

        // 挂在正常宽度上级下的零宽叶子都不是挤压：分隔线内芯（0 宽 × 1 高）、
        // 空字符串占位（0 宽 × 一行高）、竖向留白（0 宽 × 46 高）。
        for height in [1.0, theme::line_height(theme::TEXT_MIN), 46.0] {
            let node = Node::with_children(
                Size::new(480.0, 100.0),
                vec![Node::new(Size::new(0.0, height))],
            );
            assert!(
                run(node, 480.0, Vec::new()).is_empty(),
                "高 {height} 的零宽叶子不该报"
            );
        }

        // 连锁挤压：零宽容器里还有零宽的两行文字。
        let node = Node::with_children(
            Size::new(480.0, 100.0),
            vec![Node::with_children(
                Size::new(0.0, 31.2),
                vec![Node::new(Size::new(0.0, 31.2))],
            )],
        );
        let out = run(node, 480.0, Vec::new());
        assert_eq!(out.len(), 2, "{out:?}");
        assert!(out.iter().all(|(m, _)| m.contains("零宽")), "{out:?}");

        // 真实挤压：同一行里前面的文案占满宽度，后面的按钮只剩内边距的宽度，
        // 两个字的文案被折成每行一个字。放得开时什么都不报。
        let mut renderer = crate::theme::test_renderer();
        for width in [240.0, 60.0] {
            let el: iced::Element<'_, crate::Msg> = iced::widget::row![
                text("状态轨左侧的一段文案").size(theme::TEXT_MIN),
                iced::widget::button(text("代理").size(theme::TEXT_MIN)).padding([0.0, 5.0]),
            ]
            .spacing(8.0)
            .align_y(iced::Alignment::Center)
            .into();
            let node = el.as_widget().layout(
                &mut Tree::new(&el),
                &mut renderer,
                &Limits::new(Size::ZERO, Size::new(width, 100.0)),
            );
            let out = run(node, width, Vec::new());
            let squeezed = out.iter().any(|(m, _)| m.contains("零宽"));
            assert_eq!(squeezed, width < 100.0, "可用宽 {width}：{out:?}");
        }
    }
}
