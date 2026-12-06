//! 套餐计划数据层：窗口选择、订阅截止、用量采样与自动速率（移植 `quota-plan-data.js`）。
use super::quota_pace::{pace, Prepared};

use std::collections::HashMap;

use chrono::{Local, NaiveTime, TimeZone};
use serde::{Deserialize, Serialize};
use tokenscope_core::fetch::ChannelView;
use tokenscope_core::providers::Window;

use super::quota_plan::{HOUR, WEEK};

pub(super) const CONFIDENCE_AGE: i64 = 7 * 24 * HOUR;
const MAX_SAMPLE_GAP: i64 = HOUR / 2;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PlanSettings {
    pub hours: HoursCfg,
    pub accounts: HashMap<String, AccountPlan>,
}

impl Default for PlanSettings {
    fn default() -> Self {
        Self {
            hours: HoursCfg::default(),
            accounts: HashMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct HoursCfg {
    pub start: String,
    pub end: String,
}

impl Default for HoursCfg {
    fn default() -> Self {
        Self {
            start: "09:00".into(),
            end: "19:00".into(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AccountPlan {
    pub rate: Option<f64>,
    pub short_capacity: Option<f64>,
    /// Gemini 账号的订阅截止（unix 秒）。
    pub end: Option<i64>,
    pub weekly_only: bool,
    pub observation: Option<Observation>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Observation {
    pub last: Option<Sample>,
    pub history: Vec<SamplePoint>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sample {
    pub at: i64,
    pub main: Win,
    pub short: Option<Win>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Win {
    pub key: String,
    pub remaining: f64,
    pub reset: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SamplePoint {
    pub at: i64,
    pub hours: f64,
    pub used: f64,
    pub short: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanKind {
    Go,
    Codex,
    Gemini,
}

pub fn kind(c: &ChannelView) -> Option<PlanKind> {
    if c.id == "opencode-go" {
        return Some(PlanKind::Go);
    }
    if c.id == "codex" {
        return Some(PlanKind::Codex);
    }
    let account = c.id.strip_prefix("antigravity:")?;
    is_hex24(account).then_some(PlanKind::Gemini)
}

pub fn is_hex24(s: &str) -> bool {
    s.len() == 24
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub fn scope(c: &ChannelView) -> Option<String> {
    match kind(c)? {
        PlanKind::Gemini => Some(c.id.clone()),
        _ => {
            let scope = c.quota_plan_scope.as_deref()?;
            is_hex24(scope).then(|| format!("{}:{scope}", c.id))
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Limits {
    pub main: Option<Win>,
    pub week: Option<Win>,
    pub short: Option<Win>,
    pub needs_short: bool,
    pub needs_week: bool,
    pub main_period: i64,
    pub unsupported: bool,
}

fn window_of(w: Option<&Window>) -> Option<Win> {
    let w = w?;
    let reset = w
        .resets_at
        .as_deref()
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.timestamp());
    Some(Win {
        key: w.key.clone(),
        remaining: if w.status == "rate-limited" {
            0.0
        } else {
            w.remain_percent.clamp(0.0, 100.0)
        },
        reset,
    })
}

fn tier_is_pro(tier: &str) -> bool {
    let tier = tier.trim().to_ascii_lowercase();
    if !tier.starts_with("pro") {
        return false;
    }
    let rest = tier[3..].trim_start_matches([' ', '_', '-']);
    rest.is_empty() || matches!(rest, "100" | "200" | "500")
}

pub fn limits(c: &ChannelView, settings: &AccountPlan) -> Limits {
    let by_key = |key: &str| window_of(c.windows.iter().find(|w| w.key == key));
    match kind(c) {
        Some(PlanKind::Go) => Limits {
            main: by_key("monthly"),
            week: by_key("weekly"),
            short: by_key("rolling"),
            needs_short: true,
            needs_week: true,
            main_period: 0,
            unsupported: false,
        },
        Some(PlanKind::Gemini) => {
            let short = by_key("gemini-5h");
            let needs_short = short.is_some() || !settings.weekly_only;
            Limits {
                main: by_key("gemini-weekly"),
                short,
                needs_short,
                main_period: WEEK,
                unsupported: false,
                ..Default::default()
            }
        }
        _ => {
            let main = by_key("weekly")
                .or_else(|| by_key("monthly"))
                .or_else(|| by_key("daily"));
            let tier = c
                .extra
                .iter()
                .find(|(k, _)| k == "套餐")
                .map(|(_, v)| v.to_ascii_lowercase())
                .unwrap_or_default();
            let short = by_key("5h");
            let needs_short = short.is_some()
                || (main.as_ref().is_some_and(|m| m.key == "weekly") && !tier_is_pro(&tier));
            let main_period = match main.as_ref().map(|m| m.key.as_str()) {
                Some("weekly") => WEEK,
                Some("monthly") => 30 * 24 * HOUR,
                _ => 24 * HOUR,
            };
            let unsupported = c
                .windows
                .iter()
                .any(|w| !matches!(w.key.as_str(), "weekly" | "monthly" | "daily" | "5h"))
                || c.windows
                    .iter()
                    .filter(|w| ["weekly", "monthly", "daily"].contains(&w.key.as_str()))
                    .count()
                    > 1;
            Limits {
                main,
                week: None,
                short,
                needs_short,
                needs_week: false,
                main_period,
                unsupported,
            }
        }
    }
}

pub fn deadline(
    c: &ChannelView,
    limits: &Limits,
    settings: &AccountPlan,
    profile_sub_end: Option<i64>,
    profile_scope: Option<&str>,
) -> Option<i64> {
    match kind(c)? {
        PlanKind::Go => limits.main.as_ref().and_then(|m| m.reset),
        PlanKind::Gemini => settings.end.filter(|end| *end > 0),
        PlanKind::Codex => {
            let same = profile_scope.is_some()
                && profile_scope == c.quota_plan_scope.as_deref();
            same.then_some(profile_sub_end).flatten().filter(|end| *end > 0)
        }
    }
}

pub fn fresh(c: &ChannelView, now: i64, max_age: i64) -> bool {
    let at = c.updated_at;
    c.valid && !c.stale && at > 0 && at <= now && now - at <= max_age
}

fn same_window(a: Option<&Win>, b: Option<&Win>, start: i64, end: i64) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => {
            a.key == b.key && a.reset.is_some() && a.reset == b.reset
                && a.reset.is_some_and(|r| r > end)
                && start < end
        }
        _ => false,
    }
}

fn clock(value: &str) -> Option<(u32, u32)> {
    let t = NaiveTime::parse_from_str(value.trim(), "%H:%M").ok()?;
    use chrono::Timelike;
    Some((t.hour(), t.minute()))
}

pub fn sample(
    previous: Option<&Observation>,
    limits: &Limits,
    at: i64,
    now: i64,
    hours: &HoursCfg,
) -> Observation {
    let Some(main) = limits.main.clone() else {
        return previous.cloned().unwrap_or_default();
    };
    if at <= previous.and_then(|p| p.last.as_ref()).map(|l| l.at).unwrap_or(0) {
        return previous.cloned().unwrap_or_default();
    }
    let last = Sample {
        at,
        main,
        short: limits.short.clone(),
    };
    let mut history: Vec<SamplePoint> = previous
        .map(|p| p.history.clone())
        .unwrap_or_default()
        .into_iter()
        .filter(|s| s.at > now - CONFIDENCE_AGE)
        .collect();
    if let Some(prior) = previous.and_then(|p| p.last.as_ref()) {
        let gap = at - prior.at;
        if (60..=MAX_SAMPLE_GAP).contains(&gap)
            && same_window(Some(&prior.main), Some(&last.main), prior.at, at)
        {
            if let (Some((sh, sm)), Some((eh, em))) = (clock(&hours.start), clock(&hours.end)) {
                if let Some(date) = Local.timestamp_opt(prior.at, 0).single() {
                    use chrono::Datelike;
                    let start = Local
                        .with_ymd_and_hms(date.year(), date.month(), date.day(), sh, sm, 0)
                        .single()
                        .map(|d| d.timestamp());
                    let end = Local
                        .with_ymd_and_hms(date.year(), date.month(), date.day(), eh, em, 0)
                        .single()
                        .map(|d| d.timestamp());
                    let used = prior.main.remaining - last.main.remaining;
                    let paired = same_window(prior.short.as_ref(), last.short.as_ref(), prior.at, at);
                    let short = paired.then(|| {
                        prior.short.as_ref().map(|s| s.remaining).unwrap_or(0.0)
                            - last.short.as_ref().map(|s| s.remaining).unwrap_or(0.0)
                    });
                    if let (Some(start), Some(end)) = (start, end) {
                        let span = gap as f64 / HOUR as f64;
                        let rate = used * HOUR as f64 / gap as f64;
                        if prior.at >= start
                            && at <= end
                            && used > super::quota_plan::EPS
                            && rate <= 1000.0
                        {
                            history.push(SamplePoint {
                                at,
                                hours: span,
                                used,
                                short: short.filter(|v| *v > super::quota_plan::EPS),
                            });
                        }
                    }
                }
            }
        }
    }
    if history.len() > 32 {
        history.drain(..history.len() - 32);
    }
    Observation {
        last: Some(last),
        history,
    }
}

pub fn prepare(
    c: &ChannelView,
    settings: &AccountPlan,
    profile_sub_end: Option<i64>,
    profile_scope: Option<&str>,
    now: i64,
    max_age: i64,
) -> Prepared {
    let win = limits(c, settings);
    let end = deadline(c, &win, settings, profile_sub_end, profile_scope);
    let refused = |reason: String, end: Option<i64>| Prepared {
        end,
        reason: Some(reason),
        ..Default::default()
    };
    let Some(end) = end else {
        let reason = if kind(c) == Some(PlanKind::Go) {
            "缺少本期月窗的结束时间"
        } else {
            "请确认订阅到期时间"
        };
        return refused(reason.into(), None);
    };
    if end <= now {
        return refused("套餐截止时间已过".into(), Some(end));
    }
    if !fresh(c, now, max_age) {
        return refused("配额待刷新，更新后重排".into(), Some(end));
    }
    let missing = win.unsupported
        || win.main.as_ref().and_then(|m| m.reset).is_none()
        || (win.needs_week && win.week.as_ref().and_then(|w| w.reset).is_none())
        || (win.needs_short && win.short.is_none());
    if missing {
        return refused("适用的额度窗口或重置时间尚未确认".into(), Some(end));
    }
    let expired = [win.main.as_ref(), win.week.as_ref(), win.short.as_ref()]
        .into_iter()
        .flatten()
        .any(|w| w.reset.is_some_and(|r| r <= now));
    let short_unknown = win
        .short
        .as_ref()
        .is_some_and(|s| s.reset.is_none() && s.remaining < 100.0);
    let cards_mismatch = kind(c) == Some(PlanKind::Codex)
        && c.limited
        && [win.main.as_ref(), win.short.as_ref()]
            .into_iter()
            .flatten()
            .all(|w| w.remaining > super::quota_plan::EPS);
    if expired || short_unknown || cards_mismatch {
        return refused("当前窗口状态待刷新，更新后重排".into(), Some(end));
    }
    if end > now + 370 * 24 * HOUR {
        return refused("截止时间超过一年，临近后开始排程".into(), Some(end));
    }
    if let Some(main) = &win.main {
        if main.remaining <= super::quota_plan::EPS
            && main.reset.is_some_and(|r| r >= end)
        {
            return Prepared {
                end: Some(end),
                exhausted: true,
                reason: Some("本期额度已用完".into()),
                ..Default::default()
            };
        }
    }
    let (auto_rate, auto_short) = pace(
        &settings.observation.as_ref().map(|o| o.history.clone()).unwrap_or_default(),
        now,
    );
    let rate = settings.rate.or(auto_rate);
    let short_capacity = win.short.as_ref().map(|_| {
        if kind(c) == Some(PlanKind::Go) {
            20.0
        } else {
            settings.short_capacity.or(auto_short).unwrap_or(0.0)
        }
    });
    if rate.is_none() || short_capacity.is_some_and(|v| v <= 0.0) {
        let reason = if rate.is_none() {
            "用量样本不足，可填写每在线小时用量"
        } else {
            "短窗与主窗的额度比例待确认，可手填试算"
        };
        return refused(reason.into(), Some(end));
    }
    let unit = match win.main.as_ref().map(|m| m.key.as_str()) {
        Some("monthly") => "月额度",
        Some("daily") => "日额度",
        _ => "周额度",
    };
    Prepared {
        end: Some(end),
        main: win.main.clone(),
        week: win.week.as_ref().and_then(|w| w.reset.map(|r| (w.remaining, r))),
        short_reset: win.short.as_ref().and_then(|s| s.reset),
        short: win.short.clone(),
        short_capacity,
        rate,
        main_period: win.main_period,
        unit,
        exhausted: false,
        reason: None,
    }
}

#[cfg(test)]
#[path = "quota_plan_data_tests.rs"]
mod tests;
