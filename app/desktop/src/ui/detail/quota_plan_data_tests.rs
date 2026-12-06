use super::*;
use tokenscope_core::providers::Kind;

fn ch(id: &str, scope: Option<&str>, windows: Vec<Window>) -> ChannelView {
    ChannelView {
        id: id.into(),
        name: id.into(),
        kind: Kind::Percent,
        has_key: true,
        valid: true,
        updated_at: 1_000,
        quota_plan_scope: scope.map(str::to_string),
        windows,
        ..Default::default()
    }
}

fn win(key: &str, remain: f64, reset: i64) -> Window {
    Window {
        key: key.into(),
        label: key.into(),
        percent: 100.0 - remain,
        remain_percent: remain,
        status: "ok".into(),
        resets_at: Some(
            chrono::DateTime::from_timestamp(reset, 0)
                .unwrap()
                .to_rfc3339(),
        ),
        main: false,
    }
}

#[test]
fn scope_and_limits_follow_channel_kind() {
    let hex = "0123456789abcdef01234567";
    let c = ch("codex", Some(hex), vec![win("weekly", 60.0, 2_000)]);
    assert_eq!(scope(&c).as_deref(), Some("codex:0123456789abcdef01234567"));
    let l = limits(&c, &AccountPlan::default());
    assert_eq!(l.main.as_ref().map(|m| m.key.as_str()), Some("weekly"));
    assert_eq!(l.main_period, WEEK);
    assert!(l.needs_short);

    let gem = ch(
        &format!("antigravity:{hex}"),
        None,
        vec![win("gemini-weekly", 50.0, 2_000), win("gemini-5h", 80.0, 1_500)],
    );
    let l = limits(&gem, &AccountPlan::default());
    assert_eq!(l.main.as_ref().map(|m| m.key.as_str()), Some("gemini-weekly"));
    assert!(l.needs_short);
    let weekly_only = AccountPlan {
        weekly_only: true,
        ..Default::default()
    };
    assert!(!limits(&gem, &weekly_only).needs_short || l.short.is_some());
}

#[test]
fn sampling_pairs_only_bounded_intervals_inside_work_hours() {
    let hex = "0123456789abcdef01234567";
    let c = ch("codex", Some(hex), vec![win("weekly", 60.0, 100_000)]);
    let l = limits(&c, &AccountPlan::default());
    let hours = HoursCfg::default();
    // 2026-12-03 10:00 local 附近的两次采样。
    let base = Local
        .with_ymd_and_hms(2026, 12, 3, 10, 0, 0)
        .single()
        .unwrap()
        .timestamp();
    let mut l = l;
    if let Some(main) = l.main.as_mut() {
        main.reset = Some(base + 86_400);
    }
    let first = sample(None, &l, base, base, &hours);
    let mut l2 = l.clone();
    l2.main = l.main.map(|mut m| {
        m.remaining = 58.0;
        m
    });
    let second = sample(Some(&first), &l2, base + 1800, base + 1800, &hours);
    assert_eq!(second.history.len(), 1);
    assert!((second.history[0].used - 2.0).abs() < 1e-9);
    let mut l3 = l2.clone();
    l3.main = l2.main.map(|mut m| {
        m.remaining = 56.0;
        m
    });
    let third = sample(Some(&second), &l3, base + 3600, base + 3600, &hours);
    assert_eq!(third.history.len(), 2);
    let (rate, _) = pace(&third.history, base + 3600);
    assert!((rate.unwrap() - 4.0).abs() < 1e-6);
}

#[test]
fn prepare_reports_missing_deadline_and_exhaustion() {
    let hex = "0123456789abcdef01234567";
    let c = ch("codex", Some(hex), vec![win("weekly", 0.0, 300_000), win("5h", 80.0, 150_000)]);
    let prepared = prepare(&c, &AccountPlan::default(), None, None, 1_000, 9_000);
    assert!(prepared.reason.as_deref().unwrap().contains("订阅到期"));

    let prepared = prepare(
        &c,
        &AccountPlan::default(),
        Some(200_000),
        Some(hex),
        1_000,
        9_000,
    );
    assert!(prepared.exhausted);
    assert_eq!(prepared.reason.as_deref(), Some("本期额度已用完"));
}

#[test]
fn pro_tier_does_not_need_short_window() {
    assert!(tier_is_pro("Pro"));
    assert!(tier_is_pro("pro 100"));
    assert!(!tier_is_pro("plus"));
    assert!(!tier_is_pro("pro student"));
}
