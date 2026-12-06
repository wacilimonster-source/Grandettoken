//! 首页套餐计划：把「今天该用」做成横幅，并把套餐截止并入风险带。

use std::collections::HashMap;

use iced::widget::{button, container, row, Space};
use iced::{Alignment, Border, Element, Length};
use tokenscope_core::fetch::ChannelView;

use crate::theme::{body_px, text_btn, txt as text, Tokens};
use crate::ui::detail::quota_plan::{self, Hours};
use crate::ui::detail::quota_plan_data::{self, PlanKind, PlanSettings};
use crate::ui::fmt;
use crate::Msg;

#[derive(Debug, Clone)]
pub struct PlanEvent {
    pub channel_id: String,
    pub name: String,
    /// 套餐截止时刻
    pub at: i64,
    pub urgent: bool,
    /// 今天目标（如 `12.5%月额度`）
    pub target: String,
    /// 今天第一段的开始时刻
    pub start_at: Option<i64>,
}

/// 按当前配额与套餐计划重算事件；失败/不适合的渠道直接跳过。
pub fn events(
    channels: &[ChannelView],
    settings: &PlanSettings,
    codex_sub_ends: &HashMap<String, i64>,
    now: i64,
    max_age: i64,
) -> Vec<PlanEvent> {
    let hours = Hours::parse(&settings.hours.start, &settings.hours.end);
    let stop = super::metrics::end_of_window(7, now);
    let mut out = Vec::new();
    for c in channels {
        let Some(kind) = quota_plan_data::kind(c) else {
            continue;
        };
        if !c.has_key || c.hidden {
            continue;
        }
        // Codex 免费版没有订阅截止日，套餐计划（按订阅期排程）不适用。
        if kind == PlanKind::Codex && crate::ui::detail::codex::is_free(c) {
            continue;
        }
        let Some(scope) = quota_plan_data::scope(c) else {
            continue;
        };
        let account = settings.accounts.get(&scope).cloned().unwrap_or_default();
        let (sub_end, sub_scope) = if kind == PlanKind::Codex {
            let raw = c.quota_plan_scope.as_deref();
            (raw.and_then(|s| codex_sub_ends.get(s).copied()), raw)
        } else {
            (None, None)
        };
        let prepared = quota_plan_data::prepare(c, &account, sub_end, sub_scope, now, max_age);
        let Some(end) = prepared.end else {
            continue;
        };
        if end <= now || prepared.exhausted {
            continue;
        }
        if let (Some(input), Some(hours)) = (prepared.to_plan_input(), hours) {
            let result = quota_plan::schedule(&input, now, hours);
            let early = result.urgent
                && result
                    .days
                    .first()
                    .is_some_and(|d| d.slots.iter().any(|slot| slot.due == end));
            if end >= stop && !early {
                continue;
            }
            out.push(PlanEvent {
                channel_id: c.id.clone(),
                name: c.name.clone(),
                at: end,
                urgent: result.urgent,
                target: quota_plan::today_target(&result, now, prepared.unit)
                    .or_else(|| {
                        result
                            .days
                            .first()
                            .map(|day| quota_plan::day_target(day, prepared.unit))
                    })
                    .unwrap_or_default(),
                start_at: result
                    .days
                    .first()
                    .and_then(|d| d.slots.first())
                    .map(|s| s.start),
            });
        } else if end < stop {
            out.push(PlanEvent {
                channel_id: c.id.clone(),
                name: c.name.clone(),
                at: end,
                urgent: false,
                target: String::new(),
                start_at: None,
            });
        }
    }
    out.sort_by_key(|e| e.at);
    out
}

/// 「今天该用」横幅：逐条可点，直达该渠道详情。
pub fn banner<'a>(t: Tokens, u: f32, events: &[PlanEvent]) -> Element<'a, Msg> {
    let mut col = iced::widget::column![].spacing(4);
    let mut any = false;
    for e in events.iter().filter(|e| e.urgent) {
        any = true;
        let start = e
            .start_at
            .map(fmt::local_hhmm)
            .unwrap_or_else(|| "—".into());
        let target = if e.target.is_empty() {
            String::new()
        } else {
            format!(" · 目标 {}", e.target)
        };
        col = col.push(
            button(
                row![
                    text(format!("今天该用 · {}", e.name))
                        .size(body_px(11.5, u))
                        .color(t.tx),
                    text(format!("{target} · {} 开始", start))
                        .size(body_px(10.5, u))
                        .color(t.tx3),
                    Space::with_width(Length::Fill),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .on_press(Msg::OpenDetail(e.channel_id.clone()))
            .style(text_btn(t))
            .padding([5, 9])
            .width(Length::Fill),
        );
    }
    if !any {
        return Space::with_height(0).into();
    }
    container(col)
        .padding([2, 4])
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(t.warn_bg.into()),
            border: Border {
                color: t.warn,
                width: 1.0,
                radius: 8.0.into(),
            },
            ..Default::default()
        })
        .into()
}


#[cfg(test)]
mod tests {
    use super::*;
    use tokenscope_core::providers::{Kind, Window};

    fn gemini(now: i64) -> ChannelView {
        let hex = "a".repeat(24);
        let reset = chrono::DateTime::from_timestamp(now + 5 * 86_400, 0)
            .unwrap()
            .to_rfc3339();
        let mut c = ChannelView::default();
        c.id = format!("antigravity:{hex}");
        c.name = "Antigravity".into();
        c.has_key = true;
        c.valid = true;
        c.kind = Kind::Percent;
        c.quota_plan_scope = Some(hex);
        c.windows = vec![Window {
            key: "gemini-weekly".into(),
            label: "本周".into(),
            percent: 90.0,
            remain_percent: 10.0,
            status: "ok".into(),
            resets_at: Some(reset),
            main: true,
        }];
        c.updated_at = now;
        c
    }

    fn settings(_now: i64, scope: &str, end: i64) -> PlanSettings {
        let mut s = PlanSettings::default();
        s.hours.start = "09:00".into();
        s.hours.end = "19:00".into();
        s.accounts.insert(
            scope.into(),
            quota_plan_data::AccountPlan {
                end: Some(end),
                weekly_only: true,
                rate: Some(2.0),
                ..Default::default()
            },
        );
        s
    }

    #[test]
    fn package_event_uses_gemini_subscription_end() {
        let now = 1_764_720_000;
        let c = gemini(now);
        let scope = quota_plan_data::scope(&c).unwrap();
        let end = now + 2 * 86_400;
        let events = events(&[c], &settings(now, &scope, end), &HashMap::new(), now, 900);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].channel_id, "antigravity:aaaaaaaaaaaaaaaaaaaaaaaa");
        assert_eq!(events[0].at, end);
    }

    #[test]
    fn package_event_skips_far_end() {
        let now = 1_764_720_000;
        let c = gemini(now);
        let scope = quota_plan_data::scope(&c).unwrap();
        let end = now + 30 * 86_400;
        let events = events(&[c], &settings(now, &scope, end), &HashMap::new(), now, 900);
        assert!(events.is_empty());
    }
}
