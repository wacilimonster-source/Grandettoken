//! 详情页的峰谷行、申请制、明细键值、签到行与页脚说明（从 `usage.rs` 拆出，保证单文件 ≤480 行）。

use iced::widget::{column, container, row, Space};
use iced::{Alignment, Element, Length};
use tokenscope_core::fetch::{ChannelView, PeakView};
use tokenscope_core::providers::Kind;
use tokenscope_runtime::checkin::CheckinState;

use super::{antigravity, expiry};
use crate::theme::{self, body_px, txt as text, Tokens};
use crate::ui::fmt;
use crate::Msg;

fn card<'a, M: 'a>(t: Tokens, body: Element<'a, M>) -> Element<'a, M> {
    container(body)
        .padding([9, 11])
        .width(Length::Fill)
        .style(move |_| theme::card_style(t))
        .into()
}

pub(crate) fn peak_countdown(peak: &PeakView, now: i64) -> String {
    let Some(at) = peak.next_change_at else {
        return String::new();
    };
    let secs = at - now;
    if secs <= 0 {
        return String::new();
    }
    let h = secs / 3_600;
    let m = (secs % 3_600) / 60;
    let left = if h > 0 {
        format!("{h} 小时 {m} 分")
    } else {
        format!("{m} 分")
    };
    if peak.peak {
        format!("{left}后转谷价")
    } else if peak.weekend || peak.holiday {
        format!("距下次高峰 {left}")
    } else {
        format!("{left}后转高峰")
    }
}

pub fn peak_line<'a>(t: Tokens, u: f32, c: &'a ChannelView, now: i64) -> Element<'a, Msg> {
    let Some(peak) = &c.peak else {
        return Space::with_height(0).into();
    };
    let label = if peak.holiday {
        "法定节假日 · 全天谷价"
    } else if peak.weekend {
        "周末 · 全天谷价"
    } else if peak.peak {
        "高峰价"
    } else {
        "谷价中"
    };
    let next = peak_countdown(peak, now);
    card(
        t,
        row![
            text(label)
                .size(body_px(11.5, u))
                .color(if peak.peak { t.warn } else { t.ok }),
            Space::with_width(Length::Fill),
            text(next).size(body_px(10.5, u)).color(t.tx3),
        ]
        .align_y(Alignment::Center)
        .into(),
    )
}

pub fn claim_section<'a>(t: Tokens, u: f32, c: &'a ChannelView) -> Element<'a, Msg> {
    let Some(claim) = &c.claim else {
        return Space::with_height(0).into();
    };
    let row_of = |k: &'static str, v: String| {
        row![
            text(k).size(body_px(10.5, u)).color(t.tx3),
            Space::with_width(Length::Fill),
            text(v).size(body_px(11.0, u)).color(t.tx),
        ]
        .align_y(Alignment::Center)
    };
    let mut col = column![].spacing(3);
    col = col.push(row_of(
        "上次申请",
        claim
            .last_claim_at
            .map(|at| {
                format!(
                    "{}（{}）",
                    fmt::local_mmdd(at),
                    if claim.source == "auto" { "自动检测" } else { "手动" }
                )
            })
            .unwrap_or_else(|| "未记录".into()),
    ));
    if let Some(burn) = claim.daily_burn {
        col = col.push(row_of("日均消耗（推算）", fmt::money(Some(burn), &c.unit)));
    }
    if let Some(days) = claim.days_of_balance {
        col = col.push(row_of("预计可用", format!("约 {} 天", days.round())));
    }
    if let Some(total) = c.total {
        col = col.push(row_of("累计发放", fmt::money(Some(total), &c.unit)));
    }
    card(t, col.into())
}

pub(crate) fn filtered_extras(c: &ChannelView) -> Vec<(&str, &str, bool)> {
    let has_exp_list = c.kind == Kind::Points && !c.expiring.is_empty();
    let is_qoder = c.id == "qoder" || c.id == "qoder-cn";
    let qoder_fresh = is_qoder && expiry::qoder_notice(c).fresh;
    let has_account_exp = c.kind == Kind::Points && expiry::account_state(c).is_some();
    let ag = antigravity::is_antigravity(&c.id);

    let mut list: Vec<(&str, &str, bool)> = c
        .extra
        .iter()
        .filter(|(k, _)| {
            if ag && !c.windows.is_empty() && antigravity::owns_extra(k) {
                return false;
            }
            if ag && k == "账号状态" {
                return false;
            }
            if k == "套餐" && c.id == "codex" {
                return false;
            }
            if (k == "额度包" || k == "积分包") && has_exp_list {
                return false;
            }
            if k == "逐笔到期明细"
                && c.kind == Kind::Points
                && (!has_exp_list || (is_qoder && !qoder_fresh))
            {
                return false;
            }
            if k == "账户额度到期" && has_account_exp {
                return false;
            }
            true
        })
        .map(|(k, v)| {
            let wide = fmt::display_width(k) + fmt::display_width(v) > 26;
            (k.as_str(), v.as_str(), wide)
        })
        .collect();
    list.sort_by_key(|(_, _, wide)| *wide);
    list
}

pub fn extras_section<'a>(t: Tokens, u: f32, c: &'a ChannelView) -> Element<'a, Msg> {
    let extras = filtered_extras(c);
    if extras.is_empty() {
        return Space::with_height(0).into();
    }
    let mut col = column![].spacing(4);
    for (k, v, wide) in extras {
        if wide {
            col = col.push(
                column![
                    text(k).size(body_px(10.0, u)).color(t.tx3),
                    text(v).size(body_px(11.0, u)).color(t.tx),
                ]
                .spacing(1),
            );
        } else {
            col = col.push(
                row![
                    text(k).size(body_px(10.5, u)).color(t.tx3),
                    Space::with_width(Length::Fill),
                    text(v).size(body_px(11.0, u)).color(t.tx),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            );
        }
    }
    card(t, col.into())
}

pub(crate) fn checkin_hold(next_try_at: i64, now: i64) -> String {
    let left = (next_try_at - now).max(0);
    if left <= 0 {
        return "今天已处理".into();
    }
    if left >= 60 {
        format!("{} 分钟后再试", ((left as f64) / 60.0).round() as i64)
    } else {
        format!("{left} 秒后再试")
    }
}

pub(crate) fn checkin_line_text(state: &CheckinState, now: i64) -> Option<String> {
    if !state.enabled {
        return None;
    }
    let mut bits = Vec::new();
    if let Some(streak) = state.streak_days.filter(|s| *s > 0) {
        bits.push(format!("连续 {streak} 天"));
    }
    if state.month_credits > 0.0 {
        bits.push(format!("本月 {} 分", fmt::points(state.month_credits)));
    }
    if let Some(at) = state.last_try_at.filter(|at| *at > 0) {
        bits.push(format!("上次尝试 {}", fmt::age_text(at, now)));
    }
    if let Some(at) = state.next_try_at.filter(|at| *at > now) {
        bits.push(format!("下次 {}", checkin_hold(at, now)));
    }
    if bits.is_empty() {
        return None;
    }
    Some(format!("签到 · {}", bits.join(" · ")))
}

pub fn checkin_line<'a>(
    t: Tokens,
    u: f32,
    state: Option<&'a CheckinState>,
    now: i64,
) -> Element<'a, Msg> {
    let Some(line) = state.and_then(|s| checkin_line_text(s, now)) else {
        return Space::with_height(0).into();
    };
    card(t, text(line).size(body_px(11.0, u)).color(t.tx2).into())
}

pub fn notes_section<'a>(
    t: Tokens,
    u: f32,
    c: &'a ChannelView,
    now: i64,
) -> Element<'a, Msg> {
    let mut notes: Vec<(String, iced::Color)> = Vec::new();
    if let Some(gap) = c.gap_day_from {
        notes.push((
            format!(
                "今日从 {} 起才有数据，今日消耗可能偏低",
                fmt::local_hhmm(gap)
            ),
            t.warn,
        ));
    }
    if c.accounts > 1 {
        notes.push((
            "已更换过密钥；这里只统计当前密钥，旧账户历史不混算".into(),
            t.tx3,
        ));
    }
    if c.peak.as_ref().is_some_and(|p| p.table_stale) {
        notes.push((
            "节假日安排尚未更新，峰谷时段暂按周末规则估算".into(),
            t.tx3,
        ));
    }
    if !c.valid && !c.stale && c.has_key {
        if let Some(err) = &c.error {
            notes.push((format!("取数失败：{err}"), t.bad));
        }
    }
    let _ = now;
    if notes.is_empty() {
        return Space::with_height(0).into();
    }
    let mut col = column![].spacing(2);
    for (line, color) in notes {
        col = col.push(text(line).size(body_px(10.5, u)).color(color));
    }
    col.into()
}
