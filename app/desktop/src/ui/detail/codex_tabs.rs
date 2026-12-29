//! Codex 重置顾问「建议」页签与三页签共享格式化/卡片辅助。

use iced::widget::{button, column, container, row, Space};
use iced::{Alignment, Border, Element, Length};
use tokenscope_core::codex_reset::Advice;

use super::codex::{warn_text, AMOUNTS, NEEDS};
pub use super::codex_plan_basis::{basis_tab, plan_tab};
use crate::detail_state::{DetailMsg, DetailState};
use crate::theme::{self, body_px, text_btn, txt as text, Tokens};
use crate::ui::fmt;
use crate::Msg;

pub(super) fn fmt_time(at: Option<i64>) -> String {
    match at.filter(|v| *v > 0) {
        Some(ts) => format!("{} {}", fmt::local_mmdd(ts), fmt::local_hhmm(ts)),
        None => "—".into(),
    }
}

pub(super) fn fmt_day(at: Option<i64>) -> String {
    match at.filter(|v| *v > 0) {
        Some(ts) => fmt::local_mmdd(ts),
        None => "—".into(),
    }
}

pub(crate) fn fmt_gap(hours: Option<f64>) -> String {
    let Some(v) = hours.filter(|h| h.is_finite()) else {
        return String::new();
    };
    if v < 1.0 {
        return format!("约 {} 分钟", (v * 60.0).round().max(1.0) as i64);
    }
    if v < 24.0 {
        return format!("约 {v:.1} 小时");
    }
    let raw_days = (v / 24.0).floor() as i64;
    let rem = (v - raw_days as f64 * 24.0).round() as i64;
    if rem >= 24 {
        format!("约 {} 天", raw_days + 1)
    } else if rem == 0 {
        format!("约 {raw_days} 天")
    } else {
        format!("约 {raw_days} 天 {rem} 小时")
    }
}

pub(crate) fn fmt_speed(v: f64) -> String {
    if (v - v.round()).abs() < 0.01 {
        format!("{:.0}%", v)
    } else {
        format!("{:.1}%", v)
    }
}

pub(super) fn chip<'a>(t: Tokens, u: f32, label: String, on: bool, msg: Msg) -> Element<'a, Msg> {
    button(
        text(label)
            .size(body_px(10.5, u))
            .color(if on { t.btn_text } else { t.tx2 }),
    )
    .on_press(msg)
    .style(theme::chip_btn_style(t, on))
    .padding([3, 7])
    .into()
}

pub(super) fn cell<'a>(
    t: Tokens,
    u: f32,
    label: &'static str,
    value: String,
    sub: String,
    color: iced::Color,
) -> Element<'a, Msg> {
    let mut col = column![
        text(label).size(body_px(9.5, u)).color(t.tx3),
        text(value).size(body_px(11.5, u)).color(color),
    ]
    .spacing(1);
    if !sub.is_empty() {
        col = col.push(text(sub).size(body_px(9.0, u)).color(t.tx4));
    }
    container(col)
        .padding([6, 8])
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(t.bg3.into()),
            border: Border {
                color: t.line,
                width: 1.0,
                radius: 6.0.into(),
            },
            ..Default::default()
        })
        .into()
}

fn sub_end_presets(now: i64) -> (String, String) {
    use chrono::{Datelike, Days, Local, NaiveDate, TimeZone};
    let today = Local
        .timestamp_opt(now, 0)
        .single()
        .map(|d| d.date_naive())
        .unwrap_or_else(|| Local::now().date_naive());
    let plus_30 = today
        .checked_add_days(Days::new(30))
        .unwrap_or(today)
        .format("%Y-%m-%d")
        .to_string();
    let (ny, nm) = if today.month() == 12 {
        (today.year() + 1, 1)
    } else {
        (today.year(), today.month() + 1)
    };
    let month_end = NaiveDate::from_ymd_opt(ny, nm, 1)
        .and_then(|d| d.pred_opt())
        .unwrap_or(today)
        .format("%Y-%m-%d")
        .to_string();
    (plus_30, month_end)
}

fn action_note<'a>(t: Tokens, u: f32, a: &Advice) -> Element<'a, Msg> {
    let (title, sub, border) = match a.verdict.as_str() {
        "now" => (
            "决定使用时，前往 Codex 用量页面手动兑换。",
            "请核对套餐对应的重置涵盖范围。",
            t.bad,
        ),
        "wait" => (
            "按建议等待自然恢复。",
            "周额度与五小时窗口可能分别恢复。",
            t.ok,
        ),
        _ => (
            "先留着卡，不用为了「快过期」强行兑换。",
            "需要时再去 Codex 手动操作。",
            t.warn,
        ),
    };
    container(
        column![
            text(title).size(body_px(11.0, u)).color(t.tx),
            text(sub).size(body_px(10.0, u)).color(t.tx3),
        ]
        .spacing(2),
    )
    .padding([7, 9])
    .width(Length::Fill)
    .style(move |_| container::Style {
        background: Some(t.bg2.into()),
        border: Border {
            color: border,
            width: 1.0,
            radius: 8.0.into(),
        },
        ..Default::default()
    })
    .into()
}

pub(super) fn warnings_block<'a>(t: Tokens, u: f32, a: &Advice) -> Element<'a, Msg> {
    if a.warnings.is_empty() {
        return text("没有额外口径提示").size(body_px(10.0, u)).color(t.ok).into();
    }
    column(
        a.warnings
            .iter()
            .map(|w| text(format!("· {}", warn_text(w))).size(body_px(10.0, u)).color(t.tx3).into())
            .collect::<Vec<_>>(),
    )
    .spacing(2)
    .into()
}

pub fn advice_tab<'a>(
    t: Tokens,
    u: f32,
    advice: Option<&'a Advice>,
    status: &'a str,
    state: &'a DetailState,
    now: i64,
    sub_end: Option<i64>,
) -> Element<'a, Msg> {
    let mut col = column![].spacing(6);
    if !status.is_empty() {
        col = col.push(
            container(
                row![
                    column![
                        text("建议没算出来").size(body_px(11.0, u)).color(t.bad),
                        text(status).size(body_px(10.0, u)).color(t.tx3),
                    ]
                    .spacing(1)
                    .width(Length::Fill),
                    button(text("重试").size(body_px(10.5, u)).color(t.tx2))
                        .on_press(Msg::LoadCodexAdvice)
                        .style(theme::btn_style(t, false))
                        .padding([3, 9]),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding([7, 9])
            .width(Length::Fill)
            .style(move |_| theme::card_style(t)),
        );
    }

    let mut cfg_col = column![row![
        text("你这次要用吗？").size(body_px(10.5, u)).color(t.tx2),
        Space::with_width(Length::Fill),
        text("默认按「能等」· 12h 后自动复位")
            .size(body_px(9.5, u))
            .color(t.tx4),
    ]
    .align_y(Alignment::Center)]
    .spacing(5);

    let mut needs = row![].spacing(4);
    for (kind, label, _) in NEEDS {
        needs = needs.push(chip(
            t,
            u,
            label.to_string(),
            state.need_kind == kind,
            Msg::Detail(DetailMsg::SetCodexNeed(kind.into())),
        ));
    }
    cfg_col = cfg_col.push(needs);

    if state.need_kind == "urgent" || state.need_kind == "soon" {
        let amt_sub = match state.need_amount {
            Some(v) => format!("已选 {:.0}%", v),
            None => "默认按整窗 100% 保守估".into(),
        };
        cfg_col = cfg_col.push(
            row![
                text("这次大概用多少周额度？").size(body_px(10.0, u)).color(t.tx3),
                Space::with_width(Length::Fill),
                text(amt_sub).size(body_px(9.5, u)).color(t.tx4),
            ]
            .align_y(Alignment::Center),
        );
        let mut amounts = row![].spacing(4);
        for (value, label) in AMOUNTS {
            let on = state.need_amount.is_some_and(|v| (v - value).abs() < 0.01);
            amounts = amounts.push(chip(
                t,
                u,
                label.to_string(),
                on,
                Msg::Detail(DetailMsg::SetCodexAmount(value)),
            ));
        }
        cfg_col = cfg_col.push(amounts);
    }

    let sub_text = sub_end
        .map(|at| format!("{} 23:59（{}）", fmt::local_mmdd(at), fmt::expiry_relative(at, now)))
        .unwrap_or_else(|| "未填 · 按最晚有效卡规划".into());
    let mut sub_row = row![
        text("订阅到期日（可选）").size(body_px(10.5, u)).color(t.tx3),
        Space::with_width(Length::Fill),
        text(sub_text).size(body_px(10.5, u)).color(t.tx2),
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    if !state.sub_end_editing {
        sub_row = sub_row.push(
            button(text("编辑").size(body_px(10.0, u)).color(t.tx2))
                .on_press(Msg::Detail(DetailMsg::BeginSubEndEdit))
                .style(text_btn(t))
                .padding([1, 5]),
        );
    }
    cfg_col = cfg_col.push(sub_row);
    if state.sub_end_editing {
        let (plus_30, month_end) = sub_end_presets(now);
        let mut edit_btns = row![
            button(text("保存").size(body_px(10.5, u)).color(t.btn_text))
                .on_press(Msg::Detail(DetailMsg::SaveSubEnd(
                    state.sub_end_draft.clone()
                )))
                .style(theme::accent_btn(t))
                .padding([3, 8]),
        ]
        .spacing(4)
        .align_y(Alignment::Center);
        if sub_end.is_some() {
            edit_btns = edit_btns.push(
                button(text("清空").size(body_px(10.5, u)).color(t.tx2))
                    .on_press(Msg::Detail(DetailMsg::ClearSubEnd(String::new())))
                    .style(theme::btn_style(t, false))
                    .padding([3, 8]),
            );
        }
        edit_btns = edit_btns.push(
            button(text("取消").size(body_px(10.5, u)).color(t.tx2))
                .on_press(Msg::Detail(DetailMsg::CancelSubEndEdit))
                .style(text_btn(t))
                .padding([3, 6]),
        );
        cfg_col = cfg_col.push(
            column![
                row![
                    iced::widget::text_input("YYYY-MM-DD", &state.sub_end_draft)
                        .on_input(|v| Msg::Detail(DetailMsg::SubEndDraft(v)))
                        .on_submit(Msg::Detail(DetailMsg::SaveSubEnd(
                            state.sub_end_draft.clone(),
                        )))
                        .width(Length::Fill)
                        .style(theme::input_style(t)),
                    chip(
                        t,
                        u,
                        "+30天".into(),
                        state.sub_end_draft == plus_30,
                        Msg::Detail(DetailMsg::SubEndDraft(plus_30)),
                    ),
                    chip(
                        t,
                        u,
                        "月底".into(),
                        state.sub_end_draft == month_end,
                        Msg::Detail(DetailMsg::SubEndDraft(month_end)),
                    ),
                ]
                .spacing(4)
                .align_y(Alignment::Center),
                edit_btns,
            ]
            .spacing(4),
        );
    }
    col = col.push(
        container(cfg_col)
            .padding([8, 10])
            .width(Length::Fill)
            .style(move |_| theme::card_style(t)),
    );

    if let Some(a) = advice {
        col = col.push(action_note(t, u, a));
        let m = &a.metrics;
        let gain_color = if m.card_gain_percent.is_some_and(|g| g > 20.0) {
            t.ok
        } else {
            t.tx
        };
        let gain_val = m
            .card_gain_percent
            .map(|v| format!("{v:.1}%"))
            .unwrap_or_else(|| "—".into());
        let sub_sub = m
            .days_to_sub_end
            .map(|d| format!("还剩 {d:.1} 天"))
            .unwrap_or_else(|| "未填 · 按卡规划".into());
        let burn_val = m
            .burn_percent_per_day
            .map(|v| format!("{v:.1}%/天"))
            .unwrap_or_else(|| "—".into());

        // 仅保留窗口与卡摘要之外的 4 项增量决策指标，避免重复展示周窗/5h/卡数。
        col = col.push(
            column![
                row![
                    cell(t, u, "现在用卡净收益", gain_val, "同范围对比等待，按周额度估".into(), gain_color),
                    cell(t, u, "本周期平均速度", burn_val, if m.burn_estimated { "按本周期估算" } else { "样本不足" }.into(), t.tx),
                ]
                .spacing(5),
                row![
                    cell(t, u, "下次自然重置", fmt_time(m.next_reset_at), fmt_gap(m.gap_hours), t.tx),
                    cell(t, u, "订阅到期", fmt_time(m.sub_end_at), sub_sub, t.tx),
                ]
                .spacing(5),
            ]
            .spacing(5),
        );
        col = col.push(warnings_block(t, u, a));
    }
    col.into()
}
