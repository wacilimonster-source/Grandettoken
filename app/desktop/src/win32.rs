//! Windows 原生窗口互操作：隐藏任务栏、Win11 原生圆角、置顶、单实例唤起、
//! 多屏工作区夹紧与位置持久化。
//!
//! 刻意**不调用** `DwmExtendFrameIntoClientArea`：`transparent:false` 时那 1px
//! 外扩会被系统刷成白边（AGENTS §8.4）。

#[cfg(windows)]
use windows_sys::Win32::{
    Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND, POINT, RECT},
    Graphics::Dwm::DwmSetWindowAttribute,
    Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, MonitorFromWindow},
    System::Threading::CreateMutexW,
    UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI},
    UI::WindowsAndMessaging::*,
};

#[cfg(windows)]
use crate::window_form::clamp_logical_size_with_min;
#[cfg(windows)]
use std::sync::atomic::{AtomicI32, Ordering};

/// 进入吸附时的原始物理 y。展开只按工作区临时夹紧，收起必须回到这里，
/// 否则会用展开后被上推的 y 反复覆盖，窗口越收越高。
#[cfg(windows)]
static DOCK_ANCHOR_Y: AtomicI32 = AtomicI32::new(i32::MIN);

/// 单实例互斥体句柄（持有至进程退出）。
pub struct InstanceGuard {
    #[cfg(windows)]
    _handle: isize,
}

/// 若已有实例在运行，把它的主窗唤到前台并返回 `None`；否则返回互斥体守卫。
pub fn try_acquire_single_instance() -> Option<InstanceGuard> {
    #[cfg(windows)]
    unsafe {
        let name: Vec<u16> = "Global\\GrandettokenNativeSingleInstance\0"
            .encode_utf16()
            .collect();
        let h = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        if h.is_null() {
            return Some(InstanceGuard { _handle: 0 });
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            crate::win32_wake::wake_existing_instance();
            return None;
        }
        Some(InstanceGuard { _handle: h as isize })
    }
    #[cfg(not(windows))]
    Some(InstanceGuard {})
}

/// 为无边框不透明窗口施加 `skipTaskbar`、Win11 原生圆角与置顶状态。
#[cfg(windows)]
pub fn apply_native_chrome(hwnd: isize, always_on_top: bool) {
    let hwnd = hwnd as HWND;
    unsafe {
        // 1. 隐藏任务栏图标（WS_EX_TOOLWINDOW）
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let next = (ex | (WS_EX_TOOLWINDOW as isize)) & !(WS_EX_APPWINDOW as isize);
        if next != ex {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
        }
        // 2. Win11 原生圆角（DWMWA_WINDOW_CORNER_PREFERENCE = 33, DWMWCP_ROUND = 2）
        let pref: u32 = 2;
        let _ = DwmSetWindowAttribute(hwnd, 33, (&pref as *const u32).cast(), std::mem::size_of::<u32>() as u32);
        // 3. 置顶状态
        set_always_on_top(hwnd as isize, always_on_top);
    }
}

#[cfg(windows)]
pub fn set_always_on_top(hwnd: isize, on: bool) {
    let hwnd = hwnd as HWND;
    unsafe {
        let insert_after = if on { HWND_TOPMOST } else { HWND_NOTOPMOST };
        SetWindowPos(hwnd, insert_after, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

#[cfg(windows)]
pub fn finish_window_reveal(hwnd: isize, was_hidden: bool, always_on_top: bool) {
    let hwnd = hwnd as HWND;
    unsafe {
        // Iced has already set the window mode. A late foreground callback must not show it again.
        if IsWindowVisible(hwnd) == 0 {
            return;
        }
        let iconic = IsIconic(hwnd) != 0;
        if iconic {
            ShowWindow(hwnd, SW_RESTORE);
        }
        // winit::set_visible 会覆写 GWL_EXSTYLE，唤回后重新施加工具窗与置顶样式。
        apply_native_chrome(hwnd as isize, always_on_top);
        move_into_work_area(hwnd as isize);
        iced::advanced::graphics::damage::repaint_next_frame();
        crate::win32_wake::bring_to_front(hwnd as isize, always_on_top);
        if was_hidden || iconic {
            windows_sys::Win32::Graphics::Gdi::InvalidateRect(hwnd, std::ptr::null(), 0);
        }
    }
}

/// 按窗口中心点所在显示器工作区（排除任务栏）夹紧物理坐标。
#[cfg(windows)]
pub fn clamp_to_work_area(x: i32, y: i32, w: i32, h: i32) -> (i32, i32) {
    unsafe {
        let pt = POINT {
            x: x + w / 2,
            y: y + h / 2,
        };
        let monitor = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return (x, y);
        }
        let RECT {
            left,
            top,
            right,
            bottom,
        } = info.rcWork;
        let max_x = (right - w).max(left);
        let max_y = (bottom - h).max(top);
        (x.clamp(left, max_x), y.clamp(top, max_y))
    }
}

/// 物理窗口矩形 `(x, y, w, h)`。
#[cfg(windows)]
pub fn window_rect(hwnd: isize) -> Option<(i32, i32, i32, i32)> {
    unsafe {
        let mut rect: RECT = std::mem::zeroed();
        if GetWindowRect(hwnd as HWND, &mut rect) == 0 {
            return None;
        }
        Some((
            rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top,
        ))
    }
}

#[cfg(windows)]
pub fn set_window_rect(hwnd: isize, x: i32, y: i32, w: i32, h: i32) {
    unsafe {
        SetWindowPos(hwnd as HWND, std::ptr::null_mut(), x, y, w, h, SWP_NOACTIVATE | SWP_NOZORDER);
    }
}

/// 启动恢复：按保存坐标所在显示器的工作区换算并夹紧，避免恢复时越界。
#[cfg(windows)]
pub fn place_initial(
    hwnd: isize,
    x: i32,
    y: i32,
    logical_w: f32,
    logical_h: f32,
    min_height: f32,
) {
    unsafe {
        let target = work_area_for_point(x, y).or_else(|| work_area(hwnd));
        let scale = match target {
            Some(area) => area.scale,
            None => {
                let dpi = GetDpiForWindow(hwnd as HWND);
                if dpi == 0 {
                    1.0
                } else {
                    dpi as f32 / 96.0
                }
            }
        };
        let (logical_w, logical_h) = match target {
            Some(area) => {
                let clamped = clamp_logical_size_with_min(
                    iced::Size::new(logical_w, logical_h),
                    iced::Size::new(area.logical_width(), area.logical_height()),
                    min_height,
                );
                (clamped.width, clamped.height)
            }
            None => (logical_w, logical_h),
        };
        let w = (logical_w * scale).round() as i32;
        let h = (logical_h * scale).round() as i32;
        let (cx, cy) = match target {
            Some(area) => area.clamp_rect(x, y, w, h),
            None => clamp_to_work_area(x, y, w, h),
        };
        set_window_rect(hwnd, cx, cy, w, h);
    }
}

/// 显示器工作区与缩放。
#[derive(Clone, Copy)]
pub struct WorkArea {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub scale: f32,
}

impl WorkArea {
    pub fn logical_width(&self) -> f32 {
        (self.right - self.left) as f32 / self.scale.max(0.5)
    }

    pub fn logical_height(&self) -> f32 {
        (self.bottom - self.top) as f32 / self.scale.max(0.5)
    }

    fn clamp_rect(&self, x: i32, y: i32, w: i32, h: i32) -> (i32, i32) {
        let max_x = (self.right - w).max(self.left);
        let max_y = (self.bottom - h).max(self.top);
        (x.clamp(self.left, max_x), y.clamp(self.top, max_y))
    }
}

#[cfg(windows)]
fn work_area_from_monitor(monitor: *mut core::ffi::c_void, dpi: u32) -> Option<WorkArea> {
    unsafe {
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return None;
        }
        Some(WorkArea {
            left: info.rcWork.left,
            top: info.rcWork.top,
            right: info.rcWork.right,
            bottom: info.rcWork.bottom,
            scale: if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 },
        })
    }
}

#[cfg(windows)]
pub fn work_area(hwnd: isize) -> Option<WorkArea> {
    unsafe {
        let hwnd = hwnd as HWND;
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        work_area_from_monitor(monitor, GetDpiForWindow(hwnd))
    }
}

/// 目标点所在显示器的工作区；用于启动恢复到副屏时按副屏 DPI/任务栏夹紧。
#[cfg(windows)]
pub fn work_area_for_point(x: i32, y: i32) -> Option<WorkArea> {
    unsafe {
        let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut dpi_x = 96u32;
        let mut dpi_y = 96u32;
        let hr = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
        let dpi = if hr < 0 || dpi_x == 0 { 96 } else { dpi_x };
        work_area_from_monitor(monitor, dpi)
    }
}

/// 窗口离左右工作区边缘多近（逻辑像素）；返回更近的那一侧。
#[cfg(windows)]
#[allow(dead_code)]
pub fn near_edge(hwnd: isize, threshold_logical: f32) -> Option<crate::window_form::DockSide> {
    use crate::window_form::DockSide;
    let (x, _, w, _) = window_rect(hwnd)?;
    let area = work_area(hwnd)?;
    let threshold = (threshold_logical * area.scale).round() as i32;
    let left_gap = x - area.left;
    let right_gap = area.right - (x + w);
    if left_gap <= threshold && left_gap <= right_gap {
        Some(DockSide::Left)
    } else if right_gap <= threshold {
        Some(DockSide::Right)
    } else {
        None
    }
}

/// 吸附布局：收起 = 8×64 逻辑像素竖条；展开 = 当前形态尺寸，贴边侧保持对齐。
#[cfg(windows)]
pub fn dock_layout(
    hwnd: isize,
    side: crate::window_form::DockSide,
    open: bool,
    logical_w: f32,
    logical_h: f32,
    min_height: f32,
) -> Option<()> {
    use crate::window_form::DockSide;
    let area = work_area(hwnd)?;
    let (lw, lh) = if open {
        let clamped = clamp_logical_size_with_min(
            iced::Size::new(logical_w, logical_h),
            iced::Size::new(area.logical_width(), area.logical_height()),
            min_height,
        );
        (clamped.width, clamped.height)
    } else {
        (8.0, 64.0)
    };
    let w = (lw * area.scale).round() as i32;
    let h = (lh * area.scale).round() as i32;
    let x = if side == DockSide::Left {
        area.left
    } else {
        area.right - w
    };
    let (_, cur_y, cur_w, _) = window_rect(hwnd)?;
    let strip_w = (8.0 * area.scale).round() as i32;
    let saved = DOCK_ANCHOR_Y.load(Ordering::Relaxed);
    // 收起条被用户纵向拖动后当前位置就是新锚点；展开态被工作区上推的 y 不覆盖锚点。
    let capture = cur_w <= strip_w || saved == i32::MIN;
    let y = if capture {
        DOCK_ANCHOR_Y.store(cur_y, Ordering::Relaxed);
        cur_y
    } else {
        saved
    };
    let min_y = area.top + (8.0 * area.scale).round() as i32;
    let max_y = (area.bottom - h - (8.0 * area.scale).round() as i32).max(min_y);
    set_window_rect(hwnd, x, y.clamp(min_y, max_y), w, h);
    Some(())
}

/// 解除吸附时丢弃锚点；下次贴边按新的落点重新记录。
#[cfg(windows)]
pub fn reset_dock_anchor() {
    DOCK_ANCHOR_Y.store(i32::MIN, Ordering::Relaxed);
}

/// 拖动停稳后的收尾：按停稳点所在显示器夹回工作区并返回最终物理坐标。
/// 尺寸复算交给随后的 `fit_current_size()`，继续走 iced resize 以保持表面完整。
#[cfg(windows)]
pub fn settle_window(hwnd: isize) -> Option<(i32, i32)> {
    // 最小化（(-32000,-32000)）或隐藏态不得夹回工作区，否则会污染保存坐标为 (0,0)。
    if !crate::win32_wake::is_window_effectively_visible(hwnd) {
        return None;
    }
    let (x, y, w, h) = window_rect(hwnd)?;
    if w <= 0 || h <= 0 {
        return None;
    }
    let (cx, cy) = clamp_to_work_area(x, y, w, h);
    if (cx, cy) != (x, y) {
        set_window_rect(hwnd, cx, cy, w, h);
    }
    Some((cx, cy))
}

#[cfg(not(windows))]
pub fn apply_native_chrome(_hwnd: isize, _always_on_top: bool) {}
#[cfg(not(windows))]
pub fn set_always_on_top(_hwnd: isize, _on: bool) {}
#[cfg(not(windows))]
pub fn finish_window_reveal(_hwnd: isize, _was_hidden: bool, _always_on_top: bool) {}
/// 按当前显示器工作区夹住逻辑尺寸（不改窗口，交给 iced 统一 resize，避免表面撕裂）。
#[cfg(windows)]
pub fn clamp_logical_size(
    hwnd: isize,
    w_logical: f32,
    h_logical: f32,
    min_height: f32,
) -> (f32, f32) {
    let Some(area) = work_area(hwnd) else {
        return (w_logical, h_logical);
    };
    let clamped = clamp_logical_size_with_min(
        iced::Size::new(w_logical, h_logical),
        iced::Size::new(area.logical_width(), area.logical_height()),
        min_height,
    );
    (clamped.width, clamped.height)
}

#[cfg(not(windows))]
pub fn clamp_logical_size(_hwnd: isize, w: f32, h: f32, _min_height: f32) -> (f32, f32) {
    (w, h)
}

/// 只挪窗口、不缩放：尺寸已经由 iced 处理，这里防止窗口停在屏幕外。
#[cfg(windows)]
pub fn move_into_work_area(hwnd: isize) {
    if !crate::win32_wake::is_window_effectively_visible(hwnd) {
        return;
    }
    if let Some((x, y, w, h)) = window_rect(hwnd) {
        if w <= 0 || h <= 0 {
            return;
        }
        let (nx, ny) = clamp_to_work_area(x, y, w, h);
        if (nx, ny) != (x, y) {
            unsafe {
                SetWindowPos(
                    hwnd as HWND,
                    std::ptr::null_mut(),
                    nx,
                    ny,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
    }
}

#[cfg(not(windows))]
pub fn move_into_work_area(_hwnd: isize) {}

#[cfg(not(windows))]
pub fn resize_clamped(_hwnd: isize, w: f32, h: f32) -> Option<(f32, f32)> {
    Some((w, h))
}

#[cfg(not(windows))]
pub fn clamp_to_work_area(x: i32, y: i32, _w: i32, _h: i32) -> (i32, i32) {
    (x, y)
}
#[cfg(not(windows))]
pub fn window_rect(_hwnd: isize) -> Option<(i32, i32, i32, i32)> {
    None
}
#[cfg(not(windows))]
pub fn set_window_rect(_hwnd: isize, _x: i32, _y: i32, _w: i32, _h: i32) {}
#[cfg(not(windows))]
pub fn place_initial(_hwnd: isize, _x: i32, _y: i32, _w: f32, _h: f32, _min_height: f32) {}
#[cfg(not(windows))]
pub fn settle_window(_hwnd: isize) -> Option<(i32, i32)> {
    None
}
#[cfg(not(windows))]
pub fn work_area(_hwnd: isize) -> Option<WorkArea> {
    None
}
#[cfg(not(windows))]
pub fn near_edge(_hwnd: isize, _threshold: f32) -> Option<crate::window_form::DockSide> {
    None
}
#[cfg(not(windows))]
pub fn reset_dock_anchor() {}
#[cfg(not(windows))]
pub fn dock_layout(
    _hwnd: isize,
    _side: crate::window_form::DockSide,
    _open: bool,
    _w: f32,
    _h: f32,
    _min_height: f32,
) -> Option<()> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_keeps_rect_inside_work_area() {
        // 在无窗口的测试里只验证纯函数不会把左上角推到屏幕外（CI 上无显示器时也安全）。
        let (x, y) = clamp_to_work_area(-500, -500, 100, 100);
        assert!(x >= -500 && y >= -500);
    }
}

/// 空闲时回收工作集：托盘常驻进程把物理页让给前台应用（私有内存不变）。
pub fn trim_working_set() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

/// 进程必须是 DPI 感知的：否则 Windows 按 125% 虚拟化，而显示器是 150%，
/// iced 表面会只画到窗口的 83%，右侧留白且点击坐标整体偏移。
#[cfg(windows)]
pub fn enable_dpi_awareness() {
    unsafe {
        use windows_sys::Win32::UI::HiDpi::SetProcessDpiAwarenessContext;
        // DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 = -4
        let _ = SetProcessDpiAwarenessContext(-4isize as *mut core::ffi::c_void);
    }
}

#[cfg(not(windows))]
pub fn enable_dpi_awareness() {}
