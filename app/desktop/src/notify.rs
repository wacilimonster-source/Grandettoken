//! 系统通知：用 Shell_NotifyIcon 气泡（Win10/11 会转成右下角通知）。
//!
//! 只在「跌破红线」与「签到需要处理」时触发；日去重由运行时 `crit_notify_gate` 负责。
//! 提示音开关来自 `Config::sound_on`：关掉时用 `NIIF_NOSOUND` 让系统气泡也静音。

/// 签到需要用户处理时的通知；始终静音（`play_sound == false`）。
pub fn checkin_alert(title: &str, body: &str, play_sound: bool) {
    bubble(title, body, play_sound);
}

/// 签到成功等不需要气泡的轻提示；`enabled == false` 时完全静默。
pub fn play_chime(enabled: bool) {
    #[cfg(windows)]
    if enabled {
        use windows_sys::Win32::UI::WindowsAndMessaging::MB_OK;
        // SAFETY: MessageBeep 只触发系统提示音，无指针参数。
        unsafe { message_beep(MB_OK) };
    }
    #[cfg(not(windows))]
    let _ = enabled;
}

/// 气泡图标与静音位：静音时补 `NIIF_NOSOUND`，否则沿用警告图标。
#[cfg(windows)]
fn info_flags(play_sound: bool) -> u32 {
    use windows_sys::Win32::UI::Shell::{NIIF_NOSOUND, NIIF_WARNING};
    if play_sound { NIIF_WARNING } else { NIIF_WARNING | NIIF_NOSOUND }
}

#[cfg(windows)]
#[link(name = "user32")]
extern "system" {
    #[link_name = "MessageBeep"]
    fn message_beep(u_type: u32) -> i32;
}

#[cfg(windows)]
fn bubble(title: &str, body: &str, play_sound: bool) {
    use std::sync::{Mutex, OnceLock};
    use windows_sys::Win32::UI::Shell::{Shell_NotifyIconW, NIF_INFO, NIM_ADD, NIM_MODIFY, NOTIFYICONDATAW};
    use windows_sys::Win32::UI::WindowsAndMessaging::{CreateWindowExW, HWND_MESSAGE};

    static ICON: OnceLock<Mutex<Option<isize>>> = OnceLock::new();
    let slot = ICON.get_or_init(|| Mutex::new(None));
    let mut guard = match slot.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };

    unsafe fn wide(dst: &mut [u16], src: &str) {
        let mut i = 0;
        for unit in src.encode_utf16() {
            if i + 1 >= dst.len() { break; }
            dst[i] = unit;
            i += 1;
        }
        dst[i] = 0;
    }

    unsafe {
        if guard.is_none() {
            let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
            let name: Vec<u16> = "GrandettokenNotify\0".encode_utf16().collect();
            let hwnd = CreateWindowExW(
                0, class.as_ptr(), name.as_ptr(), 0, 0, 0, 0, 0,
                HWND_MESSAGE, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null(),
            );
            if hwnd.is_null() { return; }
            *guard = Some(hwnd as isize);
        }
        let Some(hwnd) = *guard else { return; };
        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd as _;
        nid.uID = 0x4754;
        nid.uFlags = NIF_INFO;
        nid.dwInfoFlags = info_flags(play_sound);
        wide(&mut nid.szInfoTitle, title);
        wide(&mut nid.szInfo, body);

        if Shell_NotifyIconW(NIM_MODIFY, &nid) == 0 {
            if Shell_NotifyIconW(NIM_ADD, &nid) == 0 { return; }
            Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
        // 气泡已交给系统；图标常驻到进程退出（同一个隐藏窗口，不累积）。
    }
}

#[cfg(not(windows))]
fn bubble(_title: &str, _body: &str, _play_sound: bool) {}

#[cfg(test)]
mod tests {
    #[cfg(windows)]
    #[test]
    fn no_sound_flag_is_added_only_when_muted() {
        use windows_sys::Win32::UI::Shell::{NIIF_NOSOUND, NIIF_WARNING};
        assert_eq!(super::info_flags(true) & NIIF_NOSOUND, 0);
        assert_ne!(super::info_flags(false) & NIIF_NOSOUND, 0);
        assert_eq!(super::info_flags(true) & NIIF_WARNING, NIIF_WARNING);
        assert_eq!(super::info_flags(false) & NIIF_WARNING, NIIF_WARNING);
    }
}
