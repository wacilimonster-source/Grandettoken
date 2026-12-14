use super::*;
use crate::fetch::{ChannelView, ClaimState};
use crate::providers::{Expiring, Window};
use chrono::TimeZone;

// ── 夹具 ────────────────────────────────────────────────────────

const NOW: i64 = 1_000_000;

fn base_input() -> ViewInput {
    ViewInput {
        now: NOW,
        warn_percent: 40.0,
        crit_percent: 15.0,
        money_floor: DEFAULT_MONEY_FLOOR,
        stale_after_sec: DEFAULT_STALE_SEC,
        sort: "urgency".into(),
        order: Vec::new(),
    }
}

fn win(label: &str, remain: f64, status: &str, resets_in: Option<i64>) -> Window {
    Window {
        key: String::new(),
        label: label.into(),
        percent: 100.0 - remain,
        remain_percent: remain,
        status: status.into(),
        resets_at: resets_in.map(|s| {
            chrono::Utc.timestamp_opt(NOW + s, 0).unwrap().to_rfc3339()
        }),
        main: label == "周期",
    }
}

/// 一个"全空"的 ChannelView。字段多,测试只改自己关心的那几个。
fn dummy() -> ChannelView {
    ChannelView {
        google_cloud: None,
        quota_plan_scope: None,
        id: String::new(),
        name: String::new(),
        short: String::new(),
        color: String::new(),
        kind: Kind::Amount,
        unstable: false,
        has_key: false,
        valid: false,
        remaining: None,
        used: None,
        total: None,
        unit: String::new(),
        windows: Vec::new(),
        reset_credits: None,
        expiring: Vec::new(),
        expiry_complete: false,
        expiry_stale: false,
        account_expiry: None,
        expiring_soon: None,
        extra: Vec::new(),
        error: None,
        limited: false,
        auth_source: "keyring".into(),
        auth_label: String::new(),
        day: None,
        week: None,
        month: None,
        day_prev: None,
        week_prev: None,
        month_prev: None,
        plan: None,
        estimated: false,
        stale: false,
        recovery: None,
        updated_at: NOW,
        claim: None,
        hidden: false,
        auto_hidden: false,
        peak: None,
        gap_day_from: None,
        gap_week_from: None,
        gap_month_from: None,
        gap_days: Vec::new(),
        accounts: 0,
        grant_today: None,
        grant_week: None,
    }
}

fn amount(id: &str, remaining: f64, claim_amount: Option<f64>) -> ChannelView {
    ChannelView {
        id: id.into(),
        name: id.into(),
        kind: Kind::Amount,
        has_key: true,
        valid: true,
        remaining: Some(remaining),
        unit: "CNY".into(),
        claim: claim_amount.map(|amount| ClaimState {
            amount,
            last_claim_at: None,
            source: "auto".into(),
            days_until_eligible: None,
            eligible: false,
            daily_burn: Some(1.0),
            days_of_balance: Some(remaining),
            shortage_risk: false,
        }),
        ..dummy()
    }
}

fn percent_ch(id: &str, windows: Vec<Window>) -> ChannelView {
    ChannelView {
        id: id.into(),
        name: id.into(),
        kind: Kind::Percent,
        has_key: true,
        valid: true,
        remaining: windows.iter().map(|w| w.remain_percent).next(),
        windows,
        unit: "percent".into(),
        ..dummy()
    }
}

fn points_ch(id: &str, remaining: f64, expiring: Vec<Expiring>) -> ChannelView {
    ChannelView {
        id: id.into(),
        name: id.into(),
        kind: Kind::Points,
        has_key: true,
        valid: true,
        remaining: Some(remaining),
        expiring,
        unit: "credits".into(),
        ..dummy()
    }
}

// ── 七态 ────────────────────────────────────────────────────────

#[test]
fn seven_states_are_distinct() {
    let input = base_input();

    // 没配密钥 = 未配置,不是故障
    let mut v = amount("ds", 0.0, None);
    v.has_key = false;
    assert_eq!(state_of(&v, &input), ViewState::NoKey);

    // 手填密钥取数失败
    let mut v = amount("ds", 3.0, None);
    v.valid = false;
    assert_eq!(state_of(&v, &input), ViewState::Error);

    // 网络失败不能从凭据来源推断成鉴权失效;只有明确拒绝才提示登录。
    let mut v = amount("wb", 3.0, None);
    v.valid = false;
    v.auth_source = "web".into();
    assert_eq!(state_of(&v, &input), ViewState::Error);
    v.recovery = Some(crate::recovery::RecoveryView { phase: "auth".into(), ..Default::default() });
    assert_eq!(state_of(&v, &input), ViewState::Auth);
    v.auth_source = "app".into();
    assert_eq!(state_of(&v, &input), ViewState::Auth);

    // 任一窗口被限流
    let v = percent_ch("oc", vec![
        win("周期", 62.0, "ok", None),
        win("5 小时", 0.0, "rate-limited", Some(7200)),
    ]);
    assert_eq!(state_of(&v, &input), ViewState::Limited);

    // 确定为 0(没限流)= 已用尽,要写 0 而不是 ——
    let v = percent_ch("oc", vec![win("周期", 0.0, "ok", None)]);
    assert_eq!(state_of(&v, &input), ViewState::Exhausted);

    // 数据老了
    let mut v = amount("ds", 50.0, Some(500.0));
    v.updated_at = NOW - DEFAULT_STALE_SEC - 1;
    assert_eq!(state_of(&v, &input), ViewState::Stale);

    // 正常
    assert_eq!(state_of(&amount("ds", 88.0, Some(100.0)), &input), ViewState::Fresh);
}

/// P0 验收①:断网 3 分钟后,四种形态都要能看出"这是旧的"。
/// 这里保证的是**同一个 `state`** —— 四种形态的差异只能存在于"怎么画"。
#[test]
fn offline_three_minutes_is_stale_in_every_form() {
    let mut input = base_input();
    input.stale_after_sec = 180;
    let mut v = amount("ds", 300.0, Some(500.0));
    v.updated_at = input.now - 200;
    let row = row_of(&v, None, &input);
    assert_eq!(row.state, ViewState::Stale);
    assert_eq!(row.qualifier.as_deref(), Some("~"));
    assert_eq!(
        row.headline,
        Headline::money(300.0, "CNY"),
        "旧数据仍然是旧数据的内容,不许改写成 0 或 ——"
    );
    assert!(row.secondary.as_deref().unwrap().contains("前的快照"));
    // 陈旧不等于翻红:颜色仍由真实余量决定,只是多了一层"不确定"的写法
    assert_eq!(row.tone, Tone::Ok);
}

#[test]
fn temporary_failure_keeps_headline_without_auth_or_action_alarm() {
    let input = base_input();
    let mut v = amount("offline", 300.0, Some(500.0));
    v.auth_source = "app".into();
    v.valid = false;
    v.stale = true;
    v.recovery = Some(crate::recovery::RecoveryView { phase: "retrying".into(), attempts: 1, next_retry_at: input.now + 2 });
    let row = row_of(&v, None, &input);
    assert_eq!(row.state, ViewState::Stale);
    assert_eq!(row.headline, Headline::money(300.0, "CNY"));
    assert_eq!(row.qualifier.as_deref(), Some("更新中"));
    assert_eq!(build_home(&[v.clone()], &[], &input).error_count, 0);
    v.recovery.as_mut().unwrap().phase = "unavailable".into();
    assert!(row_of(&v, None, &input).secondary.unwrap().contains("暂时无法更新"));
    v.recovery.as_mut().unwrap().phase = "auth".into();
    assert_eq!(state_of(&v, &input), ViewState::Auth);
    assert_eq!(row_of(&v, None, &input).headline, Headline::money(300.0, "CNY"));
}

#[test]
fn pending_without_history_is_unknown_and_crossed_reset_is_explicit() {
    let input = base_input();
    let mut v = amount("new", 300.0, None);
    v.valid = false;
    v.remaining = None;
    v.recovery = Some(crate::recovery::RecoveryView { phase: "retrying".into(), ..Default::default() });
    let row = row_of(&v, None, &input);
    assert_eq!(row.headline, Headline::unknown());
    assert!(row.secondary.unwrap().contains("正在获取"));
    v.stale = true;
    v.updated_at = input.now - 600;
    let mut w = win("本周", 80.0, "ok", None);
    w.resets_at = Some(chrono::DateTime::from_timestamp(input.now - 300, 0).unwrap().to_rfc3339());
    v.windows = vec![w];
    assert!(row_of(&v, None, &input).secondary.unwrap().contains("上一周期数据"));
}

// ── 五桶 ────────────────────────────────────────────────────────

/// P0 验收②:只剩 ¥0.03、又没有分母的渠道 —— 必须不是绿的,且排在最前面。
#[test]
fn pennyless_channel_without_denominator_is_the_most_urgent() {
    let input = base_input();
    let poor = amount("poor", 0.03, None);
    let rich = amount("rich", 88.0, Some(100.0));
    let home = build_home(&[rich, poor], &[], &input);

    assert_eq!(home.rows[0].id, "poor", "排在还剩 ¥88 的前面");
    assert_eq!(home.risk.as_deref(), Some("poor"));
    assert_eq!(home.rows[0].tier, TIER_ACTION, "低于底线 → T0");
    assert_eq!(home.rows[0].tone, Tone::Bad, "不许因为算不出比例就判健康");
    assert_eq!(home.rows[0].qualifier.as_deref(), Some("低于底线"));
}

#[test]
fn no_denominator_money_still_competes_by_absolute_amount() {
    let input = base_input();
    // 都高于底线(¥10)时才轮到"比钱"
    let poor = amount("a", 30.0, None);
    let rich = amount("b", 500.0, None);
    let home = build_home(&[rich, poor], &[], &input);
    assert_eq!(home.order, vec!["a".to_string(), "b".to_string()], "钱少的在前面");
    assert!(home.rows.iter().all(|r| r.tier == TIER_MONEY));
}

#[test]
fn buckets_never_mix_units() {
    let input = base_input();
    let tight_pct = percent_ch("pct", vec![win("周期", 8.0, "ok", None)]);
    let money = amount("money", 500.0, None);
    let pts = points_ch("pts", 1000.0, vec![]);
    let healthy = percent_ch("ok", vec![win("周期", 90.0, "ok", None)]);
    let home = build_home(&[healthy, pts, money, tight_pct], &[], &input);

    let tier_of = |id: &str| home.rows.iter().find(|r| r.id == id).unwrap().tier;
    assert_eq!(tier_of("money"), TIER_MONEY);
    assert_eq!(tier_of("pts"), TIER_POINTS);
    assert_eq!(tier_of("pct"), TIER_RATIO);
    assert_eq!(tier_of("ok"), TIER_RATIO);
    // 桶与桶之间不比大小:¥500 不会因为"500 > 8"就被推到 T1 后面去看不到的地方,
    // 但 T1(有比例)整体排在 T2(只有绝对额)之前 —— 这是设计里定死的桶序。
    assert_eq!(home.order.join(","), "pct,ok,money,pts");
}

/// 积分型的风险是过期,不是余额低:近 7 天到期占比大的排前面。
#[test]
fn points_sort_by_expiring_share() {
    let input = base_input();
    let near = points_ch("near", 1000.0, vec![
        Expiring { at: NOW + 3 * 86_400, amount: 600.0, label: "签到".into() },
        Expiring { at: NOW + 300 * 86_400, amount: 400.0, label: "活动".into() },
    ]);
    let far = points_ch("far", 1000.0, vec![
        Expiring { at: NOW + 300 * 86_400, amount: 1000.0, label: "活动".into() },
    ]);
    let home = build_home(&[far, near], &[], &input);
    assert_eq!(home.order, vec!["near".to_string(), "far".to_string()]);
    let near_row = home.rows.iter().find(|r| r.id == "near").unwrap();
    assert_eq!(near_row.tone, Tone::Bad, "7 天内到期占比 60% ≥ 30% → 红");
}

#[test]
fn expired_and_stale_points_do_not_create_current_risk() {
    let mut ch = points_ch("qoder", 100.0, vec![
        Expiring { at: NOW - 1, amount: 80.0, label: "已过期".into() },
        Expiring { at: NOW + 60, amount: 20.0, label: "临期".into() },
    ]);
    assert!((expiring_share(&ch, 7, NOW) - 0.2).abs() < f64::EPSILON);
    ch.expiry_stale = true;
    assert_eq!(expiring_share(&ch, 7, NOW), 0.0);
}

// ── 绑定窗(D03)─────────────────────────────────────────────────

/// P0 验收③:短窗限流时,主数字必须切到那个窗,四种形态都报它。
#[test]
fn limited_window_binds_the_headline() {
    let input = base_input();
    let v = percent_ch("oc", vec![
        win("周期", 62.0, "ok", Some(5 * 86_400)),
        win("5 小时", 0.0, "rate-limited", Some(7200)),
    ]);
    let row = row_of(&v, None, &input);
    assert_eq!(row.state, ViewState::Limited);
    assert_eq!(row.binding_window.as_deref(), Some("5 小时"));
    assert_eq!(row.headline, Headline::percent(0.0), "大数字必须是这个窗的 0%");
    assert_eq!(row.tone, Tone::Bad);
    assert_eq!(row.qualifier.as_deref(), Some("限流"));
    let sec = row.secondary.as_deref().unwrap();
    assert!(sec.contains("5 小时窗"), "先说哪个窗:{sec}");
    assert!(sec.contains("2.0 小时 后恢复"), "再说多久:{sec}");
    assert!(sec.contains("周期 62%"), "最后是其它窗:{sec}");
    assert_eq!(row.eta_secs, Some(7200));
}

#[test]
fn binding_window_is_the_tightest_one_even_without_rate_limit() {
    let input = base_input();
    let v = percent_ch("oc", vec![
        win("周期", 62.0, "ok", None),
        win("5 小时", 4.0, "ok", None),
    ]);
    let row = row_of(&v, None, &input);
    assert_eq!(row.binding_window.as_deref(), Some("5 小时"));
    assert_eq!(row.headline, Headline::percent(4.0));
    assert_eq!(row.tone, Tone::Bad, "4% < crit 15%");
}

#[test]
fn codex_weekly_headline_preserves_short_window_risk_and_recovery() {
    let input = base_input();
    let mut week = win("本周", 98.0, "ok", Some(7 * 86_400));
    week.main = true;
    let mut v = percent_ch("codex", vec![
        week, win("5 小时", 0.0, "rate-limited", Some(7200)),
    ]);
    let row = row_of(&v, None, &input);
    assert_eq!(row.headline, Headline::percent(98.0));
    assert_eq!(row.binding_window.as_deref(), Some("5 小时"));
    assert_eq!(row.state, ViewState::Limited);
    assert_eq!(row.tone, Tone::Bad);
    assert_eq!(row.eta_secs, Some(7200));
    assert!(row.secondary.unwrap().contains("5 小时窗"));
    v.windows[1].status = "ok".into();
    v.windows[1].remain_percent = 4.0;
    let row = row_of(&v, None, &input);
    assert_eq!(row.headline, Headline::percent(98.0));
    assert_eq!(row.tone, Tone::Bad); // 短窗告急仍参与风险判断
}

#[test]
fn codex_notifications_follow_actual_risk_instead_of_weekly_headline() {
    let mut week = win("本周", 87.0, "ok", None);
    week.main = true;
    let mut v = percent_ch("codex", vec![week, win("5 小时", 4.0, "ok", None)]);
    assert_eq!(notification_window(&v).unwrap().label, "5 小时");
    assert_eq!(notification_window(&v).unwrap().remain_percent, 4.0);
    v.windows[0].remain_percent = 0.0;
    v.windows[0].status = "rate-limited".into();
    assert_eq!(notification_window(&v).unwrap().label, "本周");
    // 非 Codex/Antigravity 仍按原有主窗判定,不因这次展示调整改变通知口径。
    v.id = "opencode-go".into();
    v.windows[0].remain_percent = 87.0;
    v.windows[0].status = "ok".into();
    assert_eq!(notification_window(&v).unwrap().label, "本周");
}

#[test]
fn antigravity_gemini_weekly_headline_ignores_third_party_limit() {
    let input = base_input();
    let mut gem = win("Gemini 本周", 80.4, "ok", Some(7 * 86_400));
    gem.main = true;
    let v = percent_ch("antigravity", vec![
        gem,
        win("Claude/GPT 5 小时", 0.0, "rate-limited", Some(3600)),
    ]);
    let row = row_of(&v, None, &input);
    assert_eq!(row.headline, Headline::percent(80.4));
    assert_eq!(row.state, ViewState::Fresh);
    assert_eq!(row.tone, Tone::Ok);
    assert_eq!(notification_window(&v).unwrap().label, "Claude/GPT 5 小时");

    let mut gem_lim = win("Gemini 本周", 0.0, "rate-limited", Some(7 * 86_400));
    gem_lim.main = true;
    let v_lim = percent_ch("antigravity", vec![gem_lim]);
    let row_lim = row_of(&v_lim, None, &input);
    assert_eq!(row_lim.state, ViewState::Limited);
    assert_eq!(row_lim.tone, Tone::Bad);
}

// ── 颜色与"确定是 0" ───────────────────────────────────────────

#[test]
fn tone_follows_thresholds_and_treats_unknown_as_off() {
    let input = base_input();
    assert_eq!(row_of(&amount("a", 30.0, Some(100.0)), None, &input).tone, Tone::Warn,
        "30% 落在 warn 40 与 crit 15 之间");
    assert_eq!(row_of(&amount("a", 10.0, Some(100.0)), None, &input).tone, Tone::Bad);
    let nameless = ChannelView { remaining: None, ..amount("a", 0.0, None) };
    assert_eq!(row_of(&nameless, None, &input).tone, Tone::Off, "没数字 = 不知道,不是绿");
}

/// 未配置 / 鉴权 / 取数失败写「——」,都要与"确定为 0"区分开。
#[test]
fn unknown_is_not_zero() {
    let input = base_input();
    let mut nokey = amount("ds", 0.0, None);
    nokey.has_key = false;
    assert!(row_of(&nokey, None, &input).headline.is_unknown());

    let zeroed = percent_ch("oc", vec![win("周期", 0.0, "ok", None)]);
    let row = row_of(&zeroed, None, &input);
    assert_eq!(row.headline, Headline::percent(0.0), "确定是 0 就写 0");
    assert!(!row.headline.is_unknown(), "0 不是「没有数字」");
    assert_eq!(row.state, ViewState::Exhausted);
}

// ── 排序模式与签到 ──────────────────────────────────────────────

#[test]
fn legacy_sort_modes_still_work() {
    let mut input = base_input();
    let a = ChannelView { day: Some(1.0), ..amount("a", 9.0, None) };
    let b = ChannelView { day: Some(5.0), ..amount("b", 3.0, None) };

    input.sort = "balance".into();
    let none_bal = ChannelView { remaining: None, ..amount("c", 0.0, None) };
    let zero_bal = amount("d", 0.0, None);
    assert_eq!(
        build_home(&[b.clone(), none_bal, zero_bal, a.clone()], &[], &input).order,
        vec!["a".to_string(), "b".to_string(), "d".to_string(), "c".to_string()],
        "余额降序，None 置尾"
    );

    input.sort = "dayUsage".into();
    assert_eq!(build_home(&[a.clone(), b.clone()], &[], &input).order,
        vec!["b".to_string(), "a".to_string()], "今日消耗降序");

    input.sort = "custom".into();
    input.order = vec!["a".into(), "b".into()];
    assert_eq!(build_home(&[b, a], &[], &input).order,
        vec!["a".to_string(), "b".to_string()]);
}

#[test]
fn percent_mode_maps_to_urgency() {
    let mut input = base_input();
    input.sort = "percent".into(); // 老配置
    let healthy = percent_ch("ok", vec![win("周期", 90.0, "ok", None)]);
    let limited = percent_ch("lim", vec![win("周期", 0.0, "rate-limited", None)]);
    let home = build_home(&[healthy, limited], &[], &input);
    assert_eq!(home.order[0], "lim", "读到 percent 时按 urgency 排");
}

/// 签到:参与了才进分母;全签完也要留得下"✓ N/N"(D09 的后端那一半)。
#[test]
fn checkin_counts_only_active_channels() {
    let input = base_input();
    let a = amount("a", 50.0, Some(100.0));
    let b = amount("b", 50.0, Some(100.0));
    let hidden = ChannelView { hidden: true, ..amount("c", 50.0, Some(100.0)) };
    let cks = vec![
        CheckinInput { id: "a".into(), enabled: true, done_today: true },
        CheckinInput { id: "b".into(), enabled: true, done_today: false },
        CheckinInput { id: "c".into(), enabled: true, done_today: false },
        CheckinInput { id: "z".into(), enabled: false, done_today: false },
    ];
    let home = build_home(&[a.clone(), b.clone(), hidden], &cks, &input);
    let ck = home.checkin.clone().unwrap();
    assert_eq!((ck.total, ck.done), (2, 1), "隐藏的与没开的不进分母");
    assert_eq!(ck.pending, vec!["b".to_string()]);

    // 全签完:仍然报 2/2,而不是"这个东西不存在了"
    let cks2 = vec![
        CheckinInput { id: "a".into(), enabled: true, done_today: true },
        CheckinInput { id: "b".into(), enabled: true, done_today: true },
    ];
    let home2 = build_home(&[a, b], &cks2, &input);
    let ck2 = home2.checkin.unwrap();
    assert_eq!((ck2.total, ck2.done), (2, 2));
    assert!(ck2.pending.is_empty());
}

#[test]
fn hidden_channels_stay_out_of_the_order() {
    let input = base_input();
    let mut hidden = amount("hide", 0.0, None);
    hidden.hidden = true;
    let shown = amount("show", 900.0, None);
    let home = build_home(&[hidden.clone(), shown], &[], &input);
    assert_eq!(home.order, vec!["show".to_string()]);
    // 但管理页还能查它自己的状态(不该因为隐藏就失去结论)
    assert_eq!(row_of(&hidden, None, &input).state, ViewState::Exhausted);
}

// ── 契约 / 整体 ────────────────────────────────────────────────

/// P0 验收④:同一个渠道在四种形态里必须是同一份数据 —— 因为四种形态
/// 现在共用同一个 `FormRow`,它们之间不可能不一致。
#[test]
fn one_row_serializes_once() {
    let input = base_input();
    let v = percent_ch("oc", vec![win("周期", 62.0, "ok", Some(86_400 * 5))]);
    let row = row_of(&v, None, &input);
    let j = serde_json::to_value(&row).unwrap();
    assert_eq!(j["state"], "fresh");
    assert_eq!(j["tone"], "ok", "62% 高于 warn 线 40%");
    assert_eq!(j["tier"], TIER_RATIO);
    assert_eq!(j["bindingWindow"], "周期");
    // 前端直接看 `headline.percent` / `headline.amount` / `headline.points`,不用判标签
    assert_eq!(j["headline"], serde_json::json!({ "percent": 62.0 }));
    assert_eq!(j["checkin"]["enabled"], false);
    assert!(j["ageSecs"].is_i64());
}

#[test]
fn counts_feed_the_group_headers() {
    let input = base_input();
    let ok = percent_ch("ok", vec![win("周期", 90.0, "ok", None)]);
    let mut failed = amount("bad", 5.0, None);
    failed.valid = false;
    let mut old = amount("old", 50.0, Some(100.0));
    old.updated_at = NOW - DEFAULT_STALE_SEC - 10;
    let home = build_home(&[ok, failed, old], &[], &input);
    assert_eq!(home.action_count, 1, "取数失败 = 需要动作");
    assert_eq!(home.error_count, 1);
    assert_eq!(home.stale_count, 1);
    assert_eq!(home.risk.as_deref(), Some("bad"));
}

/// 风险带第一格:人民币合计 + 其它币种并列(不折算)。
#[test]
fn totals_keep_currencies_side_by_side() {
    let input = base_input();
    let mut cny1 = amount("a", 1200.0, None);
    cny1.unit = "CNY".into();
    cny1.day = Some(10.0);
    cny1.day_prev = Some(8.0);
    let mut cny2 = amount("b", 84.6, None);
    cny2.unit = "CNY".into();
    cny2.day = Some(2.4);
    cny2.day_prev = Some(4.0);
    let mut usd = amount("c", 42.1, None);
    usd.unit = "USD".into();
    let hidden = ChannelView { hidden: true, ..amount("d", 999.0, None) };
    let pts = points_ch("e", 1000.0, vec![]);

    let home = build_home(&[cny1, cny2, usd, hidden, pts], &[], &input);
    let t = &home.totals;
    assert_eq!(t.cny, Some(1284.6), "¥1200 + ¥84.6");
    assert_eq!(t.others.len(), 1);
    assert_eq!(t.others[0].unit, "USD");
    assert_eq!((t.others[0].amount * 10.0).round(), 421.0, "42.1 并列,不折算");
    assert_eq!((t.today.unwrap() * 10.0).round(), 124.0, "今日 ¥12.4");
    assert_eq!((t.today_prev.unwrap() * 10.0).round(), 120.0, "昨日同时段 ¥12.0");
    assert_eq!(t.hidden, 1, "隐藏的既不进余额也不消失");
}

/// 一个 CNY 渠道都没有时,总余额是 None —— 不要拿 0 冒充"没钱了"。
#[test]
fn totals_are_none_when_there_is_nothing_to_sum() {
    let input = base_input();
    let home = build_home(&[points_ch("e", 1000.0, vec![])], &[], &input);
    assert_eq!(home.totals.cny, None);
    assert!(home.totals.others.is_empty());
    assert_eq!(home.totals.today, None);
}

#[test]
fn days_of_balance_surface_in_the_secondary_line() {
    let input = base_input();
    let row = row_of(&amount("ds", 30.0, Some(100.0)), None, &input);
    assert_eq!(row.eta_secs, Some(30 * 86_400));
    assert_eq!(row.secondary.as_deref(), Some("按当前速度约可用 30 天"));
}
