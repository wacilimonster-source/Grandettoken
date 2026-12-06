//! Wave 2 MVU / 排程 / 状态机回归测试（覆盖全部 19 项中的状态流转、缓存、排程与交互逻辑）。

use chrono::{Local, TimeZone};
use tokenscope_core::fetch::ChannelView;
use tokenscope_core::providers::{Kind, Window};
use tokenscope_core::store::ChangeEntry;
use tokenscope_runtime::UiSnapshot;

use super::*;
use crate::detail_state::{DetailMsg, LoadState};
use crate::ui::detail::quota_plan::{self, Hours, PlanDay, PlanInput, Slot};
use crate::ui::detail::quota_plan_data::{self, AccountPlan, HoursCfg};

fn win(key: &str, label: &str, remain: f64, reset_ts: Option<i64>) -> Window {
    Window {
        key: key.into(),
        label: label.into(),
        percent: 100.0 - remain,
        remain_percent: remain,
        status: "ok".into(),
        resets_at: reset_ts.and_then(|ts| {
            chrono::DateTime::from_timestamp(ts, 0).map(|d| d.to_rfc3339())
        }),
        main: key == "monthly" || key == "weekly" || key == "gemini-weekly",
    }
}

#[test]
fn quota_plan_go_week_and_short_capacity_scaling_work() {
    let now = Local
        .with_ymd_and_hms(2026, 12, 4, 9, 0, 0)
        .single()
        .unwrap()
        .timestamp();
    let hex = "0123456789abcdef01234567";
    let ch = ChannelView {
        id: "opencode-go".into(),
        name: "OpenCode Go".into(),
        kind: Kind::Percent,
        has_key: true,
        valid: true,
        updated_at: now,
        quota_plan_scope: Some(hex.into()),
        windows: vec![
            win("monthly", "周期", 60.0, Some(now + 10 * 86_400)),
            win("weekly", "本周", 20.0, Some(now + 3 * 86_400)),
            win("rolling", "5 小时", 100.0, None),
        ],
        ..Default::default()
    };
    let acc = AccountPlan {
        rate: Some(10.0),
        ..Default::default()
    };
    let prepared = quota_plan_data::prepare(&ch, &acc, None, None, now, 900);
    assert!(prepared.reason.is_none());
    assert_eq!(prepared.short_capacity, Some(20.0));
    assert_eq!(prepared.short_reset, None);
    assert_eq!(prepared.week, Some((20.0, now + 3 * 86_400)));

    let input = prepared.to_plan_input().expect("valid Go plan input");
    let hours = Hours::parse("09:00", "19:00").unwrap();
    let res = quota_plan::schedule(&input, now, hours);
    // 首日周窗只剩 20% * 0.5 = 10% 主窗额度，因此第 1 天最多消耗 10%，且重置后补 50%。
    assert!(!res.days.is_empty());
    assert!(
        (res.days[0].used - 10.0).abs() < 0.2,
        "week*0.5 should cap day 1 at 10%, got {}",
        res.days[0].used
    );
    let total_used: f64 = res.days.iter().map(|d| d.used).sum();
    assert!(
        (total_used - 60.0).abs() < 0.5,
        "after weekly replenish to 50%, total should reach 60%, got {total_used}"
    );
}

#[test]
fn quota_plan_day_target_sums_by_due_without_deduping_equal_periods() {
    let day = PlanDay {
        day_start: 1_000,
        used: 25.0,
        slots: vec![
            Slot { start: 1_000, end: 2_000, amount: 5.0, due: 100, short_at: None },
            Slot { start: 2_000, end: 3_000, amount: 7.5, due: 100, short_at: None },
            Slot { start: 4_000, end: 5_000, amount: 12.5, due: 200, short_at: None },
        ],
    };
    assert_eq!(quota_plan::day_target(&day, "周额度"), "12.5% + 12.5%周额度");
}

#[test]
fn quota_plan_sample_rejects_cross_midnight_interval() {
    let before_midnight = Local
        .with_ymd_and_hms(2026, 12, 4, 23, 50, 0)
        .single()
        .unwrap()
        .timestamp();
    let after_midnight = before_midnight + 20 * 60;
    let hours = HoursCfg {
        start: "00:00".into(),
        end: "23:59".into(),
    };
    let mut ch = ChannelView {
        id: "codex".into(),
        kind: Kind::Percent,
        has_key: true,
        valid: true,
        windows: vec![win("weekly", "本周", 80.0, Some(before_midnight + 5 * 86_400))],
        ..Default::default()
    };
    let l1 = quota_plan_data::limits(&ch, &AccountPlan::default());
    let obs1 = quota_plan_data::sample(None, &l1, before_midnight, before_midnight, &hours);
    ch.windows[0].remain_percent = 75.0;
    let l2 = quota_plan_data::limits(&ch, &AccountPlan::default());
    let obs2 = quota_plan_data::sample(Some(&obs1), &l2, after_midnight, after_midnight, &hours);
    assert!(
        obs2.history.is_empty(),
        "跨午夜样本应基于 prior.at 自然日拒绝"
    );
}

#[test]
fn open_detail_skips_ledger_and_grants_when_no_key_or_untracked() {
    let mut app = test_app("w2-nokey");
    let ch_amt = ChannelView {
        id: "deepseek".into(),
        name: "DeepSeek".into(),
        kind: Kind::Amount,
        has_key: false,
        ..Default::default()
    };
    let ch_pts = ChannelView {
        id: "qoder".into(),
        name: "Qoder".into(),
        kind: Kind::Points,
        has_key: true,
        ..Default::default()
    };
    app.snapshot = Arc::new(UiSnapshot {
        channels: Arc::from(vec![ch_amt, ch_pts].into_boxed_slice()),
        ..Default::default()
    });
    let _ = app.open_detail("deepseek".into());
    assert_eq!(app.detail.ledger_state, LoadState::Idle);
    let _ = app.open_detail("qoder".into());
    assert_eq!(app.detail.grants_state, LoadState::Idle);
}

#[test]
fn open_manage_channel_and_open_vault_for_channel_route_context() {
    let mut app = test_app("w2-nav");
    let _ = app.update(Msg::OpenManageChannel(
        "antigravity:0123456789abcdef01234567".into(),
    ));
    assert!(app.win.manage_open);
    assert_eq!(app.manage_tab, ManageTab::Channels);
    assert!(app.channel_form.open_cards.contains("antigravity"));

    let _ = app.update(Msg::OpenVaultForChannel("hapi".into()));
    assert_eq!(app.manage_tab, ManageTab::Vault);
    assert_eq!(app.vault_models.pending_channel.as_deref(), Some("hapi"));

    let mut snap = tokenscope_runtime::vault::VaultSnapshot::default();
    snap.default_channels.insert("v-hapi".into(), "hapi".into());
    let _ = app.update(Msg::VaultLoaded(Ok(snap)));
    assert!(app.vault_form.open_ids.contains("v-hapi"));
    assert!(app.vault_models.pending_channel.is_none());
}

#[test]
fn snapshot_closes_detail_when_channel_hidden_or_removed() {
    let mut app = test_app("w2-close-hidden");
    app.detail_id = Some("deepseek".into());
    let hidden = ChannelView {
        id: "deepseek".into(),
        name: "DeepSeek".into(),
        hidden: true,
        ..Default::default()
    };
    let snap = Arc::new(UiSnapshot {
        channels: Arc::from(vec![hidden].into_boxed_slice()),
        ..Default::default()
    });
    let _ = app.update(Msg::Snapshot(snap));
    assert!(app.detail_id.is_none());
    let toast = app.toast.current.as_ref().expect("should toast closure");
    assert!(toast.is_error);
    assert_eq!(toast.message, "渠道已隐藏或移除，详情已关闭");
}

#[test]
fn ledger_cache_shows_cached_entries_and_preserves_on_refetch_failure() {
    let mut app = test_app("w2-ledger-cache");
    let ch = ChannelView {
        id: "deepseek".into(),
        name: "DeepSeek".into(),
        kind: Kind::Amount,
        has_key: true,
        valid: true,
        ..Default::default()
    };
    app.snapshot = Arc::new(UiSnapshot {
        channels: Arc::from(vec![ch].into_boxed_slice()),
        ..Default::default()
    });
    let _ = app.open_detail("deepseek".into());
    let sample = vec![ChangeEntry {
        start_ts: 1_000,
        end_ts: 1_200,
        delta: -1.5,
        remaining: 48.5,
        samples: 2,
        gap_secs: 0,
    }];
    let _ = app.handle_detail(DetailMsg::LedgerLoaded(
        "deepseek".into(),
        Ok(sample.clone()),
    ));
    assert_eq!(app.ledger_cache.get("deepseek").map(Vec::len), Some(1));

    // Reopen: cached entries appear immediately without switching to Loading.
    let _ = app.open_detail("deepseek".into());
    assert_eq!(app.detail.ledger.len(), 1);
    assert_eq!(app.detail.ledger_state, LoadState::Done);

    // Refetch error preserves cached rows and shows toast.
    let _ = app.handle_detail(DetailMsg::LedgerLoaded(
        "deepseek".into(),
        Err("db busy".into()),
    ));
    assert_eq!(app.detail.ledger.len(), 1);
    assert_eq!(app.detail.ledger_state, LoadState::Done);
    let toast = app.toast.current.as_ref().expect("should toast failure");
    assert_eq!(toast.message, "最近变动刷新失败，先展示上次记录");
}

#[test]
fn codex_need_freshness_amount_preservation_and_save_clear_toasts() {
    let mut app = test_app("w2-codex-state");
    // Switching to urgent without picking an amount keeps need_amount = None.
    let _ = app.handle_detail(DetailMsg::SetCodexNeed("urgent".into()));
    assert_eq!(app.detail.need_kind, "urgent");
    assert_eq!(app.detail.need_amount, None);

    // Freshness resets >12h old urgent and cross-day soon.
    let day1 = Local
        .with_ymd_and_hms(2026, 12, 4, 22, 0, 0)
        .single()
        .unwrap()
        .timestamp();
    let day2 = Local
        .with_ymd_and_hms(2026, 12, 5, 1, 0, 0)
        .single()
        .unwrap()
        .timestamp();
    app.detail.need_kind = "soon".into();
    app.detail.need_at = Some(day1);
    app.detail.need_amount = Some(50.0);
    app.refresh_need_freshness(day2);
    assert_eq!(app.detail.need_kind, "patient");
    assert_eq!(app.detail.need_amount, None);
    assert_eq!(app.detail.need_at, None);

    // Save vs Clear toast distinction.
    app.detail.sub_end_clearing = false;
    let _ = app.handle_detail(DetailMsg::ProfileSaved(Ok(())));
    assert_eq!(
        app.toast.current.as_ref().map(|t| t.message.as_str()),
        Some("订阅到期日已保存")
    );
    app.detail.sub_end_clearing = true;
    let _ = app.handle_detail(DetailMsg::ProfileSaved(Ok(())));
    assert_eq!(
        app.toast.current.as_ref().map(|t| t.message.as_str()),
        Some("已清除订阅到期日")
    );
}

#[test]
fn qoder_logging_and_ag_toggles_and_gc_busy_state_transitions() {
    let mut app = test_app("w2-flags");
    let _ = app.handle_detail(DetailMsg::QoderLogin("qoder".into()));
    assert!(app.detail.qoder_logging);
    let _ = app.handle_detail(DetailMsg::QoderLoginDone(Err("cancelled".into())));
    assert!(!app.detail.qoder_logging);

    let _ = app.handle_detail(DetailMsg::ToggleAgGroup("Claude".into()));
    assert!(app.detail.ag_open_groups.contains("Claude"));
    let _ = app.handle_detail(DetailMsg::ToggleAgGroup("Claude".into()));
    assert!(!app.detail.ag_open_groups.contains("Claude"));
    let _ = app.handle_detail(DetailMsg::ToggleAgModels);
    assert!(app.detail.ag_models_open);

    let _ = app.update(Msg::GoogleCloudRefresh);
    assert!(app.detail.gc_busy);
    let _ = app.update(Msg::GoogleCloudRefreshDone(Err("net".into())));
    assert!(!app.detail.gc_busy);
}

#[test]
fn plan_input_schedule_respects_short_reset_none_activation() {
    let morning = Local
        .with_ymd_and_hms(2026, 12, 4, 9, 0, 0)
        .single()
        .unwrap()
        .timestamp();
    let input = PlanInput {
        remain: 40.0,
        main_reset_at: morning + 5 * 86_400,
        end_at: morning + 5 * 86_400,
        main_period: 7 * 86_400,
        rate_per_hour: 10.0,
        week: None,
        short: Some(100.0),
        short_reset: None,
        short_capacity: Some(20.0),
    };
    let hours = Hours::parse("09:00", "19:00").unwrap();
    let res = quota_plan::schedule(&input, morning, hours);
    // 09:00 启动首个 5h 窗（20%，2h 用完到 11:00），14:00 重置后启动第二个 5h 窗（再 20% 到 16:00）。
    assert_eq!(res.days.len(), 1);
    assert!((res.days[0].used - 40.0).abs() < 0.2);
    assert_eq!(res.days[0].slots.len(), 2);
    assert_eq!(res.days[0].slots[0].start, morning);
    assert_eq!(res.days[0].slots[1].start, morning + 5 * 3_600);
}
