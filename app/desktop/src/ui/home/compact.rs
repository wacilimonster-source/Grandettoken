//! 紧凑条（46px 横向 chip 流，签到芯片、自尾向前降级、可点击 +N 与空态提示）。

use iced::widget::{button, container, mouse_area, row, Space};
use iced::{Alignment, Element, Length};
use tokenscope_core::config::Config;
use tokenscope_core::fetch::ChannelView;
use tokenscope_core::view::{HomeCheckin, HomeView, ViewState};

use crate::logos;
use crate::theme::{self, body_px, num, px, text_btn, txt as text, Tokens};
use crate::ui::home::cards::{dot_kind, main_text};
use crate::ui::home::{metrics, row_for};
use crate::ui::manage::ManageTab;
use crate::ui::widgets::DotKind;
use crate::Msg;

pub struct Chip {
    pub id: String,
    pub name: String,
    pub short: String,
    pub color: String,
    pub valid_key: bool,
    pub stale: bool,
    pub value: String,
    pub tone: u8,
    pub state: ViewState,
    pub dot: DotKind,
}

pub fn visible_channels<'a>(
    channels: &'a [ChannelView],
    expiry_only: bool,
    now: i64,
) -> Vec<&'a ChannelView> {
    channels
        .iter()
        .filter(|c| c.has_key && !c.hidden)
        .filter(|c| !expiry_only || metrics::matches_expiry_filter(c, now, 7))
        .collect()
}

fn ordered_visible<'a>(
    channels: &'a [ChannelView],
    home: Option<&HomeView>,
    expiry_only: bool,
    now: i64,
) -> Vec<&'a ChannelView> {
    let visible = visible_channels(channels, expiry_only, now);
    let Some(home) = home else {
        return visible;
    };
    let mut out = Vec::with_capacity(visible.len());
    for id in &home.order {
        if let Some(c) = visible.iter().find(|c| &c.id == id) {
            out.push(*c);
        }
    }
    for c in &visible {
        if !out.iter().any(|x| x.id == c.id) {
            out.push(*c);
        }
    }
    out
}

pub(crate) fn chips_of(
    channels: &[ChannelView],
    home: Option<&HomeView>,
    cfg: &Config,
    now: i64,
    expiry_only: bool,
) -> Vec<Chip> {
    ordered_visible(channels, home, expiry_only, now)
        .into_iter()
        .map(|c| {
            let r = row_for(home, cfg, c, now);
            Chip {
                id: c.id.clone(),
                name: c.name.clone(),
                short: c.short.clone(),
                color: c.color.clone(),
                valid_key: c.has_key && c.valid,
                stale: c.stale || r.state == ViewState::Stale,
                value: main_text(c, cfg),
                tone: match r.tone {
                    tokenscope_core::view::Tone::Ok => 0,
                    tokenscope_core::view::Tone::Warn => 1,
                    tokenscope_core::view::Tone::Bad => 2,
                    tokenscope_core::view::Tone::Off => 3,
                },
                state: r.state,
                dot: dot_kind(c, &r),
            }
        })
        .collect()
}

fn short_name_width(u: f32) -> f32 {
    // 简称保留两个汉字；按正文最小字号留宽，不能只缩放固定的几何值。
    (2.0 * body_px(10.0, u)).ceil()
}

/// 文字宽度的上界，按字宽分档（西文取 Segoe UI 各类字形里最宽的一档）：
/// 汉字、全角标点、破折号、几何图形（▲ ● ✓）和 `+` 按一个字宽；其余西文见下表，认不出的字也按一个字宽。
/// 只给宽度预算用：预算宁可多留，少留会把紧凑条右端的按钮挤成零宽。
pub(crate) fn text_upper(s: &str, font: f32) -> f32 {
    s.chars()
        .map(|ch| {
            let em = match ch {
                'W' | 'M' | 'w' | 'm' | '@' => 0.95,
                'I' | 'l' | 'j' | 'i' | 't' | 'f' | 'r' => 0.40,
                'A'..='Z' => 0.72,
                'a'..='z' => 0.58,
                '0'..='9' => 0.58,
                '%' => 0.90,
                '~' | '*' | '^' | '?' | '#' | '&' | '$' | '=' => 0.72,
                '-' | '/' | '(' | ')' | '[' | ']' | '{' | '}' | '"' | '\'' | '`' | '_' => 0.48,
                ' ' => 0.30,
                '.' | ',' | ':' | ';' | '!' | '|' | '·' => 0.28,
                _ => 1.00,
            };
            em * font
        })
        .sum()
}

/// 右端两个按钮（展开 ▲、收成胶囊 ●）连同各自内边距、行内三段间距、容器左右内边距的预留宽度。
pub(crate) fn control_reserve(u: f32) -> f32 {
    body_px(11.0, u) + body_px(9.0, u) + px(45.0, u)
}

/// 签到芯片的文案（完成时带勾）。
fn checkin_label(ck: &HomeCheckin) -> String {
    format!(
        "{}{}/{}",
        if ck.done >= ck.total { "✓ " } else { "" },
        ck.done,
        ck.total
    )
}

fn checkin_chip_reserve(home: Option<&HomeView>, u: f32) -> f32 {
    let Some(ck) = home
        .and_then(|h| h.checkin.as_ref())
        .filter(|c| c.total > 0)
    else {
        return 0.0;
    };
    // 按钮内边距 6u×2、与后面芯片的间距 5u。
    text_upper(&checkin_label(ck), body_px(10.5, u)) + px(17.0, u)
}

pub(crate) fn chip_width(chip: &Chip, level: u8, u: f32) -> f32 {
    let (label_width, logo) = match level {
        0 => (text_upper(&chip.name, body_px(10.0, u)), 0.0),
        1 => (short_name_width(u), 0.0),
        _ => (0.0, px(14.0, u)),
    };
    let value = if chip.stale && chip.value != "——" {
        format!("~{}", chip.value)
    } else {
        chip.value.clone()
    };
    // 按钮内边距 7u×2、名称 / 图标、数值、状态圆点之间的两段间距 4u×2、6u 的状态圆点。
    px(28.0, u) + logo + label_width + text_upper(&value, px(12.0, u))
}

/// `+N` 折叠标记的预留宽度：文字上界加按钮内边距 6u×2。
pub(crate) fn overflow_text_width(overflow: usize, u: f32) -> f32 {
    text_upper(&format!("+{overflow}"), body_px(11.0, u)) + px(12.0, u)
}

/// 自尾向前逐个降级（保留第 0 项全名），实在放不下才尾部收进 `+N`（对齐 `app-view.js:678-702`）。
pub fn plan(
    channels: &[ChannelView],
    home: Option<&HomeView>,
    cfg: &Config,
    now: i64,
    expiry_only: bool,
    max_width: f32,
    u: f32,
) -> (Vec<(Chip, u8)>, usize) {
    let chips = chips_of(channels, home, cfg, now, expiry_only);
    if chips.is_empty() {
        return (Vec::new(), 0);
    }
    let gap = px(5.0, u);
    let checkin = checkin_chip_reserve(home, u);
    let control = control_reserve(u) + checkin + if checkin > 0.0 { gap } else { 0.0 };
    let usable = (max_width - control).max(px(60.0, u));
    let mut levels = vec![0u8; chips.len()];
    let mut hidden = 0usize;

    let total_width = |levels: &[u8], hidden: usize| -> f32 {
        let shown = chips.len().saturating_sub(hidden);
        if shown == 0 {
            return 0.0;
        }
        let gaps = (shown.saturating_sub(1) + usize::from(hidden > 0)) as f32 * gap;
        let more = if hidden > 0 {
            overflow_text_width(hidden, u)
        } else {
            0.0
        };
        let sum: f32 = chips
            .iter()
            .take(shown)
            .enumerate()
            .map(|(i, c)| chip_width(c, levels[i], u))
            .sum();
        sum + gaps + more
    };

    // 阶段 ①：从尾部向第 1 项降级到简称（保留第 0 项全名）。
    for from_to in [(0u8, 1u8), (1u8, 2u8)] {
        let (from, to) = from_to;
        while total_width(&levels, hidden) > usable {
            let Some(idx) = (1..chips.len().saturating_sub(hidden))
                .rev()
                .find(|&i| levels[i] == from)
            else {
                break;
            };
            levels[idx] = to;
        }
    }
    // 阶段 ②：尾部收进 `+N`；若只剩第 0 项仍超宽，再降第 0 项。
    while chips.len().saturating_sub(hidden) > 1 && total_width(&levels, hidden) > usable {
        hidden += 1;
    }
    while levels[0] < 2 && total_width(&levels, hidden) > usable {
        levels[0] += 1;
    }

    let fit = chips.len().saturating_sub(hidden).max(1);
    let overflow = chips.len().saturating_sub(fit);
    (chips.into_iter().zip(levels).take(fit).collect(), overflow)
}

pub fn desired_width(
    channels: &[ChannelView],
    home: Option<&HomeView>,
    cfg: &Config,
    now: i64,
    expiry_only: bool,
    u: f32,
) -> f32 {
    let chips = chips_of(channels, home, cfg, now, expiry_only);
    let ck_w = checkin_chip_reserve(home, u);
    if chips.is_empty() {
        return (px(180.0, u) + ck_w).clamp(px(220.0, u), px(580.0, u));
    }
    let widths: f32 = chips.iter().map(|c| chip_width(c, 1, u)).sum::<f32>()
        + px(5.0, u) * (chips.len().saturating_sub(1)) as f32
        + control_reserve(u)
        + ck_w
        + if ck_w > 0.0 { px(5.0, u) } else { 0.0 };
    widths.clamp(px(220.0, u), px(580.0, u))
}

pub fn empty_label(channels: &[ChannelView]) -> &'static str {
    if channels.is_empty() {
        "正在取数…"
    } else if channels.iter().any(|c| c.hidden) {
        "渠道已全部隐藏"
    } else {
        "未配置渠道"
    }
}

pub fn view<'a>(
    t: Tokens,
    u: f32,
    channels: &'a [ChannelView],
    home: Option<&'a HomeView>,
    cfg: &'a Config,
    now: i64,
    expiry_only: bool,
    max_width: f32,
) -> Element<'a, Msg> {
    let (chips, overflow) = plan(channels, home, cfg, now, expiry_only, max_width, u);
    let mut chips_row = row![].spacing(px(5.0, u)).align_y(Alignment::Center);

    if let Some(ck) = home
        .and_then(|h| h.checkin.as_ref())
        .filter(|c| c.total > 0)
    {
        let done_all = ck.done >= ck.total;
        chips_row = chips_row.push(
            button(
                text(checkin_label(ck))
                    .size(body_px(10.5, u))
                    .color(if done_all { t.ok } else { t.tx2 }),
            )
            .on_press(Msg::OpenManageTab(ManageTab::Checkin))
            .style(theme::chip_btn_style(t, false))
            .padding([3, 6]),
        );
    }

    if chips.is_empty() {
        chips_row = chips_row.push(
            text(empty_label(channels))
                .size(body_px(11.5, u))
                .color(t.tx3),
        );
    }

    for (chip, level) in chips {
        let color = if chip.stale {
            t.tx3
        } else {
            match chip.tone {
                1 => t.warn,
                2 => t.bad,
                3 => t.tx3,
                _ => t.tx,
            }
        };
        let dot_el = crate::ui::widgets::dot(t, chip.dot, u);
        let label = if level == 0 {
            chip.name.clone()
        } else {
            logos::short_label(&chip.short, &chip.name)
        };
        let chip_label: Element<'a, Msg> =
            if level == 0 {
                text(label)
                    .size(body_px(10.0, u))
                    .color(if chip.state == ViewState::NoKey {
                        t.tx4
                    } else {
                        t.tx2
                    })
                    .into()
            } else if level == 1 {
                container(text(label).size(body_px(10.0, u)).color(
                    if chip.state == ViewState::NoKey {
                        t.tx4
                    } else {
                        t.tx2
                    },
                ))
                .center_x(Length::Fixed(short_name_width(u)))
                .into()
            } else {
                logos::channel_logo(
                    t,
                    &chip.id,
                    &chip.short,
                    &chip.name,
                    &chip.color,
                    px(14.0, u),
                    chip.valid_key,
                )
            };
        let value_display = if chip.stale && chip.value != "——" {
            format!("~{}", chip.value)
        } else {
            chip.value.clone()
        };
        let chip_button = button(
            row![
                chip_label,
                num(value_display, px(12.0, u)).color(color),
                dot_el,
            ]
            .spacing(px(4.0, u))
            .align_y(Alignment::Center),
        )
        .on_press(Msg::OpenDetail(chip.id.clone()))
        .style(theme::chip_btn_style(t, false))
        .padding([3, 7]);
        chips_row = chips_row.push(chip_button);
    }
    if overflow > 0 {
        chips_row = chips_row.push(
            button(
                text(format!("+{overflow}"))
                    .size(body_px(11.0, u))
                    .color(t.tx2),
            )
            .on_press(Msg::SwitchForm(crate::window_form::WindowForm::Panel))
            .style(theme::chip_btn_style(t, false))
            .padding([3, 6]),
        );
    }
    let expand = button(text("▲").size(body_px(11.0, u)).color(t.tx2))
        .on_press(Msg::SwitchForm(crate::window_form::WindowForm::Panel))
        .style(text_btn(t))
        .padding([3, 5]);
    let to_pill = button(text("●").size(body_px(9.0, u)).color(t.tx2))
        .on_press(Msg::SwitchForm(crate::window_form::WindowForm::Pill))
        .style(text_btn(t))
        .padding([3, 5]);
    container(
        row![
            chips_row,
            mouse_area(
                container(Space::with_width(Length::Fill))
                    .width(Length::Fill)
                    .height(Length::Fill),
            )
            .on_press(Msg::DragWindow),
            expand,
            to_pill
        ]
        .spacing(px(3.0, u))
        .align_y(Alignment::Center),
    )
    .padding([px(4.0, u), px(8.0, u)])
    .width(Length::Fill)
    .height(Length::Fixed(px(46.0, u)))
    .style(move |_| container::Style {
        background: Some(t.bg2.into()),
        border: iced::Border {
            color: t.line,
            width: 1.0,
            radius: 10.0.into(),
        },
        ..Default::default()
    })
    .into()
}
