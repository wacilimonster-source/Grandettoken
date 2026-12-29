//! 近 30 天积分到账记录（按 `ts` 降序，默认折叠前 3 条，支持重试）。

use iced::widget::{button, column, container, row, Space};
use iced::{Alignment, Element, Length};
use tokenscope_core::fetch::ChannelView;
use tokenscope_core::grants::Grant;

use crate::detail_state::{DetailMsg, LoadState};
use crate::theme::{self, body_px, text_btn, txt as text, Tokens};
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

/// 近 30 天积分到账记录（默认前 3 条，点击「全部 N 条」展开，与最近变动同节奏）。
pub fn grants_section<'a>(
    t: Tokens,
    u: f32,
    c: &'a ChannelView,
    state: &LoadState,
    grants: &'a [Grant],
    all: bool,
    now: i64,
) -> Element<'a, Msg> {
    if !tokenscope_core::providers::tracks_grants(&c.id) {
        return Space::with_height(0).into();
    }
    let _ = now;
    let total = grants.len().min(30);
    let mut header = row![
        text("近 30 天积分到账").size(body_px(11.5, u)).color(t.tx2),
        Space::with_width(Length::Fill),
    ]
    .align_y(Alignment::Center);
    if total > 3 || all {
        header = header.push(
            button(
                text(if all {
                    "收起".to_string()
                } else {
                    format!("全部 {total} 条")
                })
                .size(body_px(10.5, u))
                .color(t.tx2),
            )
            .on_press(Msg::Detail(DetailMsg::ToggleGrantsAll))
            .style(text_btn(t))
            .padding([1, 4]),
        );
    }
    let mut body = column![header].spacing(4);
    match state {
        LoadState::Loading => {
            body = body.push(text("读取中…").size(body_px(11.0, u)).color(t.tx3));
        }
        LoadState::Failed(err) => {
            body = body.push(
                row![
                    text(format!("读不到到账记录：{err}"))
                        .size(body_px(10.5, u))
                        .color(t.bad)
                        .width(Length::Fill),
                    button(text("重试").size(body_px(10.5, u)).color(t.tx2))
                        .on_press(Msg::Detail(DetailMsg::LoadGrants(c.id.clone())))
                        .style(theme::btn_style(t, false))
                        .padding([2, 8]),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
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
            let take = if all { 30 } else { 3 };
            let mut rows = column![].spacing(1);
            for g in sorted_grants(grants).into_iter().take(take) {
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
