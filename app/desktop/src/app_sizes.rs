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
