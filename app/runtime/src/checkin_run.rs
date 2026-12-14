//! 签到执行链：凭据候选、领取回查、到账核对、节拍器与活动状态。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tokenscope_core::checkin::{self, ArrivalInfo, CheckinAuth, Cred, Outcome};
use tokenscope_core::fetch::now_ts;

use crate::checkin::{activity_ready_today, cycle_day_of};
use crate::checkin_activity::activity_state_from_outcome;
use crate::{lock_rw, AppRuntime, RuntimeEvent};

/// 只读活动监测的最小间隔（与 src-tauri 同口径：每小时一次）。
const ACTIVITY_INTERVAL_SEC: i64 = 60 * 60;

#[derive(Debug)]
pub enum CheckinError {
    Gate(String),
    Paused,
    Credential(String),
}

impl CheckinError {
    pub fn message(&self) -> String {
        match self {
            Self::Gate(m) | Self::Credential(m) => m.clone(),
            Self::Paused => "网页会话不可用，登录后再签到".into(),
        }
    }
}

fn credentials(rt: &Arc<AppRuntime>, def: &checkin::CheckinDef) -> Result<Vec<Cred>, CheckinError> {
    match def.auth {
        CheckinAuth::TraeApp => {
            let mut out = Vec::new();
            let mut missing_device = false;
            for c in tokenscope_core::appauth::candidates(tokenscope_core::appauth::App::Trae) {
                if let Some(device_id) = c.device_id {
                    out.push(Cred::Trae { token: c.token, device_id });
                } else {
                    missing_device = true;
                }
            }
            if !out.is_empty() {
                return Ok(out);
            }
            Err(CheckinError::Credential(if missing_device {
                "Trae 的 storage.json 里没读到设备号（签到需要它）".into()
            } else {
                "没检测到 Trae 登录信息 · 打开一次 Trae 即可".into()
            }))
        }
        CheckinAuth::WebSession => {
            let mut out: Vec<Cred> = tokenscope_core::workbuddy::desktop_tokens(now_ts() * 1000)
                .into_iter()
                .map(Cred::Web)
                .collect();
            if let Some(session) = crate::web::credential_source(&lock_rw(&rt.read_store), def.id) {
                out.push(Cred::Web(session));
            }
            if out.is_empty() {
                return Err(CheckinError::Credential(format!(
                    "未检测到 {} 登录 · 打开一次桌面端即可（或在渠道卡点「网页登录」）",
                    def.name
                )));
            }
            Ok(out)
        }
        CheckinAuth::QoderApp => {
            let app_kind = if def.id == "qoder-cn" {
                tokenscope_core::appauth::App::QoderCn
            } else {
                tokenscope_core::appauth::App::Qoder
            };
            let c = tokenscope_core::appauth::candidates(app_kind)
                .into_iter()
                .next()
                .ok_or_else(|| {
                    CheckinError::Credential(format!(
                        "没检测到 {} 登录信息 · 打开一次 Qoder 桌面端即可",
                        def.name
                    ))
                })?;
            if def.id == "qoder" {
                let account_id = c.account_id.as_deref().unwrap_or_default();
                if let Some(identity) = tokenscope_core::qoder::machine_identity(account_id) {
                    return Ok(vec![Cred::QoderMachine { token: c.token, identity }]);
                }
            }
            Ok(vec![Cred::Qoder(c.token)])
        }
        CheckinAuth::MiniMaxApp => match tokenscope_core::minimax::blocking_credential() {
            Some(c) => Ok(vec![Cred::MiniMax {
                key: tokenscope_core::minimax::encode_key(&c),
                uid: c.uid,
            }]),
            None => Err(CheckinError::Credential(
                "没检测到 MiniMax Code 登录 · 打开一次 MiniMax Code 即可".into(),
            )),
        },
    }
}

impl AppRuntime {
    /// 执行一次签到：隐藏/开关闸 → 在途互斥 → 凭据候选 → 领取 → 回查确认。
    pub async fn checkin_now(
        self: &Arc<Self>,
        id: &str,
        app_version: &str,
    ) -> Result<Outcome, CheckinError> {
        if self.config_broken.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(CheckinError::Gate("配置文件损坏，请先修复配置后再签到".into()));
        }
        let def = checkin::find(id).ok_or_else(|| CheckinError::Gate(format!("未知签到渠道: {id}")))?;
        let now = now_ts();
        let today = cycle_day_of(id, now);
        {
            let cfg = lock_rw(&self.config).clone();
            if cfg.hidden_channels.iter().any(|h| h == id) {
                return Err(CheckinError::Gate(format!(
                    "{} 已隐藏，签到已暂停（想领先在渠道卡上取消隐藏）", def.name
                )));
            }
            let Some(entry) = cfg.checkin.get(id) else {
                return Err(CheckinError::Gate(format!("{} 的签到开关没开", def.name)));
            };
            if !entry.enabled {
                return Err(CheckinError::Gate(format!("{} 的签到开关没开", def.name)));
            }
            // 手动点也服从「今天已处理 / 退避中」闸门，避免连点打出一串请求。
            if entry.blocks_today(&today, app_version) && !activity_ready_today(entry, &today) {
                return Err(CheckinError::Gate(format!(
                    "今天已处理过（{}）", entry.last_code.clone().unwrap_or_else(|| "已领".into())
                )));
            }
            if let Some(left) = entry.next_try_at.map(|at| (at - now).max(0)).filter(|s| *s > 0) {
                return Err(CheckinError::Gate(if left >= 60 {
                    format!("平台太挤，约 {} 分钟后再试", left / 60)
                } else {
                    format!("平台太挤，约 {left} 秒后再试")
                }));
            }
        }
        let _busy = self
            .acquire_checkin(id)
            .map_err(|_| CheckinError::Gate(format!("{} 正在签到，等它跑完再点", def.name)))?;
        let creds = {
            let rt = Arc::clone(self);
            match tokio::task::spawn_blocking(move || credentials(&rt, def)).await {
                Ok(Ok(creds)) => creds,
                Ok(Err(e)) => {
                    // 手动点没跑起来也留流水；只记凭据类失败，闸门/互斥拒绝不记退避。
                    if let CheckinError::Credential(message) = &e {
                        let at = now_ts(); self.record_checkin_skip(id, &cycle_day_of(id, at), at, message).await;
                    }
                    return Err(e);
                }
                Err(e) => return Err(CheckinError::Credential(format!("读取签到凭据失败: {e}"))),
            }
        };
        let now = now_ts(); let today = cycle_day_of(id, now);
        let client = checkin::direct_client();
        let mut picked = None;
        for (i, cred) in creds.iter().enumerate() {
            let (out, body) = checkin::call_with_body(&client, def, cred, false, None).await;
            if matches!(out, Outcome::AuthNeeded) && i + 1 < creds.len() {
                continue;
            }
            picked = Some((cred.clone(), out, body));
            break;
        }
        let Some((cred, mut out, status_body)) = picked else {
            return Err(CheckinError::Credential("没有可用的签到凭据".into()));
        };
        let mut credits = out.credits();
        let streak: Option<i64> = status_body.as_ref().and_then(checkin::qoder_streak);
        self.record_activity(id, &out, status_body.as_ref(), now).await;

        let mut arrival_base = None;
        let cred_fp = self.fetcher.current_scope(def.id);
        if let Outcome::Retry(m) = &out {
            if m == "ready" || m.starts_with("ready:") {
                let claim_id = checkin::ready_claim_id(m).filter(|s| !s.is_empty());
                let fp_base = cred_fp.clone();
                arrival_base = Self::with_store(self.read_store.clone(), move |s| {
                    s.latest_snapshot_for(def.id, fp_base.as_deref())
                        .map_err(|e| e.to_string())
                })
                .await
                .ok()
                .flatten();
                let claimed = checkin::call(&client, def, &cred, true, claim_id).await;
                credits = match &claimed {
                    Outcome::Claimed(c) | Outcome::Already(c) => c.or(credits),
                    _ => credits,
                };
                let (back, back_body) =
                    checkin::call_with_body(&client, def, &cred, false, None).await;
                self.record_activity(id, &back, back_body.as_ref(), now_ts())
                    .await;
                out = match &back {
                    Outcome::Already(c) => Outcome::Claimed(c.or(credits)),
                    Outcome::Retry(r) if r == "ready" || r.starts_with("ready:") => {
                        Outcome::Retry("claim 未见生效".into())
                    }
                    Outcome::AuthNeeded => Outcome::AuthNeeded,
                    Outcome::Inactive(reason) => Outcome::Inactive(reason.clone()),
                    Outcome::BadShape(reason) => Outcome::BadShape(reason.clone()),
                    _ => Outcome::Confirming(credits),
                };
            }
        }
        let mut arrival = None;
        if matches!(out, Outcome::Claimed(_)) {
            let _ = self.refresh_now(app_version).await;
            if let Some((base_at, base_bal)) = arrival_base {
                let mut a = ArrivalInfo::start(base_bal, base_at, today.clone());
                let fp_after = cred_fp.clone();
                let snap = Self::with_store(self.read_store.clone(), move |s| {
                    s.latest_snapshot_for(def.id, fp_after.as_deref())
                        .map_err(|e| e.to_string())
                })
                .await
                .ok()
                .flatten();
                if let Some((_, bal)) = snap {
                    a.observe(bal, now_ts(), &today);
                }
                arrival = Some(a);
            }
        }
        let notify = lock_rw(&self.config).checkin_notify;
        let (id_owned, today_owned) = (id.to_string(), today.clone());
        let out_code = out.code();
        let out_for_cfg = out.clone();
        let message = outcome_message(&out);
        let message_for_cfg = message.clone();
        // 闭包跑在 blocking 线程；共享原子才能把“需要提醒”带回调用方。
        let should_alert = Arc::new(AtomicBool::new(false));
        let alert_flag = Arc::clone(&should_alert);
        let _ = self
            .save_config_off_main(move |live| {
                let entry = live.checkin.entry(id_owned).or_default();
                let same_day = entry.last_day.as_deref() == Some(today_owned.as_str());
                entry.attempts = if same_day { entry.attempts + 1 } else { 1 };
                entry.last_day = Some(today_owned.clone());
                entry.last_code = Some(out_code.clone());
                if matches!(&out_for_cfg, Outcome::Confirming(_)) {
                    if let Some(activity) = entry.activity_state.as_mut() {
                        activity.status = "confirming".into();
                        activity.detail = Some("平台已收到领取请求，正在确认状态".into());
                    }
                }
                if matches!(&out_for_cfg, Outcome::AuthNeeded | Outcome::Inactive(_) | Outcome::Manual(_)) {
                    entry.last_auth_version = Some(app_version.to_string());
                }
                entry.last_try_at = Some(now);
                entry.last_credits = credits;
                entry.arrival = match arrival {
                    Some(a) => Some(a),
                    None if same_day => entry.arrival.take().filter(|a| a.day == today_owned),
                    None => None,
                };
                if streak.is_some() {
                    entry.last_streak_days = streak;
                }
                entry.next_try_at = out_for_cfg.retryable().then(|| now + checkin::next_delay(entry.attempts));
                entry.last_message = message_for_cfg.clone();
                let key = format!("{}:{}", out_code, today_owned);
                if out_for_cfg.needs_user() && notify && entry.last_alert_key.as_deref() != Some(key.as_str()) {
                    alert_flag.store(true, Ordering::SeqCst);
                    entry.last_alert_key = Some(key);
                }
            })
            .await;
        {
            let store = self.store.clone();
            let (id_owned, today_owned) = (id.to_string(), today.clone());
            let code = out.code();
            let msg = message.clone().unwrap_or_default();
            let attempts = lock_rw(&self.config).checkin.get(id).map(|c| c.attempts).unwrap_or(1);
            let _ = tokio::task::spawn_blocking(move || {
                let _ = lock_rw(&store).record_checkin(
                    &id_owned, now, &today_owned, &code, credits, attempts, &msg,
                );
            })
            .await;
        }
        if should_alert.load(Ordering::SeqCst) {
            self.emit(RuntimeEvent::CheckinAlert {
                id: id.to_string(),
                name: def.name.to_string(),
                message: message.clone().unwrap_or_default(),
            });
        }
        if let Outcome::Claimed(cr) = &out {
            self.emit(RuntimeEvent::CheckinClaimed {
                id: id.to_string(), name: def.name.to_string(), credits: *cr,
            });
        }
        self.refresh_home_snapshot(app_version);
        self.emit(RuntimeEvent::CheckinUpdated);
        Ok(out)
    }

    async fn record_activity(
        &self,
        id: &str,
        out: &Outcome,
        body: Option<&serde_json::Value>,
        at: i64,
    ) {
        if let Some(body) = body {
            if matches!(id, "qoder" | "qoder-cn") {
                self.record_qoder_activities(id, body, at).await;
            } else {
                self.record_channel_activity(
                    id,
                    activity_state_from_outcome(id, out, Some(body), at),
                )
                .await;
            }
        }
    }

    /// 后台节拍器：启动先跑一轮，再每 5 分钟看一遍（别让首轮干等 5 分钟）。
    pub fn spawn_checkin_scheduler(self: &Arc<Self>, app_version: String) {
        let rt = Arc::clone(self);
        tokio::spawn(async move {
            loop {
                rt.checkin_tick_once(&app_version).await; tokio::time::sleep(Duration::from_secs(300)).await;
            }
        });
    }

    async fn checkin_tick_once(self: &Arc<Self>, app_version: &str) {
        // 维护态或配置损坏保护态（无法落盘闸门）下暂停自动签到循环，防止高频轰炸上游（R2-P2-11）。
        if self.maintenance.maintenance()
            || self.config_broken.load(Ordering::Relaxed)
        {
            return;
        }
        // 只读监测与自动领取分开：auto=false 的渠道也要发现可领活动。
        for def in checkin::CHECKINS {
            let _ = self.monitor_channel_activity(def).await;
        }
        self.refresh_home_snapshot(app_version);
        let now = now_ts();
        let due: Vec<&'static str> = checkin::CHECKINS
            .iter()
            .filter(|def| {
                let cfg = lock_rw(&self.config);
                let Some(entry) = cfg.checkin.get(def.id) else { return false };
                if !entry.enabled || !entry.auto || cfg.hidden_channels.iter().any(|h| h == def.id) {
                    return false;
                }
                let today = cycle_day_of(def.id, now);
                let ready = activity_ready_today(entry, &today);
                !(entry.blocks_today(&today, app_version) && !ready)
                    && entry.next_try_at.is_none_or(|at| at <= now)
                    // 跨日时刻 + 逐渠道抖动之后才领；当天更晚也算（开机补跑）。
                    && checkin::due_now(now, &today, def.id, def.day_roll_hour)
            })
            .map(|def| def.id)
            .collect();
        for id in due {
            // 凭据失败已在 `checkin_now` 内记过一次 skip 流水，这里不重复记账（R1-P3-23）。
            let _ = self.checkin_now(id, app_version).await;
            // 渠道之间串行并留间隔，避免同一时刻打满平台。
            tokio::time::sleep(Duration::from_millis(800)).await;
        }
    }

    /// 只读活动监测：签到总开关开启即可，每小时最多一次；隐藏渠道不读凭据也不发请求。
    async fn monitor_channel_activity(self: &Arc<Self>, def: &'static checkin::CheckinDef) -> Result<(), CheckinError> {
        let now = now_ts();
        {
            let cfg = lock_rw(&self.config);
            let enabled = cfg.checkin.get(def.id).is_some_and(|entry| {
                entry.enabled && !entry.last_activity_check_at.is_some_and(|at| now - at < ACTIVITY_INTERVAL_SEC)
            });
            if !enabled || cfg.hidden_channels.iter().any(|h| h == def.id) {
                return Ok(());
            }
        }
        let Ok(_busy) = self.acquire_checkin(def.id) else { return Ok(()) };
        // 先记检查时刻：凭据缺失时也按小时退避，不能每 5 分钟撞一次。
        let id_owned = def.id.to_string();
        let _ = self
            .save_config_off_main(move |live| {
                live.checkin.entry(id_owned).or_default().last_activity_check_at = Some(now);
            })
            .await;
        let rt = Arc::clone(self);
        let creds = match tokio::task::spawn_blocking(move || credentials(&rt, def)).await {
            Ok(Ok(creds)) => creds,
            _ => {
                let mut activity = activity_state_from_outcome(def.id, &Outcome::AuthNeeded, None, now);
                activity.status = "unknown".into();
                activity.detail = Some("本机暂未读到登录凭据".into());
                self.record_channel_activity(def.id, activity).await;
                return Ok(());
            }
        };
        let Some(cred) = creds.first() else { return Ok(()) };
        let (out, body) = checkin::call_with_body(&checkin::direct_client(), def, cred, false, None).await;
        let checked_at = now_ts();
        if body.is_none() {
            let mut activity = activity_state_from_outcome(def.id, &out, None, checked_at);
            activity.status = "unknown".into();
            activity.detail = Some("活动状态查询未返回内容".into());
            self.record_channel_activity(def.id, activity).await;
        } else {
            self.record_activity(def.id, &out, body.as_ref(), checked_at).await;
        }
        Ok(())
    }

    /// 到账核对：把最新快照喂给还没落定的核对单（跨日落 unseen，不隔天追账）。
    pub async fn settle_arrivals(&self) {
        let now = now_ts();
        let pending: Vec<String> = lock_rw(&self.config)
            .checkin
            .iter()
            .filter(|(_, e)| e.arrival.as_ref().is_some_and(|a| a.status == "pending"))
            .map(|(id, _)| id.clone())
            .collect();
        let mut updates: Vec<(String, ArrivalInfo)> = Vec::new();
        for id in pending {
            let today = cycle_day_of(&id, now);
            let id_for_store = id.clone();
            let fp = self.fetcher.current_scope(&id);
            let Some((_, bal)) = Self::with_store(self.read_store.clone(), move |s| {
                s.latest_snapshot_for(&id_for_store, fp.as_deref())
                    .map_err(|e| e.to_string())
            })
            .await
            .ok()
            .flatten()
            else {
                continue;
            };
            let Some(mut a) = lock_rw(&self.config).checkin.get(&id).and_then(|e| e.arrival.clone()) else {
                continue;
            };
            a.observe(bal, now, &today);
            if a.status != "pending" {
                updates.push((id, a));
            }
        }
        for (id, arrival) in updates {
            let _ = self
                .save_config_off_main(move |live| {
                    if let Some(entry) = live.checkin.get_mut(&id) {
                        entry.arrival = Some(arrival);
                    }
                })
                .await;
        }
    }

    pub fn activity_ready(&self, id: &str, now: i64) -> bool {
        lock_rw(&self.config).checkin.get(id)
            .is_some_and(|c| activity_ready_today(c, &cycle_day_of(id, now)))
    }
}

fn outcome_message(out: &Outcome) -> Option<String> {
    match out {
        Outcome::Inactive(m)
        | Outcome::Manual(m)
        | Outcome::Retry(m)
        | Outcome::BadShape(m)
        | Outcome::Failed(m) => Some(m.clone()),
        Outcome::Confirming(_) => Some("平台已收到领取请求，正在确认状态".into()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outcome_maps_to_activity_state() {
        let now = 1_764_720_000;
        let a = activity_state_from_outcome("trae", &Outcome::Claimed(Some(100.0)), None, now);
        assert_eq!(a.status, "claimed");
        assert_eq!(a.scope, "device");
        assert_eq!(a.reward, Some(100.0));
        let b = activity_state_from_outcome("qoder", &Outcome::Retry("ready:c1".into()), None, now);
        assert_eq!(b.status, "claimable");
        let body = serde_json::json!({ "code": 9095 });
        let c = activity_state_from_outcome("trae", &Outcome::Failed("x".into()), Some(&body), now);
        assert_eq!(c.status, "device_used");
    }
}
