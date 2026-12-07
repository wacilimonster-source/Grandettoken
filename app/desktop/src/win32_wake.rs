//! Windows 单实例唤醒事件与窗口置前：
//! 第二次启动时通过命名内核事件通知首个实例自己执行 `show_window()`，
//! 保证 `DesktopApp.win.visible`、渲染表面与贴边状态同步，不再跨进程硬调 `ShowWindow`。

#[cfg(windows)]
use tokio::sync::broadcast;
#[cfg(windows)]
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, HWND, WAIT_OBJECT_0},
    System::Threading::{
        CreateEventW, OpenEventW, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE, INFINITE,
    },
    UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, BringWindowToTop, FindWindowW, IsIconic, IsWindowVisible,
        SetForegroundWindow, SetWindowPos, ShowWindow, ASFW_ANY, HWND_NOTOPMOST, HWND_TOPMOST,
        SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_RESTORE, SW_SHOW,
    },
};

use crate::tray::TrayAction;

#[cfg(windows)]
const WAKE_EVENT_NAME: &str = "Local\\GrandettokenNativeWakeEvent\0";

#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// 首个实例启动时创建命名事件并监听：收到唤醒信号后向 UI 广播 `ShowWindow`。
#[cfg(windows)]
pub fn spawn_wake_listener(tx: broadcast::Sender<TrayAction>) {
    spawn_wake_listener_named(WAKE_EVENT_NAME, tx);
}

#[cfg(windows)]
pub(crate) fn spawn_wake_listener_named(event_name: &str, tx: broadcast::Sender<TrayAction>) {
    let name = wide(event_name);
    let handle = unsafe { CreateEventW(std::ptr::null(), 0, 0, name.as_ptr()) };
    if handle.is_null() {
        return;
    }
    let raw = handle as isize;
    let _ = std::thread::Builder::new()
        .name("gt-instance-wake".into())
        .spawn(move || {
            let h = raw as HANDLE;
            loop {
                let wait = unsafe { WaitForSingleObject(h, INFINITE) };
                if wait != WAIT_OBJECT_0 {
                    break;
                }
                if tx.send(TrayAction::ShowWindow).is_err() {
                    break;
                }
            }
            unsafe {
                CloseHandle(h);
            }
        });
}

#[cfg(not(windows))]
pub fn spawn_wake_listener(_tx: tokio::sync::broadcast::Sender<TrayAction>) {}

#[cfg(windows)]
pub(crate) unsafe fn signal_wake_event_named(event_name: &str) -> bool {
    let name = wide(event_name);
    let h = OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr());
    if h.is_null() {
        return false;
    }
    let ok = SetEvent(h) != 0;
    CloseHandle(h);
    ok
}

/// 第二次启动命中单实例互斥体时：放行前台权限并触发命名事件；若旧版实例未创建事件则回退 FindWindow。
#[cfg(windows)]
pub unsafe fn wake_existing_instance() {
    let _ = AllowSetForegroundWindow(ASFW_ANY);
    if signal_wake_event_named(WAKE_EVENT_NAME) {
        return;
    }
    fallback_activate_window();
}

#[cfg(windows)]
unsafe fn fallback_activate_window() {
    let title = wide("Grandettoken\0");
    let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
    if hwnd.is_null() {
        return;
    }
    if IsIconic(hwnd) != 0 {
        ShowWindow(hwnd, SW_RESTORE);
    } else {
        ShowWindow(hwnd, SW_SHOW);
    }
    bring_to_front(hwnd as isize, false);
}

/// 判断窗口在操作系统层面是否真实可见且未最小化。
#[cfg(windows)]
pub fn is_window_effectively_visible(hwnd: isize) -> bool {
    let hwnd = hwnd as HWND;
    unsafe { IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 }
}

#[cfg(not(windows))]
pub fn is_window_effectively_visible(_hwnd: isize) -> bool {
    true
}

/// 将窗口可靠提到前台：当 `SetForegroundWindow` 被系统前台锁拦截且非置顶时，
/// 用一次 `TOPMOST → NOTOPMOST` 抬升 Z 序，避免面板静默打开在最大化窗口背后。
#[cfg(windows)]
pub unsafe fn bring_to_front(hwnd: isize, always_on_top: bool) {
    let hwnd = hwnd as HWND;
    let _ = BringWindowToTop(hwnd);
    if SetForegroundWindow(hwnd) != 0 {
        return;
    }
    if always_on_top {
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
        );
    } else {
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
        );
        SetWindowPos(
            hwnd,
            HWND_NOTOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
        );
    }
    let _ = SetForegroundWindow(hwnd);
}
