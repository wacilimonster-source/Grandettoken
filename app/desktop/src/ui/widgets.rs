//! 复用控件：状态圆点、进度条、分段条、迷你柱图、开关与字段行。

use iced::widget::{button, container, progress_bar, row, Space};
use iced::{Border, Color, Element, Length};

use crate::theme::{body_px, px, txt as text, Tokens};

/// 钉高度的按钮：内容在按钮内竖直居中。
///
/// Iced 0.13 的按钮把内容钉在左上角，`.height(Length::Fixed(..))` 只撑大按钮本身，内容比按钮矮
/// 时贴着上沿。给内容套一层同高、居中的容器才能落在正中（回归见 `tests/toolbar_alignment`）。
pub fn tall_button<'a, M: 'a>(
    content: impl Into<Element<'a, M>>,
    height: f32,
) -> button::Button<'a, M> {
    button(
        container(content)
            .height(Length::Fixed(height))
            .align_y(iced::alignment::Vertical::Center),
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DotKind {
    Ok,
    Warn,
    Bad,
    Off,
    Stale,
}

/// 状态点样式：正常/预警/告急用实心圆，未配置用空心圆，失联/旧快照用圆角空心方标（形状区分兼顾色觉障碍）。
pub(crate) fn dot_style(t: Tokens, kind: DotKind) -> container::Style {
    let (bg, border_color, border_width, radius) = match kind {
        DotKind::Ok => (t.ok, t.ok, 0.0, 999.0),
        DotKind::Warn => (t.warn, t.warn, 0.0, 999.0),
        DotKind::Bad => (t.bad, t.bad, 0.0, 999.0),
        DotKind::Off => (Color::TRANSPARENT, t.tx4, 1.4, 999.0),
        DotKind::Stale => (t.bg3, t.tx2, 1.5, 1.5),
    };
    container::Style {
        background: Some(bg.into()),
        border: Border {
            color: border_color,
            width: border_width,
            radius: radius.into(),
        },
        ..Default::default()
    }
}

pub fn dot<'a, M: 'a>(t: Tokens, kind: DotKind, u: f32) -> Element<'a, M> {
    let size = px(6.0, u);
    container(Space::with_width(Length::Fixed(size)))
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .style(move |_| dot_style(t, kind))
        .into()
}

pub fn progress<'a, M: 'a>(
    t: Tokens,
    value: f32,
    color: Color,
    height: f32,
) -> Element<'a, M> {
    progress_bar(0.0..=1.0, value.clamp(0.0, 1.0))
        .width(Length::Fill)
        .height(Length::Fixed(height))
        .style(move |_| progress_bar::Style {
            background: t.bg3.into(),
            bar: color.into(),
            border: Border {
                radius: (height / 2.0).into(),
                ..Default::default()
            },
        })
        .into()
}

/// 签到分段条：done/total，每段等宽。
pub fn segments<'a, M: 'a>(t: Tokens, done: usize, total: usize, u: f32) -> Element<'a, M> {
    let mut r = row![].spacing(px(2.0, u));
    let n = total.min(24);
    for i in 0..n {
        let color = if i < done { t.ok } else { t.bg3 };
        r = r.push(
            container(Space::with_width(Length::Fixed(px(10.0, u))))
                .width(Length::Fixed(px(10.0, u)))
                .height(Length::Fixed(px(3.0, u)))
                .style(move |_| container::Style {
                    background: Some(color.into()),
                    border: Border {
                        radius: 2.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
        );
    }
    r.into()
}

/// 未来 N 天迷你柱图；全 0 时保留 7 根 2px 轻基线刻痕，与柱图节奏对齐。
pub fn spark_bars<'a, M: 'a>(
    t: Tokens,
    buckets: &[f64],
    u: f32,
    max_height: f32,
) -> Element<'a, M> {
    let max = buckets.iter().copied().fold(0.0f64, f64::max);
    if max <= 0.0 {
        let count = buckets.len().clamp(1, 14);
        let mut r = row![]
            .spacing(px(1.5, u))
            .height(Length::Fixed(max_height))
            .align_y(iced::Alignment::End);
        for _ in 0..count {
            r = r.push(
                container(Space::with_width(Length::Fixed(px(3.0, u))))
                    .width(Length::Fixed(px(3.0, u)))
                    .height(Length::Fixed(2.0))
                    .style(move |_| container::Style {
                        background: Some(t.line2.into()),
                        border: Border {
                            radius: 1.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
            );
        }
        return container(r)
            .height(Length::Fixed(max_height))
            .align_y(iced::alignment::Vertical::Bottom)
            .into();
    }
    let mut r = row![]
        .spacing(px(1.0, u))
        .height(Length::Fixed(max_height))
        .align_y(iced::Alignment::End);
    for &v in buckets {
        let ratio = (v / max) as f32;
        let h = (2.0 + ratio * (max_height - 2.0)).max(2.0);
        let alpha = 0.25 + 0.6 * ratio;
        r = r.push(
            container(Space::with_width(Length::Fixed(px(3.0, u))))
                .width(Length::Fixed(px(3.0, u)))
                .height(Length::Fixed(h))
                .align_y(iced::alignment::Vertical::Bottom)
                .style(move |_| container::Style {
                    background: Some(iced::Color { a: alpha, ..t.warn }.into()),
                    border: Border {
                        radius: 1.5.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
        );
    }
    container(r)
        .height(Length::Fixed(max_height))
        .align_y(iced::alignment::Vertical::Bottom)
        .into()
}

/// 开关式按钮（原版 `.sw`）：高亮轨道 + 胶囊悬停反馈，支持禁用态。
pub fn switch<'a, M: 'a>(t: Tokens, u: f32, on: bool, msg: M) -> Element<'a, M>
where
    M: Clone,
{
    switch_maybe(t, u, on, Some(msg))
}

/// 可禁用的开关按钮：`msg == None` 时置灰不可点。
pub fn switch_maybe<'a, M: 'a>(t: Tokens, u: f32, on: bool, msg: Option<M>) -> Element<'a, M>
where
    M: Clone,
{
    let w = px(32.0, u);
    let h = px(17.0, u);
    let disabled = msg.is_none();
    let knob_color = if disabled {
        crate::theme::mix(t.tx4, t.bg2, 0.35)
    } else if on {
        t.bg
    } else {
        t.tx3
    };
    let track_base = if disabled {
        t.line
    } else if on {
        t.ac_track
    } else {
        t.line2
    };
    let knob = container(Space::with_width(Length::Fixed(h - 4.0)))
        .width(Length::Fixed(h - 4.0))
        .height(Length::Fixed(h - 4.0))
        .style(move |_| container::Style {
            background: Some(knob_color.into()),
            border: Border {
                radius: 999.0.into(),
                ..Default::default()
            },
            ..Default::default()
        });
    let inner = if on {
        row![Space::with_width(Length::Fill), knob]
    } else {
        row![knob, Space::with_width(Length::Fill)]
    };
    button(
        container(inner)
            .width(Length::Fixed(w))
            .height(Length::Fixed(h))
            .padding(2.0),
    )
    .on_press_maybe(msg)
    .style(move |_, status| {
        let bg = match status {
            button::Status::Disabled => t.line,
            button::Status::Hovered => crate::theme::mix(track_base, t.tx, 0.14),
            button::Status::Pressed => crate::theme::mix(track_base, t.bg, 0.14),
            button::Status::Active => track_base,
        };
        button::Style {
            background: Some(bg.into()),
            text_color: t.tx,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 999.0.into(),
            },
            ..Default::default()
        }
    })
    .padding(0)
    .into()
}

pub fn hint<'a>(t: Tokens, u: f32, text_value: &'a str) -> Element<'a, crate::Msg> {
    text(text_value).size(body_px(11.5, u)).color(t.tx3).into()
}

/// 4px 细浮层滚动条：完全透明轨、胶囊圆角滑块，静止低存在感、悬停/拖拽清晰提亮。
pub fn scroll_style(
    t: Tokens,
) -> impl Fn(&iced::Theme, iced::widget::scrollable::Status) -> iced::widget::scrollable::Style {
    move |_, status| {
        use iced::widget::scrollable;
        let color = match status {
            scrollable::Status::Dragged { .. } => Color { a: 0.85, ..t.tx2 },
            scrollable::Status::Hovered {
                is_vertical_scrollbar_hovered: true,
                ..
            }
            | scrollable::Status::Hovered {
                is_horizontal_scrollbar_hovered: true,
                ..
            } => Color { a: 0.68, ..t.tx2 },
            scrollable::Status::Hovered { .. } => Color { a: 0.36, ..t.tx3 },
            scrollable::Status::Active => Color { a: 0.18, ..t.tx3 },
        };
        let rail = scrollable::Rail {
            background: None,
            border: Border::default(),
            scroller: scrollable::Scroller {
                color,
                border: Border {
                    radius: 999.0.into(),
                    ..Default::default()
                },
            },
        };
        scrollable::Style {
            container: container::Style::default(),
            vertical_rail: rail,
            horizontal_rail: rail,
            gap: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::DARK;

    #[test]
    fn dot_styles_distinguish_off_and_stale_by_shape_not_only_color() {
        let ok = dot_style(DARK, DotKind::Ok);
        let off = dot_style(DARK, DotKind::Off);
        let stale = dot_style(DARK, DotKind::Stale);
        assert_eq!(ok.border.width, 0.0);
        assert!(off.border.width > 1.0 && off.border.radius.top_left > 100.0);
        assert!(stale.border.width > 1.0 && stale.border.radius.top_left < 4.0);
        assert_ne!(off.border.radius.top_left, stale.border.radius.top_left);
    }
}
