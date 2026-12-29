//! 网关「模型与联调」子模块：结构化请求诊断列表（最多 50 条，含 SSE/JSON、思考/正文、工具、finishReason、tok、缓存命中率、transforms、diag_note）。

use iced::widget::{button, column, row, Space};
use iced::{Alignment, Element, Length};
use tokenscope_core::gateway::http::GatewayDiagEntry;

use crate::theme::{self, body_px, semibold, txt as text, Tokens};
use crate::Msg;

use super::gateway::card;

pub(crate) fn format_diag_meta(d: &GatewayDiagEntry) -> String {
    let mut parts = vec![
        format!("HTTP {}", d.status),
        match d.first_byte_ms {
            Some(ms) => format!("{}ms (首字 {ms}ms)", d.latency_ms),
            None => format!("{}ms", d.latency_ms),
        },
        if d.stream {
            format!("SSE {}帧", d.frame_count)
        } else {
            "JSON".into()
        },
        format!("思考 {}字 / 正文 {}字", d.thinking_chars, d.content_chars),
    ];
    if d.tool_call_count > 0 {
        parts.push(format!("工具 {}次({}字)", d.tool_call_count, d.tool_call_chars));
    }
    if let Some(fin) = d.finish_reason.as_deref().filter(|s| !s.is_empty()) {
        parts.push(format!("结束 {fin}"));
    }
    if d.prompt_tokens.is_some() || d.completion_tokens.is_some() {
        let pin = d
            .prompt_tokens
            .map(|n| n.to_string())
            .unwrap_or_else(|| "?".into());
        let pout = d
            .completion_tokens
            .map(|n| n.to_string())
            .unwrap_or_else(|| "?".into());
        parts.push(format!("tok {pin}/{pout}"));
    }
    if let Some(prompt) = d.prompt_tokens.filter(|&p| p > 0) {
        let cached = d.cached_prompt_tokens.unwrap_or(0);
        if cached > 0 || prompt >= 1024 {
            let denom = prompt.max(cached);
            let pct = ((cached as f64 / denom as f64) * 100.0).round() as u64;
            parts.push(format!("缓存命中 {pct}%"));
        }
    }
    if let Some(stable) = d.prefix_stable_pct {
        match d.prefix_first_diff.as_deref() {
            Some(diff) => parts.push(format!("前缀稳 {stable:.0}% (首变 {diff})")),
            None => parts.push(format!("前缀稳 {stable:.0}%")),
        }
    }
    if d.masked_count > 0 {
        parts.push(format!("脱敏 {}", d.masked_count));
    }
    parts.join(" · ")
}

#[allow(dead_code)]
pub(super) fn diag_card<'a>(t: Tokens, u: f32, entries: &'a [GatewayDiagEntry]) -> Element<'a, Msg> {
    let mut diag = column![
        row![
            semibold(format!("最近请求诊断（{} 条）", entries.len()), body_px(12.0, u))
                .color(t.tx),
            Space::with_width(Length::Fill),
            button(text("刷新").size(body_px(10.5, u)))
                .on_press(Msg::GatewayDiag)
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([2, 7]),
            button(text("清空").size(body_px(10.5, u)))
                .on_press(Msg::GatewayClearDiag)
                .style(theme::btn_tone(t, theme::BtnTone::Danger))
                .padding([2, 7]),
        ]
        .spacing(5)
        .align_y(Alignment::Center),
    ]
    .spacing(5);

    if entries.is_empty() {
        diag = diag.push(text("暂无诊断记录").size(body_px(10.5, u)).color(t.tx4));
    }
    for d in entries.iter().take(50) {
        let ok = (200..400).contains(&d.status);
        let agent = d
            .agent
            .as_deref()
            .filter(|a| !a.is_empty())
            .map(|a| format!(" · {a}"))
            .unwrap_or_default();
        let mut line = column![
            row![
                text(format!("{}/{}", d.channel_alias, d.model))
                    .size(body_px(11.0, u))
                    .color(t.tx)
                    .width(Length::Fill),
                text(format!(
                    "{} · {}{agent}",
                    crate::ui::fmt::local_hhmm(d.timestamp),
                    d.protocol
                ))
                .size(body_px(9.5, u))
                .color(t.tx4),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            text(format_diag_meta(d))
                .size(body_px(10.0, u))
                .color(if ok { t.tx2 } else { t.bad }),
        ]
        .spacing(2);
        if let Some(attr) = d.cache_attribution.as_deref().filter(|s| !s.is_empty()) {
            let color = if attr.contains("被破坏") || attr.contains("未命中") || attr.contains("安全拦截") {
                t.warn
            } else {
                t.tx3
            };
            line = line.push(text(attr).size(body_px(9.5, u)).color(color));
        }
        if !d.transforms.is_empty() {
            line = line.push(
                text(format!("转换：{}", d.transforms.join(", ")))
                    .size(body_px(9.5, u))
                    .color(t.tx4),
            );
        }
        if let Some(note) = d.diag_note.as_deref().filter(|s| !s.is_empty()) {
            line = line.push(text(note).size(body_px(10.0, u)).color(t.warn));
        }
        if let Some(err) = d.error.as_deref().filter(|s| !s.is_empty()) {
            line = line.push(text(err).size(body_px(10.0, u)).color(t.bad));
        }
        diag = diag.push(line);
    }
    card(t, diag)
}
