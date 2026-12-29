//! 刷新与启动页（开机与更新 / 快捷键）。
//! 取数频率使用默认值（展开 60 秒 / 折叠 300 秒 / 连续失败退避 900 秒）；MiniMax 凭据默认自动续期。

use iced::widget::{button, column, container, row, Space};
use iced::{Alignment, Element, Length};
use tokenscope_core::config::Config;

use crate::run_state::RunState;
use crate::theme::{self, body_px, px, semibold, txt as text, Tokens};
use crate::ui::widgets::switch;
use crate::Msg;

pub struct RunCtx<'a> {
    pub cfg: &'a Config,
    pub state: &'a RunState,
}

fn section<'a>(t: Tokens, u: f32, title: &'a str) -> Element<'a, Msg> {
    container(semibold(title, body_px(12.0, u)).color(t.tx2))
        .padding(iced::Padding {
            top: px(10.0, u),
            right: 0.0,
            bottom: px(2.0, u),
            left: 0.0,
        })
        .into()
}

fn divider<'a>(t: Tokens) -> Element<'a, Msg> {
    container(Space::with_height(Length::Fixed(1.0)))
        .width(Length::Fill)
        .height(Length::Fixed(1.0))
        .style(move |_| container::Style {
            background: Some(t.line.into()),
            ..Default::default()
        })
        .into()
}

fn field_row<'a>(
    t: Tokens,
    u: f32,
    title: &'a str,
    desc: impl Into<String>,
    control: Element<'a, Msg>,
) -> Element<'a, Msg> {
    let desc = desc.into();
    let mut left = column![text(title).size(body_px(12.5, u)).color(t.tx)].spacing(2);
    if !desc.is_empty() {
        left = left.push(text(desc).size(body_px(10.5, u)).color(t.tx3));
    }
    column![
        container(
            row![left.width(Length::Fill), control]
                .spacing(8)
                .align_y(Alignment::Center),
        )
        .padding([px(8.0, u), 0.0])
        .width(Length::Fill),
        divider(t),
    ]
    .spacing(0)
    .into()
}

fn hotkey_label(chord: &str) -> String {
    if chord.is_empty() {
        "未设置".into()
    } else {
        crate::hotkey::display_label(chord)
    }
}

fn hotkey_description(s: &RunState, saved: &str) -> String {
    if s.hotkey_pending {
        return "正在应用快捷键，请稍候".into();
    }
    if s.hotkey_recording {
        return "请直接按下组合键；Esc 取消录制".into();
    }
    match s.hotkey.as_deref() {
        Some(active) if crate::hotkey::same_chord(active, saved) => {
            "点框后直接按组合键，应用并保存".into()
        }
        Some(active) => format!(
            "当前生效：{}；已保存：{}",
            hotkey_label(active),
            hotkey_label(saved)
        ),
        None => format!("未能确认实际注册；已保存：{}", hotkey_label(saved)),
    }
}

pub fn view<'a>(t: Tokens, u: f32, ctx: RunCtx<'a>) -> Element<'a, Msg> {
    let c = ctx.cfg;
    let s = ctx.state;
    let has_hotkey = !c.hotkey.is_empty()
        || s.hotkey.as_deref().is_some_and(|h| !h.is_empty());

    let mut col = column![
        section(t, u, "开机与更新"),
        field_row(
            t,
            u,
            "开机自启（静默进托盘）",
            "",
            switch(t, u, c.autostart, Msg::ToggleAutostart),
        ),
        field_row(
            t,
            u,
            "自动检查更新",
            "每 24 小时最多问一次服务器",
            switch(t, u, c.auto_check_update, Msg::ToggleAutoUpdate),
        ),
        section(t, u, "快捷键"),
        field_row(
            t,
            u,
            "显示 / 隐藏面板",
            hotkey_description(s, &c.hotkey),
            row![
                button(
                    text(if s.hotkey_pending {
                        "应用中…".to_string()
                    } else if s.hotkey_recording {
                        "请按下组合键…".to_string()
                    } else if let Some(active) = s.hotkey.as_deref() {
                        hotkey_label(active)
                    } else {
                        "未确认".to_string()
                    })
                    .size(body_px(11.5, u))
                    .color(if s.hotkey_recording { t.ac } else { t.tx }),
                )
                .on_press_maybe((!s.hotkey_pending).then_some(Msg::HotkeyRecordToggle))
                .style(theme::btn_tone(
                    t,
                    theme::BtnTone::Chip(s.hotkey_recording),
                ))
                .padding([4, 10]),
                button(text("清除").size(body_px(10.5, u)))
                    .on_press_maybe((!s.hotkey_pending && has_hotkey).then_some(Msg::ClearHotkey))
                    .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                    .padding([3, 7]),
            ]
            .spacing(4)
            .align_y(Alignment::Center)
            .into(),
        ),
    ]
    .spacing(2);
    if s.hotkey_recording && !s.hotkey_reject_hint.is_empty() {
        col = col.push(
            container(
                text(&s.hotkey_reject_hint)
                    .size(body_px(10.5, u))
                    .color(t.warn),
            )
            .padding([px(4.0, u), 0.0]),
        );
    }
    col.into()
}
