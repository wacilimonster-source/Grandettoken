//! 渠道卡共用口径：状态点、主副数字、状态轨与名称徽标。

use iced::widget::{button, container, row, Space};
use iced::{Alignment, Color, Element, Length};
use tokenscope_core::config::Config;
use tokenscope_core::fetch::ChannelView;
use tokenscope_core::providers::{Kind, Window};
use tokenscope_core::view::{FormRow, Tone, ViewState};

use super::cards_layout::{double, single};
pub(super) use super::cards_rail::rail_of;
use super::cards_rail::{
    ag_account_status, checkin_badge, claim_tail, grant_line, is_antigravity, main_window,
    window_reset_ts,
};
use super::cards_thumb::thumbnail;
use crate::theme::{self, body_px, card_btn_style, px, txt as text, Tokens};
use crate::ui::detail::codex;
use crate::ui::fmt;
use crate::ui::widgets::DotKind;
use crate::window_form::PanelLayout;
use crate::Msg;

pub struct CardCtx<'a> {
    pub t: Tokens,
    pub u: f32,
    pub cfg: &'a Config,
    pub now: i64,
    pub focused: bool,
    pub layout: PanelLayout,
}

pub fn card<'a>(ctx: &CardCtx<'a>, c: &'a ChannelView, r: FormRow) -> Element<'a, Msg> {
    match ctx.layout {
        PanelLayout::Single => single(ctx, c, r),
        PanelLayout::Double => double(ctx, c, r),
        PanelLayout::Thumbnail => thumbnail(ctx, c, r),
    }
}

pub fn tone_color(t: Tokens, tone: Tone) -> Color {
    match tone {
        Tone::Ok => t.tx,
        Tone::Warn => t.warn,
        Tone::Bad => t.bad,
        Tone::Off => t.tx3,
    }
}

pub fn tone_word(tone: Tone) -> &'static str {
    match tone {
        Tone::Ok => "正常",
        Tone::Warn => "预警",
        Tone::Bad => "告急",
        Tone::Off => "无数据",
    }
}

/// 统一状态点颜色口径（对齐 `app-core.js:530-538`）：
/// 未配置=Off；Antigravity 陈旧或失联=Stale；限流/告急=Bad；预警=Warn；正常=Ok。
pub fn dot_kind(c: &ChannelView, r: &FormRow) -> DotKind {
    if !c.has_key {
        return DotKind::Off;
    }
    if is_antigravity(&c.id) && c.stale {
        return DotKind::Stale;
    }
    if !c.valid && !c.stale {
        return DotKind::Stale;
    }
    if c.limited {
        return DotKind::Bad;
    }
    if c.stale {
        return DotKind::Warn;
    }
    match r.state {
        ViewState::Limited | ViewState::Exhausted | ViewState::Auth => DotKind::Bad,
        ViewState::Error => DotKind::Stale,
        ViewState::Stale => DotKind::Warn,
        ViewState::NoKey => DotKind::Off,
        ViewState::Fresh => match r.tone {
            Tone::Ok => DotKind::Ok,
            Tone::Warn => DotKind::Warn,
            Tone::Bad => DotKind::Bad,
            Tone::Off => DotKind::Off,
        },
    }
}

pub fn main_text(c: &ChannelView, cfg: &Config) -> String {
    if !c.has_key {
        return "——".into();
    }
    let Some(rem) = c.remaining else {
        return "——".into();
    };
    match c.kind {
        Kind::Percent => {
            // 原版大数字取主窗（Codex 周窗），限流告警仍看 binding_window。
            let base = main_window(c).map(|w| w.remain_percent).unwrap_or(rem);
            format!("{:.1}%", fmt::pct(base, cfg.show_used))
        }
        Kind::Points => {
            let unit = if c.unit.is_empty() || c.unit == "credits" {
                "分"
            } else {
                c.unit.as_str()
            };
            format!("{}{unit}", fmt::points(rem))
        }
        Kind::Amount => fmt::money(Some(rem), &c.unit),
    }
}

pub(super) fn binding<'a>(c: &'a ChannelView) -> Option<&'a Window> {
    tokenscope_core::view::binding_window(c)
}

pub(super) fn secondary_of(c: &ChannelView, r: &FormRow, now: i64) -> String {
    if !c.has_key {
        return match c.auth_source.as_str() {
            "app" => format!("未检测到 {} 登录信息", c.name),
            "web" => format!("未登录 {}", c.name),
            _ => "未配置密钥".into(),
        };
    }
    if r.state == ViewState::Auth {
        return c.error.clone().unwrap_or_else(|| "登录凭据已失效".into());
    }
    if r.state == ViewState::Error {
        return c
            .error
            .clone()
            .map(|e| format!("取数失败 · {e}"))
            .unwrap_or_else(|| "取数失败 · 点开看原因".into());
    }
    if is_antigravity(&c.id) && c.id != "antigravity" {
        return ag_account_status(c, now, false);
    }
    if c.stale {
        return r
            .secondary
            .clone()
            .unwrap_or_else(|| format!("{}前的快照", fmt::countdown(now - c.updated_at)));
    }
    if c.id == "codex" && !c.windows.is_empty() {
        if !codex::is_free(c) {
            if let Some(rc) = &c.reset_credits {
                let cards = rc
                    .available_count
                    .map(|n| format!("{n} 张"))
                    .unwrap_or_else(|| "未知".into());
                return format!("重置卡 {cards}");
            }
        }
        return String::new();
    }
    if c.limited {
        return "已限流".into();
    }
    if c.kind == Kind::Points {
        if let Some(gl) = grant_line(c) {
            return gl;
        }
        if !c.expiry_stale {
            let end = super::metrics::end_of_window(7, now);
            let soon: f64 = c
                .expiring
                .iter()
                .filter(|e| e.amount > 0.0 && e.at > now && e.at < end)
                .map(|e| e.amount)
                .sum();
            if soon > 0.0 {
                return format!("近 7 天将过期 {} 分", fmt::points(soon));
            }
        }
        return if !c.expiry_complete || c.expiry_stale {
            if c.expiring.is_empty() {
                "未提供到期明细".into()
            } else {
                "到期信息不完整".into()
            }
        } else if !c.expiring.is_empty() {
            "近 7 天无到期".into()
        } else {
            "没有待到期积分".into()
        };
    }
    if let Some(cl) = &c.claim {
        return format!("本轮额度 {}{}", fmt::money(Some(cl.amount), "CNY"), claim_tail(cl));
    }
    if let Some(peak) = &c.peak {
        return if peak.holiday {
            "法定节假日 · 全天谷价".into()
        } else if peak.weekend {
            "周末 · 全天谷价".into()
        } else if peak.peak {
            "高峰价".into()
        } else {
            "谷价中".into()
        };
    }
    if c.kind == Kind::Amount && c.day.is_some() {
        return format!("今日 {}", fmt::money(c.day, &c.unit));
    }
    String::new()
}

pub(super) fn sub_value_of(c: &ChannelView, r: &FormRow, cfg: &Config, now: i64) -> String {
    if !c.has_key {
        return match c.auth_source.as_str() {
            "app" => "需打开应用".into(),
            "web" => "待登录".into(),
            _ => "待配置".into(),
        };
    }
    // Codex 付费版（非免费版）右侧固定显示 5 小时窗副值。
    if c.id == "codex" && !codex::is_free(c) && c.remaining.is_some() {
        let mw = main_window(c);
        let five = c.windows.iter().find(|w| w.key == "5h" || w.label == "5 小时");
        if let (Some(mw), Some(fh)) = (mw, five) {
            if mw.key == "weekly" || mw.label == "本周" {
                let v = fmt::pct(fh.remain_percent.clamp(0.0, 100.0), cfg.show_used);
                let mode = if cfg.show_used { "已用" } else { "剩余" };
                return format!("5 小时{mode} {v:.1}%");
            }
        }
    }
    if r.state == ViewState::Error {
        return if c.updated_at > 0 {
            fmt::age_text(c.updated_at, now)
        } else {
            "未连上".into()
        };
    }
    if r.state == ViewState::Stale || c.stale {
        return fmt::age_text(c.updated_at, now);
    }
    if is_antigravity(&c.id) {
        if let Some(mw) = main_window(c) {
            let mode = if cfg.show_used { "已用" } else { "剩余" };
            return format!("{}{mode}", mw.label);
        }
    }
    if c.kind == Kind::Percent {
        if let Some(mw) = main_window(c) {
            return match window_reset_ts(mw) {
                Some(at) if at > now => format!("{}窗 · {}", mw.label, fmt::reset_short(at - now)),
                _ => format!("{}窗", mw.label),
            };
        }
        if let Some(rem) = c.remaining {
            return format!("剩 {:.1}%", fmt::pct(rem, cfg.show_used));
        }
    }
    if let Some(peak) = &c.peak {
        if let Some(at) = peak.next_change_at.filter(|at| *at > now) {
            let left = fmt::reset_short(at - now);
            return if peak.peak {
                format!("{left}后转谷价")
            } else if peak.weekend || peak.holiday {
                format!("距下次高峰 {left}")
            } else {
                format!("{left}后转高峰")
            };
        }
    }
    if let Some(cl) = &c.claim {
        if cl.amount > 0.0 {
            if let Some(rem) = c.remaining {
                return format!("剩 {:.0}%", (rem / cl.amount * 100.0).clamp(0.0, 100.0));
            }
        }
    }
    String::new()
}

pub(super) fn badge<'a>(_t: Tokens, u: f32, text_value: String, color: Color) -> Element<'a, crate::Msg> {
    container(text(text_value).size(body_px(9.5, u)).color(color))
        .padding([0, 4])
        .style(move |_| container::Style {
            background: Some(theme::hexa(0x000000, 0.0).into()),
            border: iced::Border {
                color,
                width: 1.0,
                radius: 3.0.into(),
            },
            ..Default::default()
        })
        .into()
}

pub(super) fn name_badges<'a>(ctx: &CardCtx<'a>, c: &'a ChannelView, r: &FormRow) -> Element<'a, Msg> {
    let t = ctx.t;
    let u = ctx.u;
    let mut badges = row![].spacing(px(4.0, u)).align_y(Alignment::Center);
    let mut any = false;
    let is_old = c.stale || r.state == ViewState::Stale || (c.has_key && !c.valid && !c.stale);
    let qualifier = if is_antigravity(&c.id) && !is_old && c.has_key {
        None
    } else {
        r.qualifier.as_deref().filter(|q| *q != "~")
    };
    if let Some(q) = qualifier {
        let color = if matches!(r.tone, Tone::Warn | Tone::Bad) {
            tone_color(t, r.tone)
        } else {
            t.tx2
        };
        badges = badges.push(badge(t, u, q.to_string(), color));
        any = true;
    } else if ctx.cfg.text_tone {
        badges = badges.push(badge(t, u, tone_word(r.tone).into(), tone_color(t, r.tone)));
        any = true;
    }
    // 套餐档位只认 Codex（避免误把 OpenCode Go 的「套餐」字段当订阅徽章）。
    if let Some(plan) = codex::plan_label(c) {
        if !qualifier.is_some_and(|q| q.eq_ignore_ascii_case(&plan)) {
            badges = badges.push(badge(t, u, plan, t.tx2));
            any = true;
        }
    }
    if let Some(ck) = checkin_badge(t, c, ctx.cfg, r, ctx.now) {
        let col = ck.color;
        let el: Element<'a, Msg> = match ck.action {
            Some(msg) => button(text(ck.label).size(body_px(9.5, u)).color(col))
                .on_press(msg)
                .style(move |_, status| {
                    let bg = match status {
                        button::Status::Hovered => theme::mix(t.bg2, col, 0.20),
                        _ => theme::mix(t.bg2, col, 0.08),
                    };
                    button::Style {
                        background: Some(bg.into()),
                        text_color: col,
                        border: iced::Border {
                            color: col,
                            width: 1.0,
                            radius: 3.0.into(),
                        },
                        ..Default::default()
                    }
                })
                .padding([0, 4])
                .into(),
            None => badge(t, u, ck.label, col),
        };
        badges = badges.push(el);
        any = true;
    }
    if any {
        badges.into()
    } else {
        Space::with_width(0).into()
    }
}

pub(super) fn open_button<'a>(
    ctx: &CardCtx<'a>,
    c: &ChannelView,
    r: &FormRow,
    inner: Element<'a, Msg>,
) -> Element<'a, Msg> {
    let t = ctx.t;
    let tone_col = if c.stale {
        Some(t.bad)
    } else {
        match r.tone {
            Tone::Bad => Some(t.bad),
            Tone::Warn => Some(t.warn),
            _ => None,
        }
    };
    let border_color = if ctx.focused {
        t.ac
    } else if let Some(col) = tone_col {
        theme::mix(t.line, col, 0.30)
    } else {
        t.line
    };
    let focused = ctx.focused;
    button(inner)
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
