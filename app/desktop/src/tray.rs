//! 系统托盘（`tray-icon` + `muda`），事件由后台线程阻塞转发，空闲零轮询。
//!
//! 复用 `tokenscope_core::tray_icon` 原始 RGBA 动态数字渲染；左键双击是**切换**显隐，
//! 右键菜单保留「显示面板 / 刷新 / 退出」。

use std::time::{Duration, Instant};

use muda::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tokio::sync::broadcast;
use tokenscope_core::config::Config;
use tokenscope_core::fetch::{now_ts, ChannelView};
use tokenscope_core::tray_icon as core_tray;
use tokenscope_core::view::{HomeView, Tone};
#[cfg(not(windows))]
use tray_icon::MouseButtonState;
use tray_icon::{Icon, MouseButton, TrayIcon, TrayIconBuilder, TrayIconEvent};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    ToggleWindow,
    ShowWindow,
    Refresh,
    Quit,
}

pub struct DesktopTray {
    tray: TrayIcon,
    rot_index: usize,
    next_turn: Instant,
    dwell: Duration,
    last_tip: String,
    last_frame: Option<(String, Tone)>,
    last_digest: Option<u64>,
    icon_after: Instant,
    icon_size: u32,
}

/// 把系统托盘鼠标事件映射为应用动作。
///
/// Windows 上仅左键双击切换窗口显隐（单击不弹出，避免误触）；
/// 非 Windows 平台 `tray-icon` 不产生 `DoubleClick`，保留左键单击抬起触发。
fn tray_event_to_action(ev: &TrayIconEvent) -> Option<TrayAction> {
    #[cfg(windows)]
    {
        match ev {
            TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } => Some(TrayAction::ToggleWindow),
            _ => None,
        }
    }
    #[cfg(not(windows))]
    {
        match ev {
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } => Some(TrayAction::ToggleWindow),
            _ => None,
        }
    }
}

/// 托盘图标的物理像素尺寸：按系统 DPI 缩放，避免高分屏上发糊。
fn tray_icon_size() -> u32 {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
        let dpi = GetDpiForSystem();
        ((32.0 * dpi as f32 / 96.0).round() as u32).clamp(16, 64)
    }
    #[cfg(not(windows))]
    {
        32
    }
}

impl DesktopTray {
    pub fn build(event_tx: broadcast::Sender<TrayAction>) -> Result<Self, String> {
        let menu = Menu::new();
        let toggle = MenuItem::new("显示 / 隐藏面板", true, None);
        let refresh = MenuItem::new("刷新", true, None);
        let sep = PredefinedMenuItem::separator();
        let quit = MenuItem::new("退出", true, None);
        let id_toggle = toggle.id().clone();
        let id_refresh = refresh.id().clone();
        let id_quit = quit.id().clone();
        menu.append_items(&[&toggle, &refresh, &sep, &quit])
            .map_err(|e| format!("初始化托盘菜单失败: {e}"))?;

        let icon_size = tray_icon_size();
        let rgba = core_tray::render_badge_rgba(icon_size, "GT", Tone::Ok);
        let icon = Icon::from_rgba(rgba, icon_size, icon_size)
            .map_err(|e| format!("构建托盘图标失败: {e}"))?;
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("Grandettoken")
            .with_icon(icon)
            .with_menu_on_left_click(false)
            .build()
            .map_err(|e| format!("创建系统托盘失败: {e}"))?;

        // 两个阻塞线程把 tray-icon 的同步事件转进 tokio broadcast：不占 UI 线程、不用定时轮询。
        let tx_icon = event_tx.clone();
        std::thread::Builder::new()
            .name("gt-tray-events".into())
            .spawn(move || loop {
                let Ok(ev) = TrayIconEvent::receiver().recv() else {
                    break;
                };
                if let Some(action) = tray_event_to_action(&ev) {
                    let _ = tx_icon.send(action);
                }
            })
            .map_err(|e| format!("启动托盘事件线程失败: {e}"))?;
        let tx_menu = event_tx;
        std::thread::Builder::new()
            .name("gt-tray-menu".into())
            .spawn(move || loop {
                let Ok(ev) = MenuEvent::receiver().recv() else {
                    break;
                };
                let action = if ev.id == id_toggle {
                    TrayAction::ToggleWindow
                } else if ev.id == id_refresh {
                    TrayAction::Refresh
                } else if ev.id == id_quit {
                    TrayAction::Quit
                } else {
                    continue;
                };
                let _ = tx_menu.send(action);
            })
            .map_err(|e| format!("启动托盘菜单线程失败: {e}"))?;

        let now = Instant::now();
        Ok(Self {
            tray,
            rot_index: 0,
            next_turn: now,
            dwell: Duration::ZERO,
            last_tip: String::new(),
            last_frame: None,
            last_digest: None,
            icon_after: now,
            icon_size,
        })
    }

    /// 按与旧版 `src-tauri/src/tray.rs` 同口径的轮播策略刷新托盘动态数字与提示文本。
    pub fn sync_from_snapshot(
        &mut self,
        channels: &[ChannelView],
        home: Option<&HomeView>,
        cfg: &Config,
    ) {
        let Some(home) = home else {
            return;
        };
        let now = Instant::now();
        let wall = now_ts();
        let sequence = core_tray::rotation(channels, cfg, wall);
        let interval = Duration::from_secs(if cfg.pill_dwell_sec == 0 {
            12
        } else {
            cfg.pill_dwell_sec.clamp(4, 86_400)
        });
        if self.rot_index >= sequence.len() {
            self.rot_index = 0;
        }
        if sequence.len() < 2 || interval != self.dwell {
            self.next_turn = now + interval;
        } else if now >= self.next_turn {
            self.rot_index = (self.rot_index + 1) % sequence.len();
            self.next_turn = now + interval;
        }
        self.dwell = interval;

        let configured = channels
            .iter()
            .any(|c| c.has_key && !c.hidden && !cfg.hidden_channels.contains(&c.id));
        let face = core_tray::face(sequence.get(self.rot_index).copied(), home, cfg, configured);
        if face.tooltip != self.last_tip {
            if self.tray.set_tooltip(Some(&face.tooltip)).is_ok() {
                self.last_tip = face.tooltip;
            }
        }
        let frame = face.badge.map(|text| (text, face.tone));
        if frame != self.last_frame && now >= self.icon_after {
            let (badge_text, tone) = frame
                .clone()
                .unwrap_or_else(|| ("GT".to_string(), Tone::Ok));
            let rgba = core_tray::render_badge_rgba(self.icon_size, &badge_text, tone);
            let digest = Some(core_tray::tray_icon_digest(self.icon_size, &rgba));
            if digest != self.last_digest {
                if let Ok(icon) = Icon::from_rgba(rgba, self.icon_size, self.icon_size) {
                    if self.tray.set_icon(Some(icon)).is_ok() {
                        self.last_digest = digest;
                        self.last_frame = frame;
                    }
                }
            } else {
                self.last_frame = frame;
            }
            // 图标切换有成本，限到 1.5 秒一次；数字轮播本身是分钟级。
            self.icon_after = now + Duration::from_millis(1500);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tray_icon::{dpi, MouseButtonState, Rect, TrayIconId};

    fn sample_rect() -> Rect {
        Rect {
            position: dpi::PhysicalPosition::new(0.0, 0.0),
            size: dpi::PhysicalSize::new(32, 32),
        }
    }

    #[test]
    fn left_double_click_toggles_window_and_single_click_is_ignored_on_windows() {
        let id = TrayIconId::new("gt-test");
        let pos = dpi::PhysicalPosition::new(10.0, 10.0);
        let rect = sample_rect();

        let single_up = TrayIconEvent::Click {
            id: id.clone(),
            position: pos,
            rect,
            button: MouseButton::Left,
            button_state: MouseButtonState::Up,
        };
        let single_down = TrayIconEvent::Click {
            id: id.clone(),
            position: pos,
            rect,
            button: MouseButton::Left,
            button_state: MouseButtonState::Down,
        };
        let left_double = TrayIconEvent::DoubleClick {
            id: id.clone(),
            position: pos,
            rect,
            button: MouseButton::Left,
        };
        let right_double = TrayIconEvent::DoubleClick {
            id: id.clone(),
            position: pos,
            rect,
            button: MouseButton::Right,
        };
        let middle_double = TrayIconEvent::DoubleClick {
            id,
            position: pos,
            rect,
            button: MouseButton::Middle,
        };

        #[cfg(windows)]
        {
            assert_eq!(tray_event_to_action(&left_double), Some(TrayAction::ToggleWindow));
            assert_eq!(tray_event_to_action(&single_up), None);
            assert_eq!(tray_event_to_action(&single_down), None);
            assert_eq!(tray_event_to_action(&right_double), None);
            assert_eq!(tray_event_to_action(&middle_double), None);
        }
        #[cfg(not(windows))]
        {
            assert_eq!(tray_event_to_action(&single_up), Some(TrayAction::ToggleWindow));
            assert_eq!(tray_event_to_action(&single_down), None);
            assert_eq!(tray_event_to_action(&left_double), None);
            assert_eq!(tray_event_to_action(&right_double), None);
            assert_eq!(tray_event_to_action(&middle_double), None);
        }
    }
}
