//! Wave 2 UI 渲染与口径回归测试（覆盖 Google Cloud、Antigravity、Qoder、Codex 三页签、窗口/峰谷/签到/台账/明细）。

use std::collections::HashMap;

use tokenscope_core::codex::{ResetCredit, ResetCredits};
use tokenscope_core::codex_reset::{Advice, Metrics};
use tokenscope_core::config::Config;
use tokenscope_core::fetch::{ChannelView, PeakView};
use tokenscope_core::google_cloud::{Credit, CreditView};
use tokenscope_core::grants::Grant;
use tokenscope_core::providers::{Kind, Window};
use tokenscope_core::recovery::RecoveryView;
use tokenscope_runtime::checkin::CheckinState;

use crate::detail_state::{CodexTab, DetailState};
use crate::theme::DARK;
use crate::ui::detail::{
    self, antigravity, codex, codex_cards, codex_tabs, expiry, google_cloud, grants, usage,
    DetailCtx,
};
use crate::ui::fmt;

fn win(key: &str, label: &str, remain: f64, reset_ts: Option<i64>, status: &str) -> Window {
    Window {
        key: key.into(),
        label: label.into(),
        percent: 100.0 - remain,
        remain_percent: remain,
        status: status.into(),
        resets_at: reset_ts.and_then(|ts| {
            chrono::DateTime::from_timestamp(ts, 0).map(|d| d.to_rfc3339())
        }),
        main: key == "weekly" || key == "gemini-weekly",
    }
}

#[test]
fn detail_chrome_icon_caption_nokey_and_refresh_labels() {
    let mut ch = ChannelView {
        id: "deepseek".into(),
        name: "DeepSeek".into(),
        kind: Kind::Amount,
        has_key: true,
        valid: false,
        stale: true,
        updated_at: 1_764_720_000,
        recovery: Some(RecoveryView {
            phase: "retrying".into(),
            attempts: 2,
            next_retry_at: 0,
        }),
        ..Default::default()
    };
    assert!(detail::icon_lit(&ch), "stale 快照图标不应置灰");
    let cap = detail::caption_text(&ch);
    assert!(cap.contains("更新中 · 保留上次快照"));
    assert!(cap.contains(&fmt::exact_local_time(1_764_720_000)));
    assert_eq!(detail::refresh_button_label(&ch, false), "重试连接");
    assert_eq!(detail::refresh_button_label(&ch, true), "刷新中…");

    ch.stale = false;
    assert!(!detail::icon_lit(&ch), "!valid && !stale 应置灰");
    ch.has_key = false;
    ch.auth_source = "web".into();
    assert!(detail::no_key_hint(&ch).contains("网页账号"));
    ch.auth_source = "app".into();
    assert!(detail::no_key_hint(&ch).contains("打开客户端登录"));
    ch.auth_source = "keyring".into();
    assert!(detail::no_key_hint(&ch).contains("Windows 凭据管理器"));
}

#[test]
fn qoder_notice_respects_expiry_stale_priority_and_date_only_account() {
    let mut c = ChannelView {
        id: "qoder".into(),
        kind: Kind::Points,
        has_key: true,
        valid: true,
        stale: false,
        expiry_complete: true,
        expiry_stale: true,
        extra: vec![
            ("逐笔到期明细".into(), "接口未提供".into()),
            ("账户额度到期".into(), "2027-01-15".into()),
        ],
        ..Default::default()
    };
    let n = expiry::qoder_notice(&c);
    assert!(!n.fresh, "expiry_stale=true 不得误报逐笔明细可用");
    assert_eq!(n.text, "逐笔明细沿用旧记录，当前状态未知");
    assert_eq!(n.button, "重新登录");
    assert_eq!(
        expiry::account_state(&c),
        Some(expiry::AccountExpiryView::DateOnly("2027-01-15".into()))
    );

    c.extra[0].1 = "网页会话已过期，请重新登录".into();
    let n2 = expiry::qoder_notice(&c);
    assert_eq!(n2.text, "网页会话已过期，请重新登录");
    assert_eq!(n2.button, "重新登录");

    c.stale = true;
    let n3 = expiry::qoder_notice(&c);
    assert_eq!(n3.text, "渠道数据未更新 · 逐笔明细可能是旧记录");
    assert_eq!(n3.button, "重新登录");
}

#[test]
fn antigravity_grouping_hides_hero_and_filters_model_extras() {
    let now = 1_764_720_000;
    let hex = "0123456789abcdef01234567";
    let ch = ChannelView {
        id: format!("antigravity:{hex}"),
        name: "Antigravity".into(),
        kind: Kind::Percent,
        has_key: true,
        valid: true,
        stale: true,
        updated_at: now - 120,
        windows: vec![
            win("claude-5h", "Claude 5 小时", 0.0, Some(now - 60), "rate-limited"),
            win("gemini-weekly", "Gemini 本周", 75.0, Some(now + 86_400), "ok"),
        ],
        extra: vec![
            ("模型 · Gemini".into(), "gemini-2.5-pro".into()),
            ("模型 · Claude".into(), "claude-sonnet".into()),
            ("账号状态".into(), "上次记录".into()),
            ("其他信息".into(), "这是一个非常长的说明值用来测试超过二十六个显示宽度自动分行".into()),
        ],
        ..Default::default()
    };
    assert!(antigravity::hide_hero(&ch));
    let groups = antigravity::groups(&ch);
    assert_eq!(groups[0].0, "Gemini");
    assert_eq!(groups[1].0, "Claude");
    let notice = antigravity::snapshot_notice_text(&ch, now).unwrap();
    assert!(notice.contains("上次记录"));
    assert!(notice.contains("重置已到，待刷新"));
    assert!(notice.contains("切回此账号后刷新可更新记录"));

    let extras = usage::filtered_extras(&ch);
    assert_eq!(extras.len(), 1);
    assert_eq!(extras[0].0, "其他信息");
    assert!(extras[0].2, "display_width > 26 should be wide");
    assert_eq!(detail::refresh_button_label(&ch, false), "刷新当前登录账号");
}

#[test]
fn windows_peak_checkin_and_grants_formatting_align_with_original() {
    let now = 1_764_720_000;
    let ch = ChannelView {
        id: "opencode-go".into(),
        kind: Kind::Percent,
        has_key: true,
        valid: true,
        ..Default::default()
    };
    let w_lim = win("rolling", "5 小时", 0.0, Some(now + 1_800), "rate-limited");
    let (txt, ok) = usage::window_when(&ch, &w_lim, false, now);
    assert_eq!(txt, "马上恢复");
    assert!(ok);

    let w_zh = win("rolling", "5 小时", 50.0, Some(now + 4_500), "ok");
    let (txt2, _) = usage::window_when(&ch, &w_zh, false, now);
    assert!(txt2.contains("小时后重置") && !txt2.contains('h'));

    let codex_ch = ChannelView {
        id: "codex".into(),
        kind: Kind::Percent,
        has_key: true,
        valid: true,
        ..Default::default()
    };
    let w_month = win("monthly", "本月", 80.0, Some(now + 9 * 86_400), "ok");
    let (txt3, _) = usage::window_when(&codex_ch, &w_month, true, now);
    assert!(txt3.starts_with("下次重置 "));
    assert!(txt3.contains("天后重置"));

    let holiday_peak = PeakView {
        peak: false,
        next_change_at: Some(now + 3 * 3_600 + 20 * 60),
        holiday: true,
        weekend: false,
        table_stale: true,
        now,
    };
    assert_eq!(
        usage::peak_countdown(&holiday_peak, now),
        "距下次高峰 3 小时 20 分"
    );

    let ck = CheckinState {
        id: "workbuddy".into(),
        enabled: true,
        streak_days: Some(5),
        month_credits: 180.0,
        last_try_at: Some(now - 120),
        next_try_at: Some(now + 600),
    };
    let line = usage::checkin_line_text(&ck, now).unwrap();
    assert!(line.contains("连续 5 天"));
    assert!(line.contains("本月 180 分"));
    assert!(line.contains("下次 10 分钟后再试"));

    let gs = vec![
        Grant { channel: "workbuddy".into(), ts: 100, day: "2026-12-01".into(), amount: 10.0, source: "delta".into(), from_bal: Some(0.0), to_bal: Some(10.0) },
        Grant { channel: "workbuddy".into(), ts: 300, day: "2026-12-03".into(), amount: 20.0, source: "api".into(), from_bal: Some(10.0), to_bal: Some(30.0) },
    ];
    let sorted = grants::sorted_grants(&gs);
    assert_eq!(sorted[0].ts, 300);
    assert_eq!(grants::source_label("api"), "平台确认");
    assert_eq!(grants::source_label("delta"), "推算");
}

#[test]
fn codex_cards_and_three_tabs_and_gc_disconnected_render_cleanly() {
    let now = 1_764_720_000;
    let t = DARK;
    let cfg = Config::default();
    let counts = HashMap::new();

    // Google Cloud with google_cloud = Some(account: None) is disconnected.
    let gc = ChannelView {
        id: "google-cloud".into(),
        name: "Google Cloud".into(),
        kind: Kind::Amount,
        unit: String::new(),
        google_cloud: Some(CreditView {
            account: None,
            credits: vec![Credit {
                id: "c1".into(),
                name: "Trial".into(),
                remaining: 100.0,
                unit: String::new(),
                scope: "billing".into(),
                expires_date: None,
            }],
        }),
        ..Default::default()
    };
    let _ = google_cloud::view(t, 1.0, &gc, false, now);

    // Codex with reset cards & all 3 tabs + 14.8 speed formatting.
    assert_eq!(codex_tabs::fmt_speed(14.8), "14.8%");
    assert_eq!(codex_tabs::fmt_speed(20.0), "20%");
    assert_eq!(codex::verdict_view("wait", t).0, "WAIT");
    assert_eq!(codex::verdict_view("wait", t).1, "等自然重置");

    let codex_ch = ChannelView {
        id: "codex".into(),
        name: "Codex".into(),
        kind: Kind::Percent,
        has_key: true,
        valid: true,
        updated_at: now,
        quota_plan_scope: Some("0123456789abcdef01234567".into()),
        windows: vec![
            win("weekly", "本周", 40.0, Some(now + 2 * 86_400), "ok"),
            win("5h", "5 小时", 80.0, Some(now + 3_600), "ok"),
        ],
        reset_credits: Some(ResetCredits {
            available_count: Some(4),
            credits: Some(vec![
                ResetCredit { title: "Card B".into(), expires_at: Some(now + 20 * 86_400) },
                ResetCredit { title: "Card A".into(), expires_at: Some(now + 5 * 86_400) },
                ResetCredit { title: "Card C".into(), expires_at: None },
                ResetCredit { title: "Card Expired".into(), expires_at: Some(now - 60) },
            ]),
            last_redeemed_at: Some(now - 86_400),
            updated_at: now,
            error: None,
        }),
        extra: vec![("套餐".into(), "plus".into())],
        ..Default::default()
    };
    let sorted = codex_cards::sorted_cards(&codex_ch);
    assert_eq!(sorted[0].title, "Card Expired");
    assert_eq!(sorted[1].title, "Card A");
    assert_eq!(sorted[3].title, "Card C");
    assert_eq!(codex_cards::card_count_text(&codex_ch), "4 张可用");

    let advice = Advice {
        verdict: "wait".into(),
        reason_code: "wait_for_reset".into(),
        headline: "先等自然重置".into(),
        detail: "周窗即将恢复".into(),
        metrics: Metrics {
            weekly_remain_percent: 40.0,
            weekly_used_percent: 60.0,
            next_reset_at: Some(now + 2 * 86_400),
            gap_hours: Some(48.0),
            cards_available: Some(4),
            card_gain_percent: Some(32.5),
            plan_available: true,
            planned_cards: 1,
            cover_cards: Some(2),
            shortfall_percent: Some(0.0),
            plan_end_at: Some(now + 15 * 86_400),
            ..Default::default()
        },
        plan_lines: vec!["第 1 步".into(), "第 2 步".into()],
        warnings: vec!["weekly_plan_only".into()],
        computed_at: now,
    };
    for tab in [CodexTab::Advice, CodexTab::Plan, CodexTab::Basis] {
        let mut st = DetailState::default();
        st.codex_tab = tab;
        let _ = detail::sheet(DetailCtx {
            t,
            u: 1.0,
            cfg: &cfg,
            ch: &codex_ch,
            advice: Some(&advice),
            status: "",
            state: &st,
            now,
            profile_sub_end: None,
            profile_scope: Some("0123456789abcdef01234567"),
            refreshing: false,
            model_counts: &counts,
        });
    }
}
