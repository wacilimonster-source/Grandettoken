//! 系统通知：复用主托盘图标发送 Shell_NotifyIcon 气泡（Win10/11 会转成右下角通知）。
//!
//! 只在「跌破红线」与「签到需要处理」时触发；日去重由运行时 `crit_notify_gate` 负责。
//! 提示音开关来自 `Config::sound_on`：关掉时用 `NIIF_NOSOUND` 让系统气泡也静音。
//! 绝不通过 `NIM_ADD` 注册第二个隐藏托盘图标，避免在系统托盘留下透明占位格。

/// 致命启动错误弹窗（如本地数据库无法打开），避免 GUI 进程静默崩溃。
pub fn fatal_error_dialog(title: &str, body: &str) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
        let t: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
        let b: Vec<u16> = body.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: 传入以 NUL 结尾的只读 UTF-16 缓冲区。
        unsafe { MessageBoxW(std::ptr::null_mut(), b.as_ptr(), t.as_ptr(), MB_OK | MB_ICONERROR) };
    }
    #[cfg(not(windows))]
    eprintln!("{title}: {body}");
}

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
fn write_wide(dst: &mut [u16], src: &str) {
    if dst.is_empty() { return; }
    let mut i = 0;
    for unit in src.encode_utf16() {
        if i + 1 >= dst.len() { break; }
        dst[i] = unit;
        i += 1;
    }
    // 截断时若末尾落在 UTF-16 高代理项，退一位避免孤立代理项。
    if i > 0 && (0xD800..=0xDBFF).contains(&dst[i - 1]) {
        i -= 1;
    }
    dst[i] = 0;
}

#[cfg(windows)]
fn build_bubble_nid(
    hwnd: windows_sys::Win32::Foundation::HWND,
    uid: u32,
    title: &str,
    body: &str,
    play_sound: bool,
) -> windows_sys::Win32::UI::Shell::NOTIFYICONDATAW {
    use windows_sys::Win32::UI::Shell::{NIF_INFO, NOTIFYICONDATAW};
    let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = uid;
    nid.uFlags = NIF_INFO;
    nid.dwInfoFlags = info_flags(play_sound);
    write_wide(&mut nid.szInfoTitle, title);
    write_wide(&mut nid.szInfo, body);
    nid
}

/// 查找本进程已由 `tray-icon` 注册的主托盘图标 `(HWND, uID)`。
#[cfg(windows)]
fn find_main_tray_icon() -> Option<(isize, u32)> {
    use windows_sys::Win32::Foundation::{RECT, S_OK};
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    use windows_sys::Win32::UI::Shell::{Shell_NotifyIconGetRect, NOTIFYICONIDENTIFIER};
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetWindowThreadProcessId};

    let class: Vec<u16> = "tray_icon_app\0".encode_utf16().collect();
    let self_pid = unsafe { GetCurrentProcessId() };
    let mut prev = std::ptr::null_mut();
    loop {
        let hwnd = unsafe { FindWindowExW(std::ptr::null_mut(), prev, class.as_ptr(), std::ptr::null()) };
        if hwnd.is_null() { return None; }
        prev = hwnd;
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        if pid != self_pid { continue; }
        for uid in 1..=64u32 {
            let id = NOTIFYICONIDENTIFIER {
                cbSize: std::mem::size_of::<NOTIFYICONIDENTIFIER>() as u32,
                hWnd: hwnd,
                uID: uid,
                guidItem: unsafe { std::mem::zeroed() },
            };
            let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            if unsafe { Shell_NotifyIconGetRect(&id, &mut rect) } == S_OK {
                return Some((hwnd as isize, uid));
            }
        }
    }
}

#[cfg(windows)]
fn bubble(title: &str, body: &str, play_sound: bool) {
    use std::sync::{Mutex, OnceLock};
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::Shell::{Shell_NotifyIconW, NIM_MODIFY};

    static TRAY_REF: OnceLock<Mutex<Option<(isize, u32)>>> = OnceLock::new();
    let slot = TRAY_REF.get_or_init(|| Mutex::new(None));
    let mut guard = match slot.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };

    let send = |(hwnd, uid): (isize, u32)| -> bool {
        let nid = build_bubble_nid(hwnd as HWND, uid, title, body, play_sound);
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid) != 0 }
    };

    if let Some(target) = *guard {
        if send(target) { return; }
        *guard = None;
    }
    if let Some(target) = find_main_tray_icon() {
        if send(target) {
            *guard = Some(target);
        }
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

    #[cfg(windows)]
    #[test]
    fn bubble_nid_sets_only_info_on_existing_tray_handle() {
        use windows_sys::Win32::UI::Shell::{NIF_ICON, NIF_INFO, NIF_TIP, NIIF_NOSOUND};
        let nid = super::build_bubble_nid(0x1234 as _, 2, "额度预警", "剩余不足", false);
        assert_eq!(nid.uID, 2);
        assert_eq!(nid.uFlags, NIF_INFO);
        assert_eq!(nid.uFlags & (NIF_ICON | NIF_TIP), 0);
        assert_ne!(nid.dwInfoFlags & NIIF_NOSOUND, 0);
        // 无主托盘图标的测试进程不应查到主托盘，也绝不退化为新建空白图标。
        assert!(super::find_main_tray_icon().is_none());
    }
}
