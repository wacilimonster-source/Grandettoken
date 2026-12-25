//! 系统托盘（`tray-icon` + `muda`），事件由后台线程阻塞转发，空闲零轮询。
//!
//! 复用 `tokenscope_core::tray_icon` 原始 RGBA 动态数字渲染；左键双击是**切换**显隐，
//! 右键菜单提供状态摘要、显隐/形态切换、立即刷新、网关/代理快捷启停与退出。

use std::time::{Duration, Instant};

use muda::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tokio::sync::broadcast;
use tokenscope_core::config::Config;
use tokenscope_core::fetch::{now_ts, ChannelView};
use tokenscope_core::tray_icon as core_tray;
use tokenscope_core::view::{HomeView, Tone};
use tokenscope_runtime::commander::CommanderSnapshot;
use tokenscope_runtime::ServiceRuntimeStatus;
#[cfg(not(windows))]
use tray_icon::MouseButtonState;
use tray_icon::{Icon, MouseButton, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::ui::home::cards;
use crate::ui::widgets::DotKind;
use crate::window_form::WindowForm;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    ToggleWindow,
    ShowWindow,
    ToggleForm,
    Refresh,
    ToggleGateway,
    ToggleCommander,
    Quit,
}

pub struct DesktopTray {
    tray: TrayIcon,
    summary_item: MenuItem,
    form_item: MenuItem,
    gateway_item: MenuItem,
    commander_item: MenuItem,
    last_summary: String,
    last_form_label: String,
    last_gw_label: String,
    last_cmd_label: String,
    last_gw_enabled: bool,
    last_cmd_enabled: bool,
    rot_index: usize,
    next_turn: Instant,
    dwell: Duration,
    last_tip: String,
    last_frame: Option<(String, Tone)>,
    last_digest: Option<u64>,
    icon_after: Instant,
    icon_size: u32,
}

/// 托盘顶部只读状态摘要，不展示敏感凭据或金额原文。
pub(crate) fn tray_summary_text(channels: &[ChannelView], home: Option<&HomeView>) -> String {
    let visible: Vec<&ChannelView> = channels
        .iter()
        .filter(|c| c.has_key && !c.hidden)
        .collect();
    if visible.is_empty() {
        return "Grandettoken · 尚未配置渠道".into();
    }
    let mut ok = 0usize;
    let mut warn = 0usize;
    let mut bad = 0usize;
    let mut stale = 0usize;
    for c in &visible {
        let dot = if let Some(row) = home.and_then(|h| h.rows.iter().find(|r| r.id == c.id)) {
            cards::dot_kind(c, row)
        } else if !c.valid || c.error.is_some() {
            DotKind::Stale
        } else if c.limited {
            DotKind::Bad
        } else if c.stale {
            DotKind::Warn
        } else {
            DotKind::Ok
        };
        match dot {
            DotKind::Bad => bad += 1,
            DotKind::Warn => warn += 1,
            DotKind::Stale | DotKind::Off => stale += 1,
            DotKind::Ok => ok += 1,
        }
    }
    let mut parts = Vec::new();
    if bad > 0 {
        parts.push(format!("{bad} 告急"));
    }
    if warn > 0 {
        parts.push(format!("{warn} 预警"));
    }
    if stale > 0 {
        parts.push(format!("{stale} 异常"));
    }
    if ok > 0 || parts.is_empty() {
        parts.push(format!("{ok} 正常"));
    }
    format!("Grandettoken · {}", parts.join(" · "))
}

pub(crate) fn tray_form_label(form: WindowForm) -> &'static str {
    if form == WindowForm::Pill {
        "展开为面板"
    } else {
        "收起为胶囊"
    }
}

pub(crate) fn tray_gateway_item(services: &ServiceRuntimeStatus, busy: bool) -> (String, bool) {
    if busy {
        ("本地模型网关切换中…".into(), false)
    } else if services.gateway_running {
        (format!("停止本地模型网关（:{}）", services.gateway_port), true)
    } else {
        ("启动本地模型网关".into(), true)
    }
}

pub(crate) fn tray_commander_item(commander: &CommanderSnapshot, busy: bool) -> (&'static str, bool) {
    if busy {
        ("Gemini 本机代理切换中…", false)
    } else if commander.active {
        ("停止 Gemini 本机代理", true)
    } else {
        ("启动 Gemini 本机代理", true)
    }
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
        let summary_item = MenuItem::new("Grandettoken · 准备就绪", false, None);
        let sep0 = PredefinedMenuItem::separator();
        let toggle = MenuItem::new("显示 / 隐藏面板", true, None);
        let form_item = MenuItem::new("收起为胶囊", true, None);
        let refresh = MenuItem::new("立即刷新", true, None);
        let sep1 = PredefinedMenuItem::separator();
        let gateway_item = MenuItem::new("启动本地模型网关", true, None);
        let commander_item = MenuItem::new("启动 Gemini 本机代理", true, None);
        let sep2 = PredefinedMenuItem::separator();
        let quit = MenuItem::new("退出", true, None);
        let id_toggle = toggle.id().clone();
        let id_form = form_item.id().clone();
        let id_refresh = refresh.id().clone();
        let id_gateway = gateway_item.id().clone();
        let id_commander = commander_item.id().clone();
        let id_quit = quit.id().clone();
        menu.append_items(&[
            &summary_item,
            &sep0,
            &toggle,
            &form_item,
            &refresh,
            &sep1,
            &gateway_item,
            &commander_item,
            &sep2,
            &quit,
        ])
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
                } else if ev.id == id_form {
                    TrayAction::ToggleForm
                } else if ev.id == id_refresh {
                    TrayAction::Refresh
                } else if ev.id == id_gateway {
                    TrayAction::ToggleGateway
                } else if ev.id == id_commander {
                    TrayAction::ToggleCommander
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
            summary_item,
            form_item,
            gateway_item,
            commander_item,
            last_summary: String::new(),
            last_form_label: String::new(),
            last_gw_label: String::new(),
            last_cmd_label: String::new(),
            last_gw_enabled: true,
            last_cmd_enabled: true,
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

    /// 同步托盘右键菜单状态文案与动态数字徽标。
    pub fn sync_from_snapshot(
        &mut self,
        channels: &[ChannelView],
        home: Option<&HomeView>,
        cfg: &Config,
        services: &ServiceRuntimeStatus,
        commander: &CommanderSnapshot,
        form: WindowForm,
        busy: (bool, bool),
    ) {
        let summary = tray_summary_text(channels, home);
        if summary != self.last_summary {
            self.summary_item.set_text(&summary);
            self.last_summary = summary;
        }
        let form_lbl = tray_form_label(form);
        if form_lbl != self.last_form_label {
            self.form_item.set_text(form_lbl);
            self.last_form_label = form_lbl.to_string();
        }
        let (gw_lbl, gw_en) = tray_gateway_item(services, busy.0);
        if gw_lbl != self.last_gw_label {
            self.gateway_item.set_text(&gw_lbl);
            self.last_gw_label = gw_lbl;
        }
        if gw_en != self.last_gw_enabled {
            self.gateway_item.set_enabled(gw_en);
            self.last_gw_enabled = gw_en;
        }
        let (cmd_lbl, cmd_en) = tray_commander_item(commander, busy.1);
        if cmd_lbl != self.last_cmd_label {
            self.commander_item.set_text(cmd_lbl);
            self.last_cmd_label = cmd_lbl.to_string();
        }
        if cmd_en != self.last_cmd_enabled {
            self.commander_item.set_enabled(cmd_en);
            self.last_cmd_enabled = cmd_en;
        }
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

    #[test]
    fn tray_menu_helpers_summarize_health_form_and_services() {
        use tokenscope_core::view::{build_home, ViewInput, ViewState};
        assert_eq!(tray_summary_text(&[], None), "Grandettoken · 尚未配置渠道");
        let now = 1_764_720_000;
        let mk = |id: &str, valid: bool, stale: bool, limited: bool, updated_at: i64| ChannelView {
            id: id.into(), kind: tokenscope_core::providers::Kind::Points, has_key: true, valid, stale, limited, updated_at,
            remaining: valid.then_some(500.0), ..Default::default()
        };
        // 缺少 HomeView 时按 ChannelView 保守分类，不盲目归为正常
        assert_eq!(
            tray_summary_text(
                &[mk("ok", true, false, false, now), mk("lim", true, false, true, now), mk("old", true, true, false, now), mk("err", false, false, false, 0)],
                None
            ),
            "Grandettoken · 1 告急 · 1 预警 · 1 异常 · 1 正常"
        );
        // 真实 build_home：有效但按年龄陈旧（ViewState::Stale 且 Tone::Ok）必须计入预警而非正常
        let chs = vec![
            mk("stale_ok", true, false, false, now - 3600),
            mk("lim_row", true, false, true, now),
            mk("err_row", false, false, false, 0),
            mk("fresh_ok", true, false, false, now),
        ];
        let input = ViewInput { now, warn_percent: 25.0, crit_percent: 10.0, money_floor: 5.0, stale_after_sec: 1800, sort: "urgency".into(), order: vec![] };
        let home = build_home(&chs, &[], &input);
        let stale_row = home.rows.iter().find(|r| r.id == "stale_ok").unwrap();
        assert_eq!((stale_row.state, stale_row.tone), (ViewState::Stale, Tone::Ok));
        assert_eq!(tray_summary_text(&chs, Some(&home)), "Grandettoken · 1 告急 · 1 预警 · 1 异常 · 1 正常");
        assert_eq!(tray_form_label(WindowForm::Panel), "收起为胶囊");
        assert_eq!(tray_form_label(WindowForm::Pill), "展开为面板");

        let mut svc = ServiceRuntimeStatus::default();
        assert_eq!(tray_gateway_item(&svc, false), ("启动本地模型网关".into(), true));
        assert_eq!(tray_gateway_item(&svc, true), ("本地模型网关切换中…".into(), false));
        svc.gateway_running = true;
        svc.gateway_port = 18771;
        assert_eq!(tray_gateway_item(&svc, false), ("停止本地模型网关（:18771）".into(), true));

        let mut cmd = CommanderSnapshot::default();
        assert_eq!(tray_commander_item(&cmd, false), ("启动 Gemini 本机代理", true));
        assert_eq!(tray_commander_item(&cmd, true), ("Gemini 本机代理切换中…", false));
        cmd.active = true;
        assert_eq!(tray_commander_item(&cmd, false), ("停止 Gemini 本机代理", true));
    }
}
