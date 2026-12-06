//! Codex 重置卡逐张明细组件（入口卡前 3 张摘要 + 计划页全量升序列表，对齐 `codex-reset.js`）。

use iced::widget::{column, container, row, Space};
use iced::{Alignment, Border, Element, Length};
use tokenscope_core::codex::ResetCredit;
use tokenscope_core::fetch::ChannelView;

use crate::theme::{self, body_px, txt as text, Tokens};
use crate::ui::fmt;
use crate::Msg;

pub fn card_count_text(c: &ChannelView) -> String {
    let Some(r) = &c.reset_credits else {
        return "卡数未知".into();
    };
    match r.available_count {
        Some(n) => format!("{n} 张可用"),
        None => match &r.credits {
            Some(list) => format!("{} 张（推导）", list.len()),
            None => "卡数未知".into(),
        },
    }
}

pub fn earliest_expiry_text(c: &ChannelView, now: i64) -> String {
    let Some(list) = c.reset_credits.as_ref().and_then(|r| r.credits.as_ref()) else {
        return String::new();
    };
    let earliest = list
        .iter()
        .filter_map(|card| card.expires_at)
        .filter(|at| *at > now)
        .min();
    earliest
        .map(|at| format!("最早 {} 到期", fmt::local_mmdd(at)))
        .unwrap_or_default()
}

pub(crate) fn sorted_cards(c: &ChannelView) -> Vec<&ResetCredit> {
    let mut list: Vec<&ResetCredit> = c
        .reset_credits
        .as_ref()
        .and_then(|r| r.credits.as_ref())
        .map(|v| v.iter().collect())
        .unwrap_or_default();
    list.sort_by_key(|card| card.expires_at.unwrap_or(i64::MAX));
    list
}

fn tag<'a>(u: f32, label: &'static str, color: iced::Color) -> Element<'a, Msg> {
    container(text(label).size(body_px(9.0, u)).color(color))
        .padding([1, 5])
        .style(move |_| container::Style {
            border: Border {
                color,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        })
        .into()
}

pub fn cards_rows<'a>(
    t: Tokens,
    u: f32,
    c: &'a ChannelView,
    sub_end: Option<i64>,
    now: i64,
    limit: Option<usize>,
) -> Element<'a, Msg> {
    let list = sorted_cards(c);
    if list.is_empty() {
        let empty = c
            .reset_credits
            .as_ref()
            .and_then(|r| r.error.clone())
            .unwrap_or_else(|| "接口未返回逐张到期明细".into());
        return text(empty).size(body_px(10.5, u)).color(t.tx3).into();
    }
    let total = list.len();
    let shown: Vec<&ResetCredit> = match limit {
        Some(n) => list.into_iter().take(n).collect(),
        None => list,
    };
    let first_valid_idx = shown
        .iter()
        .position(|card| card.expires_at.is_some_and(|at| at > now));

    let mut col = column![].spacing(4);
    for (i, card) in shown.iter().enumerate() {
        let title = if card.title.trim().is_empty() {
            "额度重置卡"
        } else {
            card.title.as_str()
        };
        let expired = card.expires_at.is_some_and(|at| at <= now);
        let after_sub = match (card.expires_at, sub_end) {
            (Some(at), Some(sub)) => at > sub,
            _ => false,
        };
        let is_earliest = first_valid_idx == Some(i) && card.expires_at.is_some();
        let date_label = match card.expires_at {
            Some(at) => format!("{} {} 到期", fmt::local_mmdd(at), fmt::local_hhmm(at)),
            None => "到期日未知".into(),
        };

        let mut badges = row![].spacing(4).align_y(Alignment::Center);
        if expired {
            badges = badges.push(tag(u, "已过期", t.bad));
        }
        if after_sub {
            badges = badges.push(tag(u, "比订阅晚", t.warn));
        }
        if is_earliest {
            badges = badges.push(tag(u, "最早到期", t.ac));
        }

        let mut line = column![row![
            text(title)
                .size(body_px(11.0, u))
                .color(if expired { t.tx3 } else { t.tx })
                .width(Length::Fill),
            text(date_label).size(body_px(10.5, u)).color(t.tx3),
        ]
        .spacing(6)
        .align_y(Alignment::Center)]
        .spacing(2);
        if expired || after_sub || is_earliest {
            line = line.push(badges);
        }
        col = col.push(
            container(line)
                .padding([4, 6])
                .width(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(t.bg3.into()),
                    border: Border {
                        color: t.line,
                        width: 1.0,
                        radius: 6.0.into(),
                    },
                    ..Default::default()
                }),
        );
    }
    if let Some(n) = limit {
        if total > n {
            col = col.push(
                text(format!("还有 {} 张，在「计划」页看全部", total - n))
                    .size(body_px(10.0, u))
                    .color(t.tx3),
            );
        }
    }
    col.into()
}

pub fn compact_cards_section<'a>(
    t: Tokens,
    u: f32,
    c: &'a ChannelView,
    sub_end: Option<i64>,
    now: i64,
) -> Element<'a, Msg> {
    let earliest = earliest_expiry_text(c, now);
    let mut col = column![
        row![
            text(format!("重置卡明细 · {}", card_count_text(c)))
                .size(body_px(10.5, u))
                .color(t.tx2),
            Space::with_width(Length::Fill),
            text(earliest).size(body_px(10.0, u)).color(t.tx3),
        ]
        .align_y(Alignment::Center),
        cards_rows(t, u, c, sub_end, now, Some(3)),
    ]
    .spacing(5);

    if let Some(r) = &c.reset_credits {
        if let Some(err) = &r.error {
            col = col.push(text(err).size(body_px(10.0, u)).color(t.bad));
        }
        if let Some(at) = r.last_redeemed_at.filter(|at| *at > 0) {
            col = col.push(
                text(format!(
                    "最近用卡重置 {} {}",
                    fmt::local_mmdd(at),
                    fmt::local_hhmm(at)
                ))
                .size(body_px(10.0, u))
                .color(t.tx3),
            );
        }
        let updated = if r.updated_at > 0 {
            let snap = if c.stale || !c.valid || r.error.is_some() {
                " · 上次快照"
            } else {
                ""
            };
            format!(
                "查询于 {} {}{snap}",
                fmt::local_mmdd(r.updated_at),
                fmt::local_hhmm(r.updated_at)
            )
        } else {
            String::new()
        };
        col = col.push(
            row![
                text(updated).size(body_px(9.5, u)).color(t.tx4),
                Space::with_width(Length::Fill),
                text("只看周额度 · 不自动兑换").size(body_px(9.5, u)).color(t.tx4),
            ]
            .align_y(Alignment::Center),
        );
    }

    container(col)
        .padding([8, 10])
        .width(Length::Fill)
        .style(move |_| theme::card_style(t))
        .into()
}
