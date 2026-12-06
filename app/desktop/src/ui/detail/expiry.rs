//! 积分逐笔到期（完整年份 `YYYY-MM-DD HH:MM`、7 天加黄边界、过滤后求和）。

use iced::widget::{button, column, container, row, Space};
use iced::{Alignment, Border, Element, Length};
use tokenscope_core::fetch::ChannelView;

pub use super::expiry_labels::pack_label_zh;
pub(crate) use super::expiry_qoder::account_state;
pub use super::expiry_qoder::{qoder_login_bar, qoder_notice};
#[cfg(test)]
pub(crate) use super::expiry_qoder::AccountExpiryView;
use super::expiry_qoder::{account_card, is_qoder};
use crate::detail_state::{DetailMsg, DetailState};
use crate::theme::{self, body_px, num, px, text_btn, txt as text, Tokens};
use crate::ui::fmt;
use crate::ui::widgets::hint;
use crate::Msg;

pub(super) const SOURCE_ZH: &[(&str, &str)] = &[
    ("BONUS", "赠送积分包"),
    ("PURCHASED", "购买积分包"),
    ("REFUND", "退款积分包"),
    ("TRIAL", "试用积分包"),
];

pub(super) const WORD_ZH: &[(&str, &str)] = &[
    ("BONUS", "赠送"),
    ("PURCHASED", "购买"),
    ("PURCHASE", "购买"),
    ("REFUND", "退款"),
    ("TRIAL", "试用"),
    ("GIFT", "赠送"),
    ("REWARD", "奖励"),
    ("COMPENSATION", "补偿"),
    ("SUBSCRIPTION", "订阅"),
    ("ADDON", "加量"),
    ("ADD", "加量"),
    ("CHECKIN", "签到"),
    ("SIGNIN", "签到"),
    ("DAILY", "每日"),
    ("FREE", "免费"),
    ("CAMPAIGN", "活动"),
    ("ACTIVITY", "活动"),
    ("INVITE", "邀请"),
    ("REFERRAL", "邀请"),
    ("MONTHLY", "月度"),
    ("YEARLY", "年度"),
    ("ANNUAL", "年度"),
    ("PRO", "Pro"),
];

pub(super) const STRUCT_WORDS: &[&str] = &[
    "RESOURCE", "PACKAGE", "SOURCE", "TYPE", "CODE", "QUOTA", "CREDIT", "CREDITS", "POINT",
    "POINTS", "VALUE", "AMOUNT", "ID", "KEY",
];

fn card<'a, M: 'a>(t: Tokens, body: Element<'a, M>) -> Element<'a, M> {
    container(body)
        .padding([10, 12])
        .width(Length::Fill)
        .style(move |_| theme::card_style(t))
        .into()
}

fn entry_row<'a>(
    t: Tokens,
    u: f32,
    at: i64,
    amount: f64,
    label: String,
    now: i64,
) -> Element<'a, Msg> {
    let past = at <= now;
    let urgent = !past && at - now <= 7 * 86_400;
    let color = if past {
        t.tx4
    } else if urgent {
        t.warn
    } else {
        t.tx
    };
    container(
        row![
            column![
                text(format!("{} {}", fmt::local_ymd(at), fmt::local_hhmm(at)))
                    .size(body_px(11.5, u))
                    .color(color),
                text(label).size(body_px(10.5, u)).color(t.tx3),
            ]
            .spacing(1)
            .width(Length::Fill),
            column![
                num(format!("{} 分", fmt::points(amount)), px(12.0, u)).color(color),
                text(if past {
                    "已到期,待刷新".to_string()
                } else {
                    fmt::expiry_relative(at, now)
                })
                .size(body_px(10.0, u))
                .color(t.tx3),
            ]
            .spacing(1)
            .align_x(iced::alignment::Horizontal::Right),
        ]
        .align_y(Alignment::Center),
    )
    .padding([5, 0])
    .width(Length::Fill)
    .style(move |_| container::Style {
        border: Border {
            color: theme::mix(t.line, t.bg, 0.5),
            width: 0.0,
            radius: 0.0.into(),
        },
        ..Default::default()
    })
    .into()
}

pub fn points_section<'a>(
    t: Tokens,
    u: f32,
    c: &'a ChannelView,
    state: &DetailState,
    now: i64,
) -> Element<'a, Msg> {
    let qoder = is_qoder(&c.id);
    let mut col = column![].spacing(6);
    if qoder {
        col = col.push(account_card(t, u, c, now));
    }
    let all: Vec<&tokenscope_core::providers::Expiring> = c
        .expiring
        .iter()
        .filter(|e| e.at > 0 && e.amount.is_finite())
        .collect();
    let mut upcoming: Vec<&tokenscope_core::providers::Expiring> =
        all.iter().copied().filter(|e| e.at > now).collect();
    let mut past: Vec<&tokenscope_core::providers::Expiring> =
        all.iter().copied().filter(|e| e.at <= now).collect();
    upcoming.sort_by_key(|e| e.at);
    past.sort_by_key(|e| -e.at);

    if upcoming.is_empty() && past.is_empty() {
        let unknown = !c.expiry_complete;
        if qoder {
            col = col.push(card(
                t,
                row![
                    column![
                        text("逐笔积分到期").size(body_px(11.5, u)).color(t.tx),
                        text(if unknown {
                            "当前未获取逐笔明细"
                        } else {
                            "当前剩余积分没有已知到期日"
                        })
                        .size(body_px(10.5, u))
                        .color(t.tx3),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                    text(if unknown { "未知" } else { "无记录" })
                        .size(body_px(10.5, u))
                        .color(t.tx3),
                ]
                .align_y(Alignment::Center)
                .into(),
            ));
            col = col.push(
                text(if unknown {
                    "逐笔到期信息尚未获取完整；账户有效期与逐笔积分到期不同，不能据此判断所有积分的到期时间。"
                } else {
                    "账户有效期与逐笔积分到期不同，不能据此判断所有积分在同一时间到期。"
                })
                .size(body_px(10.0, u))
                .color(t.tx4),
            );
            return col.into();
        }
        let note = if unknown {
            "接口未提供完整的逐笔到期信息，无法判断积分包何时到期"
        } else if c.remaining.unwrap_or(0.0) > 0.0 {
            "当前剩余积分没有已知到期日"
        } else {
            "当前没有剩余积分"
        };
        col = col.push(card(
            t,
            column![
                hint(
                    t,
                    u,
                    if unknown {
                        "逐笔到期时间暂未提供"
                    } else {
                        "最近一笔到期"
                    }
                ),
                num("暂未提供", px(17.0, u)).color(t.tx3),
                row![
                    text(note)
                        .size(body_px(10.5, u))
                        .color(t.tx3)
                        .width(Length::Fill),
                    text(if unknown {
                        "到期信息不完整"
                    } else {
                        "到期信息完整"
                    })
                    .size(body_px(10.0, u))
                    .color(t.tx4),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            ]
            .spacing(3)
            .into(),
        ));
        col = col.push(
            text(if unknown {
                "渠道尚未返回完整的逐笔到期信息；已知记录会照常显示，不把未知说成「无到期」。"
            } else {
                "接口已返回完整明细，但没有可用于展示的到期记录。"
            })
            .size(body_px(10.0, u))
            .color(t.tx4),
        );
        return col.into();
    }

    if let Some(first) = upcoming.first() {
        let urgent = first.at - now <= 7 * 86_400;
        col = col.push(card(
            t,
            column![
                hint(
                    t,
                    u,
                    if !c.expiry_complete {
                        "最近已知到期"
                    } else {
                        "最近一笔到期"
                    }
                ),
                row![
                    num(fmt::local_ymd(first.at), px(22.0, u))
                        .color(if urgent { t.warn } else { t.tx }),
                    text(fmt::local_hhmm(first.at))
                        .size(body_px(11.0, u))
                        .color(t.tx3),
                    Space::with_width(Length::Fill),
                    text(format!("{} 积分将到期", fmt::points(first.amount)))
                        .size(body_px(11.0, u))
                        .color(t.tx3),
                ]
                .spacing(6)
                .align_y(Alignment::End),
                text(fmt::expiry_relative(first.at, now))
                    .size(body_px(10.5, u))
                    .color(t.tx3),
            ]
            .spacing(2)
            .into(),
        ));
    } else {
        col = col.push(card(
            t,
            column![
                hint(t, u, "最近一笔到期"),
                num("没有未到期", px(18.0, u)).color(t.tx3),
                text(format!("已知积分包均已过期，等待下次刷新 · {} 笔已到期", past.len()))
                    .size(body_px(10.5, u))
                    .color(t.tx3),
            ]
            .spacing(2)
            .into(),
        ));
    }

    let show_all = state.expiry_all;
    let shown: Vec<&tokenscope_core::providers::Expiring> = if show_all {
        upcoming.iter().chain(past.iter()).copied().collect()
    } else if upcoming.is_empty() {
        past.iter().take(3).copied().collect()
    } else {
        upcoming.iter().take(3).copied().collect()
    };
    let total = upcoming.len() + past.len();
    let mut rows = column![].spacing(0);
    for e in &shown {
        let raw = e.label.trim();
        let raw = if raw.is_empty() { "积分" } else { raw };
        rows = rows.push(entry_row(t, u, e.at, e.amount, pack_label_zh(raw), now));
    }
    let mut header = row![
        text("逐笔到期明细 · 最近到期优先")
            .size(body_px(10.5, u))
            .color(t.tx3),
        Space::with_width(Length::Fill),
    ]
    .align_y(Alignment::Center);
    if total > shown.len() || show_all {
        header = header.push(
            button(
                text(if show_all {
                    "收起".to_string()
                } else {
                    format!("全部 {total} 笔")
                })
                .size(body_px(10.5, u))
                .color(t.tx2),
            )
            .on_press(Msg::Detail(DetailMsg::ToggleExpiryAll))
            .style(text_btn(t))
            .padding([1, 4]),
        );
    }
    col = col.push(header);
    col = col.push(rows);

    let mut notes = Vec::new();
    if upcoming.is_empty() {
        notes.push("没有未到期的已知积分包；已到期记录保留在列表里。".to_string());
    }
    if !c.expiry_complete {
        notes.push("到期信息不完整：以上只是已获取的记录，不能当作全部积分的最近到期。".into());
    }
    let sum_exp: f64 = upcoming.iter().chain(past.iter()).map(|e| e.amount).sum();
    let remain = c.remaining.unwrap_or(0.0);
    if c.expiry_complete && remain - sum_exp > 0.01 {
        notes.push(format!(
            "已知到期记录合计 {} 分，少于当前余额 {} 分；其余积分没有已知到期日。",
            fmt::points(sum_exp),
            fmt::points(remain)
        ));
    } else if c.expiry_complete && sum_exp - remain > 0.01 {
        notes.push(format!(
            "已知到期记录合计 {} 分，多于当前余额 {} 分；总额仍以后端余额为准。",
            fmt::points(sum_exp),
            fmt::points(remain)
        ));
    }
    notes.push("每笔显示尚未使用的积分；不同来源的积分分别到期。".into());
    col = col.push(text(notes.join("  ")).size(body_px(10.5, u)).color(t.tx4));
    if qoder {
        col = col.push(
            text("账户有效期与逐笔积分到期不同，不能据此判断所有积分在同一时间到期。")
                .size(body_px(10.0, u))
                .color(t.tx4),
        );
    }
    col.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_labels_are_idempotent_and_safe() {
        assert_eq!(pack_label_zh("每日积分"), "每日积分");
        assert_eq!(pack_label_zh("RESOURCE_PACKAGE_SOURCE_BONUS"), "赠送积分包");
        assert_eq!(pack_label_zh("Purchased Credits"), "购买积分包");
        assert_eq!(pack_label_zh("ACT-20261110-699"), "活动积分包 · 2026-11-10");
        assert_eq!(pack_label_zh("weird-code-xyz"), "积分包 · weird-code-xyz");
    }
}
