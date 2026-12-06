//! 签到周期日、状态输入与流水/赠分查询（无 Tauri 依赖）。

use tokenscope_core::checkin;
use tokenscope_core::config::Config;
use tokenscope_core::store::{CheckinDayAgg, CheckinRow};
use tokenscope_core::view::CheckinInput;

use crate::{lock_rw, AppRuntime, RuntimeEvent};

/// 详情页签到摘要（对齐原版 `checkin_state` 字段，避免 `view()` 逐帧查 SQLite）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CheckinState {
    pub id: String,
    pub enabled: bool,
    pub streak_days: Option<i64>,
    pub month_credits: f64,
    pub last_try_at: Option<i64>,
    pub next_try_at: Option<i64>,
}

/// 渠道的周期日：Qoder 10:00 跨日，其余按北京 0 点。
pub fn cycle_day_of(id: &str, now: i64) -> String {
    let roll = checkin::find(id).map(|d| d.day_roll_hour).unwrap_or(0);
    checkin::cycle_day(now, roll)
}

/// 今日是否存在尚未领取的活动奖励（与 `src-tauri::checkin_cmds::activity_ready_today` 同口径）。
pub fn activity_ready_today(cfg: &checkin::CheckinCfg, today: &str) -> bool {
    cfg.activity_state
        .as_ref()
        .filter(|a| a.period == today)
        .map(|a| a.status == "claimable")
        .unwrap_or(false)
}

/// 构建供 `view::build_home` 使用的签到状态输入列表。
pub fn checkin_inputs_of(cfg: &Config, now: i64, app_version: &str) -> Vec<CheckinInput> {
    checkin::CHECKINS
        .iter()
        .map(|d| {
            let c = cfg.checkin.get(d.id).cloned().unwrap_or_default();
            let day = cycle_day_of(d.id, now);
            let ready = activity_ready_today(&c, &day);
            CheckinInput {
                id: d.id.to_string(),
                enabled: c.enabled,
                done_today: c.blocks_today(&day, app_version) && !ready,
            }
        })
        .collect()
}

impl AppRuntime {
    /// 凭据缺失时落一条 `no_cred:` 流水并排退避，不视为当天完结。
    pub async fn record_checkin_skip(&self, id: &str, day: &str, now: i64, why: &str) {
        let attempts = {
            let c = lock_rw(&self.config);
            c.checkin
                .get(id)
                .map(|x| {
                    if x.last_day.as_deref() == Some(day) {
                        x.attempts + 1
                    } else {
                        1
                    }
                })
                .unwrap_or(1)
        };
        {
            let s = lock_rw(&self.store);
            let _ = s.record_checkin(id, now, day, &format!("no_cred:{why}"), None, attempts, why);
        }
        if self.refuse_if_config_broken().is_ok() {
            let id_owned = id.to_string();
            let day_owned = day.to_string();
            let why_owned = why.to_string();
            let _ = self
                .save_config_off_main(move |c| {
                    let entry = c.checkin.entry(id_owned).or_default();
                    let same_day = entry.last_day.as_deref() == Some(day_owned.as_str());
                    entry.attempts = if same_day { entry.attempts + 1 } else { 1 };
                    entry.last_day = Some(day_owned);
                    entry.last_code = Some(format!("no_cred:{why_owned}"));
                    entry.last_try_at = Some(now);
                    entry.last_message = Some(why_owned);
                    entry.next_try_at = Some(now + checkin::next_delay(entry.attempts));
                })
                .await;
        }
        self.emit(RuntimeEvent::CheckinUpdated);
    }

    pub async fn recent_checkins(
        &self,
        channel: String,
        since_ts: i64,
        limit: usize,
    ) -> Result<Vec<CheckinRow>, String> {
        Self::with_store(self.read_store.clone(), move |s| {
            s.recent_checkins(&channel, since_ts, limit)
        })
        .await
    }

    pub async fn checkin_day_rows(
        &self,
        channel: String,
        since_day: String,
    ) -> Result<Vec<CheckinDayAgg>, String> {
        Self::with_store(self.read_store.clone(), move |s| {
            s.checkin_day_rows(&channel, &since_day)
        })
        .await
    }

    /// 读取单渠道的运行时签到状态（含本月实领积分与连续天数）。
    pub fn checkin_state_of(&self, id: &str) -> Option<CheckinState> {
        checkin::find(id)?;
        let now = tokenscope_core::fetch::now_ts();
        let today = cycle_day_of(id, now);
        let prefix = today.get(..7).unwrap_or(today.as_str());
        let month_credits = {
            let s = lock_rw(&self.read_store);
            s.checkin_month_credits(id, prefix).unwrap_or(0.0)
        };
        let entry = {
            let cfg = lock_rw(&self.config);
            cfg.checkin.get(id).cloned().unwrap_or_default()
        };
        Some(CheckinState {
            id: id.to_string(),
            enabled: entry.enabled,
            streak_days: entry.last_streak_days,
            month_credits,
            last_try_at: entry.last_try_at,
            next_try_at: entry.next_try_at,
        })
    }
}
