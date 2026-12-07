//! 主面板：顶栏 + 风险带 + 状态横幅 + 渠道列表（三种布局/折叠组）+ 底栏。

pub mod cards;
pub mod cards_layout;
pub mod cards_rail;
pub mod cards_thumb;
pub mod compact;
pub mod dock;
pub mod footer;
mod home_parts;
pub mod metrics;
pub mod pill;
pub mod quota_banner;
pub mod risk_band;
pub mod risk_band_thumb;
pub mod top_bar;

use iced::widget::{button, column, container, row, Space};
use iced::{Alignment, Border, Element, Length};
use tokenscope_core::config::Config;
use tokenscope_core::fetch::ChannelView;
use tokenscope_core::view::{self, FormRow, HomeView, ViewInput};
use tokenscope_runtime::commander::CommanderSnapshot;
use tokenscope_runtime::ServiceRuntimeStatus;

use crate::overlay_state::UpdatePhase;
use crate::theme::{body_px, px, text_btn, txt as text, Tokens};
use crate::ui::manage::ManageTab;
use crate::window_form::PanelLayout;
use crate::Msg;

use self::cards::CardCtx;
use self::home_parts::{banner, checkin_strip, empty_state, inset, thumbnail_heading};

pub struct PanelCtx<'a> {
    pub t: Tokens,
    pub u: f32,
    pub cfg: &'a Config,
    pub home: Option<&'a HomeView>,
    pub channels: &'a [ChannelView],
    pub remote_links: &'a tokenscope_runtime::sync_flow::RemoteLinksSnapshot,
    pub services: &'a ServiceRuntimeStatus,
    pub commander: &'a CommanderSnapshot,
    pub footer_active: footer::FooterActive,
    pub layout: PanelLayout,
    pub expiry_only: bool,
    pub folded: &'a [String],
    pub fold_open: bool,
    pub focus: Option<usize>,
    pub now: i64,
    pub refreshing: bool,
    pub refresh_flash: bool,
    pub update_version: Option<&'a str>,
    pub update_phase: UpdatePhase,
    pub update_progress: Option<(u64, Option<u64>)>,
    pub promo_new: usize,
    pub promo_failed: bool,
    /// 套餐计划事件（Go/Gemini/Codex），用于「今天该用」与风险带套餐截止。
    pub plan_events: Vec<quota_banner::PlanEvent>,
}

/// 统一的首页可见渠道筛选与排序（列表渲染与键盘焦点索引共用，绝不分叉）。
pub fn ordered_channels<'a>(
    channels: &'a [ChannelView],
    home: Option<&HomeView>,
    plan_events: &[quota_banner::PlanEvent],
    expiry_only: bool,
    now: i64,
) -> Vec<&'a ChannelView> {
    let visible: Vec<&'a ChannelView> = channels
        .iter()
        .filter(|c| c.has_key && !c.hidden)
        .filter(|c| !expiry_only || metrics::nearest_expiry_at(c, plan_events, now, 7).is_some())
        .collect();
    let mut ordered: Vec<&'a ChannelView> = if let Some(home) = home {
        let mut out = Vec::with_capacity(visible.len());
        for id in &home.order {
            if let Some(c) = visible.iter().find(|c| &c.id == id) {
                out.push(*c);
            }
        }
        for c in &visible {
            if !out.iter().any(|x| x.id == c.id) {
                out.push(*c);
            }
        }
        out
    } else {
        visible
    };
    if expiry_only {
        ordered.sort_by_key(|c| metrics::nearest_expiry_at(c, plan_events, now, 7).unwrap_or(i64::MAX));
    }
    ordered
}

pub fn panel<'a>(ctx: PanelCtx<'a>) -> Element<'a, Msg> {
    let t = ctx.t;
    let u = ctx.u;
    let last_updated = top_bar::last_updated_of(ctx.channels);
    let top = top_bar::view(
        t,
        u,
        top_bar::TopBar {
            cfg: ctx.cfg,
            refreshing: ctx.refreshing,
            refresh_flash: ctx.refresh_flash,
            last_updated,
            now: ctx.now,
            update_version: ctx.update_version,
            update_phase: ctx.update_phase,
            update_progress: ctx.update_progress,
        },
    );
    let risk = risk_band::view(
        t,
        u,
        risk_band::RiskCtx {
            home: ctx.home,
            channels: ctx.channels,
            remote_links: ctx.remote_links,
            expiry_only: ctx.expiry_only,
            now: ctx.now,
            packages: &ctx.plan_events,
            layout: ctx.layout,
        },
    );
    let mut center = column![].spacing(0).height(Length::Fill);
    center = center.push(inset(quota_banner::banner(t, u, &ctx.plan_events), u));
    if let Some(home) = ctx.home {
        if home.error_count >= 3 {
            center = center.push(inset(
                banner(
                    t,
                    u,
                    format!("{} 个渠道取数失败 · 可能是网络或系统代理", home.error_count),
                    t.bad,
                    t.bad_bg,
                    Some(("看诊断", Msg::OpenManageTab(ManageTab::Run))),
                ),
                u,
            ));
        }
        if let Some(ck) = &home.checkin {
            if ck.total > 0 && ck.done < ck.total {
                center = center.push(inset(checkin_strip(&ctx, ck), u));
            }
        }
    }
    center = center.push(channel_list(&ctx));
    column![
        top,
        risk,
        center,
        footer::view(
            t,
            u,
            footer::FooterCtx {
                active: ctx.footer_active,
                layout: ctx.layout,
                commander: ctx.commander,
                services: ctx.services,
                promo_new: ctx.promo_new,
                promo_failed: ctx.promo_failed,
                update_version: ctx.update_version,
            },
        ),
    ]
    .height(Length::Fill)
    .into()
}

/// 供设置页与优惠页复用的主面板顶栏 + 底栏外框，确保切换后顶栏不消失且窗口仍可拖动。
pub fn panel_shell<'a>(ctx: PanelCtx<'a>, body: Element<'a, Msg>) -> Element<'a, Msg> {
    let t = ctx.t;
    let u = ctx.u;
    let last_updated = top_bar::last_updated_of(ctx.channels);
    let top = top_bar::view(
        t,
        u,
        top_bar::TopBar {
            cfg: ctx.cfg,
            refreshing: ctx.refreshing,
            refresh_flash: ctx.refresh_flash,
            last_updated,
            now: ctx.now,
            update_version: ctx.update_version,
            update_phase: ctx.update_phase,
            update_progress: ctx.update_progress,
        },
    );
    let foot = footer::view(
        t,
        u,
        footer::FooterCtx {
            active: ctx.footer_active,
            layout: ctx.layout,
            commander: ctx.commander,
            services: ctx.services,
            promo_new: ctx.promo_new,
            promo_failed: ctx.promo_failed,
            update_version: ctx.update_version,
        },
    );
    column![
        top,
        container(body).width(Length::Fill).height(Length::Fill),
        foot,
    ]
    .height(Length::Fill)
    .into()
}

pub fn row_for(home: Option<&HomeView>, cfg: &Config, c: &ChannelView, now: i64) -> FormRow {
    if let Some(home) = home {
        if let Some(r) = home.rows.iter().find(|r| r.id == c.id) {
            return r.clone();
        }
    }
    view::row_of(c, None, &ViewInput::from_cfg(cfg, now))
}

fn channel_list<'a>(ctx: &PanelCtx<'a>) -> Element<'a, Msg> {
    let ordered = ordered_channels(
        ctx.channels,
        ctx.home,
        &ctx.plan_events,
        ctx.expiry_only,
        ctx.now,
    );
    if ordered.is_empty() {
        return empty_state(ctx);
    }
    let t = ctx.t;
    let u = ctx.u;
    let make = |c: &'a ChannelView, idx: usize, layout: PanelLayout| {
        let r = row_for(ctx.home, ctx.cfg, c, ctx.now);
        let card_ctx = CardCtx {
            t,
            u,
            cfg: ctx.cfg,
            now: ctx.now,
            focused: ctx.focus == Some(idx),
            layout,
        };
        cards::card(&card_ctx, c, r)
    };

    match ctx.layout {
        PanelLayout::Single => single_layout(ctx, &ordered, make),
        PanelLayout::Double => grid_layout(ctx, &ordered, PanelLayout::Double, make),
        PanelLayout::Thumbnail => {
            let mut col = column![].spacing(px(8.0, u));
            col = col.push(thumbnail_heading(ctx, ordered.len()));
            col = col.push(grid_layout(ctx, &ordered, PanelLayout::Thumbnail, make));
            col.into()
        }
    }
}

fn single_layout<'a>(
    ctx: &PanelCtx<'a>,
    ordered: &[&'a ChannelView],
    make: impl Fn(&'a ChannelView, usize, PanelLayout) -> Element<'a, Msg>,
) -> Element<'a, Msg> {
    let t = ctx.t;
    let u = ctx.u;
    let mut col = column![].spacing(px(6.0, u)).padding([px(6.0, u), px(10.0, u)]);
    let (folded, normal): (Vec<&ChannelView>, Vec<&ChannelView>) = ordered
        .iter()
        .partition(|c| ctx.folded.iter().any(|f| f == &c.id));

    for (i, c) in normal.iter().enumerate() {
        col = col.push(make(c, i, PanelLayout::Single));
    }
    if !folded.is_empty() {
        let open = ctx.fold_open;
        let header_idx = normal.len();
        let focused = ctx.focus == Some(header_idx);
        let header = button(
            row![
                text(format!(
                    "{} {} 个已收起渠道",
                    if open { "▾" } else { "▸" },
                    folded.len()
                ))
                .size(body_px(11.0, u))
                .color(t.tx3),
                Space::with_width(Length::Fill),
                text(if open { "收起" } else { "展开" })
                    .size(body_px(10.5, u))
                    .color(t.tx4),
            ]
            .align_y(Alignment::Center),
        )
        .on_press(Msg::ToggleFoldGroup)
        .style(move |theme, status| {
            let mut s = text_btn(t)(theme, status);
            if focused {
                s.border = Border {
                    color: t.ac,
                    width: 1.5,
                    radius: 6.0.into(),
                };
            }
            s
        })
        .padding([4, 6])
        .width(Length::Fill);
        col = col.push(header);
        if open {
            for (j, c) in folded.iter().enumerate() {
                col = col.push(make(c, header_idx + 1 + j, PanelLayout::Single));
            }
        }
    }
    crate::ui::smooth_scroll::vscroll_id(
        t,
        iced::widget::scrollable::Id::new("home-single-list"),
        col,
    )
}

fn grid_layout<'a>(
    ctx: &PanelCtx<'a>,
    ordered: &[&'a ChannelView],
    layout: PanelLayout,
    make: impl Fn(&'a ChannelView, usize, PanelLayout) -> Element<'a, Msg>,
) -> Element<'a, Msg> {
    let u = ctx.u;
    let mut col = column![]
        .spacing(px(8.0, u))
        .padding([px(6.0, u), px(12.0, u)]);
    let mut idx = 0usize;
    for pair in ordered.chunks(2) {
        let mut r = row![].spacing(px(8.0, u));
        for c in pair {
            r = r.push(container(make(c, idx, layout)).width(Length::FillPortion(1)));
            idx += 1;
        }
        if pair.len() == 1 {
            r = r.push(Space::with_width(Length::FillPortion(1)));
        }
        col = col.push(r);
    }
    crate::ui::smooth_scroll::vscroll_id(
        ctx.t,
        iced::widget::scrollable::Id::new(format!("home-grid-{}", layout as u8)),
        col,
    )
}
