//! 深色设计令牌与共用界面样式。

mod controls;
mod typography;

pub use controls::*;
pub use typography::*;

use iced::widget::container;
use iced::{Border, Color};

#[cfg(test)]
pub(crate) fn test_renderer() -> iced::Renderer {
    iced::Renderer::Secondary(iced_tiny_skia::Renderer::new(UI_FONT, 13.0.into()))
}

pub fn iced_theme(_: &crate::DesktopApp) -> iced::Theme {
    iced::Theme::Dark
}

pub fn window_style(_: &crate::DesktopApp, theme: &iced::Theme) -> iced::application::Appearance {
    use iced::application::DefaultStyle;

    // Iced 会为每块重绘区域清屏，不再另画一次整窗底色。
    iced::application::Appearance {
        background_color: DARK.bg,
        ..theme.default_style()
    }
}

/// 颜色线性混合（`t` 为第二色的占比）。
pub fn mix(a: Color, b: Color, t: f32) -> Color {
    Color {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

pub const fn hex(rgb: u32) -> Color {
    Color::from_rgb(
        ((rgb >> 16) & 0xFF) as f32 / 255.0,
        ((rgb >> 8) & 0xFF) as f32 / 255.0,
        (rgb & 0xFF) as f32 / 255.0,
    )
}

pub const fn hexa(rgb: u32, a: f32) -> Color {
    Color::from_rgba(
        ((rgb >> 16) & 0xFF) as f32 / 255.0,
        ((rgb >> 8) & 0xFF) as f32 / 255.0,
        (rgb & 0xFF) as f32 / 255.0,
        a,
    )
}

#[derive(Debug, Clone, Copy)]
pub struct Tokens {
    pub bg: Color,
    pub bg2: Color,
    pub bg3: Color,
    pub line: Color,
    pub line2: Color,
    /// 悬停描边（原版 `.pick:hover{border-color:#55617d}`）
    pub line3: Color,
    pub tx: Color,
    pub tx2: Color,
    pub tx3: Color,
    pub tx4: Color,
    pub ok: Color,
    pub warn: Color,
    pub bad: Color,
    pub ac: Color,
    /// 选中芯片的描边：强调色 45%（原版 `color-mix(in srgb,var(--ac) 45%,transparent)`）
    pub ac_border: Color,
    /// 「恢复」按钮与隐藏提示条的琥珀色（原版 `.eye.off` / `.restorebar`）
    pub warn_text: Color,
    pub warn_border: Color,
    pub warn_bg: Color,
    pub bad_bg: Color,
    pub ac_bg: Color,
    /// 开关轨道的选中底色（原版 `.sw.on{background:color-mix(in srgb,var(--ac) 32%,transparent)}`）
    pub ac_track: Color,
    pub btn_text: Color,
    pub hover: Color,
    pub press: Color,
}

/// 原生版唯一的配色（原版 `:root` 深色令牌）。
pub const DARK: Tokens = Tokens {
    bg: hex(0x15181b),
    bg2: hex(0x1d2125),
    bg3: hex(0x262b30),
    line: hex(0x30363b),
    line2: hex(0x3a4147),
    line3: hex(0x55617d),
    tx: hex(0xf0f2ed),
    tx2: hex(0xafb8bb),
    tx3: hex(0x97a2a7),
    // 次要说明也常以小字出现在 bg3 上，不能只在页面底色上够亮。
    tx4: hex(0x89959a),
    ok: hex(0x8bc9a2),
    warn: hex(0xedc185),
    bad: hex(0xef9d94),
    ac: hex(0xd3e6a3),
    ac_border: hexa(0xd3e6a3, 0.45),
    warn_text: hex(0xf0c67a),
    warn_border: hex(0x7a6234),
    warn_bg: hexa(0xedc185, 0.07),
    bad_bg: hexa(0xef9d94, 0.08),
    ac_bg: hexa(0xd3e6a3, 0.07),
    ac_track: hexa(0xd3e6a3, 0.32),
    btn_text: hex(0x25301c),
    hover: hexa(0xffffff, 0.07),
    press: hexa(0xffffff, 0.11),
};

/// 字号倍率：md=1.0 / lg=1.15 / xl=1.30。
pub fn scale_of(font_scale: &str) -> f32 {
    match font_scale {
        "lg" => 1.15,
        "xl" => 1.30,
        _ => 1.0,
    }
}

pub fn card_style(t: Tokens) -> container::Style {
    container::Style {
        background: Some(t.bg2.into()),
        text_color: Some(t.tx),
        border: Border {
            color: t.line,
            width: 1.0,
            radius: 10.0.into(),
        },
        ..Default::default()
    }
}

/// 隐藏渠道提示条（原版 `.restorebar`）。
pub fn restore_bar_style(t: Tokens) -> container::Style {
    container::Style {
        background: Some(hex(0x241d12).into()),
        text_color: Some(t.warn_text),
        border: Border {
            color: t.warn_border,
            width: 1.0,
            radius: 8.0.into(),
        },
        ..Default::default()
    }
}

pub fn surface_style(t: Tokens) -> container::Style {
    container::Style {
        text_color: Some(t.tx),
        border: Border {
            color: t.line,
            width: 1.0,
            radius: 0.0.into(),
        },
        ..Default::default()
    }
}
