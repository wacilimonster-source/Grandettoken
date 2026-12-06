//! 贴边吸附、胶囊速览与基础窗口杂项消息分派（从 `update_part2.rs` 拆出，保证单文件 ≤480 行）。

use std::time::{Duration, Instant};

use iced::Task;

use crate::window_form::WindowForm;
use crate::{DesktopApp, Msg};

impl DesktopApp {
    pub(super) fn update_dock(&mut self, msg: Msg) -> Result<Task<Msg>, Msg> {
        Ok(match msg {
            Msg::ClearRefreshFlash(gen) => {
                if self.refresh_gen == gen {
                    self.refresh_flash = false;
                }
                Task::none()
            }
            Msg::TrimWorkingSet => {
                crate::win32::trim_working_set();
                Task::none()
            }
            Msg::DismissBanner => {
                self.banner_dismissed = true;
                Task::none()
            }
            Msg::ToggleFoldGroup => {
                self.fold_open = !self.fold_open;
                Task::none()
            }
            Msg::TogglePillPeek => {
                if self.win.form != WindowForm::Pill
                    || !self.cfg.peek_on_click
                    || self.win.docked.is_some()
                {
                    return Ok(Task::none());
                }
                self.win.peek_open = !self.win.peek_open;
                if self.win.peek_open {
                    self.pill_peek_gen += 1;
                }
                self.sync_window_size()
            }
            Msg::ClosePillPeek(gen) => {
                if self.pill_peek_gen == gen && self.win.peek_open {
                    self.win.peek_open = false;
                    return Ok(self.sync_window_size());
                }
                Task::none()
            }
            Msg::DockHover(on) => {
                if on {
                    // 重新移入立刻取消待收回计时。
                    if self.dock_collapse_pending {
                        self.dock_collapse_pending = false;
                        self.dock_collapse_gen += 1;
                    }
                    if self.win.docked.is_some()
                        && !self.win.dock_open
                        && !self.dock_hover_pending
                    {
                        self.dock_hover_pending = true;
                        self.dock_hover_gen += 1;
                    }
                } else {
                    if self.dock_hover_pending {
                        self.dock_hover_pending = false;
                        self.dock_hover_gen += 1;
                    }
                    let overlay_open = self.win.manage_open
                        || self.detail_id.is_some()
                        || self.show_promo
                        || self.show_update_card;
                    if self.win.docked.is_some()
                        && self.win.dock_open
                        && !overlay_open
                        && Instant::now() >= self.dock_ignore_exit_until
                        && !self.dock_collapse_pending
                    {
                        // 移出后延迟 1000ms 收回，避免手抖或移向子控件瞬间抽走窗口。
                        self.dock_collapse_pending = true;
                        self.dock_collapse_gen += 1;
                    }
                }
                Task::none()
            }
            Msg::DockExpand(gen) => {
                if gen == self.dock_hover_gen && self.win.docked.is_some() && !self.win.dock_open {
                    self.dock_hover_pending = false;
                    self.dock_collapse_pending = false;
                    self.dock_collapse_gen += 1;
                    self.win.dock_open = true;
                    self.dock_ignore_exit_until = Instant::now() + Duration::from_millis(600);
                    self.self_move_until = Instant::now() + Duration::from_millis(1200);
                    return Ok(self.sync_window_size());
                }
                Task::none()
            }
            Msg::DockCollapseDeferred(gen) => {
                if gen != self.dock_collapse_gen || !self.dock_collapse_pending {
                    return Ok(Task::none());
                }
                self.dock_collapse_pending = false;
                let overlay_open = self.win.manage_open
                    || self.detail_id.is_some()
                    || self.show_promo
                    || self.show_update_card;
                if self.win.docked.is_some() && self.win.dock_open && !overlay_open {
                    return Ok(self.update(Msg::DockCollapse));
                }
                Task::none()
            }
            Msg::DockCollapse => {
                if self.win.docked.is_some() {
                    self.win.dock_open = false;
                    self.dock_hover_pending = false;
                    self.dock_hover_gen += 1;
                    self.dock_collapse_pending = false;
                    self.dock_collapse_gen += 1;
                    self.self_move_until = Instant::now() + Duration::from_millis(1200);
                    return Ok(self.sync_window_size());
                }
                Task::none()
            }
            Msg::DockPreview(side) => {
                self.dock_preview = side;
                Task::none()
            }
            Msg::DockSnap(side) => {
                self.win.docked = Some(side);
                self.win.dock_open = false;
                self.dock_preview = None;
                self.dock_hover_pending = false;
                self.dock_hover_gen += 1;
                self.dock_collapse_pending = false;
                self.dock_collapse_gen += 1;
                self.self_move_until = Instant::now() + Duration::from_millis(1500);
                Task::batch([self.sync_window_size(), Self::set_topmost(true)])
            }
            Msg::DockUndock => {
                let top = self.cfg.always_on_top;
                self.win.docked = None;
                self.win.dock_open = false;
                self.dock_preview = None;
                self.dock_hover_pending = false;
                self.dock_hover_gen += 1;
                self.dock_collapse_pending = false;
                self.dock_collapse_gen += 1;
                self.self_move_until = Instant::now() + Duration::from_millis(1500);
                Task::batch([self.sync_window_size(), Self::set_topmost(top)])
            }
            other => return Err(other),
        })
    }
}
