//! 网关「渠道」页签（卡片内就地编辑、内联下架确认、独立测连通与直显控件模型抽屉）。

use iced::widget::{button, column, container, row, Space};
use iced::{Alignment, Border, Element, Length};
use tokenscope_core::gateway::{all_channel_models, Published};
use tokenscope_core::gateway_proto::OpenAiWire;
use tokenscope_core::store::VaultItem;

use crate::gateway_state::GatewayState;
use crate::theme::{self, body_px, semibold, text_btn, txt as text, Tokens};
use crate::Msg;

use super::gateway::card;
use super::gateway_model_drawer;
use super::gateway_publish_form::publish_form;

pub(super) fn source_label(src: &str) -> &'static str {
    match src {
        "agent_platform" => "Agent Platform",
        "gemini_aistudio" => "Gemini AI Studio",
        _ => "OpenAI 兼容",
    }
}

fn wire_label(wire: OpenAiWire) -> &'static str {
    match wire {
        OpenAiWire::ChatCompletions => "Chat",
        OpenAiWire::Responses => "Responses",
        OpenAiWire::VertexNative => "Vertex 原生",
    }
}

fn pill_badge<'a>(t: Tokens, u: f32, label: &'a str, accent: bool) -> Element<'a, Msg> {
    container(
        text(label)
            .size(body_px(10.0, u))
            .color(if accent { t.ac } else { t.tx2 }),
    )
    .padding([1, 7])
    .style(move |_| container::Style {
        background: Some(t.bg3.into()),
        border: Border {
            color: if accent { t.ac } else { t.line },
            width: 1.0,
            radius: 999.0.into(),
        },
        ..Default::default()
    })
    .into()
}

fn host_of(url: &str) -> String {
    url.trim_start_matches("https://")
        .trim_start_matches("http://")
        .split('/')
        .next()
        .unwrap_or(url)
        .to_string()
}

pub(crate) fn is_channel_stale(ch: &Published, vault_items: &[VaultItem]) -> bool {
    if ch.no_upstream_key {
        return false;
    }
    match vault_items.iter().find(|v| v.id == ch.vault_id) {
        Some(v) => v.updated_at != ch.updated_at,
        None => !vault_items.is_empty() && !ch.vault_id.is_empty(),
    }
}

pub(super) fn channels_tab<'a>(
    t: Tokens,
    u: f32,
    g: &'a GatewayState,
    vault_items: &'a [VaultItem],
) -> Element<'a, Msg> {
    let channels = g
        .status
        .as_ref()
        .map(|s| s.settings.channels.as_slice())
        .unwrap_or(&[]);
    let total_models: usize = g.unified_models().len();

    let mut col = column![
        row![
            semibold("已上架渠道", body_px(12.5, u)).color(t.tx),
            Space::with_width(Length::Fill),
            text(format!("{} 个渠道 · {} 个模型", channels.len(), total_models))
                .size(body_px(11.0, u))
                .color(t.tx3),
            button(
                text(if g.publish_form_open && g.editing.is_none() {
                    "收起表单"
                } else {
                    "+ 上架渠道"
                })
                .size(body_px(10.5, u)),
            )
            .on_press(Msg::GatewayTogglePublishForm)
            .style(theme::btn_tone(t, theme::BtnTone::Quiet))
            .padding([3, 8]),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    ]
    .spacing(8);

    if g.publish_form_open && g.editing.is_none() {
        col = col.push(publish_form(t, u, g, vault_items));
    }

    if channels.is_empty() {
        col = col.push(card(
            t,
            text("还没有上架渠道 · 点右上角「+ 上架渠道」添加。")
                .size(body_px(11.5, u))
                .color(t.tx3),
        ));
    }

    for ch in channels {
        let vault_item = vault_items.iter().find(|v| v.id == ch.vault_id);
        let title = vault_item
            .map(|v| v.label.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| ch.alias.clone());
        let platform = vault_item.map(|v| v.platform.as_str()).unwrap_or("");
        let all_models = all_channel_models(ch);
        let eff_allow = g.effective_allowed(ch);
        let active_count = match eff_allow {
            Some(allow) => all_models.iter().filter(|m| allow.contains(m)).count(),
            None => all_models.len(),
        };
        let stale = is_channel_stale(ch, vault_items);
        let is_err = ch.last_status == "error";
        let drawer_open = g.open_channels.contains(&ch.channel_id);
        let editing_here = g.editing.as_deref() == Some(ch.channel_id.as_str());
        let confirming_here = g.unpublish_confirm.as_deref() == Some(ch.channel_id.as_str());

        let (status_text, status_color) = if stale {
            ("待同步".to_string(), t.warn)
        } else if is_err {
            (format!("异常 ({active_count})"), t.bad)
        } else {
            (
                format!("{active_count} 个模型"),
                if active_count == 0 { t.tx4 } else { t.ok },
            )
        };

        let mut head = row![
            semibold(title, body_px(13.0, u)).color(t.tx),
            pill_badge(t, u, source_label(&ch.source), ch.source == "agent_platform"),
        ]
        .spacing(6)
        .align_y(Alignment::Center);
        if ch.wire != OpenAiWire::ChatCompletions {
            head = head.push(pill_badge(t, u, wire_label(ch.wire), false));
        }
        head = head
            .push(Space::with_width(Length::Fill))
            .push(text(status_text).size(body_px(11.0, u)).color(status_color));

        let mut meta = format!("别名 {} · {}", ch.alias, host_of(&ch.base_url));
        if ch.source == "agent_platform" && !ch.vertex_location.trim().is_empty() {
            meta.push_str(&format!(" · 优先区域 {}", ch.vertex_location.trim()));
        }
        if ch.no_upstream_key {
            meta.push_str(" · 免上游密钥");
        } else if !platform.is_empty() {
            meta.push_str(&format!(" · {platform}"));
        }

        // 操作栏拆分为左右紧凑组，确保 xl 字号 480px 宽度不挤出。
        let ops = row![
            button(text(if editing_here { "收起" } else { "编辑" }).size(body_px(10.5, u)))
                .on_press(Msg::GatewayEdit(ch.channel_id.clone()))
                .style(if editing_here {
                    theme::btn_tone(t, theme::BtnTone::Accent)
                } else {
                    theme::btn_tone(t, theme::BtnTone::Quiet)
                })
                .padding([3, 7]),
            button(text("测连通").size(body_px(10.5, u)))
                .on_press(Msg::GatewayProbeChannel(ch.channel_id.clone()))
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([3, 7]),
            button(text("刷新").size(body_px(10.5, u)))
                .on_press(Msg::GatewayRefresh(ch.channel_id.clone()))
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([3, 7]),
            button(
                text(if ch.system_proxy { "✓ 代理" } else { "○ 代理" })
                    .size(body_px(10.5, u)),
            )
            .on_press(Msg::GatewayToggleChannelProxy(
                ch.channel_id.clone(),
                !ch.system_proxy,
            ))
            .style(theme::btn_tone(
                t,
                if ch.system_proxy {
                    theme::BtnTone::Chip(true)
                } else {
                    theme::BtnTone::Quiet
                },
            ))
            .padding([3, 7]),
            Space::with_width(Length::Fill),
            button(text("下架").size(body_px(10.5, u)))
                .on_press(Msg::GatewayAskUnpublish(ch.channel_id.clone()))
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([3, 7]),
        ]
        .spacing(4)
        .align_y(Alignment::Center);

        let mut cbody = column![
            head,
            text(meta).size(body_px(11.0, u)).color(t.tx3),
            ops,
        ]
        .spacing(6);

        if confirming_here {
            cbody = cbody.push(
                container(
                    row![
                        text(format!("确认下架「{}」？下架后模型不再通过网关暴露。", ch.alias))
                            .size(body_px(10.5, u))
                            .color(t.bad)
                            .width(Length::Fill),
                        button(text("确认下架").size(body_px(10.5, u)))
                            .on_press(Msg::GatewayUnpublish(ch.channel_id.clone()))
                            .style(theme::btn_tone(t, theme::BtnTone::Danger))
                            .padding([3, 8]),
                        button(text("取消").size(body_px(10.5, u)))
                            .on_press(Msg::GatewayCancelUnpublish)
                            .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                            .padding([3, 6]),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .padding([6, 9])
                .width(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(t.bad_bg.into()),
                    border: Border {
                        color: t.bad,
                        width: 1.0,
                        radius: 7.0.into(),
                    },
                    ..Default::default()
                }),
            );
        }

        if let Some((ok, probe_msg)) = g.probe_results.get(&ch.channel_id) {
            cbody = cbody.push(
                text(probe_msg.as_str())
                    .size(body_px(10.5, u))
                    .color(if *ok { t.ok } else { t.bad }),
            );
        }
        if let Some(err) = ch.last_error.as_deref().filter(|s| !s.is_empty()) {
            cbody = cbody.push(
                text(err.to_string())
                    .size(body_px(10.5, u))
                    .color(if is_err { t.bad } else { t.warn }),
            );
        }
        if editing_here {
            cbody = cbody.push(publish_form(t, u, g, vault_items));
        }

        cbody = cbody.push(
            button(
                row![
                    text(if drawer_open { "▾" } else { "▸" })
                        .size(body_px(10.5, u))
                        .color(t.tx3),
                    text(format!(
                        "模型列表（{active_count}/{} 可调用）",
                        all_models.len()
                    ))
                    .size(body_px(11.0, u))
                    .color(t.tx2),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .on_press(Msg::GatewayToggleChannelDrawer(ch.channel_id.clone()))
            .style(text_btn(t))
            .padding([3, 2])
            .width(Length::Fill),
        );

        if drawer_open {
            cbody = cbody.push(gateway_model_drawer::drawer(t, u, g, ch, &all_models));
        }

        col = col.push(card(t, cbody));
    }

    col.into()
}
