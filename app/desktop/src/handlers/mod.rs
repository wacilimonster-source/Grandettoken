//! MVU 消息处理：配置写入统一走「备份 → 乐观更新 → 落库 → 失败回滚 + Toast」。

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use iced::Task;
use tokenscope_core::config::Config;
use tokenscope_runtime::RuntimeEvent;

use crate::tray::TrayAction;
use crate::ui::manage::ManageTab;
use crate::window_form::{PanelLayout, WindowForm};
use crate::{DesktopApp, Msg, APP_VERSION};

mod channels_admin;
mod channels_claim;
pub(crate) mod checkin_center;
mod detail;
mod detail_codex;
mod detail_plan;
mod gateway_admin;
pub(crate) mod gateway_helpers;
pub(crate) mod hotkey_admin;
mod remote_links;
mod run_admin;
pub(crate) mod sync_admin;
pub(crate) mod vault_admin;
mod vault_models;
mod update_dock;
mod update_overlay;
mod update_part1;
mod update_part2;
mod update_part3;
mod update_part4;
mod update_sync;
mod update_settings;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FocusTarget {
    Channel(String),
    FoldGroup,
}

impl DesktopApp {
    /// 乐观更新内存配置并在后台落库；失败时由 `CfgSaved` 回滚到 `prev` 并弹错。
    pub fn save_cfg(
        &mut self,
        mutate: impl FnOnce(&mut Config) + Send + 'static,
    ) -> Task<Msg> {
        self.save_cfg_opts(mutate, false)
    }

    pub fn save_cfg_and_refresh(
        &mut self,
        mutate: impl FnOnce(&mut Config) + Send + 'static,
    ) -> Task<Msg> {
        self.save_cfg_opts(mutate, true)
    }

    fn save_cfg_opts(
        &mut self,
        mutate: impl FnOnce(&mut Config) + Send + 'static,
        refresh: bool,
    ) -> Task<Msg> {
        let prev = Arc::new(self.cfg.clone());
        let mut next = self.cfg.clone();
        mutate(&mut next);
        self.cfg = next.clone();
        self.cfg_gen += 1;
        let gen = self.cfg_gen;
        let rt = Arc::clone(&self.runtime);
        Task::perform(
            async move {
                let res = rt.set_config(next).await.map(|_| ());
                if res.is_ok() && refresh {
                    rt.fetcher.invalidate();
                    let _ = rt.refresh_now(APP_VERSION).await;
                }
                res
            },
            move |result| Msg::CfgSaved {
                result,
                prev: prev.clone(),
                gen,
            },
        )
    }

    pub(super) fn toast(&mut self, message: impl Into<String>, is_error: bool) {
        self.toast.push(message, is_error);
    }

    pub fn show_window(&mut self) -> Task<Msg> {
        let was_hidden = !self.win.visible;
        self.win.visible = true;
        self.visible_flag.store(true, Ordering::Relaxed);
        // 托盘驻留期间数据可能已过期：唤回时按陈旧阈值补一轮刷新。
        self.runtime
            .refresh_if_stale(self.cfg.stale_after_sec.max(60), APP_VERSION.to_string());
        let reveal = self.apply_visibility(true, was_hidden);
        if self.win.docked.is_some() && !self.win.dock_open {
            self.dock_hover_pending = false;
            self.dock_hover_gen += 1;
            self.dock_collapse_pending = false;
            self.dock_collapse_gen += 1;
            self.win.dock_open = true;
            self.dock_ignore_exit_until = std::time::Instant::now() + Duration::from_millis(600);
            return Task::batch([self.sync_window_size(), reveal]);
        }
        reveal
    }

    pub fn hide_to_tray(&mut self) -> Task<Msg> {
        self.win.visible = false;
        self.visible_flag.store(false, Ordering::Relaxed);
        self.apply_visibility(false, false)
    }

    pub(crate) fn apply_visibility(&self, visible: bool, was_hidden: bool) -> Task<Msg> {
        use iced::window::{self, Mode};

        let desired = Arc::clone(&self.visible_flag);
        let always_on_top = self.cfg.always_on_top || self.win.docked.is_some();
        window::get_latest().and_then(move |id| {
            if desired.load(Ordering::Relaxed) != visible {
                return Task::none();
            }
            if !visible {
                return window::change_mode(id, Mode::Hidden);
            }
            let desired = Arc::clone(&desired);
            window::change_mode(id, Mode::Windowed).chain(
                window::run_with_handle(id, move |handle| {
                    if !desired.load(Ordering::Relaxed) {
                        return;
                    }
                    if let raw_window_handle::RawWindowHandle::Win32(w) = handle.as_raw() {
                        crate::win32::finish_window_reveal(w.hwnd.get(), was_hidden, always_on_top);
                    }
                })
                .discard(),
            )
        })
    }

    /// 离开密钥箱或切换行时收起明文，连同自动隐藏计时一起失效。
    pub(super) fn conceal_vault_secret(&mut self) {
        self.vault_revealed = None;
        self.vault_reveal_until = None;
        self.vault_reveal_gen += 1;
    }

    /// 切页、关设置或 Esc 退栈时统一收回渠道/密钥箱/模型/网关/同步明文与临时确认态（对齐原版 `app-manage.js`）。
    pub(super) fn conceal_manage_secrets_and_drafts(&mut self) {
        self.conceal_vault_secret();
        self.conceal_channel_key();
        self.channel_form.delete_confirm = None;
        self.channel_form.custom_delete_confirm = None;
        self.channel_form.ref_picker = None;
        self.vault_delete_pending = None;
        self.vault_clear_editor();
        self.run.clear_confirm = false;
        self.run.hotkey_recording = false;
        self.vault_models.detail = None;
        self.gateway.conceal_secret();
        self.gateway.rotate_confirm = false;
        self.gateway.unpublish_confirm = None;
        self.gateway.clear_usage_confirm = false;
        self.sync.code_hidden = true;
        self.sync.join_code.clear();
        self.sync.compare_code.clear();
        self.sync.compare_result.clear();
        self.sync.restore_code.clear();
        self.sync.restore_confirm = None;
        self.sync.disconnect_confirm = false;
        self.sync.forget_confirm = None;
        self.sync.rotate_confirm = false;
        self.sync.create_confirm = false;
    }

    pub fn update(&mut self, msg: Msg) -> Task<Msg> {
        let msg = match self.update_dock(msg) {
            Ok(t) => return t,
            Err(m) => m,
        };
        let msg = match self.update_overlay(msg) {
            Ok(t) => return t,
            Err(m) => m,
        };
        let msg = match self.update_part1(msg) {
            Ok(t) => return t,
            Err(m) => m,
        };
        let msg = match self.update_part2(msg) {
            Ok(t) => return t,
            Err(m) => m,
        };
        let msg = match self.update_part3(msg) {
            Ok(t) => return t,
            Err(m) => m,
        };
        let msg = match self.update_part4(msg) {
            Ok(t) => return t,
            Err(m) => m,
        };
        let msg = match self.update_sync(msg) {
            Ok(t) => return t,
            Err(m) => m,
        };
        let msg = match self.update_remote_links(msg) {
            Ok(t) => return t,
            Err(m) => m,
        };
        let msg = match self.update_settings(msg) {
            Ok(t) => return t,
            Err(m) => m,
        };
        // 所有 Msg 都应被某一分段接住；走到这里说明漏了分派，必须显式暴露。
        debug_assert!(false, "未处理的 UI 消息");
        self.toast("内部错误：有一条界面消息没有被处理", true);
        let _ = msg;
        Task::none()
    }

    /// 与 `ui/home/mod.rs::channel_list` 使用同一份筛选、排序与折叠组头，
    /// 保证键盘高亮、Enter/Space 与画面顺序完全一致。
    pub(crate) fn visible_focus_targets(&self) -> Vec<FocusTarget> {
        let now = tokenscope_core::fetch::now_ts();
        let plan_events = self.quota_plan_events();
        let ordered = crate::ui::home::ordered_channels(
            &self.snapshot.channels,
            self.snapshot.home.as_deref(),
            &plan_events,
            self.expiry_only,
            now,
        );
        if self.win.layout == PanelLayout::Single && !self.folded.is_empty() {
            let (folded, normal): (Vec<_>, Vec<_>) = ordered
                .into_iter()
                .partition(|c| self.folded.iter().any(|f| f == &c.id));
            if !folded.is_empty() {
                let mut targets: Vec<FocusTarget> = normal
                    .into_iter()
                    .map(|c| FocusTarget::Channel(c.id.clone()))
                    .collect();
                targets.push(FocusTarget::FoldGroup);
                if self.fold_open {
                    targets.extend(folded.into_iter().map(|c| FocusTarget::Channel(c.id.clone())));
                }
                return targets;
            }
            return normal
                .into_iter()
                .map(|c| FocusTarget::Channel(c.id.clone()))
                .collect();
        }
        ordered
            .into_iter()
            .map(|c| FocusTarget::Channel(c.id.clone()))
            .collect()
    }

    #[allow(dead_code)]
    pub(crate) fn visible_channel_ids(&self) -> Vec<String> {
        self.visible_focus_targets()
            .into_iter()
            .filter_map(|t| match t {
                FocusTarget::Channel(id) => Some(id),
                FocusTarget::FoldGroup => None,
            })
            .collect()
    }

    fn focused_target(&self) -> Option<FocusTarget> {
        let idx = self.focus_index?;
        let targets = self.visible_focus_targets();
        if targets.is_empty() {
            return None;
        }
        targets.get(idx.min(targets.len() - 1)).cloned()
    }

    fn move_focus(&mut self, delta: i32) {
        if self.win.manage_open && self.manage_tab == ManageTab::Index {
            let len = crate::ui::manage::helpers::INDEX_TABS.len();
            let next = match self.manage_focus {
                None if delta >= 0 => 0,
                None => len - 1,
                Some(cur) => (cur as i32 + delta).clamp(0, len as i32 - 1) as usize,
            };
            self.manage_focus = Some(next);
            return;
        }
        let len = self.visible_focus_targets().len();
        if len == 0 {
            self.focus_index = None;
            return;
        }
        let next = match self.focus_index {
            None if delta >= 0 => 0,
            None => len - 1,
            Some(cur) => (cur as i32 + delta).clamp(0, len as i32 - 1) as usize,
        };
        self.focus_index = Some(next);
    }

    pub(super) fn activate_focus(&mut self) -> Task<Msg> {
        if self.show_remote || self.detail_id.is_some() || self.show_promo || self.show_update_card {
            return Task::none();
        }
        if self.win.manage_open && self.manage_tab == ManageTab::Index {
            let idx = self.manage_focus.unwrap_or(0);
            if let Some(&tab) = crate::ui::manage::helpers::INDEX_TABS.get(idx) {
                return self.update(Msg::SelectManageTab(tab));
            }
            return Task::none();
        }
        if !self.win.manage_open && self.win.form == WindowForm::Panel {
            match self.focused_target() {
                Some(FocusTarget::Channel(id)) => return self.update(Msg::OpenDetail(id)),
                Some(FocusTarget::FoldGroup) => return self.update(Msg::ToggleFoldGroup),
                None => {}
            }
        }
        Task::none()
    }

    /// 与原版一致的 Esc 逐层退栈：优惠 → 详情 → 模型弹层 → 更新卡 → 设置子页 →
    /// 设置索引 → 关闭设置 → 吸附收回 → 形态退回。
    fn escape(&mut self) -> Task<Msg> {
        if self.show_remote {
            if self.remote.renaming.is_some() {
                self.remote.renaming = None;
            } else {
                self.show_remote = false;
            }
            return Task::none();
        }
        if self.show_promo {
            self.show_promo = false;
            return Task::none();
        }
        if self.show_update_card {
            self.show_update_card = false;
            return Task::none();
        }
        if self.detail_id.is_some() {
            self.detail_id = None;
            return Task::none();
        }
        if self.win.manage_open
            && self.manage_tab == ManageTab::Vault
            && self.vault_models.detail.is_some()
        {
            self.vault_models.detail = None;
            return Task::none();
        }
        if self.win.manage_open && self.manage_tab != ManageTab::Index {
            self.conceal_manage_secrets_and_drafts();
            self.manage_tab = ManageTab::Index;
            return Task::none();
        }
        if self.win.manage_open {
            self.conceal_manage_secrets_and_drafts();
            self.win.manage_open = false;
            return Task::none();
        }
        if self.win.docked.is_some() && self.win.dock_open {
            self.win.dock_open = false;
            self.dock_collapse_pending = false;
            self.dock_collapse_gen += 1;
            return self.sync_window_size();
        }
        match self.win.form {
            WindowForm::Compact => self.update(Msg::SwitchForm(WindowForm::Panel)),
            WindowForm::Pill => self.update(Msg::SwitchForm(if self.cfg.compact_enabled {
                WindowForm::Compact
            } else {
                WindowForm::Panel
            })),
            WindowForm::Panel => self.update(Msg::SwitchForm(WindowForm::Pill)),
        }
    }

    fn reapply_window_state(&mut self) -> Task<Msg> {
        let pin = self.cfg.always_on_top;
        let level = if pin {
            iced::window::Level::AlwaysOnTop
        } else {
            iced::window::Level::Normal
        };
        Task::batch([
            iced::window::get_latest().and_then(move |id| iced::window::change_level(id, level)),
            self.sync_window_size(),
        ])
    }

    fn handle_runtime_event(&mut self, ev: RuntimeEvent) -> Task<Msg> {
        match ev {
            RuntimeEvent::Toast { message, is_error } => {
                self.toast(message, is_error);
            }
            RuntimeEvent::CheckinClaimed { name, credits, .. } => {
                self.cfg.checkin = self.runtime.get_config().checkin;
                let extra = credits
                    .map(|c| format!(" +{c:.0} 积分"))
                    .unwrap_or_default();
                self.toast(format!("{name} 签到成功{extra}"), false);
                if let Some(id) = self.detail_id.as_deref() {
                    self.detail.checkin_state = self.runtime.checkin_state_of(id);
                }
            }
            RuntimeEvent::CheckinAlert { name, message, .. } => {
                self.toast(format!("{name}：{message}"), true);
                if self.cfg.checkin_notify {
                    crate::notify::checkin_alert(&name, &message, false);
                }
            }
            RuntimeEvent::CritAlert { name, body, .. } => {
                if self.cfg.notify_on_crit {
                    self.toast(format!("{name}：{body}"), true);
                    crate::notify::checkin_alert(&name, &body, self.cfg.sound_on);
                }
            }
            RuntimeEvent::WebLoginFinished {
                provider,
                ok,
                cancelled,
                detail,
                ..
            } => {
                self.channel_form.web_logging.remove(&provider);
                if !cancelled {
                    let msg = if ok {
                        format!("{provider} 网页登录成功")
                    } else {
                        format!("{provider} 网页登录失败：{}", detail.unwrap_or_default())
                    };
                    self.toast(msg, !ok);
                }
            }
            RuntimeEvent::GoogleCloudResult {
                ok,
                interactive,
                error,
            } => {
                if interactive && !ok {
                    self.toast(
                        format!("Google Cloud 抓取失败：{}", error.unwrap_or_default()),
                        true,
                    );
                }
            }
            RuntimeEvent::UpdateProgress { received, total } => {
                if self.update_phase == crate::overlay_state::UpdatePhase::Downloading {
                    self.update_progress = Some((received, total));
                    self.update_msg = crate::overlay_state::update_progress_text(
                        self.update_phase,
                        self.update_progress,
                    );
                }
            }
            RuntimeEvent::CheckinUpdated => {
                self.cfg.checkin = self.runtime.get_config().checkin;
                if let Some(id) = self.detail_id.as_deref() {
                    self.detail.checkin_state = self.runtime.checkin_state_of(id);
                }
                if self.win.manage_open && self.manage_tab == ManageTab::Checkin {
                    return self.load_checkin_center();
                }
            }
            RuntimeEvent::CheckinActivity { name, can_claim, .. } => {
                self.cfg.checkin = self.runtime.get_config().checkin;
                self.toast(
                    if can_claim {
                        format!("{name} 有可领取奖励")
                    } else {
                        format!("{name} 签到状态待处理")
                    },
                    false,
                );
            }
            RuntimeEvent::RemoteLinksUpdated => {
                self.remote.links = self.runtime.cached_remote_links();
            }
            RuntimeEvent::ServiceStatusChanged | RuntimeEvent::SnapshotUpdated => {}
        }
        Task::none()
    }
}
