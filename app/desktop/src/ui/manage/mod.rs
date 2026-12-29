//! 设置与管理页（1:1 对齐原版 10 项索引 + 渠道/模型/代理/签到/外观/运行/密钥箱/网关/同步/关于）。

pub mod about;
pub mod advanced;
pub mod channels;
mod channels_custom;
mod channels_extra;
mod channels_keyring;
pub(crate) mod channels_order;
pub mod checkin;
pub(crate) mod checkin_sections;
pub(crate) mod checkin_text;
pub mod display;
pub mod gateway;
mod gateway_access;
pub(crate) mod gateway_channels;
pub(crate) mod gateway_diag;
mod gateway_model_drawer;
mod gateway_publish_form;
pub(crate) mod gateway_usage;
pub mod helpers;
mod index_icons;
mod index_subtitles;
mod manage_msg;
pub mod run;

pub use manage_msg::ManageUiMsg;
#[cfg(test)]
mod scroll_tests;
pub mod sync;
mod sync_cards;
mod sync_channels;
pub(crate) mod sync_recovery;
pub mod vault;
pub(crate) mod vault_form;
pub(crate) mod vault_models_ui;
mod vault_search_preview;

use iced::widget::{button, column, container, row, stack, Space};
use iced::{Alignment, Border, Element, Length};
use tokenscope_core::config::Config;
use tokenscope_core::fetch::ChannelView;
use tokenscope_core::store::VaultItem;
use tokenscope_core::view::HomeView;
use tokenscope_runtime::commander::CommanderSnapshot;
use tokenscope_runtime::sync_svc::SyncBrief;
use tokenscope_runtime::updater::UpdateState;

use crate::theme::{self, body_px, px, semibold, text_btn, txt as text, Tokens};
use crate::ui::widgets::dot;
use crate::Msg;
use helpers::{index_service_dot, index_title, INDEX_GROUPS};
use index_subtitles::index_subtitle_ctx;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManageTab {
    Index,
    Channels,
    Checkin,
    Display,
    Run,
    Vault,
    Gateway,
    Commander,
    Sync,
    About,
}

pub struct ManageCtx<'a> {
    pub cfg: &'a Config,
    pub home: Option<&'a HomeView>,
    pub channels: &'a [ChannelView],
    pub channel_form: &'a channels::ChannelFormState,
    pub update: Option<&'a UpdateState>,
    pub update_phase: crate::overlay_state::UpdatePhase,
    pub update_msg: &'a str,
    pub update_progress: Option<(u64, Option<u64>)>,
    pub log_tail: &'a str,
    pub vault_query: &'a str,
    pub vault_items: &'a [VaultItem],
    pub vault_revealed: Option<&'a (String, String)>,
    pub services: &'a tokenscope_runtime::ServiceRuntimeStatus,
    pub commander: &'a CommanderSnapshot,
    pub sync_brief: &'a SyncBrief,
    pub checkin_days: &'a [(String, Vec<tokenscope_core::store::CheckinDayAgg>)],
    pub checkin_history: &'a [(String, tokenscope_core::store::CheckinRow)],
    pub checkin_first_ts: &'a std::collections::HashMap<String, i64>,
    pub checkin_month_credits: f64,
    pub checkin_error: Option<&'a str>,
    pub checkin_filter: &'a str,
    pub checkin_busy: Option<&'a str>,
    pub checkin_note: &'a str,
    pub gc_busy: bool,
    pub vault_sort: u8,
    pub vault_form: &'a vault::VaultFormState,
    pub vault_delete_pending: Option<&'a (String, Vec<String>, Vec<String>)>,
    pub vault_models: &'a crate::vault_models_state::VaultModelsState,
    pub gateway: &'a crate::gateway_state::GatewayState,
    pub ag_names: &'a std::collections::HashMap<String, String>,
    pub ag_path: &'a str,
    pub folded: &'a [String],
    pub sync_state: &'a crate::sync_state::SyncUiState,
    pub run_state: &'a crate::run_state::RunState,
    pub manage_focus: Option<usize>,
    pub return_target: &'a crate::handlers::ManageReturn,
}

pub fn view<'a>(t: Tokens, u: f32, tab: ManageTab, ctx: ManageCtx<'a>) -> Element<'a, Msg> {
    let title = index_title(tab);
    let back_label = match ctx.return_target {
        crate::handlers::ManageReturn::Detail(_) if tab != ManageTab::Index => "← 返回详情",
        _ => "←",
    };
    // 原版 `.mhead`：全宽 `bg2` 顶条 + 底部分割线 + `←` 返回按钮 + 粗体标题。
    let header = row![
        button(text(back_label).size(body_px(13.5, u)).color(t.tx2))
            .on_press(Msg::ManageBack)
            .style(text_btn(t))
            .padding([3, 7]),
        semibold(title, body_px(14.0, u)).color(t.tx),
        Space::with_width(Length::Fill),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let body: Element<'a, Msg> = match tab {
        ManageTab::Index => index_view(t, u, &ctx),
        ManageTab::Channels => channels::view(
            t,
            u,
            channels::ChannelsCtx {
                cfg: ctx.cfg,
                home: ctx.home,
                channels: ctx.channels,
                form: ctx.channel_form,
                vault_items: ctx.vault_items,
                vault_default_channels: &ctx.vault_form.default_channels,
                ag_names: ctx.ag_names,
                ag_path: ctx.ag_path,
                gc_busy: ctx.gc_busy,
                checkin_busy: ctx.checkin_busy,
            },
        ),
        ManageTab::Checkin => checkin::view(
            t,
            u,
            checkin::CheckinCtx {
                cfg: ctx.cfg,
                days_by_channel: ctx.checkin_days,
                history: ctx.checkin_history,
                first_ts: ctx.checkin_first_ts,
                month_credits: ctx.checkin_month_credits,
                load_error: ctx.checkin_error,
                filter: ctx.checkin_filter,
                act_filter: ctx.run_state.ck_act_filter,
                busy: ctx.checkin_busy,
                note: ctx.checkin_note,
                act_open: ctx.run_state.ck_act_open,
                hist_open: ctx.run_state.ck_hist_open,
                cfg_open: ctx.run_state.ck_cfg_open,
                hist_limit: ctx.run_state.ck_hist_limit.max(20),
            },
        ),
        ManageTab::Display => display::view(t, u, ctx.cfg, ctx.channels, ctx.folded),
        ManageTab::Run => run::view(
            t,
            u,
            run::RunCtx {
                cfg: ctx.cfg,
                state: ctx.run_state,
            },
        ),
        ManageTab::Vault => vault::view(
            t,
            u,
            vault::VaultCtx {
                query: ctx.vault_query,
                sort: ctx.vault_sort,
                items: ctx.vault_items,
                channels: ctx.channels,
                revealed: ctx.vault_revealed,
                form: ctx.vault_form,
                delete_pending: ctx.vault_delete_pending,
                vault_models: ctx.vault_models,
                gateway: ctx.gateway.status.as_ref(),
            },
        ),
        ManageTab::Gateway => gateway::view(
            t,
            u,
            gateway::GatewayCtx {
                state: ctx.gateway,
                vault_items: ctx.vault_items,
            },
        ),
        ManageTab::Commander => advanced::commander_view(
            t,
            u,
            ctx.commander,
            ctx.run_state.commander_guide_open,
            ctx.run_state.commander_busy,
        ),
        ManageTab::Sync => sync::view(
            t,
            u,
            sync::SyncCtx {
                state: ctx.sync_state,
                cfg: ctx.cfg,
                channels: ctx.channels,
            },
        ),
        ManageTab::About => about::view(
            t,
            u,
            about::AboutCtx {
                cfg: ctx.cfg,
                state: ctx.run_state,
                update: ctx.update,
                update_phase: ctx.update_phase,
                update_msg: ctx.update_msg,
                update_progress: ctx.update_progress,
                log_tail: ctx.log_tail,
            },
        ),
    };

    // 滚动区从 y=0 起始（header 叠在上方、内容顶部留出 header 高度），规避 Iced 0.13 命中偏移。
    let scroll_key = manage_scroll_key(tab, ctx.gateway.tab);
    let body_scroll = manage_scroll(t, scroll_key, column![
        Space::with_height(Length::Fixed(px(46.0, u))),
        container(body).padding(iced::Padding {
            top: px(8.0, u),
            right: px(14.0, u),
            bottom: px(14.0, u),
            left: px(14.0, u),
        }),
    ]
    .width(Length::Fill).into());
    let header_layer = column![
        container(header)
            .padding(iced::Padding {
                top: px(8.0, u),
                right: px(12.0, u),
                bottom: px(8.0, u),
                left: px(10.0, u),
            })
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(t.bg2.into()),
                ..Default::default()
            }),
        container(Space::with_height(Length::Fixed(1.0)))
            .width(Length::Fill)
            .height(Length::Fixed(1.0))
            .style(move |_| container::Style {
                background: Some(t.line.into()),
                ..Default::default()
            }),
    ]
    .spacing(0);
    stack![body_scroll, iced::widget::opaque(header_layer)]
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

pub(super) fn manage_scroll_key(tab: ManageTab, gateway_subtab: u8) -> u16 {
    let sub = if tab == ManageTab::Gateway {
        (gateway_subtab as u16) & 0x0f
    } else {
        0
    };
    ((tab as u16) << 4) | sub
}

pub fn manage_scroll_id() -> iced::widget::scrollable::Id {
    iced::widget::scrollable::Id::new("gt-manage-scroll")
}

fn manage_scroll<'a>(t: Tokens, key: u16, body: Element<'a, Msg>) -> Element<'a, Msg> {
    crate::ui::smooth_scroll::vscroll_page_id(t, manage_scroll_id(), key, body)
}

fn index_view<'a>(t: Tokens, u: f32, ctx: &ManageCtx<'a>) -> Element<'a, Msg> {
    let mut col = column![].spacing(px(8.0, u));
    let mut idx = 0usize;
    for (g_idx, &(group_title, tabs)) in INDEX_GROUPS.iter().enumerate() {
        col = col.push(
            container(semibold(group_title, body_px(10.5, u)).color(t.tx4)).padding(
                iced::Padding {
                    top: if g_idx == 0 { 0.0 } else { px(6.0, u) },
                    right: px(4.0, u),
                    bottom: 0.0,
                    left: px(4.0, u),
                },
            ),
        );
        for &target in tabs {
            let name = index_title(target);
            let sub = index_subtitle_ctx(target, ctx);
            let focused = ctx.manage_focus == Some(idx);
            let icon_tile = container(index_icons::entry(u, target))
                .center_x(Length::Fixed(px(30.0, u)))
                .center_y(Length::Fixed(px(30.0, u)))
                .style(move |_| container::Style {
                    background: Some(t.ac_bg.into()),
                    border: Border {
                        radius: px(8.0, u).into(),
                        ..Default::default()
                    },
                    ..Default::default()
                });
            let sub_color = if sub.contains("失败") {
                t.bad
            } else if sub.contains("需处理") {
                t.warn
            } else {
                t.tx3
            };
            let mut row_body = row![
                icon_tile,
                column![
                    semibold(name, body_px(13.0, u)).color(t.tx),
                    text(sub).size(body_px(11.0, u)).color(sub_color),
                ]
                .spacing(2)
                .width(Length::Fill),
            ]
            .spacing(px(10.0, u))
            .align_y(Alignment::Center);
            if let Some(kind) = index_service_dot(target, ctx.services, ctx.commander, ctx.sync_brief)
            {
                row_body = row_body.push(dot(t, kind, u));
            }
            row_body = row_body.push(index_icons::chevron(u));
            let card = button(
                container(row_body)
                    .padding([px(12.0, u), px(12.0, u)])
                    .width(Length::Fill),
            )
            .on_press(Msg::SelectManageTab(target))
            .style(move |th, status| {
                let mut s = theme::card_btn_style(t)(th, status);
                s.border.radius = px(11.0, u).into();
                if focused {
                    s.border.color = t.ac;
                    s.border.width = 1.5;
                }
                s
            })
            .padding(0)
            .width(Length::Fill);
            col = col.push(card);
            idx += 1;
        }
    }
    col = col.push(
        container(
            text("设置只影响本机 · 密钥在 Windows 凭据管理器")
                .size(body_px(10.5, u))
                .color(t.tx4),
        )
        .padding([px(6.0, u), px(4.0, u)]),
    );
    col.into()
}
