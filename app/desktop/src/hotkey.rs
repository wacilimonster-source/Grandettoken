//! 全局热键注册（`global-hotkey`）：显示 / 隐藏面板。
//!
//! Windows 的 `GlobalHotKeyManager` 内部持有窗口指针、不是 `Send`，所以它只能在
//! 自己诞生的线程里使用。这里用专用线程 + 命令通道封装：调用方同步等待注册结果，
//! 失败时保留原注册。

use std::sync::mpsc::{self, Sender};
#[cfg(windows)]
use std::sync::Arc;
use std::sync::{Mutex, OnceLock};

use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use tokio::sync::broadcast;

use crate::tray::TrayAction;

mod binding;
use binding::apply_one;
pub use binding::{BindingChange, BindingError};

enum Cmd {
    Set(String, Option<HotKey>, mpsc::SyncSender<Result<BindingChange, BindingError>>),
}

#[cfg(windows)]
const COMMAND_READY: u32 = windows_sys::Win32::UI::WindowsAndMessaging::WM_APP + 1;

#[derive(Clone)]
struct CommandPort {
    tx: Sender<Cmd>,
    #[cfg(windows)]
    thread_id: u32,
    #[cfg(windows)]
    wake_lock: Arc<Mutex<()>>,
}

impl CommandPort {
    fn send(&self, cmd: Cmd) -> Result<(), String> {
        #[cfg(windows)]
        let _wake = {
            use windows_sys::Win32::UI::WindowsAndMessaging::PostThreadMessageW;
            // 接收方拿同一把锁，保证唤醒成功才入队，不会晚执行一次已报告失败的命令。
            let guard = lock(&self.wake_lock);
            if unsafe { PostThreadMessageW(self.thread_id, COMMAND_READY, 0, 0) } == 0 {
                return Err(format!("唤醒热键线程失败: {}", std::io::Error::last_os_error()));
            }
            guard
        };
        self.tx.send(cmd).map_err(|_| "热键线程已退出".to_string())
    }
}

static CMD_TX: OnceLock<Mutex<Option<CommandPort>>> = OnceLock::new();
static EVENT_TX: OnceLock<broadcast::Sender<TrayAction>> = OnceLock::new();

/// 在应用启动时调用一次：注册事件转发线程。
pub fn init(tx: broadcast::Sender<TrayAction>) {
    let _ = EVENT_TX.set(tx);
    std::thread::Builder::new()
        .name("gt-hotkey-events".into())
        .spawn(|| loop {
            let Ok(ev) = GlobalHotKeyEvent::receiver().recv() else {
                break;
            };
            if ev.state == HotKeyState::Pressed {
                if let Some(tx) = EVENT_TX.get() {
                    let _ = tx.send(TrayAction::ToggleWindow);
                }
            }
        })
        .ok();
}

fn cmd_tx() -> &'static Mutex<Option<CommandPort>> {
    CMD_TX.get_or_init(|| Mutex::new(None))
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// 把 Tauri accelerator 原始串美化为界面显示（对齐原版 `hkLabel`：`Alt+KeyG` → `Alt+G`）。
pub fn display_label(accel: &str) -> String {
    let trimmed = accel.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    trimmed
        .split('+')
        .map(|part| {
            let p = part.trim();
            if let Some(rest) = p.strip_prefix("Key") {
                if rest.len() == 1 && rest.chars().all(|c| c.is_ascii_alphabetic()) {
                    return rest.to_ascii_uppercase();
                }
            }
            if let Some(rest) = p.strip_prefix("Digit") {
                if rest.len() == 1 && rest.chars().all(|c| c.is_ascii_digit()) {
                    return rest.to_string();
                }
            }
            if let Some(rest) = p.strip_prefix("Arrow") {
                if matches!(rest, "Up" | "Down" | "Left" | "Right") {
                    return rest.to_string();
                }
            }
            p.to_string()
        })
        .collect::<Vec<_>>()
        .join("+")
}

/// 解析 Tauri accelerator 风格（`Alt+KeyG` / `Ctrl+Shift+KeyG` / `Alt+Digit1` / `Alt+ArrowUp`）。
pub fn parse(accel: &str) -> Result<(Modifiers, Code), String> {
    let text = accel.trim();
    if text.is_empty() {
        return Err("快捷键为空".into());
    }
    let mut mods = Modifiers::empty();
    let mut code: Option<Code> = None;
    for part in text.split('+') {
        let token = part.trim();
        if token.is_empty() {
            return Err(format!("快捷键格式不正确: {accel}"));
        }
        let lower = token.to_ascii_lowercase();
        match lower.as_str() {
            "alt" | "option" => mods |= Modifiers::ALT,
            "ctrl" | "control" => mods |= Modifiers::CONTROL,
            "shift" => mods |= Modifiers::SHIFT,
            "super" | "meta" | "win" => mods |= Modifiers::SUPER,
            _ => {
                if code.is_some() {
                    return Err(format!("快捷键只能有一个主键: {accel}"));
                }
                code = Some(parse_code(token)?);
            }
        }
    }
    if mods.is_empty() {
        return Err("快捷键至少要有一个修饰键（Ctrl/Alt/Shift/Win）".into());
    }
    let code = code.ok_or_else(|| format!("快捷键缺少主键: {accel}"))?;
    if is_reserved_system_hotkey(mods, code) {
        return Err("不能占用系统常用快捷键（如 Ctrl+C/V/X/A/Z/Y/S 或 Alt+F4）".into());
    }
    Ok((mods, code))
}

fn is_reserved_system_hotkey(mods: Modifiers, code: Code) -> bool {
    if mods == Modifiers::CONTROL
        && matches!(
            code,
            Code::KeyC
                | Code::KeyV
                | Code::KeyX
                | Code::KeyA
                | Code::KeyZ
                | Code::KeyY
                | Code::KeyS
        )
    {
        return true;
    }
    mods == Modifiers::ALT && code == Code::F4
}

fn parse_code(token: &str) -> Result<Code, String> {
    let lower = token.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("key") {
        if rest.len() == 1 {
            let ch = rest.chars().next().unwrap();
            return letter_or_digit(ch).ok_or_else(|| format!("不识别的按键: {token}"));
        }
    }
    if let Some(rest) = lower.strip_prefix("digit") {
        if rest.len() == 1 {
            let ch = rest.chars().next().unwrap();
            if ch.is_ascii_digit() {
                return letter_or_digit(ch).ok_or_else(|| format!("不识别的按键: {token}"));
            }
        }
    }
    if let Some(rest) = lower.strip_prefix('f') {
        if let Ok(n) = rest.parse::<u8>() {
            return match n {
                1 => Ok(Code::F1),
                2 => Ok(Code::F2),
                3 => Ok(Code::F3),
                4 => Ok(Code::F4),
                5 => Ok(Code::F5),
                6 => Ok(Code::F6),
                7 => Ok(Code::F7),
                8 => Ok(Code::F8),
                9 => Ok(Code::F9),
                10 => Ok(Code::F10),
                11 => Ok(Code::F11),
                12 => Ok(Code::F12),
                _ => Err(format!("不识别的功能键: {token}")),
            };
        }
    }
    if lower.len() == 1 {
        let ch = lower.chars().next().unwrap();
        if let Some(code) = letter_or_digit(ch) {
            return Ok(code);
        }
    }
    match lower.as_str() {
        "space" => Ok(Code::Space),
        "tab" => Ok(Code::Tab),
        "escape" | "esc" => Ok(Code::Escape),
        "enter" | "return" => Ok(Code::Enter),
        "arrowup" | "up" => Ok(Code::ArrowUp),
        "arrowdown" | "down" => Ok(Code::ArrowDown),
        "arrowleft" | "left" => Ok(Code::ArrowLeft),
        "arrowright" | "right" => Ok(Code::ArrowRight),
        "home" => Ok(Code::Home),
        "end" => Ok(Code::End),
        "pageup" => Ok(Code::PageUp),
        "pagedown" => Ok(Code::PageDown),
        "minus" | "-" => Ok(Code::Minus),
        "equal" | "=" => Ok(Code::Equal),
        "comma" | "," => Ok(Code::Comma),
        "period" | "." => Ok(Code::Period),
        "slash" | "/" => Ok(Code::Slash),
        _ => Err(format!("不识别的按键: {token}")),
    }
}

fn letter_or_digit(ch: char) -> Option<Code> {
    Some(match ch {
        'a' => Code::KeyA,
        'b' => Code::KeyB,
        'c' => Code::KeyC,
        'd' => Code::KeyD,
        'e' => Code::KeyE,
        'f' => Code::KeyF,
        'g' => Code::KeyG,
        'h' => Code::KeyH,
        'i' => Code::KeyI,
        'j' => Code::KeyJ,
        'k' => Code::KeyK,
        'l' => Code::KeyL,
        'm' => Code::KeyM,
        'n' => Code::KeyN,
        'o' => Code::KeyO,
        'p' => Code::KeyP,
        'q' => Code::KeyQ,
        'r' => Code::KeyR,
        's' => Code::KeyS,
        't' => Code::KeyT,
        'u' => Code::KeyU,
        'v' => Code::KeyV,
        'w' => Code::KeyW,
        'x' => Code::KeyX,
        'y' => Code::KeyY,
        'z' => Code::KeyZ,
        '0' => Code::Digit0,
        '1' => Code::Digit1,
        '2' => Code::Digit2,
        '3' => Code::Digit3,
        '4' => Code::Digit4,
        '5' => Code::Digit5,
        '6' => Code::Digit6,
        '7' => Code::Digit7,
        '8' => Code::Digit8,
        '9' => Code::Digit9,
        _ => return None,
    })
}

fn ensure_manager() -> Result<CommandPort, String> {
    let mut guard = lock(cmd_tx());
    if let Some(port) = guard.as_ref() {
        return Ok(port.clone());
    }
    let (tx, rx) = mpsc::channel::<Cmd>();
    let (ready_tx, ready_rx) = mpsc::channel::<Result<u32, String>>();
    #[cfg(windows)]
    let wake_lock = Arc::new(Mutex::new(()));
    #[cfg(windows)]
    let loop_lock = Arc::clone(&wake_lock);
    std::thread::Builder::new()
        .name("gt-hotkey-manager".into())
        .spawn(move || {
            let manager = match GlobalHotKeyManager::new() {
                Ok(m) => m,
                Err(e) => {
                    let _ = ready_tx.send(Err(format!("初始化全局热键失败: {e}")));
                    return;
                }
            };
            #[cfg(windows)]
            let thread_id = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
            #[cfg(not(windows))]
            let thread_id = 0;
            let _ = ready_tx.send(Ok(thread_id));

            #[cfg(windows)]
            run_message_loop(&manager, rx, &loop_lock);
            #[cfg(not(windows))]
            {
                let mut current = None;
                while let Ok(Cmd::Set(accel, desired, reply)) = rx.recv() {
                    let _ = reply.send(apply_one(&manager, &mut current, &accel, desired));
                }
            }
        })
        .map_err(|e| format!("启动热键线程失败: {e}"))?;
    let _thread_id = ready_rx.recv().map_err(|e| format!("热键线程未就绪: {e}"))??;
    let port = CommandPort {
        tx,
        #[cfg(windows)]
        thread_id: _thread_id,
        #[cfg(windows)]
        wake_lock,
    };
    *guard = Some(port.clone());
    Ok(port)
}

#[cfg(windows)]
fn run_message_loop(manager: &GlobalHotKeyManager, rx: mpsc::Receiver<Cmd>, wake_lock: &Mutex<()>) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, GetMessageW, TranslateMessage, MSG,
    };

    let mut current = None;
    let mut msg = MSG::default();
    // 注册热键的隐藏窗与 WM_HOTKEY 必须由同一线程处理；无消息时系统阻塞等待。
    while unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) } > 0 {
        if msg.hwnd.is_null() && msg.message == COMMAND_READY {
            let _wake = lock(wake_lock);
            while let Ok(Cmd::Set(accel, desired, reply)) = rx.try_recv() {
                let _ = reply.send(apply_one(manager, &mut current, &accel, desired));
            }
        } else {
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}

pub(crate) fn same_chord(a: &str, b: &str) -> bool {
    a.trim() == b.trim() || matches!((parse(a), parse(b)), (Ok(a), Ok(b)) if a == b)
}

/// 应用一个组合键；空串注销，回执区分实际绑定和通信失败。
pub(crate) async fn set(accel: String) -> Result<BindingChange, BindingError> {
    let accel = accel.trim().to_owned();
    let desired = if accel.is_empty() {
        None
    } else {
        let (mods, code) = parse(&accel).map_err(BindingError::unknown)?;
        Some(HotKey::new(Some(mods), code))
    };
    tokio::task::spawn_blocking(move || {
        let port = ensure_manager().map_err(BindingError::unknown)?;
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        port.send(Cmd::Set(accel, desired, reply_tx)).map_err(BindingError::unknown)?;
        reply_rx.recv().map_err(|_| BindingError::unknown("热键线程无响应"))?
    })
    .await
    .map_err(|e| BindingError::unknown(format!("快捷键任务失败: {e}")))?
}

/// 把按键翻译成 MVU 消息（订阅里保持无捕获纯函数）。
pub fn key_message(
    key: &iced::keyboard::Key,
    modifiers: iced::keyboard::Modifiers,
) -> Option<crate::msg::Msg> {
    use crate::msg::Msg;
    use crate::window_form::WindowForm;
    use iced::keyboard::key::Named;
    use iced::keyboard::Key;
    if modifiers.control() || modifiers.command() {
        if let Key::Character(s) = key {
            match s.as_str() {
                "1" => return Some(Msg::ShortcutForm(WindowForm::Panel)),
                "2" => return Some(Msg::ShortcutForm(WindowForm::Compact)),
                "3" => return Some(Msg::ShortcutForm(WindowForm::Pill)),
                "r" | "R" => return Some(Msg::RefreshNow),
                "," => return Some(Msg::ToggleManage),
                _ => {}
            }
        }
    }
    match key {
        Key::Named(Named::Escape) => Some(Msg::KeyEscape),
        Key::Named(Named::ArrowDown) => Some(Msg::KeyFocus(1)),
        Key::Named(Named::ArrowUp) => Some(Msg::KeyFocus(-1)),
        Key::Named(Named::Enter) | Key::Named(Named::Space) => Some(Msg::KeyActivate),
        Key::Named(Named::F2) => Some(Msg::ToggleManage),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn worker_dispatches_hotkey_window_messages() {
        use windows_sys::Win32::Foundation::{HWND, LPARAM};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            EnumWindows, GetClassNameW, GetWindowThreadProcessId, PostMessageW, WM_HOTKEY,
        };

        unsafe extern "system" fn find_window(hwnd: HWND, out: LPARAM) -> i32 {
            let mut pid = 0;
            unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
            if pid != std::process::id() {
                return 1;
            }
            let mut class = [0u16; 64];
            let len = unsafe { GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32) };
            if len > 0 && class[..len as usize].iter().copied().eq("global_hotkey_app".encode_utf16()) {
                unsafe { *(out as *mut HWND) = hwnd };
                return 0;
            }
            1
        }

        let worker = ensure_manager().expect("启动热键窗口线程");
        let wait = std::time::Duration::from_secs(3);
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        worker.send(Cmd::Set(String::new(), None, reply_tx)).expect("唤醒热键线程");
        let binding = reply_rx.recv_timeout(wait).expect("热键配置命令须收到回复").expect("保持未注册");
        assert!(binding.active.is_empty());
        let mut hwnd: HWND = std::ptr::null_mut();
        unsafe { EnumWindows(Some(find_window), &mut hwnd as *mut HWND as LPARAM) };
        assert!(!hwnd.is_null(), "只向测试进程自己的隐藏窗发送消息");
        assert_ne!(unsafe { PostMessageW(hwnd, WM_HOTKEY, 27013, 0) }, 0);
        let event = GlobalHotKeyEvent::receiver()
            .recv_timeout(std::time::Duration::from_secs(3))
            .expect("热键线程须派发 Windows 消息");
        assert_eq!((event.id, event.state), (27013, HotKeyState::Pressed));
    }

    #[test]
    fn parses_tauri_accelerator() {
        let (mods, code) = parse("Alt+KeyG").expect("parse");
        assert!(mods.contains(Modifiers::ALT));
        assert_eq!(code, Code::KeyG);
        let (mods, code) = parse("Ctrl+Shift+F8").expect("parse");
        assert!(mods.contains(Modifiers::CONTROL));
        assert!(mods.contains(Modifiers::SHIFT));
        assert_eq!(code, Code::F8);
    }

    #[test]
    fn rejects_invalid_accelerator() {
        assert!(parse("Alt+").is_err());
        assert!(parse("KeyG+KeyH").is_err());
        assert!(parse("Alt+NotAKey").is_err());
    }
}
