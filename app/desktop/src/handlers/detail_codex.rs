//! Codex 重置顾问的详情侧处理：需求持久化、订阅到期日、建议计算。

use std::sync::Arc;

use iced::Task;
use tokenscope_core::codex_reset::{AdviceInput, Need, ProfilePatch};
use tokenscope_core::fetch::ChannelView;

use crate::detail_state::DetailMsg;
use crate::ui::detail::codex::SPEEDS;
use crate::{DesktopApp, Msg};

impl DesktopApp {
    pub(super) fn on_snapshot_detail(&mut self) -> Task<Msg> {
        let Some(id) = self.detail_id.clone() else {
            return Task::none();
        };
        let found = self
            .snapshot
            .channels
            .iter()
            .find(|c| c.id == id)
            .cloned();
        let Some(ch) = found.filter(|c| !c.hidden) else {
            self.detail_id = None;
            self.toast("渠道已隐藏或移除，详情已关闭", true);
            return Task::none();
        };
        self.detail.checkin_state = self.runtime.checkin_state_of(&id);
        if id == "codex"
            && ch.has_key
            && !self.detail.sub_end_editing
            && !crate::ui::detail::codex::is_free(&ch)
        {
            return self.load_codex_advice();
        }
        Task::none()
    }

    pub(super) fn on_tick_detail(&mut self, ch: &ChannelView) -> Task<Msg> {
        if ch.id == "codex"
            && ch.has_key
            && !self.detail.sub_end_editing
            && !crate::ui::detail::codex::is_free(ch)
        {
            let minute = tokenscope_core::fetch::now_ts() / 60;
            if minute != self.detail.codex_advice_min {
                self.detail.codex_advice_min = minute;
                return self.load_codex_advice();
            }
        }
        Task::none()
    }

    pub(super) fn open_manage_channel(&mut self, id: String) -> Task<Msg> {
        let prev_detail = self.detail_id.clone();
        let cid = if id.starts_with("antigravity:") {
            "antigravity".to_string()
        } else {
            id
        };
        self.channel_form.open_cards.insert(cid.clone());
        let task = self.update(Msg::OpenManageTab(crate::ui::manage::ManageTab::Channels));
        if let Some(did) = prev_detail {
            self.manage_return = crate::handlers::ManageReturn::Detail(did);
        }
        // 深链到具体渠道时同步定位设置页滚动区，避免目标卡片落在视口下方。
        let slots = crate::ui::manage::channels_order::management_order_ids(
            &self.cfg,
            &self.snapshot.channels,
        );
        if let Some(pos) = slots.iter().position(|s| s == &cid) {
            if pos > 0 && slots.len() > 1 {
                let y = (pos as f32 / (slots.len() - 1) as f32).clamp(0.0, 1.0);
                let scroll = iced::widget::scrollable::snap_to(
                    crate::ui::manage::manage_scroll_id(),
                    iced::widget::scrollable::RelativeOffset { x: 0.0, y },
                );
                return Task::batch([task, scroll]);
            }
        }
        task
    }

    pub(crate) fn refresh_need_freshness(&mut self, now: i64) {
        let same_day = self.detail.need_kind != "soon"
            || self
                .detail
                .need_at
                .is_some_and(|at| crate::ui::fmt::same_local_day(at, now));
        let expired = self.detail.need_kind.is_empty()
            || self.detail.need_at.map_or(true, |at| now - at > 12 * 3_600)
            || !same_day;
        if expired {
            self.detail.need_kind = "patient".into();
            self.detail.need_at = None;
            self.detail.need_amount = None;
        }
    }
    pub(super) fn persist_need(&mut self) -> Task<Msg> {
        let Some(scope) = self.codex_profile.scope.clone() else {
            self.toast("没找到 Codex 账号范围，需求只在本轮生效", true);
            return self.load_codex_advice();
        };
        let need = Need {
            kind: self.detail.need_kind.clone(),
            amount_percent: self.detail.need_amount,
            at: self.detail.need_at,
        };
        let patch = ProfilePatch {
            scope: Some(scope),
            sub_end_at: None,
            clear_sub_end: false,
            need: Some(need),
        };
        let rt = Arc::clone(&self.runtime);
        let advice = self.load_codex_advice();
        Task::batch([
            Task::perform(
                async move { rt.codex_reset_profile_set(patch).await.map(|_| ()) },
                |res| Msg::Detail(DetailMsg::NeedSaved(res)),
            ),
            advice,
        ])
    }

    pub(super) fn save_sub_end(&mut self, has_value: bool) -> Task<Msg> {
        let Some(scope) = self.codex_profile.scope.clone() else {
            self.toast("没找到 Codex 账号范围，订阅日期只在本轮生效", true);
            return Task::none();
        };
        let mut at = None;
        if has_value {
            match parse_local_date_end(&self.detail.sub_end_draft) {
                Some(ts) => at = Some(ts),
                None => {
                    self.toast("订阅到期日格式不对（YYYY-MM-DD）", true);
                    return Task::none();
                }
            }
        }
        let patch = ProfilePatch {
            scope: Some(scope),
            sub_end_at: at,
            clear_sub_end: !has_value,
            need: None,
        };
        self.detail.sub_end_clearing = !has_value;
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move { rt.codex_reset_profile_set(patch).await.map(|_| ()) },
            |res| Msg::Detail(DetailMsg::ProfileSaved(res)),
        )
    }

    pub fn load_codex_advice(&mut self) -> Task<Msg> {
        let Some(ch) = self
            .snapshot
            .channels
            .iter()
            .find(|c| c.id == "codex")
            .cloned()
        else {
            self.codex_status = "未找到 Codex 渠道数据".into();
            return Task::none();
        };
        let now = tokenscope_core::fetch::now_ts();
        self.refresh_need_freshness(now);
        self.detail.codex_advice_min = now / 60;
        self.codex_status.clear();
        let weekly = ch
            .windows
            .iter()
            .find(|w| w.key == "weekly" || w.label == "本周")
            .cloned();
        let five_hour = ch
            .windows
            .iter()
            .find(|w| w.key == "5h" || w.label.contains("5 小时") || w.label.contains("5小时"))
            .cloned();
        let plan_type = ch
            .extra
            .iter()
            .find(|(k, _)| k == "套餐")
            .map(|(_, v)| v.clone());
        let need = Need {
            kind: self.detail.need_kind.clone(),
            amount_percent: self.detail.need_amount,
            at: self.detail.need_at,
        };
        let input = AdviceInput {
            scope: self.codex_profile.scope.clone(),
            plan_type,
            data_stale: ch.stale || !ch.valid,
            weekly,
            five_hour,
            reset_credits: ch.reset_credits.clone(),
            data_updated_at: (ch.updated_at > 0).then_some(ch.updated_at),
            sub_end_at: self.codex_profile.sub_end_at,
            need,
            plan_burn_percent_per_day: self
                .detail
                .codex_speed
                .and_then(|i| SPEEDS.get(i).copied()),
            today_end_at: tokenscope_core::codex_reset::local_today_end(now),
        };
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move { rt.codex_reset_advice(input).await.map(Box::new) },
            Msg::CodexAdviceLoaded,
        )
    }
}

pub(super) fn need_kind_or_patient(raw: &str) -> String {
    let kind = raw.trim().to_ascii_lowercase();
    if kind.is_empty() {
        "patient".into()
    } else {
        kind
    }
}

pub(super) fn local_date_string(ts: i64) -> String {
    chrono::DateTime::from_timestamp(ts, 0)
        .map(|d| {
            d.with_timezone(&chrono::Local)
                .format("%Y-%m-%d")
                .to_string()
        })
        .unwrap_or_default()
}

pub(super) fn parse_local_date_end(raw: &str) -> Option<i64> {
    let text = raw.trim();
    let date = chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d").ok()?;
    let datetime = date.and_hms_opt(23, 59, 59)?;
    chrono::TimeZone::from_local_datetime(&chrono::Local, &datetime)
        .single()
        .map(|d| d.timestamp())
}
