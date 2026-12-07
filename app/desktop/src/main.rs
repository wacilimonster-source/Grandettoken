#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod app_sizes;
mod autostart;
mod detail_state;
mod gateway_state;
mod handlers;
mod hotkey;
mod hotkey_record;
mod icons;
mod logos;
mod msg;
mod notify;
mod overlay_state;
mod run_state;
mod subscriptions;
mod sync_state;
mod theme;
mod toast;
mod tray;
mod ui;
mod vault_models_state;
mod win32;
mod win32_wake;
mod window_form;

use std::sync::atomic::Ordering;

use iced::widget::{column, container, stack, Space};
use iced::{Element, Length};
use tokenscope_core::config::Config;

pub use app::DesktopApp;
use crate::msg::Msg;
use crate::theme::{scale_of, surface_style};

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

impl DesktopApp {
    pub(crate) fn footer_active(&self) -> ui::home::footer::FooterActive {
        use ui::home::footer::FooterActive;
        use ui::manage::ManageTab;
        if self.show_promo {
            FooterActive::Promo
        } else if self.win.manage_open {
            match self.manage_tab {
                ManageTab::Commander => FooterActive::Commander,
                ManageTab::Gateway => FooterActive::Gateway,
                _ => FooterActive::Settings,
            }
        } else {
            FooterActive::Home
        }
    }

    fn panel_ctx(&self, t: theme::Tokens, u: f32) -> ui::home::PanelCtx<'_> {
        ui::home::PanelCtx {
            t,
            u,
            cfg: &self.cfg,
            home: self.snapshot.home.as_deref(),
            channels: &self.snapshot.channels,
            remote_links: &self.remote_links,
            services: &self.snapshot.services,
            commander: &self.commander_snap,
            footer_active: self.footer_active(),
            layout: self.win.layout,
            expiry_only: self.expiry_only,
            folded: &self.folded,
            fold_open: self.fold_open,
            focus: self.focus_index,
            now: tokenscope_core::fetch::now_ts(),
            refreshing: self.refreshing,
            refresh_flash: self.refresh_flash,
            update_version: self
                .update
                .as_ref()
                .filter(|u| u.available)
                .map(|u| u.version.as_str()),
            update_phase: self.update_phase,
            update_progress: self.update_progress,
            promo_new: self.promo_new(),
            promo_failed: self.promo_failed,
            plan_events: self.quota_plan_events(),
        }
    }

    fn home_view(&self, t: theme::Tokens, u: f32) -> Element<'_, Msg> {
        ui::home::panel(self.panel_ctx(t, u))
    }

    fn panel_shell<'a>(
        &'a self,
        t: theme::Tokens,
        u: f32,
        body: Element<'a, Msg>,
    ) -> Element<'a, Msg> {
        ui::home::panel_shell(self.panel_ctx(t, u), body)
    }

    fn body_view(&self) -> Element<'_, Msg> {
        let t = theme::DARK;
        let u = scale_of(&self.cfg.font_scale);

        if self.show_remote {
            let body = ui::overlays_remote::view(
                t,
                u,
                ui::overlays_remote::RemoteViewCtx {
                    snap: &self.remote_links,
                    pulling: self.remote_pulling,
                    filter: self.remote_filter,
                    show_self: self.remote_show_self,
                },
            );
            return self.panel_shell(t, u, body);
        }
        if self.show_promo {
            let body = ui::overlays::promo(
                t,
                u,
                ui::overlays::PromoViewCtx {
                    body: &self.promo_text,
                    items: &self.promo_items,
                    refreshing: self.promo_refreshing,
                    failed: self.promo_failed,
                    query: &self.promo_query,
                    shown: self.promo_shown,
                    expanded: &self.promo_expanded,
                },
            );
            return self.panel_shell(t, u, body);
        }
        match self.win.active_surface() {
            "dock_strip" => ui::home::dock::strip(
                t,
                &self.snapshot.channels,
                self.snapshot.home.as_deref(),
                &self.cfg,
                tokenscope_core::fetch::now_ts(),
            ),
            "compact" => ui::home::compact::view(
                t,
                u,
                &self.snapshot.channels,
                self.snapshot.home.as_deref(),
                &self.cfg,
                tokenscope_core::fetch::now_ts(),
                false,
                self.compact_width(),
            ),
            "pill" => {
                let seq = ui::home::pill::sequence(
                    &self.snapshot.channels,
                    self.snapshot.home.as_deref(),
                    &self.cfg,
                );
                let picked =
                    ui::home::pill::pick(&seq, self.snapshot.home.as_deref(), self.pill_index);
                ui::home::pill::view(
                    t,
                    u,
                    picked,
                    &self.snapshot.channels,
                    self.snapshot.home.as_deref(),
                    &self.cfg,
                    tokenscope_core::fetch::now_ts(),
                    self.win.peek_open,
                    self.pill_index,
                    seq.len(),
                )
            }
            "manage" => {
                let body = ui::manage::view(
                    t,
                    u,
                    self.manage_tab,
                    ui::manage::ManageCtx {
                        cfg: &self.cfg,
                        home: self.snapshot.home.as_deref(),
                        channels: &self.snapshot.channels,
                        channel_form: &self.channel_form,
                        update: self.update.as_ref(),
                        update_phase: self.update_phase,
                        update_msg: &self.update_msg,
                        update_progress: self.update_progress,
                        log_tail: &self.log_tail,
                        vault_query: &self.vault_query,
                        vault_items: &self.vault_items,
                        vault_revealed: self.vault_revealed.as_ref(),
                        commander: &self.commander_snap,
                        sync_brief: &self.sync_brief,
                        promo_text: &self.promo_text,
                        promo_items: &self.promo_items,
                        checkin_days: &self.checkin_days,
                        checkin_history: &self.checkin_history,
                        checkin_first_ts: &self.checkin_first_ts,
                        checkin_month_credits: self.checkin_month_credits,
                        checkin_error: self.checkin_error.as_deref(),
                        checkin_filter: &self.checkin_filter,
                        checkin_busy: self.checkin_busy.as_deref(),
                        checkin_note: &self.checkin_note,
                        gc_busy: self.detail.gc_busy,
                        vault_sort: self.vault_sort,
                        vault_form: &self.vault_form,
                        vault_delete_pending: self.vault_delete_pending.as_ref(),
                        vault_models: &self.vault_models,
                        gateway: &self.gateway,
                        ag_names: &self.ag_names,
                        ag_path: &self.ag_path,
                        folded: &self.folded,
                        sync_state: &self.sync,
                        run_state: &self.run,
                        manage_focus: self.manage_focus,
                        return_home: self.manage_return_home,
                    },
                );
                self.panel_shell(t, u, body)
            }
            _ => self.home_view(t, u),
        }
    }

    fn detail_sheet(&self, t: theme::Tokens, u: f32) -> Option<Element<'_, Msg>> {
        if self.show_promo {
            return None;
        }
        let id = self.detail_id.as_ref()?;
        let ch = self.snapshot.channels.iter().find(|c| &c.id == id)?;
        Some(ui::detail::sheet(ui::detail::DetailCtx {
            t,
            u,
            cfg: &self.cfg,
            ch,
            advice: self.codex_advice.as_ref(),
            status: &self.codex_status,
            state: &self.detail,
            now: tokenscope_core::fetch::now_ts(),
            profile_sub_end: self.codex_profile.sub_end_at,
            profile_scope: self.codex_profile.scope.as_deref(),
            refreshing: self.refreshing,
            model_counts: &self.channel_model_counts,
        }))
    }

    fn panel_layers(&self, t: theme::Tokens, u: f32) -> Element<'_, Msg> {
        let mut content = column![].width(Length::Fill).height(Length::Fill);
        if !self.banner_dismissed && matches!(self.win.active_surface(), "panel" | "manage") {
            if let Some(banner) = ui::banner::view(
                t,
                u,
                self.startup_note.as_deref(),
                self.runtime.config_broken.load(Ordering::Relaxed),
            ) {
                content = content.push(banner);
            }
        }
        content = content.push(self.body_view());

        let base: Element<'_, Msg> = container(content)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| surface_style(t))
            .into();
        // 浮层槽位常驻：打开/关闭详情或更新卡时根树形状不变，
        // 首页列表的滚动位置与命中框才不会复位。
        let sheet: Element<'_, Msg> = match self.detail_sheet(t, u) {
            Some(sheet) => sheet,
            None => Space::with_width(0).into(),
        };
        let base: Element<'_, Msg> = stack![base, sheet].into();

        let card: Element<'_, Msg> = if self.show_update_card && !self.show_promo {
            ui::overlays::update_card(
                t,
                u,
                self.update.as_ref(),
                self.update_phase,
                &self.update_msg,
                self.update_progress,
            )
        } else {
            Space::with_width(0).into()
        };
        stack![base, card].into()
    }

    fn view(&self) -> Element<'_, Msg> {
        let t = theme::DARK;
        let u = scale_of(&self.cfg.font_scale);
        let base = ui::overlays::retain_panel(self.show_promo, self.panel_layers(t, u));
        let toast_slot: Element<'_, Msg> = match &self.toast.current {
            Some(toast) => toast_layer(t, u, toast),
            None => Space::with_width(0).into(),
        };
        stack![base, toast_slot].into()
    }
}

fn toast_layer<'a>(t: theme::Tokens, u: f32, toast: &'a toast::Toast) -> Element<'a, Msg> {
    container(toast::view(t, u, toast))
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(iced::alignment::Horizontal::Center)
        .align_y(iced::alignment::Vertical::Bottom)
        .padding(iced::Padding {
            top: 0.0,
            right: 0.0,
            bottom: 46.0,
            left: 0.0,
        })
        .into()
}

fn load_window_icon() -> Option<iced::window::Icon> {
    const PNG_BYTES: &[u8] = include_bytes!("../icons/32x32.png");
    iced::window::icon::from_file_data(PNG_BYTES, None).ok()
}

fn main() -> iced::Result {
    win32::enable_dpi_awareness();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--capture") {
        let mode = args.get(1).map(String::as_str).unwrap_or("");
        std::process::exit(tokenscope_webcapture::run_cli(mode));
    }
    let hidden = args.iter().any(|a| a == "--hidden");
    run_gui(hidden)
}

/// 常规 GUI。单实例互斥体只在这里获取：`--capture` 必须先于它执行。
fn run_gui(hidden: bool) -> iced::Result {
    let Some(_guard) = win32::try_acquire_single_instance() else {
        return Ok(());
    };
    iced::application(DesktopApp::title, DesktopApp::update, DesktopApp::view)
        .theme(theme::iced_theme)
        .style(theme::window_style)
        .settings(iced::Settings {
            default_font: theme::UI_FONT,
            default_text_size: 13.0.into(),
            ..Default::default()
        })
        .subscription(DesktopApp::subscription)
        .window(iced::window::Settings {
            decorations: false,
            transparent: false,
            resizable: false,
            visible: !hidden,
            exit_on_close_request: false,
            icon: load_window_icon(),
            ..Default::default()
        })
        .run_with(move || DesktopApp::new_with_hidden(hidden))
}

#[cfg(test)]
mod tests;
