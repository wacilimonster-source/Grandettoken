//! 覆盖层：AI 优惠页（搜索/分页/展开）与更新提示卡（下载/安装/失败态控制）。

mod promo_layer;
pub(crate) use promo_layer::retain_panel;

use std::collections::HashSet;

use iced::widget::{button, column, container, mouse_area, row, text_input, Space};
use iced::{Alignment, Border, Element, Length};

use crate::overlay_state::{update_progress_text, UpdatePhase};
use crate::theme::{self, body_px, px, text_btn, txt as text, Tokens};
use crate::ui::fmt;
use crate::Msg;

pub struct PromoViewCtx<'a> {
    pub body: &'a str,
    pub items: &'a [tokenscope_runtime::promo::PromoItem],
    pub refreshing: bool,
    pub failed: bool,
    pub query: &'a str,
    pub shown: usize,
    pub expanded: &'a HashSet<String>,
}

const SUMMARY_COLLAPSE_CHARS: usize = 110;

/// 优惠页：覆盖在列表区上，保留底栏；Esc / 返回关闭。
pub fn promo<'a>(t: Tokens, u: f32, ctx: PromoViewCtx<'a>) -> Element<'a, Msg> {
    let header = row![
        button(text("‹ 返回").size(body_px(12.0, u)).color(t.tx2))
            .on_press(Msg::ClosePromoOverlay)
            .style(text_btn(t))
            .padding([4, 6]),
        text("AI 优惠").size(body_px(13.5, u)).color(t.tx),
        Space::with_width(Length::Fill),
        button(
            text(if ctx.refreshing { "更新中…" } else { "刷新" })
                .size(body_px(12.0, u))
                .color(if ctx.refreshing { t.tx4 } else { t.tx2 }),
        )
        .on_press_maybe((!ctx.refreshing).then_some(Msg::FetchPromo))
        .style(text_btn(t))
        .padding([4, 8]),
    ]
    .spacing(px(6.0, u))
    .align_y(Alignment::Center);

    let search = text_input("搜索优惠或工具名称", ctx.query)
        .on_input(Msg::PromoQuery)
        .size(body_px(11.5, u))
        .padding([6, 9])
        .width(Length::Fill);

    let mut list = column![].spacing(px(6.0, u));
    if ctx.failed && !ctx.body.is_empty() {
        list = list.push(
            text(format!("更新失败 · {}", ctx.body))
                .size(body_px(10.5, u))
                .color(t.warn),
        );
    }

    let q = ctx.query.trim().to_lowercase();
    let filtered: Vec<&tokenscope_runtime::promo::PromoItem> = ctx
        .items
        .iter()
        .filter(|item| {
            q.is_empty()
                || item.title.to_lowercase().contains(&q)
                || item.summary.to_lowercase().contains(&q)
        })
        .collect();

    if filtered.is_empty() {
        let empty = if ctx.refreshing && ctx.items.is_empty() {
            "正在加载优惠…"
        } else if !ctx.items.is_empty() || !q.is_empty() {
            "没有匹配的优惠"
        } else if ctx.failed || !ctx.body.is_empty() {
            "暂无可显示的优惠"
        } else {
            "点击右上角「刷新」拉取最新 AI 优惠。"
        };
        list = list.push(
            container(text(empty).size(body_px(12.0, u)).color(t.tx2))
                .padding([10, 4])
                .width(Length::Fill),
        );
    } else {
        let shown = ctx.shown.max(1);
        for item in filtered.iter().take(shown) {
            let is_long = item.summary.chars().count() > SUMMARY_COLLAPSE_CHARS;
            let is_expanded = ctx.expanded.contains(&item.url);
            let summary_text = if is_long && !is_expanded {
                fmt::ellipsis(&item.summary, SUMMARY_COLLAPSE_CHARS)
            } else {
                item.summary.clone()
            };
            let mut actions = row![
                button(text("查看详情 ↗").size(body_px(10.5, u)).color(t.ac))
                    .on_press(Msg::OpenUrl(item.url.clone()))
                    .style(text_btn(t))
                    .padding([2, 6]),
                button(text("复制链接").size(body_px(10.5, u)).color(t.tx3))
                    .on_press(Msg::CopyText(item.url.clone()))
                    .style(text_btn(t))
                    .padding([2, 6]),
            ]
            .spacing(px(4.0, u));
            if is_long {
                actions = actions.push(
                    button(
                        text(if is_expanded { "收起" } else { "展开" })
                            .size(body_px(10.5, u))
                            .color(t.tx3),
                    )
                    .on_press(Msg::PromoToggleExpand(item.url.clone()))
                    .style(text_btn(t))
                    .padding([2, 6]),
                );
            }
            let mut card_col = column![text(&item.title).size(body_px(12.5, u)).color(t.tx)]
                .spacing(px(3.0, u));
            if !summary_text.is_empty() {
                card_col = card_col.push(text(summary_text).size(body_px(10.8, u)).color(t.tx3));
            }
            card_col = card_col.push(actions);
            list = list.push(
                container(card_col)
                    .padding([8, 10])
                    .width(Length::Fill)
                    .style(move |_| container::Style {
                        background: Some(t.bg2.into()),
                        border: Border {
                            color: t.line,
                            width: 1.0,
                            radius: 9.0.into(),
                        },
                        ..Default::default()
                    }),
            );
        }
        if filtered.len() > shown {
            let remain = filtered.len() - shown;
            list = list.push(
                button(
                    text(format!("加载更多（还有 {remain} 条）"))
                        .size(body_px(11.5, u))
                        .color(t.tx2),
                )
                .on_press(Msg::PromoLoadMore)
                .style(theme::btn_style(t, false))
                .padding([6, 12])
                .width(Length::Fill),
            );
        }
    }

    container(
        column![header, search, crate::ui::smooth_scroll::vscroll(t, list)]
            .spacing(px(8.0, u))
            .padding(iced::Padding {
                top: px(8.0, u),
                right: px(12.0, u),
                bottom: px(8.0, u),
                left: px(10.0, u),
            }),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .style(move |_| container::Style {
        background: Some(t.bg.into()),
        ..Default::default()
    })
    .into()
}

/// 更新提示卡：覆盖在列表区上，带版本、说明与动作。
pub fn update_card<'a>(
    t: Tokens,
    u: f32,
    state: Option<&'a tokenscope_runtime::updater::UpdateState>,
    phase: UpdatePhase,
    message: &'a str,
    progress: Option<(u64, Option<u64>)>,
) -> Element<'a, Msg> {
    let busy = phase.is_busy();
    let mut body = column![].spacing(px(6.0, u));
    match state {
        Some(st) if st.available => {
            body = body.push(
                row![
                    text(format!("发现新版本 v{}", st.version))
                        .size(body_px(15.0, u))
                        .color(t.tx),
                    text(st.date.clone().unwrap_or_default())
                        .size(body_px(11.0, u))
                        .color(t.tx3),
                    Space::with_width(Length::Fill),
                    button(text("关闭").size(body_px(11.5, u)).color(t.tx2))
                        .on_press(Msg::ToggleUpdateCard)
                        .style(text_btn(t))
                        .padding([2, 6]),
                ]
                .spacing(px(8.0, u))
                .align_y(Alignment::Center),
            );
            let notes = if st.notes.trim().is_empty() {
                "本次更新没有附加说明。"
            } else {
                st.notes.as_str()
            };
            body = body.push(
                container(crate::ui::smooth_scroll::vscroll_shrink(
                    t,
                    text(notes).size(body_px(11.5, u)).color(t.tx2),
                ))
                .width(Length::Fill)
                .max_height(px(160.0, u)),
            );
            let go_label = if phase == UpdatePhase::Failed {
                "重试更新"
            } else if phase == UpdatePhase::Installing {
                "安装中…"
            } else if phase == UpdatePhase::Downloading {
                "下载中…"
            } else {
                "立即更新"
            };
            body = body.push(
                row![
                    button(
                        text(go_label)
                            .size(body_px(12.0, u))
                            .color(if busy { t.tx3 } else { t.btn_text }),
                    )
                    .on_press_maybe((!busy).then_some(Msg::UpdateInstall))
                    .style(theme::accent_btn(t))
                    .padding([5, 12]),
                    button(
                        text("跳过此版本")
                            .size(body_px(12.0, u))
                            .color(if busy { t.tx4 } else { t.tx2 }),
                    )
                    .on_press_maybe((!busy).then_some(Msg::SkipUpdateVersion))
                    .style(theme::btn_style(t, false))
                    .padding([5, 10]),
                    button(text("稍后").size(body_px(12.0, u)).color(t.tx2))
                        .on_press(Msg::ToggleUpdateCard)
                        .style(theme::btn_style(t, false))
                        .padding([5, 10]),
                ]
                .spacing(px(6.0, u)),
            );
            if busy {
                let ratio = if phase == UpdatePhase::Installing {
                    1.0
                } else {
                    progress
                        .and_then(|(rec, tot)| tot.filter(|t| *t > 0).map(|t| rec as f32 / t as f32))
                        .unwrap_or(0.0)
                };
                body = body.push(crate::ui::widgets::progress(t, ratio, t.ac, px(4.0, u)));
                let prog_txt = update_progress_text(phase, progress);
                if !prog_txt.is_empty() {
                    body = body.push(text(prog_txt).size(body_px(10.5, u)).color(t.tx2));
                }
            } else if phase == UpdatePhase::Failed {
                let hint = if message.is_empty() {
                    "上次下载未完成，点「重试更新」继续".to_string()
                } else {
                    format!("上次下载未完成，点「重试更新」继续 · {message}")
                };
                body = body.push(text(hint).size(body_px(10.5, u)).color(t.bad));
            } else if !message.is_empty() {
                body = body.push(text(message).size(body_px(10.5, u)).color(t.tx2));
            }
            body = body.push(
                text("点「立即更新」会下载安装包并校验签名，安装时自动重启应用")
                    .size(body_px(10.5, u))
                    .color(t.tx3),
            );
        }
        _ => {
            body = body.push(
                row![
                    text("检查更新").size(body_px(13.5, u)).color(t.tx),
                    Space::with_width(Length::Fill),
                    button(text("关闭").size(body_px(11.5, u)).color(t.tx2))
                        .on_press(Msg::ToggleUpdateCard)
                        .style(text_btn(t))
                        .padding([2, 6]),
                ]
                .align_y(Alignment::Center),
            );
            body = body.push(
                text(if message.is_empty() {
                    "点击下方按钮检查 GitHub Release 新版本"
                } else {
                    message
                })
                .size(body_px(11.5, u))
                .color(t.tx2),
            );
            body = body.push(
                button(text("检查更新").size(body_px(12.0, u)).color(t.btn_text))
                    .on_press(Msg::CheckUpdate)
                    .style(theme::accent_btn(t))
                    .padding([5, 12]),
            );
        }
    }

    let card = container(body)
        .padding([12, 14])
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(t.bg2.into()),
            border: Border {
                color: t.line,
                width: 1.0,
                radius: 10.0.into(),
            },
            ..Default::default()
        });
    let backdrop = mouse_area(
        container(Space::with_width(Length::Fill))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| container::Style {
                background: Some(theme::hexa(0x000000, 0.55).into()),
                ..Default::default()
            }),
    )
    .on_press(Msg::ToggleUpdateCard);
    let card = iced::widget::opaque(container(card).padding(iced::Padding {
        top: px(8.0, u),
        right: px(12.0, u),
        bottom: px(8.0, u),
        left: px(12.0, u),
    }));
    // 顶部预留 45u 顶栏高度（与详情弹层同口径），确保更新卡打开或下载期间仍可拖动窗口。
    container(iced::widget::stack![backdrop, card])
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(iced::Padding {
            top: px(45.0, u),
            right: 0.0,
            bottom: px(44.0, u),
            left: 0.0,
        })
        .into()
}
