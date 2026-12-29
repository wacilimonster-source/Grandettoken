//! 每日签到中心折叠分区：活动详情、30 天日历带 + 90 天流水表、签到设置。

use iced::widget::{button, column, container, row, tooltip, Space};
use iced::{Alignment, Border, Element, Length};
use tokenscope_core::checkin::{CheckinCfg, CheckinDef, CHECKINS};
use tokenscope_core::store::CheckinRow;

use crate::theme::{self, body_px, card_style, semibold, txt as text, Tokens};
use crate::ui::manage::checkin::CheckinCtx;
use crate::ui::manage::checkin_text::{
    activity_label, channel_name, day_cell_style, is_done_today, outcome_color, outcome_word,
};
use crate::Msg;

struct ActEntry {
    id: String,
    channel: String,
    region: String,
    scope: &'static str,
    title: String,
    status: String,
    observed_at: Option<i64>,
    can_try: bool,
}

fn collect_activity_entries(
    active_defs: &[(&CheckinDef, CheckinCfg, bool)],
    now: i64,
    busy: Option<&str>,
) -> Vec<ActEntry> {
    let mut entries = Vec::new();
    for (def, entry, _) in active_defs {
        let today = tokenscope_core::checkin::cycle_day(now, def.day_roll_hour);
        let done = is_done_today(entry, &today);
        let act_ready = tokenscope_runtime::checkin::activity_ready_today(entry, &today);
        let waiting = entry.next_try_at.is_some_and(|t| t > now);
        let ch_busy = busy.is_some_and(|b| b == def.id || b == "*");
        let can_try = entry.enabled && (!done || act_ready) && !waiting && !ch_busy;
        let def_region = if def.id == "qoder" { "国际版" } else { "国内版" };

        let is_qoder = matches!(def.id, "qoder" | "qoder-cn");
        let qoder_hist: Vec<_> = if is_qoder {
            entry
                .activity_history
                .iter()
                .filter(|item| match entry.last_activity_check_at {
                    Some(ts) => item.observed_at == Some(ts),
                    None => item.observed_at.is_none_or(|t| t <= 0 || now - t < 24 * 3600),
                })
                .collect()
        } else {
            Vec::new()
        };

        if !qoder_hist.is_empty() {
            for item in qoder_hist {
                let can_claim = matches!(
                    item.action_type.as_str(),
                    "CLAIM_BENEFIT" | "CLAIM_BEFIT"
                ) && item.claim_status.as_str() == "CLAIMABLE";
                let status = if can_claim {
                    "claimable"
                } else {
                    match item.claim_status.as_str() {
                        "CLAIMABLE" => "manual",
                        "CLAIMED" => "claimed",
                        "EXPIRED" | "ENDED" => "inactive",
                        _ => "unknown",
                    }
                };
                entries.push(ActEntry {
                    id: def.id.to_string(),
                    channel: def.name.to_string(),
                    region: def_region.to_string(),
                    scope: "账号级",
                    title: if item.title.is_empty() {
                        "Qoder 活动".into()
                    } else {
                        item.title.clone()
                    },
                    status: status.into(),
                    observed_at: item.observed_at.filter(|&t| t > 0),
                    can_try,
                });
            }
            continue;
        }

        let act = entry.activity_state.as_ref().filter(|a| a.period == today);
        let region = match act.map(|a| a.region.as_str()) {
            Some("Global") => "国际版",
            Some("CN") => "国内版",
            _ => def_region,
        };
        let scope = match act.map(|a| a.scope.as_str()) {
            Some("device") => "设备级",
            _ => "账号级",
        };
        entries.push(ActEntry {
            id: def.id.to_string(),
            channel: def.name.to_string(),
            region: region.to_string(),
            scope,
            title: act
                .map(|a| a.title.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "等待首次状态检查".into()),
            status: act
                .map(|a| a.status.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "unknown".into()),
            observed_at: act.and_then(|a| a.observed_at.filter(|&t| t > 0)),
            can_try,
        });
    }
    entries
}

pub(super) fn activity_section<'a>(
    t: Tokens,
    u: f32,
    ctx: &CheckinCtx<'a>,
    active_defs: &[(&CheckinDef, CheckinCfg, bool)],
    now: i64,
) -> Element<'a, Msg> {
    let entries = collect_activity_entries(active_defs, now, ctx.busy);
    let is_action = |s: &str| matches!(s, "claimable" | "manual" | "confirming" | "unknown");
    let is_done = |s: &str| matches!(s, "claimed" | "device_used" | "inactive");

    let n_claim = entries.iter().filter(|x| x.status == "claimable").count();
    let n_manual = entries.iter().filter(|x| x.status == "manual").count();
    let n_confirm = entries.iter().filter(|x| x.status == "confirming").count();
    let n_done_ok = entries
        .iter()
        .filter(|x| matches!(x.status.as_str(), "claimed" | "device_used"))
        .count();
    let n_actionable = entries.iter().filter(|x| is_action(&x.status)).count();
    let n_completed = entries.iter().filter(|x| is_done(&x.status)).count();

    let mut af = row![].spacing(4);
    for (i, lbl) in [
        (0u8, format!("全部 {}", entries.len())),
        (1, format!("需处理 {n_actionable}")),
        (2, format!("已完成 {n_completed}")),
    ] {
        af = af.push(
            button(text(lbl).size(body_px(10.5, u)))
                .on_press(Msg::SetCheckinActFilter(i))
                .style(theme::btn_tone(
                    t,
                    if ctx.act_filter == i {
                        theme::BtnTone::Chip(true)
                    } else {
                        theme::BtnTone::Quiet
                    },
                ))
                .padding([2, 8]),
        );
    }

    let mut list = column![
        row![
            semibold("活动状态", body_px(11.5, u)).color(t.tx),
            Space::with_width(Length::Fill),
            text(format!(
                "可领取 {n_claim} · 客户端参与 {n_manual} · 确认中 {n_confirm} · 已确认 {n_done_ok}"
            ))
            .size(body_px(10.0, u))
            .color(t.tx3),
        ]
        .align_y(Alignment::Center),
        af,
    ]
    .spacing(6);

    let visible: Vec<&ActEntry> = entries
        .iter()
        .filter(|item| match ctx.act_filter {
            1 => is_action(&item.status),
            2 => is_done(&item.status),
            _ => true,
        })
        .collect();

    if visible.is_empty() {
        list = list.push(
            text("当前筛选下没有活动 · 点「全部」看所有")
                .size(body_px(11.0, u))
                .color(t.tx3),
        );
    } else {
        for item in visible {
            let time = item
                .observed_at
                .map(crate::ui::fmt::local_hhmm)
                .unwrap_or_else(|| "尚未检查".into());
            let mut foot = row![
                text(time).size(body_px(10.0, u)).color(t.tx4),
                Space::with_width(Length::Fill),
            ]
            .align_y(Alignment::Center);
            if item.status == "claimable" {
                foot = foot.push(
                    button(text("领取").size(body_px(10.0, u)))
                        .on_press_maybe(item.can_try.then(|| Msg::CheckinNow(item.id.clone())))
                        .style(theme::btn_tone(t, theme::BtnTone::Accent))
                        .padding([2, 8]),
                );
            }
            list = list.push(
                container(
                    column![
                        row![
                            text(format!("{} · {} / {}", item.channel, item.region, item.scope))
                                .size(body_px(10.0, u))
                                .color(t.tx3)
                                .width(Length::Fill),
                            text(activity_label(&item.status))
                                .size(body_px(10.0, u))
                                .color(outcome_color(t, &item.status)),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center),
                        text(item.title.clone()).size(body_px(11.0, u)).color(t.tx),
                        foot,
                    ]
                    .spacing(3),
                )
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
                }),
            );
        }
    }

    container(list)
        .padding([8, 10])
        .width(Length::Fill)
        .style(move |_| card_style(t))
        .into()
}

/// 计算单渠道近 30 天日历统计 `(done30, miss30)`（对齐 `app-checkin.js:739-747`）。
pub(crate) fn calendar_stats(
    entry: &CheckinCfg,
    def: &CheckinDef,
    rows: &[tokenscope_core::store::CheckinDayAgg],
    first_ts: Option<i64>,
    now: i64,
) -> (Vec<(String, &'static str)>, usize, usize) {
    let today = tokenscope_core::checkin::cycle_day(now, def.day_roll_hour);
    let enabled_since = entry.enabled_since.or(first_ts);
    let expect_from = enabled_since
        .map(|ts| tokenscope_core::checkin::cycle_day(ts, def.day_roll_hour))
        .unwrap_or_default();
    let mut cells = Vec::with_capacity(30);
    let mut done30 = 0usize;
    let mut miss30 = 0usize;
    for offset in (0..30).rev() {
        let day = tokenscope_core::checkin::cycle_day(now - offset * 86_400, def.day_roll_hour);
        let expected =
            entry.enabled && !expect_from.is_empty() && expect_from.as_str() <= day.as_str();
        let agg = rows.iter().find(|d| d.day == day);
        let status = tokenscope_core::checkin::day_status(
            agg.map(|a| a.outcome.as_str()),
            expected,
            day == today,
        );
        if day != today && matches!(status, "claimed" | "already" | "inactive" | "manual") {
            done30 += 1;
        }
        if matches!(status, "missed" | "failed") {
            miss30 += 1;
        }
        cells.push((day, status));
    }
    (cells, done30, miss30)
}

pub(super) fn history_section<'a>(
    t: Tokens,
    u: f32,
    ctx: &CheckinCtx<'a>,
    active_defs: &[(&CheckinDef, CheckinCfg, bool)],
    now: i64,
) -> Element<'a, Msg> {
    if let Some(err) = ctx.load_error {
        return row![
            text(format!("读取记录失败：{err}"))
                .size(body_px(11.0, u))
                .color(t.bad)
                .width(Length::Fill),
            button(text("重试").size(body_px(10.5, u)))
                .on_press(Msg::LoadCheckinCenter)
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([2, 8]),
        ]
        .align_y(Alignment::Center)
        .into();
    }

    let mut bands = column![
        text("最近 30 天（绿=领到/已签/无活动，蓝=客户端活动/今天，黄=失败，灰=漏签，空框=无记录）")
            .size(body_px(10.0, u))
            .color(t.tx3),
    ]
    .spacing(6);

    for (def, entry, _) in active_defs {
        let rows = ctx
            .days_by_channel
            .iter()
            .find(|(id, _)| id == def.id)
            .map(|(_, v)| v.as_slice())
            .unwrap_or(&[]);
        let first_ts = ctx.first_ts.get(def.id).copied();
        let (cells, done30, miss30) = calendar_stats(entry, def, rows, first_ts, now);
        let mut band = row![].spacing(2);
        for (day, status) in cells {
            let (bg, bd) = day_cell_style(t, status);
            let cell = container(Space::with_width(Length::Fixed(8.0)))
                .height(Length::Fixed(14.0))
                .style(move |_| container::Style {
                    background: Some(bg.into()),
                    border: Border {
                        color: bd,
                        width: 1.0,
                        radius: 2.0.into(),
                    },
                    ..Default::default()
                });
            let tip = container(
                text(format!("{day} · {}", outcome_word(status)))
                    .size(body_px(10.0, u))
                    .color(t.tx),
            )
            .padding([3, 6])
            .style(move |_| card_style(t));
            band = band.push(tooltip(cell, tip, tooltip::Position::Top).gap(3.0));
        }
        let sum = if miss30 > 0 {
            format!("完成 {done30} · 漏 {miss30}")
        } else {
            format!("完成 {done30}")
        };
        bands = bands.push(
            column![
                row![
                    text(def.name).size(body_px(11.0, u)).color(t.tx2),
                    Space::with_width(Length::Fill),
                    text(sum).size(body_px(10.0, u)).color(t.tx4),
                ],
                band,
            ]
            .spacing(3),
        );
    }

    let filter = if ctx.filter.is_empty() { "all" } else { ctx.filter };
    let mut all_chips: Vec<(String, String)> =
        vec![("all".into(), format!("全部 {}", ctx.history.len()))];
    for def in CHECKINS {
        all_chips.push((def.id.to_string(), def.name.to_string()));
    }
    let mut chip_rows = column![].spacing(4);
    for chunk in all_chips.chunks(4) {
        let mut r = row![].spacing(4);
        for (id, label) in chunk {
            r = r.push(
                button(text(label.clone()).size(body_px(10.5, u)))
                    .on_press(Msg::SetCheckinFilter(id.clone()))
                    .style(theme::btn_tone(
                        t,
                        if filter == id.as_str() {
                            theme::BtnTone::Chip(true)
                        } else {
                            theme::BtnTone::Quiet
                        },
                    ))
                    .padding([2, 7]),
            );
        }
        chip_rows = chip_rows.push(r);
    }

    let filtered: Vec<&(String, CheckinRow)> = ctx
        .history
        .iter()
        .filter(|(ch, _)| filter == "all" || ch == filter)
        .collect();
    let limit = ctx.hist_limit.max(20).min(120);
    let mut table = column![chip_rows].spacing(4);
    if filtered.is_empty() {
        table = table.push(text("当前筛选下没有流水").size(body_px(11.0, u)).color(t.tx3));
    }
    for (ch, r) in filtered.iter().take(limit) {
        let detail_txt = r.detail.as_deref().unwrap_or("").trim();
        let truncated = detail_txt.chars().count() > 24;
        let detail_node: Element<'a, Msg> = if truncated {
            let tip = container(text(detail_txt).size(body_px(10.0, u)).color(t.tx))
                .padding([4, 7])
                .max_width(320.0)
                .style(move |_| card_style(t));
            tooltip(
                text(crate::ui::fmt::ellipsis(detail_txt, 24))
                    .size(body_px(10.0, u))
                    .color(t.tx4)
                    .width(Length::Fill),
                tip,
                tooltip::Position::Top,
            )
            .gap(4.0)
            .into()
        } else {
            text(detail_txt)
                .size(body_px(10.0, u))
                .color(t.tx4)
                .width(Length::Fill)
                .into()
        };
        table = table.push(
            row![
                text(format!("{} {}", r.day, crate::ui::fmt::local_hhmm(r.ts)))
                    .size(body_px(10.0, u))
                    .color(t.tx3)
                    .width(Length::Fixed(94.0)),
                text(channel_name(ch))
                    .size(body_px(10.0, u))
                    .color(t.tx2)
                    .width(Length::Fixed(64.0)),
                text(outcome_word(&r.outcome))
                    .size(body_px(10.0, u))
                    .color(outcome_color(t, &r.outcome))
                    .width(Length::Fixed(48.0)),
                text(
                    r.credits
                        .map(|c| format!("+{}", crate::ui::fmt::points(c)))
                        .unwrap_or_default(),
                )
                .size(body_px(10.0, u))
                .color(t.tx2)
                .width(Length::Fixed(38.0)),
                detail_node,
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        );
    }
    if filtered.len() > limit {
        let remain = filtered.len() - limit;
        table = table.push(
            row![
                button(text(format!("加载更多（剩余 {remain} 条）")).size(body_px(10.5, u)))
                    .on_press(Msg::Manage(
                        crate::ui::manage::ManageUiMsg::CheckinLoadMoreHistory,
                    ))
                    .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                    .padding([3, 9]),
                Space::with_width(Length::Fill),
            ]
            .align_y(Alignment::Center),
        );
    }

    column![
        container(bands)
            .padding([8, 10])
            .width(Length::Fill)
            .style(move |_| card_style(t)),
        container(table)
            .padding([8, 10])
            .width(Length::Fill)
            .style(move |_| card_style(t)),
    ]
    .spacing(6)
    .into()
}
