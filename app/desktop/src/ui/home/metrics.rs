//! 首页临期口径（与 `app/src/expiry-ui.js` 同规则）：
//! 逐笔金额与账户级有效期分开统计；旧快照不参与"已确认"。

use tokenscope_core::fetch::{local_day_start_of, ChannelView};
use tokenscope_core::providers::{AccountExpiryState, Kind};

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct ExpiryEntry {
    pub channel_id: String,
    pub channel_name: String,
    pub at: i64,
    pub amount: f64,
    pub is_account: bool,
    pub limited: bool,
}

#[derive(Debug, Clone, Default)]
pub struct ExpirySummary {
    pub total: f64,
    pub channels: usize,
    pub entries: Vec<ExpiryEntry>,
    pub accounts: Vec<ExpiryEntry>,
    /// 到期信息不完整的渠道（名称、id）
    pub unknown: Vec<(String, String)>,
    pub first: Option<ExpiryEntry>,
    pub priority: Option<ExpiryEntry>,
    pub buckets: [f64; 7],
    pub has_confirmed: bool,
}

fn is_qoder(id: &str) -> bool {
    id == "qoder" || id == "qoder-cn"
}

fn eligible(c: &ChannelView) -> bool {
    c.has_key && !c.hidden && c.valid && c.kind == Kind::Points
}

pub fn end_of_window(days: i64, now: i64) -> i64 {
    local_day_start_of(now) + days * 86_400
}

/// 渠道在近 `days` 个自然日（及套餐计划事件）内最早可确认的到期时刻。
/// 覆盖逐笔积分到期、Qoder 账户到期（`remaining > 0`）与 `plan_events`。
pub fn nearest_expiry_at(
    c: &ChannelView,
    plan_events: &[super::quota_banner::PlanEvent],
    now: i64,
    days: i64,
) -> Option<i64> {
    if !c.has_key || c.hidden {
        return None;
    }
    let mut best: Option<i64> = None;
    if eligible(c) && !c.stale {
        let end = end_of_window(days, now);
        if !c.expiry_stale {
            for ex in &c.expiring {
                if ex.amount > 0.0 && ex.at > now && ex.at < end {
                    best = Some(best.map_or(ex.at, |cur| cur.min(ex.at)));
                }
            }
        }
        if is_qoder(&c.id) && c.remaining.unwrap_or(0.0) > 0.0 {
            if let Some(acc) = &c.account_expiry {
                if acc.state == AccountExpiryState::Dated {
                    if let Some(at) = acc.at {
                        if at > now && at < end {
                            best = Some(best.map_or(at, |cur| cur.min(at)));
                        }
                    }
                }
            }
        }
    }
    for ev in plan_events {
        if ev.channel_id == c.id && ev.at > now {
            best = Some(best.map_or(ev.at, |cur| cur.min(ev.at)));
        }
    }
    best
}

/// 渠道是否命中近 `days` 个自然日临期筛选（与风险带统计同边界，排除陈旧快照与 Qoder 0 余额）。
pub fn matches_expiry_filter(c: &ChannelView, now: i64, days: i64) -> bool {
    nearest_expiry_at(c, &[], now, days).is_some()
}

/// 汇总近 `days` 个自然日内的临期（默认 7 天）。
pub fn summary(channels: &[ChannelView], now: i64, days: i64) -> ExpirySummary {
    let end = end_of_window(days, now);
    let mut out = ExpirySummary::default();
    let mut channel_ids = std::collections::HashSet::new();

    for c in channels.iter().filter(|c| eligible(c)) {
        if (c.expiry_complete != true || c.stale || c.expiry_stale)
            && c.remaining.unwrap_or(0.0) > 0.0
        {
            out.unknown.push((c.name.clone(), c.id.clone()));
        }
        if !c.stale && !c.expiry_stale {
            for ex in &c.expiring {
                if ex.amount > 0.0 && ex.at > now && ex.at < end {
                    channel_ids.insert(c.id.clone());
                    out.entries.push(ExpiryEntry {
                        channel_id: c.id.clone(),
                        channel_name: c.name.clone(),
                        at: ex.at,
                        amount: ex.amount,
                        is_account: false,
                        limited: c.limited,
                    });
                }
            }
        }
        if is_qoder(&c.id) && !c.stale && c.remaining.unwrap_or(0.0) > 0.0 {
            if let Some(acc) = &c.account_expiry {
                if acc.state == AccountExpiryState::Dated {
                    if let Some(at) = acc.at {
                        if at > now && at < end {
                            out.accounts.push(ExpiryEntry {
                                channel_id: c.id.clone(),
                                channel_name: c.name.clone(),
                                at,
                                amount: 0.0,
                                is_account: true,
                                limited: c.limited,
                            });
                        }
                    }
                }
            }
        }
    }

    out.entries.sort_by_key(|e| e.at);
    out.accounts.sort_by_key(|e| e.at);
    out.total = (out.entries.iter().map(|e| e.amount).sum::<f64>() * 100.0).round() / 100.0;
    out.channels = channel_ids.len();

    // 7 天柱图：按本地自然日切桶。
    for e in &out.entries {
        let idx = crate::ui::fmt::day_index(e.at, now);
        if (0..7).contains(&idx) {
            out.buckets[idx as usize] += e.amount;
        }
    }

    let midnight = local_day_start_of(now) + 86_400;
    if let Some(first_point) = out.entries.iter().find(|e| !e.limited && e.at < midnight) {
        let amount = out
            .entries
            .iter()
            .filter(|e| e.channel_id == first_point.channel_id && e.at == first_point.at)
            .map(|e| e.amount)
            .sum();
        let mut p = first_point.clone();
        p.amount = amount;
        out.priority = Some(p);
    }

    out.first = out
        .entries
        .iter()
        .chain(out.accounts.iter())
        .min_by_key(|e| e.at)
        .cloned();
    out.has_confirmed = !out.entries.is_empty() || !out.accounts.is_empty();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel(id: &str, kind: Kind) -> ChannelView {
        ChannelView {
            id: id.into(),
            name: id.into(),
            has_key: true,
            valid: true,
            kind,
            expiry_complete: true,
            ..Default::default()
        }
    }

    #[test]
    fn stale_channel_does_not_count_as_confirmed() {
        let now = 1_764_720_000;
        let mut c = channel("qoder", Kind::Points);
        c.stale = true;
        c.expiring.push(tokenscope_core::providers::Expiring {
            at: now + 3600,
            amount: 100.0,
            label: "签到".into(),
        });
        let s = summary(&[c], now, 7);
        assert!(!s.has_confirmed);
        assert_eq!(s.total, 0.0);
    }

    #[test]
    fn entries_beyond_window_are_excluded_and_buckets_match_days() {
        let now = 1_764_720_000;
        let mut c = channel("qoder", Kind::Points);
        c.expiring.push(tokenscope_core::providers::Expiring {
            at: now + 3600,
            amount: 100.0,
            label: "签到".into(),
        });
        c.expiring.push(tokenscope_core::providers::Expiring {
            at: now + 10 * 86_400,
            amount: 999.0,
            label: "签到".into(),
        });
        let s = summary(&[c], now, 7);
        assert_eq!(s.total, 100.0);
        assert_eq!(s.buckets[0], 100.0);
        assert_eq!(s.entries.len(), 1);
    }

    #[test]
    fn hidden_or_unconfigured_channels_are_ignored() {
        let now = 1_764_720_000;
        let mut hidden = channel("qoder", Kind::Points);
        hidden.hidden = true;
        hidden.expiring.push(tokenscope_core::providers::Expiring {
            at: now + 3600,
            amount: 50.0,
            label: "签到".into(),
        });
        let mut no_key = channel("other", Kind::Points);
        no_key.has_key = false;
        let s = summary(&[hidden, no_key], now, 7);
        assert!(!s.has_confirmed);
        assert!(s.unknown.is_empty());
    }

    #[test]
    fn qoder_zero_remaining_stops_account_expiry_alert() {
        let now = 1_764_720_000;
        let mut c = channel("qoder", Kind::Points);
        c.remaining = Some(0.0);
        c.account_expiry = Some(tokenscope_core::providers::AccountExpiry {
            state: AccountExpiryState::Dated,
            at: Some(now + 3600),
        });
        let s = summary(&[c.clone()], now, 7);
        assert!(!s.has_confirmed);
        assert!(s.accounts.is_empty());
        assert!(!matches_expiry_filter(&c, now, 7));

        c.remaining = Some(120.0);
        let s2 = summary(&[c.clone()], now, 7);
        assert!(s2.has_confirmed);
        assert_eq!(s2.accounts.len(), 1);
        assert!(matches_expiry_filter(&c, now, 7));
    }

    #[test]
    fn filter_excludes_eighth_day_and_stale_expiry() {
        let now = 1_764_720_000;
        let mut c = channel("workbuddy", Kind::Points);
        c.expiring.push(tokenscope_core::providers::Expiring {
            at: end_of_window(7, now) + 60,
            amount: 50.0,
            label: "签到".into(),
        });
        assert!(!matches_expiry_filter(&c, now, 7));

        c.expiring[0].at = now + 3600;
        assert!(matches_expiry_filter(&c, now, 7));

        c.expiry_stale = true;
        assert!(!matches_expiry_filter(&c, now, 7));
    }
}
