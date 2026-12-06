use super::*;

fn input(end_in_days: i64) -> PlanInput {
    let now = 1_764_720_000;
    PlanInput {
        remain: 100.0,
        main_reset_at: now + 5 * 86_400,
        end_at: now + end_in_days * 86_400,
        main_period: 7 * 86_400,
        rate_per_hour: 10.0,
        week: None,
        short: None,
        short_reset: None,
        short_capacity: None,
    }
}

#[test]
fn hours_reject_invalid_spans() {
    assert!(Hours::parse("09:00", "19:00").is_some());
    assert!(Hours::parse("19:00", "09:00").is_none());
    assert!(Hours::parse("09:00", "09:00").is_none());
    assert!(Hours::parse("9:00", "19:00").is_none());
}

#[test]
fn schedule_without_subscription_end_is_empty() {
    let now = 1_764_720_000;
    let mut i = input(3);
    i.end_at = now - 1;
    assert!(schedule(&i, now, Hours::parse("09:00", "19:00").unwrap()).days.is_empty());
}

#[test]
fn limited_supply_marks_incomplete() {
    let now = 1_764_720_000;
    let mut i = input(30);
    i.remain = 20.0;
    i.rate_per_hour = 1.0;
    let r = schedule(&i, now, Hours::parse("09:00", "19:00").unwrap());
    assert!(!r.days.is_empty());
    assert!(r.incomplete);
}

#[test]
fn evening_does_not_falsely_mark_tomorrow_as_urgent_today() {
    let evening = Local
        .with_ymd_and_hms(2026, 12, 4, 21, 0, 0)
        .single()
        .unwrap()
        .timestamp();
    let i = PlanInput {
        remain: 50.0,
        main_reset_at: evening + 2 * 86_400,
        end_at: evening + 2 * 86_400,
        main_period: 0,
        rate_per_hour: 10.0,
        week: None,
        short: None,
        short_reset: None,
        short_capacity: None,
    };
    let r = schedule(&i, evening, Hours::parse("09:00", "19:00").unwrap());
    assert!(!r.urgent, "晚间已过在线时段，明天排程不得误报为今天该用");
    assert!(r.latest_start.is_some());
}
