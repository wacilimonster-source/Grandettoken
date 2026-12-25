//! 更新分派（自动按主题拆分的第 1 段；每段只接自己认识的 Msg，其余原样退回）。

use super::*;
use iced::Task;
use std::sync::Arc;
use std::time::Instant;

use crate::{DesktopApp, Msg, APP_VERSION};
use crate::ui::manage::ManageTab;
use crate::window_form::{PanelLayout, WindowForm};

impl DesktopApp {
    pub(super) fn update_part1(&mut self, msg: Msg) -> Result<Task<Msg>, Msg> {
        Ok(match msg {

            // ── 订阅：快照 ──
            Msg::Snapshot(snap) => {
                self.snapshot = snap;
                self.snapshot_rev = self.snapshot_rev.wrapping_add(1);
                self.cfg.checkin = self.runtime.get_config().checkin;
                self.refresh_codex_subs();
                if self.expiry_only {
                    let now = tokenscope_core::fetch::now_ts();
                    let summary =
                        crate::ui::home::metrics::summary(&self.snapshot.channels, now, 7);
                    let packages = self.quota_plan_events();
                    if !summary.has_confirmed && packages.is_empty() {
                        self.expiry_only = false;
                    }
                }
                self.commander_snap = self.commander.status();
                if let Some(tray) = self.tray.as_mut() {
                    let busy = (!self.gateway.busy.is_empty(), self.run.commander_busy.is_some());
                    tray.sync_from_snapshot(&self.snapshot.channels, self.snapshot.home.as_deref(), &self.cfg, &self.snapshot.services, &self.commander_snap, self.win.form, busy);
                }
                // 胶囊/紧凑条的宽度取决于当前文本（100.0% vs 9.5%），刷新后要重新 fit。
                let detail_task = self.on_snapshot_detail();
                let brief = if self.win.manage_open && self.manage_tab == ManageTab::Index {
                    self.load_sync_brief()
                } else {
                    Task::none()
                };
                if matches!(self.win.form, WindowForm::Pill | WindowForm::Compact) {
                    return Ok(Task::batch([self.fit_current_size(), detail_task, brief]));
                }
                Task::batch([detail_task, brief])
            }
            // ── 订阅：离散运行时事件 ──
            Msg::Runtime(ev) => self.handle_runtime_event(ev),
            Msg::Noop => Task::none(),
            Msg::Detail(dm) => self.handle_detail(dm),
            // ── 订阅：托盘 ──
            Msg::Tray(action) => match action {
                TrayAction::ToggleWindow => {
                    if !self.win.visible || (self.win.docked.is_some() && !self.win.dock_open) {
                        self.show_window()
                    } else {
                        // 面板可能已被 Win+D 最小化或系统隐藏；查真实窗口态后再决定隐藏还是唤回。
                        iced::window::get_latest().and_then(|id| {
                            iced::window::run_with_handle(id, |handle| {
                                if let raw_window_handle::RawWindowHandle::Win32(w) =
                                    handle.as_raw()
                                {
                                    crate::win32_wake::is_window_effectively_visible(w.hwnd.get())
                                } else {
                                    true
                                }
                            })
                            .map(Msg::ResolveTrayToggle)
                        })
                    }
                }
                TrayAction::ShowWindow => self.show_window(),
                TrayAction::ToggleForm => {
                    let next = if self.win.form == WindowForm::Pill {
                        WindowForm::Panel
                    } else {
                        WindowForm::Pill
                    };
                    let sw = self.update(Msg::SwitchForm(next));
                    if self.win.visible {
                        sw
                    } else {
                        Task::batch([self.show_window(), sw])
                    }
                }
                TrayAction::Refresh => self.update(Msg::RefreshNow),
                TrayAction::ToggleGateway => {
                    if !self.gateway.busy.is_empty() {
                        self.toast("本地模型网关切换中，请稍候", false);
                        Task::none()
                    } else if self.snapshot.services.gateway_running {
                        self.update(Msg::GatewayStop)
                    } else {
                        self.update(Msg::GatewayStart)
                    }
                }
                TrayAction::ToggleCommander => {
                    if self.run.commander_busy.is_some() {
                        self.toast("Gemini 本机代理切换中，请稍候", false);
                        Task::none()
                    } else if self.commander_snap.active {
                        self.update(Msg::CommanderStop)
                    } else {
                        self.update(Msg::CommanderStart)
                    }
                }
                TrayAction::Quit => self.update(Msg::Quit),
            },
            // ── 订阅：1s/30s 时基 ──
            Msg::ResizeTo(w, h) => {
                self.self_move_until = Instant::now() + Duration::from_millis(1500);
                // `iced::window::resize` 是纯副作用 Task（不产值），必须用 `.chain` 才会触发 ClampPosition。
                iced::window::get_latest()
                    .and_then(move |id| iced::window::resize::<Msg>(id, iced::Size::new(w, h)))
                    .chain(Task::done(Msg::ClampPosition))
            }
            Msg::ClampPosition => {
                if self.win.docked.is_some() {
                    return Ok(Task::none());
                }
                self.self_move_until = Instant::now() + Duration::from_millis(1500);
                iced::window::get_latest().and_then(|id| {
                    iced::window::run_with_handle(id, |handle| {
                        if let raw_window_handle::RawWindowHandle::Win32(w) = handle.as_raw() {
                            crate::win32::move_into_work_area(w.hwnd.get());
                        }
                    })
                    .map(|_| Msg::Noop)
                })
            }
            Msg::Tick => {
                if self.win.visible {
                    self.commander_snap = self.commander.status();
                }
                if let Some(tray) = self.tray.as_mut() {
                    let busy = (!self.gateway.busy.is_empty(), self.run.commander_busy.is_some());
                    tray.sync_from_snapshot(&self.snapshot.channels, self.snapshot.home.as_deref(), &self.cfg, &self.snapshot.services, &self.commander_snap, self.win.form, busy);
                }
                if self.win.form == WindowForm::Pill
                    && self.win.docked.is_none()
                    && Instant::now() >= self.pill_next
                {
                    let dwell = self.cfg.pill_dwell_sec.clamp(4, 86_400);
                    self.pill_index = self.pill_index.wrapping_add(1);
                    self.pill_next = Instant::now() + Duration::from_secs(dwell);
                    return Ok(self.fit_current_size());
                }
                let mut tasks = Vec::new();
                if let Some(ch) = self
                    .detail_id
                    .as_ref()
                    .and_then(|id| self.snapshot.channels.iter().find(|c| &c.id == id))
                    .cloned()
                {
                    let scope = crate::ui::detail::quota_plan_data::scope(&ch).unwrap_or_default();
                    if !scope.is_empty() {
                        let account = self
                            .detail
                            .plan_settings
                            .accounts
                            .get(&scope)
                            .cloned()
                            .unwrap_or_default();
                        tasks.push(self.sample_plan(&ch, scope, account));
                    }
                    tasks.push(self.on_tick_detail(&ch));
                }
                Task::batch(tasks)
            }
            Msg::ToastExpired(id) => {
                self.toast.expire(id);
                Task::none()
            }
            Msg::ShowToast { message, is_error } => {
                self.toast(message, is_error);
                Task::none()
            }
            Msg::CfgSaved { result, prev, gen } => match result {
                Ok(()) => Task::none(),
                Err(e) => {
                    // 只回滚到本次写入前的状态；期间有更新的保存成功则不覆盖它。
                    if self.cfg_gen == gen {
                        let hotkey = std::mem::take(&mut self.cfg.hotkey);
                        self.cfg = (*prev).clone();
                        self.cfg.hotkey = hotkey;
                        self.run.floor = format!("{:.0}", self.cfg.money_floor);
                    }
                    // 窗口形态/布局可能已经按乐观值切过，回滚配置后必须一起还原。
                    self.win.form = WindowForm::resolve(&self.cfg.form, self.cfg.compact_enabled);
                    self.win.layout = PanelLayout::parse(&self.cfg.panel_layout);
                    self.toast(format!("保存设置失败：{e}"), true);
                    self.reapply_window_state()
                }
            },
            Msg::StartupHotkeyResult(res) => {
                self.run.hotkey_pending = false;
                match res {
                    Ok(binding) => self.run.hotkey = Some(binding.active),
                    Err(e) => {
                        self.run.hotkey = e.active;
                        let msg = format!("全局快捷键注册失败：{}", e.message);
                        self.startup_note = match self.startup_note.take() {
                            Some(prev) => Some(format!("{prev}；{msg}")),
                            None => Some(msg.clone()),
                        };
                        self.toast(msg, true);
                    }
                }
                Task::none()
            }
            Msg::KeyEscape => self.escape(),
            Msg::KeyFocus(delta) => {
                if self.detail_id.is_some() || self.show_promo || self.show_update_card {
                    return Ok(Task::none());
                }
                if self.win.form == WindowForm::Panel
                    && (!self.win.manage_open || self.manage_tab == ManageTab::Index)
                {
                    self.move_focus(delta);
                }
                Task::none()
            }
            Msg::KeyActivate => self.activate_focus(),
            Msg::ShortcutForm(form) => {
                if self.win.manage_open {
                    return Ok(Task::none());
                }
                if form == WindowForm::Compact && !self.cfg.compact_enabled {
                    return Ok(Task::none());
                }
                self.update(Msg::SwitchForm(form))
            }
            Msg::CommanderCopy(text) => Task::perform(
                async move {
                    match arboard::Clipboard::new() {
                        Ok(mut cb) => cb
                            .set_text(text)
                            .map(|()| "配对码已复制".to_string())
                            .map_err(|e| format!("写剪贴板失败：{e}")),
                        Err(e) => Err(format!("打开剪贴板失败：{e}")),
                    }
                },
                |res: Result<String, String>| res.map_or_else(
                    |e| Msg::ShowToast {
                        message: e,
                        is_error: true,
                    },
                    |m| Msg::ShowToast {
                        message: m,
                        is_error: false,
                    },
                ),
            ),
            Msg::CommanderOpenUrl(url) => {
                if let Err(e) = open::that(&url) {
                    self.toast(format!("无法打开链接：{e}"), true);
                }
                Task::none()
            }
            Msg::Quit => {
                let maintenance = match self.runtime.begin_maintenance() {
                    Ok(maintenance) => maintenance,
                    Err(e) => {
                        self.toast(e, true);
                        return Ok(Task::none());
                    }
                };
                Task::perform(
                    async move {
                        tokio::time::timeout(Duration::from_secs(20), maintenance.prepare_exit())
                            .await
                            .map_err(|_| "等待停机超时，已取消退出，请稍后重试。".to_string())?
                    },
                    Msg::QuitReady,
                )
            }
            Msg::QuitReady(Ok(())) => {
                self.commander.stop();
                iced::exit()
            }
            Msg::QuitReady(Err(e)) => {
                self.toast(e, true);
                if self.win.visible {
                    Task::none()
                } else {
                    self.show_window()
                }
            }

            // ── 窗口与导航 ──
            Msg::DragWindow => iced::window::get_latest().and_then(iced::window::drag),
            Msg::TogglePin => {
                let pin = !self.cfg.always_on_top;
                let level = if pin {
                    iced::window::Level::AlwaysOnTop
                } else {
                    iced::window::Level::Normal
                };
                Task::batch([
                    self.save_cfg(move |c| c.always_on_top = pin),
                    iced::window::get_latest()
                        .and_then(move |id| iced::window::change_level(id, level)),
                ])
            }
            Msg::SwitchForm(form) => {
                self.win.switch_form(form, self.cfg.compact_enabled);
                let form_str = self.win.form.as_str().to_string();
                self.detail_id = None;
                self.show_promo = false;
                self.show_remote = false;
                Task::batch([
                    self.sync_window_size(),
                    self.save_cfg(move |c| c.form = form_str),
                ])
            }
            Msg::SetLayout(layout) => {
                self.win.layout = layout;
                let l_str = layout.as_str().to_string();
                Task::batch([
                    self.sync_window_size(),
                    self.save_cfg(move |c| c.panel_layout = l_str),
                ])
            }
            Msg::HideToTray => self.hide_to_tray(),
            Msg::ShowWindow => self.show_window(),
            Msg::ResolveTrayToggle(os_visible) => {
                if os_visible && self.win.visible {
                    self.hide_to_tray()
                } else {
                    self.show_window()
                }
            }
            Msg::WindowEvent(ev) => match ev {
                iced::window::Event::Moved(_) => {
                    if Instant::now() < self.self_move_until {
                        return Ok(Task::none());
                    }
                    self.win_move_pending = true;
                    self.win_move_gen += 1;
                    Task::none()
                }
                iced::window::Event::CloseRequested => self.hide_to_tray(),
                // 焦点离开本窗口后不再等待按键，避免回来时还停在「请按下组合键」。
                iced::window::Event::Unfocused => {
                    self.run.hotkey_recording = false;
                    Task::none()
                }
                _ => Task::none(),
            },
            Msg::WindowMoveSettled => {
                self.win_move_pending = false;
                self.dock_preview = None;
                iced::window::get_latest().and_then(move |id| {
                    iced::window::run_with_handle(id, move |handle| {
                        if let raw_window_handle::RawWindowHandle::Win32(w) = handle.as_raw() {
                            crate::win32::settle_window(w.hwnd.get())
                        } else {
                            None
                        }
                    })
                    .map(|res| match res {
                        Some((x, y)) => Msg::WindowMoved { x, y, commit: true },
                        None => Msg::Noop,
                    })
                })
            }
            Msg::WindowMoved { x, y, commit } => {
                if commit {
                    let save = self.save_cfg(move |c| {
                        c.win_x = Some(x);
                        c.win_y = Some(y);
                    });
                    // 停稳点可能已换屏：按新显示器工作区重算逻辑尺寸，再走 iced resize。
                    Task::batch([save, self.fit_current_size()])
                } else {
                    Task::none()
                }
            }
            Msg::OpenDetail(id) => self.open_detail(id),
            Msg::CloseDetail => {
                self.detail_id = None;
                Task::none()
            }
            Msg::OpenManage => {
                self.cfg.checkin = self.runtime.get_config().checkin;
                self.manage_focus = None;
                self.update(Msg::OpenManageTab(ManageTab::Index))
            }
            Msg::OpenManageTab(tab) => {
                let return_home = !self.win.manage_open && tab == ManageTab::Checkin;
                self.detail_id = None;
                self.show_promo = false;
                self.show_update_card = false;
                let was_non_panel = self.win.form != WindowForm::Panel;
                if was_non_panel {
                    self.win.switch_form(WindowForm::Panel, self.cfg.compact_enabled);
                }
                self.show_remote = false;
                self.win.manage_open = true;
                let sel = self.update(Msg::SelectManageTab(tab));
                self.manage_return_home = return_home;
                if self.win.docked.is_some() && !self.win.dock_open {
                    Task::batch([self.update(Msg::DockExpand(self.dock_hover_gen)), sel])
                } else if was_non_panel {
                    Task::batch([self.sync_window_size(), sel])
                } else {
                    sel
                }
            }
            Msg::OpenManageChannel(id) => self.open_manage_channel(id),
            Msg::OpenVaultForChannel(id) => self.open_vault_for_channel(id),
            Msg::CloseManage => {
                self.conceal_manage_secrets_and_drafts();
                self.win.manage_open = false;
                self.manage_return_home = false;
                Task::none()
            }
            Msg::SelectManageTab(tab) => {
                self.conceal_manage_secrets_and_drafts();
                self.manage_tab = tab;
                self.manage_return_home = false;
                if tab == ManageTab::Index {
                    self.load_sync_brief()
                } else if tab == ManageTab::Vault {
                    Task::batch([
                        self.update(Msg::LoadVault),
                        self.load_cached_vault_models(),
                        self.load_gateway(),
                    ])
                } else if tab == ManageTab::Channels {
                    Task::batch([self.update(Msg::LoadVault), self.load_key_meta()])
                } else if tab == ManageTab::Checkin {
                    self.load_checkin_center()
                } else if tab == ManageTab::Gateway {
                    Task::batch([self.update(Msg::LoadVault), self.load_gateway()])
                } else if tab == ManageTab::About {
                    self.load_diag_info()
                } else if tab == ManageTab::Sync {
                    // 默认保持同步码遮罩（P2-0），仅在用户点击「显示同步码」时展开。
                    self.sync.code_hidden = true;
                    self.load_sync()
                } else if tab == ManageTab::Commander {
                    self.commander_snap = self.commander.status();
                    Task::none()
                } else {
                    Task::none()
                }
            }
            Msg::ToggleExpiryFilter => {
                self.expiry_only = !self.expiry_only;
                Task::none()
            }

            // ── 首页取数 ──
            Msg::RefreshNow => {
                if self.refreshing {
                    return Ok(Task::none());
                }
                self.refreshing = true;
                let rt = Arc::clone(&self.runtime);
                Task::perform(
                    async move {
                        let _ = rt.refresh_now(APP_VERSION).await;
                    },
                    |_| Msg::RefreshDone,
                )
            }
            Msg::RefreshDone => {
                self.refreshing = false;
                self.refresh_flash = true;
                self.refresh_gen += 1;
                let failed = self
                    .snapshot
                    .channels
                    .iter()
                    .filter(|c| c.has_key && !c.hidden && !c.valid)
                    .count();
                if failed > 0 {
                    self.toast(format!("{failed} 个渠道暂时无法更新"), true);
                } else {
                    self.toast("已更新 · 刚刚", false);
                }
                Task::none()
            }
            other => return Err(other),
        })
    }
}
