//! Google Cloud 赠金：连接控制、结算账号同日批次汇总与按到期日升序明细（对齐 `google-cloud.js`）。

use chrono::{Local, NaiveDate, TimeZone};
use iced::widget::{button, column, container, row, Space};
use iced::{Alignment, Element, Length};
use tokenscope_core::fetch::ChannelView;
use tokenscope_core::google_cloud::Credit;

use crate::detail_state::DetailMsg;
use crate::theme::{self, body_px, num, px, txt as text, Tokens};
use crate::ui::fmt;
use crate::Msg;

fn card<'a, M: 'a>(t: Tokens, body: Element<'a, M>) -> Element<'a, M> {
    container(body)
        .padding([10, 12])
        .width(Length::Fill)
        .style(move |_| theme::card_style(t))
        .into()
}

pub fn parse_ymd(raw: &str) -> Option<NaiveDate> {
    let s = raw.trim();
    if s.len() != 10 {
        return None;
    }
    NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()
}

pub fn days_until(raw: Option<&str>, today: NaiveDate) -> Option<i64> {
    let date = parse_ymd(raw?)?;
    Some((date - today).num_days())
}

pub fn expiry_text(raw: Option<&str>, today: NaiveDate) -> String {
    let Some(ymd) = raw.map(str::trim).filter(|s| parse_ymd(s).is_some()) else {
        return "到期日期未提供".into();
    };
    match days_until(Some(ymd), today) {
        None => "到期日期未提供".into(),
        Some(d) if d < 0 => format!("{ymd} · 赠金已到期（待刷新核对）"),
        Some(0) => format!("{ymd} · 今日到期"),
        Some(d) => format!("{ymd} 到期 · 剩余 {d} 天"),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct GcSummary {
    pub earliest_ymd: Option<String>,
    pub batch_amount: f64,
    pub unit: String,
    pub days: Option<i64>,
    pub active_count: usize,
    pub undated_count: usize,
}

pub fn summarize(c: &ChannelView, today: NaiveDate) -> GcSummary {
    let default_unit = if c.unit.is_empty() {
        "USD".to_string()
    } else {
        c.unit.clone()
    };
    let credits: Vec<&Credit> = c
        .google_cloud
        .as_ref()
        .map(|v| v.credits.iter().filter(|x| x.remaining > 0.0).collect())
        .unwrap_or_default();
    let mut dated: Vec<(&Credit, NaiveDate)> = credits
        .iter()
        .filter_map(|x| Some((*x, parse_ymd(x.expires_date.as_deref()?)?)))
        .collect();
    dated.sort_by_key(|(_, d)| *d);
    let undated_count = credits
        .iter()
        .filter(|x| x.expires_date.as_deref().and_then(parse_ymd).is_none())
        .count();
    let Some((first, earliest_date)) = dated.first().copied() else {
        return GcSummary {
            earliest_ymd: None,
            batch_amount: 0.0,
            unit: default_unit,
            days: None,
            active_count: credits.len(),
            undated_count,
        };
    };
    let batch_amount: f64 = dated
        .iter()
        .filter(|(_, d)| *d == earliest_date)
        .map(|(x, _)| x.remaining)
        .sum();
    let unit = if first.unit.is_empty() {
        default_unit
    } else {
        first.unit.clone()
    };
    GcSummary {
        earliest_ymd: first.expires_date.clone(),
        batch_amount,
        unit,
        days: Some((earliest_date - today).num_days()),
        active_count: credits.len(),
        undated_count,
    }
}

fn credit_row<'a>(
    t: Tokens,
    u: f32,
    credit: &'a Credit,
    default_unit: &str,
    today: NaiveDate,
) -> Element<'a, Msg> {
    let unit = if credit.unit.is_empty() {
        default_unit
    } else {
        credit.unit.as_str()
    };
    let exp = expiry_text(credit.expires_date.as_deref(), today);
    let warn = days_until(credit.expires_date.as_deref(), today).is_some_and(|d| d <= 7);
    container(
        column![
            row![
                text(&credit.name)
                    .size(body_px(11.5, u))
                    .color(t.tx)
                    .width(Length::Fill),
                num(fmt::money(Some(credit.remaining), unit), px(12.0, u))
                    .color(if credit.remaining > 0.0 { t.ok } else { t.tx3 }),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            text(&credit.scope).size(body_px(10.0, u)).color(t.tx4),
            text(exp)
                .size(body_px(10.5, u))
                .color(if warn { t.warn } else { t.tx2 }),
        ]
        .spacing(2),
    )
    .padding([6, 0])
    .width(Length::Fill)
    .into()
}

pub fn view<'a>(
    t: Tokens,
    u: f32,
    c: &'a ChannelView,
    busy: bool,
    now: i64,
) -> Element<'a, Msg> {
    let connected_view = c.google_cloud.as_ref().filter(|v| v.account.is_some());
    let connected = connected_view.is_some();
    let default_unit = if c.unit.is_empty() { "USD" } else { c.unit.as_str() };
    let today = local_date(now);

    let mut btns = row![button(
        text(if connected {
            "连接 / 切换结算账号"
        } else {
            "连接 Google Cloud"
        })
        .size(body_px(11.0, u))
        .color(if busy { t.tx4 } else { t.btn_text }),
    )
    .on_press_maybe((!busy).then_some(Msg::Detail(DetailMsg::GcLogin)))
    .style(theme::accent_btn(t))
    .padding([4, 10])]
    .spacing(5)
    .align_y(Alignment::Center);

    if connected {
        btns = btns.push(
            button(
                text(if busy { "处理中…" } else { "刷新余额" })
                    .size(body_px(11.0, u))
                    .color(if busy { t.tx4 } else { t.tx2 }),
            )
            .on_press_maybe((!busy).then_some(Msg::GoogleCloudRefresh))
            .style(theme::btn_style(t, false))
            .padding([4, 9]),
        );
        btns = btns.push(
            button(
                text(if busy { "断开中…" } else { "停止连接" })
                    .size(body_px(11.0, u))
                    .color(if busy { t.tx4 } else { t.bad }),
            )
            .on_press_maybe((!busy).then_some(Msg::Detail(DetailMsg::GcDisconnect)))
            .style(theme::btn_style(t, false))
            .padding([4, 9]),
        );
    }

    let mut col = column![card(
        t,
        column![
            btns,
            text("主动登录后读取 Google Cloud 赠金表。隐藏渠道或停止连接会停止自动刷新。登录保存在本机独立浏览器配置中。")
                .size(body_px(10.5, u))
                .color(t.tx3),
        ]
        .spacing(6)
        .into(),
    )]
    .spacing(6);

    if let Some(view) = connected_view {
        let account = view.account.as_deref().unwrap_or("");
        let sum = summarize(c, today);
        let mut sorted: Vec<&Credit> = view.credits.iter().collect();
        sorted.sort_by_key(|x| {
            x.expires_date
                .as_deref()
                .and_then(parse_ymd)
                .map(|d| d.num_days_from_ce())
                .unwrap_or(i32::MAX)
        });
        let mut parts = vec![
            format!("结算账号 {account}"),
            format!("共 {} 笔可用赠金", sorted.len()),
        ];
        if let Some(ymd) = &sum.earliest_ymd {
            parts.push(format!(
                "最早 {ymd} 到期 {}",
                fmt::money(Some(sum.batch_amount), &sum.unit)
            ));
        }
        if sum.undated_count > 0 {
            parts.push(format!("{} 笔日期未提供", sum.undated_count));
        }

        let mut sec = column![
            row![
                text("赠金明细与到期").size(body_px(11.0, u)).color(t.tx2),
                Space::with_width(Length::Fill),
                text("网页自动读取").size(body_px(10.0, u)).color(t.tx4),
            ]
            .align_y(Alignment::Center),
            text(format!("{}。", parts.join(" · ")))
                .size(body_px(10.5, u))
                .color(t.tx3),
        ]
        .spacing(4);

        if sorted.is_empty() {
            sec = sec.push(
                text("页面记录中没有状态为可用的赠金。")
                    .size(body_px(11.0, u))
                    .color(t.tx3),
            );
        } else {
            for credit in sorted {
                sec = sec.push(credit_row(t, u, credit, default_unit, today));
            }
        }
        sec = sec.push(
            text("到期日期自动读取自 Google Cloud 赠金表「结束日期」列。到期后保留 Google 最近上报的余额，刷新后核对。")
                .size(body_px(10.0, u))
                .color(t.tx4),
        );
        col = col.push(card(t, sec.into()));
    }

    if c.updated_at > 0 {
        col = col.push(
            text(format!(
                "余额查询于 {}{}",
                fmt::exact_local_time(c.updated_at),
                if c.stale { " · 上次快照" } else { "" }
            ))
            .size(body_px(10.0, u))
            .color(t.tx4),
        );
    }
    if let Some(err) = &c.error {
        col = col.push(text(err).size(body_px(10.5, u)).color(t.bad));
    }
    col.into()
}

use chrono::Datelike;

fn local_date(now: i64) -> NaiveDate {
    Local
        .timestamp_opt(now, 0)
        .single()
        .map(|d| d.date_naive())
        .unwrap_or_else(|| Local::now().date_naive())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokenscope_core::google_cloud::CreditView;

    fn credit(id: &str, remaining: f64, exp: Option<&str>) -> Credit {
        Credit {
            id: id.into(),
            name: id.into(),
            scope: "global".into(),
            unit: String::new(),
            remaining,
            expires_date: exp.map(str::to_string),
        }
    }

    #[test]
    fn summarize_aggregates_same_day_batch_and_falls_back_to_usd() {
        let mut c = ChannelView::default();
        c.id = "google-cloud".into();
        c.unit = String::new();
        c.google_cloud = Some(CreditView {
            account: Some("01A2B3-C4D5E6-F70809".into()),
            credits: vec![
                credit("b", 120.0, Some("2026-12-20")),
                credit("a1", 80.0, Some("2026-12-10")),
                credit("a2", 45.5, Some("2026-12-10")),
                credit("empty", 0.0, Some("2026-12-05")),
                credit("nodate", 30.0, None),
            ],
        });
        let today = NaiveDate::from_ymd_opt(2026, 12, 4).unwrap();
        let sum = summarize(&c, today);
        assert_eq!(sum.earliest_ymd.as_deref(), Some("2026-12-10"));
        assert!((sum.batch_amount - 125.5).abs() < 1e-6);
        assert_eq!(sum.unit, "USD");
        assert_eq!(sum.days, Some(6));
        assert_eq!(sum.active_count, 4);
        assert_eq!(sum.undated_count, 1);
    }

    #[test]
    fn expiry_text_covers_expired_today_future_and_missing() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 4).unwrap();
        assert_eq!(expiry_text(None, today), "到期日期未提供");
        assert_eq!(
            expiry_text(Some("2026-12-01"), today),
            "2026-12-01 · 赠金已到期（待刷新核对）"
        );
        assert_eq!(expiry_text(Some("2026-12-04"), today), "2026-12-04 · 今日到期");
        assert_eq!(
            expiry_text(Some("2026-12-10"), today),
            "2026-12-10 到期 · 剩余 6 天"
        );
    }
}
