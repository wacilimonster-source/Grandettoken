//! Wave 1 视图口径回归测试：临期筛选排序、套餐横幅、状态点、缩略卡片、紧凑条与胶囊。

use std::collections::HashMap;

use tokenscope_core::config::Config;
use tokenscope_core::fetch::ChannelView;
use tokenscope_core::google_cloud::{Credit, CreditView};
use tokenscope_core::providers::{AccountExpiry, AccountExpiryState, Expiring, Kind, Window};
use tokenscope_core::view::{self, FormRow, Tone, ViewInput};

use crate::overlay_state::{update_chip_label, update_progress_text, UpdatePhase};
use crate::theme::DARK;
use crate::ui::detail::codex;
use crate::ui::detail::quota_plan_data::{self, AccountPlan, PlanSettings};
use crate::ui::home::cards::dot_kind;
use crate::ui::home::cards_rail::gc_rail;
use crate::ui::home::cards_thumb::thumb_status;
use crate::ui::home::compact::{self, chip_width, chips_of, overflow_text_width, Chip};
use crate::ui::home::dock::dock_tone_color;
use crate::ui::home::{metrics, ordered_channels, pill, quota_banner, top_bar};
use crate::ui::widgets::DotKind;

pub(super) fn sample_channel(i: usize) -> ChannelView {
    ChannelView {
        id: format!("channel-{i}"),
        name: format!("渠道名称{i}"),
        short: format!("C{i}"),
        kind: Kind::Percent,
        has_key: true,
        valid: true,
        remaining: Some(76.0),
        ..Default::default()
    }
}

#[test]
fn nearest_expiry_includes_plan_events_and_orders_ascending() {
    let now = 1_764_720_000;
    let mut pts = ChannelView {
        id: "workbuddy".into(),
        name: "WorkBuddy".into(),
        kind: Kind::Points,
        has_key: true,
        valid: true,
        remaining: Some(200.0),
        expiry_complete: true,
        ..Default::default()
    };
    pts.expiring.push(Expiring {
        at: now + 3 * 86_400,
        amount: 50.0,
        label: "签到".into(),
    });
    let go = ChannelView {
        id: "opencode-go".into(),
        name: "OpenCode Go".into(),
        kind: Kind::Percent,
        has_key: true,
        valid: true,
        remaining: Some(60.0),
        ..Default::default()
    };
    let plans = vec![quota_banner::PlanEvent {
        channel_id: "opencode-go".into(),
        name: "OpenCode Go".into(),
        at: now + 86_400,
        urgent: true,
        target: "20%".into(),
        start_at: Some(now + 3600),
    }];
    assert_eq!(
        metrics::nearest_expiry_at(&go, &plans, now, 7),
        Some(now + 86_400)
    );
    let channels = vec![pts, go];
    let list = ordered_channels(&channels, None, &plans, true, now);
    let ids: Vec<&str> = list.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(
        ids,
        vec!["opencode-go", "workbuddy"],
        "临期筛选须纳入套餐并按最近到期升序"
    );
}

#[test]
fn quota_banner_skips_codex_free_and_keeps_rate_none_within_window() {
    let now = 1_764_720_000;
    let hex = "b".repeat(24);
    let mut free_codex = ChannelView {
        id: "codex".into(),
        name: "Codex".into(),
        kind: Kind::Percent,
        has_key: true,
        valid: true,
        remaining: Some(80.0),
        quota_plan_scope: Some(hex.clone()),
        extra: vec![("套餐".into(), "free_tier".into())],
        updated_at: now,
        ..Default::default()
    };
    free_codex.windows.push(Window {
        key: "monthly".into(),
        label: "本月".into(),
        percent: 20.0,
        remain_percent: 80.0,
        status: "ok".into(),
        resets_at: None,
        main: true,
    });
    assert!(codex::is_free(&free_codex));
    let mut subs = HashMap::new();
    subs.insert(hex.clone(), now + 2 * 86_400);
    let ev_free = quota_banner::events(&[free_codex], &PlanSettings::default(), &subs, now, 900);
    assert!(ev_free.is_empty(), "Codex 免费版不得产出套餐事件");

    // rate 为 None 但截止在 7 个自然日内且未用尽时，仍应产出 urgent=false 事件。
    let mut ag = ChannelView {
        id: format!("antigravity:{hex}"),
        name: "Antigravity".into(),
        kind: Kind::Percent,
        has_key: true,
        valid: true,
        remaining: Some(50.0),
        quota_plan_scope: Some(hex.clone()),
        updated_at: now,
        ..Default::default()
    };
    ag.windows.push(Window {
        key: "gemini-weekly".into(),
        label: "本周".into(),
        percent: 50.0,
        remain_percent: 50.0,
        status: "ok".into(),
        resets_at: None,
        main: true,
    });
    let mut settings = PlanSettings::default();
    let scope = quota_plan_data::scope(&ag).unwrap();
    settings.accounts.insert(
        scope,
        AccountPlan {
            end: Some(now + 2 * 86_400),
            rate: None,
            ..Default::default()
        },
    );
    let ev = quota_banner::events(&[ag], &settings, &HashMap::new(), now, 900);
    assert_eq!(ev.len(), 1);
    assert!(!ev[0].urgent);
}

#[test]
fn dot_kind_respects_fresh_tone_and_antigravity_stale() {
    let now = 1_764_720_000;
    let cfg = Config::default();
    let mut pts = ChannelView {
        id: "workbuddy".into(),
        name: "WorkBuddy".into(),
        kind: Kind::Points,
        has_key: true,
        valid: true,
        remaining: Some(100.0),
        expiry_complete: true,
        updated_at: now,
        ..Default::default()
    };
    pts.expiring.push(Expiring {
        at: now + 86_400,
        amount: 20.0,
        label: "签到".into(),
    });
    let r = view::row_of(&pts, None, &ViewInput::from_cfg(&cfg, now));
    assert_eq!(r.tone, Tone::Warn);
    assert_eq!(
        dot_kind(&pts, &r),
        DotKind::Warn,
        "Fresh+Warn 必须画琥珀点而非绿点"
    );

    let ag_stale = ChannelView {
        id: "antigravity:aaaaaaaaaaaaaaaaaaaaaaaa".into(),
        name: "AG".into(),
        kind: Kind::Percent,
        has_key: true,
        valid: true,
        stale: true,
        remaining: Some(80.0),
        updated_at: now - 3600,
        ..Default::default()
    };
    let r_ag = view::row_of(&ag_stale, None, &ViewInput::from_cfg(&cfg, now));
    assert_eq!(dot_kind(&ag_stale, &r_ag), DotKind::Stale);

    assert_eq!(dock_tone_color(DARK, Tone::Ok), DARK.ok);
    assert_eq!(dock_tone_color(DARK, Tone::Off), DARK.tx4);
}

#[test]
fn thumbnail_status_and_gc_rail_align_with_original() {
    let now = 1_764_720_000;
    let cfg = Config::default();

    // OpenCode Go 使用主窗（周期）重置，不借用短窗。
    let main_reset = chrono::DateTime::from_timestamp(now + 9 * 86_400 + 3600, 0)
        .unwrap()
        .to_rfc3339();
    let short_reset = chrono::DateTime::from_timestamp(now + 3600, 0)
        .unwrap()
        .to_rfc3339();
    let go = ChannelView {
        id: "opencode-go".into(),
        name: "OpenCode Go".into(),
        kind: Kind::Percent,
        has_key: true,
        valid: true,
        remaining: Some(80.0),
        windows: vec![
            Window {
                key: "5h".into(),
                label: "5 小时".into(),
                percent: 20.0,
                remain_percent: 80.0,
                status: "ok".into(),
                resets_at: Some(short_reset),
                main: false,
            },
            Window {
                key: "monthly".into(),
                label: "周期".into(),
                percent: 10.0,
                remain_percent: 90.0,
                status: "ok".into(),
                resets_at: Some(main_reset),
                main: true,
            },
        ],
        updated_at: now,
        ..Default::default()
    };
    let r_go = view::row_of(&go, None, &ViewInput::from_cfg(&cfg, now));
    let (l, r, _) = thumb_status(&go, &r_go, &cfg, now);
    assert_eq!(l, "重置");
    assert_eq!(r, "9天后重置");

    // Qoder 无逐笔但账户不过期。
    let qoder = ChannelView {
        id: "qoder".into(),
        name: "Qoder".into(),
        kind: Kind::Points,
        has_key: true,
        valid: true,
        remaining: Some(100.0),
        account_expiry: Some(AccountExpiry {
            state: AccountExpiryState::Never,
            at: None,
        }),
        updated_at: now,
        ..Default::default()
    };
    let r_q = view::row_of(&qoder, None, &ViewInput::from_cfg(&cfg, now));
    let (ql, qr, _) = thumb_status(&qoder, &r_q, &cfg, now);
    assert_eq!(ql, "账户额度不过期");
    assert_eq!(qr, "逐笔到期未知");

    // Google Cloud 赠金按最早批次汇总。
    let gc = ChannelView {
        id: "google-cloud".into(),
        name: "Google Cloud".into(),
        kind: Kind::Amount,
        has_key: true,
        valid: true,
        unit: "USD".into(),
        google_cloud: Some(CreditView {
            account: Some("acct".into()),
            credits: vec![
                Credit {
                    id: "1".into(),
                    name: "A".into(),
                    scope: "s".into(),
                    unit: "USD".into(),
                    remaining: 40.0,
                    expires_date: Some("2026-12-10".into()),
                },
                Credit {
                    id: "2".into(),
                    name: "B".into(),
                    scope: "s".into(),
                    unit: "USD".into(),
                    remaining: 60.0,
                    expires_date: Some("2026-12-10".into()),
                },
            ],
        }),
        ..Default::default()
    };
    let (gl, gr, _) = gc_rail(&gc, now, true);
    assert!(gl.contains("100.00") && gl.contains("将到期"), "{gl}");
    assert_eq!(gr, "2026-12-10");
}

#[test]
fn top_bar_and_update_chip_states_align() {
    let vis = ChannelView {
        id: "a".into(),
        has_key: true,
        updated_at: 100,
        ..Default::default()
    };
    let hid = ChannelView {
        id: "b".into(),
        has_key: true,
        hidden: true,
        updated_at: 999,
        ..Default::default()
    };
    assert_eq!(top_bar::last_updated_of(&[vis, hid]), Some(100));

    assert_eq!(
        update_chip_label(UpdatePhase::Ready, true, None).as_deref(),
        Some("新版本")
    );
    assert_eq!(
        update_chip_label(UpdatePhase::Downloading, true, Some((50, Some(100)))).as_deref(),
        Some("↓50%")
    );
    assert_eq!(
        update_chip_label(UpdatePhase::Installing, true, None).as_deref(),
        Some("安装中")
    );
    assert_eq!(
        update_chip_label(UpdatePhase::Failed, true, None).as_deref(),
        Some("重试")
    );
    assert_eq!(
        update_progress_text(UpdatePhase::Installing, None),
        "安装中…"
    );
    assert!(
        update_progress_text(UpdatePhase::Downloading, Some((1_048_576, Some(2_097_152))))
            .contains("1.0 MB / 2.0 MB")
    );
}

#[test]
fn compact_and_pill_helpers_align() {
    let chip = Chip {
        id: "opencode-go".into(),
        name: "OpenCode Go".into(),
        short: "OC".into(),
        color: "#111".into(),
        valid_key: true,
        stale: false,
        value: "76.0%".into(),
        tone: 0,
        state: view::ViewState::Fresh,
        dot: DotKind::Ok,
    };
    // 预算 = 按钮内边距 7×2、两段间距 4×2、6 的状态圆点、14 的图标，加数值宽度的上界。
    assert!(chip_width(&chip, 1, 1.0) > chip_width(&chip, 2, 1.0));
    assert!(
        (chip_width(&chip, 2, 1.0) - (42.0 + compact::text_upper("76.0%", 12.0))).abs() < 0.01,
        "{}",
        chip_width(&chip, 2, 1.0)
    );
    assert_eq!(compact::empty_label(&[]), "正在取数…");

    let channels: Vec<ChannelView> = (0..3).map(sample_channel).collect();
    let cfg = Config::default();
    // 放得下三个芯片的宽度：第 0 项保留全名，尾部降级，不折叠。
    let (planned, overflow) = compact::plan(&channels, None, &cfg, 0, false, 380.0, 1.0);
    assert_eq!(overflow, 0);
    assert_eq!(planned[0].1, 0, "第 0 项优先保留全名");
    assert!(planned[2].1 > 0, "尾部先降级");
    // 300 宽放不下三个（全名芯片一个就 120 宽）：降级到头后尾部收进 +N。
    let (planned, overflow) = compact::plan(&channels, None, &cfg, 0, false, 300.0, 1.0);
    assert!(overflow > 0, "应折叠尾部，实际保留 {} 个", planned.len());
    assert_eq!(planned.len() + overflow, 3);

    let many: Vec<ChannelView> = (0..12).map(sample_channel).collect();
    let (folded, ov) = compact::plan(&many, None, &cfg, 0, false, 220.0, 1.0);
    assert!(ov > 0);
    let used: f32 = folded
        .iter()
        .enumerate()
        .map(|(i, (c, lv))| chip_width(c, *lv, 1.0) + if i == 0 { 0.0 } else { 5.0 })
        .sum();
    assert!(used + 5.0 + overflow_text_width(ov, 1.0) <= 220.0 - compact::control_reserve(1.0));

    // chips_of 遵循 home.order 且响应 show_used
    let mut c0 = sample_channel(0);
    c0.windows.push(Window {
        key: "weekly".into(),
        label: "周".into(),
        percent: 32.0,
        remain_percent: 68.0,
        resets_at: None,
        status: "ok".into(),
        main: true,
    });
    let mut cfg_used = Config::default();
    cfg_used.show_used = true;
    cfg_used.sort = "custom".into();
    cfg_used.channel_order = vec!["channel-1".into(), "channel-0".into()];
    let pair = vec![c0, sample_channel(1)];
    let home = view::build_home(&pair, &[], &ViewInput::from_cfg(&cfg_used, 0));
    let chips = chips_of(&pair, Some(&home), &cfg_used, 0, false);
    assert_eq!(chips[0].id, "channel-1");
    assert_eq!(chips[1].value, "32.0%");

    // Pill 空态与陈旧 ~ 前缀
    assert_eq!(pill::empty_state_text(&[]).0, "未配置");
    let failed_ch = ChannelView {
        id: "x".into(),
        has_key: true,
        valid: false,
        ..Default::default()
    };
    assert_eq!(pill::empty_state_text(&[failed_ch]).0, "取数失败");

    let stale_ch = ChannelView {
        id: "deepseek".into(),
        name: "DeepSeek".into(),
        kind: Kind::Amount,
        has_key: true,
        valid: false,
        stale: true,
        remaining: Some(25.0),
        unit: "CNY".into(),
        ..Default::default()
    };
    let stale_row: FormRow = view::row_of(&stale_ch, None, &ViewInput::from_cfg(&cfg, 1000));
    assert!(pill::pill_headline_text(&stale_ch, &stale_row, &cfg).starts_with('~'));
}
