//! 签到中心与渠道卡共用的状态判定、文案、到账核对、日历格色与中文 Toast（对齐原版 `app-checkin.js`）。

use iced::Color;
use tokenscope_core::checkin::{CheckinCfg, Outcome, CHECKINS};
use tokenscope_runtime::checkin::activity_ready_today;

use crate::theme::{self, Tokens};
use crate::APP_VERSION;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CkBtn {
    Run {
        label: String,
        accent: bool,
        disabled: bool,
    },
    Login,
    Enable,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CkRowStatus {
    pub text: String,
    pub btn: Option<CkBtn>,
    pub warn: bool,
}

pub(crate) fn channel_name(id: &str) -> &str {
    CHECKINS
        .iter()
        .find(|d| d.id == id)
        .map(|d| d.name)
        .unwrap_or(id)
}

/// 统一今日完成口径：`CheckinCfg::blocks_today` 结合当日 `claimable` 活动（`inactive`/`manual` 算完成，`confirming` 不算）。
pub(crate) fn is_done_today(entry: &CheckinCfg, today: &str) -> bool {
    entry.blocks_today(today, APP_VERSION) && !activity_ready_today(entry, today)
}

pub(crate) fn effective_outcome(entry: &CheckinCfg, today: &str) -> String {
    if entry.last_day.as_deref() != Some(today) {
        return String::new();
    }
    if entry.auth_is_stale(APP_VERSION) {
        return "recheck".to_string();
    }
    entry.last_code.clone().unwrap_or_default()
}

pub(crate) fn activity_label(status: &str) -> &'static str {
    match status {
        "claimable" => "可领取",
        "manual" => "需客户端参与",
        "confirming" => "领取确认中",
        "claimed" => "已领取",
        "device_used" => "本设备名额已用",
        "inactive" => "本期无活动",
        _ => "暂时无法确认",
    }
}

/// 流水短码 → 中文结果词（对齐 `app-checkin.js::ckOutcomeLabel`）。
pub(crate) fn outcome_word(code: &str) -> &'static str {
    if code.starts_with("claimed") {
        "领到"
    } else if code.starts_with("already") {
        "平台已签"
    } else if code.starts_with("inactive") {
        "无活动"
    } else if code.starts_with("manual") {
        "需客户端"
    } else if code.starts_with("confirming") || code.starts_with("confirm") {
        "确认中"
    } else if code.starts_with("auth") {
        "凭据失效"
    } else if code.starts_with("shape") {
        "接口变动"
    } else if code.starts_with("no_cred") {
        "没读到凭据"
    } else if code.starts_with("retry") {
        "未成功"
    } else if code.starts_with("failed") {
        "失败"
    } else if code == "device_used" {
        "设备已用"
    } else {
        "—"
    }
}

pub(crate) fn outcome_color(t: Tokens, code: &str) -> Color {
    if code.starts_with("claimed") || code.starts_with("already") || code == "device_used" {
        t.ok
    } else if code.starts_with("auth") || code.starts_with("shape") || code.starts_with("failed") {
        t.bad
    } else if code.starts_with("retry")
        || code.starts_with("confirm")
        || code.starts_with("no_cred")
        || code == "claimable"
    {
        t.warn
    } else if code.starts_with("manual") {
        t.ac
    } else {
        t.tx3
    }
}

/// 近 30 天日历格色 `(背景, 边框)`（对齐 `styles-manage.css` `.ckc.*`）。
pub(crate) fn day_cell_style(t: Tokens, status: &str) -> (Color, Color) {
    match status {
        "claimed" => (t.ok, t.ok),
        "already" | "inactive" => (Color { a: 0.16, ..t.ok }, t.ok),
        "manual" => (theme::hexa(0x5b8def, 0.22), t.ac),
        "failed" => (t.warn, t.warn),
        "missed" => (t.bg3, t.line2),
        "pending" => (theme::hexa(0x5b8def, 0.22), t.ac),
        _ => (t.bg, t.line),
    }
}

/// 到账核对说明（对齐 `app-checkin.js::ckArrivalNote`）。
pub(crate) fn arrival_note(
    entry: &CheckinCfg,
    today: &str,
    credits: Option<f64>,
) -> Option<String> {
    let a = entry
        .arrival
        .as_ref()
        .filter(|a| a.day == today && entry.last_day.as_deref() == Some(today))?;
    match a.status.as_str() {
        "confirmed" => {
            let delta = a.delta?;
            let d = format!("+{}", crate::ui::fmt::points(delta));
            let matched = credits.is_some_and(|c| (delta - c).abs() <= 5.0);
            if matched {
                Some(format!("余额已确认到账(增量 {d},与平台数额吻合)"))
            } else {
                Some(format!("余额已见增量 {d}(按余额推算)"))
            }
        }
        "pending" => Some("正在核对到账(随下一轮取数更新)".into()),
        "unseen" => Some("余额未见增量(可能被消耗抵消,不代表没领到)".into()),
        _ => None,
    }
}

fn hold_label(entry: &CheckinCfg, now: i64) -> String {
    if let Some(at) = entry.next_try_at {
        let left = (at - now).max(0);
        if left > 0 {
            return if left >= 60 {
                format!("{} 分钟后再试", (left + 30) / 60)
            } else {
                format!("{left} 秒后再试")
            };
        }
    }
    "今天已处理".into()
}

/// 单渠道今日签到状态与按钮（对齐 `app-checkin.js::ckText`）。
pub(crate) fn ck_row_status(entry: &CheckinCfg, today: &str, now: i64, busy: bool) -> CkRowStatus {
    let fresh_day = entry.last_day.as_deref() == Some(today);
    let credits = if fresh_day { entry.last_credits } else { None };
    let amt = credits.map(|c| format!(" +{} 分", crate::ui::fmt::points(c)));
    let n_str = credits
        .map(|c| format!(" +{}", crate::ui::fmt::points(c)))
        .unwrap_or_default();
    let o = effective_outcome(entry, today);
    let act = entry.activity_state.as_ref().filter(|a| a.period == today);
    let done = is_done_today(entry, today);
    let waiting = entry.next_try_at.is_some_and(|t| t > now);
    let act_ready = activity_ready_today(entry, today);
    let can_try = entry.enabled && (!done || act_ready) && !waiting;

    let run_btn = |label: &str, accent: bool| {
        if busy {
            Some(CkBtn::Run {
                label: "签到中…".into(),
                accent,
                disabled: true,
            })
        } else if can_try {
            Some(CkBtn::Run {
                label: label.into(),
                accent,
                disabled: false,
            })
        } else {
            Some(CkBtn::Run {
                label: hold_label(entry, now),
                accent: false,
                disabled: true,
            })
        }
    };

    if !entry.enabled {
        let tail = if o.starts_with("claimed") || o.starts_with("already") {
            match &amt {
                Some(a) => format!(" · 已领到{a}"),
                None => " · 已签到(数额未知)".into(),
            }
        } else {
            String::new()
        };
        return CkRowStatus {
            text: format!("活动监测未开启(关闭时不会发请求){tail}"),
            btn: Some(CkBtn::Enable),
            warn: false,
        };
    }

    if let Some(a) = act {
        if a.status == "device_used" {
            return CkRowStatus {
                text: "本设备名额已用".into(),
                btn: None,
                warn: false,
            };
        }
        if a.status == "claimable" {
            let scope = if a.scope == "device" { "本设备" } else { "当前账号" };
            return CkRowStatus {
                text: format!("发现可领取活动 · {scope}"),
                btn: run_btn("领取", true),
                warn: false,
            };
        }
    }

    if o.starts_with("confirming") {
        return CkRowStatus {
            text: entry
                .last_message
                .clone()
                .unwrap_or_else(|| "平台已收到领取请求,正在确认状态".into()),
            btn: run_btn("重新确认", false),
            warn: false,
        };
    }

    let streak = entry
        .last_streak_days
        .filter(|d| *d > 0)
        .map(|d| format!(" · 连续 {d} 天"))
        .unwrap_or_default();

    if o.starts_with("claimed") {
        let base = match &amt {
            Some(a) => format!("已领到{a}"),
            None => "已签到(数额未知)".into(),
        };
        let an = arrival_note(entry, today, credits)
            .unwrap_or_else(|| "已触发到账核对".into());
        return CkRowStatus {
            text: format!("{base}{streak} · {an}"),
            btn: None,
            warn: false,
        };
    }
    if o.starts_with("already") {
        let base = match &amt {
            Some(a) => format!("已领到{a}"),
            None => "已签到(数额未知)".into(),
        };
        return CkRowStatus {
            text: format!("{base}{streak}(平台侧显示已签到)"),
            btn: None,
            warn: false,
        };
    }

    let act_title = entry
        .latest_activity
        .as_ref()
        .map(|a| a.title.as_str())
        .or_else(|| o.strip_prefix("manual:"))
        .filter(|s| !s.is_empty());

    if let Some(a) = act {
        if a.status == "manual" && (o.is_empty() || o.starts_with("inactive")) {
            let title = if !a.title.is_empty() {
                a.title.as_str()
            } else {
                act_title.unwrap_or("客户端活动")
            };
            return CkRowStatus {
                text: format!("有活动:{title} · 需在客户端参与"),
                btn: None,
                warn: false,
            };
        }
        if a.status == "inactive" && o.is_empty() {
            return CkRowStatus {
                text: "本期没有可签的活动,等下一期".into(),
                btn: None,
                warn: false,
            };
        }
        if a.status == "claimed" && o.is_empty() {
            return CkRowStatus {
                text: "平台已签".into(),
                btn: None,
                warn: false,
            };
        }
        if a.status == "unknown" && o.is_empty() {
            return CkRowStatus {
                text: "活动状态暂时无法确认".into(),
                btn: None,
                warn: false,
            };
        }
    }

    if o == "retry:ready" || o.starts_with("retry:ready:") {
        return CkRowStatus {
            text: format!("今日可领{n_str}"),
            btn: run_btn("领取", true),
            warn: false,
        };
    }
    if o == "retry:device" {
        let att = entry.attempts.max(1);
        return CkRowStatus {
            text: format!("平台太挤 · 今天还会自动再试(第 {att}/5 次)"),
            btn: run_btn("重试", false),
            warn: false,
        };
    }
    if o.starts_with("retry") {
        let att = entry.attempts.max(1);
        return CkRowStatus {
            text: format!("上次没成功,今天还会再试(第 {att}/5 次)"),
            btn: run_btn("重试", false),
            warn: false,
        };
    }
    if o.starts_with("auth") {
        return CkRowStatus {
            text: "凭据失效 · 打开一次客户端,或在渠道卡登录".into(),
            btn: Some(CkBtn::Login),
            warn: true,
        };
    }
    if o == "recheck" {
        let msg = if entry.auto {
            "正在重新确认凭据…(上次的失效判定已过期,马上会再试一次)"
        } else {
            "上次的凭据失效判定已过期,但自动签到是关着的 —— 点这里手动重试一次"
        };
        return CkRowStatus {
            text: msg.into(),
            btn: run_btn("立即重试", false),
            warn: false,
        };
    }
    if o.starts_with("no_cred") {
        return CkRowStatus {
            text: entry
                .last_message
                .clone()
                .filter(|m| !m.is_empty())
                .unwrap_or_else(|| "本机没读到签到凭据 · 打开一次客户端即可".into()),
            btn: None,
            warn: true,
        };
    }
    if o.starts_with("inactive") {
        return CkRowStatus {
            text: entry
                .last_message
                .clone()
                .filter(|m| !m.is_empty())
                .unwrap_or_else(|| "本期没有可签的活动,等下一期".into()),
            btn: None,
            warn: false,
        };
    }
    if o.starts_with("manual") {
        let title = act_title.unwrap_or("客户端里可查看");
        return CkRowStatus {
            text: format!("有活动:{title} · 领取入口在客户端"),
            btn: None,
            warn: false,
        };
    }
    if o.starts_with("shape") {
        return CkRowStatus {
            text: "签到接口有变动,已暂停自动签到 · 余额显示不受影响".into(),
            btn: None,
            warn: true,
        };
    }
    if o.starts_with("failed") {
        let reason = entry
            .last_message
            .as_deref()
            .or_else(|| o.strip_prefix("failed:"))
            .unwrap_or("未知错误");
        return CkRowStatus {
            text: format!("上次没成功:{reason}"),
            btn: run_btn("重试", false),
            warn: false,
        };
    }
    CkRowStatus {
        text: "今天还没签".into(),
        btn: run_btn("领取", true),
        warn: false,
    }
}

/// 单渠道签到完成后的中文 Toast（对齐 `app-checkin.js:832-837`，不暴露英文短码）。
pub(crate) fn outcome_toast(name: &str, outcome: &Outcome) -> (String, bool) {
    match outcome {
        Outcome::Claimed(Some(c)) => (
            format!("{name}：已领到 +{} 分", crate::ui::fmt::points(*c)),
            false,
        ),
        Outcome::Claimed(None) => (format!("{name}：已签到"), false),
        Outcome::Already(_) => (format!("{name}：平台已签"), false),
        Outcome::Confirming(_) => (format!("{name}：已提交领取，正在确认状态"), false),
        Outcome::Inactive(m) => (
            format!(
                "{name}：{}",
                if m.trim().is_empty() { "本期无活动" } else { m.as_str() }
            ),
            false,
        ),
        Outcome::Manual(m) => (
            format!(
                "{name}：{}",
                if m.trim().is_empty() { "需在客户端参与" } else { m.as_str() }
            ),
            false,
        ),
        Outcome::AuthNeeded => (format!("{name}：凭据失效，请先重新登录"), true),
        Outcome::BadShape(_) => (format!("{name}：签到接口有变动，已暂停自动签到"), true),
        Outcome::Retry(m) if m == "device" => (format!("{name}：平台太挤，稍后重试"), true),
        Outcome::Retry(m) => (
            format!(
                "{name}：暂未成功（{}），稍后重试",
                if m.trim().is_empty() { "稍后重试" } else { m.as_str() }
            ),
            true,
        ),
        Outcome::Failed(m) => (
            format!(
                "{name}：签到失败：{}",
                if m.trim().is_empty() { "请稍后重试" } else { m.as_str() }
            ),
            true,
        ),
    }
}
