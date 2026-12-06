//! Wave 3 MVU / 状态流转回归测试（覆盖设置 A 组全部 24 项的逻辑、隔离、回滚与持久化）。

use std::sync::Arc;

use tokenscope_core::checkin::CheckinCfg;
use tokenscope_core::fetch::ChannelView;
use tokenscope_core::store::VaultItem;
use tokenscope_runtime::updater::UpdateState;
use tokenscope_runtime::vault::VaultSnapshot;
use tokenscope_runtime::{RuntimeEvent, UiSnapshot};

use super::*;
use crate::hotkey;
use crate::overlay_state::UpdatePhase;
use crate::ui::manage::ManageTab;

fn ch(id: &str, name: &str) -> ChannelView {
    ChannelView {
        id: id.into(),
        name: name.into(),
        has_key: true,
        valid: true,
        ..Default::default()
    }
}

#[test]
fn hotkey_parses_full_keycode_set_and_formats_pretty_label() {
    use global_hotkey::hotkey::{Code, Modifiers};
    for (raw, expected) in [
        ("Alt+Digit0", Code::Digit0),
        ("Ctrl+Digit9", Code::Digit9),
        ("Alt+ArrowUp", Code::ArrowUp),
        ("Alt+ArrowDown", Code::ArrowDown),
        ("Alt+ArrowLeft", Code::ArrowLeft),
        ("Alt+ArrowRight", Code::ArrowRight),
        ("Ctrl+Shift+Home", Code::Home),
        ("Ctrl+End", Code::End),
        ("Alt+PageUp", Code::PageUp),
        ("Alt+PageDown", Code::PageDown),
        ("Ctrl+Minus", Code::Minus),
        ("Ctrl+Equal", Code::Equal),
        ("Ctrl+Comma", Code::Comma),
        ("Ctrl+Period", Code::Period),
        ("Ctrl+Slash", Code::Slash),
    ] {
        let (mods, code) = hotkey::parse(raw).expect(raw);
        assert!(!mods.is_empty());
        assert_eq!(code, expected);
    }
    let (mods, code) = hotkey::parse("Alt+KeyG").expect("Alt+KeyG");
    assert!(mods.contains(Modifiers::ALT));
    assert_eq!(code, Code::KeyG);
    assert_eq!(hotkey::display_label("Alt+KeyG"), "Alt+G");
    assert_eq!(hotkey::display_label("Ctrl+Shift+Digit3"), "Ctrl+Shift+3");
    assert_eq!(hotkey::display_label("Alt+ArrowUp"), "Alt+Up");
}

#[test]
fn money_floor_validation_rounds_integer_and_cfg_rollback_restores_drafts() {
    let mut app = test_app("wave3-run");
    app.cfg.hotkey = "Alt+KeyG".into();
    app.cfg.money_floor = 10.0;
    app.run = crate::run_state::RunState::from_cfg(&app.cfg);
    assert_eq!(app.run.floor, "10");
    assert!(app.run.hotkey_pending);

    // 低于 1 拒绝落盘
    app.run.floor = "0.5".into();
    let _ = app.update(Msg::SaveRunField(5));
    assert!(app.toast.current.as_ref().is_some_and(|t| t.is_error));
    assert_eq!(app.cfg.money_floor, 10.0);

    // 合法小数四舍五入为整数并按整数展示
    app.run.floor = "15.6".into();
    let _ = app.update(Msg::SaveRunField(5));
    assert_eq!(app.cfg.money_floor, 16.0);
    assert_eq!(app.run.floor, "16");

    // 普通设置失败回滚数值草稿，但不能覆盖独立提交的热键。
    let mut prev = app.cfg.clone();
    prev.hotkey = "Ctrl+KeyK".into();
    prev.money_floor = 25.0;
    app.cfg.hotkey = "Alt+KeyZ".into();
    app.run.hotkey = Some("Alt+KeyZ".into());
    app.run.floor = "99".into();
    let gen = app.cfg_gen;
    let _ = app.update(Msg::CfgSaved {
        result: Err("disk full".into()),
        prev: Arc::new(prev),
        gen,
    });
    assert_eq!(app.cfg.hotkey, "Alt+KeyZ");
    assert_eq!(app.run.hotkey.as_deref(), Some("Alt+KeyZ"));
    assert_eq!(app.run.floor, "25");
}

#[test]
fn channel_key_drafts_are_isolated_per_card() {
    let mut app = test_app("wave3-drafts");
    let _ = app.update(Msg::ToggleChannelCard("deepseek".into()));
    let _ = app.update(Msg::ToggleChannelCard("4sapi".into()));
    let _ = app.update(Msg::ChannelKeyDraft("deepseek".into(), "sk-ds-111".into()));
    let _ = app.update(Msg::ChannelKeyDraft("4sapi".into(), "sk-4s-222".into()));

    assert_eq!(
        app.channel_form.key_drafts.get("deepseek").map(String::as_str),
        Some("sk-ds-111")
    );
    assert_eq!(
        app.channel_form.key_drafts.get("4sapi").map(String::as_str),
        Some("sk-4s-222")
    );

    // 保存其中一张成功只清该卡草稿，不影响另一张
    let _ = app.update(Msg::ChannelKeySaved("deepseek".into(), Ok(())));
    assert!(!app.channel_form.key_drafts.contains_key("deepseek"));
    assert_eq!(
        app.channel_form.key_drafts.get("4sapi").map(String::as_str),
        Some("sk-4s-222")
    );
}

fn tested_custom_form(name: &str) -> DesktopApp {
    let mut app = test_app(name);
    let form = &mut app.channel_form;
    form.custom_name = "演示余额渠道".into();
    form.custom_url = "https://fixture.invalid/balance".into();
    form.custom_method = "GET".into();
    form.custom_path = "data.remaining".into();
    form.custom_unit = "CNY".into();
    form.custom_key = "fixture".into();
    form.custom_tested_rev = Some(form.custom_rev);
    app
}

#[test]
fn custom_save_dispatches_once_and_retries_after_failure() {
    use iced_runtime::task::into_stream;

    let mut app = tested_custom_form("custom-save-busy");
    // 只检查任务是否发出，不执行任务，不写入系统凭据库。
    assert!(into_stream(app.update(Msg::SubmitCustomChannel)).is_some());
    assert!(
        into_stream(app.update(Msg::SubmitCustomChannel)).is_none(),
        "保存回执前不可重复提交"
    );
    let _ = app.update(Msg::CustomSubmitDone(Err("合成写入失败".into())));
    assert!(app.toast.current.as_ref().is_some_and(|t| t.is_error));
    assert_eq!(app.channel_form.custom_name, "演示余额渠道");
    assert!(into_stream(app.update(Msg::SubmitCustomChannel)).is_some());
    let _ = app.update(Msg::CustomSubmitDone(Ok("已新增渠道".into())));
    assert!(app.channel_form.custom_name.is_empty());
}

#[test]
fn custom_save_ack_preserves_edits_made_while_saving() {
    use iced_runtime::task::into_stream;

    let mut app = tested_custom_form("custom-save-draft");
    assert!(into_stream(app.update(Msg::SubmitCustomChannel)).is_some());
    let _ = app.update(Msg::CustomName("下一条渠道".into()));
    let _ = app.update(Msg::CustomSubmitDone(Ok("已新增渠道".into())));
    assert_eq!(app.channel_form.custom_name, "下一条渠道");
    assert!(app.channel_form.custom_tested_rev.is_none(), "新草稿仍然要重新测试");
}

#[test]
fn late_custom_probe_cannot_overwrite_a_newer_test() {
    use iced_runtime::task::into_stream;

    let mut app = tested_custom_form("late-custom-probe");
    let old = app.channel_form.custom_rev;
    assert!(into_stream(app.update(Msg::TestCustomChannel)).is_some());
    assert!(into_stream(app.update(Msg::TestCustomChannel)).is_none());
    let _ = app.update(Msg::CustomPath("data.new".into()));
    let current = app.channel_form.custom_rev;
    assert!(into_stream(app.update(Msg::TestCustomChannel)).is_some());
    let _ = app.update(Msg::CustomTestDone(old, Err("上一条连接超时".into())));
    assert_eq!(app.channel_form.feedback, "正在测试连接…");
    assert_eq!(app.channel_form.custom_testing_rev, Some(current));
    assert!(into_stream(app.update(Msg::SubmitCustomChannel)).is_none());

    let report = tokenscope_core::fetch::ProbeReport {
        id: String::new(),
        name: "演示余额渠道".into(),
        ok: true,
        auth_label: "字段 data.new".into(),
        url_used: None,
        elapsed_ms: 10,
        remaining: Some(42.5),
        used: None,
        total: None,
        unit: "CNY".into(),
        error: None,
        snapshot_last_at: None,
        snapshot_count_7d: 0,
        accounts: 1,
    };
    let _ = app.update(Msg::CustomTestDone(current, Ok(report)));
    assert!(app.channel_form.custom_testing_rev.is_none());
    assert_eq!(app.channel_form.custom_tested_rev, Some(current));
    assert!(into_stream(app.update(Msg::SubmitCustomChannel)).is_some());
}

#[test]
fn custom_delete_distinguishes_failed_save_from_partial_cleanup() {
    let mut app = test_app("custom-delete-cleanup");
    app.cfg.custom_channels.push(tokenscope_core::custom::CustomChannel {
        id: "custom-1".into(),
        ..Default::default()
    });
    let _ = app.update(Msg::CustomDeleted(Err("合成写入失败".into())));
    assert_eq!(app.cfg.custom_channels.len(), 1);
    assert!(app.toast.current.as_ref().unwrap().message.contains("删除失败"));

    let _ = app.update(Msg::CustomDeleted(Ok(("custom-1".into(), Some("合成清理失败".into())))));
    assert!(app.cfg.custom_channels.is_empty());
    let shown = app.toast.current.as_ref().unwrap();
    assert!(shown.is_error);
    assert!(shown.message.contains("历史快照已保留"));
    assert!(shown.message.contains("清理未完成"));
}

#[test]
fn checkin_runtime_sync_and_month_credits_update_on_events() {
    let mut app = test_app("wave3-ck-sync");
    // 直接更新 runtime 中的 checkin 状态，模拟后台自动签到完成
    {
        let mut cfg = tokenscope_runtime::lock_rw(&app.runtime.config);
        cfg.checkin.insert(
            "trae".into(),
            CheckinCfg {
                enabled: true,
                auto: true,
                last_day: Some("2026-12-04".into()),
                last_code: Some("claimed".into()),
                ..Default::default()
            },
        );
    }
    assert!(app
        .cfg
        .checkin
        .get("trae")
        .and_then(|c| c.last_code.as_deref())
        .is_none());
    let _ = app.update(Msg::Runtime(RuntimeEvent::CheckinUpdated));
    assert_eq!(
        app.cfg.checkin.get("trae").and_then(|c| c.last_code.as_deref()),
        Some("claimed")
    );

    // Snapshot 也应同步运行时签到状态
    app.cfg.checkin.clear();
    let _ = app.update(Msg::Snapshot(Arc::new(UiSnapshot::default())));
    assert_eq!(
        app.cfg.checkin.get("trae").and_then(|c| c.last_code.as_deref()),
        Some("claimed")
    );

    // CheckinCenterLoaded 回写本月积分与 first_ts
    let data = crate::handlers::checkin_center::CheckinCenterData {
        month_credits: 2200.0,
        ..Default::default()
    };
    let _ = app.update(Msg::CheckinCenterLoaded(Ok(data)));
    assert!((app.checkin_month_credits - 2200.0).abs() < 1e-6);
}

#[test]
fn move_channel_and_ag_hide_and_pill_expansion_and_name_cap() {
    let mut app = test_app("wave3-order-pill");
    app.snapshot = Arc::new(UiSnapshot {
        channels: Arc::from(vec![
            ch("trae", "Trae"),
            ch("antigravity:a1", "AG 1"),
            ch("antigravity:a2", "AG 2"),
            ch("codex", "Codex"),
        ]),
        ..Default::default()
    });
    app.cfg.channel_order = vec![
        "trae".into(),
        "antigravity:a1".into(),
        "antigravity:a2".into(),
        "codex".into(),
    ];
    // Codex 上移跨过合并的 Antigravity 分组
    let _ = app.update(Msg::MoveChannel("codex".into(), -1));
    assert_eq!(
        app.cfg.channel_order,
        vec!["trae", "codex", "antigravity:a1", "antigravity:a2"]
    );
    assert_eq!(app.cfg.sort, "custom");

    // 隐藏 / 恢复 Antigravity 分组
    let _ = app.update(Msg::ToggleChannelHidden("antigravity".into()));
    assert!(app.cfg.hidden_channels.iter().any(|x| x == "antigravity"));
    let _ = app.update(Msg::ToggleChannelHidden("antigravity".into()));
    assert!(!app.cfg.hidden_channels.iter().any(|x| x == "antigravity"));

    // 胶囊渠道展开历史 "antigravity" 并重置 pill_index
    app.cfg.pill_channels = vec!["antigravity".into()];
    app.pill_index = 3;
    let _ = app.update(Msg::TogglePillChannel("antigravity:a1".into()));
    assert_eq!(app.pill_index, 0);
    assert_eq!(app.cfg.pill_channels, vec!["antigravity:a2"]);

    // Antigravity 备注截断 24 字
    let long = "一二三四五六七八九十甲乙丙丁戊己庚辛壬癸子丑寅卯辰巳";
    let _ = app.update(Msg::AgNameDraft("antigravity:a1".into(), long.into()));
    assert_eq!(
        app.ag_names.get("antigravity:a1").map(|s| s.chars().count()),
        Some(24)
    );
}

#[test]
fn claim_date_and_clear_manual_and_grants_toggle() {
    let mut app = test_app("wave3-claim-grants");
    // 无效日期拒写
    let _ = app.update(Msg::ClaimDateDraft("4sapi".into(), "2026-99-99".into()));
    let _ = app.update(Msg::ClaimSetDate("4sapi".into()));
    assert!(app.toast.current.as_ref().is_some_and(|t| t.is_error));

    // 合法日期写入 manual_last_at / manual_set_at
    let _ = app.update(Msg::ClaimDateDraft("4sapi".into(), "2026-12-01".into()));
    let _ = app.update(Msg::ClaimSetDate("4sapi".into()));
    let cl = app.cfg.claim_channels.get("4sapi").expect("claim entry");
    assert!(cl.manual_last_at.is_some());
    assert!(cl.manual_set_at.is_some());

    // 清除手动值清空两字段
    let _ = app.update(Msg::ClaimClearManual("4sapi".into()));
    let cl2 = app.cfg.claim_channels.get("4sapi").expect("claim entry");
    assert!(cl2.manual_last_at.is_none());
    assert!(cl2.manual_set_at.is_none());

    // 积分 30 天记录懒加载与收起
    let _ = app.update(Msg::ToggleChannelGrants("workbuddy-ai".into()));
    assert!(app.channel_form.grant_open.contains("workbuddy-ai"));
    assert!(app.channel_form.grant_loading.contains("workbuddy-ai"));
    let _ = app.update(Msg::ChannelGrantsLoaded("workbuddy-ai".into(), Ok(Vec::new())));
    assert!(!app.channel_form.grant_loading.contains("workbuddy-ai"));
    let _ = app.update(Msg::ToggleChannelGrants("workbuddy-ai".into()));
    assert!(!app.channel_form.grant_open.contains("workbuddy-ai"));
}

#[test]
fn vault_unavailable_defaults_saving_guard_search_clear_ask_delete_and_conceal() {
    let mut app = test_app("wave3-vault");
    let item = VaultItem {
        id: "v1".into(),
        platform: "4SAPI".into(),
        label: "主账号".into(),
        hint: "sk-****1234".into(),
        note: String::new(),
        api_endpoint: String::new(),
        website: String::new(),
        created_at: 100,
        updated_at: 200,
        ..Default::default()
    };
    let mut snap = VaultSnapshot::default();
    snap.items = vec![item.clone()];
    snap.default_channels.insert("v1".into(), "4sapi".into());
    snap.unavailable_defaults = vec!["v1".into()];
    snap.referrers.insert("v1".into(), vec!["4sapi".into()]);
    let _ = app.update(Msg::VaultLoaded(Ok(snap)));
    assert!(app.vault_form.unavailable_defaults.contains("v1"));

    // VaultAskDelete 首步不信任缓存 referrers，清空 referrers 以便走 VaultDelete(force: false)
    let _ = app.update(Msg::VaultAskDelete("v1".into()));
    assert_eq!(
        app.vault_delete_pending,
        Some(("v1".into(), Vec::new(), Vec::new()))
    );

    // 保存防重入 + 新条目被搜索词遮挡时自动清搜索
    use iced_runtime::task::into_stream;
    let _ = app.update(Msg::VaultQuery("DeepSeek".into()));
    let _ = app.update(Msg::VaultEdit(Some("v1".into())));
    assert!(into_stream(app.update(Msg::VaultSave)).is_some());
    assert!(into_stream(app.update(Msg::VaultSave)).is_none());
    let _ = app.update(Msg::VaultSaved(Ok(item)));
    assert!(app.vault_form.saving_rev.is_none());
    assert!(!app.vault_form.form_open);
    assert!(app.vault_query.is_empty());

    // 切行收回密钥箱明文；切页/关设置统一收回渠道与密钥箱明文和临时确认态
    app.vault_revealed = Some(("v1".into(), "secret".into()));
    let _ = app.update(Msg::VaultToggleRow("v1".into()));
    assert!(app.vault_revealed.is_none());

    app.win.manage_open = true;
    app.manage_tab = ManageTab::Channels;
    app.channel_form.revealed = Some(("4sapi".into(), "sk-raw".into()));
    app.channel_form.delete_confirm = Some("4sapi".into());
    app.vault_form.form_open = true;
    let _ = app.update(Msg::SelectManageTab(ManageTab::About));
    assert!(app.channel_form.revealed.is_none());
    assert!(app.channel_form.delete_confirm.is_none());
    assert!(!app.vault_form.form_open);
}

#[test]
fn vault_save_receipt_does_not_discard_a_new_draft() {
    use iced_runtime::task::into_stream;

    for (reopen, edit) in [(false, true), (true, true), (true, false)] {
        let mut app = test_app("vault-edit-during-save");
        app.win.manage_open = true;
        app.manage_tab = ManageTab::Vault;
        let _ = app.update(Msg::VaultToggleForm);
        let _ = app.update(Msg::VaultPlatform("fixture".into()));
        let _ = app.update(Msg::VaultLabel("先保存这笔".into()));
        let _ = app.update(Msg::VaultKey("fixture-only".into()));
        assert!(into_stream(app.update(Msg::VaultSave)).is_some());
        if reopen {
            let _ = app.update(Msg::VaultEdit(None));
            let _ = app.update(Msg::VaultToggleForm);
        }
        if edit {
            let _ = app.update(Msg::VaultLabel("下一笔草稿".into()));
            let _ = app.update(Msg::VaultKey("new-fixture".into()));
        }
        let _ = app.update(Msg::VaultQuery("保留筛选".into()));
        assert!(into_stream(app.update(Msg::VaultSave)).is_none());
        let refresh = app.update(Msg::VaultSaved(Ok(VaultItem {
            id: "fixture-entry".into(),
            platform: "fixture".into(),
            label: "先保存这笔".into(),
            hint: String::new(),
            note: String::new(),
            api_endpoint: String::new(),
            website: String::new(),
            created_at: 1,
            updated_at: 1,
            ..Default::default()
        })));
        assert!(into_stream(refresh).is_some());
        assert!(app.vault_form.form_open, "旧回执不能关闭用户正在编辑的表单");
        assert_eq!(app.vault_form.label, if edit { "下一笔草稿" } else { "" });
        assert_eq!(app.vault_form.key, if edit { "new-fixture" } else { "" });
        assert_eq!(app.vault_query, "保留筛选");
        assert!(app.vault_form.saving_rev.is_none());
    }
}

#[test]
fn vault_save_failure_keeps_the_draft_and_allows_retry() {
    use iced_runtime::task::into_stream;

    let mut app = test_app("vault-save-failure");
    let _ = app.update(Msg::VaultToggleForm);
    let _ = app.update(Msg::VaultPlatform("fixture".into()));
    let _ = app.update(Msg::VaultKey("fixture-only".into()));
    assert!(into_stream(app.update(Msg::VaultSave)).is_some());
    let _ = app.update(Msg::VaultSaved(Err("fixture write failure".into())));
    assert!(app.toast.current.as_ref().is_some_and(|t| t.is_error));
    assert!(app.vault_form.form_open);
    assert_eq!(app.vault_form.platform, "fixture");
    assert_eq!(app.vault_form.key, "fixture-only");
    assert!(into_stream(app.update(Msg::VaultSave)).is_some());
}

#[test]
fn about_update_dismiss_and_share_busy_state_transitions() {
    let mut app = test_app("wave3-about");
    let mut upd = UpdateState::idle("0.4.0");
    upd.available = true;
    upd.version = "0.4.1".into();
    app.update = Some(upd.clone());
    app.update_phase = UpdatePhase::Ready;
    let _ = app.update(Msg::DismissAboutUpdate);
    assert!(app.run.about_update_dismissed);

    // 收到新的检查结果时复位 dismissed
    upd.checked_now = true;
    let _ = app.update(Msg::UpdateChecked(upd));
    assert!(!app.run.about_update_dismissed);

    // 分享链接请求中标记 share_busy，完成后清除
    let _ = app.update(Msg::CopyShareLink("windows".into()));
    assert_eq!(app.run.share_busy.as_deref(), Some("windows"));
    let _ = app.update(Msg::ShareLinkDone(Ok("已复制".into())));
    assert!(app.run.share_busy.is_none());
}
