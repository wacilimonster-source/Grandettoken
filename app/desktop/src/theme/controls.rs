//! 按钮、输入框与分段控件样式。

use iced::widget::{button::{self, Status}, container};
use iced::{Border, Color};

use super::{hexa, mix, Tokens};

/// 透明文字按钮：顶栏 / 底栏 / 图标入口（原版 `.tb` / `.ib`）。
pub fn text_btn(t: Tokens) -> impl Fn(&iced::Theme, Status) -> button::Style {
    move |_, status| {
        let (bg, color) = match status {
            Status::Disabled => (None, mix(t.tx4, t.bg2, 0.30)),
            Status::Hovered => (Some(t.hover.into()), t.tx),
            Status::Pressed => (Some(t.press.into()), t.tx),
            Status::Active => (None, t.tx2),
        };
        button::Style {
            background: bg,
            text_color: color,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 5.0.into(),
            },
            ..Default::default()
        }
    }
}

/// 同上但可标记选中态（原版 `.tb.on` / `.ib.on`：实心强调色，含悬停/按压反馈）。
pub fn text_btn_on(t: Tokens, on: bool) -> impl Fn(&iced::Theme, Status) -> button::Style {
    move |theme, status| {
        if on {
            let mut s = text_btn(t)(theme, status);
            let bg = match status {
                Status::Disabled => t.bg2,
                Status::Hovered => mix(t.ac, t.tx, 0.12),
                Status::Pressed => mix(t.ac, t.bg, 0.18),
                Status::Active => t.ac,
            };
            s.background = Some(bg.into());
            s.text_color = if status == Status::Disabled {
                mix(t.tx4, t.bg2, 0.30)
            } else {
                t.btn_text
            };
            s
        } else {
            text_btn(t)(theme, status)
        }
    }
}

/// 文本输入框：暗底 + 描边，聚焦用强调色描边（原版 `.inp` / `.ccbtns input`）。
pub fn input_style(
    t: Tokens,
) -> impl Fn(&iced::Theme, iced::widget::text_input::Status) -> iced::widget::text_input::Style {
    move |_, status| {
        use iced::widget::text_input;
        let border = match status {
            text_input::Status::Focused => t.ac,
            text_input::Status::Hovered => t.tx3,
            _ => t.line2,
        };
        text_input::Style {
            background: t.bg.into(),
            border: Border {
                color: border,
                width: 1.0,
                radius: 6.0.into(),
            },
            icon: t.tx3,
            placeholder: t.tx3,
            value: t.tx,
            selection: hexa(0xd3e6a3, 0.24),
        }
    }
}

/// 描边按钮（原版 `.btn`：悬停描边与文字提亮）。
pub fn btn_style(t: Tokens, active: bool) -> impl Fn(&iced::Theme, Status) -> button::Style {
    move |_, status| {
        let (bg, border, color) = match status {
            Status::Disabled => (t.bg2, t.line, mix(t.tx4, t.bg2, 0.30)),
            Status::Hovered => (t.bg3, t.tx3, t.tx),
            Status::Pressed => (mix(t.bg3, t.tx, 0.08), t.tx3, t.tx),
            Status::Active => (t.bg3, t.line2, t.tx2),
        };
        let (border, color) = if active && status != Status::Disabled {
            (t.ac, t.ac)
        } else {
            (border, color)
        };
        button::Style {
            background: Some(bg.into()),
            text_color: color,
            border: Border {
                color: border,
                width: 1.0,
                radius: 6.0.into(),
            },
            ..Default::default()
        }
    }
}

/// 强调实心按钮（原版 `.btn.p`：悬停掺 12% 文字色，按下略暗）。
pub fn accent_btn(t: Tokens) -> impl Fn(&iced::Theme, Status) -> button::Style {
    move |theme, status| {
        if status == Status::Disabled {
            return btn_style(t, false)(theme, status);
        }
        let bg = match status {
            Status::Hovered => mix(t.ac, t.tx, 0.12),
            Status::Pressed => mix(t.ac, t.bg, 0.18),
            _ => t.ac,
        };
        button::Style {
            background: Some(bg.into()),
            text_color: t.btn_text,
            border: Border {
                color: bg,
                width: 1.0,
                radius: 6.0.into(),
            },
            ..Default::default()
        }
    }
}

/// 小号危险按钮（原版 `.btn.s.danger`：45% 红描边 + 红字，悬停描边实红）。
pub fn danger_btn(t: Tokens) -> impl Fn(&iced::Theme, Status) -> button::Style {
    move |_, status| {
        let (bg, border) = match status {
            Status::Hovered => (t.bg3, t.bad),
            Status::Pressed => (mix(t.bg3, t.tx, 0.08), t.bad),
            _ => (t.bg3, hexa(0xef9d94, 0.45)),
        };
        button::Style {
            background: Some(bg.into()),
            text_color: t.bad,
            border: Border {
                color: border,
                width: 1.0,
                radius: 6.0.into(),
            },
            ..Default::default()
        }
    }
}

/// 分段控件按钮（原版 `.seg button`）：透明底，悬停提亮，选中实心强调色。
pub fn seg_btn_style(t: Tokens, on: bool) -> impl Fn(&iced::Theme, Status) -> button::Style {
    move |_, status| {
        let (bg, color) = match (on, status) {
            (true, Status::Hovered) => (mix(t.ac, t.tx, 0.10), t.btn_text),
            (true, Status::Pressed) => (mix(t.ac, t.bg, 0.15), t.btn_text),
            (true, _) => (t.ac, t.btn_text),
            (false, Status::Hovered) => (t.bg3, t.tx),
            (false, Status::Pressed) => (mix(t.bg3, t.tx, 0.08), t.tx),
            (false, _) => (Color::TRANSPARENT, t.tx2),
        };
        button::Style {
            background: Some(bg.into()),
            text_color: color,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 5.0.into(),
            },
            ..Default::default()
        }
    }
}

/// 分段控件外框（原版 `.seg`：页面底色 + 一圈描边）。
pub fn seg_box_style(t: Tokens) -> container::Style {
    container::Style {
        background: Some(t.bg.into()),
        text_color: Some(t.tx2),
        border: Border {
            color: t.line2,
            width: 1.0,
            radius: 8.0.into(),
        },
        ..Default::default()
    }
}

/// 卡片按钮：背景直接画在 `button` 上，悬停/按压可见（原版 `.midx-row`）。
pub fn card_btn_style(t: Tokens) -> impl Fn(&iced::Theme, Status) -> button::Style {
    move |_, status| {
        let (bg, border) = match status {
            Status::Hovered => (t.bg3, t.line2),
            Status::Pressed => (mix(t.bg3, t.tx, 0.05), t.line2),
            _ => (t.bg2, t.line),
        };
        button::Style {
            background: Some(bg.into()),
            text_color: t.tx,
            border: Border {
                color: border,
                width: 1.0,
                radius: 11.0.into(),
            },
            ..Default::default()
        }
    }
}

/// 选择芯片（原版 `.pick` / `.pick.on`）：未选灰底描边，选中淡强调底 + 强调字。
pub fn chip_btn_style(t: Tokens, on: bool) -> impl Fn(&iced::Theme, Status) -> button::Style {
    move |_, status| {
        let (bg, color, border) = match (on, status) {
            (true, _) => (t.ac_bg, t.ac, t.ac_border),
            (false, Status::Hovered) => (t.bg3, t.tx, t.line3),
            (false, Status::Pressed) => (mix(t.bg3, t.tx, 0.08), t.tx, t.line3),
            (false, _) => (t.bg3, t.tx3, t.line2),
        };
        button::Style {
            background: Some(bg.into()),
            text_color: color,
            border: Border {
                color: border,
                width: 1.0,
                radius: 999.0.into(),
            },
            ..Default::default()
        }
    }
}

/// 渠道卡右侧的显隐按钮（原版 `.eye` / `.eye.off`）。
fn eye_style(hidden: bool, t: Tokens, status: Status) -> button::Style {
    if hidden {
        // 隐藏后是「恢复」：琥珀色描边，与普通按钮区分开（Iced 0.13 的描边不支持虚线）。
        let bg = match status {
            Status::Hovered => t.hover,
            _ => Color::TRANSPARENT,
        };
        return button::Style {
            background: Some(bg.into()),
            text_color: t.warn_text,
            border: Border {
                color: t.warn_border,
                width: 1.0,
                radius: 7.0.into(),
            },
            ..Default::default()
        };
    }
    let (border, color) = match status {
        Status::Hovered => (t.tx3, t.tx),
        _ => (t.line2, t.tx2),
    };
    button::Style {
        background: Some(t.bg3.into()),
        text_color: color,
        border: Border {
            color: border,
            width: 1.0,
            radius: 7.0.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BtnTone {
    Quiet,
    Accent,
    Danger,
    Chip(bool),
    /// 渠道卡显隐：参数为「当前是否已隐藏」。
    Eye(bool),
}

/// 编译期统一按钮档位：避免 `if` 两个 `impl Fn` 类型不兼容（也保证没有默认蓝）。
pub fn btn_tone(t: Tokens, tone: BtnTone) -> impl Fn(&iced::Theme, Status) -> button::Style {
    move |theme, status| match tone {
        BtnTone::Quiet => btn_style(t, false)(theme, status),
        BtnTone::Accent => accent_btn(t)(theme, status),
        BtnTone::Danger => danger_btn(t)(theme, status),
        BtnTone::Chip(on) => chip_btn_style(t, on)(theme, status),
        BtnTone::Eye(hidden) => eye_style(hidden, t, status),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::DARK;

    #[test]
    fn input_style_focus_uses_accent_and_idle_uses_line() {
        let focused = input_style(DARK)(
            &iced::Theme::Dark,
            iced::widget::text_input::Status::Focused,
        );
        assert_eq!(focused.border.color, DARK.ac);
        let idle = input_style(DARK)(
            &iced::Theme::Dark,
            iced::widget::text_input::Status::Active,
        );
        assert_eq!(idle.border.color, DARK.line2);
        assert_eq!(idle.value, DARK.tx);
    }

    #[test]
    fn quiet_button_hover_lifts_border_and_text_like_legacy() {
        let idle = btn_style(DARK, false)(&iced::Theme::Dark, Status::Active);
        assert_eq!(idle.border.color, DARK.line2);
        assert_eq!(idle.text_color, DARK.tx2);
        let hovered = btn_style(DARK, false)(&iced::Theme::Dark, Status::Hovered);
        assert_eq!(hovered.border.color, DARK.tx3);
        assert_eq!(hovered.text_color, DARK.tx);
    }

    #[test]
    fn disabled_primary_button_no_longer_looks_clickable() {
        let style = accent_btn(DARK);
        let active = style(&iced::Theme::Dark, Status::Active);
        let disabled = style(&iced::Theme::Dark, Status::Disabled);
        assert_eq!(active.background, Some(DARK.ac.into()));
        assert_eq!(disabled.background, Some(DARK.bg2.into()));
        assert_ne!(active.text_color, disabled.text_color);
    }

    #[test]
    fn eye_button_states_match_legacy_look() {
        let shown = btn_tone(DARK, BtnTone::Eye(false))(&iced::Theme::Dark, Status::Active);
        assert_eq!(shown.border.color, DARK.line2);
        assert_eq!(shown.text_color, DARK.tx2);
        let hovered = btn_tone(DARK, BtnTone::Eye(false))(&iced::Theme::Dark, Status::Hovered);
        assert_eq!(hovered.border.color, DARK.tx3);
        let hidden = btn_tone(DARK, BtnTone::Eye(true))(&iced::Theme::Dark, Status::Active);
        assert_eq!(hidden.text_color, DARK.warn_text);
        assert_eq!(hidden.border.color, DARK.warn_border);
    }
}
