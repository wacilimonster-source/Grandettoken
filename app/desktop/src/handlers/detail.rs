//! 详情消息分派：台账缓存/到账按需加载、Codex 顾问与套餐计划、Google Cloud / Qoder 操作。

use std::sync::Arc;

use iced::Task;
use tokenscope_core::providers::Kind;

use super::detail_codex::{local_date_string, need_kind_or_patient};
use crate::detail_state::{DetailMsg, LoadState};
use crate::ui::detail::quota_plan_data;
use crate::{DesktopApp, Msg};

impl DesktopApp {
    /// 套餐计划存在未保存修改时统一执行二次确认守卫；返回 `true` 表示本轮拦截，等待用户再次确认或保存。
    pub(super) fn guard_dirty_plan(&mut self, hint: &str) -> bool {
        if self.detail_id.is_some() && self.detail.plan_open && self.detail.plan_dirty {
            if !self.detail.plan_discard_armed {
                self.detail.plan_discard_armed = true;
                self.toast(hint, true);
                return true;
            }
            if let Some(saved) = self.detail.plan_saved.clone() {
                self.detail.plan_draft = saved;
            }
            self.detail.plan_dirty = false;
            self.detail.plan_discard_armed = false;
        }
        false
    }

    pub fn open_detail(&mut self, id: String) -> Task<Msg> {
        if self.detail_id.as_deref().is_some_and(|cur| cur != id)
            && self.guard_dirty_plan("有未保存的计划修改，再点一次放弃或先保存")
        {
            return Task::none();
        }
        let mut pre = Vec::new();
        if self.win.form != crate::window_form::WindowForm::Panel {
            pre.push(self.update(Msg::SwitchForm(crate::window_form::WindowForm::Panel)));
        }
        self.show_promo = false;
        self.detail_id = Some(id.clone());
        self.codex_advice = None;
        self.codex_status.clear();
        self.detail.reset_for_channel(&id);
        if let Some(idx) = self.visible_channel_ids().iter().position(|x| x == &id) {
            self.focus_index = Some(idx);
        }
        let Some(ch) = self
            .snapshot
            .channels
            .iter()
            .find(|c| c.id == id)
            .cloned()
        else {
            return Task::none();
        };
        self.detail.checkin_state = self.runtime.checkin_state_of(&ch.id);
        let mut tasks: Vec<Task<Msg>> = Vec::new();
        if ch.has_key {
            if ch.kind == Kind::Amount {
                if let Some(cached) = self.ledger_cache.get(&ch.id).filter(|v| !v.is_empty()) {
                    self.detail.ledger = cached.clone();
                    self.detail.ledger_state = LoadState::Done;
                }
                tasks.push(self.handle_detail(DetailMsg::LoadLedger(ch.id.clone())));
            }
            if ch.kind == Kind::Points && tokenscope_core::providers::tracks_grants(&ch.id) {
                tasks.push(self.handle_detail(DetailMsg::LoadGrants(ch.id.clone())));
            }
        }
        self.load_plan_settings(&ch);
        let scope = quota_plan_data::scope(&ch).unwrap_or_default();
        let account = self
            .detail
            .plan_settings
            .accounts
            .get(&scope)
            .cloned()
            .unwrap_or_default();
        tasks.push(self.sample_plan(&ch, scope, account));
        if ch.id == "codex" && ch.has_key && !crate::ui::detail::codex::is_free(&ch) {
            let rt = Arc::clone(&self.runtime);
            tasks.push(Task::perform(
                async move { rt.codex_reset_profile_get().await },
                |res| Msg::Detail(DetailMsg::ProfileLoaded(res)),
            ));
        }
        pre.push(Task::batch(tasks));
        Task::batch(pre)
    }

    pub fn handle_detail(&mut self, msg: DetailMsg) -> Task<Msg> {
        match msg {
            DetailMsg::LoadLedger(id) => {
                let has_cache = self
                    .ledger_cache
                    .get(&id)
                    .is_some_and(|list| !list.is_empty());
                if !has_cache {
                    self.detail.ledger_state = LoadState::Loading;
                }
                let rt = Arc::clone(&self.runtime);
                let tag = id.clone();
                Task::perform(
                    async move { (tag, rt.channel_changes(id, 7).await) },
                    |(id, res)| Msg::Detail(DetailMsg::LedgerLoaded(id, res)),
                )
            }
            DetailMsg::LedgerLoaded(id, res) => {
                if self.detail_id.as_deref() != Some(id.as_str()) {
                    return Task::none();
                }
                match res {
                    Ok(list) => {
                        self.ledger_cache.insert(id, list.clone());
                        self.detail.ledger = list;
                        self.detail.ledger_state = LoadState::Done;
                    }
                    Err(e) => {
                        let has_cache = self
                            .ledger_cache
                            .get(&id)
                            .is_some_and(|list| !list.is_empty());
                        if has_cache {
                            self.detail.ledger_state = LoadState::Done;
                            self.toast("最近变动刷新失败，先展示上次记录", true);
                        } else {
                            self.detail.ledger.clear();
                            self.detail.ledger_state = LoadState::Failed(e);
                        }
                    }
                }
                Task::none()
            }
            DetailMsg::ToggleLedgerAll => {
                self.detail.ledger_all = !self.detail.ledger_all;
                Task::none()
            }
            DetailMsg::LoadGrants(id) => {
                self.detail.grants_state = LoadState::Loading;
                let rt = Arc::clone(&self.runtime);
                let tag = id.clone();
                Task::perform(
                    async move { (tag, rt.credit_grants(id, 30).await) },
                    |(id, res)| Msg::Detail(DetailMsg::GrantsLoaded(id, res)),
                )
            }
            DetailMsg::GrantsLoaded(id, res) => {
                if self.detail_id.as_deref() != Some(id.as_str()) {
                    return Task::none();
                }
                match res {
                    Ok(list) => {
                        self.detail.grants = list;
                        self.detail.grants_state = LoadState::Done;
                    }
                    Err(e) => self.detail.grants_state = LoadState::Failed(e),
                }
                Task::none()
            }
            DetailMsg::ToggleGrantsAll => {
                self.detail.grants_all = !self.detail.grants_all;
                Task::none()
            }
            DetailMsg::ToggleExpiryAll => {
                self.detail.expiry_all = !self.detail.expiry_all;
                Task::none()
            }
            DetailMsg::RunProbe(id) => {
                self.detail.probing = true;
                let rt = Arc::clone(&self.runtime);
                let tag = id.clone();
                Task::perform(
                    async move { (tag, rt.probe_channel(id).await) },
                    |(id, res)| Msg::Detail(DetailMsg::ProbeDone(id, res)),
                )
            }
            DetailMsg::ProbeDone(id, res) => {
                if self.detail_id.as_deref() != Some(id.as_str()) {
                    return Task::none();
                }
                self.detail.probing = false;
                match res {
                    Ok(report) => {
                        if report.ok {
                            self.toast(format!("测试连接通过 · {}ms", report.elapsed_ms), false);
                        } else {
                            let reason = report
                                .error
                                .as_deref()
                                .filter(|s| !s.is_empty())
                                .unwrap_or("请查看详情顶部诊断");
                            self.toast(format!("测试连接失败：{reason}"), true);
                        }
                        self.detail.probe = Some(report);
                    }
                    Err(e) => self.toast(format!("测试连接失败：{e}"), true),
                }
                Task::none()
            }
            DetailMsg::DismissProbe => {
                self.detail.probe = None;
                Task::none()
            }
            DetailMsg::SetCodexTab(tab) => {
                self.detail.codex_tab = tab;
                self.detail.plan_discard_armed = false;
                Task::none()
            }
            DetailMsg::SetCodexSpeed(idx) => {
                self.detail.codex_speed = idx;
                self.load_codex_advice()
            }
            DetailMsg::BeginSubEndEdit => {
                self.detail.codex_tab = crate::detail_state::CodexTab::Advice;
                self.detail.sub_end_editing = true;
                self.detail.sub_end_draft = self
                    .codex_profile
                    .sub_end_at
                    .map(local_date_string)
                    .unwrap_or_default();
                Task::none()
            }
            DetailMsg::SubEndDraft(v) => {
                self.detail.sub_end_draft = v;
                Task::none()
            }
            DetailMsg::CancelSubEndEdit => {
                self.detail.sub_end_editing = false;
                self.detail.sub_end_draft.clear();
                Task::none()
            }
            DetailMsg::SaveSubEnd(_) => self.save_sub_end(true),
            DetailMsg::ClearSubEnd(_) => self.save_sub_end(false),
            DetailMsg::ProfileSaved(res) => {
                let clearing = self.detail.sub_end_clearing;
                self.detail.sub_end_clearing = false;
                match res {
                    Ok(()) => {
                        self.toast(
                            if clearing {
                                "已清除订阅到期日"
                            } else {
                                "订阅到期日已保存"
                            },
                            false,
                        );
                        self.detail.sub_end_editing = false;
                        self.refresh_codex_subs();
                    }
                    Err(e) => self.toast(format!("保存订阅到期日失败：{e}"), true),
                }
                let rt = Arc::clone(&self.runtime);
                Task::perform(
                    async move { rt.codex_reset_profile_get().await },
                    |res| Msg::Detail(DetailMsg::ProfileLoaded(res)),
                )
            }
            DetailMsg::ProfileLoaded(res) => {
                match res {
                    Ok(profile) => {
                        self.codex_profile = profile;
                        self.detail.need_kind =
                            need_kind_or_patient(&self.codex_profile.need.kind);
                        self.detail.need_amount = self.codex_profile.need.amount_percent;
                        self.detail.need_at = self.codex_profile.need.at;
                        self.refresh_need_freshness(tokenscope_core::fetch::now_ts());
                        self.detail.need_saved = (
                            self.detail.need_kind.clone(),
                            self.detail.need_amount,
                            self.detail.need_at,
                        );
                        self.refresh_codex_subs();
                    }
                    Err(e) => self.codex_status = format!("读取 Codex 设置失败：{e}"),
                }
                self.load_codex_advice()
            }
            DetailMsg::NeedSaved(res) => {
                match res {
                    Ok(()) => {
                        self.detail.need_saved = (
                            self.detail.need_kind.clone(),
                            self.detail.need_amount,
                            self.detail.need_at,
                        );
                    }
                    Err(e) => {
                        self.detail.need_kind = self.detail.need_saved.0.clone();
                        self.detail.need_amount = self.detail.need_saved.1;
                        self.detail.need_at = self.detail.need_saved.2;
                        self.toast(format!("保存用量需求失败：{e}"), true);
                    }
                }
                self.load_codex_advice()
            }
            DetailMsg::SetCodexNeed(kind) => {
                self.detail.need_kind = kind.clone();
                if kind != "urgent" && kind != "soon" {
                    self.detail.need_amount = None;
                }
                self.detail.need_at = Some(tokenscope_core::fetch::now_ts());
                self.persist_need()
            }
            DetailMsg::SetCodexAmount(value) => {
                self.detail.need_amount = Some(value);
                self.detail.need_at = Some(tokenscope_core::fetch::now_ts());
                self.persist_need()
            }
            DetailMsg::TogglePlanForm => {
                if self.guard_dirty_plan("有未保存的计划修改，再点一次放弃或先保存") {
                    return Task::none();
                }
                self.detail.plan_discard_armed = false;
                self.detail.plan_open = !self.detail.plan_open;
                Task::none()
            }
            DetailMsg::PlanStart(v) => {
                self.detail.plan_draft.start = v;
                self.detail.plan_discard_armed = false;
                self.mark_plan_dirty();
                Task::none()
            }
            DetailMsg::PlanEnd(v) => {
                self.detail.plan_draft.end = v;
                self.detail.plan_discard_armed = false;
                self.mark_plan_dirty();
                Task::none()
            }
            DetailMsg::PlanRate(v) => {
                self.detail.plan_draft.rate = v;
                self.detail.plan_discard_armed = false;
                self.mark_plan_dirty();
                Task::none()
            }
            DetailMsg::PlanShortCapacity(v) => {
                self.detail.plan_draft.short_capacity = v;
                self.detail.plan_discard_armed = false;
                self.mark_plan_dirty();
                Task::none()
            }
            DetailMsg::PlanDeadline(v) => {
                self.detail.plan_draft.deadline = v;
                self.detail.plan_discard_armed = false;
                self.mark_plan_dirty();
                Task::none()
            }
            DetailMsg::TogglePlanWeeklyOnly => {
                self.detail.plan_draft.weekly_only = !self.detail.plan_draft.weekly_only;
                self.detail.plan_discard_armed = false;
                self.mark_plan_dirty();
                Task::none()
            }
            DetailMsg::RevertPlan => {
                if let Some(saved) = self.detail.plan_saved.clone() {
                    self.detail.plan_draft = saved;
                }
                self.detail.plan_dirty = false;
                self.detail.plan_discard_armed = false;
                self.detail.plan_rev = self.detail.plan_rev.wrapping_add(1);
                Task::none()
            }
            DetailMsg::SavePlan => {
                self.detail.plan_discard_armed = false;
                self.save_plan()
            }
            DetailMsg::PlanSaved(rev, saved_draft, res) => {
                match res {
                    Ok(()) => {
                        self.detail.plan_saved = Some(saved_draft);
                        if rev == self.detail.plan_rev {
                            self.detail.plan_prev_settings = None;
                        }
                        self.detail.plan_dirty = self
                            .detail
                            .plan_saved
                            .as_ref()
                            .is_some_and(|saved| saved != &self.detail.plan_draft);
                        self.toast("套餐用量计划已更新", false);
                    }
                    Err(e) => {
                        if rev == self.detail.plan_rev {
                            if let Some(prev) = self.detail.plan_prev_settings.take() {
                                self.detail.plan_settings = prev.clone();
                                self.set_plan_settings(prev);
                            }
                            self.detail.plan_dirty = true;
                        }
                        self.toast(format!("计划设置保存失败，可保留输入后重试：{e}"), true);
                    }
                }
                Task::none()
            }
            DetailMsg::GcLogin => {
                self.detail.gc_busy = true;
                let rt = Arc::clone(&self.runtime);
                Task::perform(
                    async move { rt.web_login("google-cloud").await },
                    |res| Msg::Detail(DetailMsg::GcLoginDone(res)),
                )
            }
            DetailMsg::GcLoginDone(res) => {
                self.detail.gc_busy = false;
                match res {
                    Ok(()) => {
                        self.toast("Google 赠金已连接，赠金记录已更新", false);
                        return self.update(Msg::RefreshNow);
                    }
                    Err(e) => self.toast(format!("Google 赠金连接失败：{e}"), true),
                }
                Task::none()
            }
            DetailMsg::GcDisconnect => {
                self.detail.gc_busy = true;
                let rt = Arc::clone(&self.runtime);
                Task::perform(
                    async move { rt.google_cloud_disconnect().await },
                    |res| Msg::Detail(DetailMsg::GcBusyDone(res)),
                )
            }
            DetailMsg::GcBusyDone(res) => {
                self.detail.gc_busy = false;
                match res {
                    Ok(()) => {
                        self.toast("已断开 Google Cloud 赠金连接", false);
                        return self.update(Msg::RefreshNow);
                    }
                    Err(e) => self.toast(format!("断开失败：{e}"), true),
                }
                Task::none()
            }
            DetailMsg::QoderLogin(id) => {
                self.detail.qoder_logging = true;
                let rt = Arc::clone(&self.runtime);
                Task::perform(
                    async move { rt.web_login(&id).await },
                    |res| Msg::Detail(DetailMsg::QoderLoginDone(res)),
                )
            }
            DetailMsg::QoderLoginDone(res) => {
                self.detail.qoder_logging = false;
                match res {
                    Ok(()) => self.update(Msg::RefreshNow),
                    Err(e) => {
                        self.toast(e, true);
                        Task::none()
                    }
                }
            }
            DetailMsg::ToggleAgGroup(group) => {
                if !self.detail.ag_open_groups.remove(&group) {
                    self.detail.ag_open_groups.insert(group);
                }
                Task::none()
            }
            DetailMsg::ToggleAgModels => {
                self.detail.ag_models_open = !self.detail.ag_models_open;
                Task::none()
            }
        }
    }
}
