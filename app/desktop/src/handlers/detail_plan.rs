//! 详情里的套餐计划：读取/采样/校验/保存（按账号隔离）。

use std::sync::Arc;

use iced::Task;
use tokenscope_core::fetch::ChannelView;

use crate::detail_state::{DetailMsg, PlanDraft};
use crate::ui::detail::quota_plan_data::{self, AccountPlan, PlanSettings};
use crate::{DesktopApp, Msg};

impl DesktopApp {
    pub(super) fn load_plan_settings(&mut self, ch: &ChannelView) {
        self.detail.plan_settings = self
            .runtime
            .ui_setting(PLAN_KEY)
            .map(|raw| match serde_json::from_str(&raw) {
                Ok(v) => v,
                Err(_) => {
                    self.toast("套餐用量计划设置格式异常，已用默认值", true);
                    PlanSettings::default()
                }
            })
            .unwrap_or_default();
        self.set_plan_settings(self.detail.plan_settings.clone());
        let scope = quota_plan_data::scope(ch).unwrap_or_default();
        let account = self
            .detail
            .plan_settings
            .accounts
            .get(&scope)
            .cloned()
            .unwrap_or_default();
        let hours = self.detail.plan_settings.hours.clone();
        self.detail.plan_draft = PlanDraft {
            start: hours.start,
            end: hours.end,
            rate: account.rate.map(|v| format!("{v}")).unwrap_or_default(),
            short_capacity: account
                .short_capacity
                .map(|v| format!("{v}"))
                .unwrap_or_default(),
            deadline: account
                .end
                .map(local_datetime_input)
                .unwrap_or_default(),
            weekly_only: account.weekly_only,
        };
        self.detail.plan_saved = Some(self.detail.plan_draft.clone());
        self.detail.plan_dirty = false;
    }

    /// 采样当前渠道用量，供自动估算速率；只有 `updatedAt` 前进才落盘。
    pub fn sample_plan(&mut self, ch: &ChannelView, scope: String, account: AccountPlan) -> Task<Msg> {
        let now = tokenscope_core::fetch::now_ts();
        let max_age = self.cfg.stale_after_sec.max(60) as i64;
        if !quota_plan_data::fresh(ch, now, max_age) || scope.is_empty() {
            return Task::none();
        }
        // 保存尚未落盘时先不采样：样本会整份覆盖 PLAN_KEY，
        // 保存失败回滚后磁盘上却留下新计划，回滚就失真了。
        if self.detail.plan_prev_settings.is_some() {
            return Task::none();
        }
        let limits = quota_plan_data::limits(ch, &account);
        let next = quota_plan_data::sample(
            account.observation.as_ref(),
            &limits,
            ch.updated_at,
            now,
            &self.detail.plan_settings.hours,
        );
        if account.observation.as_ref() == Some(&next) {
            return Task::none();
        }
        // 新账号还没有计划条目时也要先建出来，否则自动估算永远收不到样本。
        let entry = self
            .detail
            .plan_settings
            .accounts
            .entry(scope)
            .or_insert_with(Default::default);
        entry.observation = Some(next);
        self.set_plan_settings(self.detail.plan_settings.clone());
        let raw = match serde_json::to_string(&self.detail.plan_settings) {
            Ok(v) => v,
            Err(e) => {
                self.toast(format!("保存套餐用量样本失败：{e}"), true);
                return Task::none();
            }
        };
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move { rt.set_ui_setting(PLAN_KEY.into(), raw).await },
            |res| match res {
                Ok(()) => Msg::Noop,
                Err(e) => Msg::ShowToast {
                    message: format!("保存套餐用量样本失败：{e}"),
                    is_error: true,
                },
            },
        )
    }

    pub(super) fn mark_plan_dirty(&mut self) {
        self.detail.plan_rev = self.detail.plan_rev.wrapping_add(1);
        self.detail.plan_dirty = self
            .detail
            .plan_saved
            .as_ref()
            .is_some_and(|saved| saved != &self.detail.plan_draft);
    }

    pub(super) fn save_plan(&mut self) -> Task<Msg> {
        let draft = self.detail.plan_draft.clone();
        if crate::ui::detail::quota_plan::Hours::parse(&draft.start, &draft.end).is_none() {
            self.toast("结束时间须晚于开始时间，最多 10 小时", true);
            return Task::none();
        }
        let Some(scope) = self
            .detail_id
            .as_ref()
            .and_then(|id| self.snapshot.channels.iter().find(|c| &c.id == id))
            .and_then(quota_plan_data::scope)
        else {
            self.toast("当前账号没有可用的套餐计划范围，先刷新配额", true);
            return Task::none();
        };
        let rate = match parse_optional_number(&draft.rate, 1000.0) {
            Ok(v) => v,
            Err(msg) => {
                self.toast(msg, true);
                return Task::none();
            }
        };
        let short = match parse_optional_number(&draft.short_capacity, 1000.0) {
            Ok(v) => v,
            Err(msg) => {
                self.toast(msg, true);
                return Task::none();
            }
        };
        let is_gemini = self
            .detail_id
            .as_ref()
            .and_then(|id| self.snapshot.channels.iter().find(|c| &c.id == id))
            .and_then(quota_plan_data::kind)
            == Some(quota_plan_data::PlanKind::Gemini);
        let mut end = None;
        if is_gemini && !draft.deadline.trim().is_empty() {
            match parse_local_datetime_input(&draft.deadline) {
                Some(ts) => end = Some(ts),
                None => {
                    self.toast(
                        "订阅截止时间格式无效，支持 YYYY-MM-DD 或 YYYY-MM-DD HH:MM",
                        true,
                    );
                    return Task::none();
                }
            }
        }
        let mut settings = self.detail.plan_settings.clone();
        settings.hours = quota_plan_data::HoursCfg {
            start: draft.start.clone(),
            end: draft.end.clone(),
        };
        let account = settings.accounts.entry(scope).or_default();
        account.rate = rate;
        account.short_capacity = short;
        if is_gemini {
            account.end = end;
            account.weekly_only = draft.weekly_only;
        }
        let raw = match serde_json::to_string(&settings) {
            Ok(v) => v,
            Err(e) => {
                self.toast(format!("序列化计划设置失败：{e}"), true);
                return Task::none();
            }
        };
        self.detail.plan_prev_settings = Some(self.detail.plan_settings.clone());
        self.detail.plan_settings = settings;
        self.set_plan_settings(self.detail.plan_settings.clone());
        let rev = self.detail.plan_rev;
        let saved_draft = draft;
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move { rt.set_ui_setting(PLAN_KEY.into(), raw).await },
            move |res| Msg::Detail(DetailMsg::PlanSaved(rev, saved_draft.clone(), res)),
        )
    }
}

const PLAN_KEY: &str = "quota_usage_plan_v1";

fn parse_optional_number(raw: &str, max: f64) -> Result<Option<f64>, String> {
    let text = raw.trim();
    if text.is_empty() {
        return Ok(None);
    }
    match text.parse::<f64>() {
        Ok(v) if v > 0.0 && v <= max => Ok(Some(v)),
        _ => Err(format!("数值必须是 0–{max:.0} 之间的数字")),
    }
}

fn local_datetime_input(ts: i64) -> String {
    chrono::DateTime::from_timestamp(ts, 0)
        .map(|d| {
            d.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_default()
}

/// 兼容 `YYYY-MM-DD`（默认当日 23:59:59）、`YYYY-MM-DD HH:MM` 与 `YYYY-MM-DDTHH:MM`。
pub(crate) fn parse_local_datetime_input(raw: &str) -> Option<i64> {
    let s = raw.trim();
    if let Ok(date) = chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d") {
        let naive = date.and_hms_opt(23, 59, 59)?;
        return chrono::TimeZone::from_local_datetime(&chrono::Local, &naive)
            .earliest()
            .map(|d| d.timestamp());
    }
    let naive = chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M")
        .or_else(|_| chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M"))
        .ok()?;
    chrono::TimeZone::from_local_datetime(&chrono::Local, &naive)
        .earliest()
        .map(|d| d.timestamp())
}

