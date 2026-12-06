//! 工具栏对齐回归：顶栏、底栏、紧凑条里每个控件的可视内容（文字、图标）都要落在控件的竖直中线上。
//!
//! Iced 0.13 的按钮把内容钉在左上角，`.height(Length::Fixed(..))` 只撑大按钮本身，内容比按钮矮
//! 时贴着上沿；容器同理，除非显式 `align_y`。顶栏刷新按钮与底栏服务入口钉了 26u 高，图标和
//! 文字因此比旁边的按钮高出一截。修法见 `ui::widgets::tall_button`。

use std::sync::Arc;

use iced::advanced::layout::{Layout, Limits};
use iced::advanced::widget::Tree;
use iced::{Rectangle, Size};
use tokenscope_runtime::UiSnapshot;

use super::click_targets::{at, channel, walk};
use super::test_app;
use crate::theme::{px, scale_of, DARK};
use crate::ui::home::compact;
use crate::window_form::PanelLayout;


/// 子树里所有看得见的东西（叶子：文字、图标）的包围盒；零尺寸的占位不算。
fn ink(node: Layout<'_>) -> Option<Rectangle> {
    let mut union: Option<Rectangle> = None;
    walk(node, &mut |leaf| {
        if leaf.children().count() > 0 {
            return;
        }
        let b = leaf.bounds();
        if b.width < 0.5 || b.height < 0.5 {
            return;
        }
        union = Some(match union {
            Some(u) => u.union(&b),
            None => b,
        });
    });
    union
}

fn assert_centered(where_: &str, control: Layout<'_>) {
    let Some(ink) = ink(control) else {
        return;
    };
    let outer = control.bounds();
    let offset = ink.center_y() - outer.center_y();
    assert!(
        offset.abs() <= 0.75,
        "{where_}：内容偏离中线 {:.2}px（内容 {:?}，控件 {:?}）",
        offset,
        ink,
        outer
    );
}

fn panel_roots(root: Layout<'_>) -> (Layout<'_>, Layout<'_>) {
    let page = at(root, &[0, 0, 0, 0])
        .and_then(|content| content.children().last())
        .expect("面板内容列");
    let count = page.children().count();
    assert!(count >= 3, "面板应为 顶栏 / 风险带 / …… / 底栏");
    (
        at(page, &[0, 0]).expect("顶栏行"),
        at(page, &[count - 1, 0, 0]).expect("底栏居中容器里的行"),
    )
}

#[test]
fn top_bar_and_footer_keep_every_control_on_the_middle_line() {
    let mut renderer = crate::theme::test_renderer();
    for scale in ["md", "lg", "xl"] {
        for layout in [
            PanelLayout::Single,
            PanelLayout::Double,
            PanelLayout::Thumbnail,
        ] {
            let tag = format!("{scale} {layout:?}");
            let mut app = test_app(&format!("toolbar-align-{scale}"));
            app.cfg.font_scale = scale.into();
            app.win.layout = layout;
            app.snapshot = Arc::new(UiSnapshot {
                channels: (0..4).map(channel).collect::<Vec<_>>().into(),
                home: None,
                services: Default::default(),
            });
            app.refreshing = false;
            let size = app.form_logical_size();
            let view = app.view();
            let node = view.as_widget().layout(
                &mut Tree::new(&view),
                &mut renderer,
                &Limits::new(Size::ZERO, size),
            );
            let (top, footer) = panel_roots(Layout::new(&node));

            for (i, control) in top.children().enumerate() {
                assert_centered(&format!("{tag} 顶栏第 {i} 项"), control);
            }

            // 底栏：居中容器 → 行 → [左侧入口, 右侧行]
            let mut groups = footer.children();
            let left = groups.next().unwrap();
            let right = groups.next().expect("底栏右侧行");
            for (i, control) in right.children().enumerate() {
                assert_centered(&format!("{tag} 底栏右侧第 {i} 项"), control);
            }
            let left_row = left.children().next().unwrap();
            for (i, control) in left_row.children().enumerate() {
                assert_centered(&format!("{tag} 底栏左侧第 {i} 项"), control);
            }
        }
    }
}

#[test]
fn compact_bar_keeps_its_chips_on_the_middle_line() {
    let channels: Vec<_> = (0..6).map(channel).collect();
    let cfg = crate::Config::default();
    let mut renderer = crate::theme::test_renderer();
    for scale in ["md", "lg", "xl"] {
        let u = scale_of(scale);
        for base in [220.0, 320.0, 460.0] {
            let width = px(base, u);
            let bar = compact::view(
                DARK,
                u,
                &channels,
                None,
                &cfg,
                0,
                false,
                width,
            );
            let node = bar.as_widget().layout(
                &mut Tree::new(&bar),
                &mut renderer,
                &Limits::new(Size::ZERO, Size::new(width, px(46.0, u))),
            );
            let bar = Layout::new(&node);
            let row = bar.children().next().unwrap();
            for (i, control) in row.children().enumerate() {
                assert_centered(&format!("{scale}/{base} 紧凑条第 {i} 项"), control);
            }
            assert_centered(&format!("{scale}/{base} 紧凑条"), bar);
        }
    }
}
