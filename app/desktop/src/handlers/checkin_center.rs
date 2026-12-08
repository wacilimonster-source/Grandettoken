//! 签到中心：全渠道 30 天日历/90 天流水/本月实领积分加载、去登录引导与执行签到。

use std::collections::HashMap;
use std::sync::Arc;

use iced::Task;
use tokenscope_core::checkin::CHECKINS;
use tokenscope_core::store::{CheckinDayAgg, CheckinRow};

use crate::ui::manage::checkin_text::{channel_name, outcome_toast};
use crate::{DesktopApp, Msg, APP_VERSION};

#[derive(Debug, Clone, Default)]
pub struct CheckinCenterData {
    pub days: Vec<(String, Vec<CheckinDayAgg>)>,
    pub history: Vec<(String, CheckinRow)>,
    pub first_ts: HashMap<String, i64>,
    pub month_credits: f64,
}

impl DesktopApp {
    pub fn load_checkin_center(&self) -> Task<Msg> {
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move {
                let cfg = rt.get_config();
                let store = Arc::clone(&rt.read_store);
                tokio::task::spawn_blocking(move || -> Result<CheckinCenterData, String> {
                    let now = tokenscope_core::fetch::now_ts();
                    let s = tokenscope_runtime::lock_rw(&store);
                    let mut days_all = Vec::with_capacity(CHECKINS.len());
                    let mut history_all = Vec::new();
                    let mut first_ts = HashMap::new();
                    let mut month_credits = 0.0;
                    for def in CHECKINS {
                        let since_day = tokenscope_core::checkin::cycle_day(
                            now - 30 * 86_400,
                            def.day_roll_hour,
                        );
                        let days = s.checkin_day_rows(def.id, &since_day)?;
                        days_all.push((def.id.to_string(), days));
                        let rows = s.recent_checkins(def.id, now - 90 * 86_400, 120)?;
                        for row in rows {
                            history_all.push((def.id.to_string(), row));
                        }
                        if let Ok(Some(ts)) = s.first_checkin_ts(def.id) {
                            first_ts.insert(def.id.to_string(), ts);
                        }
                        let enabled = cfg
                            .checkin
                            .get(def.id)
                            .map(|c| c.enabled)
                            .unwrap_or(false);
                        let hidden = cfg.hidden_channels.iter().any(|h| h == def.id);
                        if enabled && !hidden {
                            let today = tokenscope_core::checkin::cycle_day(now, def.day_roll_hour);
                            let prefix = today.get(..7).unwrap_or(today.as_str());
                            month_credits += s.checkin_month_credits(def.id, prefix).unwrap_or(0.0);
                        }
                    }
                    history_all.sort_by(|a, b| b.1.ts.cmp(&a.1.ts));
                    Ok(CheckinCenterData {
                        days: days_all,
                        history: history_all,
                        first_ts,
                        month_credits,
                    })
                })
                .await
                .map_err(|e| format!("读取签到记录失败：{e}"))?
            },
            Msg::CheckinCenterLoaded,
        )
    }

    pub fn checkin_login(&mut self, id: String) -> Task<Msg> {
        match id.as_str() {
            "workbuddy" | "doubao" => self.update(Msg::ChannelWebLogin(id)),
            "qoder" | "qoder-cn" => {
                self.toast("打开一次 Qoder 桌面端即可（它会自动续期）", false);
                Task::none()
            }
            "trae" => {
                self.toast("打开一次 Trae 即可（它会自动续期）", false);
                Task::none()
            }
            "minimax" => {
                self.toast("打开一次 MiniMax Code 客户端即可续期", false);
                Task::none()
            }
            _ => self.update(Msg::OpenManageTab(crate::ui::manage::ManageTab::Channels)),
        }
    }

    pub fn handle_checkin_loaded(&mut self, res: Result<CheckinCenterData, String>) {
        self.cfg.checkin = self.runtime.get_config().checkin;
        match res {
            Ok(data) => {
                self.checkin_days = data.days;
                self.checkin_history = data.history;
                self.checkin_first_ts = data.first_ts;
                self.checkin_month_credits = data.month_credits;
                self.checkin_error = None;
            }
            Err(e) => {
                self.checkin_error = Some(e);
            }
        }
    }

    pub fn toggle_checkin_section(&mut self, sec: u8) {
        match sec {
            0 => self.run.ck_act_open = !self.run.ck_act_open,
            1 => self.run.ck_hist_open = !self.run.ck_hist_open,
            2 => self.run.ck_cfg_open = !self.run.ck_cfg_open,
            _ => {}
        }
    }

    pub fn sign_checkin(&mut self, id: String) -> Task<Msg> {
        if self.checkin_busy.is_some() {
            self.toast("已有签到在跑，等它完成", true);
            return Task::none();
        }
        let name = channel_name(&id).to_string();
        self.checkin_busy = Some(id.clone());
        self.checkin_note = format!("正在签到 {name}…");
        let rt = Arc::clone(&self.runtime);
        let version = APP_VERSION.to_string();
        Task::perform(
            async move {
                match rt.checkin_now(&id, &version).await {
                    Ok(outcome) => {
                        let (msg, is_err) = outcome_toast(&name, &outcome);
                        if is_err {
                            Err(msg)
                        } else {
                            Ok(msg)
                        }
                    }
                    Err(e) => Err(format!("{name}：{}", e.message())),
                }
            },
            Msg::CheckinDone,
        )
    }

    pub fn sign_all_checkins(&mut self) -> Task<Msg> {
        if self.checkin_busy.is_some() {
            self.toast("已有签到在跑，等它完成", true);
            return Task::none();
        }
        let ids: Vec<String> = CHECKINS
            .iter()
            .filter(|d| {
                self.cfg
                    .checkin
                    .get(d.id)
                    .map(|c| c.enabled)
                    .unwrap_or(false)
                    && !self.cfg.hidden_channels.iter().any(|h| h == d.id)
            })
            .map(|d| d.id.to_string())
            .collect();
        if ids.is_empty() {
            self.toast("没有已启用且未隐藏的渠道", true);
            return Task::none();
        }
        self.checkin_busy = Some("*".into());
        self.checkin_note = format!("正在签到 {} 个渠道…", ids.len());
        let rt = Arc::clone(&self.runtime);
        let version = APP_VERSION.to_string();
        Task::perform(
            async move {
                let mut ok = 0;
                let mut skipped = 0;
                let mut failed = Vec::new();
                for id in ids {
                    let name = channel_name(&id);
                    match rt.checkin_now(&id, &version).await {
                        Ok(out) => match out {
                            tokenscope_core::checkin::Outcome::Claimed(_)
                            | tokenscope_core::checkin::Outcome::Confirming(_)
                            | tokenscope_core::checkin::Outcome::Already(_) => ok += 1,
                            tokenscope_core::checkin::Outcome::Inactive(_)
                            | tokenscope_core::checkin::Outcome::Manual(_) => skipped += 1,
                            tokenscope_core::checkin::Outcome::AuthNeeded => {
                                failed.push(format!("{name}: 需重新登录"))
                            }
                            tokenscope_core::checkin::Outcome::Retry(m)
                            | tokenscope_core::checkin::Outcome::Failed(m)
                            | tokenscope_core::checkin::Outcome::BadShape(m) => {
                                failed.push(format!("{name}: {m}"))
                            }
                        },
                        Err(tokenscope_runtime::checkin_run::CheckinError::Gate(_)) => {
                            skipped += 1;
                        }
                        Err(e) => failed.push(format!("{name}: {}", e.message())),
                    }
                }
                if failed.is_empty() {
                    if ok == 0 && skipped > 0 {
                        Ok(format!("{skipped} 个渠道已跳过/无需重复签到"))
                    } else if skipped > 0 {
                        Ok(format!("{ok} 个渠道签到完成，{skipped} 个已跳过"))
                    } else {
                        Ok(format!("{ok} 个渠道签到完成"))
                    }
                } else if ok == 0 && skipped == 0 {
                    Err(failed.join("；"))
                } else {
                    Ok(format!("{ok} 个完成，{skipped} 个跳过；失败：{}", failed.join("；")))
                }
            },
            Msg::CheckinDone,
        )
    }
}
