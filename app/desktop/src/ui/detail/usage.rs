//! 详情页的金额核与配额窗口段（峰谷/明细/签到/页脚拆至 `usage_meta.rs`）。

use iced::widget::{column, container, row, Space};
use iced::{Alignment, Border, Element, Length};
use tokenscope_core::config::Config;
use tokenscope_core::fetch::ChannelView;
use tokenscope_core::providers::Window;

use super::antigravity;
#[cfg(test)]
pub(crate) use super::usage_meta::{checkin_line_text, filtered_extras, peak_countdown};
pub use super::usage_meta::{checkin_line, claim_section, extras_section, notes_section, peak_line};
use crate::theme::{self, body_px, num, px, txt as text, Tokens};
use crate::ui::fmt;
use crate::ui::widgets::progress;
use crate::Msg;

fn card<'a, M: 'a>(t: Tokens, body: Element<'a, M>) -> Element<'a, M> {
    container(body)
        .padding([9, 11])
        .width(Length::Fill)
        .style(move |_| theme::card_style(t))
        .into()
}

pub fn amount_core<'a>(t: Tokens, u: f32, c: &'a ChannelView) -> Element<'a, Msg> {
    let cell = |label: &'static str, value: String| {
        column![
            text(label).size(body_px(10.5, u)).color(t.tx3),
            num(value, px(13.0, u)).color(t.tx2),
        ]
        .spacing(1)
    };
    let mut body = row![
        cell("今日", fmt::money(c.day, &c.unit)),
        cell("本周", fmt::money(c.week, &c.unit)),
        cell("本月", fmt::money(c.month, &c.unit)),
        Space::with_width(Length::Fill),
    ]
    .spacing(14)
    .align_y(Alignment::Center);
    if c.estimated {
        body = body.push(badge(t, u, "推算", t.tx3));
    }
    card(t, body.into())
}

fn badge<'a>(t: Tokens, u: f32, label: &'a str, color: iced::Color) -> Element<'a, crate::Msg> {
    container(text(label).size(body_px(9.5, u)).color(color))
        .padding([0, 4])
        .style(move |_| container::Style {
            border: Border {
                color: t.line2,
                width: 1.0,
                radius: 3.0.into(),
            },
            ..Default::default()
        })
        .into()
}

fn reset_ts(w: &Window) -> Option<i64> {
    w.resets_at
        .as_deref()
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.timestamp())
}

pub(crate) fn window_when(
    c: &ChannelView,
    w: &Window,
    exact_reset: bool,
    now: i64,
) -> (String, bool) {
    let limited = w.status == "rate-limited";
    let reset = reset_ts(w);
    if exact_reset {
        let when = match reset {
            None => "重置时间未知".into(),
            Some(at) => format!(
                "下次重置 {} · {}",
                fmt::exact_local_time(at),
                fmt::quota_reset_countdown(at, now)
            ),
        };
        return (when, false);
    }
    let Some(at) = reset else {
        return (String::new(), false);
    };
    let left = at - now;
    if left <= 0 {
        let stale_ag = c.stale || antigravity::is_antigravity(&c.id);
        return (
            if stale_ag { "待刷新" } else { "正在重置" }.into(),
            false,
        );
    }
    if limited && left < 3_600 {
        return ("马上恢复".into(), true);
    }
    if left < 86_400 {
        return (format!("{}后重置", fmt::reset_short(left)), false);
    }
    (
        format!(
            "{} · {} {}",
            fmt::reset_short(left),
            fmt::local_mmdd(at),
            fmt::local_hhmm(at)
        ),
        false,
    )
}

pub fn windows_section<'a>(
    t: Tokens,
    u: f32,
    cfg: &'a Config,
    c: &'a ChannelView,
    now: i64,
) -> Element<'a, Msg> {
    if c.windows.is_empty() {
        let v = c
            .remaining
            .map(|r| format!("{:.1}%", r.clamp(0.0, 100.0)))
            .unwrap_or_else(|| "——".into());
        return card(
            t,
            row![
                text("当前剩余").size(body_px(11.0, u)).color(t.tx3),
                Space::with_width(Length::Fill),
                num(v, px(13.0, u)).color(t.tx),
            ]
            .align_y(Alignment::Center)
            .into(),
        );
    }
    let codex = c.id == "codex";
    let exact_reset = codex || antigravity::is_antigravity(&c.id);
    let mut col = column![].spacing(6);
    if exact_reset {
        col = col.push(
            row![
                text("配额窗口").size(body_px(10.5, u)).color(t.tx3),
                Space::with_width(Length::Fill),
                text(fmt::local_zone_label()).size(body_px(9.5, u)).color(t.tx4),
            ]
            .align_y(Alignment::Center),
        );
    }
    for w in &c.windows {
        let wr = w.remain_percent.clamp(0.0, 100.0);
        let remain = wr as f32 / 100.0;
        let ratio = if cfg.show_used {
            (1.0 - remain).clamp(0.0, 1.0)
        } else {
            remain
        };
        let limited = w.status == "rate-limited";
        let color = if limited || wr < cfg.crit_percent {
            t.bad
        } else if wr < cfg.warn_percent {
            t.warn
        } else {
            t.ok
        };
        let (when, when_ok) = window_when(c, w, exact_reset, now);
        let when_color = if when_ok {
            t.ok
        } else if limited && !exact_reset {
            t.bad
        } else {
            t.tx3
        };
        if exact_reset {
            col = col.push(
                column![
                    row![
                        text(&w.label)
                            .size(body_px(11.5, u))
                            .color(t.tx2)
                            .width(Length::Fixed(px(72.0, u))),
                        container(progress(t, ratio, color, px(4.0, u)))
                            .width(Length::Fill)
                            .center_y(Length::Fixed(px(16.0, u))),
                        num(
                            format!("{:.1}%", fmt::pct(wr, cfg.show_used)),
                            px(11.5, u),
                        )
                        .color(if limited { t.bad } else { color }),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                    text(when).size(body_px(10.0, u)).color(when_color),
                ]
                .spacing(2),
            );
        } else {
            col = col.push(
                row![
                    text(&w.label)
                        .size(body_px(11.5, u))
                        .color(t.tx2)
                        .width(Length::Fixed(px(72.0, u))),
                    container(progress(t, ratio, color, px(4.0, u)))
                        .width(Length::Fill)
                        .center_y(Length::Fixed(px(16.0, u))),
                    num(
                        format!("{:.1}%", fmt::pct(wr, cfg.show_used)),
                        px(11.5, u),
                    )
                    .color(if limited { t.bad } else { color })
                    .width(Length::Fixed(px(46.0, u))),
                    text(when).size(body_px(10.0, u)).color(when_color),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }
    }
    if codex {
        let has_weekly = c
            .windows
            .iter()
            .any(|w| w.key == "weekly" || w.label == "本周");
        let note = if has_weekly {
            "周窗到期即清零，不滚存；5 小时窗按滚动恢复"
        } else {
            "月窗到期即重置，额度不滚存"
        };
        col = col.push(text(note).size(body_px(10.0, u)).color(t.tx4));
    }
    card(t, col.into())
}
