//! 近 30 天积分到账记录（按 `ts` 降序，仅对 `tracks_grants` 渠道展示）。

use iced::widget::{column, container, row, Space};
use iced::{Alignment, Element, Length};
use tokenscope_core::fetch::ChannelView;
use tokenscope_core::grants::Grant;

use crate::detail_state::LoadState;
use crate::theme::{self, body_px, txt as text, Tokens};
use crate::ui::fmt;
use crate::Msg;

pub(crate) fn sorted_grants(grants: &[Grant]) -> Vec<&Grant> {
    let mut list: Vec<&Grant> = grants.iter().collect();
    list.sort_by(|a, b| b.ts.cmp(&a.ts));
    list
}

pub(crate) fn source_label(source: &str) -> &'static str {
    if source == "api" {
        "平台确认"
    } else {
        "推算"
    }
}

/// 近 30 天积分到账记录。
pub fn grants_section<'a>(
    t: Tokens,
    u: f32,
    c: &'a ChannelView,
    state: &LoadState,
    grants: &'a [Grant],
    now: i64,
) -> Element<'a, Msg> {
    if !tokenscope_core::providers::tracks_grants(&c.id) {
        return Space::with_height(0).into();
    }
    let _ = now;
    let mut body = column![text("近 30 天积分到账").size(body_px(11.5, u)).color(t.tx2)].spacing(4);
    match state {
        LoadState::Loading => {
            body = body.push(text("读取中…").size(body_px(11.0, u)).color(t.tx3));
        }
        LoadState::Failed(err) => {
            body = body.push(
                text(format!("读不到到账记录：{err}"))
                    .size(body_px(10.5, u))
                    .color(t.bad),
            );
        }
        _ if grants.is_empty() => {
            body = body.push(
                text("还没有记录 —— 第一次到账会在下一轮取数后出现")
                    .size(body_px(10.5, u))
                    .color(t.tx3),
            );
        }
        _ => {
            let mut rows = column![].spacing(1);
            for g in sorted_grants(grants).into_iter().take(30) {
                rows = rows.push(
                    row![
                        text(format!("{} {}", g.day, fmt::local_hhmm(g.ts)))
                            .size(body_px(10.5, u))
                            .color(t.tx3),
                        Space::with_width(Length::Fill),
                        text(format!("+{} 分", fmt::points(g.amount)))
                            .size(body_px(11.0, u))
                            .color(t.ok),
                        text(source_label(&g.source))
                            .size(body_px(10.0, u))
                            .color(t.tx4),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                );
            }
            body = body.push(rows);
        }
    }
    container(body)
        .padding([8, 10])
        .width(Length::Fill)
        .style(move |_| theme::card_style(t))
        .into()
}
