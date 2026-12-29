//! 详情页的变动台账、近 7 天消耗柱与测试连接结果。

use chrono::{DateTime, Days, Local, NaiveDate, TimeZone};
use iced::widget::{column, container, row, tooltip, Space};
use iced::{Alignment, Border, Element, Length};
use tokenscope_core::fetch::{ChannelView, ProbeReport};
use tokenscope_core::store::ChangeEntry;

use crate::detail_state::LoadState;
use crate::theme::{self, body_px, px, txt as text, Tokens};
use crate::ui::fmt;
use crate::Msg;

fn card<'a, M: 'a>(t: Tokens, body: Element<'a, M>) -> Element<'a, M> {
    container(body)
        .padding([9, 11])
        .width(Length::Fill)
        .style(move |_| theme::card_style(t))
        .into()
}

fn spend_days_back<T: TimeZone>(today: &DateTime<T>, day: &DateTime<T>) -> i64 {
    today.date_naive().signed_duration_since(day.date_naive()).num_days()
}

#[cfg(test)]
mod spend_tests {
    use super::*;

    #[test]
    fn spend_days_are_calendar_days_across_spring_dst() {
        let today = DateTime::parse_from_rfc3339("2026-03-09T00:00:00-04:00").unwrap();
        let yesterday = DateTime::parse_from_rfc3339("2026-03-08T00:00:00-05:00").unwrap();
        assert_eq!(spend_days_back(&today, &yesterday), 1);
    }

    #[test]
    fn spend_buckets_cross_year_and_leap_day_at_midnight() {
        let parse = |when| DateTime::parse_from_rfc3339(when).unwrap();
        let new_year = parse("2024-01-01T00:00:00+08:00");
        let last_year = parse("2023-12-31T23:59:59+08:00");
        let march = parse("2024-03-01T00:00:00+08:00");
        let leap = parse("2024-02-29T23:59:59+08:00");
        assert_eq!(spend_days_back(&new_year, &last_year), 1);
        assert_eq!(spend_days_back(&march, &leap), 1);
        assert_eq!(spend_days_back(&leap, &march), -1);
    }
}

/// 近 7 天消耗柱：直接聚合 `channel_changes`，不新增请求。
pub fn spend_bars<'a>(
    t: Tokens,
    u: f32,
    c: &'a ChannelView,
    ledger: &[ChangeEntry],
    now: i64,
) -> Element<'a, Msg> {
    if c.kind != tokenscope_core::providers::Kind::Amount || ledger.is_empty() {
        return Space::with_height(0).into();
    }
    let Some(today) = Local.timestamp_opt(now, 0).single() else {
        return Space::with_height(0).into();
    };
    let mut buckets = [0.0f64; 7];
    for g in ledger {
        if !g.delta.is_finite() || g.delta >= 0.0 {
            continue;
        }
        let Some(day) = Local.timestamp_opt(g.end_ts, 0).single() else {
            continue;
        };
        let idx = spend_days_back(&today, &day);
        if (0..7).contains(&idx) {
            buckets[(6 - idx) as usize] += -g.delta;
        }
    }
    let peak = buckets.iter().copied().fold(0.0, f64::max);
    if peak <= 0.0 {
        return Space::with_height(0).into();
    }
    container(
        column![
            row![
                text("近 7 天消耗").size(body_px(10.5, u)).color(t.tx3),
                Space::with_width(Length::Fill),
                text("推算").size(body_px(9.5, u)).color(t.tx4),
            ],
            spend_chart(t, u, today.date_naive(), &c.unit, buckets, peak),
        ]
        .spacing(4),
    )
    .padding([8, 11])
    .width(Length::Fill)
    .style(move |_| theme::card_style(t))
    .into()
}

fn spend_chart<'a>(
    t: Tokens,
    u: f32,
    today: NaiveDate,
    unit: &str,
    buckets: [f64; 7],
    peak: f64,
) -> Element<'a, Msg> {
    let height = px(34.0, u);
    let mut chart = row![].width(Length::Fill).spacing(px(6.0, u));
    for (index, spent) in buckets.into_iter().enumerate() {
        let date = today
            .checked_sub_days(Days::new((6 - index) as u64))
            .map_or_else(|| "—".into(), |d| d.format("%m-%d").to_string());
        let measured = spent > 0.0;
        let h = ((spent / peak) as f32 * height).max(px(2.0, u));
        let color = if measured { t.ac } else { iced::Color { a: 0.25, ..t.tx4 } };
        let bar = container(Space::with_height(h))
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(color.into()),
                border: Border { radius: 2.0.into(), ..Default::default() },
                ..Default::default()
            });
        let label = if index == 6 { "今天".to_string() } else { date.clone() };
        let slot = column![
            Space::with_height(height - h),
            bar,
            text(label).size(body_px(9.0, u)).color(t.tx3),
        ]
        .spacing(2)
        .align_x(Alignment::Center)
        .width(Length::FillPortion(1));
        let value = if measured { fmt::money(Some(spent), unit) } else { "无记录".into() };
        let hint = container(text(format!("{date} · {value}")).size(body_px(10.0, u)).color(t.tx))
            .padding([4, 6])
            .style(move |_| theme::card_style(t));
        chart = chart.push(tooltip(slot, hint, tooltip::Position::Top));
    }
    chart.into()
}

pub fn ledger_section<'a>(
    t: Tokens,
    u: f32,
    state: &LoadState,
    ledger: &'a [ChangeEntry],
    all: bool,
    c: &'a ChannelView,
    now: i64,
) -> Element<'a, Msg> {
    let mut col = column![].spacing(4);
    let mut header = row![text("最近变动").size(body_px(10.5, u)).color(t.tx3)]
        .align_y(Alignment::Center);
    header = header.push(Space::with_width(Length::Fill));
    if ledger.len() > 3 || all {
        header = header.push(
            iced::widget::button(
                text(if all {
                    "收起".to_string()
                } else {
                    format!("全部 {} 条", ledger.len())
                })
                .size(body_px(10.5, u))
                .color(t.tx2),
            )
            .on_press(Msg::Detail(crate::detail_state::DetailMsg::ToggleLedgerAll))
            .style(theme::text_btn(t))
            .padding([1, 4]),
        );
    }
    col = col.push(header);
    match state {
        LoadState::Loading => {
            col = col.push(text("读取中…").size(body_px(11.0, u)).color(t.tx3));
        }
        LoadState::Failed(err) => {
            col = col.push(
                row![
                    text(format!("读不到变动记录：{err}"))
                        .size(body_px(10.5, u))
                        .color(t.bad)
                        .width(Length::Fill),
                    iced::widget::button(text("重试").size(body_px(10.5, u)).color(t.tx2))
                        .on_press(Msg::Detail(crate::detail_state::DetailMsg::LoadLedger(
                            c.id.clone(),
                        )))
                        .style(theme::btn_style(t, false))
                        .padding([2, 8]),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }
        _ if ledger.is_empty() => {
            col = col.push(text("7 天无变动记录").size(body_px(11.0, u)).color(t.tx3));
        }
        _ => {}
    }
    let shown: Vec<&ChangeEntry> = if all {
        ledger.iter().collect()
    } else {
        ledger.iter().take(3).collect()
    };
    for g in shown {
        let amount = if g.delta.abs() < 0.005 {
            "±0".to_string()
        } else {
            fmt::money(Some(g.delta.abs()), &c.unit)
        };
        let when = if fmt::same_local_day(g.end_ts, now) {
            if g.start_ts != g.end_ts {
                format!("{}–{}", fmt::local_hhmm(g.start_ts), fmt::local_hhmm(g.end_ts))
            } else {
                fmt::local_hhmm(g.end_ts)
            }
        } else {
            format!("{} {}", fmt::local_mmdd(g.end_ts), fmt::local_hhmm(g.end_ts))
        };
        let mut tail = if g.samples > 1 {
            format!("推算消费（{} 次轮询）", g.samples)
        } else if g.delta < 0.0 {
            "推算消费".to_string()
        } else {
            "入账（充值/额度）".to_string()
        };
        if g.gap_secs > 7200 {
            let hours = ((g.gap_secs as f64) / 3600.0).round() as i64;
            tail.push_str(&format!(" · 含 {hours} 小时未观测"));
        }
        col = col.push(
            row![
                text(when)
                    .size(body_px(10.5, u))
                    .color(t.tx3)
                    .width(Length::Fixed(px(92.0, u))),
                text(format!("{}{amount}", if g.delta < 0.0 { "−" } else { "+" }))
                    .size(body_px(11.0, u))
                    .color(if g.delta < 0.0 { t.tx2 } else { t.ok })
                    .width(Length::Fixed(px(78.0, u))),
                text(tail).size(body_px(10.5, u)).color(t.tx3),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        );
    }
    card(t, col.into())
}

pub fn probe_section<'a>(t: Tokens, u: f32, probe: &'a ProbeReport) -> Element<'a, Msg> {
    let color = if probe.ok { t.ok } else { t.bad };
    let head = if probe.ok {
        format!("测试连接通过 · {}ms", probe.elapsed_ms)
    } else {
        format!("测试连接失败 · {}ms", probe.elapsed_ms)
    };
    let mut col = column![row![
        text(head)
            .size(body_px(11.0, u))
            .color(color)
            .width(Length::Fill),
        iced::widget::button(text("×").size(body_px(13.0, u)).color(t.tx3))
            .on_press(Msg::Detail(crate::detail_state::DetailMsg::DismissProbe))
            .style(theme::text_btn(t))
            .padding([0, 5]),
    ]
    .align_y(Alignment::Center)]
    .spacing(2);
    if let Some(url) = &probe.url_used {
        col = col.push(
            text(format!("实际地址：{url}"))
                .size(body_px(10.0, u))
                .color(t.tx4),
        );
    }
    if let Some(err) = &probe.error {
        col = col.push(text(err).size(body_px(10.5, u)).color(t.bad));
    }
    container(col)
        .padding([6, 9])
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(t.bg3.into()),
            border: Border {
                color: t.line,
                width: 1.0,
                radius: 8.0.into(),
            },
            ..Default::default()
        })
        .into()
}
