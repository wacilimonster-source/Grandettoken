//! 签到活动状态：把平台响应归一到统一状态，并只在首次可领/状态变化时提醒。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use tokenscope_core::checkin::{self, ActivityState, Outcome};

use crate::checkin::cycle_day_of;
use crate::{AppRuntime, RuntimeEvent};

pub(crate) fn activity_state_from_outcome(
    id: &str,
    outcome: &Outcome,
    body: Option<&serde_json::Value>,
    now: i64,
) -> ActivityState {
    let period = cycle_day_of(id, now);
    let scope = if id == "trae" { "device" } else { "account" };
    let trae_device_used = id == "trae"
        && body
            .and_then(|v| v.get("code"))
            .and_then(|v| v.as_i64())
            == Some(9095);
    let status = if trae_device_used {
        "device_used"
    } else {
        match outcome {
            Outcome::Claimed(_) | Outcome::Already(_) => "claimed",
            Outcome::Inactive(_) => "inactive",
            Outcome::Manual(_) => "manual",
            Outcome::Retry(reason) if reason == "ready" || reason.starts_with("ready:") => {
                "claimable"
            }
            _ => "unknown",
        }
    };
    let region = match id {
        "trae" | "workbuddy" | "qoder-cn" => "CN",
        "qoder" => "Global",
        _ => "Unknown",
    };
    ActivityState {
        key: format!("{}:{}:{}", id, period, scope),
        title: if id == "trae" {
            "每日设备签到".into()
        } else {
            "每日签到活动".into()
        },
        status: status.into(),
        scope: scope.into(),
        region: region.into(),
        period,
        reward: outcome.credits(),
        observed_at: Some(now),
        detail: (status == "unknown").then(|| outcome.verdict().to_string()),
    }
}

impl AppRuntime {
    pub(crate) async fn record_channel_activity(&self, id: &str, activity: ActivityState) {
        let notice_key = format!("{}:{}", activity.key, activity.status);
        // 闭包在 blocking 线程里执行，直接改外层 bool 不会传回来；用共享原子。
        let should_notify = Arc::new(AtomicBool::new(false));
        let notify_flag = Arc::clone(&should_notify);
        let id_owned = id.to_string();
        let activity_owned = activity.clone();
        let _ = self
            .save_config_off_main(move |live| {
                let entry = live.checkin.entry(id_owned.clone()).or_default();
                entry.last_activity_check_at = activity_owned.observed_at;
                if matches!(activity_owned.status.as_str(), "claimable" | "manual")
                    && entry.last_activity_notice_key.as_deref()
                        != Some(notice_key.as_str())
                {
                    notify_flag.store(true, Ordering::SeqCst);
                    entry.last_activity_notice_key = Some(notice_key.clone());
                }
                entry.activity_state = Some(activity_owned.clone());
            })
            .await;
        self.emit(RuntimeEvent::CheckinUpdated);
        if should_notify.load(Ordering::SeqCst) {
            let name = checkin::find(id).map(|d| d.name).unwrap_or(id);
            self.emit(RuntimeEvent::CheckinActivity {
                id: id.to_string(),
                name: name.to_string(),
                can_claim: activity.status == "claimable",
                status: activity.status,
            });
        }
    }

    pub(crate) async fn record_qoder_activities(&self, id: &str, body: &serde_json::Value, now: i64) {
        let Some(mut activities) = checkin::qoder_activities(body) else {
            let period = cycle_day_of(id, now);
            self.record_channel_activity(
                id,
                ActivityState {
                    key: format!("{id}:{period}:account"),
                    title: "Qoder 活动状态".into(),
                    status: "unknown".into(),
                    scope: "account".into(),
                    region: if id == "qoder-cn" { "CN" } else { "Global" }.into(),
                    period,
                    reward: None,
                    observed_at: Some(now),
                    detail: Some("平台返回了无法识别的活动结构".into()),
                },
            )
            .await;
            return;
        };
        for activity in &mut activities {
            activity.observed_at = Some(now);
        }
        let notice: std::sync::Arc<std::sync::Mutex<Option<checkin::QoderActivity>>> =
            std::sync::Arc::new(std::sync::Mutex::new(None));
        let notice_in = std::sync::Arc::clone(&notice);
        let id_owned = id.to_string();
        let activities_owned = activities.clone();
        let _ = self
            .save_config_off_main(move |live| {
                let entry = live.checkin.entry(id_owned.clone()).or_default();
                entry.last_activity_check_at = Some(now);
                for activity in &activities_owned {
                    let claimable = checkin::qoder_action_claimable(
                        &activity.action_type,
                        &activity.claim_status,
                    );
                    let previous = entry
                        .activity_history
                        .iter()
                        .find(|known| known.id == activity.id)
                        .cloned();
                    let was_claimable = previous
                        .as_ref()
                        .map(|known| {
                            checkin::qoder_action_claimable(
                                &known.action_type,
                                &known.claim_status,
                            )
                        })
                        .unwrap_or(false);
                    if previous.is_none() || (claimable && !was_claimable) {
                        let known = notice_in.lock().unwrap_or_else(|p| p.into_inner()).clone();
                        let prefer = known
                            .as_ref()
                            .map(|known: &checkin::QoderActivity| {
                                claimable
                                    && !checkin::qoder_action_claimable(
                                        &known.action_type,
                                        &known.claim_status,
                                    )
                            })
                            .unwrap_or(true);
                        if prefer {
                            *notice_in.lock().unwrap_or_else(|p| p.into_inner()) =
                                Some(activity.clone());
                        }
                    }
                    if let Some(known) = entry
                        .activity_history
                        .iter_mut()
                        .find(|known| known.id == activity.id)
                    {
                        *known = activity.clone();
                    } else {
                        entry.activity_history.push(activity.clone());
                    }
                }
                entry
                    .activity_history
                    .sort_by_key(|a| a.observed_at.unwrap_or_default());
                if entry.activity_history.len() > 100 {
                    let excess = entry.activity_history.len() - 100;
                    entry.activity_history.drain(0..excess);
                }
                entry.latest_activity = activities_owned
                    .iter()
                    .find(|a| {
                        checkin::qoder_action_claimable(&a.action_type, &a.claim_status)
                    })
                    .or_else(|| activities_owned.first())
                    .cloned();
                // 同步写入 activity_state，使可领活动能进入当日重试并解锁领取按钮（R2-P2-08）。
                let period = cycle_day_of(&id_owned, now);
                let region = if id_owned == "qoder-cn" { "CN" } else { "Global" }.to_string();
                entry.activity_state = Some(match &entry.latest_activity {
                    Some(a) => {
                        let status = if checkin::qoder_action_claimable(&a.action_type, &a.claim_status) {
                            "claimable"
                        } else if a.claim_status.eq_ignore_ascii_case("CLAIMABLE") {
                            "manual"
                        } else if a.claim_status.eq_ignore_ascii_case("CLAIMED") {
                            "claimed"
                        } else {
                            "inactive"
                        };
                        ActivityState {
                            key: format!("{}:{}:{}", id_owned, period, a.id),
                            title: a.title.clone(),
                            status: status.into(),
                            scope: "account".into(),
                            region,
                            period,
                            reward: None,
                            observed_at: Some(now),
                            detail: None,
                        }
                    }
                    None => ActivityState {
                        key: format!("{id_owned}:{period}:account"),
                        title: "Qoder 活动状态".into(),
                        status: "inactive".into(),
                        scope: "account".into(),
                        region,
                        period,
                        reward: None,
                        observed_at: Some(now),
                        detail: Some("本期暂无可领活动".into()),
                    },
                });
            })
            .await;
        let notice = notice.lock().unwrap_or_else(|p| p.into_inner()).clone();
        if let Some(activity) = notice {
            let claimable = checkin::qoder_action_claimable(
                &activity.action_type,
                &activity.claim_status,
            );
            let name = checkin::find(id).map(|d| d.name).unwrap_or(id);
            self.emit(RuntimeEvent::CheckinActivity {
                id: id.to_string(),
                name: name.to_string(),
                can_claim: claimable,
                status: if claimable { "claimable" } else { "claimed" }.into(),
            });
        }
    }
}
