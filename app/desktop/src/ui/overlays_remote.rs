//! 远程访问覆盖层：展示同组其他 PC 的 ZCode / Antigravity 远程入口（明文参数不落屏）。

use std::collections::BTreeMap;

use iced::widget::{button, column, container, row, Space};
use iced::{Alignment, Border, Element, Length};
use tokenscope_core::remote_links::{display_summary, RemoteLinkKind};
use tokenscope_core::sync::model::RemoteLinkSnapshot;
use tokenscope_runtime::sync_flow::RemoteLinksSnapshot;

use crate::theme::{self, body_px, px, text_btn, txt as text, Tokens};
use crate::ui::manage::ManageTab;
use crate::ui::smooth_scroll;
use crate::Msg;

pub struct RemoteViewCtx<'a> {
    pub snap: &'a RemoteLinksSnapshot,
    pub pulling: bool,
    pub filter: u8,
    pub show_self: bool,
}

fn matches_filter(kind: RemoteLinkKind, filter: u8) -> bool {
    match filter {
        1 => kind == RemoteLinkKind::Zcode,
        2 => kind == RemoteLinkKind::Antigravity,
        _ => true,
    }
}

fn kind_name(kind: RemoteLinkKind) -> &'static str {
    match kind {
        RemoteLinkKind::Zcode => "ZCode",
        RemoteLinkKind::Antigravity => "Antigravity",
    }
}

fn link_card<'a>(
    t: Tokens,
    u: f32,
    link: &'a RemoteLinkSnapshot,
    is_self: bool,
) -> Element<'a, Msg> {
    let disabled = link.stale || !link.enabled;
    let status_lbl = if link.stale {
        ("上次记录 · 陈旧", t.warn)
    } else if link.enabled {
        ("可用", t.ok)
    } else {
        ("对端已关闭", t.tx3)
    };
    let summary = if link.account_hint.is_empty() {
        display_summary(&link.url)
    } else {
        format!("{} · {}", display_summary(&link.url), link.account_hint)
    };

    let mut col = column![
        row![
            container(text(kind_name(link.kind)).size(body_px(9.5, u)).color(t.ac))
                .padding([1.0, 6.0])
                .style(move |_| container::Style {
                    background: Some(t.bg3.into()),
                    border: Border { color: t.line, width: 1.0, radius: 4.0.into() },
                    ..Default::default()
                }),
            text(&link.label).size(body_px(11.5, u)).color(t.tx),
            text(status_lbl.0).size(body_px(10.0, u)).color(status_lbl.1),
            Space::with_width(Length::Fill),
        ]
        .spacing(px(6.0, u))
        .align_y(Alignment::Center),
        text(summary).size(body_px(10.0, u)).color(t.tx3),
    ]
    .spacing(px(4.0, u));

    if link.stale {
        col = col.push(
            text("该来源上次拉取失败，已禁用打开以防使用过期会话")
                .size(body_px(9.5, u))
                .color(t.warn),
        );
    } else if !link.enabled {
        col = col.push(
            text("对端工具远程控制开关处于关闭状态")
                .size(body_px(9.5, u))
                .color(t.tx4),
        );
    }

    let copy_btn = button(text("复制链接").size(body_px(10.0, u)))
        .on_press_maybe((!disabled).then(|| Msg::CopyText(link.url.clone())))
        .style(theme::btn_tone(t, theme::BtnTone::Quiet))
        .padding([3.0, 8.0]);
    let open_tone = if disabled || is_self {
        theme::BtnTone::Quiet
    } else {
        theme::BtnTone::Accent
    };
    let open_btn = button(text("浏览器打开").size(body_px(10.0, u)))
        .on_press_maybe((!disabled).then(|| Msg::OpenUrl(link.url.clone())))
        .style(theme::btn_tone(t, open_tone))
        .padding([3.0, 9.0]);

    col = col.push(
        row![Space::with_width(Length::Fill), copy_btn, open_btn]
            .spacing(px(6.0, u))
            .align_y(Alignment::Center),
    );

    let border_color = if link.stale { t.warn } else { t.line };
    container(col)
        .padding([px(8.0, u), px(10.0, u)])
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(t.bg.into()),
            border: Border {
                color: border_color,
                width: 1.0,
                radius: 8.0.into(),
            },
            ..Default::default()
        })
        .into()
}

pub fn view<'a>(t: Tokens, u: f32, ctx: RemoteViewCtx<'a>) -> Element<'a, Msg> {
    let pull_label = if ctx.pulling { "拉取中…" } else { "↻ 拉取" };
    let header = row![
        button(text("← 返回").size(body_px(11.0, u)))
            .on_press(Msg::CloseRemoteOverlay)
            .style(theme::btn_tone(t, theme::BtnTone::Quiet))
            .padding([3.0, 8.0]),
        column![
            text("远程访问").size(body_px(13.0, u)).color(t.tx),
            text("同组其他 PC 远程入口 · 明文参数不落屏")
                .size(body_px(9.5, u))
                .color(t.tx4),
        ]
        .spacing(1),
        Space::with_width(Length::Fill),
        button(text(pull_label).size(body_px(10.5, u)))
            .on_press_maybe((!ctx.pulling).then(|| Msg::RemoteLinksPull(true)))
            .style(theme::btn_tone(t, theme::BtnTone::Quiet))
            .padding([3.0, 8.0]),
        button(text("配置").size(body_px(10.5, u)))
            .on_press(Msg::OpenManageTab(ManageTab::Sync))
            .style(text_btn(t))
            .padding([3.0, 6.0]),
    ]
    .spacing(px(8.0, u))
    .align_y(Alignment::Center);

    if !ctx.snap.synced_group {
        let empty = container(
            column![
                text("尚未加入多端同步组").size(body_px(12.5, u)).color(t.tx),
                text("创建或加入同步组后，即可在多台 PC 间安全同步 ZCode / Antigravity 远程访问入口。")
                    .size(body_px(10.5, u))
                    .color(t.tx3),
                button(text("前往同步设置").size(body_px(11.0, u)))
                    .on_press(Msg::OpenManageTab(ManageTab::Sync))
                    .style(theme::btn_tone(t, theme::BtnTone::Accent))
                    .padding([5.0, 12.0]),
            ]
            .spacing(px(8.0, u))
            .align_x(Alignment::Center),
        )
        .padding(px(18.0, u))
        .width(Length::Fill)
        .style(move |_| theme::card_style(t));
        return container(column![header, empty].spacing(px(10.0, u)))
            .padding(px(12.0, u))
            .width(Length::Fill)
            .height(Length::Fill)
            .into();
    }

    let local_src = ctx.snap.local_source.as_deref();
    let mut peer_groups: BTreeMap<(&str, &str), Vec<&RemoteLinkSnapshot>> = BTreeMap::new();
    let mut self_links: Vec<&RemoteLinkSnapshot> = Vec::new();
    for link in &ctx.snap.links {
        if !matches_filter(link.kind, ctx.filter) {
            continue;
        }
        if local_src.is_some_and(|s| s == link.source.as_str()) {
            self_links.push(link);
        } else {
            peer_groups
                .entry((link.host.as_str(), link.source.as_str()))
                .or_default()
                .push(link);
        }
    }

    let chip = |idx: u8, lbl: &'static str| {
        button(text(lbl).size(body_px(10.5, u)))
            .on_press(Msg::RemoteLinksFilter(idx))
            .style(theme::btn_tone(
                t,
                if ctx.filter == idx {
                    theme::BtnTone::Chip(true)
                } else {
                    theme::BtnTone::Quiet
                },
            ))
            .padding([2.0, 8.0])
    };
    let self_btn_lbl = if ctx.show_self {
        "收起本机 ▴".to_string()
    } else {
        format!("本机已发布 ({}) ▾", self_links.len())
    };
    let toolbar = row![
        chip(0, "全部"),
        chip(1, "ZCode"),
        chip(2, "Antigravity"),
        Space::with_width(Length::Fill),
        button(text(self_btn_lbl).size(body_px(10.0, u)))
            .on_press(Msg::RemoteLinksToggleSelf)
            .style(text_btn(t))
            .padding([2.0, 4.0]),
    ]
    .spacing(px(5.0, u))
    .align_y(Alignment::Center);

    let mut body = column![].spacing(px(8.0, u)).width(Length::Fill);
    if let Some(err) = &ctx.snap.error {
        body = body.push(
            container(text(format!("上次拉取失败：{err}")).size(body_px(10.0, u)).color(t.warn))
                .padding([px(6.0, u), px(10.0, u)])
                .width(Length::Fill)
                .style(move |_| theme::card_style(t)),
        );
    }

    if peer_groups.is_empty() {
        body = body.push(
            container(
                column![
                    text("同组其他 PC 暂未共享符合条件的远程链接")
                        .size(body_px(11.5, u))
                        .color(t.tx2),
                    text("在另一台 PC 的「设置 → 同步到手机」中开启“同步远程访问链接”即可自动出现。")
                        .size(body_px(10.0, u))
                        .color(t.tx4),
                ]
                .spacing(px(4.0, u)),
            )
            .padding(px(14.0, u))
            .width(Length::Fill)
            .style(move |_| theme::card_style(t)),
        );
    } else {
        for ((host, _src), links) in peer_groups {
            let mut gcol = column![row![
                text(host).size(body_px(11.5, u)).color(t.tx),
                Space::with_width(Length::Fill),
                text(format!("{} 条入口", links.len()))
                    .size(body_px(10.0, u))
                    .color(t.tx4),
            ]
            .align_y(Alignment::Center)]
            .spacing(px(6.0, u));
            for link in links {
                gcol = gcol.push(link_card(t, u, link, false));
            }
            body = body.push(
                container(gcol)
                    .padding(px(10.0, u))
                    .width(Length::Fill)
                    .style(move |_| theme::card_style(t)),
            );
        }
    }

    if ctx.show_self {
        let mut scol = column![text("本机已发布").size(body_px(11.0, u)).color(t.tx3)]
            .spacing(px(6.0, u));
        if self_links.is_empty() {
            scol = scol.push(
                text("本机当前未发布任何远程链接")
                    .size(body_px(10.0, u))
                    .color(t.tx4),
            );
        } else {
            for link in self_links {
                scol = scol.push(link_card(t, u, link, true));
            }
        }
        body = body.push(
            container(scol)
                .padding(px(10.0, u))
                .width(Length::Fill)
                .style(move |_| theme::card_style(t)),
        );
    }

    container(
        column![header, toolbar, smooth_scroll::vscroll(t, body)]
            .spacing(px(8.0, u))
            .height(Length::Fill),
    )
    .padding(px(12.0, u))
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}
