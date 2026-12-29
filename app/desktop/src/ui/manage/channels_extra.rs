//! 渠道管理页子模块：Antigravity 多账号分组卡、申请制额度配置与新增自定义渠道表单。

use std::collections::HashMap;

use iced::widget::{button, column, container, row, text_input, Space};
use iced::{Alignment, Border, Element, Length};
use tokenscope_core::config::Config;
use tokenscope_core::fetch::ChannelView;

use crate::logos;
use crate::theme::{self, body_px, card_style, px, semibold, text_btn, txt as text, Tokens};
use crate::ui::manage::channels::ChannelFormState;
use crate::ui::widgets::{dot, switch, DotKind};
use crate::Msg;

fn ag_account_status_line(c: &ChannelView, now: i64) -> String {
    let status = if c.auth_label == tokenscope_core::antigravity_accounts::REMOTE_SYNC_LABEL {
        tokenscope_core::antigravity_accounts::REMOTE_SYNC_LABEL
    } else if c.stale {
        "上次记录"
    } else {
        "当前账号"
    };
    let at = if c.updated_at > 0 {
        let same_day = crate::ui::fmt::local_ymd(c.updated_at) == crate::ui::fmt::local_ymd(now);
        let hhmm = crate::ui::fmt::local_hhmm(c.updated_at);
        if same_day {
            format!("今天 {hhmm}")
        } else {
            let ymd = crate::ui::fmt::local_ymd(c.updated_at);
            let md = ymd.get(5..).unwrap_or(ymd.as_str()).replace('-', "/");
            format!("{md} {hhmm}")
        }
    } else {
        "时间未知".to_string()
    };
    let err = c
        .error
        .as_deref()
        .filter(|e| !e.trim().is_empty())
        .map(|e| format!(" · {e}"))
        .unwrap_or_default();
    format!("{status} · {at}{err}")
}

/// Antigravity 多账号分组卡（含分组级上移/下移与组内账号互换）。
#[allow(clippy::too_many_arguments)]
pub(super) fn antigravity_card<'a>(
    t: Tokens,
    u: f32,
    cfg: &'a Config,
    accounts: &[&'a ChannelView],
    slot_idx: usize,
    total_slots: usize,
    ag_names: &'a HashMap<String, String>,
    ag_path: &'a str,
    open: bool,
    now: i64,
) -> Element<'a, Msg> {
    let ag_hidden = cfg.hidden_channels.iter().any(|h| h == "antigravity");
    let active_count = accounts
        .iter()
        .filter(|c| !c.hidden && !cfg.hidden_channels.iter().any(|h| h == &c.id))
        .count();
    let sub = if ag_hidden {
        "已隐藏 · 停止 CLI 采集，历史记录保留".to_string()
    } else if accounts.is_empty() {
        "尚未检测到 Antigravity 账号 · 点开配置 CLI 路径".to_string()
    } else {
        format!("已检测到 {} 个账号（{} 个显示中）", accounts.len(), active_count)
    };
    let dot_kind = if ag_hidden || accounts.is_empty() {
        DotKind::Off
    } else if accounts.iter().any(|c| !c.stale && c.valid) {
        DotKind::Ok
    } else {
        DotKind::Stale
    };
    let head = row![
        button(
            row![
                logos::channel_logo(
                    t,
                    "antigravity",
                    "AG",
                    "Antigravity",
                    "#4285f4",
                    px(28.0, u),
                    !ag_hidden && !accounts.is_empty(),
                ),
                column![
                    row![
                        semibold("Antigravity", body_px(13.0, u))
                            .color(if ag_hidden { t.tx3 } else { t.tx }),
                        dot(t, dot_kind, u),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                    text(sub).size(body_px(11.0, u)).color(t.tx3),
                ]
                .spacing(2)
                .width(Length::Fill),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        )
        .on_press(Msg::ToggleChannelCard("__antigravity__".into()))
        .style(text_btn(t))
        .padding([3, 2])
        .width(Length::Fill),
        button(text(if ag_hidden { "恢复" } else { "隐藏" }).size(body_px(11.0, u)))
            .on_press(Msg::ToggleChannelHidden("antigravity".into()))
            .style(theme::btn_tone(t, theme::BtnTone::Eye(ag_hidden)))
            .padding([4, 9]),
        button(
            text(if open { "▾" } else { "▸" })
                .size(body_px(12.0, u))
                .color(t.tx3),
        )
        .on_press(Msg::ToggleChannelCard("__antigravity__".into()))
        .style(text_btn(t))
        .padding([3, 6]),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let mut card = column![head].spacing(8);
    if open {
        card = card.push(
            row![
                button(text("分组上移 ↑").size(body_px(10.5, u)))
                    .on_press_maybe((slot_idx > 0).then(|| Msg::MoveChannel("antigravity".into(), -1)))
                    .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                    .padding([3, 7]),
                button(text("分组下移 ↓").size(body_px(10.5, u)))
                    .on_press_maybe(
                        (slot_idx + 1 < total_slots)
                            .then(|| Msg::MoveChannel("antigravity".into(), 1)),
                    )
                    .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                    .padding([3, 7]),
                Space::with_width(Length::Fill),
            ]
            .spacing(5)
            .align_y(Alignment::Center),
        );
        card = card.push(
            text("账号名最多 24 字、只影响本机显示；隐藏整个分组后停止 CLI 采集。")
                .size(body_px(10.5, u))
                .color(t.tx3),
        );
        for (acc_idx, &c) in accounts.iter().enumerate() {
            let draft = ag_names.get(&c.id).map(String::as_str).unwrap_or("");
            let hidden = c.hidden || cfg.hidden_channels.iter().any(|h| h == &c.id);
            let tag = c.id.strip_prefix("antigravity:").unwrap_or(c.name.as_str());
            let can_up = acc_idx > 0;
            let can_down = acc_idx + 1 < accounts.len();
            card = card.push(
                container(
                    column![
                        row![
                            text(c.name.as_str()).size(body_px(12.0, u)).color(t.tx),
                            text(format!("· {}", crate::ui::fmt::ellipsis(tag, 12)))
                                .size(body_px(10.0, u))
                                .color(t.tx4),
                            Space::with_width(Length::Fill),
                            button(
                                text(if hidden { "恢复显示" } else { "隐藏账号卡" })
                                    .size(body_px(10.0, u)),
                            )
                            .on_press(Msg::ToggleChannelHidden(c.id.clone()))
                            .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                            .padding([2, 6]),
                            button(text("↑").size(body_px(10.0, u)))
                                .on_press_maybe(can_up.then(|| Msg::MoveChannel(c.id.clone(), -1)))
                                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                                .padding([2, 5]),
                            button(text("↓").size(body_px(10.0, u)))
                                .on_press_maybe(can_down.then(|| Msg::MoveChannel(c.id.clone(), 1)))
                                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                                .padding([2, 5]),
                        ]
                        .spacing(4)
                        .align_y(Alignment::Center),
                        text(ag_account_status_line(c, now))
                            .size(body_px(10.0, u))
                            .color(if c.error.is_some() { t.warn } else { t.tx3 }),
                        row![
                            text_input("账号备注（最多 24 字）", draft)
                                .on_input(move |v| Msg::AgNameDraft(c.id.clone(), v))
                                .on_submit(Msg::AgSaveName(c.id.clone()))
                                .width(Length::Fill)
                                .style(theme::input_style(t)),
                            button(text("保存").size(body_px(10.5, u)))
                                .on_press(Msg::AgSaveName(c.id.clone()))
                                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                                .padding([3, 8]),
                        ]
                        .spacing(5)
                        .align_y(Alignment::Center),
                    ]
                    .spacing(4),
                )
                .padding([6, 8])
                .width(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(t.bg3.into()),
                    border: Border {
                        color: t.line,
                        width: 1.0,
                        radius: 7.0.into(),
                    },
                    ..Default::default()
                }),
            );
        }
        let has_custom_path = !ag_path.trim().is_empty()
            || cfg
                .antigravity_cli_path
                .as_deref()
                .is_some_and(|p| !p.trim().is_empty());
        let mut path_row = row![
            text("CLI 路径").size(body_px(10.5, u)).color(t.tx3),
            text_input("留空 = 自动探测 agy.exe", ag_path)
                .on_input(Msg::AgPathDraft)
                .on_submit(Msg::AgSavePath)
                .width(Length::Fill)
                .style(theme::input_style(t)),
            button(text("保存").size(body_px(10.5, u)))
                .on_press(Msg::AgSavePath)
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([3, 8]),
        ]
        .spacing(4)
        .align_y(Alignment::Center);
        if has_custom_path {
            path_row = path_row.push(
                button(text("自动探测").size(body_px(10.5, u)))
                    .on_press(Msg::AgClearPath)
                    .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                    .padding([3, 7]),
            );
        }
        card = card.push(path_row);
    }
    container(card)
        .padding([8, 12])
        .width(Length::Fill)
        .style(move |_| card_style(t))
        .into()
}

/// 金额型渠道的「申请制额度」配置区（对齐原版 `claimChannels`）。
pub(super) fn claim_section<'a>(
    t: Tokens,
    u: f32,
    c: &'a ChannelView,
    cfg: &'a Config,
    form: &'a ChannelFormState,
) -> Element<'a, Msg> {
    if c.kind != tokenscope_core::providers::Kind::Amount || c.id == "google-cloud" {
        return Space::with_height(0).into();
    }
    let claim = cfg.claim_channels.get(&c.id);
    let enabled = claim.map(|x| x.enabled).unwrap_or(false);
    let mut col = column![
        row![
            column![
                text("按周期申请额度").size(body_px(11.5, u)).color(t.tx2),
                text("开启后按单次额度计算剩余比例与可申请倒计时")
                    .size(body_px(10.0, u))
                    .color(t.tx4),
            ]
            .spacing(1)
            .width(Length::Fill),
            switch(t, u, enabled, Msg::ToggleClaimEnabled(c.id.clone())),
        ]
        .align_y(Alignment::Center),
    ]
    .spacing(5);
    if enabled {
        let amt_val = form
            .claim_amount
            .get(&c.id)
            .cloned()
            .unwrap_or_else(|| format!("{:.0}", claim.map(|x| x.amount).unwrap_or(200.0)));
        let days_val = form
            .claim_days
            .get(&c.id)
            .cloned()
            .unwrap_or_else(|| claim.map(|x| x.min_interval_days).unwrap_or(14).to_string());
        let date_val = form
            .claim_date
            .get(&c.id)
            .cloned()
            .unwrap_or_else(|| {
                c.claim
                    .as_ref()
                    .and_then(|cl| cl.last_claim_at)
                    .or_else(|| claim.and_then(|x| x.manual_last_at))
                    .filter(|ts| *ts > 0)
                    .map(crate::ui::fmt::local_ymd)
                    .unwrap_or_default()
            });
        let has_manual_date = claim.and_then(|x| x.manual_last_at).is_some();
        let id_amt = c.id.clone();
        let id_days = c.id.clone();
        let id_date = c.id.clone();
        col = col.push(
            row![
                text("单次额度").size(body_px(10.5, u)).color(t.tx3),
                text_input("200", &amt_val)
                    .on_input(move |v| Msg::ClaimAmountDraft(id_amt.clone(), v))
                    .on_submit(Msg::SaveClaimConfig(c.id.clone()))
                    .width(Length::Fixed(64.0))
                    .style(theme::input_style(t)),
                text("间隔(天)").size(body_px(10.5, u)).color(t.tx3),
                text_input("14", &days_val)
                    .on_input(move |v| Msg::ClaimDaysDraft(id_days.clone(), v))
                    .on_submit(Msg::SaveClaimConfig(c.id.clone()))
                    .width(Length::Fixed(48.0))
                    .style(theme::input_style(t)),
                Space::with_width(Length::Fill),
                button(text("保存").size(body_px(10.5, u)))
                    .on_press(Msg::SaveClaimConfig(c.id.clone()))
                    .style(theme::btn_tone(t, theme::BtnTone::Accent))
                    .padding([3, 9]),
            ]
            .spacing(5)
            .align_y(Alignment::Center),
        );
        let mut date_row = row![
            text("上次申请").size(body_px(10.5, u)).color(t.tx3),
            text_input("YYYY-MM-DD", &date_val)
                .on_input(move |v| Msg::ClaimDateDraft(id_date.clone(), v))
                .on_submit(Msg::SaveClaimConfig(c.id.clone()))
                .width(Length::Fixed(104.0))
                .style(theme::input_style(t)),
            button(text("今天申请").size(body_px(10.5, u)))
                .on_press(Msg::ClaimMarkToday(c.id.clone()))
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([3, 8]),
        ]
        .spacing(5)
        .align_y(Alignment::Center);
        if has_manual_date {
            date_row = date_row.push(
                button(text("清除手动值").size(body_px(10.5, u)))
                    .on_press(Msg::ClaimClearManual(c.id.clone()))
                    .style(text_btn(t))
                    .padding([3, 6]),
            );
        }
        col = col.push(date_row);
    }
    container(col)
        .padding([6, 8])
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(t.bg3.into()),
            border: Border {
                color: t.line,
                width: 1.0,
                radius: 7.0.into(),
            },
            ..Default::default()
        })
        .into()
}
