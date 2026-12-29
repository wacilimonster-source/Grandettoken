//! Wave 1 交互内核回归测试：6 层 Esc 退栈、ManageReturn 来源感知返回、
//! 远程浮层焦点/状态与 SyncForget / Quit 防护。

use std::sync::Arc;

use tokenscope_core::fetch::ChannelView;
use tokenscope_runtime::UiSnapshot;

use super::test_app;
use crate::detail_state::DetailMsg;
use crate::handlers::ManageReturn;
use crate::ui::home::footer::FooterActive;
use crate::ui::manage::ManageTab;
use crate::window_form::WindowForm;
use crate::Msg;

fn sample_channel(id: &str) -> ChannelView {
    ChannelView {
        id: id.into(),
        name: id.into(),
        has_key: true,
        valid: true,
        ..Default::default()
    }
}

#[test]
fn escape_walks_six_layers_and_respects_dirty_plan_double_confirm() {
    let mut app = test_app("ux-w1-esc");
    app.snapshot = Arc::new(UiSnapshot {
        channels: Arc::from(vec![sample_channel("codex")].into_boxed_slice()),
        ..Default::default()
    });
    app.run.hotkey_recording = true;
    app.show_remote = true;
    app.remote.renaming = Some(("peer-1".into(), "旧名".into()));
    app.show_update_card = true;
    app.detail_id = Some("codex".into());
    app.detail.sub_end_editing = true;
    app.detail.sub_end_draft = "2026-12-31".into();
    app.detail.plan_open = true;
    app.detail.plan_saved = Some(app.detail.plan_draft.clone());
    app.detail.plan_draft.rate = "12".into();
    app.detail.plan_dirty = true;

    // 1. 快捷键录制
    let _ = app.update(Msg::KeyEscape);
    assert!(!app.run.hotkey_recording);
    assert!(app.show_remote);

    // 2a. 远程重命名 -> 2b. 远程浮层
    let _ = app.update(Msg::KeyEscape);
    assert!(app.remote.renaming.is_none());
    assert!(app.show_remote);
    let _ = app.update(Msg::KeyEscape);
    assert!(!app.show_remote);
    assert!(app.show_update_card);

    // 3. 更新提示卡
    let _ = app.update(Msg::KeyEscape);
    assert!(!app.show_update_card);
    assert!(app.detail_id.is_some());

    // 4a. 订阅到期日编辑
    let _ = app.update(Msg::KeyEscape);
    assert!(!app.detail.sub_end_editing);
    assert!(app.detail.plan_open);

    // 4b. 脏套餐计划表单：第一次 Esc 提示确认、不丢草稿
    let _ = app.update(Msg::KeyEscape);
    assert!(app.detail.plan_open, "首次 Esc 须先提示确认");
    assert!(app.detail.plan_discard_armed);
    assert_eq!(app.detail.plan_draft.rate, "12");
    assert!(app.toast.current.as_ref().is_some_and(|t| t.is_error));

    // 4c. 第二次 Esc 恢复原值并收起计划表单，但保留详情弹层
    let _ = app.update(Msg::KeyEscape);
    assert!(!app.detail.plan_open);
    assert!(!app.detail.plan_dirty);
    assert!(!app.detail.plan_discard_armed);
    assert_eq!(app.detail.plan_draft.rate, "");
    assert_eq!(app.detail_id.as_deref(), Some("codex"));

    // 4d. 再按 Esc 关闭详情弹层
    let _ = app.update(Msg::KeyEscape);
    assert!(app.detail_id.is_none());
}

#[test]
fn manage_return_target_restores_detail_home_or_index() {
    let mut app = test_app("ux-w1-return");
    app.snapshot = Arc::new(UiSnapshot {
        channels: Arc::from(vec![sample_channel("deepseek")].into_boxed_slice()),
        ..Default::default()
    });

    // 从详情跳渠道设置：内层确认 -> 内层表单 -> 返回原详情
    app.detail_id = Some("deepseek".into());
    let _ = app.update(Msg::OpenManageChannel("deepseek".into()));
    assert!(app.win.manage_open);
    assert_eq!(app.manage_tab, ManageTab::Channels);
    assert_eq!(app.manage_return, ManageReturn::Detail("deepseek".into()));

    app.channel_form.custom_box_open = true;
    app.channel_form.delete_confirm = Some("deepseek".into());
    let _ = app.update(Msg::KeyEscape);
    assert!(app.channel_form.delete_confirm.is_none());
    assert!(app.channel_form.custom_box_open, "只退确认条，不退表单");
    let _ = app.update(Msg::KeyEscape);
    assert!(!app.channel_form.custom_box_open);
    assert!(app.win.manage_open, "只退表单，不退设置页");
    let _ = app.update(Msg::KeyEscape);
    assert!(!app.win.manage_open);
    assert_eq!(app.detail_id.as_deref(), Some("deepseek"), "须直接回到原渠道详情");

    // 从详情跳密钥箱：点击 ManageBack 也回原详情
    let _ = app.update(Msg::OpenVaultForChannel("deepseek".into()));
    assert_eq!(app.manage_tab, ManageTab::Vault);
    assert_eq!(app.manage_return, ManageReturn::Detail("deepseek".into()));
    let _ = app.update(Msg::ManageBack);
    assert!(!app.win.manage_open);
    assert_eq!(app.detail_id.as_deref(), Some("deepseek"));

    // 从首页打开签到中心：返回直接回首页
    app.detail_id = None;
    let _ = app.update(Msg::OpenManageTab(ManageTab::Checkin));
    assert_eq!(app.manage_return, ManageReturn::Home);
    let _ = app.update(Msg::KeyEscape);
    assert!(!app.win.manage_open);

    // 从设置索引进入子页：返回退回索引
    let _ = app.update(Msg::OpenManage);
    let _ = app.update(Msg::SelectManageTab(ManageTab::Display));
    assert_eq!(app.manage_return, ManageReturn::Index);
    let _ = app.update(Msg::ManageBack);
    assert!(app.win.manage_open);
    assert_eq!(app.manage_tab, ManageTab::Index);
}

#[test]
fn toggle_plan_form_and_remote_overlay_keep_consistent_state() {
    let mut app = test_app("ux-w1-plan-remote");
    app.detail_id = Some("codex".into());
    app.detail.plan_open = true;
    app.detail.plan_saved = Some(app.detail.plan_draft.clone());
    app.detail.plan_draft.rate = "8".into();
    app.detail.plan_dirty = true;

    // 首次点击收起脏表单 -> 提示确认，不丢草稿
    let _ = app.update(Msg::Detail(DetailMsg::TogglePlanForm));
    assert!(app.detail.plan_open);
    assert!(app.detail.plan_discard_armed);
    // 任意编辑解除待放弃态
    let _ = app.update(Msg::Detail(DetailMsg::PlanRate("9".into())));
    assert!(!app.detail.plan_discard_armed);
    // 再次连续两次点击收起 -> 放弃草稿并关闭
    let _ = app.update(Msg::Detail(DetailMsg::TogglePlanForm));
    assert!(app.detail.plan_discard_armed);
    let _ = app.update(Msg::Detail(DetailMsg::TogglePlanForm));
    assert!(!app.detail.plan_open);
    assert_eq!(app.detail.plan_draft.rate, "");

    // 远程浮层激活态 + 保留底层设置页 + 清录制态
    app.win.manage_open = true;
    app.manage_tab = ManageTab::Gateway;
    app.run.hotkey_recording = true;
    app.show_update_card = true;
    let _ = app.update(Msg::OpenRemoteOverlay);
    assert!(app.show_remote);
    assert!(!app.run.hotkey_recording);
    assert!(!app.show_update_card);
    assert_eq!(app.footer_active(), FooterActive::Remote);
    assert!(app.win.manage_open, "打开远程不破坏底层设置页状态");

    // 切换形态收回草稿与录制
    app.gateway.publish_form_open = true;
    app.vault_form.form_open = true;
    let _ = app.update(Msg::SwitchForm(WindowForm::Pill));
    assert!(!app.gateway.publish_form_open);
    assert!(!app.vault_form.form_open);
}

#[test]
fn sync_forget_falls_back_to_cfg_relay_id_and_rejects_when_unconfigured() {
    let mut app = test_app("ux-w1-sync-forget");
    app.sync_brief.relay_id = None;
    app.cfg.sync_relay_id = None;
    let _ = app.update(Msg::SyncForget);
    assert!(
        app.sync.forget_confirm.is_none(),
        "双方都没有 relay_id 时不应进入移除确认态"
    );

    app.cfg.sync_relay_id = Some("relay-abc".into());
    let _ = app.update(Msg::SyncForget);
    assert_eq!(
        app.sync.forget_confirm.as_deref(),
        Some("relay-abc"),
        "sync_brief 缺 relay_id 时须回落到 cfg.sync_relay_id"
    );
    // 二次点击真正发起移除
    let _ = app.update(Msg::SyncForget);
    assert!(app.sync.forget_confirm.is_none());
    assert!(app.sync.busy, "确认后须进入忙碌态发起远端移除");
}

#[test]
fn quit_guards_against_reentrancy_and_resets_on_failure() {
    let mut app = test_app("ux-w1-quit");
    assert!(!app.quitting);
    let _ = app.update(Msg::Quit);
    assert!(app.quitting);
    // 重复触发保持防重入
    let _ = app.update(Msg::Quit);
    assert!(app.quitting);
    // 维护停服失败后须允许再次退出并弹错
    let _ = app.update(Msg::QuitReady(Err("gateway busy".into())));
    assert!(!app.quitting);
    assert!(app.toast.current.as_ref().is_some_and(|t| t.is_error));
}

#[test]
fn dirty_plan_guards_close_detail_channel_switch_tab_arm_and_late_save() {
    let mut app = test_app("ux-w1-plan-guards");
    app.snapshot = Arc::new(UiSnapshot {
        channels: Arc::from(
            vec![sample_channel("codex"), sample_channel("deepseek")].into_boxed_slice(),
        ),
        ..Default::default()
    });
    app.detail_id = Some("codex".into());
    app.detail.plan_open = true;
    let initial = app.detail.plan_draft.clone();
    app.detail.plan_saved = Some(initial.clone());
    let _ = app.update(Msg::Detail(DetailMsg::PlanRate("15".into())));
    assert!(app.detail.plan_dirty);

    // P1-4: 点击关闭详情 × 首次拦住并武装二次确认，不丢草稿
    let _ = app.update(Msg::CloseDetail);
    assert_eq!(app.detail_id.as_deref(), Some("codex"));
    assert!(app.detail.plan_discard_armed);
    assert_eq!(app.detail.plan_draft.rate, "15");

    // 切换 Codex 页签须清除 plan_discard_armed，避免跨页签误吞草稿
    let _ = app.update(Msg::Detail(DetailMsg::SetCodexTab(
        crate::detail_state::CodexTab::Advice,
    )));
    assert!(!app.detail.plan_discard_armed);

    // 切换其他渠道同样触发二次确认：首次拦住，二次才切换
    let _ = app.update(Msg::OpenDetail("deepseek".into()));
    assert_eq!(app.detail_id.as_deref(), Some("codex"));
    assert!(app.detail.plan_discard_armed);
    let _ = app.update(Msg::OpenDetail("deepseek".into()));
    assert_eq!(app.detail_id.as_deref(), Some("deepseek"));
    assert!(!app.detail.plan_dirty);

    // P2-1: 迟到的 PlanSaved(Ok) 不能把期间继续编辑的新草稿标为已保存
    app.detail_id = Some("codex".into());
    app.detail.plan_open = true;
    app.detail.plan_saved = Some(initial.clone());
    let _ = app.update(Msg::Detail(DetailMsg::PlanRate("10".into())));
    let rev_a = app.detail.plan_rev;
    let draft_a = app.detail.plan_draft.clone();
    // 保存飞行中用户又改成 "25"
    let _ = app.update(Msg::Detail(DetailMsg::PlanRate("25".into())));
    assert_ne!(app.detail.plan_rev, rev_a);
    let _ = app.update(Msg::Detail(DetailMsg::PlanSaved(rev_a, draft_a.clone(), Ok(()))));
    assert_eq!(app.detail.plan_saved.as_ref(), Some(&draft_a));
    assert_eq!(app.detail.plan_draft.rate, "25");
    assert!(app.detail.plan_dirty, "新草稿 B 尚未落盘，必须保持 dirty");

    // P2-3: 离开密钥箱后 pending_channel 被清理，迟到的 VaultLoaded 不应展开卡片
    app.detail_id = Some("deepseek".into());
    let _ = app.update(Msg::OpenVaultForChannel("deepseek".into()));
    assert_eq!(app.vault_models.pending_channel.as_deref(), Some("deepseek"));
    let _ = app.update(Msg::ManageBack);
    assert!(app.vault_models.pending_channel.is_none());
}
