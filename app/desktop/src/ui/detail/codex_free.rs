//! Codex 免费版说明卡（窗口本体由 `usage::windows_section` 绘制，与付费版共享进度条与本地时区表头）。

use iced::widget::{column, container, row, Space};
use iced::{Alignment, Border, Element, Length};
use tokenscope_core::fetch::ChannelView;

use crate::theme::{body_px, txt as text, Tokens};
use crate::ui::fmt;
use crate::Msg;

/// 免费版边界卡：只说明实时套餐是 free（无周额度、无 5 小时窗、无重置卡与套餐计划）。
pub fn free_section<'a>(t: Tokens, u: f32, c: &'a ChannelView) -> Element<'a, Msg> {
    let w = tokenscope_core::view::binding_window(c)
        .or_else(|| c.windows.iter().find(|w| w.key == "monthly"))
        .or_else(|| c.windows.first());
    let reset = w
        .and_then(|w| w.resets_at.as_deref())
        .and_then(|raw| chrono::DateTime::parse_from_rfc3339(raw).ok())
        .map(|d| d.timestamp());
    let label = w.map(|w| w.label.as_str()).unwrap_or("月");
    let reset_part = reset
        .map(|at| format!("，下次重置 {} {}", fmt::local_mmdd(at), fmt::local_hhmm(at)))
        .unwrap_or_default();
    let note = format!(
        "实时套餐是 free：只有{label}额度窗{reset_part}。周额度、5 小时窗和重置卡都不适用。"
    );
    container(
        column![
            row![
                text("ChatGPT 免费版").size(body_px(11.5, u)).color(t.tx),
                Space::with_width(Length::Fill),
                text("无周额度 · 无重置卡").size(body_px(10.5, u)).color(t.tx3),
            ]
            .align_y(Alignment::Center),
            text(note).size(body_px(10.5, u)).color(t.tx2),
        ]
        .spacing(4),
    )
    .padding([9, 12])
    .width(Length::Fill)
    .style(move |_| container::Style {
        background: Some(t.bg2.into()),
        border: Border {
            color: t.line,
            width: 1.0,
            radius: 10.0.into(),
        },
        ..Default::default()
    })
    .into()
}
