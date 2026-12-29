//! 渠道管理子处理器：申请制配置/日期/清除手动值、30 天积分记录懒加载与网页登录/换号状态管理。

use std::sync::Arc;

use chrono::{Local, NaiveDate, TimeZone};
use iced::Task;

use crate::{DesktopApp, Msg, APP_VERSION};

impl DesktopApp {
    pub fn channel_web_login(&mut self, id: String) -> Task<Msg> {
        if self.channel_form.web_logging.contains(&id) {
            return Task::none();
        }
        self.channel_form.web_logging.insert(id.clone());
        let rt = Arc::clone(&self.runtime);
        let target = id.clone();
        Task::perform(
            async move {
                rt.web_login(&target).await?;
                let _ = rt.refresh_now(APP_VERSION).await;
                Ok::<_, String>(format!("{target} 网页登录已完成"))
            },
            move |res| Msg::ChannelWebLoginDone(id.clone(), res),
        )
    }

    pub fn channel_web_switch(&mut self, id: String) -> Task<Msg> {
        if self.channel_form.web_logging.contains(&id) {
            return Task::none();
        }
        self.channel_form.web_logging.insert(id.clone());
        let rt = Arc::clone(&self.runtime);
        let target = id.clone();
        Task::perform(
            async move {
                rt.web_login_with_switch(&target, true).await?;
                let _ = rt.refresh_now(APP_VERSION).await;
                Ok::<_, String>(format!("{target} 已切换账号并刷新"))
            },
            move |res| Msg::ChannelWebLoginDone(id.clone(), res),
        )
    }

    pub fn channel_web_login_done(&mut self, id: String, res: Result<String, String>) {
        self.channel_form.web_logging.remove(&id);
        match res {
            Ok(msg) => self.toast(msg, false),
            Err(e) => self.toast(e, true),
        }
    }

    pub fn toggle_claim_enabled(&mut self, id: String) -> Task<Msg> {
        let on = !self
            .cfg
            .claim_channels
            .get(&id)
            .map(|x| x.enabled)
            .unwrap_or(false);
        self.save_cfg_and_refresh(move |c| {
            let entry = c.claim_channels.entry(id).or_default();
            entry.enabled = on;
            if entry.amount <= 0.0 {
                entry.amount = 200.0;
            }
            if entry.min_interval_days <= 0 {
                entry.min_interval_days = 14;
            }
        })
    }

    pub fn save_claim_config(&mut self, id: String) -> Task<Msg> {
        let cur = self.cfg.claim_channels.get(&id).cloned().unwrap_or_default();
        let amt = match self.channel_form.claim_amount.get(&id) {
            Some(raw) => match raw.trim().parse::<f64>() {
                Ok(v) if v.is_finite() && v > 0.0 => v,
                _ => {
                    self.toast("单次额度须为大于 0 的数字", true);
                    return Task::none();
                }
            },
            None => if cur.amount > 0.0 { cur.amount } else { 200.0 },
        };
        let days = match self.channel_form.claim_days.get(&id) {
            Some(raw) => match raw.trim().parse::<i64>() {
                Ok(v) if (1..=365).contains(&v) => v,
                _ => {
                    self.toast("间隔天数须为 1–365 的整数", true);
                    return Task::none();
                }
            },
            None => if cur.min_interval_days > 0 { cur.min_interval_days } else { 14 },
        };
        let date_update: Option<Option<i64>> = match self.channel_form.claim_date.get(&id) {
            None => None,
            Some(raw) => {
                let s = raw.trim();
                if s.is_empty() {
                    Some(None)
                } else {
                    let Ok(date) = NaiveDate::parse_from_str(s, "%Y-%m-%d") else {
                        self.toast("日期格式须为 YYYY-MM-DD", true);
                        return Task::none();
                    };
                    let Some(dt) = date
                        .and_hms_opt(0, 0, 0)
                        .and_then(|ndt| Local.from_local_datetime(&ndt).earliest())
                    else {
                        self.toast("日期无效", true);
                        return Task::none();
                    };
                    Some(Some(dt.timestamp()))
                }
            }
        };
        let now = tokenscope_core::fetch::now_ts();
        self.toast("申请制配置已保存", false);
        self.save_cfg_and_refresh(move |c| {
            let entry = c.claim_channels.entry(id).or_default();
            entry.enabled = true;
            entry.amount = amt;
            entry.min_interval_days = days;
            if let Some(opt_ts) = date_update {
                entry.manual_last_at = opt_ts;
                entry.manual_set_at = opt_ts.map(|_| now);
            }
        })
    }

    pub fn claim_mark_today(&mut self, id: String) -> Task<Msg> {
        let now = tokenscope_core::fetch::now_ts();
        self.channel_form
            .claim_date
            .insert(id.clone(), crate::ui::fmt::local_ymd(now));
        self.toast("已记录今日申请", false);
        self.save_cfg_and_refresh(move |c| {
            let entry = c.claim_channels.entry(id).or_default();
            entry.enabled = true;
            entry.manual_last_at = Some(now);
            entry.manual_set_at = Some(now);
        })
    }

    pub fn claim_set_date(&mut self, id: String) -> Task<Msg> {
        let raw = self
            .channel_form
            .claim_date
            .get(&id)
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        if raw.is_empty() {
            return self.claim_clear_manual(id);
        }
        let Ok(date) = NaiveDate::parse_from_str(&raw, "%Y-%m-%d") else {
            self.toast("日期格式须为 YYYY-MM-DD", true);
            return Task::none();
        };
        let Some(dt) = date
            .and_hms_opt(0, 0, 0)
            .and_then(|ndt| Local.from_local_datetime(&ndt).earliest())
        else {
            self.toast("日期无效", true);
            return Task::none();
        };
        let ts = dt.timestamp();
        let now = tokenscope_core::fetch::now_ts();
        self.toast("上次申请日期已保存", false);
        self.save_cfg_and_refresh(move |c| {
            let entry = c.claim_channels.entry(id).or_default();
            entry.enabled = true;
            entry.manual_last_at = Some(ts);
            entry.manual_set_at = Some(now);
        })
    }

    pub fn claim_clear_manual(&mut self, id: String) -> Task<Msg> {
        self.channel_form.claim_date.remove(&id);
        self.toast("已清除手动申请日期", false);
        self.save_cfg_and_refresh(move |c| {
            if let Some(entry) = c.claim_channels.get_mut(&id) {
                entry.manual_last_at = None;
                entry.manual_set_at = None;
            }
        })
    }

    pub fn toggle_channel_grants(&mut self, id: String) -> Task<Msg> {
        if self.channel_form.grant_open.remove(&id) {
            return Task::none();
        }
        self.channel_form.grant_open.insert(id.clone());
        self.channel_form.grant_loading.insert(id.clone());
        let rt = Arc::clone(&self.runtime);
        let target = id.clone();
        Task::perform(
            async move { rt.credit_grants(target, 30).await },
            move |res| Msg::ChannelGrantsLoaded(id.clone(), res),
        )
    }

    pub fn channel_grants_loaded(
        &mut self,
        id: String,
        res: Result<Vec<tokenscope_core::grants::Grant>, String>,
    ) {
        self.channel_form.grant_loading.remove(&id);
        match res {
            Ok(list) => {
                self.channel_form.grant_logs.insert(id, list);
            }
            Err(e) => {
                self.channel_form.grant_logs.insert(id, Vec::new());
                self.toast(format!("读取积分记录失败：{e}"), true);
            }
        }
    }
}
