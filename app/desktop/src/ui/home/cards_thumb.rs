//! 缩略布局渠道卡：1:1 对齐原版 `panel-layout.js` + `panel-layout.css` 实机。

use iced::widget::{button, column, container, row, tooltip, Space};
use iced::{Alignment, Element, Length};
use tokenscope_core::config::Config;
use tokenscope_core::fetch::ChannelView;
use tokenscope_core::providers::{AccountExpiryState, Kind, Window};
use tokenscope_core::view::{self, FormRow, Tone, ViewInput, ViewState};

use super::cards::{dot_kind, main_text, rail_of, secondary_of, sub_value_of, tone_color, CardCtx};
use super::cards_rail::{
    ag_account_status, gc_rail, is_antigravity, main_window, reset_window, weekly_reset_thumb,
    window_reset_ts,
};
use crate::logos;
use crate::theme::{self, body_px, card_btn_style, num, px, semibold, txt as text};
use crate::ui::detail::codex;
use crate::ui::fmt;
use crate::ui::widgets::dot;
use crate::Msg;

/// 缩略布局的 Antigravity 投影（AGENTS.md §8.5）：
/// 只用 Gemini 周窗与 5h 窗，不混入 Claude/GPT 限流。
pub(crate) fn thumbnail_projection(
    c: &ChannelView,
    cfg: &Config,
    now: i64,
) -> Option<(ChannelView, FormRow)> {
    if !is_antigravity(&c.id) {
        return None;
    }
    let gemini_windows: Vec<_> = c
        .windows
        .iter()
        .filter(|w| w.key == "gemini-weekly" || w.key == "gemini-5h")
        .cloned()
        .collect();
    if gemini_windows.is_empty() {
        return None;
    }
    let mut proj = c.clone();
    proj.limited = gemini_windows
        .iter()
        .any(|w| w.status == "rate-limited" || w.remain_percent <= 0.0);
    proj.remaining = gemini_windows
        .iter()
        .find(|w| w.key == "gemini-weekly" || w.main)
        .or_else(|| gemini_windows.first())
        .map(|w| w.remain_percent);
    proj.windows = gemini_windows;
    let r = view::row_of(&proj, None, &ViewInput::from_cfg(cfg, now));
    Some((proj, r))
}

fn thumb_win_pct(w: Option<&Window>, show_used: bool) -> String {
    match w {
        Some(w) if w.remain_percent.is_finite() => {
            format!(
                "{:.0}%",
                fmt::pct(w.remain_percent.clamp(0.0, 100.0), show_used)
            )
        }
        _ => "未知".into(),
    }
}

fn thumb_window_time(w: &Window, suffix: &str, now: i64) -> String {
    match window_reset_ts(w) {
        None => "重置未知".into(),
        Some(at) if at <= now => "待刷新".into(),
        Some(at) => format!("{}{suffix}", fmt::reset_tight_short(at - now)),
    }
}

/// 计算缩略卡底部双段 `(left, right, warn)`，供渲染与单元测试复用。
pub(crate) fn thumb_status(
    c: &ChannelView,
    r: &FormRow,
    cfg: &Config,
    now: i64,
) -> (String, String, bool) {
    let mw = if c.kind == Kind::Percent {
        main_window(c)
    } else {
        None
    };
    let archived_account = is_antigravity(&c.id) && c.id != "antigravity" && c.valid && c.stale;
    let auth =
        r.state == ViewState::Auth || c.recovery.as_ref().is_some_and(|rec| rec.phase == "auth");
    let failed = c.has_key && !c.valid && !c.stale;
    let is_old = c.stale || r.state == ViewState::Stale || failed;

    if !c.has_key || failed || (is_old && !archived_account) || auth {
        let state = if !c.has_key {
            "待登录/配置"
        } else if auth {
            "登录失效"
        } else if failed && c.remaining.is_none() {
            "读取失败"
        } else {
            "数据已旧"
        };
        return (state.into(), String::new(), auth || failed);
    }

    if c.id == "codex" {
        if let Some(mw) = mw {
            let short = c
                .windows
                .iter()
                .find(|w| w.key == "5h" || w.label == "5 小时");
            let cards = c.reset_credits.as_ref().and_then(|rc| rc.available_count);
            if codex::is_free(c) {
                return (
                    format!("免费版·{}窗", mw.label),
                    thumb_window_time(mw, "后重置", now),
                    false,
                );
            }
            if let Some(sh) = short {
                if sh.status == "rate-limited" || sh.remain_percent <= 0.0 {
                    let card_s = cards
                        .map(|n| n.to_string())
                        .unwrap_or_else(|| "未知".into());
                    return (
                        format!("5h 已耗尽 · 卡 {card_s}"),
                        thumb_window_time(sh, "后恢复", now),
                        true,
                    );
                }
            }
            let card_s = cards
                .map(|n| format!("{n} 张"))
                .unwrap_or_else(|| "未知".into());
            let mode = if cfg.show_used { "已用" } else { "剩" };
            return (
                format!("重置卡 {card_s}"),
                format!("5h{mode} {}", thumb_win_pct(short, cfg.show_used)),
                false,
            );
        }
    }

    if is_antigravity(&c.id) {
        let short = c.windows.iter().find(|w| w.key == "gemini-5h");
        let limited = c
            .windows
            .iter()
            .find(|w| w.status == "rate-limited" || w.remain_percent <= 0.0);
        let mode = if cfg.show_used { "用" } else { "剩" };
        let left = format!("G5h{mode} {}", thumb_win_pct(short, cfg.show_used));
        let right = if c.id != "antigravity" {
            ag_account_status(c, now, true)
        } else if let Some(lw) = limited {
            format!("限流 {}", thumb_window_time(lw, "后恢复", now))
        } else if archived_account {
            let overdue = c
                .windows
                .iter()
                .any(|w| window_reset_ts(w).is_some_and(|at| at <= now));
            if overdue {
                "重置待刷新".into()
            } else {
                String::new()
            }
        } else if let Some(sw) = short {
            thumb_window_time(sw, "后重置", now)
        } else {
            String::new()
        };
        return (left, right, limited.is_some());
    }

    if c.limited {
        let (rl, _, _) = rail_of(c, r, cfg, now);
        let msg = if rl.is_empty() {
            secondary_of(c, r, now)
        } else {
            rl
        };
        return (format!("限流 · {msg}"), String::new(), true);
    }

    if c.id == "google-cloud" {
        return gc_rail(c, now, true);
    }

    if c.kind == Kind::Points {
        let next_pt = if c.stale || c.expiry_stale {
            None
        } else {
            c.expiring
                .iter()
                .filter(|e| e.amount > 0.0 && e.at > now)
                .min_by_key(|e| e.at)
        };
        let next_acc = c
            .account_expiry
            .as_ref()
            .filter(|a| a.state == AccountExpiryState::Dated)
            .and_then(|a| a.at)
            .filter(|at| *at > now);
        if let Some(acc_at) = next_acc {
            if next_pt.is_none_or(|pt| acc_at <= pt.at) {
                let warn = fmt::day_index(acc_at, now) <= 7;
                return ("账户额度到期".into(), fmt::expiry_date(acc_at, now), warn);
            }
        }
        if let Some(pt) = next_pt {
            let unit = if c.unit.is_empty() || c.unit == "credits" {
                "分"
            } else {
                c.unit.as_str()
            };
            let warn = fmt::day_index(pt.at, now) <= 7;
            return (
                format!("{} {unit}将到期", fmt::points(pt.amount)),
                fmt::expiry_date(pt.at, now),
                warn,
            );
        }
        return rail_of(c, r, cfg, now);
    }

    if let Some(mw) = mw {
        return ("重置".into(), thumb_window_time(mw, "后重置", now), false);
    }

    if c.kind == Kind::Amount {
        let left = match c.day {
            Some(d) => format!("今日 {}", fmt::money(Some(d), &c.unit)),
            None => secondary_of(c, r, now),
        };
        let right = if let Some(cl) = &c.claim {
            if cl.amount > 0.0 {
                if let Some(rem) = c.remaining {
                    format!("剩 {:.0}%", (rem / cl.amount * 100.0).clamp(0.0, 100.0))
                } else {
                    String::new()
                }
            } else {
                String::new()
            }
        } else if c.peak.is_some() {
            sub_value_of(c, r, cfg, now)
        } else {
            String::new()
        };
        let warn = c.claim.as_ref().is_some_and(|cl| cl.shortage_risk);
        return (left, right, warn);
    }

    rail_of(c, r, cfg, now)
}

pub(super) fn thumbnail<'a>(ctx: &CardCtx<'a>, c: &'a ChannelView, r: FormRow) -> Element<'a, Msg> {
    let projected = thumbnail_projection(c, ctx.cfg, ctx.now);
    let (view_c, view_r): (&ChannelView, &FormRow) = match &projected {
        Some((pc, pr)) => (pc, pr),
        None => (c, &r),
    };
    let t = ctx.t;
    let u = ctx.u;
    let archived_account =
        is_antigravity(&view_c.id) && view_c.id != "antigravity" && view_c.valid && view_c.stale;
    let failed = view_c.has_key && !view_c.valid && !view_c.stale;
    let is_old = view_c.stale || view_r.state == ViewState::Stale || failed;
    let auth = view_r.state == ViewState::Auth
        || view_c
            .recovery
            .as_ref()
            .is_some_and(|rec| rec.phase == "auth");

    let main_color = if !view_c.has_key || view_c.remaining.is_none() || is_old {
        t.tx3
    } else {
        tone_color(t, view_r.tone)
    };
    let tilde = if is_old && view_c.has_key && view_c.remaining.is_some() {
        "~"
    } else {
        ""
    };
    let (short_name, name_truncated) = if view_c.id == "google-cloud" {
        ("Gemini · GCP".to_string(), false)
    } else {
        (
            fmt::ellipsis_cols(&view_c.name, 16),
            fmt::display_width(&view_c.name) > 16,
        )
    };
    let name_box = container(
        semibold(short_name, px(12.0, u))
            .color(t.tx)
            .wrapping(iced::widget::text::Wrapping::None),
    )
    .width(Length::Fill)
    .clip(true);
    let name_el: Element<'a, Msg> = if name_truncated {
        tooltip(
            name_box,
            container(text(&c.name).size(body_px(10.5, u)).color(t.tx))
                .padding([4, 7])
                .style(move |_| theme::card_style(t)),
            tooltip::Position::Top,
        )
        .gap(4.0)
        .into()
    } else {
        name_box.into()
    };

    let top_row = row![
        logos::channel_logo(
            t,
            &view_c.id,
            &view_c.short,
            &view_c.name,
            &view_c.color,
            px(20.0, u),
            view_c.has_key && view_c.valid,
        ),
        name_el,
        dot(t, dot_kind(view_c, view_r), u),
    ]
    .spacing(px(6.0, u))
    .align_y(Alignment::Center);

    let mw = if view_c.kind == Kind::Percent {
        main_window(view_c)
    } else {
        None
    };
    let caption = if let Some(w) = mw {
        let base = if is_antigravity(&view_c.id) {
            if w.key == "gemini-weekly" {
                "Gemini周"
            } else if w.key == "gemini-5h" {
                "Gemini5h"
            } else {
                w.label.as_str()
            }
        } else {
            w.label.as_str()
        };
        format!(
            "{base}{}",
            if ctx.cfg.show_used {
                "已用"
            } else {
                "剩余"
            }
        )
    } else if view_c.id == "google-cloud" {
        "赠金余额".into()
    } else if view_c.kind == Kind::Percent {
        if ctx.cfg.show_used {
            "已用额度"
        } else {
            "剩余额度"
        }
        .into()
    } else {
        "余额".into()
    };

    let weekly = if (view_c.id == "codex" || is_antigravity(&view_c.id))
        && view_c.has_key
        && !failed
        && (!is_old || archived_account)
        && !auth
    {
        weekly_reset_thumb(view_c, ctx.now)
    } else {
        None
    };
    let mut left_mid = column![text(caption)
        .size(body_px(10.5, u))
        .color(t.tx2)
        .wrapping(iced::widget::text::Wrapping::None)]
    .spacing(0);
    if let Some(wr) = weekly {
        let wr_label = text(wr)
            .size(body_px(9.5, u))
            .color(t.tx3)
            .wrapping(iced::widget::text::Wrapping::None);
        if let Some(at) = reset_window(view_c).and_then(window_reset_ts) {
            let tip = container(
                text(format!("精确重置：{}", fmt::exact_local_time(at)))
                    .size(body_px(10.0, u))
                    .color(t.tx),
            )
            .padding([4, 7])
            .style(move |_| theme::card_style(t));
            left_mid = left_mid.push(tooltip(wr_label, tip, tooltip::Position::Top).gap(4.0));
        } else {
            left_mid = left_mid.push(wr_label);
        }
    }
    let val_str = main_text(view_c, ctx.cfg);
    let val_size = if val_str.chars().count() >= 9 {
        px(16.5, u)
    } else if val_str.chars().count() >= 7 {
        px(18.5, u)
    } else {
        px(20.5, u)
    };
    // 陈旧波浪号为空时不生成文本节点。
    let mut value_row = row![].align_y(Alignment::Center);
    if !tilde.is_empty() {
        value_row = value_row.push(text(tilde).size(val_size).color(main_color));
    }
    value_row = value_row.push(num(val_str, val_size).color(main_color));
    let mid_row = row![
        container(left_mid).clip(true),
        Space::with_width(Length::Fill),
        value_row,
    ]
    .spacing(px(4.0, u))
    .align_y(Alignment::Center);

    let (st_left, st_right, st_warn) = thumb_status(view_c, view_r, ctx.cfg, ctx.now);
    let bottom_color = if matches!(view_r.state, ViewState::Limited | ViewState::Auth) {
        t.bad
    } else if st_warn {
        t.warn
    } else {
        t.tx3
    };
    let st_left_cols = if st_right.is_empty() { 22 } else { 14 };
    let mut bottom_row = row![container(
        text(fmt::ellipsis_cols(&st_left, st_left_cols))
            .size(body_px(10.0, u))
            .color(bottom_color)
            .wrapping(iced::widget::text::Wrapping::None),
    )
    .width(Length::Fill)
    .clip(true),]
    .spacing(px(4.0, u))
    .align_y(Alignment::Center);
    // 右侧结尾为空时不生成文本节点；带周重置或积分到期时补充精确时间悬浮提示。
    if !st_right.is_empty() {
        let right_el = super::cards_layout::hint_tip(
            t,
            u,
            text(st_right)
                .size(body_px(10.0, u))
                .color(bottom_color)
                .wrapping(iced::widget::text::Wrapping::None),
            super::cards_layout::rail_right_tip(view_c, ctx.now),
        );
        bottom_row = bottom_row.push(right_el);
    }

    let body = column![top_row, mid_row, bottom_row]
        .spacing(px(4.0, u))
        .padding([px(6.0, u), px(8.0, u)]);

    // 缩略卡片不对普通临期积分卡加琥珀外框（对齐原版 panel-layout.css:57），仅聚焦或真正告警态高亮。
    let focused = ctx.focused;
    let border_color = if focused {
        t.ac
    } else if matches!(view_r.state, ViewState::Limited | ViewState::Auth)
        || (view_r.tone == Tone::Bad && !view_c.stale && view_c.kind != Kind::Points)
    {
        theme::mix(t.line, t.bad, 0.35)
    } else {
        t.line
    };
    button(body)
        .on_press(Msg::OpenDetail(c.id.clone()))
        .style(move |theme, status| {
            let mut s = card_btn_style(t)(theme, status);
            if focused {
                s.border.color = t.ac;
                s.border.width = 1.5;
            } else {
                s.border.color = border_color;
            }
            s
        })
        .padding(0)
        .width(Length::Fill)
        .into()
}
