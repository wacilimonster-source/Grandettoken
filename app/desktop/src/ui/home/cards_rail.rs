//! 渠道卡专用文案与状态轨：Google Cloud 赠金、Antigravity 账号/5h、Codex 重置日期、积分到账、申请制与签到徽标。

use chrono::NaiveDate;
use iced::Color;
use tokenscope_core::config::Config;
use tokenscope_core::fetch::{local_day_of, ChannelView, ClaimState};
use tokenscope_core::providers::{AccountExpiryState, Kind, Window};
use tokenscope_core::view::{FormRow, ViewState};

use crate::theme::Tokens;
use crate::ui::detail::codex;
use crate::ui::fmt;
use crate::ui::manage::ManageTab;
use crate::Msg;

pub fn is_antigravity(id: &str) -> bool {
    id == "antigravity" || id.starts_with("antigravity:")
}

pub fn window_reset_ts(w: &Window) -> Option<i64> {
    w.resets_at
        .as_deref()
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.timestamp())
}

pub fn main_window<'a>(c: &'a ChannelView) -> Option<&'a Window> {
    c.windows.iter().find(|w| w.main).or_else(|| c.windows.first())
}

pub fn reset_window(c: &ChannelView) -> Option<&Window> {
    if is_antigravity(&c.id) {
        // AGENTS.md §8.1: Antigravity 周重置只取 Gemini 周池，缺失不借短窗。
        c.windows.iter().find(|w| w.key == "gemini-weekly")
    } else if c.id == "codex" {
        let free = codex::is_free(c);
        c.windows
            .iter()
            .find(|w| w.key == "weekly" || w.label == "本周")
            .or_else(|| {
                if free {
                    main_window(c)
                } else {
                    c.windows.iter().find(|w| w.key == "monthly" || w.label.contains("月"))
                }
            })
    } else {
        None
    }
}

/// Codex / Antigravity 的绝对重置日期（常规卡片状态轨右侧）：`月重置 2027-1-02 周六` / `周重置 明天`。
pub fn absolute_reset(c: &ChannelView, now: i64) -> Option<String> {
    let w = reset_window(c)?;
    let month = w.key == "monthly" || w.label.contains("月");
    let head = if month { "月重置" } else { "周重置" };
    let Some(at) = window_reset_ts(w) else {
        return Some(format!("{head}未知"));
    };
    if at <= now {
        return Some(format!("{head}待刷新"));
    }
    Some(format!("{head} {}", fmt::date_label(at, now)))
}

/// 缩略卡片中行下方的重置日期行：`2027-1-03 周日重置` / `12-05 明天重置`。
pub fn weekly_reset_thumb(c: &ChannelView, now: i64) -> Option<String> {
    let w = reset_window(c)?;
    let month = w.key == "monthly" || w.label.contains("月") || codex::is_free(c);
    let head = if month { "月重置" } else { "周重置" };
    let Some(at) = window_reset_ts(w) else {
        return Some(format!("{head}未知"));
    };
    if at <= now {
        return Some(format!("{head}待刷新"));
    }
    Some(format!("{}重置", fmt::expiry_date(at, now)))
}

/// Antigravity 账号副标题与缩略右段（对齐 `antigravity.js:31-40`）。
pub fn ag_account_status(c: &ChannelView, now: i64, compact: bool) -> String {
    let status = if c.auth_label == tokenscope_core::antigravity_accounts::REMOTE_SYNC_LABEL {
        tokenscope_core::antigravity_accounts::REMOTE_SYNC_LABEL
    } else if c.stale {
        "上次记录"
    } else {
        "当前账号"
    };
    let same_day = c.updated_at > 0 && fmt::day_index(c.updated_at, now) == 0;
    if compact {
        let time = if c.updated_at <= 0 {
            "时间未知".to_string()
        } else if same_day {
            fmt::local_hhmm(c.updated_at)
        } else {
            fmt::local_md_slash(c.updated_at)
        };
        return format!("{status} {time}");
    }
    let at = if c.updated_at <= 0 {
        "时间未知".to_string()
    } else if same_day {
        format!("今天 {}", fmt::local_hhmm(c.updated_at))
    } else {
        format!("{} {}", fmt::local_md_slash(c.updated_at), fmt::local_hhmm(c.updated_at))
    };
    if let Some(err) = c.error.as_deref().filter(|e| !e.is_empty()) {
        format!("{status} · {at} · {err}")
    } else {
        format!("{status} · {at}")
    }
}

/// Antigravity 常规卡片状态轨：左侧 Gemini 5h 窗与倒计时，右侧 Gemini 周重置日期。
pub fn ag_rail(c: &ChannelView, cfg: &Config, now: i64) -> (String, String, bool) {
    let Some(w) = c.windows.iter().find(|w| w.key == "gemini-5h") else {
        return (
            "Gemini 5 小时窗口未提供".into(),
            absolute_reset(c, now).unwrap_or_default(),
            false,
        );
    };
    let exhausted = w.remain_percent <= 0.0 || w.status == "rate-limited";
    let val = format!("{:.1}%", fmt::pct(w.remain_percent.clamp(0.0, 100.0), cfg.show_used));
    let mode = if cfg.show_used { "已用" } else { "剩余" };
    let short_cd = match window_reset_ts(w) {
        Some(at) if at <= now => "重置待刷新".into(),
        Some(at) => fmt::reset_long(at - now),
        None => String::new(),
    };
    let mut left = format!("Gemini 5h {mode} {val}");
    if exhausted {
        left.push_str(" · 已耗尽");
    }
    if !short_cd.is_empty() {
        left.push_str(" · ");
        left.push_str(&short_cd);
    }
    let right = absolute_reset(c, now).unwrap_or_default();
    (left, right, exhausted || c.limited)
}

/// Google Cloud 赠金专用状态轨（对齐 `google-cloud.js:49-73`）。
pub fn gc_rail(c: &ChannelView, now: i64, thumbnail: bool) -> (String, String, bool) {
    let credits: Vec<_> = c
        .google_cloud
        .as_ref()
        .map(|g| g.credits.iter().filter(|x| x.remaining > 0.0).collect())
        .unwrap_or_default();
    if credits.is_empty() {
        return ("当前没有可用赠金".into(), String::new(), false);
    }
    let today_str = local_day_of(now);
    let today = NaiveDate::parse_from_str(&today_str, "%Y-%m-%d").ok();
    let parse_ymd = |s: &Option<String>| -> Option<(String, NaiveDate)> {
        let raw = s.as_deref()?.trim();
        let d = NaiveDate::parse_from_str(raw, "%Y-%m-%d").ok()?;
        Some((raw.to_string(), d))
    };
    let mut dated: Vec<_> = credits
        .iter()
        .filter_map(|cr| parse_ymd(&cr.expires_date).map(|(ymd, d)| (*cr, ymd, d)))
        .collect();
    dated.sort_by_key(|(_, _, d)| *d);
    let undated_count = credits.len() - dated.len();
    if dated.is_empty() {
        return if thumbnail {
            ("到期日期未提供".into(), String::new(), false)
        } else {
            let right = if credits.len() > 1 {
                format!("共 {} 笔", credits.len())
            } else {
                String::new()
            };
            ("赠金到期日期暂未提供".into(), right, false)
        };
    }
    let (earliest_ymd, earliest_date) = (dated[0].1.clone(), dated[0].2);
    let batch: Vec<_> = dated
        .iter()
        .filter(|(_, ymd, _)| *ymd == earliest_ymd)
        .map(|(cr, _, _)| *cr)
        .collect();
    let batch_amount: f64 = batch.iter().map(|cr| cr.remaining).sum();
    let unit = batch
        .first()
        .map(|cr| cr.unit.as_str())
        .filter(|u| !u.is_empty())
        .unwrap_or_else(|| if c.unit.is_empty() { "USD" } else { c.unit.as_str() });
    let days = today.map(|t| (earliest_date - t).num_days()).unwrap_or(0);
    let amt = fmt::money(Some(batch_amount), unit);
    let warn = days <= 7;
    if thumbnail {
        let left = if days < 0 {
            format!("{amt} 已到期")
        } else {
            format!("{amt} 将到期")
        };
        return (left, earliest_ymd, warn);
    }
    let left = if days < 0 {
        format!("{earliest_ymd} 已到期 · {amt}")
    } else if days == 0 {
        format!("今日到期 · {amt}")
    } else {
        format!("最近 {earliest_ymd} 到期 · {amt}")
    };
    let rel = if days < 0 {
        "待刷新核对".to_string()
    } else if days == 0 {
        "今日".to_string()
    } else {
        format!("剩余 {days} 天")
    };
    let right = if undated_count > 0 {
        format!("{rel} · {undated_count} 笔日期未知")
    } else if credits.len() > batch.len() {
        format!("{rel} · 共 {} 笔", credits.len())
    } else {
        rel
    };
    (left, right, warn)
}

/// 今日积分到账行（对齐 `app-rows.js:10-19`）。
pub fn grant_line(c: &ChannelView) -> Option<String> {
    let g = c.grant_today.as_ref()?;
    if g.has_activity {
        let time = g
            .last_at
            .map(|ts| format!(" · {}", fmt::local_hhmm(ts)))
            .unwrap_or_default();
        Some(format!("今日活跃 +{}{time}", fmt::points(g.activity_total)))
    } else if g.total > 0.0 {
        Some(format!("今日新增 +{} · 非活跃", fmt::points(g.total)))
    } else {
        Some("今日未获取积分".into())
    }
}

/// 申请制额度副标题尾段（对齐 `app-core.js:444-450`）。
pub fn claim_tail(cl: &ClaimState) -> String {
    match cl.days_until_eligible {
        None => " · 未记录申请时间".into(),
        Some(_) if cl.eligible => " · 现在可申请".into(),
        Some(days) => format!(" · 再等 {days} 天可申请"),
    }
}

/// 积分账户级到期（无逐笔时的兜底，对齐 `app-rows.js:294-303`）。
pub fn points_account_fallback(c: &ChannelView, now: i64) -> Option<(String, String, bool)> {
    let acc = c.account_expiry.as_ref()?;
    match acc.state {
        AccountExpiryState::Dated => {
            let at = acc.at.filter(|a| *a > now)?;
            let days = fmt::day_index(at, now).max(0);
            Some((
                format!("账户额度 {} {} 到期", fmt::local_mmdd(at), fmt::local_hhmm(at)),
                format!("剩 {days} 天"),
                days <= 7,
            ))
        }
        AccountExpiryState::Never => Some(("账户额度不过期".into(), "逐笔到期未知".into(), false)),
        AccountExpiryState::Exhausted | AccountExpiryState::Unknown => None,
    }
}

pub struct CheckinBadge {
    pub label: String,
    pub color: Color,
    pub action: Option<Msg>,
}

/// 卡片签到徽标（对齐 `app-checkin.js:271-325`）：区分可点击「可领」与各类状态文案。
pub fn checkin_badge(
    t: Tokens,
    c: &ChannelView,
    cfg: &Config,
    r: &FormRow,
    now: i64,
) -> Option<CheckinBadge> {
    if c.hidden || !r.checkin.enabled {
        return None;
    }
    let today = tokenscope_runtime::checkin::cycle_day_of(&c.id, now);
    let ck = cfg.checkin.get(&c.id);
    let same_day = ck.and_then(|s| s.last_day.as_deref()) == Some(today.as_str());
    let outcome = if same_day {
        ck.and_then(|s| s.last_code.as_deref()).unwrap_or("")
    } else {
        ""
    };
    let activity = ck
        .and_then(|s| s.activity_state.as_ref())
        .filter(|a| a.period == today);
    let can_try = ck
        .map(|s| {
            (!s.blocks_today(&today, crate::APP_VERSION)
                || tokenscope_runtime::checkin::activity_ready_today(s, &today))
                && s.next_try_at.is_none_or(|at| at <= now)
        })
        .unwrap_or(true);
    let make = |label: &str, color: Color, action: Option<Msg>| {
        Some(CheckinBadge {
            label: label.to_string(),
            color,
            action,
        })
    };
    if let Some(act) = activity {
        match act.status.as_str() {
            "claimable" => {
                return if can_try {
                    make("可领", t.ac, Some(Msg::CheckinNow(c.id.clone())))
                } else {
                    make("可领", t.tx3, None)
                };
            }
            "device_used" => return make("本设备已签", t.ok, None),
            "manual" => return make("有活动", t.ac, None),
            "inactive" if outcome.is_empty() || outcome.starts_with("inactive") => {
                return make("本期无活动", t.ok, None);
            }
            "claimed" if outcome.is_empty() => return make("平台已签", t.ok, None),
            "unknown" if outcome.is_empty() => return make("状态未知", t.tx3, None),
            _ => {}
        }
    }
    if outcome.starts_with("confirming") {
        return make("确认中", t.tx3, None);
    }
    if outcome.starts_with("claimed") || outcome.starts_with("already") {
        return make("✓ 已签", t.ok, None);
    }
    if outcome.starts_with("inactive") {
        return make("本期无活动", t.ok, None);
    }
    if outcome.starts_with("manual") {
        return make("有活动", t.ac, None);
    }
    if outcome.starts_with("retry:ready") {
        return if can_try {
            make("可领", t.ac, Some(Msg::CheckinNow(c.id.clone())))
        } else {
            make("待签", t.warn, None)
        };
    }
    if outcome.starts_with("auth") {
        return make("需登录", t.warn, Some(Msg::OpenManageTab(ManageTab::Channels)));
    }
    if outcome.starts_with("shape") {
        return make("已暂停", t.warn, Some(Msg::OpenManageTab(ManageTab::Checkin)));
    }
    if outcome.starts_with("no_cred") {
        return make("未就绪", t.tx3, Some(Msg::OpenManageTab(ManageTab::Channels)));
    }
    if r.checkin.done {
        make("✓ 已签", t.ok, None)
    } else if can_try {
        make("可领", t.ac, Some(Msg::CheckinNow(c.id.clone())))
    } else {
        make("待签", t.warn, None)
    }
}

/// 卡片状态轨：左侧"接下来会发生什么"，右侧相对时间/倒计时。
pub fn rail_of(
    c: &ChannelView,
    r: &FormRow,
    cfg: &Config,
    now: i64,
) -> (String, String, bool) {
    if !c.has_key {
        return ("未配置凭据 · 点开配置".into(), String::new(), false);
    }
    if c.id == "google-cloud" {
        return gc_rail(c, now, false);
    }
    if is_antigravity(&c.id) && main_window(c).is_some() {
        return ag_rail(c, cfg, now);
    }
    if r.state == ViewState::Error {
        return ("取数失败 · 点开看原因".into(), String::new(), true);
    }
    if r.state == ViewState::Auth {
        return ("登录凭据已失效".into(), "点开处理".into(), true);
    }
    if c.stale {
        return (
            format!("保留上次快照 · {}", fmt::age_text(c.updated_at, now)),
            String::new(),
            true,
        );
    }
    if c.kind == Kind::Points {
        if !c.expiry_stale {
            if let Some(e) = c
                .expiring
                .iter()
                .filter(|e| e.amount > 0.0 && e.at > now)
                .min_by_key(|e| e.at)
            {
                let days = fmt::day_index(e.at, now);
                let label = fmt::date_label(e.at, now);
                let right = if label.contains('-') {
                    label
                } else {
                    format!("{label}到期")
                };
                return (
                    format!(
                        "最近 {} {} 到期 · {} 分",
                        fmt::local_mmdd(e.at),
                        fmt::local_hhmm(e.at),
                        fmt::points(e.amount)
                    ),
                    right,
                    days < 7,
                );
            }
        }
        if let Some(fallback) = points_account_fallback(c, now) {
            return fallback;
        }
        return if c.remaining.unwrap_or(0.0) <= 0.0 {
            ("当前没有剩余积分".into(), String::new(), false)
        } else if !c.expiry_complete {
            ("逐笔到期时间暂未提供".into(), "到期未知".into(), false)
        } else {
            ("当前剩余积分没有已知到期日".into(), String::new(), false)
        };
    }
    if let Some(w) = tokenscope_core::view::binding_window(c) {
        let reset = window_reset_ts(w)
            .map(|at| fmt::reset_long(at - now))
            .unwrap_or_else(|| "重置时间未知".into());
        let mut right = if c.limited {
            "限流中".to_string()
        } else {
            String::new()
        };
        if let (false, Some(absolute)) = (c.limited, absolute_reset(c, now)) {
            right = absolute;
        }
        return (format!("{}窗 · {reset}", w.label), right, c.limited);
    }
    if c.kind == Kind::Amount {
        let left = match c.day {
            Some(d) => format!("今日 {}", fmt::money(Some(d), &c.unit)),
            None => "今日消耗暂无".into(),
        };
        let right = c
            .claim
            .as_ref()
            .and_then(|cl| cl.days_of_balance)
            .map(|d| format!("约可用 {} 天", d.max(1.0).round() as i64))
            .unwrap_or_default();
        return (left, right, c.claim.as_ref().is_some_and(|cl| cl.shortage_risk));
    }
    (String::new(), String::new(), false)
}
