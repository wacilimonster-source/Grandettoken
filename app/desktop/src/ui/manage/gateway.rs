//! 本地模型网关（常驻顶部状态卡 + 错误横幅 + 3 页签「渠道 / 接入设置 / 用量账本」）。

use iced::widget::{button, column, container, row, Space};
use iced::{Alignment, Border, Element, Length};
use tokenscope_core::store::VaultItem;

use super::gateway_access::access_tab;
use super::gateway_channels::channels_tab;
use crate::gateway_state::GatewayState;
use crate::theme::{self, body_px, card_style, px, semibold, txt as text, Tokens};
use crate::ui::widgets::{dot, DotKind};
use crate::Msg;

pub struct GatewayCtx<'a> {
    pub state: &'a GatewayState,
    pub vault_items: &'a [VaultItem],
    #[allow(dead_code)]
    pub inject_states: &'a [tokenscope_core::inject::ClientState],
    #[allow(dead_code)]
    pub inject_log: &'a [tokenscope_core::inject::InjectRecord],
    #[allow(dead_code)]
    pub inject_loading: bool,
}

pub(super) fn chip_owned<'a>(
    t: Tokens,
    u: f32,
    label: String,
    on: bool,
    msg: Msg,
) -> Element<'a, Msg> {
    button(text(label).size(body_px(10.5, u)))
        .on_press(msg)
        .style(theme::btn_tone(
            t,
            if on {
                theme::BtnTone::Chip(true)
            } else {
                theme::BtnTone::Quiet
            },
        ))
        .padding([3, 8])
        .into()
}

pub(super) fn chip<'a>(t: Tokens, u: f32, label: &'a str, on: bool, msg: Msg) -> Element<'a, Msg> {
    button(text(label).size(body_px(10.5, u)))
        .on_press(msg)
        .style(theme::btn_tone(
            t,
            if on {
                theme::BtnTone::Chip(true)
            } else {
                theme::BtnTone::Quiet
            },
        ))
        .padding([3, 8])
        .into()
}

pub fn view<'a>(t: Tokens, u: f32, ctx: GatewayCtx<'a>) -> Element<'a, Msg> {
    let g = ctx.state;
    let running = g.status.as_ref().map(|s| s.running).unwrap_or(false);
    let ch_count = g
        .status
        .as_ref()
        .map(|s| s.settings.channels.len())
        .unwrap_or(0);
    let model_count = g.unified_models().len();
    let port = g.status.as_ref().map(|s| s.settings.port.to_string()).unwrap_or_else(|| "—".into());
    let lan_label = if g.status.as_ref().is_some_and(|s| s.settings.lan) {
        "局域网已开"
    } else {
        "仅本机"
    };
    let startup_err = g
        .status
        .as_ref()
        .and_then(|s| s.startup_error.as_deref())
        .filter(|s| !s.is_empty());

    // 1. 常驻顶部状态卡（1:1 对齐 legacy_gateway.png）
    let mut header_row = row![
        dot(
            t,
            if running {
                DotKind::Ok
            } else if startup_err.is_some() {
                DotKind::Bad
            } else {
                DotKind::Off
            },
            u,
        ),
        text(format!(
            "{}  端口 {} · {} 渠道 · {} 模型 · {}",
            if running { "运行中" } else { "已停止" },
            port,
            ch_count,
            model_count,
            lan_label
        ))
        .size(body_px(11.5, u))
        .color(if running { t.tx } else { t.tx2 })
        .width(Length::Fill),
    ]
    .spacing(7)
    .align_y(Alignment::Center);

    if running {
        header_row = header_row
            .push(
                button(text("重启").size(body_px(11.0, u)))
                    .on_press(Msg::GatewayRestart)
                    .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                    .padding([4, 9]),
            )
            .push(
                button(text("停止网关").size(body_px(11.0, u)))
                    .on_press(Msg::GatewayStop)
                    .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                    .padding([4, 10]),
            );
    } else {
        header_row = header_row.push(
            button(semibold("启动网关", body_px(11.5, u)))
                .on_press(Msg::GatewayStart)
                .style(theme::btn_tone(t, theme::BtnTone::Accent))
                .padding([5, 11]),
        );
    }

    let mut col = column![card(t, header_row)].spacing(8);

    if let Some(err) = startup_err {
        col = col.push(
            text(format!("启动失败：{err}"))
                .size(body_px(11.0, u))
                .color(t.bad),
        );
    }
    if !g.busy.is_empty() {
        col = col.push(text(g.busy.as_str()).size(body_px(11.0, u)).color(t.warn));
    } else if !g.note.is_empty() && !g.note.starts_with("运行中") && !g.note.starts_with("已停止") {
        col = col.push(text(g.note.as_str()).size(body_px(11.0, u)).color(t.tx3));
    }

    // 2. 三段式导航栏（渠道 / 接入设置 / 用量账本；选中与未选中统一矩形圆角，不跳形）
    let mut tabs = row![].spacing(4).width(Length::Fill);
    for (idx, label) in ["渠道", "接入设置", "用量账本"].iter().enumerate() {
        let on = g.tab as usize == idx;
        tabs = tabs.push(
            button(
                container(
                    if on {
                        semibold(*label, body_px(11.5, u)).color(t.btn_text)
                    } else {
                        text(*label).size(body_px(11.5, u)).color(t.tx2)
                    },
                )
                .center_x(Length::Fill),
            )
            .on_press(Msg::GatewayTab(idx as u8))
            .style(theme::seg_btn_style(t, on))
            .padding([px(5.0, u), px(4.0, u)])
            .width(Length::Fill),
        );
    }
    col = col.push(
        container(tabs)
            .padding(3)
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(t.bg2.into()),
                border: Border { color: t.line, width: 1.0, radius: 8.0.into() },
                ..Default::default()
            }),
    );

    match g.tab {
        0 => col = col.push(channels_tab(t, u, g, ctx.vault_items)),
        1 => col = col.push(access_tab(t, u, g)),
        _ => col = col.push(super::gateway_usage::usage_tab(t, u, g)),
    }
    col.push(Space::with_height(2)).into()
}

pub(super) fn card<'a>(t: Tokens, body: impl Into<Element<'a, Msg>>) -> Element<'a, Msg> {
    container(body.into())
        .padding([9, 11])
        .width(Length::Fill)
        .style(move |_| card_style(t))
        .into()
}
