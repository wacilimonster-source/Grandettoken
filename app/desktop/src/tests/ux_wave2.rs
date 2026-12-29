//! Wave 2 回归测试：Toast 时长/点击、Antigravity 卡片双窗展示、详情去重/探针/到账折叠、
//! Gemini 截止日期宽容解析与跨通道滚动归顶。

use tokenscope_core::config::Config;
use tokenscope_core::fetch::{ChannelView, ProbeReport};
use tokenscope_core::providers::{Kind, Window};

use super::test_app;
use crate::detail_state::{CodexTab, DetailMsg};
use crate::handlers::detail_plan::parse_local_datetime_input;
use crate::toast::{Toast, TOAST_ERR_MS, TOAST_MS};
use crate::ui::detail::{caption_text, detail_scroll_key};
use crate::ui::home::cards_rail::ag_rail;
use crate::Msg;

#[test]
fn toast_durations_extend_for_errors() {
    let ok = Toast {
        id: 1,
        message: "已保存".into(),
        is_error: false,
    };
    let err = Toast {
        id: 2,
        message: "保存失败".into(),
        is_error: true,
    };
    assert_eq!(ok.duration_ms(), TOAST_MS);
    assert_eq!(err.duration_ms(), TOAST_ERR_MS);
    assert!(err.duration_ms() > ok.duration_ms());
}

#[test]
fn ag_rail_shows_5h_countdown_and_weekly_reset_together() {
    let now = 1_764_720_000;
    let rfc = |ts| chrono::DateTime::from_timestamp(ts, 0).unwrap().to_rfc3339();
    let ch = ChannelView {
        id: "antigravity:0123456789abcdef01234567".into(),
        kind: Kind::Percent,
        has_key: true,
        valid: true,
        windows: vec![
            Window {
                key: "gemini-5h".into(),
                label: "Gemini 5 小时".into(),
                percent: 25.0,
                remain_percent: 75.0,
                resets_at: Some(rfc(now + 2 * 3600)),
                status: "ok".into(),
                main: false,
            },
            Window {
                key: "gemini-weekly".into(),
                label: "Gemini 本周".into(),
                percent: 40.0,
                remain_percent: 60.0,
                resets_at: Some(rfc(now + 2 * 86_400)),
                status: "ok".into(),
                main: true,
            },
        ],
        ..Default::default()
    };
    let (left, right, warn) = ag_rail(&ch, &Config::default(), now);
    assert!(left.contains("Gemini 5h"), "左侧应含 5h 窗：{left}");
    assert!(left.contains("75.0%"), "左侧应含百分比：{left}");
    assert!(left.contains("后重置"), "左侧应含 5h 倒计时：{left}");
    assert!(right.starts_with("周重置"), "右侧应展示周重置日期：{right}");
    assert!(!warn);
}

#[test]
fn gemini_deadline_parser_supports_three_formats_and_rejects_bad() {
    let d1 = parse_local_datetime_input("2026-12-31").expect("纯日期应默认当日 23:59:59");
    let d2 = parse_local_datetime_input("2026-12-31 18:30").expect("空格分隔时间应通过");
    let d3 = parse_local_datetime_input("2026-12-31T18:30").expect("ISO T 格式应保持兼容");
    assert_eq!(d2, d3);
    assert!(d1 > d2, "纯日期应落在该日 23:59:59 晚于 18:30");
    assert!(parse_local_datetime_input("2026/12/31").is_none());
    assert!(parse_local_datetime_input("not-a-date").is_none());
}

#[test]
fn detail_probe_toast_dismiss_grants_toggle_and_sub_end_jump() {
    let mut app = test_app("ux-w2-detail");
    app.detail_id = Some("codex".into());

    // 到账折叠切换
    assert!(!app.detail.grants_all);
    let _ = app.update(Msg::Detail(DetailMsg::ToggleGrantsAll));
    assert!(app.detail.grants_all);

    // 探针完成自动弹轻提示并支持关闭
    let report = ProbeReport {
        id: "codex".into(),
        name: "Codex".into(),
        ok: true,
        auth_label: "本机登录".into(),
        url_used: Some("https://api.example.com".into()),
        elapsed_ms: 85,
        remaining: Some(80.0),
        used: Some(20.0),
        total: Some(100.0),
        unit: "%".into(),
        error: None,
        snapshot_last_at: None,
        snapshot_count_7d: 0,
        accounts: 1,
    };
    let _ = app.update(Msg::Detail(DetailMsg::ProbeDone("codex".into(), Ok(report))));
    assert!(app.detail.probe.is_some());
    assert!(app
        .toast
        .current
        .as_ref()
        .is_some_and(|t| !t.is_error && t.message.contains("85ms")));
    let _ = app.update(Msg::Detail(DetailMsg::DismissProbe));
    assert!(app.detail.probe.is_none());

    // 从计划页签点去编辑订阅到期日，自动切回「建议」页签并开启编辑
    app.detail.codex_tab = CodexTab::Plan;
    let _ = app.update(Msg::Detail(DetailMsg::BeginSubEndEdit));
    assert_eq!(app.detail.codex_tab, CodexTab::Advice);
    assert!(app.detail.sub_end_editing);
}

#[test]
fn detail_caption_excludes_raw_error_and_scroll_keys_differ() {
    let ch = ChannelView {
        id: "deepseek".into(),
        kind: Kind::Amount,
        has_key: true,
        valid: false,
        stale: true,
        updated_at: 1_764_720_000,
        error: Some("502 Bad Gateway".into()),
        ..Default::default()
    };
    let cap = caption_text(&ch);
    assert!(cap.contains("保留上次快照"));
    assert!(
        !cap.contains("502 Bad Gateway"),
        "错误详情已独立到顶部错误横幅，不再塞入副标题"
    );
    assert_ne!(detail_scroll_key("codex"), detail_scroll_key("deepseek"));
}
