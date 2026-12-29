//! 网关「接入设置」页签（服务监听/局域网 IPv4 选择/鉴权密钥与各协议接入地址）。

use iced::widget::{button, column, container, row, text_input, Space};
use iced::{Alignment, Border, Element, Length};

use crate::gateway_state::GatewayState;
use crate::theme::{self, body_px, semibold, txt as text, Tokens};
use crate::ui::manage::ManageUiMsg;
use crate::ui::widgets::switch;
use crate::Msg;

use super::gateway::{card, chip_owned};

pub(super) fn access_tab<'a>(t: Tokens, u: f32, g: &'a GatewayState) -> Element<'a, Msg> {
    let running = g.status.as_ref().is_some_and(|s| s.running);
    let lan_ips = g
        .status
        .as_ref()
        .map(|s| s.lan_ips.as_slice())
        .unwrap_or(&[]);
    let mut col = column![].spacing(8);

    // 1. 服务与安全
    let apply_label = if running { "保存并重启" } else { "保存并启动" };
    if g.dirty_network {
        col = col.push(
            container(
                row![
                    text("网络配置有未保存修改")
                        .size(body_px(11.0, u))
                        .color(t.warn)
                        .width(Length::Fill),
                    button(text(apply_label).size(body_px(10.5, u)))
                        .on_press(Msg::GatewayApplyNetwork)
                        .style(theme::btn_tone(t, theme::BtnTone::Accent))
                        .padding([3, 9]),
                    button(text("撤销").size(body_px(10.5, u)))
                        .on_press(Msg::Manage(ManageUiMsg::GatewayDiscardNetwork))
                        .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                        .padding([3, 8]),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding([7, 10])
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(t.warn_bg.into()),
                border: Border {
                    color: t.warn,
                    width: 1.0,
                    radius: 8.0.into(),
                },
                ..Default::default()
            }),
        );
    }
    let mut sec = column![
        semibold("服务与安全", body_px(12.5, u)).color(t.tx),
        row![
            text("监听端口").size(body_px(11.0, u)).color(t.tx2),
            text_input("18771", &g.port)
                .on_input(Msg::GatewayPort)
                .on_submit(Msg::GatewayApplyNetwork)
                .width(Length::Fixed(82.0))
                .style(theme::input_style(t)),
            button(text(apply_label).size(body_px(10.5, u)))
                .on_press(Msg::GatewayApplyNetwork)
                .style(theme::btn_tone(t, theme::BtnTone::Accent))
                .padding([3, 9]),
            Space::with_width(Length::Fill),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
        row![
            column![
                text("允许局域网访问").size(body_px(11.5, u)).color(t.tx),
                text("监听 0.0.0.0；开启时强制要求访问鉴权")
                    .size(body_px(10.0, u))
                    .color(t.tx4),
            ]
            .spacing(1)
            .width(Length::Fill),
            switch(t, u, g.lan, Msg::GatewayToggleLan),
        ]
        .align_y(Alignment::Center),
        row![
            column![
                text("启用 Bearer 鉴权").size(body_px(11.5, u)).color(t.tx),
                text(if g.lan {
                    "局域网模式下已强制开启"
                } else {
                    "仅本机时可按需关闭"
                })
                .size(body_px(10.0, u))
                .color(t.tx4),
            ]
            .spacing(1)
            .width(Length::Fill),
            switch(t, u, g.auth || g.lan, Msg::GatewayToggleAuth),
        ]
        .align_y(Alignment::Center),
        row![
            button(text("复制密钥").size(body_px(10.5, u)))
                .on_press(Msg::GatewayCopySecret)
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([3, 8]),
            button(
                text(if g.secret.is_empty() {
                    "显示密钥（8秒）"
                } else {
                    "隐藏密钥"
                })
                .size(body_px(10.5, u)),
            )
            .on_press(if g.secret.is_empty() {
                Msg::GatewaySecret(false)
            } else {
                Msg::Manage(ManageUiMsg::GatewayHideSecret)
            })
            .style(theme::btn_tone(t, theme::BtnTone::Quiet))
            .padding([3, 8]),
            if g.rotate_confirm {
                button(text("确认轮换").size(body_px(10.5, u)))
                    .on_press(Msg::GatewaySecret(true))
                    .style(theme::btn_tone(t, theme::BtnTone::Danger))
                    .padding([3, 8])
            } else {
                button(text("轮换密钥").size(body_px(10.5, u)))
                    .on_press(Msg::GatewayAskRotate)
                    .style(theme::btn_tone(t, theme::BtnTone::Danger))
                    .padding([3, 8])
            },
            if g.rotate_confirm {
                Element::from(
                    button(text("取消").size(body_px(10.5, u)))
                        .on_press(Msg::GatewayCancelRotate)
                        .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                        .padding([3, 6]),
                )
            } else {
                Element::from(Space::with_width(0))
            },
        ]
        .spacing(5)
        .align_y(Alignment::Center),
    ]
    .spacing(6);

    if !g.secret.is_empty() {
        sec = sec.push(
            text(format!("访问密钥（8 秒后自动隐藏）：{}", g.secret))
                .size(body_px(10.5, u))
                .color(t.warn),
        );
    }
    if g.rotate_confirm {
        sec = sec.push(
            text("确认轮换后旧密钥立即失效，新密钥会自动复制到剪贴板，已接入的客户端需重新写入。")
                .size(body_px(10.5, u))
                .color(t.warn),
        );
    }
    col = col.push(card(t, sec));

    // 2. 接入地址（与已保存监听设置一致，不随端口草稿漂移）
    let defaults = tokenscope_core::gateway::Settings::default();
    let saved = g.status.as_ref().map(|s| &s.settings).unwrap_or(&defaults);
    let openai_url = format!("http://127.0.0.1:{}/v1", saved.port);
    let anthropic_url = format!("http://127.0.0.1:{}", saved.port);
    let mut conn = column![
        semibold("接入地址", body_px(12.5, u)).color(t.tx),
        row![
            text("OpenAI 兼容")
                .size(body_px(10.5, u))
                .color(t.tx3)
                .width(Length::Fixed(74.0)),
            text(openai_url.clone())
                .size(body_px(11.0, u))
                .color(t.tx2)
                .width(Length::Fill),
            button(text("复制地址").size(body_px(10.0, u)))
                .on_press(Msg::CopyText(openai_url))
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([2, 7]),
        ]
        .spacing(5)
        .align_y(Alignment::Center),
        row![
            text("Anthropic")
                .size(body_px(10.5, u))
                .color(t.tx3)
                .width(Length::Fixed(74.0)),
            text(anthropic_url.clone())
                .size(body_px(11.0, u))
                .color(t.tx2)
                .width(Length::Fill),
            button(text("复制地址").size(body_px(10.0, u)))
                .on_press(Msg::CopyText(anthropic_url))
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([2, 7]),
        ]
        .spacing(5)
        .align_y(Alignment::Center),
    ]
    .spacing(5);

    if saved.lan {
        if lan_ips.is_empty() {
            conn = conn.push(
                text("未检测到私有局域网 IPv4")
                    .size(body_px(10.5, u))
                    .color(t.warn),
            );
        } else {
            let active_ip = if lan_ips.iter().any(|ip| ip == &g.selected_lan_ip) {
                g.selected_lan_ip.as_str()
            } else {
                lan_ips[0].as_str()
            };
            for chunk in lan_ips.chunks(3) {
                let mut ip_row = row![text("局域网网卡").size(body_px(10.0, u)).color(t.tx3)]
                    .spacing(4)
                    .align_y(Alignment::Center);
                for ip in chunk {
                    ip_row = ip_row.push(chip_owned(
                        t,
                        u,
                        ip.clone(),
                        ip == active_ip,
                        Msg::GatewaySelectLanIp(ip.clone()),
                    ));
                }
                conn = conn.push(ip_row);
            }
            let lan_url = format!("http://{active_ip}:{}/v1", saved.port);
            conn = conn.push(
                row![
                    text("局域网")
                        .size(body_px(10.5, u))
                        .color(t.tx3)
                        .width(Length::Fixed(74.0)),
                    text(lan_url.clone())
                        .size(body_px(11.0, u))
                        .color(t.ok)
                        .width(Length::Fill),
                    button(text("复制地址").size(body_px(10.0, u)))
                        .on_press(Msg::CopyText(lan_url))
                        .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                        .padding([2, 7]),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            );
        }
    }
    col = col.push(card(t, conn));
    col.into()
}
