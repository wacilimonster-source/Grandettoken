//! 风险带三格：临期积分（7 日柱图）、最先到期（点击直达）、每日签到（分段条）。

use iced::widget::{button, container, row};
use iced::{Alignment, Element, Length};
use tokenscope_core::fetch::ChannelView;
use tokenscope_core::view::HomeView;
use tokenscope_runtime::sync_flow::RemoteLinksSnapshot;

use crate::icons::{png_icon, PngIcon};
use crate::theme::{self, body_px, num, px, text_btn, txt as text, Tokens};
use crate::ui::fmt;
use crate::ui::home::quota_banner::PlanEvent;
use crate::ui::home::metrics::{self, ExpirySummary};
use crate::ui::manage::ManageTab;
use crate::ui::widgets::{segments, spark_bars};
use crate::window_form::PanelLayout;
use crate::Msg;

pub struct RiskCtx<'a, 'b> {
    pub home: Option<&'a HomeView>,
    pub channels: &'a [ChannelView],
    pub remote_links: &'a RemoteLinksSnapshot,
    pub expiry_only: bool,
    pub now: i64,
    /// 套餐截止事件（已按时间排序）。
    pub packages: &'b [PlanEvent],
    pub layout: PanelLayout,
}

pub fn view<'a, 'b>(t: Tokens, u: f32, ctx: RiskCtx<'a, 'b>) -> Element<'a, Msg> {
    let summary = metrics::summary(ctx.channels, ctx.now, 7);
    let checkin = ctx.home.and_then(|h| h.checkin.as_ref());
    // 保留全部 `quota_banner::events` 产出的有效套餐事件（含 >7 天但 urgent 的远期套餐）。
    let package = ctx
        .packages
        .iter()
        .filter(|p| p.at > ctx.now)
        .min_by_key(|p| p.at);
    let package_count = ctx.packages.iter().filter(|p| p.at > ctx.now).count();

    if ctx.layout == PanelLayout::Thumbnail {
        return super::risk_band_thumb::view(
            t,
            u,
            &summary,
            checkin,
            ctx.remote_links,
            package,
            ctx.expiry_only,
            ctx.channels.len(),
        );
    }
    let cell1 = risk_cell(
        t,
        u,
        &summary,
        ctx.expiry_only,
        ctx.channels.len(),
        package,
        package_count,
    );
    let cell2 = remote_cell(t, u, ctx.remote_links);
    let cell3 = checkin_cell(t, u, checkin.map(|c| (c.done, c.total)));

    container(
        row![
            cell1,
            cell2,
            container(cell3).width(Length::FillPortion(32)),
        ]
        .spacing(px(10.0, u))
        .width(Length::Fill)
        .height(Length::Fixed(px(96.0, u))),
    )
    .padding(iced::Padding {
        top: px(8.0, u),
        right: px(12.0, u),
        bottom: px(8.0, u),
        left: px(12.0, u),
    })
    .width(Length::Fill)
    .into()
}

fn cell_frame<'a, M: 'a>(
    t: Tokens,
    u: f32,
    content: Element<'a, M>,
    width: Length,
    selected: bool,
) -> iced::widget::Container<'a, M> {
    container(content)
        .padding(iced::Padding {
            top: px(8.0, u),
            right: px(8.0, u),
            bottom: px(8.0, u),
            left: px(12.0, u),
        })
        .width(width)
        .height(Length::Fill)
        .center_y(Length::Fill)
        .style(move |_| container::Style {
            background: Some(t.bg2.into()),
            border: iced::Border {
                color: if selected { t.ac } else { t.line },
                width: if selected { 1.5 } else { 1.0 },
                radius: 11.0.into(),
            },
            ..Default::default()
        })
}

fn label<'a>(t: Tokens, u: f32, text_value: &'a str) -> Element<'a, crate::Msg> {
    text(text_value)
        .size(body_px(10.5, u))
        .color(t.tx3)
        .into()
}

fn risk_cell<'a>(
    t: Tokens,
    u: f32,
    s: &ExpirySummary,
    filtered: bool,
    channel_count: usize,
    package: Option<&PlanEvent>,
    package_count: usize,
) -> Element<'a, Msg> {
    let has_points = !s.entries.is_empty();
    let accounts = s.accounts.len();
    let unknown = s.unknown.len();
    let has_confirmed = s.has_confirmed || package.is_some();
    let label_text = if has_confirmed && (unknown > 0 || accounts > 0 || package.is_some()) {
        "已确认临期"
    } else {
        "临期积分"
    };
    let mut parts = Vec::new();
    if has_points {
        parts.push(format!("{} 积分渠道", s.channels));
    }
    if accounts > 0 {
        parts.push(format!("{accounts} 账户"));
    }
    if package_count > 0 {
        parts.push(format!("{package_count} 套餐"));
    }
    if unknown > 0 {
        parts.push(format!("{unknown} 未知"));
    }
    let sub = if has_confirmed {
        if package_count > 0 || (has_points && accounts > 0) {
            parts.join(" · ")
        } else if accounts > 0 {
            format!("{accounts} 个账户到期 · 筛选")
        } else if unknown > 0 {
            format!("{} 渠道 · {unknown} 未知", s.channels)
        } else {
            format!("{} 个渠道 · 筛选", s.channels)
        }
    } else if unknown > 0 {
        "部分渠道到期信息未知".into()
    } else if channel_count > 0 {
        "7 天内暂无到期".into()
    } else {
        "等待数据".into()
    };
    let mut number_row = row![].spacing(px(2.0, u)).align_y(Alignment::End);
    let active_num_color = if filtered { t.ac } else { t.tx };
    let active_warn_color = if filtered { t.ac } else { t.warn };
    if has_points {
        number_row = number_row.push(
            num(fmt::points(s.total), px(theme::size::RISK_NUM, u)).color(active_num_color),
        );
        number_row = number_row.push(
            text("分")
                .size(body_px(11.0, u))
                .color(if filtered { t.ac } else { t.tx3 }),
        );
    } else if package_count > 0 {
        number_row = number_row.push(num("套餐临期", px(24.0, u)).color(active_warn_color));
    } else if accounts > 0 {
        number_row = number_row.push(num("账户到期", px(24.0, u)).color(active_warn_color));
    } else if unknown > 0 {
        number_row = number_row.push(num("已知 0", px(24.0, u)).color(t.tx3));
    } else if channel_count > 0 {
        number_row = number_row.push(num("暂无", px(24.0, u)).color(t.tx3));
    } else {
        number_row = number_row.push(num("——", px(theme::size::RISK_NUM, u)).color(t.tx3));
    }
    let bars: Element<'a, Msg> = spark_bars(t, &s.buckets, u, px(16.0, u));
    // 副文案独占剩余宽度并单行裁切，先保证右侧柱图拿到固有宽度。
    let sub_line = row![
        container(
            text(sub)
                .size(body_px(10.0, u))
                .color(if filtered { t.ac } else { t.tx3 })
                .wrapping(iced::widget::text::Wrapping::None),
        )
        .width(Length::Fill)
        .clip(true),
        bars,
    ]
    .spacing(px(4.0, u))
    .align_y(Alignment::Center)
    .width(Length::Fill);
    let content = iced::widget::column![
        row![
            png_icon(PngIcon::ClockGray, px(11.0, u)),
            text(label_text)
                .size(body_px(10.5, u))
                .color(if filtered { t.ac } else { t.tx3 }),
        ]
        .spacing(px(4.0, u))
        .align_y(Alignment::Center),
        number_row,
        sub_line,
    ]
    .spacing(px(2.0, u))
    .width(Length::Fill);
    let framed = cell_frame(t, u, content.into(), Length::FillPortion(52), filtered);
    if has_confirmed || filtered {
        button(framed)
            .on_press(Msg::ToggleExpiryFilter)
            .style(text_btn(t))
            .padding(0)
            .width(Length::FillPortion(52))
            .into()
    } else {
        framed.into()
    }
}

pub(crate) fn remote_peer_summary(snap: &RemoteLinksSnapshot) -> (usize, bool, String) {
    if !snap.synced_group {
        return (0, false, "未加入同步组 · 点此配置".into());
    }
    let local_src = snap.local_source.as_deref();
    let mut ready_pcs = std::collections::BTreeSet::new();
    let mut first_hint: Option<String> = None;
    let mut has_stale = false;
    let mut has_any_peer = false;
    for link in &snap.links {
        if local_src.is_some_and(|s| s == link.source.as_str()) {
            continue;
        }
        has_any_peer = true;
        if link.stale {
            has_stale = true;
        } else if link.enabled {
            ready_pcs.insert(link.source.as_str());
            if first_hint.is_none() {
                first_hint = Some(format!("{} · {}", link.host, link.label));
            }
        }
    }
    let sub = if let Some(hint) = first_hint {
        hint
    } else if has_stale {
        "仅存陈旧记录 · 点此刷新".into()
    } else if has_any_peer {
        "对端工具远程已关闭".into()
    } else {
        "暂无其他 PC 共享".into()
    };
    (ready_pcs.len(), has_stale, sub)
}

fn remote_cell<'a>(t: Tokens, u: f32, snap: &RemoteLinksSnapshot) -> Element<'a, Msg> {
    let (ready_pcs, has_stale, sub) = remote_peer_summary(snap);
    let (dot_color, val_row): (iced::Color, Element<'a, Msg>) = if !snap.synced_group {
        (t.tx3, num("未开启", px(20.0, u)).color(t.tx3).into())
    } else {
        let color = if ready_pcs > 0 {
            t.ac
        } else if has_stale {
            t.warn
        } else {
            t.tx3
        };
        let dot = if ready_pcs > 0 {
            t.ok
        } else if has_stale {
            t.warn
        } else {
            t.tx3
        };
        (
            dot,
            row![
                num(ready_pcs.to_string(), px(26.0, u)).color(color),
                text("台可用").size(body_px(11.0, u)).color(t.tx3),
            ]
            .spacing(px(4.0, u))
            .align_y(Alignment::End)
            .into(),
        )
    };
    let head = row![
        text("●").size(body_px(8.0, u)).color(dot_color),
        text("远程访问").size(body_px(10.5, u)).color(t.tx3),
        iced::widget::Space::with_width(Length::Fill),
        text("↗").size(body_px(10.5, u)).color(t.tx3),
    ]
    .spacing(px(4.0, u))
    .align_y(Alignment::Center)
    .width(Length::Fill);
    let content = iced::widget::column![
        head,
        val_row,
        container(
            text(sub)
                .size(body_px(10.5, u))
                .color(t.tx3)
                .wrapping(iced::widget::text::Wrapping::None),
        )
        .width(Length::Fill)
        .clip(true),
    ]
    .spacing(px(2.0, u))
    .width(Length::Fill);
    let framed = cell_frame(t, u, content.into(), Length::FillPortion(46), false);
    button(framed)
        .on_press(Msg::OpenRemoteOverlay)
        .style(text_btn(t))
        .padding(0)
        .width(Length::FillPortion(46))
        .into()
}

fn checkin_cell<'a>(t: Tokens, u: f32, ck: Option<(usize, usize)>) -> Element<'a, Msg> {
    match ck {
        Some((done, total)) if total > 0 => {
            let complete = done >= total;
            let content = iced::widget::column![
                label(t, u, "每日签到"),
                row![
                    text(if complete { "✓ " } else { "" })
                        .size(body_px(13.0, u))
                        .color(t.ok),
                    num(done.to_string(), px(27.0, u))
                        .color(if complete { t.ok } else { t.tx }),
                    text(format!("/{total}"))
                        .size(body_px(11.0, u))
                        .color(t.tx3),
                ]
                .align_y(Alignment::End),
                segments(t, done, total, u),
            ]
            .spacing(px(3.0, u));
            button(cell_frame(t, u, content.into(), Length::Fill, false))
                .on_press(Msg::OpenManageTab(ManageTab::Checkin))
                .style(text_btn(t))
                .padding(0)
                .width(Length::Fill)
                .into()
        }
        _ => {
            let content = iced::widget::column![
                label(t, u, "每日签到"),
                num("——", px(27.0, u)).color(t.tx3),
                text("未启用").size(body_px(10.0, u)).color(t.tx3),
            ]
            .spacing(px(2.0, u));
            cell_frame(t, u, content.into(), Length::Fill, false).into()
        }
    }
}
