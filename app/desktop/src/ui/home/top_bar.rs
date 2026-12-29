//! 顶栏：无底 G 品牌标、更新徽章、刷新状态（上次更新时间 / 刷新中 / 绿钩）、置顶、胶囊、隐藏。
//! 几何对齐原版 `.tbar`（内边距 9u、刷新按钮 26u 高、图标 15u）。标题与按钮文字比原版
//! 再大半档：原生软渲染没有字形微调，同字号笔画偏细，并排看会比 WebView 小一号。

use iced::widget::{button, container, mouse_area, row, Space};
use iced::{Alignment, Border, Color, Element, Length};

use crate::icons::{png_icon, png_icon_tinted, PngIcon};
use crate::theme::{self, body_px, hex, px, semibold, text_btn, text_btn_on, txt as text, Tokens};
use crate::ui::fmt;
use crate::ui::widgets::tall_button;
use crate::Msg;

pub struct TopBar<'a> {
    pub cfg: &'a crate::Config,
    pub refreshing: bool,
    pub refresh_flash: bool,
    pub last_updated: Option<i64>,
    pub now: i64,
    pub update_version: Option<&'a str>,
    pub update_phase: crate::overlay_state::UpdatePhase,
    pub update_progress: Option<(u64, Option<u64>)>,
}

pub fn view<'a>(t: Tokens, u: f32, bar: TopBar<'a>) -> Element<'a, Msg> {
    let brand = mouse_area(
        row![
            png_icon(PngIcon::BrandMark, px(20.0, u)),
            semibold("Grandettoken", px(14.0, u)).color(t.tx),
            Space::with_width(Length::Fill),
        ]
        .spacing(px(7.0, u))
        .align_y(Alignment::Center)
        .width(Length::Fill),
    )
    .on_press(Msg::DragWindow);

    let chip_label = crate::overlay_state::update_chip_label(
        bar.update_phase,
        bar.update_version.is_some(),
        bar.update_progress,
    );
    let chip_color = if bar.update_phase == crate::overlay_state::UpdatePhase::Failed {
        t.warn
    } else {
        t.ac
    };
    let chip_bg = if bar.update_phase == crate::overlay_state::UpdatePhase::Failed {
        t.warn_bg
    } else {
        t.ac_bg
    };
    let update_chip: Element<'a, Msg> = match chip_label {
        Some(label) => button(semibold(label, body_px(11.0, u)).color(chip_color))
            .on_press(Msg::ToggleUpdateCard)
            .style(move |_, status| {
                let bg = match status {
                    button::Status::Hovered => theme::mix(chip_bg, chip_color, 0.26),
                    _ => chip_bg,
                };
                button::Style {
                    background: Some(bg.into()),
                    text_color: chip_color,
                    border: Border {
                        color: theme::mix(t.line, chip_color, 0.40),
                        width: 1.0,
                        radius: 999.0.into(),
                    },
                    ..Default::default()
                }
            })
            .padding([2, 7])
            .into(),
        None => Space::with_width(0).into(),
    };

    // 原版刷新成功只给 ↻ 加绿钩，旁边的相对时间继续走（“刚刚”），
    // 不把状态文字替换成“已刷新”，否则下一秒就与真实更新时间脱节。
    let live = if bar.refreshing {
        "刷新中".to_string()
    } else {
        bar.last_updated
            .map(|at| fmt::age_text(at, bar.now))
            .unwrap_or_default()
    };
    let refresh_color = if bar.refreshing { t.ac } else { t.tx4 };
    let has_live = !live.is_empty();
    let mut refresh_inner = row![].spacing(px(5.0, u)).align_y(Alignment::Center);
    if has_live {
        refresh_inner = refresh_inner.push(text(live).size(body_px(11.0, u)).color(refresh_color));
    }
    let glyph: Element<'a, Msg> = if bar.refresh_flash {
        // 原版 `.tbi.done`：12u 的加粗对勾替换刷新图标。
        semibold("✓", px(13.0, u)).color(t.ok).into()
    } else {
        png_icon_tinted(
            PngIcon::SvcRefresh,
            px(15.0, u),
            Some(if bar.refreshing { t.ac } else { t.tx3 }),
        )
    };
    refresh_inner = refresh_inner.push(glyph);
    // 原版 `.tbi.refresh`：最小 26u 宽；刷新中置不可点避免误以为重复触发。
    let refresh = tall_button(refresh_inner, px(26.0, u))
        .on_press_maybe((!bar.refreshing).then_some(Msg::RefreshNow))
        .style(icon_btn(t, u))
        .padding([0.0, px(if has_live { 5.0 } else { 5.5 }, u)]);

    // 原版 `.tb` 是 `max(12px, 11.5u)`；这里取 `max(12px, 12.5u)`，见文件头的理由。
    // 置顶按钮固定两字「置顶」，仅靠强调色填充区分激活态，避免切置顶时整行横跳。
    let tb_font = body_px(12.5, u);
    let pin = button(
        text("置顶")
            .size(tb_font)
            .color(if bar.cfg.always_on_top {
                t.btn_text
            } else {
                t.tx2
            }),
    )
    .on_press(Msg::TogglePin)
    .style(text_btn_on(t, bar.cfg.always_on_top))
    .padding([px(3.0, u), px(5.0, u)]);

    let pill = button(text("胶囊").size(tb_font).color(t.tx2))
        .on_press(Msg::SwitchForm(crate::window_form::WindowForm::Pill))
        .style(text_btn(t))
        .padding([px(3.0, u), px(5.0, u)]);

    let hide = button(text("隐藏").size(tb_font).color(t.tx2))
        .on_press(Msg::HideToTray)
        .style(text_btn(t))
        .padding([px(3.0, u), px(5.0, u)]);

    container(
        row![brand, update_chip, refresh, pin, pill, hide]
            .spacing(px(7.0, u))
            .align_y(Alignment::Center),
    )
    .padding(iced::Padding {
        top: px(9.0, u),
        right: px(8.0, u),
        bottom: px(9.0, u),
        left: px(12.0, u),
    })
    .width(Length::Fill)
    .style(move |_| container::Style {
        // 原版 `.tbar` 的标题栏渐变（深色主题写死的两档）：自上而下。
        background: Some(
            iced::gradient::Linear::new(std::f32::consts::FRAC_PI_2)
                .add_stop(0.0, hex(0x1a1f28))
                .add_stop(1.0, hex(0x141821))
                .into(),
        ),
        border: Border {
            color: t.line,
            width: 1.0,
            radius: 0.0.into(),
        },
        ..Default::default()
    })
    .into()
}

/// 原版 `.tbi`：透明的图标按钮，7u 圆角，悬停给一层极淡的底色。
fn icon_btn(t: Tokens, u: f32) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_, status| button::Style {
        background: matches!(status, button::Status::Hovered | button::Status::Pressed)
            .then(|| t.hover.into()),
        text_color: t.tx3,
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: px(7.0, u).into(),
        },
        ..Default::default()
    }
}

pub fn last_updated_of(channels: &[tokenscope_core::fetch::ChannelView]) -> Option<i64> {
    channels
        .iter()
        .filter(|c| c.has_key && !c.hidden && c.updated_at > 0)
        .map(|c| c.updated_at)
        .max()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel_luminance(c: iced::Color) -> f32 {
        let f = |v: f32| {
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * f(c.r) + 0.7152 * f(c.g) + 0.0722 * f(c.b)
    }

    #[test]
    fn update_badge_contrast_is_readable() {
        let t = theme::DARK;
        // 徽章底是半透明强调色，按叠在页面底色上之后的颜色算对比度。
        let chip_bg = theme::mix(t.bg, t.ac, t.ac_bg.a);
        let ratio = (channel_luminance(t.ac) + 0.05) / (channel_luminance(chip_bg) + 0.05);
        assert!(ratio >= 4.5, "强调色徽章对比度只有 {ratio:.2}:1");
    }

    #[test]
    fn top_bar_keeps_its_height_and_buttons_inside_the_narrowest_window() {
        use iced::advanced::layout::{Layout, Limits};
        use iced::advanced::widget::Tree;
        use iced::Size;

        let cfg = crate::Config::default();
        let mut renderer = theme::test_renderer();
        for scale in ["md", "lg", "xl"] {
            let u = theme::scale_of(scale);
            let width = px(480.0, u);
            let top = view(
                theme::DARK,
                u,
                TopBar {
                    cfg: &cfg,
                    refreshing: true,
                    refresh_flash: false,
                    last_updated: Some(1),
                    now: 2,
                    update_version: Some("9.9.9"),
                    update_phase: crate::overlay_state::UpdatePhase::Ready,
                    update_progress: None,
                },
            );
            let node = top.as_widget().layout(
                &mut Tree::new(&top),
                &mut renderer,
                &Limits::new(Size::ZERO, Size::new(width, px(120.0, u))),
            );
            // 原版 `.tbar`：9u 内边距 + 26u 刷新按钮 + 9u 内边距 + 1px 分隔线。
            let expected = px(44.0, u) + 1.0;
            assert!(
                (node.size().height - expected).abs() < 1.5,
                "{scale}：顶栏高 {}，应为 {expected}",
                node.size().height
            );
            let content = Layout::new(&node).children().next().unwrap();
            for child in content.children() {
                let bounds = child.bounds();
                assert!(
                    bounds.x + bounds.width <= width - px(8.0, u) + 0.5,
                    "{scale}：顶栏按钮右缘 {} 超出窗口 {}",
                    bounds.x + bounds.width,
                    width
                );
            }

            // 字号钉子：标题 14u 半粗，文字按钮 `max(12px, 12.5u)`，刷新状态 `max(12px, 11u)`。
            fn leaves(node: Layout<'_>, out: &mut Vec<Size>) {
                let mut children = node.children();
                match children.next() {
                    Some(first) => {
                        leaves(first, out);
                        for rest in children {
                            leaves(rest, out);
                        }
                    }
                    None => out.push(node.bounds().size()),
                }
            }
            fn measured(renderer: &mut iced::Renderer, element: Element<'_, crate::Msg>) -> Size {
                let node = element.as_widget().layout(
                    &mut Tree::new(&element),
                    renderer,
                    &Limits::new(Size::ZERO, Size::new(f32::MAX, f32::MAX)),
                );
                node.size()
            }
            let mut sizes = Vec::new();
            leaves(content, &mut sizes);
            for (name, expect) in [
                ("标题", semibold("Grandettoken", px(14.0, u)).into()),
                ("置顶", text("置顶").size(body_px(12.5, u)).into()),
                ("刷新状态", text("刷新中").size(body_px(11.0, u)).into()),
            ] {
                let expect = measured(&mut renderer, expect);
                assert!(
                    sizes.contains(&expect),
                    "{scale}：顶栏里找不到按预期字号排版的{name}（{expect:?}）"
                );
            }
        }
    }
}
