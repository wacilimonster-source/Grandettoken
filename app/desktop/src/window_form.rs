//! 窗口六态形态机与固定尺寸计算（对应 `app/src/app-window.js` 与 `check-css-forms` 约束）。

use iced::Size;

use crate::theme::scale_of;

/// 窗口与显示器工作区之间保留的安全边距（逻辑 px），避免底栏贴死任务栏。
pub const WORK_AREA_MARGIN: f32 = 16.0;
/// 面板的最小可用逻辑高度；紧凑条/胶囊保持自身固有高度。
pub const PANEL_MIN_HEIGHT: f32 = 420.0;

/// 把逻辑尺寸夹进工作区逻辑尺寸，四边留出安全边距。
/// 只依赖纯数值，便于在无显示器的 CI 上覆盖 DPI/任务栏边界。
pub fn clamp_logical_size_to_work_area(size: Size, work_area: Size) -> Size {
    let max_w = (work_area.width - WORK_AREA_MARGIN).max(1.0);
    let max_h = (work_area.height - WORK_AREA_MARGIN).max(1.0);
    Size::new(size.width.clamp(1.0, max_w), size.height.clamp(1.0, max_h))
}

/// 在工作区夹紧基础上保证最小高度；工作区本身更矮时以工作区上限为准。
pub fn clamp_logical_size_with_min(size: Size, work_area: Size, min_height: f32) -> Size {
    let clamped = clamp_logical_size_to_work_area(size, work_area);
    let max_h = (work_area.height - WORK_AREA_MARGIN).max(1.0);
    Size::new(clamped.width, clamped.height.max(min_height.min(max_h)))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelLayout {
    Single,
    Double,
    Thumbnail,
}

impl PanelLayout {
    pub fn parse(raw: &str) -> Self {
        match raw {
            "double" => Self::Double,
            "thumbnail" => Self::Thumbnail,
            _ => Self::Single,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Single => "single",
            Self::Double => "double",
            Self::Thumbnail => "thumbnail",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowForm {
    Panel,
    Compact,
    Pill,
}

impl WindowForm {
    pub fn resolve(raw: &str, compact_enabled: bool) -> Self {
        match raw {
            "compact" if compact_enabled => Self::Compact,
            "pill" => Self::Pill,
            _ => Self::Panel,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Panel => "panel",
            Self::Compact => "compact",
            Self::Pill => "pill",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockSide {
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowMachine {
    pub form: WindowForm,
    pub layout: PanelLayout,
    pub docked: Option<DockSide>,
    pub dock_open: bool,
    pub peek_open: bool,
    pub visible: bool,
    pub manage_open: bool,
}

impl Default for WindowMachine {
    fn default() -> Self {
        Self {
            form: WindowForm::Panel,
            layout: PanelLayout::Single,
            docked: None,
            dock_open: false,
            peek_open: false,
            visible: true,
            manage_open: false,
        }
    }
}

impl WindowMachine {
    /// 切换形态时自动收回速览卡片并在非面板形态关闭设置页。
    pub fn switch_form(&mut self, next: WindowForm, compact_enabled: bool) {
        let resolved = if next == WindowForm::Compact && !compact_enabled {
            WindowForm::Panel
        } else {
            next
        };
        self.peek_open = false;
        if resolved != WindowForm::Panel {
            self.manage_open = false;
        }
        self.form = resolved;
    }

    /// 计算当前形态的逻辑窗口尺寸（与 `v0.3.89` 零透明边距尺寸完全一致）。
    pub fn logical_size(&self, font_scale: &str, compact_w: f32, pill_w: f32, peek_h: f32) -> Size {
        let u = scale_of(font_scale);
        if self.docked.is_some() && !self.dock_open {
            return Size::new(8.0, (64.0 * u).round());
        }
        match self.form {
            WindowForm::Panel => {
                let (cw, ch) = match self.layout {
                    PanelLayout::Double => (860.0, 820.0),
                    PanelLayout::Single | PanelLayout::Thumbnail => (480.0, 820.0),
                };
                Size::new((cw * u).round(), (ch * u).round())
            }
            WindowForm::Compact => {
                let w = compact_w.clamp((220.0 * u).round(), (580.0 * u).round());
                Size::new(w, (46.0 * u).round())
            }
            WindowForm::Pill => {
                let w = pill_w.clamp((104.0 * u).round(), (280.0 * u).round());
                let h = (46.0 * u).round() + if self.peek_open { peek_h } else { 0.0 };
                Size::new(w, h)
            }
        }
    }

    /// 面板至少保留 420 逻辑高；吸附收起条、紧凑条与胶囊不套用此下限。
    pub fn min_logical_height(&self) -> f32 {
        if self.docked.is_some() && !self.dock_open {
            1.0
        } else if self.form == WindowForm::Panel {
            PANEL_MIN_HEIGHT
        } else {
            1.0
        }
    }

    /// 形态机视角下的工作区夹紧：面板补足最小高度，其余形态只做上限收缩。
    pub fn clamp_to_work_area(&self, size: Size, work_area: Size) -> Size {
        clamp_logical_size_with_min(size, work_area, self.min_logical_height())
    }

    /// 形态门不变量：当前只允许一个主视图容器可见。
    pub fn active_surface(&self) -> &'static str {
        if self.docked.is_some() && !self.dock_open {
            "dock_strip"
        } else if self.manage_open && self.form == WindowForm::Panel {
            "manage"
        } else {
            match self.form {
                WindowForm::Panel => "panel",
                WindowForm::Compact => "compact",
                WindowForm::Pill => "pill",
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_gate_falls_back_to_panel_when_disabled() {
        assert_eq!(WindowForm::resolve("compact", false), WindowForm::Panel);
        assert_eq!(WindowForm::resolve("compact", true), WindowForm::Compact);
        let mut m = WindowMachine::default();
        m.manage_open = true;
        m.switch_form(WindowForm::Pill, false);
        assert!(!m.manage_open);
        assert_eq!(m.active_surface(), "pill");
    }

    #[test]
    fn fixed_layout_sizes_scale_by_font_scale() {
        let mut m = WindowMachine::default();
        assert_eq!(m.logical_size("md", 380.0, 200.0, 0.0), Size::new(480.0, 820.0));
        m.layout = PanelLayout::Double;
        assert_eq!(m.logical_size("md", 380.0, 200.0, 0.0), Size::new(860.0, 820.0));
        m.layout = PanelLayout::Single;
        assert_eq!(m.logical_size("lg", 380.0, 200.0, 0.0), Size::new(552.0, 943.0));
        m.docked = Some(DockSide::Right);
        assert_eq!(m.active_surface(), "dock_strip");
        assert_eq!(m.logical_size("md", 380.0, 200.0, 0.0).width, 8.0);
    }

    #[test]
    fn normal_1080p_work_area_does_not_shrink_panel() {
        let m = WindowMachine::default();
        let requested = m.logical_size("md", 380.0, 200.0, 0.0);
        let work = Size::new(1920.0, 1080.0);
        assert_eq!(m.clamp_to_work_area(requested, work), Size::new(480.0, 820.0));

        // 紧凑条/胶囊的 46px 固有高度不能被面板的 420 下限抬起来。
        let mut compact = WindowMachine::default();
        compact.form = WindowForm::Compact;
        let requested = compact.logical_size("md", 380.0, 200.0, 0.0);
        assert_eq!(compact.clamp_to_work_area(requested, work), requested);
    }

    #[test]
    fn lg_panel_at_125_percent_is_clamped_to_work_area_height() {
        let m = WindowMachine::default();
        let requested = m.logical_size("lg", 380.0, 200.0, 0.0);
        assert_eq!(requested, Size::new(552.0, 943.0));

        // 2048x1152 物理工作区 @125%：原版 943 逻辑高会变成 1179 物理像素。
        let scale = 1.25;
        assert!(requested.height * scale > 1152.0);
        let work = Size::new(2048.0 / scale, 1152.0 / scale);
        let clamped = m.clamp_to_work_area(requested, work);

        assert!(clamped.height <= work.height - WORK_AREA_MARGIN + 0.01);
        assert!((clamped.height - 905.6).abs() < 0.05);
        let physical_h = (clamped.height * scale).round() as i32;
        assert!(physical_h <= 1152);
        assert!(clamped.height >= PANEL_MIN_HEIGHT);
    }

    #[test]
    fn panel_min_height_applies_but_never_exceeds_work_area() {
        let m = WindowMachine::default();
        let clamped = m.clamp_to_work_area(Size::new(480.0, 100.0), Size::new(1920.0, 1080.0));
        assert_eq!(clamped.height, PANEL_MIN_HEIGHT);
        // 工作区本身不足 420+16 时，只能取工作区上限，不能把底栏顶出去。
        let clamped = m.clamp_to_work_area(Size::new(480.0, 100.0), Size::new(1920.0, 300.0));
        assert_eq!(clamped.height, 284.0);
    }

    #[test]
    fn clamp_uses_work_area_not_full_screen_height() {
        // 1080p 屏幕扣掉 40px 任务栏后只剩 1040；按整屏夹会错误地留下 1064。
        let work = Size::new(1920.0, 1040.0);
        let clamped = clamp_logical_size_to_work_area(Size::new(480.0, 1060.0), work);
        assert_eq!(clamped.height, 1024.0);
        assert_eq!(clamped.width, 480.0);
        assert_ne!(clamped.height, 1064.0);
    }
}
