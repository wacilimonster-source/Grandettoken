//! 窗口尺寸计算（从 `app.rs` 拆出，保证单文件 ≤480 行）。

use crate::theme::scale_of;
use crate::window_form::WindowForm;
use crate::DesktopApp;

impl DesktopApp {
    pub fn compact_width(&self) -> f32 {
        let u = scale_of(&self.cfg.font_scale);
        let now = tokenscope_core::fetch::now_ts();
        // 紧凑条不套用面板的临期筛选。
        crate::ui::home::compact::desired_width(
            &self.snapshot.channels,
            self.snapshot.home.as_deref(),
            &self.cfg,
            now,
            false,
            u,
        )
    }

    fn pill_width(&self) -> f32 {
        let u = scale_of(&self.cfg.font_scale);
        let now = tokenscope_core::fetch::now_ts();
        let seq = crate::ui::home::pill::sequence(
            &self.snapshot.channels,
            self.snapshot.home.as_deref(),
            &self.cfg,
        );
        let c = crate::ui::home::pill::pick(&seq, self.snapshot.home.as_deref(), self.pill_index);
        let base = crate::ui::home::pill::desired_width(
            c,
            self.snapshot.home.as_deref(),
            &self.cfg,
            now,
            u,
        );
        if self.win.peek_open && self.win.form == WindowForm::Pill {
            base.max((220.0 * u).round())
        } else {
            base
        }
    }

    pub fn form_logical_size(&self) -> iced::Size {
        let u = scale_of(&self.cfg.font_scale);
        let peek_h = if self.win.peek_open && self.win.form == WindowForm::Pill {
            92.0 * u
        } else {
            0.0
        };
        self.win.logical_size(
            &self.cfg.font_scale,
            self.compact_width(),
            self.pill_width(),
            peek_h,
        )
    }

    /// 拖动停稳后仅在工作区变化（例如跨屏/DPI 变动）导致尺寸需要调整时才发 `ResizeTo`，
    /// 同屏连续拖动不触发无谓 resize 与 1500ms `self_move_until` 屏蔽期。
    pub fn fit_if_needed(&self) -> iced::Task<crate::Msg> {
        if self.win.docked.is_some() && !self.win.dock_open {
            return iced::Task::none();
        }
        let size = self.form_logical_size();
        let min_height = self.win.min_logical_height();
        iced::window::get_latest().and_then(move |id| {
            iced::window::run_with_handle(id, move |handle| {
                if let raw_window_handle::RawWindowHandle::Win32(w) = handle.as_raw() {
                    let hwnd = w.hwnd.get();
                    let (tw, th) =
                        crate::win32::clamp_logical_size(hwnd, size.width, size.height, min_height);
                    if let (Some((_, _, cw, ch)), Some(area)) =
                        (crate::win32::window_rect(hwnd), crate::win32::work_area(hwnd))
                    {
                        let ew = (tw * area.scale).round() as i32;
                        let eh = (th * area.scale).round() as i32;
                        if (cw - ew).abs() <= 1 && (ch - eh).abs() <= 1 {
                            return None;
                        }
                    }
                    Some((tw, th))
                } else {
                    None
                }
            })
            .map(|res| match res {
                Some((w, h)) => crate::Msg::ResizeTo(w, h),
                None => crate::Msg::Noop,
            })
        })
    }
}

/// 视图刷新节拍（毫秒）：只给真正有时效元素的形态用短周期，静置态不重建整棵树。
pub(crate) fn tick_interval_ms(
    form: WindowForm,
    dock_strip: bool,
    peek_open: bool,
    detail_open: bool,
    sync_cooldown: bool,
    tray_cycle: bool,
    dwell_sec: u64,
) -> u64 {
    if peek_open {
        return 1000;
    }
    if detail_open || sync_cooldown {
        return 5_000;
    }
    let dwell = dwell_sec.clamp(4, 60) * 1000;
    if tray_cycle || (form == WindowForm::Pill && !dock_strip) {
        return dwell;
    }
    30_000
}

#[cfg(test)]
mod tick_tests {
    use super::*;
    #[test]
    fn tick_ms_interval_matches_window_activity() {
        let t = |f: WindowForm, strip: bool, peek: bool, detail: bool, cool: bool, tray: bool, dwell: u64| {
            tick_interval_ms(f, strip, peek, detail, cool, tray, dwell)
        };
        assert_eq!(t(WindowForm::Panel, false, false, false, false, false, 8), 30_000);
        assert_eq!(t(WindowForm::Pill, true, false, false, false, false, 8), 30_000);
        assert_eq!(t(WindowForm::Compact, false, false, false, false, false, 8), 30_000);
        assert_eq!(t(WindowForm::Pill, false, false, false, false, false, 8), 8_000);
        assert_eq!(t(WindowForm::Panel, false, false, false, false, true, 8), 8_000);
        assert_eq!(t(WindowForm::Pill, false, false, false, false, false, 1), 4_000);
        assert_eq!(t(WindowForm::Pill, false, false, false, false, false, 300), 60_000);
        assert_eq!(t(WindowForm::Pill, false, true, false, false, false, 8), 1_000);
        assert_eq!(t(WindowForm::Panel, false, false, true, false, true, 8), 5_000);
        assert_eq!(t(WindowForm::Panel, false, false, false, true, false, 8), 5_000);
    }
}
