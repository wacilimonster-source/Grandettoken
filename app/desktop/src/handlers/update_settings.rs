//! 设置项消息分派（从 `update_part2` 拆出）。

use std::sync::Arc;

use iced::Task;

use crate::window_form::WindowForm;
use crate::{DesktopApp, Msg};

impl DesktopApp {
    pub(super) fn update_settings(&mut self, msg: Msg) -> Result<Task<Msg>, Msg> {
        Ok(match msg {
            Msg::ToggleAutoUpdate => {
                let on = !self.cfg.auto_check_update;
                self.save_cfg(move |c| c.auto_check_update = on)
            }
            Msg::ToggleNotifyCrit => {
                let on = !self.cfg.notify_on_crit;
                self.save_cfg(move |c| c.notify_on_crit = on)
            }
            Msg::ToggleAlertPulse => {
                let on = !self.cfg.alert_pulse;
                self.save_cfg(move |c| c.alert_pulse = on)
            }
            Msg::ToggleFoldedChannel(id) => {
                let prev = self.folded.clone();
                if let Some(pos) = self.folded.iter().position(|x| x == &id) {
                    self.folded.remove(pos);
                } else {
                    self.folded.push(id);
                }
                let raw = serde_json::to_string(&self.folded).unwrap_or_else(|_| "[]".into());
                let rt = Arc::clone(&self.runtime);
                Task::perform(
                    async move { rt.set_ui_setting("panel-folded-channels".into(), raw).await },
                    move |result| Msg::FoldedSaved {
                        result,
                        prev: prev.clone(),
                    },
                )
            }
            Msg::FoldedSaved { result, prev } => {
                if let Err(e) = result {
                    self.folded = prev;
                    self.toast(format!("保存折叠状态失败：{e}"), true);
                }
                Task::none()
            }
            Msg::ToggleCompactEnabled => {
                let on = !self.cfg.compact_enabled;
                let mut task = self.save_cfg(move |c| c.compact_enabled = on);
                if !on && self.win.form == WindowForm::Compact {
                    task = Task::batch([task, self.update(Msg::SwitchForm(WindowForm::Panel))]);
                }
                task
            }
            Msg::ToggleCommanderAutostart => {
                let on = !self.cfg.commander_autostart;
                self.save_cfg(move |c| c.commander_autostart = on)
            }
            Msg::ToggleCheckinNotify => {
                let on = !self.cfg.checkin_notify;
                self.save_cfg(move |c| c.checkin_notify = on)
            }
            Msg::ToggleSound => {
                let on = !self.cfg.sound_on;
                if on {
                    crate::notify::play_chime(true);
                }
                self.save_cfg(move |c| c.sound_on = on)
            }
            Msg::ToggleTextTone => {
                let on = !self.cfg.text_tone;
                self.save_cfg(move |c| c.text_tone = on)
            }
            Msg::ToggleShowUsed => {
                let on = !self.cfg.show_used;
                self.save_cfg(move |c| c.show_used = on)
            }
            Msg::ToggleTrayNumber => {
                let on = !self.cfg.tray_show_number;
                self.save_cfg(move |c| c.tray_show_number = on)
            }
            Msg::ToggleDock => {
                let on = !self.cfg.dock_enabled;
                let task = self.save_cfg(move |c| c.dock_enabled = on);
                if !on && self.win.docked.is_some() {
                    // 关闭吸附时立即解除，窗口恢复普通形态。
                    return Ok(Task::batch([task, self.update(Msg::DockUndock)]));
                }
                task
            }
            Msg::TogglePeek => {
                let on = !self.cfg.peek_on_click;
                self.save_cfg(move |c| c.peek_on_click = on)
            }
            Msg::TogglePillChannel(id) => {
                let mut ids = crate::ui::manage::display::expand_pill_selection(
                    &self.cfg.pill_channels,
                    &self.snapshot.channels,
                );
                if ids.iter().any(|x| x == &id) {
                    ids.retain(|x| x != &id);
                } else {
                    ids.push(id);
                }
                self.pill_index = 0;
                self.save_cfg(move |c| c.pill_channels = ids)
            }
            Msg::ToggleMinimaxWriteback => {
                let on = !self.cfg.minimax_writeback;
                self.save_cfg(move |c| c.minimax_writeback = on)
            }
            Msg::SetSort(sort) => self.save_cfg_and_refresh(move |c| c.sort = sort),
            Msg::SetWarnPercent(v) => {
                self.save_cfg_and_refresh(move |c| c.warn_percent = v)
            }
            Msg::SetCritPercent(v) => {
                self.save_cfg_and_refresh(move |c| c.crit_percent = v)
            }
            Msg::SetMoneyFloor(v) => {
                self.save_cfg_and_refresh(move |c| c.money_floor = v)
            }
            Msg::SetActiveInterval(v) => {
                self.save_cfg(move |c| c.active_interval_sec = v)
            }
            Msg::SetIdleInterval(v) => self.save_cfg(move |c| c.idle_interval_sec = v),
            Msg::SetBackoffInterval(v) => {
                self.save_cfg(move |c| c.backoff_interval_sec = v)
            }
            Msg::SetPillDwell(v) => self.save_cfg(move |c| c.pill_dwell_sec = v),
            other => return Err(other),
        })
    }
}
