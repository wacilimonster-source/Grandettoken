//! 详情页加载、表单校验与保存失败回滚。

use std::sync::Arc;

use tokenscope_core::{fetch::ChannelView, providers::Kind};
use tokenscope_runtime::UiSnapshot;

use super::test_app;
use crate::detail_state::{DetailMsg, LoadState};
use crate::Msg;

#[test]
fn open_detail_resets_state_and_loads_ledger_for_amount_channel() {
    let mut app = test_app("open-detail");
    let ch = ChannelView {
        id: "deepseek".into(),
        name: "DeepSeek".into(),
        kind: Kind::Amount,
        has_key: true,
        valid: true,
        remaining: Some(12.0),
        unit: "CNY".into(),
        ..Default::default()
    };
    app.snapshot = Arc::new(UiSnapshot {
        channels: Arc::from(vec![ch].into_boxed_slice()),
        ..Default::default()
    });
    app.detail.grants_state = LoadState::Failed("old".into());

    let _ = app.update(Msg::OpenDetail("deepseek".into()));

    assert_eq!(app.detail_id.as_deref(), Some("deepseek"));
    assert_eq!(app.focus_index, Some(0));
    assert_eq!(
        app.detail.ledger_state,
        LoadState::Loading,
        "金额型渠道打开详情必须立刻请求台账"
    );
    assert_eq!(
        app.detail.grants_state,
        LoadState::Idle,
        "换渠道时要清掉上一个渠道的到账状态"
    );
}

#[test]
fn detail_need_save_failure_rolls_back_selection() {
    let mut app = test_app("detail-need");
    app.detail.need_kind = "urgent".into();
    app.detail.need_amount = Some(100.0);
    app.detail.need_at = Some(1);
    app.detail.need_saved = ("patient".into(), None, None);

    let _ = app.update(Msg::Detail(DetailMsg::NeedSaved(Err("db locked".into()))));

    assert_eq!(app.detail.need_kind, "patient");
    assert_eq!(app.detail.need_amount, None);
    assert_eq!(app.detail.need_at, None);
    let toast = app.toast.current.as_ref().expect("失败 Toast");
    assert!(toast.is_error);
    assert!(toast.message.contains("保存用量需求失败"));
}

#[test]
fn plan_save_rejects_invalid_hours_before_writing() {
    let mut app = test_app("plan-hours");
    app.detail_id = Some("codex".into());
    app.detail.plan_draft.start = "09:00".into();
    app.detail.plan_draft.end = "08:00".into();

    let _ = app.update(Msg::Detail(DetailMsg::SavePlan));

    let toast = app.toast.current.as_ref().expect("校验失败 Toast");
    assert!(toast.is_error);
    assert!(toast.message.contains("结束时间"));
}
