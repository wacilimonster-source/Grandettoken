//! 每日签到中心（1:1 对齐原版 `app-checkin.js`：今日进度+本月已领、逐渠道状态行、活动详情、30 天日历、90 天流水与签到设置）。

use std::collections::HashMap;

use iced::widget::{button, column, container, row, Space};
use iced::{Alignment, Border, Element, Length};
use tokenscope_core::checkin::CHECKINS;
use tokenscope_core::config::Config;
use tokenscope_core::store::{CheckinDayAgg, CheckinRow};

use crate::theme::{self, body_px, card_style, semibold, text_btn, txt as text, Tokens};
use crate::ui::manage::checkin_sections::{activity_section, history_section};
use crate::ui::manage::checkin_text::{activity_label, ck_row_status, is_done_today, CkBtn};
use crate::ui::widgets::{switch, switch_maybe};
use crate::Msg;

pub struct CheckinCtx<'a> {
    pub cfg: &'a Config,
    pub days_by_channel: &'a [(String, Vec<CheckinDayAgg>)],
    pub history: &'a [(String, CheckinRow)],
    pub first_ts: &'a HashMap<String, i64>,
    pub month_credits: f64,
    pub load_error: Option<&'a str>,
    pub filter: &'a str,
    pub act_filter: u8,
    pub busy: Option<&'a str>,
    pub note: &'a str,
    pub act_open: bool,
    pub hist_open: bool,
    pub cfg_open: bool,
    pub hist_limit: usize,
}

fn fold_header<'a>(t: Tokens, u: f32, open: bool, title: &'a str, sec: u8) -> Element<'a, Msg> {
    button(
        row![
            text(if open { "▾" } else { "▸" })
                .size(body_px(11.0, u))
                .color(t.tx3),
            semibold(title, body_px(12.5, u)).color(t.tx2),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .on_press(Msg::ToggleCheckinSection(sec))
    .style(text_btn(t))
    .padding([4, 2])
    .width(Length::Fill)
    .into()
}

pub fn view<'a>(t: Tokens, u: f32, ctx: CheckinCtx<'a>) -> Element<'a, Msg> {
    let now = tokenscope_core::fetch::now_ts();
    let mut active_defs = Vec::new();
    let mut done_count = 0usize;
    for def in CHECKINS {
        let entry = ctx.cfg.checkin.get(def.id).cloned().unwrap_or_default();
        let hidden = ctx.cfg.hidden_channels.iter().any(|h| h == def.id);
        if entry.enabled && !hidden {
            let today = tokenscope_core::checkin::cycle_day(now, def.day_roll_hour);
            let done = is_done_today(&entry, &today);
            if done {
                done_count += 1;
            }
            active_defs.push((def, entry, done));
        }
    }
    // 稳定排序：未完成排前，同类保持 CHECKINS 原顺序。
    active_defs.sort_by_key(|(_, _, done)| *done);
    let all_done = !active_defs.is_empty() && done_count >= active_defs.len();

    let mut head_row = row![
        semibold(
            if all_done {
                format!("✓ {done_count}/{}", active_defs.len())
            } else {
                format!("今日进度 {done_count}/{}", active_defs.len())
            },
            body_px(13.0, u),
        )
        .color(if all_done { t.ok } else { t.tx }),
        Space::with_width(Length::Fill),
        text(format!(
            "本月已领 {} 分",
            crate::ui::fmt::points(ctx.month_credits)
        ))
        .size(body_px(11.5, u))
        .color(t.tx3),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    if !all_done && !active_defs.is_empty() {
        head_row = head_row.push(
            button(
                text(if ctx.busy.is_some() { "签到中…" } else { "全部签到" })
                    .size(body_px(11.0, u)),
            )
            .on_press_maybe(ctx.busy.is_none().then_some(Msg::CheckinAll))
            .style(theme::btn_tone(t, theme::BtnTone::Accent))
            .padding([4, 10]),
        );
    }

    let mut col = column![
        semibold("今日签到", body_px(12.5, u)).color(t.tx2),
        container(head_row)
            .padding([9, 12])
            .width(Length::Fill)
            .style(move |_| card_style(t)),
    ]
    .spacing(8);

    if !ctx.note.is_empty() {
        col = col.push(text(ctx.note).size(body_px(11.0, u)).color(t.tx2));
    }

    for (def, entry, _) in &active_defs {
        let today = tokenscope_core::checkin::cycle_day(now, def.day_roll_hour);
        let busy = ctx.busy.is_some_and(|b| b == def.id || b == "*");
        let row_st = ck_row_status(entry, &today, now, busy);
        let border_col = if row_st.warn { t.warn } else { t.line };

        let mut status_row = row![
            text(row_st.text)
                .size(body_px(11.5, u))
                .color(if row_st.warn { t.warn } else { t.tx2 })
                .width(Length::Fill),
        ]
        .spacing(6)
        .align_y(Alignment::Center);

        if let Some(btn) = row_st.btn {
            status_row = status_row.push(match btn {
                CkBtn::Login => button(text("去登录").size(body_px(10.5, u)))
                    .on_press(Msg::CheckinLogin(def.id.to_string()))
                    .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                    .padding([3, 9]),
                CkBtn::Enable => button(text("开启监测").size(body_px(10.5, u)))
                    .on_press(Msg::ToggleCheckinEnabled(def.id.to_string()))
                    .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                    .padding([3, 9]),
                CkBtn::Run {
                    label,
                    accent,
                    disabled,
                } => button(text(label).size(body_px(10.5, u)))
                    .on_press_maybe((!disabled).then(|| Msg::CheckinNow(def.id.to_string())))
                    .style(theme::btn_tone(
                        t,
                        if accent && !disabled {
                            theme::BtnTone::Accent
                        } else {
                            theme::BtnTone::Quiet
                        },
                    ))
                    .padding([3, 9]),
            });
        }

        let mut ch_col = column![
            semibold(def.name, body_px(12.0, u)).color(t.tx),
            container(status_row)
                .padding([8, 10])
                .width(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(t.bg2.into()),
                    border: Border {
                        color: border_col,
                        width: 1.0,
                        radius: 8.0.into(),
                    },
                    ..Default::default()
                }),
        ]
        .spacing(4);

        if let Some(act) = entry.activity_state.as_ref().filter(|a| a.period == today) {
            let scope = if act.scope == "device" { "设备级" } else { "账号级" };
            let region = match act.region.as_str() {
                "Global" => "国际版",
                "CN" => "国内版",
                _ => "",
            };
            let meta = if region.is_empty() {
                scope.to_string()
            } else {
                format!("{region} / {scope}")
            };
            ch_col = ch_col.push(
                text(format!(
                    "活动监测 · {} · {} · {meta}",
                    act.title,
                    activity_label(&act.status)
                ))
                .size(body_px(10.5, u))
                .color(t.tx3),
            );
        } else if matches!(def.id, "qoder" | "qoder-cn") {
            if let Some(latest) = &entry.latest_activity {
                if !latest.title.is_empty() {
                    ch_col = ch_col.push(
                        text(format!("活动监测 · {}", latest.title))
                            .size(body_px(10.5, u))
                            .color(t.tx3),
                    );
                }
            }
        }
        col = col.push(ch_col);
    }

    col = col.push(fold_header(t, u, ctx.act_open, "活动详情", 0));
    if ctx.act_open {
        col = col.push(activity_section(t, u, &ctx, &active_defs, now));
    }

    col = col.push(fold_header(
        t,
        u,
        ctx.hist_open,
        "签到记录（30 天日历与 90 天流水）",
        1,
    ));
    if ctx.hist_open {
        col = col.push(history_section(t, u, &ctx, &active_defs, now));
    }

    let cfg_open = ctx.cfg_open || active_defs.is_empty();
    col = col.push(fold_header(t, u, cfg_open, "签到设置", 2));
    if cfg_open {
        col = col.push(settings_section(t, u, &ctx));
    }

    col.into()
}

fn settings_section<'a>(t: Tokens, u: f32, ctx: &CheckinCtx<'a>) -> Element<'a, Msg> {
    let mut cfg_col = column![
        text("先开启「启用」才会参与今日签到与自动签到；隐藏的渠道也会自动跳过。")
            .size(body_px(10.5, u))
            .color(t.tx3),
    ]
    .spacing(6);
    for def in CHECKINS {
        let entry = ctx.cfg.checkin.get(def.id).cloned().unwrap_or_default();
        cfg_col = cfg_col.push(
            row![
                text(def.name)
                    .size(body_px(12.0, u))
                    .color(t.tx)
                    .width(Length::Fill),
                text("启用").size(body_px(10.5, u)).color(t.tx3),
                switch(
                    t,
                    u,
                    entry.enabled,
                    Msg::ToggleCheckinEnabled(def.id.to_string()),
                ),
                text("自动")
                    .size(body_px(10.5, u))
                    .color(if entry.enabled { t.tx3 } else { t.tx4 }),
                switch_maybe(
                    t,
                    u,
                    entry.enabled && entry.auto,
                    entry
                        .enabled
                        .then(|| Msg::ToggleCheckinAuto(def.id.to_string())),
                ),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        );
    }
    container(cfg_col)
        .padding([8, 10])
        .width(Length::Fill)
        .style(move |_| card_style(t))
        .into()
}
