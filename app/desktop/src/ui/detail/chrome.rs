//! 详情弹层外框：顶栏、42px 大数字、副标题、未配置空态引导与底栏样式（从 `ui/detail/mod.rs` 拆出）。

use iced::widget::{button, column, container, row, Space};
use iced::{Alignment, Border, Element, Length};
use tokenscope_core::fetch::ChannelView;
use tokenscope_core::providers::Kind;

use super::antigravity;
use crate::logos;
use crate::theme::{self, body_px, num, px, text_btn, txt as text, Tokens};
use crate::ui::fmt;
use crate::Msg;

pub(super) fn kind_caption(kind: Kind) -> &'static str {
    match kind {
        Kind::Points => "积分 · 逐笔到期",
        Kind::Percent => "配额 · 按窗口恢复",
        Kind::Amount => "余额 · 本地快照推算消耗",
    }
}

pub(super) fn hero<'a>(t: Tokens, u: f32, c: &'a ChannelView, show_used: bool) -> Element<'a, Msg> {
    if antigravity::hide_hero(c) {
        return Space::with_height(0).into();
    }
    let size = px(theme::size::DETAIL_NUM, u);
    if c.id == "google-cloud" {
        let (text_value, color) = if !c.has_key {
            ("——".to_string(), t.tx3)
        } else {
            match c.remaining {
                Some(rem) => (fmt::money(Some(rem), &c.unit), t.tx),
                None => ("——".to_string(), t.tx3),
            }
        };
        let color = if c.stale && c.has_key { t.tx3 } else { color };
        return container(num(text_value, size).color(color))
            .padding([2, 0])
            .width(Length::Fill)
            .into();
    }
    let (value, unit, unit_before, color) = if !c.has_key {
        ("——".to_string(), String::new(), false, t.tx3)
    } else {
        match (c.kind, c.remaining) {
            (_, None) => ("——".to_string(), String::new(), false, t.tx3),
            (Kind::Percent, Some(rem)) => {
                let base = c
                    .windows
                    .iter()
                    .find(|w| w.main)
                    .or_else(|| c.windows.first())
                    .map(|w| w.remain_percent)
                    .unwrap_or(rem);
                let value = format!("{:.1}", fmt::pct(base, show_used));
                (value, "%".to_string(), false, t.tx)
            }
            (Kind::Points, Some(rem)) => (fmt::points(rem), "积分".to_string(), false, t.tx),
            (Kind::Amount, Some(rem)) => {
                let prefix = fmt::cur_sign(&c.unit);
                let full = fmt::money(Some(rem), &c.unit);
                let value = full
                    .strip_prefix(prefix.as_str())
                    .unwrap_or(full.as_str())
                    .to_string();
                (value, prefix.trim().to_string(), true, t.tx)
            }
        }
    };
    let color = if c.stale && c.has_key { t.tx3 } else { color };
    let number = theme::semibold(value, size).color(color);
    let mut line = if unit_before {
        row![
            theme::txt(unit.clone()).size(body_px(13.0, u)).color(t.tx2),
            number
        ]
    } else {
        row![number]
    };
    if !unit_before && !unit.is_empty() {
        line = line.push(theme::txt(unit).size(body_px(13.0, u)).color(t.tx2));
    }
    container(line.spacing(4).align_y(Alignment::End))
        .padding([2, 0])
        .width(Length::Fill)
        .into()
}

pub(crate) fn caption_text(c: &ChannelView) -> String {
    let mut parts: Vec<String> = Vec::new();
    if c.id == "google-cloud" {
        parts.push("Google Cloud 剩余赠金".into());
    } else {
        parts.push(kind_caption(c.kind).into());
    }
    let stale_or_bad = c.stale || (!c.valid && c.has_key);
    if stale_or_bad {
        let retrying = c.recovery.as_ref().is_some_and(|r| r.phase == "retrying");
        if retrying {
            parts.push("更新中 · 保留上次快照".into());
        } else if c.stale {
            parts.push("保留上次快照".into());
        } else {
            parts.push("暂时无法更新".into());
        }
    }
    if c.updated_at > 0 && (c.valid || c.stale) {
        parts.push(format!(
            "上次成功更新于 {}",
            fmt::exact_local_time(c.updated_at)
        ));
    }
    if let Some(rec) = &c.recovery {
        if rec.attempts > 0 {
            parts.push(format!("已尝试 {} 次", rec.attempts));
        }
    }
    parts.join(" · ")
}

pub(super) fn caption<'a>(t: Tokens, u: f32, c: &'a ChannelView) -> Element<'a, Msg> {
    text(caption_text(c))
        .size(body_px(10.5, u))
        .color(t.tx3)
        .into()
}

/// 统一错误横幅：置于大数字下方，替代在 caption / notes / google_cloud / antigravity 重复报错。
pub(super) fn error_banner<'a>(t: Tokens, u: f32, c: &'a ChannelView) -> Element<'a, Msg> {
    if !c.has_key || (c.valid && !c.stale) {
        return Space::with_height(0).into();
    }
    let Some(err) = c.error.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
        return Space::with_height(0).into();
    };
    let head = if c.stale {
        "最近一次刷新失败（下方沿用上次快照）"
    } else {
        "取数失败"
    };
    container(
        column![
            text(head).size(body_px(10.5, u)).color(t.bad),
            text(err).size(body_px(11.0, u)).color(t.tx2),
        ]
        .spacing(2),
    )
    .padding([7, 10])
    .width(Length::Fill)
    .style(move |_| container::Style {
        background: Some(t.bg3.into()),
        border: Border {
            color: theme::mix(t.line, t.bad, 0.55),
            width: 1.0,
            radius: 8.0.into(),
        },
        ..Default::default()
    })
    .into()
}

/// 仅 `!has_key || (!valid && !stale)` 时置灰，`stale` 快照图标保持高亮。
pub(crate) fn icon_lit(c: &ChannelView) -> bool {
    c.has_key && (c.valid || c.stale)
}

fn header<'a>(t: Tokens, u: f32, c: &'a ChannelView) -> Element<'a, Msg> {
    let sub = if c.auth_label.trim().is_empty() {
        kind_caption(c.kind).to_string()
    } else {
        c.auth_label.clone()
    };
    let no_wrap = iced::widget::text::Wrapping::None;
    row![
        logos::channel_logo(
            t,
            &c.id,
            &c.short,
            &c.name,
            &c.color,
            px(30.0, u),
            icon_lit(c),
        ),
        column![
            text(fmt::ellipsis(&c.name, 22))
                .size(body_px(15.0, u))
                .color(t.tx)
                .wrapping(no_wrap),
            text(fmt::ellipsis(&sub, 28))
                .size(body_px(12.0, u))
                .color(t.tx3)
                .wrapping(no_wrap),
        ]
        .spacing(1)
        .width(Length::Fill),
        button(text("×").size(body_px(18.0, u)).color(t.tx2))
            .on_press(Msg::CloseDetail)
            .style(text_btn(t))
            .padding([2, 8]),
    ]
    .spacing(px(8.0, u))
    .align_y(Alignment::Center)
    .into()
}

pub(crate) fn no_key_hint(c: &ChannelView) -> String {
    match c.auth_source.as_str() {
        "web" => format!(
            "读不到桌面端登录态；请在渠道设置里登录 {} 网页账号。",
            c.name
        ),
        "app" => format!(
            "未检测到 {} 登录态。打开客户端登录后刷新；挂件只读凭据，不会改写或续期。",
            c.name
        ),
        _ => "未配置密钥，当前没有数据。密钥保存在 Windows 凭据管理器。".into(),
    }
}

pub(super) fn no_key_card<'a>(t: Tokens, u: f32, c: &'a ChannelView) -> Element<'a, Msg> {
    container(
        column![
            text(no_key_hint(c)).size(body_px(11.0, u)).color(t.tx2),
            text("点击底部「设置与管理」即可完成配置或登录。")
                .size(body_px(10.0, u))
                .color(t.tx4),
        ]
        .spacing(4),
    )
    .padding([10, 12])
    .width(Length::Fill)
    .style(move |_| theme::card_style(t))
    .into()
}

fn divider<'a>(t: Tokens) -> Element<'a, Msg> {
    container(Space::with_height(Length::Fixed(1.0)))
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(t.line.into()),
            ..Default::default()
        })
        .into()
}

pub(super) fn header_layer<'a>(t: Tokens, u: f32, c: &'a ChannelView) -> Element<'a, Msg> {
    column![
        container(header(t, u, c))
            .width(Length::Fill)
            .padding(iced::Padding {
                top: px(14.0, u),
                right: px(20.0, u),
                bottom: px(12.0, u),
                left: px(20.0, u),
            })
            .style(move |_| container::Style {
                background: Some(t.bg.into()),
                border: Border {
                    color: t.line,
                    width: 0.0,
                    radius: iced::border::Radius {
                        top_left: 16.0,
                        top_right: 16.0,
                        bottom_right: 0.0,
                        bottom_left: 0.0,
                    },
                },
                ..Default::default()
            }),
        divider(t),
    ]
    .width(Length::Fill)
    .into()
}

pub(super) fn actions_layer<'a>(
    t: Tokens,
    u: f32,
    actions: Element<'a, Msg>,
) -> Element<'a, Msg> {
    column![
        divider(t),
        container(actions)
            .width(Length::Fill)
            .padding(iced::Padding {
                top: px(8.0, u),
                right: px(20.0, u),
                bottom: px(10.0, u),
                left: px(20.0, u),
            })
            .style(move |_| container::Style {
                background: Some(t.bg.into()),
                ..Default::default()
            }),
    ]
    .width(Length::Fill)
    .into()
}

pub(super) fn sheet_style(t: Tokens) -> container::Style {
    let light = t.bg.r > 0.5;
    container::Style {
        background: Some(t.bg.into()),
        border: Border {
            color: theme::mix(t.line2, t.ac, if light { 0.16 } else { 0.24 }),
            width: 1.0,
            radius: iced::border::Radius {
                top_left: 16.0,
                top_right: 16.0,
                bottom_right: 0.0,
                bottom_left: 0.0,
            },
        },
        ..Default::default()
    }
}

pub(crate) fn refresh_button_label(c: &ChannelView, refreshing: bool) -> &'static str {
    if refreshing {
        "刷新中…"
    } else if antigravity::is_antigravity(&c.id) {
        "刷新当前登录账号"
    } else if c.valid {
        "刷新数据"
    } else {
        "重试连接"
    }
}
