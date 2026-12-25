//! 数字、金额、日期与相对时间的统一口径（复刻 `app-core.js` 的 money/points/expiryRelative）。

use chrono::{Datelike, Local, TimeZone};

/// 币种前缀：CNY 写 ¥，其余原样标注不做换算。
pub fn cur_sign(unit: &str) -> String {
    let u = unit.trim();
    if u.is_empty() || u == "CNY" {
        "¥".into()
    } else {
        format!("{u} ")
    }
}

/// 千分位整数/小数（最多 `decimals` 位，去掉尾部 0）。
pub fn grouped(v: f64, max_decimals: usize) -> String {
    if !v.is_finite() {
        return "——".into();
    }
    let neg = v < 0.0;
    let abs = v.abs();
    let s = format!("{abs:.max_decimals$}");
    let (int_part, frac_part) = match s.split_once('.') {
        Some((i, f)) => (i.to_string(), f.to_string()),
        None => (s.clone(), String::new()),
    };
    let mut out = String::new();
    for (i, ch) in int_part.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    let int_fmt: String = out.chars().rev().collect();
    let frac_trimmed = frac_part.trim_end_matches('0');
    let mut text = int_fmt;
    if !frac_trimmed.is_empty() {
        text.push('.');
        text.push_str(frac_trimmed);
    }
    if neg {
        format!("-{text}")
    } else {
        text
    }
}

/// 金额：`¥1,234.50` / `USD 12.00`；None 一律「——」。
pub fn money(v: Option<f64>, unit: &str) -> String {
    match v {
        Some(n) if n.is_finite() => format!("{}{}", cur_sign(unit), grouped(n, 2).pipe_two_decimals()),
        _ => "——".into(),
    }
}

trait TwoDecimals {
    fn pipe_two_decimals(self) -> String;
}
impl TwoDecimals for String {
    fn pipe_two_decimals(self) -> String {
        // 金额固定两位小数（与 toLocaleString minimumFractionDigits:2 一致）。
        match self.split_once('.') {
            Some((_i, f)) if f.len() == 2 => self,
            Some((i, f)) => format!("{i}.{f:0<2}"),
            None => format!("{self}.00"),
        }
    }
}

/// 积分：最多两位小数、带千分位。
pub fn points(v: f64) -> String {
    grouped(v, 2)
}

pub fn pct(v: f64, show_used: bool) -> f64 {
    if show_used {
        (100.0 - v).clamp(0.0, 100.0)
    } else {
        v
    }
}

pub fn local_hhmm(ts: i64) -> String {
    Local
        .timestamp_opt(ts, 0)
        .single()
        .map(|d| d.format("%H:%M").to_string())
        .unwrap_or_else(|| "--:--".into())
}

pub fn local_mmdd(ts: i64) -> String {
    Local
        .timestamp_opt(ts, 0)
        .single()
        .map(|d| d.format("%m-%d").to_string())
        .unwrap_or_else(|| "--".into())
}

pub fn local_mmdd_hhmm(ts: i64) -> String {
    if ts <= 0 {
        return "—".into();
    }
    Local
        .timestamp_opt(ts, 0)
        .single()
        .map(|d| d.format("%m-%d %H:%M").to_string())
        .unwrap_or_else(|| "—".into())
}

pub fn local_ymd(ts: i64) -> String {
    Local
        .timestamp_opt(ts, 0)
        .single()
        .map(|d| d.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| "----".into())
}

pub fn exact_local_time(ts: i64) -> String {
    if ts <= 0 {
        return "时间未知".into();
    }
    Local
        .timestamp_opt(ts, 0)
        .single()
        .map(|d| d.format("%Y-%m-%d %H:%M:%S").to_string())
        .unwrap_or_else(|| "时间未知".into())
}

pub fn local_zone_label() -> String {
    let mins = Local::now().offset().local_minus_utc() / 60;
    let sign = if mins >= 0 { '+' } else { '-' };
    let abs = mins.abs();
    format!("本地时间 UTC{sign}{:02}:{:02}", abs / 60, abs % 60)
}

pub fn same_local_day(a: i64, b: i64) -> bool {
    match (Local.timestamp_opt(a, 0).single(), Local.timestamp_opt(b, 0).single()) {
        (Some(x), Some(y)) => x.date_naive() == y.date_naive(),
        _ => false,
    }
}

pub fn quota_reset_countdown(at: i64, now: i64) -> String {
    if at <= now {
        "已到重置时间,待刷新".into()
    } else {
        reset_long(at - now)
    }
}

pub fn display_width(s: &str) -> usize {
    s.chars()
        .map(|ch| if ('\u{2e80}'..='\u{ffef}').contains(&ch) { 2 } else { 1 })
        .sum()
}

/// `M/D`（无前导零），用于 Antigravity 账号上次记录时间戳。
pub fn local_md_slash(ts: i64) -> String {
    Local
        .timestamp_opt(ts, 0)
        .single()
        .map(|d| format!("{}/{}", d.month(), d.day()))
        .unwrap_or_else(|| "--".into())
}

/// 缩略与状态轨共用日期：`[YYYY-]M-DD 今天/明天/后天/本周X/下周X/周X`（对齐 `panel-layout.js::expiryDate`）。
pub fn expiry_date(ts: i64, now: i64) -> String {
    if ts <= 0 {
        return "日期未知".into();
    }
    let Some(target) = Local.timestamp_opt(ts, 0).single() else {
        return "日期未知".into();
    };
    let Some(today) = Local.timestamp_opt(now, 0).single() else {
        return "日期未知".into();
    };
    let idx = day_index(ts, now);
    let label = match idx {
        0 => "今天".to_string(),
        1 => "明天".to_string(),
        2 => "后天".to_string(),
        _ => {
            let monday = |d: chrono::DateTime<Local>| {
                d.date_naive() - chrono::Duration::days(d.weekday().num_days_from_monday() as i64)
            };
            let weeks = (monday(target) - monday(today)).num_days() / 7;
            let prefix = match weeks {
                0 => "本周",
                1 => "下周",
                _ => "周",
            };
            format!("{prefix}{}", weekday_zh(target.weekday()))
        }
    };
    let year = if target.year() == today.year() {
        String::new()
    } else {
        format!("{}-", target.year())
    };
    format!("{year}{}-{:02} {label}", target.month(), target.day())
}

/// 紧凑倒计时（缩略卡片专用）：`9天` / `3小时` / `40分钟` / `待刷新`。
pub fn reset_tight_short(secs: i64) -> String {
    if secs <= 0 {
        return "待刷新".into();
    }
    let hours = secs as f64 / 3600.0;
    if hours >= 24.0 {
        format!("{}天", (hours / 24.0).floor() as i64)
    } else if hours >= 1.0 {
        format!("{:.0}小时", hours)
    } else {
        let mins = (secs as f64 / 60.0).round().max(1.0) as i64;
        format!("{mins}分钟")
    }
}

fn day_ordinal(ts: i64) -> i64 {
    match Local.timestamp_opt(ts, 0).single() {
        Some(d) => {
            let date = chrono::NaiveDate::from_ymd_opt(d.year(), d.month(), d.day());
            date.map(|x| x.num_days_from_ce() as i64).unwrap_or(0)
        }
        None => 0,
    }
}

/// 自然日差（今天 = 0，明天 = 1）。
pub fn day_index(ts: i64, now: i64) -> i64 {
    day_ordinal(ts) - day_ordinal(now)
}

/// 到期日期文案：今天 / 明天 / 后天 / 本周X / 下周X / [YYYY-]MM-DD 周X。
/// 积分临期与周重置共用同一口径（AGENTS.md §8.1）。
pub fn date_label(ts: i64, now: i64) -> String {
    let idx = day_index(ts, now);
    match idx {
        0 => return "今天".into(),
        1 => return "明天".into(),
        2 => return "后天".into(),
        _ => {}
    }
    let Some(target) = Local.timestamp_opt(ts, 0).single() else {
        return "--".into();
    };
    let Some(today) = Local.timestamp_opt(now, 0).single() else {
        return "--".into();
    };
    let monday = |d: chrono::DateTime<Local>| {
        d.date_naive() - chrono::Duration::days(d.weekday().num_days_from_monday() as i64)
    };
    let weeks = (monday(target) - monday(today)).num_days() / 7;
    match weeks {
        0 => format!("本周{}", weekday_zh(target.weekday())),
        1 => format!("下周{}", weekday_zh(target.weekday())),
        _ => {
            let year = if target.year() == today.year() {
                String::new()
            } else {
                format!("{}-", target.year())
            };
            format!(
                "{year}{:02}-{:02} 周{}",
                target.month(),
                target.day(),
                weekday_zh(target.weekday())
            )
        }
    }
}

fn weekday_zh(w: chrono::Weekday) -> &'static str {
    match w {
        chrono::Weekday::Mon => "一",
        chrono::Weekday::Tue => "二",
        chrono::Weekday::Wed => "三",
        chrono::Weekday::Thu => "四",
        chrono::Weekday::Fri => "五",
        chrono::Weekday::Sat => "六",
        chrono::Weekday::Sun => "日",
    }
}

/// 相对到期倒计时：X 分钟后 / X.X 小时后 / 剩 N 天；已过期写「已到期,待刷新」。
pub fn expiry_relative(ts: i64, now: i64) -> String {
    if ts <= 0 {
        return "时间未知".into();
    }
    if ts <= now {
        return "已到期,待刷新".into();
    }
    let diff = ts - now;
    if diff < 3600 {
        let mins = (diff as f64 / 60.0).ceil().max(1.0) as i64;
        format!("{mins} 分钟后")
    } else if diff < 86_400 {
        format!("{:.1} 小时后", diff as f64 / 3600.0)
    } else {
        format!("剩 {} 天", day_index(ts, now).max(1))
    }
}

/// 「12 分钟前」/「刚刚」/「3 小时前」。
pub fn age_text(updated_at: i64, now: i64) -> String {
    let diff = (now - updated_at).max(0);
    if diff < 60 {
        "刚刚".into()
    } else if diff < 3600 {
        format!("{} 分钟前", diff / 60)
    } else if diff < 86_400 {
        format!("{} 小时前", diff / 3600)
    } else {
        format!("{} 天前", diff / 86_400)
    }
}

/// 倒计时：`2h 13m` / `13m` / `45s`。
pub fn countdown(secs: i64) -> String {
    let s = secs.max(0);
    if s >= 86_400 {
        format!("{}天", s / 86_400)
    } else if s >= 3600 {
        let h = s / 3600;
        let m = (s % 3600) / 60;
        if m == 0 {
            format!("{h}h")
        } else {
            format!("{h}h {m}m")
        }
    } else if s >= 60 {
        format!("{}m", s / 60)
    } else {
        format!("{s}s")
    }
}

/// 重置倒计时（短）：`40 分` / `3.5 小时` / `10 天 12 小时`。
/// 与 `app-core.js` 的 `fmtReset(ms, true)` 同口径：整小时不写小数，
/// 超过一天必须保留小时，不能把 10 天 12 小时截成 10 天。
pub fn reset_short(secs: i64) -> String {
    if secs <= 0 {
        return "正在重置".into();
    }
    let mins = (secs as f64 / 60.0).round().max(1.0) as i64;
    if mins < 60 {
        return format!("{mins} 分");
    }
    let hours = secs as f64 / 3600.0;
    if hours < 24.0 {
        return format!("{hours:.1} 小时");
    }
    let days = (hours / 24.0).floor() as i64;
    let rest = (hours % 24.0).round() as i64;
    if rest == 24 {
        format!("{} 天", days + 1)
    } else if rest == 0 {
        format!("{days} 天")
    } else {
        format!("{days} 天 {rest} 小时")
    }
}

/// 重置倒计时（长）：`40 分钟后重置` / `3.5 小时后重置` / `10 天 12 小时后重置`。
pub fn reset_long(secs: i64) -> String {
    if secs <= 0 {
        return "正在重置".into();
    }
    let mins = (secs as f64 / 60.0).round().max(1.0) as i64;
    if mins < 60 {
        return format!("{mins} 分钟后重置");
    }
    let hours = secs as f64 / 3600.0;
    if hours < 24.0 {
        return format!("{hours:.1} 小时后重置");
    }
    let days = (hours / 24.0).floor() as i64;
    let rest = (hours % 24.0).round() as i64;
    if rest == 24 {
        format!("{} 天后重置", days + 1)
    } else if rest == 0 {
        format!("{days} 天后重置")
    } else {
        format!("{days} 天 {rest} 小时后重置")
    }
}

/// 单行文本截断：超过 `max_chars` 个字符时补省略号，避免撑破窄面板。
pub fn ellipsis(s: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i >= max_chars {
            out.push('…');
            return out;
        }
        out.push(ch);
    }
    s.to_string()
}

/// 按显示列宽（CJK 计 2 列、ASCII 计 1 列）截断并补 `…`，避免硬裁半个汉字。
pub fn ellipsis_cols(s: &str, max_cols: usize) -> String {
    if max_cols == 0 {
        return String::new();
    }
    if display_width(s) <= max_cols {
        return s.to_string();
    }
    let budget = max_cols.saturating_sub(1);
    let mut out = String::new();
    let mut used = 0usize;
    for ch in s.chars() {
        let w = if ('\u{2e80}'..='\u{ffef}').contains(&ch) { 2 } else { 1 };
        if used + w > budget {
            break;
        }
        out.push(ch);
        used += w;
    }
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_and_points_follow_original_contract() {
        assert_eq!(money(None, "CNY"), "——");
        assert_eq!(money(Some(1234.5), "CNY"), "¥1,234.50");
        assert_eq!(money(Some(0.5), "USD"), "USD 0.50");
        assert_eq!(points(3855.0), "3,855");
        assert_eq!(points(6075.5), "6,075.5");
    }

    #[test]
    fn day_index_uses_natural_days() {
        let now = 1_764_720_000;
        assert_eq!(day_index(now, now), 0);
        assert_eq!(day_index(now + 86_400, now), 1);
        assert_eq!(day_index(now - 86_400, now), -1);
    }

    #[test]
    fn reset_countdown_keeps_hours_beyond_one_day() {
        assert_eq!(reset_short(0), "正在重置");
        assert_eq!(reset_short(59 * 60), "59 分");
        assert_eq!(reset_short(2 * 3600 + 30 * 60), "2.5 小时");
        assert_eq!(reset_short(2 * 86_400), "2 天");
        assert_eq!(reset_short(10 * 86_400 + 12 * 3600), "10 天 12 小时");
        assert_eq!(reset_short(86_400 - 1), "24.0 小时");
        assert_eq!(reset_long(40 * 60), "40 分钟后重置");
        assert_eq!(reset_long(10 * 86_400 + 12 * 3600), "10 天 12 小时后重置");
    }

    #[test]
    fn expiry_relative_formats_countdown_without_duplicating_date() {
        let now = 1_764_720_000;
        assert_eq!(expiry_relative(0, now), "时间未知");
        assert_eq!(expiry_relative(now - 1, now), "已到期,待刷新");
        assert_eq!(expiry_relative(now + 1800, now), "30 分钟后");
        assert_eq!(expiry_relative(now + 5 * 3600 + 1800, now), "5.5 小时后");
        assert_eq!(expiry_relative(now + 3 * 86_400, now), "剩 3 天");
    }

    #[test]
    fn date_label_prioritizes_relative_days_and_keeps_weekday() {
        let now = 1_764_720_000;
        assert_eq!(date_label(now, now), "今天");
        assert_eq!(date_label(now + 86_400, now), "明天");
        assert_eq!(date_label(now + 2 * 86_400, now), "后天");
        let far = date_label(now + 25 * 86_400, now);
        assert!(far.contains("周"), "far date should include weekday: {far}");
        assert!(far.contains('-'), "far date should include MM-DD: {far}");
    }

    #[test]
    fn ellipsis_cols_respects_cjk_width_and_preserves_short_text() {
        assert_eq!(ellipsis_cols("Codex", 8), "Codex");
        assert_eq!(ellipsis_cols("Codex", 5), "Codex");
        assert_eq!(ellipsis_cols("渠道名称非常长测试", 10), "渠道名称…");
        assert_eq!(ellipsis_cols("渠道名称", 0), "");
        assert_eq!(ellipsis_cols("渠道名称", 1), "…");
        assert_eq!(ellipsis_cols("渠道名称", 2), "…");
        assert_eq!(ellipsis_cols("ab测试", 3), "ab…");
        assert_eq!(ellipsis_cols("🚀测试名称", 5), "🚀测…");
        assert!(display_width(&ellipsis_cols("Antigravity · 团队账号", 14)) <= 14);
    }
}
