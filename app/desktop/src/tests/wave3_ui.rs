//! Wave 3 UI 逻辑与视图回归测试（设置索引、渠道管理、每日签到、密钥箱、关于与诊断）。

use std::collections::HashMap;

use tokenscope_core::checkin::{ActivityState, ArrivalInfo, CheckinCfg, Outcome, CHECKINS};
use tokenscope_core::config::Config;
use tokenscope_core::fetch::{ChannelView, ProbeReport};
use tokenscope_core::google_cloud::CreditView;
use tokenscope_core::store::{CheckinDayAgg, VaultItem};
use tokenscope_runtime::sync_svc::SyncBrief;
use tokenscope_runtime::updater::UpdateState;

use crate::overlay_state::UpdatePhase;
use crate::run_state::RunState;
use crate::theme::DARK;
use crate::ui::manage::channels::{self, ChannelFormState, ChannelsCtx};
use crate::ui::manage::channels_order::{management_order_ids, probe_result_text, subtitle_of};
use crate::ui::manage::checkin::{self, CheckinCtx};
use crate::ui::manage::checkin_sections::calendar_stats;
use crate::ui::manage::checkin_text::{ck_row_status, is_done_today, outcome_toast, CkBtn};
use crate::ui::manage::helpers::{index_subtitle, sync_summary};
use crate::ui::manage::vault::{self, VaultCtx, VaultFormState};
use crate::ui::manage::vault_form::{meta_text, sort_items};
use crate::ui::manage::{about, ManageTab};
use crate::APP_VERSION;

fn ch(id: &str, name: &str, has_key: bool, hidden: bool, valid: bool, auth: &str) -> ChannelView {
    ChannelView {
        id: id.into(),
        name: name.into(),
        has_key,
        hidden,
        valid,
        auth_source: auth.into(),
        auth_label: "测试来源".into(),
        ..Default::default()
    }
}

#[test]
fn index_channels_subtitle_counts_only_configured_visible_channels() {
    let cfg = Config::default();
    let sync = SyncBrief::default();
    let list = vec![
        ch("trae", "Trae", true, false, true, "app"),
        ch("codex", "Codex", true, true, true, "app"),
        ch("deepseek", "DeepSeek", false, false, false, "keyring"),
    ];
    assert_eq!(
        index_subtitle(ManageTab::Channels, &cfg, &list, None, &sync),
        "1 个渠道"
    );
    let none_configured = vec![ch("deepseek", "DeepSeek", false, false, false, "keyring")];
    assert_eq!(
        index_subtitle(ManageTab::Channels, &cfg, &none_configured, None, &sync),
        "尚未配置渠道"
    );
}

#[test]
fn sync_summary_covers_all_eleven_branches_in_priority_order() {
    let now = 1_700_000_000i64;
    // 1. 读取失败
    let mut b = SyncBrief {
        interval_sec: 120,
        load_error: Some("bad json".into()),
        ..Default::default()
    };
    assert_eq!(sync_summary(Some(&b), now), "同步设置读取失败 · 点击重试");

    // 2. 未加载
    assert_eq!(sync_summary(None, now), "打开查看 · 手机只读");
    assert_eq!(sync_summary(Some(&SyncBrief::default()), now), "打开查看 · 手机只读");

    // 3. 需重授
    b.load_error = None;
    b.needs_reauth = true;
    assert_eq!(sync_summary(Some(&b), now), "GitHub 授权已失效 · 请重新授权");

    // 4. 限流倒计时
    b.needs_reauth = false;
    b.next_allowed_at = Some(now + 125);
    assert_eq!(sync_summary(Some(&b), now), "限流中 · 3 分钟后重试");

    // 5a / 5b. 未建组（已连 / 未连 GitHub）
    b.next_allowed_at = None;
    b.has_github = true;
    assert_eq!(sync_summary(Some(&b), now), "未建组 · 已连接 GitHub");
    b.has_github = false;
    assert_eq!(sync_summary(Some(&b), now), "未启用 · 手机只读");

    // 6. 同步码读取失败
    b.configured = true;
    b.relay_id = Some("00112233".into());
    assert_eq!(sync_summary(Some(&b), now), "同步码读取失败 · 请找回旧组");

    // 7. 本机发布来源缺失
    b.has_key = true;
    assert_eq!(sync_summary(Some(&b), now), "本机发布来源缺失 · 已暂停");

    // 8. 已暂停 · GitHub 未连接
    b.has_source = true;
    assert_eq!(sync_summary(Some(&b), now), "已暂停 · GitHub 未连接");

    // 9. 已暂停 · 手机只读
    b.has_github = true;
    assert_eq!(sync_summary(Some(&b), now), "已暂停 · 手机只读");

    // 10. 发布失败截 42 字
    b.enabled = true;
    let long_err = "错误".repeat(30);
    b.last_error = Some(long_err);
    let err_sum = sync_summary(Some(&b), now);
    assert!(err_sum.starts_with("发布失败 · "));
    assert_eq!(err_sum.trim_start_matches("发布失败 · ").chars().count(), 42);

    // 11. 已开启（等待首次 / 上次上传）
    b.last_error = None;
    assert_eq!(sync_summary(Some(&b), now), "已开启 · 等待首次发布");
    b.last_upload_at = Some(now - 120);
    assert!(sync_summary(Some(&b), now).starts_with("已开启 · 上次 "));
}

#[test]
fn checkin_done_today_row_status_calendar_and_chinese_toast_align() {
    let today = "2026-12-04";
    let now = 1_764_835_200i64; // 2025-12-04 附近用于日历相对计算

    // inactive / manual 算今日完成，confirming 不算，claimable 活动覆盖完成态
    let mut inactive = CheckinCfg {
        enabled: true,
        last_day: Some(today.into()),
        last_code: Some("inactive".into()),
        last_auth_version: Some(APP_VERSION.into()),
        ..Default::default()
    };
    assert!(is_done_today(&inactive, today));
    assert!(ck_row_status(&inactive, today, now, false).btn.is_none());

    inactive.activity_state = Some(ActivityState {
        status: "claimable".into(),
        period: today.into(),
        title: "周活动".into(),
        ..Default::default()
    });
    assert!(!is_done_today(&inactive, today));
    assert!(matches!(
        ck_row_status(&inactive, today, now, false).btn,
        Some(CkBtn::Run { label, .. }) if label == "领取"
    ));

    // confirming 不算完成且按钮为「重新确认」
    let confirming = CheckinCfg {
        enabled: true,
        last_day: Some(today.into()),
        last_code: Some("confirming".into()),
        ..Default::default()
    };
    assert!(!is_done_today(&confirming, today));
    assert!(matches!(
        ck_row_status(&confirming, today, now, false).btn,
        Some(CkBtn::Run { label, .. }) if label == "重新确认"
    ));

    // recheck 按钮为「立即重试」；no_cred / manual 无按钮
    let stale_auth = CheckinCfg {
        enabled: true,
        auto: false,
        last_day: Some(today.into()),
        last_code: Some("auth".into()),
        last_auth_version: Some("0.0.1".into()),
        ..Default::default()
    };
    assert!(matches!(
        ck_row_status(&stale_auth, today, now, false).btn,
        Some(CkBtn::Run { label, .. }) if label == "立即重试"
    ));

    let no_cred = CheckinCfg {
        enabled: true,
        last_day: Some(today.into()),
        last_code: Some("no_cred:missing".into()),
        ..Default::default()
    };
    assert!(ck_row_status(&no_cred, today, now, false).btn.is_none());

    // claimed + arrival == confirmed 展示到账增量吻合文案
    let claimed = CheckinCfg {
        enabled: true,
        last_day: Some(today.into()),
        last_code: Some("claimed".into()),
        last_credits: Some(400.0),
        arrival: Some(ArrivalInfo {
            status: "confirmed".into(),
            delta: Some(400.0),
            day: today.into(),
            baseline: 1000.0,
            baseline_at: now - 60,
            observed_at: Some(now),
        }),
        ..Default::default()
    };
    let st = ck_row_status(&claimed, today, now, false);
    assert!(st.text.contains("已领到 +400 分"));
    assert!(st.text.contains("余额已确认到账(增量 +400,与平台数额吻合)"));
    assert!(st.btn.is_none());

    // 30 天日历：enabled_since 之前是 no_data 不计漏签；done30 排除今天
    let def = &CHECKINS[0];
    let day_now = tokenscope_core::checkin::cycle_day(now, def.day_roll_hour);
    let day_prev1 = tokenscope_core::checkin::cycle_day(now - 86_400, def.day_roll_hour);
    let day_prev2 = tokenscope_core::checkin::cycle_day(now - 2 * 86_400, def.day_roll_hour);
    let cfg_cal = CheckinCfg {
        enabled: true,
        enabled_since: Some(now - 3 * 86_400),
        ..Default::default()
    };
    let aggs = vec![
        CheckinDayAgg { day: day_now, ts: now, outcome: "claimed".into(), credits: Some(100.0), count: 1 },
        CheckinDayAgg { day: day_prev1, ts: now - 86_400, outcome: "manual".into(), credits: None, count: 1 },
        CheckinDayAgg { day: day_prev2, ts: now - 2 * 86_400, outcome: "inactive".into(), credits: None, count: 1 },
    ];
    let (_, done30, miss30) = calendar_stats(&cfg_cal, def, &aggs, None, now);
    assert_eq!(done30, 2); // 今天不计入 done30，manual 与 inactive 计入
    assert_eq!(miss30, 1); // 仅 now - 3*86400 算 missed，之前全为 no_data

    // 中文 Toast 不出现英文 short code
    let (toast_ok, err1) = outcome_toast("Trae", &Outcome::Claimed(Some(100.0)));
    assert!(!err1 && toast_ok.contains("已领到 +100 分") && !toast_ok.contains("claimed"));
    let (toast_auth, err2) = outcome_toast("Trae", &Outcome::AuthNeeded);
    assert!(err2 && toast_auth.contains("凭据失效") && !toast_auth.contains("auth"));
}

#[test]
fn channel_order_subtitle_probe_and_vault_sorting_render_cleanly() {
    let mut cfg = Config::default();
    cfg.channel_order = vec![
        "codex".into(),
        "antigravity:a1".into(),
        "qoder".into(),
        "antigravity:a2".into(),
    ];
    let channels_list = vec![
        ch("qoder", "Qoder", true, false, false, "app"),
        ch("workbuddy", "WorkBuddy", true, false, false, "web"),
        ch("antigravity:a1", "AG1", true, false, true, "app"),
        ch("antigravity:a2", "AG2", true, false, true, "app"),
        ch("codex", "Codex", true, false, true, "app"),
        ChannelView {
            id: "google-cloud".into(),
            name: "Google Cloud".into(),
            google_cloud: Some(CreditView { account: None, credits: Vec::new() }),
            ..Default::default()
        },
    ];
    // 按 cfg.channel_order 排序，Antigravity 归位于首个 antigravity:* 位置
    let order = management_order_ids(&cfg, &channels_list);
    assert_eq!(order[0], "codex");
    assert_eq!(order[1], "antigravity");
    assert_eq!(order[2], "qoder");

    // 副标题「取数失败」分支
    assert_eq!(
        subtitle_of(&channels_list[0], false, None, None),
        "已读取本机登录 · 取数失败"
    );
    assert_eq!(
        subtitle_of(&channels_list[1], false, None, None),
        "已登录 · 取数失败(令牌可能已过期)"
    );

    // 探测结果完整文案
    let ok_rep = ProbeReport {
        id: "4sapi".into(),
        name: "4SAPI".into(),
        ok: true,
        auth_label: "密钥箱".into(),
        url_used: Some("https://api.example.com/v1/usage".into()),
        elapsed_ms: 88,
        remaining: Some(12.5),
        used: None,
        total: None,
        unit: "CNY".into(),
        error: None,
        snapshot_last_at: None,
        snapshot_count_7d: 0,
        accounts: 2,
    };
    let (ok_txt, ok_flag) = probe_result_text(&Ok(ok_rep));
    assert!(ok_flag);
    assert!(ok_txt.contains("api.example.com"));
    assert!(ok_txt.contains("¥12.50"));
    assert!(ok_txt.contains("2 把密钥"));
    let (bad_txt, bad_flag) = probe_result_text(&Err("超时".into()));
    assert!(!bad_flag && bad_txt.contains("界面上的数字仍是本地快照"));

    // 密钥箱元数据文案与分组排序次级键
    let items = vec![
        VaultItem {
            id: "b".into(),
            platform: "ZPlat".into(),
            label: "组A".into(),
            hint: "sk-****b".into(),
            note: String::new(),
            api_endpoint: String::new(),
            website: String::new(),
            updated_at: 10,
            created_at: 10,
            ..Default::default()
        },
        VaultItem {
            id: "a".into(),
            platform: "APlat".into(),
            label: "组A".into(),
            hint: "sk-****a".into(),
            note: String::new(),
            api_endpoint: String::new(),
            website: String::new(),
            updated_at: 5,
            created_at: 20,
            ..Default::default()
        },
    ];
    let vm_state = crate::vault_models_state::VaultModelsState::default();
    let sorted = sort_items(&items, "", 3, &vm_state);
    assert_eq!(sorted[0].id, "a");
    assert_eq!(meta_text(&items, 1, "a", false), "匹配 1 把 / 共 2 把");
    assert_eq!(meta_text(&items, 0, "", true), "读取失败");

    // 视图渲染冒烟（channels / checkin / vault / about）
    let mut ch_form = ChannelFormState::default();
    ch_form.open_cards.insert("qoder".into());
    ch_form.open_cards.insert("workbuddy".into());
    ch_form.open_cards.insert("google-cloud".into());
    ch_form.open_cards.insert("__antigravity__".into());
    let _ = channels::view(
        DARK,
        1.0,
        ChannelsCtx {
            cfg: &cfg,
            home: None,
            channels: &channels_list,
            form: &ch_form,
            vault_items: &items,
            vault_default_channels: &HashMap::new(),
            ag_names: &HashMap::new(),
            ag_path: "",
            gc_busy: false,
            checkin_busy: None,
        },
    );
    let _ = checkin::view(
        DARK,
        1.0,
        CheckinCtx {
            cfg: &cfg,
            days_by_channel: &[],
            history: &[],
            first_ts: &HashMap::new(),
            month_credits: 2200.0,
            load_error: None,
            filter: "all",
            act_filter: 0,
            busy: None,
            note: "",
            act_open: true,
            hist_open: true,
            cfg_open: true,
            hist_limit: 20,
        },
    );
    let mut vform = VaultFormState::default();
    vform.open_ids.insert("a".into());
    vform.default_channels.insert("a".into(), "4sapi".into());
    vform.unavailable_defaults.insert("a".into());
    let _ = vault::view(
        DARK,
        1.0,
        VaultCtx {
            query: "",
            sort: 3,
            items: &items,
            channels: &channels_list,
            revealed: None,
            form: &vform,
            delete_pending: None,
            vault_models: &vm_state,
            gateway: None,
        },
    );
    let mut rstate = RunState::from_cfg(&cfg);
    rstate.log_enabled = false;
    rstate.share_busy = Some("windows".into());
    let mut upd = UpdateState::idle("0.4.0");
    upd.available = true;
    upd.version = "0.4.1".into();
    let _ = about::view(
        DARK,
        1.0,
        about::AboutCtx {
            cfg: &cfg,
            state: &rstate,
            update: Some(&upd),
            update_phase: UpdatePhase::Downloading,
            update_msg: "下载中",
            update_progress: Some((5_242_880, Some(10_485_760))),
            log_tail: "",
        },
    );
}
