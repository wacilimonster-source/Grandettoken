//! 渠道详情弹层组装：分段路由与底部动作条（头部/大数字/空态拆至 `chrome.rs`）。

pub mod antigravity;
mod chrome;
pub mod codex;
pub mod codex_cards;
pub mod codex_free;
mod codex_plan_basis;
pub mod codex_tabs;
pub mod expiry;
mod expiry_labels;
pub mod expiry_qoder;
pub mod google_cloud;
pub mod grants;
pub mod ledger;
mod quota_pace;
pub mod quota_plan;
pub mod quota_plan_data;
pub mod quota_plan_panel;
pub mod usage;
mod usage_meta;

use std::collections::HashMap;

use iced::widget::{button, column, container, mouse_area, opaque, row, stack, Space};
use iced::{Alignment, Element, Length};
use tokenscope_core::codex_reset::Advice;
use tokenscope_core::config::Config;
use tokenscope_core::fetch::ChannelView;
use tokenscope_core::providers::Kind;

#[cfg(test)]
pub(crate) use chrome::{caption_text, icon_lit, no_key_hint, refresh_button_label};
use crate::detail_state::{DetailMsg, DetailState};
use crate::theme::{self, body_px, px, text_btn, txt as text, Tokens};
use crate::Msg;

pub struct DetailCtx<'a> {
    pub t: Tokens,
    pub u: f32,
    pub cfg: &'a Config,
    pub ch: &'a ChannelView,
    pub advice: Option<&'a Advice>,
    pub status: &'a str,
    pub state: &'a DetailState,
    pub now: i64,
    pub profile_sub_end: Option<i64>,
    pub profile_scope: Option<&'a str>,
    pub refreshing: bool,
    pub model_counts: &'a HashMap<String, usize>,
}

pub(crate) fn model_source(id: &str) -> bool {
    matches!(id, "4sapi" | "opencode-go" | "hapi" | "deepseek") || id.starts_with("custom-")
}

/// 渠道 ID 折叠为 16 位页键，切换详情渠道时立即归顶。
pub(crate) fn detail_scroll_key(id: &str) -> u16 {
    let mut h: u32 = 2_166_136_261;
    for b in id.as_bytes() {
        h ^= *b as u32;
        h = h.wrapping_mul(16_777_619);
    }
    ((h >> 16) ^ (h & 0xffff)) as u16
}

pub fn sheet<'a>(ctx: DetailCtx<'a>) -> Element<'a, Msg> {
    let t = ctx.t;
    let u = ctx.u;
    let c = ctx.ch;
    let mut body = column![].spacing(8);
    body = body.push(chrome::hero(t, u, c, ctx.cfg.show_used));
    body = body.push(chrome::caption(t, u, c));
    body = body.push(chrome::error_banner(t, u, c));
    if let Some(probe) = &ctx.state.probe {
        body = body.push(ledger::probe_section(t, u, probe));
    }

    if c.id == "google-cloud" {
        body = body.push(google_cloud::view(t, u, c, ctx.state.gc_busy, ctx.now));
    } else if !c.has_key {
        body = body.push(chrome::no_key_card(t, u, c));
    } else if c.id == "codex" && codex::is_free(c) {
        body = body.push(usage::windows_section(t, u, ctx.cfg, c, ctx.now));
        body = body.push(codex_free::free_section(t, u, c));
        body = body.push(usage::extras_section(t, u, c));
        body = body.push(usage::notes_section(t, u, c, ctx.now));
    } else {
        match c.kind {
            Kind::Points => {
                body = body.push(expiry::qoder_login_bar(
                    t,
                    u,
                    c,
                    ctx.state.qoder_logging,
                ));
                body = body.push(expiry::points_section(t, u, c, ctx.state, ctx.now));
                body = body.push(grants::grants_section(
                    t,
                    u,
                    c,
                    &ctx.state.grants_state,
                    &ctx.state.grants,
                    ctx.state.grants_all,
                    ctx.now,
                ));
            }
            Kind::Percent => {
                if antigravity::is_antigravity(&c.id) && !c.windows.is_empty() {
                    body = body.push(antigravity::windows_section(
                        t, u, ctx.cfg, c, ctx.state, ctx.now,
                    ));
                } else {
                    body = body.push(usage::windows_section(t, u, ctx.cfg, c, ctx.now));
                }
                if c.id == "codex" {
                    body = body.push(codex::view(
                        t,
                        u,
                        c,
                        ctx.advice,
                        ctx.status,
                        ctx.state,
                        ctx.now,
                        ctx.profile_sub_end,
                        ctx.profile_scope,
                    ));
                }
            }
            Kind::Amount => {
                body = body.push(usage::amount_core(t, u, c));
                body = body.push(usage::peak_line(t, u, c, ctx.now));
                body = body.push(usage::claim_section(t, u, c));
                body = body.push(ledger::spend_bars(t, u, c, &ctx.state.ledger, ctx.now));
                body = body.push(ledger::ledger_section(
                    t,
                    u,
                    &ctx.state.ledger_state,
                    &ctx.state.ledger,
                    ctx.state.ledger_all,
                    c,
                    ctx.now,
                ));
            }
        }
        let plan_ready = c.kind == Kind::Percent
            && quota_plan_data::kind(c).is_some()
            && !(c.id == "codex" && codex::is_free(c));
        if plan_ready {
            body = body.push(quota_plan_panel::panel(&ctx));
        }
        body = body.push(usage::extras_section(t, u, c));
        body = body.push(usage::checkin_line(
            t,
            u,
            ctx.state.checkin_state.as_ref(),
            ctx.now,
        ));
        body = body.push(usage::notes_section(t, u, c, ctx.now));
        body = body.push(antigravity::snapshot_notice(t, u, c, ctx.now));
    }

    let is_gc = c.id == "google-cloud";
    let refresh_busy = if is_gc {
        ctx.state.gc_busy || ctx.refreshing
    } else {
        ctx.refreshing
    };
    let refresh_msg = if is_gc {
        Msg::GoogleCloudRefresh
    } else {
        Msg::RefreshNow
    };
    let mut actions = row![button(
        text(chrome::refresh_button_label(c, refresh_busy))
            .size(body_px(11.0, u))
            .color(if refresh_busy { t.tx4 } else { t.tx2 }),
    )
    .on_press_maybe((!refresh_busy).then_some(refresh_msg))
    .style(theme::btn_style(t, false))
    .padding([4, 9])]
    .spacing(5)
    .align_y(Alignment::Center);
    if c.has_key && !is_gc && !antigravity::is_antigravity(&c.id) {
        actions = actions.push(
            button(
                text(if ctx.state.probing { "测试中…" } else { "测试连接" })
                    .size(body_px(10.5, u))
                    .color(if ctx.state.probing { t.tx4 } else { t.tx3 }),
            )
            .on_press_maybe(
                (!ctx.state.probing).then_some(Msg::Detail(DetailMsg::RunProbe(c.id.clone()))),
            )
            .style(text_btn(t))
            .padding([4, 7]),
        );
    }
    if c.has_key && model_source(&c.id) {
        let label = match ctx.model_counts.get(&c.id) {
            Some(n) => format!("模型 · {n}"),
            None => "模型与端点".into(),
        };
        actions = actions.push(
            button(text(label).size(body_px(10.5, u)).color(t.tx2))
                .on_press(Msg::OpenVaultForChannel(c.id.clone()))
                .style(text_btn(t))
                .padding([4, 7]),
        );
    }
    actions = actions.push(Space::with_width(Length::Fill));
    actions = actions.push(
        button(text("设置与管理").size(body_px(11.0, u)).color(t.btn_text))
            .on_press(Msg::OpenManageChannel(c.id.clone()))
            .style(theme::accent_btn(t))
            .padding([4, 10]),
    );

    let body = container(column![body])
        .width(Length::Fill)
        .padding(iced::Padding {
            top: px(14.0, u),
            right: px(20.0, u),
            bottom: px(14.0, u),
            left: px(20.0, u),
        });
    let sheet = container(
        column![
            chrome::header_layer(t, u, c),
            crate::ui::smooth_scroll::vscroll_page(t, detail_scroll_key(&c.id), body),
            chrome::actions_layer(t, u, actions.into()),
        ]
        .width(Length::Fill)
        .height(Length::Fill),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .style(move |_| chrome::sheet_style(t));

    let light = t.bg.r > 0.5;
    let backdrop = mouse_area(
        container(Space::with_width(Length::Fill))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| container::Style {
                background: Some(
                    theme::hexa(0x000000, if light { 0.26 } else { 0.46 }).into(),
                ),
                ..Default::default()
            }),
    )
    .on_press(Msg::CloseDetail);
    let sheet_box = container(opaque(sheet))
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(iced::Padding {
            top: px(36.0, u),
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        });
    container(stack![backdrop, sheet_box])
        .width(Length::Fill)
        .height(Length::Fill)
        .padding(iced::Padding {
            top: px(45.0, u),
            right: 0.0,
            bottom: px(40.0, u),
            left: 0.0,
        })
        .into()
}
