//! 后台订阅流与定时任务（从 `main.rs` 拆出，保证单文件 ≤480 行）。

use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::Stream;
use iced::Subscription;
use tokio::sync::broadcast;
use tokenscope_runtime::AppRuntime;

use crate::msg::{key_message, window_message, Msg};
use crate::overlay_state::{PROMO_REFRESH_SEC, UPDATE_POLL_SEC};
use crate::toast::TOAST_MS;
use crate::tray::TrayAction;
use crate::window_form::WindowForm;
use crate::DesktopApp;

fn snapshot_stream(runtime: Arc<AppRuntime>) -> impl Stream<Item = Msg> + 'static {
    let rx = runtime.subscribe_snapshot();
    futures::stream::unfold(rx, |mut rx| async move {
        loop {
            if rx.changed().await.is_err() {
                return None;
            }
            let snap = { rx.borrow_and_update().clone() };
            return Some((Msg::Snapshot(snap), rx));
        }
    })
}

fn event_stream(runtime: Arc<AppRuntime>) -> impl Stream<Item = Msg> + 'static {
    let rx = runtime.subscribe_events();
    futures::stream::unfold(rx, |mut rx| async move {
        loop {
            match rx.recv().await {
                Ok(ev) => return Some((Msg::Runtime(ev), rx)),
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    })
}

fn tray_stream(tx: broadcast::Sender<TrayAction>) -> impl Stream<Item = Msg> + 'static {
    let rx = tx.subscribe();
    futures::stream::unfold(rx, |mut rx| async move {
        loop {
            match rx.recv().await {
                Ok(action) => return Some((Msg::Tray(action), rx)),
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    })
}

impl DesktopApp {
    pub(crate) fn subscription(&self) -> Subscription<Msg> {
        let mut subs = vec![
            Subscription::run_with_id("gt-snapshot", snapshot_stream(self.runtime.clone())),
            Subscription::run_with_id("gt-events", event_stream(self.runtime.clone())),
            Subscription::run_with_id("gt-tray", tray_stream(self.tray_tx.clone())),
            iced::event::listen_with(|event, _status, _id| match event {
                iced::Event::Window(ev) => window_message(ev),
                _ => None,
            }),
            iced::time::every(Duration::from_millis(self.tick_ms())).map(|_| Msg::Tick),
            // 后台每 30 分钟定期刷新 AI 优惠。
            iced::time::every(Duration::from_secs(PROMO_REFRESH_SEC as u64))
                .map(|_| Msg::FetchPromo),
        ];
        // 录制快捷键时按键只给录制框；离开录制后输入框/按钮消费过的按键才不当全局快捷键。
        if self.run.hotkey_recording {
            subs.push(crate::hotkey_record::recording_subscription());
        } else {
            subs.push(iced::event::listen_with(|event, status, _id| {
                if status != iced::event::Status::Ignored {
                    return None;
                }
                let iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                    key,
                    modifiers,
                    ..
                }) = event
                else {
                    return None;
                };
                key_message(&key, modifiers)
            }));
        }
        if self.cfg.auto_check_update {
            // 每 10 分钟询问更新器（真实请求受 Rust 侧 24 小时节流保护）。
            subs.push(
                iced::time::every(Duration::from_secs(UPDATE_POLL_SEC as u64))
                    .map(|_| Msg::AutoCheckUpdate),
            );
        }
        if self.win.peek_open && self.win.form == WindowForm::Pill {
            let gen = self.pill_peek_gen;
            subs.push(Subscription::run_with_id(
                ("gt-pill-peek", gen),
                futures::stream::once(async move {
                    tokio::time::sleep(Duration::from_millis(4500)).await;
                    Msg::ClosePillPeek(gen)
                }),
            ));
        }
        if self.dock_hover_pending {
            let gen = self.dock_hover_gen;
            subs.push(Subscription::run_with_id(
                ("gt-dock-hover", gen),
                futures::stream::once(async move {
                    tokio::time::sleep(Duration::from_millis(150)).await;
                    Msg::DockExpand(gen)
                }),
            ));
        }
        if self.dock_collapse_pending {
            let gen = self.dock_collapse_gen;
            subs.push(Subscription::run_with_id(
                ("gt-dock-collapse", gen),
                futures::stream::once(async move {
                    tokio::time::sleep(Duration::from_millis(1000)).await;
                    Msg::DockCollapseDeferred(gen)
                }),
            ));
        }
        if self.refresh_flash {
            let gen = self.refresh_gen;
            subs.push(Subscription::run_with_id(
                ("gt-refresh-flash", gen),
                futures::stream::once(async move {
                    tokio::time::sleep(Duration::from_millis(800)).await;
                    Msg::ClearRefreshFlash(gen)
                }),
            ));
        }
        if self.win_move_pending {
            let gen = self.win_move_gen;
            subs.push(Subscription::run_with_id(
                ("gt-win-move", gen),
                futures::stream::once(async move {
                    tokio::time::sleep(Duration::from_millis(400)).await;
                    Msg::WindowMoveSettled
                }),
            ));
        }
        if let Some(toast) = &self.toast.current {
            let id = toast.id;
            subs.push(Subscription::run_with_id(
                ("gt-toast", id),
                futures::stream::once(async move {
                    tokio::time::sleep(Duration::from_millis(TOAST_MS)).await;
                    Msg::ToastExpired(id)
                }),
            ));
        }
        if let Some(until) = self.channel_form.reveal_until {
            let gen = self.channel_form.reveal_gen;
            let wait = until.saturating_duration_since(Instant::now());
            subs.push(Subscription::run_with_id(
                ("gt-channel-key", gen),
                futures::stream::once(async move {
                    tokio::time::sleep(wait).await;
                    Msg::HideChannelKey(gen)
                }),
            ));
        }
        if let Some(until) = self.vault_reveal_until {
            let gen = self.vault_reveal_gen;
            let wait = until.saturating_duration_since(Instant::now());
            subs.push(Subscription::run_with_id(
                ("gt-vault", gen),
                futures::stream::once(async move {
                    tokio::time::sleep(wait).await;
                    Msg::VaultRevealExpired(gen)
                }),
            ));
        }
        if let Some(until) = self.models.source_key_reveal_until {
            let gen = self.models.source_key_reveal_gen;
            let wait = until.saturating_duration_since(Instant::now());
            subs.push(Subscription::run_with_id(
                ("gt-models-key", gen),
                futures::stream::once(async move {
                    tokio::time::sleep(wait).await;
                    Msg::HideModelsSourceKey(gen)
                }),
            ));
        }
        if let Some(until) = self.gateway.secret_reveal_until {
            let gen = self.gateway.secret_reveal_gen;
            let wait = until.saturating_duration_since(Instant::now());
            subs.push(Subscription::run_with_id(
                ("gt-gw-secret", gen),
                futures::stream::once(async move {
                    tokio::time::sleep(wait).await;
                    Msg::HideGatewaySecret(gen)
                }),
            ));
        }
        Subscription::batch(subs)
    }
}
