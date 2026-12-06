//! 套餐用量排程（移植 `quota-plan.js` 的在线时段模拟、周窗/短窗换算与最晚开始时间）。

use std::collections::HashMap;

use chrono::{Datelike, Local, NaiveDate, TimeZone};

pub(crate) const HOUR: i64 = 3_600;
pub(crate) const WEEK: i64 = 7 * 86_400;
pub(crate) const EPS: f64 = 0.05;
const MAX_WORK: i64 = 10 * HOUR;

#[derive(Debug, Clone)]
pub struct PlanInput {
    /// 主额度剩余百分比 0–100
    pub remain: f64,
    /// 主额度重置时刻（unix 秒）
    pub main_reset_at: i64,
    /// 套餐截止时刻（unix 秒）
    pub end_at: i64,
    /// 主额度重置周期（秒）；周窗 = 7 天，Go 月窗 = 0（不自动续）
    pub main_period: i64,
    /// 每小时可消耗的百分比
    pub rate_per_hour: f64,
    /// 周窗约束（OpenCode Go）：(周窗剩余百分比 0–100, 重置时刻)；内部按 *0.5 换算，重置补 50。
    pub week: Option<(f64, i64)>,
    /// 5 小时短窗剩余百分比 0–100；内部按 remaining * short_capacity / 100 换算
    pub short: Option<f64>,
    /// 5 小时短窗重置时刻；None 表示满窗未激活，在首次消耗时刻激活 at + 5h
    pub short_reset: Option<i64>,
    /// 满 5 小时短窗对应的主窗百分点（Go 固定 20）
    pub short_capacity: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct Slot {
    pub start: i64,
    pub end: i64,
    pub amount: f64,
    pub due: i64,
    pub short_at: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct PlanDay {
    pub day_start: i64,
    pub slots: Vec<Slot>,
    pub used: f64,
}

#[derive(Debug, Clone, Default)]
pub struct PlanResult {
    pub days: Vec<PlanDay>,
    pub latest_start: Option<i64>,
    pub urgent: bool,
    pub incomplete: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct Hours {
    pub start_min: i32,
    pub end_min: i32,
}

impl Hours {
    pub fn parse(start: &str, end: &str) -> Option<Self> {
        let s = clock_minutes(start)?;
        let e = clock_minutes(end)?;
        let span = e - s;
        if span <= 0 || span > 600 {
            return None;
        }
        Some(Self {
            start_min: s,
            end_min: e,
        })
    }
}

fn clock_minutes(value: &str) -> Option<i32> {
    let bytes = value.as_bytes();
    if bytes.len() != 5
        || bytes[2] != b':'
        || !bytes[0..2].iter().all(u8::is_ascii_digit)
        || !bytes[3..5].iter().all(u8::is_ascii_digit)
    {
        return None;
    }
    let h = value[..2].parse::<i32>().ok()?;
    let m = value[3..].parse::<i32>().ok()?;
    if !(0..24).contains(&h) || !(0..60).contains(&m) {
        return None;
    }
    Some(h * 60 + m)
}

pub(crate) fn local_day_start(ts: i64) -> i64 {
    Local
        .timestamp_opt(ts, 0)
        .single()
        .and_then(|d| NaiveDate::from_ymd_opt(d.year(), d.month(), d.day()))
        .and_then(|n| n.and_hms_opt(0, 0, 0))
        .and_then(|n| Local.from_local_datetime(&n).single())
        .map(|d| d.timestamp())
        .unwrap_or_else(|| ts - ts.rem_euclid(86_400))
}

fn next_local_day(day_start: i64) -> i64 {
    Local
        .timestamp_opt(day_start, 0)
        .single()
        .and_then(|d| d.date_naive().succ_opt())
        .and_then(|n| n.and_hms_opt(0, 0, 0))
        .and_then(|n| Local.from_local_datetime(&n).single())
        .map(|d| d.timestamp())
        .unwrap_or(day_start + 86_400)
}

pub(crate) fn at_minutes(day_start: i64, minutes: i32) -> i64 {
    day_start + minutes as i64 * 60
}

fn next_periodic(reset: i64, period: i64, t: i64) -> i64 {
    if period <= 0 {
        return i64::MAX / 2;
    }
    reset + (1 + (t - reset).div_euclid(period)) * period
}

#[derive(Clone)]
struct State {
    main: f64,
    main_at: i64,
    week: f64,
    week_at: i64,
    short: f64,
    short_at: Option<i64>,
}

fn replenish(s: &mut State, input: &PlanInput, t: i64) {
    if s.main_at <= t {
        s.main_at = next_periodic(s.main_at, input.main_period, t);
        s.main = 100.0;
    }
    if s.week_at <= t {
        s.week_at = next_periodic(s.week_at, WEEK, t);
        s.week = 50.0;
    }
    if let Some(cap) = input.short_capacity.filter(|c| *c > 0.0) {
        if s.short_at.is_some_and(|v| v <= t) {
            s.short = cap;
            s.short_at = None;
        }
    }
}

struct WorkOut {
    state: State,
    work: Vec<Slot>,
    used: f64,
}

fn work_day(
    input: &PlanInput,
    previous: State,
    day_start_at: i64,
    day_end_at: i64,
    skip_tail: bool,
) -> WorkOut {
    let mut s = previous;
    let mut at = day_start_at;
    let mut work = Vec::new();
    let mut used = 0.0;
    let mut short_windows = 0;
    let mut last_short_at: Option<i64> = None;
    if skip_tail {
        if let Some(st) = s.short_at {
            at = at.max(st);
        }
    }
    while at < day_end_at {
        replenish(&mut s, input, at);
        let stop = day_end_at
            .min(s.main_at)
            .min(s.week_at)
            .min(s.short_at.unwrap_or(i64::MAX / 2));
        let available = s.main.min(s.week).min(s.short).max(0.0);
        if available <= EPS {
            if stop <= at {
                break;
            }
            at = stop;
            continue;
        }
        if input.short_capacity.is_some_and(|c| c > 0.0) {
            let short_at = s.short_at.unwrap_or(at + 5 * HOUR);
            if last_short_at != Some(short_at) && short_windows >= 2 {
                break;
            }
            if last_short_at != Some(short_at) {
                short_windows += 1;
            }
            last_short_at = Some(short_at);
            s.short_at = Some(short_at);
        }
        let until = stop.min(s.short_at.unwrap_or(i64::MAX / 2));
        if until <= at {
            break;
        }
        let amount = available.min((until - at) as f64 * input.rate_per_hour / HOUR as f64);
        if amount <= 0.0 {
            break;
        }
        let slot_end = at + (amount * HOUR as f64 / input.rate_per_hour).round() as i64;
        work.push(Slot {
            start: at,
            end: slot_end.min(until),
            amount,
            due: s.main_at.min(input.end_at),
            short_at: s.short_at,
        });
        s.main -= amount;
        s.week -= amount;
        s.short -= amount;
        used += amount;
        let next_at = until.min(slot_end);
        if next_at <= at {
            if available - amount <= EPS {
                at = until;
            } else {
                break;
            }
        } else {
            at = next_at;
        }
    }
    WorkOut {
        state: s,
        work,
        used,
    }
}

/// 保留当天区间（即使晚间 `start >= stop`），让 `days[0]` 始终代表今天，
/// 消除晚间 `first_day_idx == 0` 误将明天当成「今天该用」的 bug。
fn days_between(now: i64, end: i64, hours: Hours) -> Vec<(i64, i64, i64)> {
    let mut out = Vec::new();
    let mut day = local_day_start(now);
    while day < end {
        let raw_start = at_minutes(day, hours.start_min);
        let raw_stop = at_minutes(day, hours.end_min);
        let start = raw_start.max(now);
        let stop = raw_stop.min(end).min(raw_start + MAX_WORK);
        out.push((day, start, stop));
        day = next_local_day(day);
    }
    out
}

fn simulate(
    input: &PlanInput,
    days: &[(i64, i64, i64)],
    first: usize,
    earliest: i64,
) -> (Vec<PlanDay>, HashMap<i64, f64>) {
    let cap = input.short_capacity.filter(|c| *c > 0.0);
    let mut state = State {
        main: input.remain,
        main_at: input.main_reset_at,
        week: input.week.map(|(r, _)| r * 0.5).unwrap_or(f64::INFINITY),
        week_at: input.week.map(|(_, at)| at).unwrap_or(i64::MAX / 2),
        short: match (input.short, cap) {
            (Some(r), Some(c)) => r * c / 100.0,
            _ => f64::INFINITY,
        },
        short_at: if input.short.is_some() && cap.is_some() {
            input.short_reset
        } else {
            None
        },
    };
    let mut out = Vec::new();
    let mut periods = HashMap::new();
    for &(day_start, start, stop) in days.iter().skip(first) {
        let start = start.max(earliest);
        if start >= stop {
            continue;
        }
        let normal = work_day(input, state.clone(), start, stop, false);
        let skip = state
            .short_at
            .filter(|st| *st > start && *st < stop)
            .map(|_| work_day(input, state.clone(), start, stop, true));
        let best = match skip {
            Some(skip) if skip.used > normal.used + EPS => skip,
            _ => normal,
        };
        state = best.state;
        if best.work.is_empty() {
            continue;
        }
        let mut slots: Vec<Slot> = Vec::new();
        for w in best.work {
            *periods.entry(w.due).or_insert(0.0) += w.amount;
            if let Some(last) = slots.last_mut() {
                if last.short_at == w.short_at
                    && last.due == w.due
                    && (last.end - w.start).abs() <= 1
                {
                    last.end = w.end;
                    last.amount += w.amount;
                    continue;
                }
            }
            slots.push(w);
        }
        out.push(PlanDay {
            day_start,
            used: best.used,
            slots,
        });
    }
    (out, periods)
}

/// 生成从「现在」到订阅截止的排程，并求最晚开始时刻。
pub fn schedule(input: &PlanInput, now: i64, hours: Hours) -> PlanResult {
    if input.rate_per_hour <= 0.0 || input.end_at <= now || input.remain <= 0.0 {
        return PlanResult::default();
    }
    let days = days_between(now, input.end_at, hours);
    let (full, full_periods) = simulate(input, &days, 0, now);
    let missing_if_skipped = |first: usize, earliest: i64| -> bool {
        let (_, periods) = simulate(input, &days, first, earliest);
        full_periods
            .iter()
            .any(|(due, amount)| amount - periods.get(due).copied().unwrap_or(0.0) > EPS)
    };
    let mut low = 0usize;
    let mut high = days.len();
    while low + 1 < high {
        let middle = (low + high) / 2;
        if missing_if_skipped(middle, now) {
            high = middle;
        } else {
            low = middle;
        }
    }
    let first_day_idx = full.first().and_then(|d| {
        days.iter()
            .position(|(day, _, _)| *day == d.day_start)
            .map(|idx| idx.max(low))
    });
    let mut latest_start = None;
    if let Some(first_day) = first_day_idx {
        let (_, day_start, day_end) = days[first_day];
        if day_start < day_end {
            let mut from = day_start;
            let mut to = day_end;
            while to - from > 5 * 60 {
                let middle = (from + to) / 2;
                if missing_if_skipped(first_day, middle) {
                    to = middle;
                } else {
                    from = middle;
                }
            }
            latest_start = Some(from);
        }
    }
    let main_due = input.main_reset_at.min(input.end_at);
    let mut incomplete =
        input.remain - full_periods.get(&main_due).copied().unwrap_or(0.0) > EPS;
    if input.main_period > 0 {
        let resets = ((input.end_at - input.main_reset_at) as f64 / input.main_period as f64)
            .ceil()
            .max(0.0) as usize;
        if resets > 0 {
            let cleared = full_periods
                .iter()
                .filter(|(due, used)| **due > main_due && **used >= 100.0 - EPS)
                .count();
            incomplete |= cleared < resets;
        }
    }
    PlanResult {
        urgent: first_day_idx == Some(0) && missing_if_skipped(1, now),
        days: full,
        latest_start,
        incomplete,
    }
}

pub fn format_pct(amount: f64) -> String {
    let s = format!("{amount:.1}");
    let trimmed = s.trim_end_matches('0').trim_end_matches('.');
    format!("{trimmed}%")
}

/// 按 `slot.due` 分组求和（不误去重同数值不同周期的段）。
pub fn day_target(day: &PlanDay, unit: &str) -> String {
    let mut periods: Vec<(i64, f64)> = Vec::new();
    for slot in &day.slots {
        if let Some(entry) = periods.iter_mut().find(|(due, _)| *due == slot.due) {
            entry.1 += slot.amount;
        } else {
            periods.push((slot.due, slot.amount));
        }
    }
    let joined = periods
        .into_iter()
        .map(|(_, amount)| format_pct(amount))
        .collect::<Vec<_>>()
        .join(" + ");
    format!("{joined}{unit}")
}

/// 界面用：把排程压成「今天该用多少」。
pub fn today_target(result: &PlanResult, now: i64, unit: &str) -> Option<String> {
    let today = local_day_start(now);
    let day = result.days.iter().find(|d| d.day_start == today)?;
    Some(day_target(day, unit))
}

#[cfg(test)]
#[path = "quota_plan_tests.rs"]
mod tests;
