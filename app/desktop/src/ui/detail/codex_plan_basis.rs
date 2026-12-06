//! Codex 重置顾问「计划 / 依据」页签（从 `codex_tabs.rs` 拆出，保证单文件 ≤480 行）。

use iced::widget::{button, column, container, row, Space};
use iced::{Alignment, Element, Length};
use tokenscope_core::codex_reset::Advice;
use tokenscope_core::fetch::ChannelView;

use super::codex::{NEEDS, SPEEDS};
use super::codex_cards;
use super::codex_tabs::{cell, chip, fmt_day, fmt_speed, fmt_time, warnings_block};
use crate::detail_state::{DetailMsg, DetailState};
use crate::theme::{self, body_px, px, text_btn, txt as text, Tokens};
use crate::ui::widgets::progress;
use crate::Msg;

fn timeline_card<'a>(
    t: Tokens,
    u: f32,
    a: &Advice,
    sub_end: Option<i64>,
    now: i64,
) -> Element<'a, Msg> {
    let Some(end) = a.metrics.plan_end_at.or(a.metrics.sub_end_at).or(sub_end) else {
        return Space::with_height(0).into();
    };
    let end_label = if a.metrics.plan_end_source.as_deref() == Some("cards") {
        "最后一张卡到期"
    } else {
        "订阅到期"
    };
    let start = now.min(end - 1);
    let span = (end - start).max(1) as f32;
    let ratio = a
        .metrics
        .next_reset_at
        .map(|r| ((r - start) as f32 / span).clamp(0.0, 1.0))
        .unwrap_or(0.0);
    container(
        column![
            progress(t, ratio, t.ac, px(4.0, u)),
            row![
                text(format!("今天 {}", fmt_day(Some(now))))
                    .size(body_px(9.5, u))
                    .color(t.tx3),
                Space::with_width(Length::Fill),
                text(format!("下次重置 {}", fmt_day(a.metrics.next_reset_at)))
                    .size(body_px(9.5, u))
                    .color(t.ac),
                Space::with_width(Length::Fill),
                text(format!("{end_label} {}", fmt_day(Some(end))))
                    .size(body_px(9.5, u))
                    .color(t.tx3),
            ]
            .align_y(Alignment::Center),
        ]
        .spacing(5),
    )
    .padding([8, 10])
    .width(Length::Fill)
    .style(move |_| theme::card_style(t))
    .into()
}

pub fn plan_tab<'a>(
    t: Tokens,
    u: f32,
    c: &'a ChannelView,
    advice: Option<&'a Advice>,
    state: &'a DetailState,
    sub_end: Option<i64>,
    now: i64,
) -> Element<'a, Msg> {
    let mut col = column![].spacing(6);
    if let Some(a) = advice {
        let m = &a.metrics;
        if m.plan_available {
            let cover = m
                .cover_cards
                .map(|n| format!("{n} 张"))
                .unwrap_or_else(|| "现有卡不够".into());
            let shortfall = m
                .shortfall_percent
                .map(|v| format!("{v:.1}%"))
                .unwrap_or_else(|| "—".into());
            let sf_color = if m.shortfall_percent.is_some_and(|v| v > 0.05) {
                t.warn
            } else {
                t.tx
            };
            col = col.push(
                row![
                    cell(t, u, "省卡策略", format!("{} 张", m.planned_cards), String::new(), t.ok),
                    cell(t, u, "严格不断档", cover, String::new(), t.tx),
                    cell(t, u, "到期仍差", shortfall, String::new(), sf_color),
                ]
                .spacing(5),
            );
        }
        if !a.plan_lines.is_empty() {
            let mut lines = column![].spacing(3);
            for (idx, line) in a.plan_lines.iter().enumerate() {
                lines = lines.push(
                    text(format!("{}. {line}", idx + 1))
                        .size(body_px(11.0, u))
                        .color(t.tx2),
                );
            }
            col = col.push(
                container(lines)
                    .padding([8, 10])
                    .width(Length::Fill)
                    .style(move |_| theme::card_style(t)),
            );
        } else if !m.plan_available {
            col = col.push(
                text("计划暂不可用：缺少订阅截止/卡到期/足够用量样本")
                    .size(body_px(10.5, u))
                    .color(t.tx3),
            );
        }
        col = col.push(timeline_card(t, u, a, sub_end, now));

        let current_label = match state.codex_speed.and_then(|i| SPEEDS.get(i).copied()) {
            Some(v) => format!("手动试算 {}/天", fmt_speed(v)),
            None => match m.burn_percent_per_day {
                Some(v) => format!("本周期平均 {v:.1}%/天"),
                None => "本周期平均".into(),
            },
        };
        let mut speed_head = row![
            text("按不同消耗速度试算").size(body_px(10.5, u)).color(t.tx2),
            Space::with_width(Length::Fill),
            text(current_label).size(body_px(10.0, u)).color(t.tx3),
        ]
        .spacing(5)
        .align_y(Alignment::Center);
        if state.codex_speed.is_some() {
            speed_head = speed_head.push(
                button(text("恢复实测").size(body_px(10.0, u)).color(t.ac))
                    .on_press(Msg::Detail(DetailMsg::SetCodexSpeed(None)))
                    .style(text_btn(t))
                    .padding([1, 4]),
            );
        }
        let mut speeds = row![].spacing(4);
        for (i, value) in SPEEDS.iter().enumerate() {
            speeds = speeds.push(chip(
                t,
                u,
                fmt_speed(*value),
                state.codex_speed == Some(i),
                Msg::Detail(DetailMsg::SetCodexSpeed(Some(i))),
            ));
        }
        col = col.push(
            container(
                column![
                    speed_head,
                    speeds,
                    text("速度只改计划试算，不改上面的 NOW/WAIT 结论。「补满」按严格不断档算，不等于建议用卡；省卡看计划第二行。")
                        .size(body_px(9.5, u))
                        .color(t.tx4),
                ]
                .spacing(5),
            )
            .padding([8, 10])
            .width(Length::Fill)
            .style(move |_| theme::card_style(t)),
        );
    } else {
        col = col.push(text("正在计算计划…").size(body_px(10.5, u)).color(t.tx3));
    }

    col = col.push(
        row![
            text("重置卡（按到期日排序）").size(body_px(10.5, u)).color(t.tx2),
            Space::with_width(Length::Fill),
            text(codex_cards::card_count_text(c))
                .size(body_px(10.0, u))
                .color(t.tx3),
        ]
        .align_y(Alignment::Center),
    );
    col = col.push(codex_cards::cards_rows(t, u, c, sub_end, now, None));
    col.into()
}

fn metric_row<'a>(t: Tokens, u: f32, k: String, v: String) -> Element<'a, Msg> {
    row![
        text(k).size(body_px(10.0, u)).color(t.tx3),
        Space::with_width(Length::Fill),
        text(v).size(body_px(10.5, u)).color(t.tx2),
    ]
    .align_y(Alignment::Center)
    .into()
}

pub fn basis_tab<'a>(
    t: Tokens,
    u: f32,
    advice: Option<&'a Advice>,
    status: &'a str,
    state: &'a DetailState,
) -> Element<'a, Msg> {
    let Some(a) = advice else {
        return text(if status.is_empty() {
            "正在读取依据…"
        } else {
            status
        })
        .size(body_px(10.5, u))
        .color(t.tx3)
        .into();
    };
    let m = &a.metrics;
    let blocked = matches!(
        a.reason_code.as_str(),
        "no_weekly"
            | "data_inconsistent"
            | "full_window"
            | "full_window_both"
            | "full_window_five_hour"
            | "sub_expired"
    );
    let can_wait = match m.can_wait {
        Some(false) => "订阅结束前等不到",
        Some(true) => "能等到",
        None if m.plan_end_source.as_deref() == Some("cards") => "订阅未填，按卡有效期规划",
        None => "未填订阅到期日",
    };
    let need_label = NEEDS
        .iter()
        .find(|(k, _, _)| *k == state.need_kind)
        .map(|(_, l, _)| *l)
        .unwrap_or("能等");
    let need_val = if state.need_kind == "urgent" || state.need_kind == "soon" {
        match state.need_amount {
            Some(v) => format!("{need_label} · {v:.0}%"),
            None => format!("{need_label} · 按整窗估"),
        }
    } else {
        need_label.into()
    };
    let cards_val = m
        .cards_available
        .map(|n| format!("{n} 张"))
        .unwrap_or_else(|| "未知".into());
    let warn_val = if a.warnings.is_empty() {
        "无".into()
    } else {
        format!("{} 条提示", a.warnings.len())
    };
    let steps = [
        ("0", "硬门", if blocked { "卡住/不判断".to_string() } else { "通过".to_string() }, !blocked),
        ("1", "等得到吗", can_wait.to_string(), m.can_wait == Some(true) || m.plan_end_source.as_deref() == Some("cards")),
        ("2", "需求", need_val, true),
        ("3", "卡数", cards_val.clone(), m.cards_available.is_some_and(|n| n > 0)),
        ("4", "质量", warn_val, a.warnings.is_empty()),
    ];
    let mut path_col = column![row![
        text("这次结论的判定路径").size(body_px(10.5, u)).color(t.tx2),
        Space::with_width(Length::Fill),
        text(&a.reason_code).size(body_px(10.0, u)).color(t.tx4),
    ]
    .align_y(Alignment::Center)]
    .spacing(3);
    for (n, k, v, ok) in steps {
        path_col = path_col.push(
            row![
                text(format!("{n}. {k}")).size(body_px(10.0, u)).color(t.tx3),
                Space::with_width(Length::Fill),
                text(v)
                    .size(body_px(10.5, u))
                    .color(if ok { t.ok } else { t.tx2 }),
            ]
            .align_y(Alignment::Center),
        );
    }

    let need_amt_text = if state.need_kind == "urgent" || state.need_kind == "soon" {
        match state.need_amount {
            Some(v) => format!("{v:.0}%"),
            None => "100%（默认）".into(),
        }
    } else {
        "—".into()
    };
    let end_title = if m.plan_end_source.as_deref() == Some("cards") {
        "计划截止（卡到期）"
    } else {
        "计划截止"
    };
    let checks = [
        ("这次标的用量", need_amt_text),
        ("周额度已用", format!("{:.1}%", m.weekly_used_percent)),
        ("周额度剩余", format!("{:.1}%", m.weekly_remain_percent)),
        ("下次重置", fmt_time(m.next_reset_at)),
        ("可用卡", cards_val),
        ("省卡策略用几张", format!("{} 张", m.planned_cards)),
        (
            "补满要几张（严格不断档）",
            m.cover_cards
                .map(|n| format!("{n} 张"))
                .unwrap_or_else(|| "现有卡不够".into()),
        ),
        (
            "到计划截止仍差",
            m.shortfall_percent
                .map(|v| format!("{v:.1}%"))
                .unwrap_or_else(|| "—".into()),
        ),
        (end_title, fmt_time(m.plan_end_at)),
        ("最早卡到期", fmt_time(m.earliest_card_expiry)),
    ];
    let mut num_col = column![text("关键数字核对").size(body_px(10.5, u)).color(t.tx2)].spacing(3);
    for (k, v) in checks {
        num_col = num_col.push(metric_row(t, u, k.into(), v));
    }

    let rules = column![
        text("静态规则口径").size(body_px(10.5, u)).color(t.tx2),
        text("· 只看周额度主判断；5 小时窗耗尽时单独检查套餐重置涵盖范围。")
            .size(body_px(10.0, u))
            .color(t.tx3),
        text("· 用卡会改写下一次周窗锚点，计划按事件模拟，非简单加法。")
            .size(body_px(10.0, u))
            .color(t.tx3),
        text("· 手动兑换要求至少一项涵盖额度剩余不足 80%，不推荐买卡。")
            .size(body_px(10.0, u))
            .color(t.tx3),
    ]
    .spacing(2);

    column![
        container(path_col)
            .padding([8, 10])
            .width(Length::Fill)
            .style(move |_| theme::card_style(t)),
        container(num_col)
            .padding([8, 10])
            .width(Length::Fill)
            .style(move |_| theme::card_style(t)),
        container(rules)
            .padding([8, 10])
            .width(Length::Fill)
            .style(move |_| theme::card_style(t)),
        warnings_block(t, u, a),
    ]
    .spacing(6)
    .into()
}
