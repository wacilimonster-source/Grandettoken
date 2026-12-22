//! 网关「渠道」页签（卡片内就地编辑、独立测连通、模型芯片左键白名单/右键测连通与复制 ID）。

use iced::widget::{button, column, container, row, Space};
use iced::{Alignment, Border, Element, Length};
use tokenscope_core::gateway::{all_channel_models, Published};
use tokenscope_core::gateway_proto::OpenAiWire;
use tokenscope_core::store::VaultItem;

use crate::gateway_state::GatewayState;
use crate::theme::{self, body_px, semibold, text_btn, txt as text, Tokens};
use crate::Msg;

use super::gateway::card;
use super::gateway_publish_form::publish_form;
use super::helpers::pick_grid_2;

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
        .map(|s| s.settings.channels.clone())
        .unwrap_or_default();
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

    if let Some(uid) = &g.unpublish_confirm {
        let alias = channels
            .iter()
            .find(|c| &c.channel_id == uid)
            .map(|c| c.alias.as_str())
            .unwrap_or(uid.as_str());
        col = col.push(
            container(
                row![
                    text(format!("确认下架「{alias}」？下架后该渠道模型不再通过网关暴露。"))
                        .size(body_px(11.0, u))
                        .color(t.bad)
                        .width(Length::Fill),
                    button(text("确认下架").size(body_px(10.5, u)))
                        .on_press(Msg::GatewayUnpublish(uid.clone()))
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
            .padding([7, 10])
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(t.bad_bg.into()),
                border: Border {
                    color: t.bad,
                    width: 1.0,
                    radius: 8.0.into(),
                },
                ..Default::default()
            }),
        );
    }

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

    for ch in &channels {
        let vault_item = vault_items.iter().find(|v| v.id == ch.vault_id);
        let title = vault_item
            .map(|v| v.label.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| ch.alias.clone());
        let platform = vault_item.map(|v| v.platform.as_str()).unwrap_or("");
        let all_models = all_channel_models(ch);
        let active_models: Vec<&String> = match &ch.allowed_models {
            Some(allow) => all_models.iter().filter(|m| allow.contains(m)).collect(),
            None => all_models.iter().collect(),
        };
        let stale = is_channel_stale(ch, vault_items);
        let is_err = ch.last_status == "error";
        let drawer_open = g.open_channels.contains(&ch.channel_id);
        let editing_here = g.editing.as_deref() == Some(ch.channel_id.as_str());

        let (status_text, status_color) = if stale {
            ("待同步".to_string(), t.warn)
        } else if is_err {
            (format!("异常 ({})", active_models.len()), t.bad)
        } else {
            (
                format!("{} 个模型", active_models.len()),
                if active_models.is_empty() { t.tx4 } else { t.ok },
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
        head = head.push(text(status_text).size(body_px(11.0, u)).color(status_color));

        let mut meta = format!("别名 {} · {}", ch.alias, host_of(&ch.base_url));
        if ch.source == "agent_platform" && !ch.vertex_location.trim().is_empty() {
            meta.push_str(&format!(" · 优先区域 {}", ch.vertex_location.trim()));
        }
        if ch.no_upstream_key {
            meta.push_str(" · 免上游密钥");
        } else if !platform.is_empty() {
            meta.push_str(&format!(" · {platform}"));
        }

        let ops = row![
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
            .padding([3, 8]),
            button(text(if editing_here { "收起编辑" } else { "编辑" }).size(body_px(10.5, u)))
                .on_press(Msg::GatewayEdit(ch.channel_id.clone()))
                .style(if editing_here {
                    theme::btn_tone(t, theme::BtnTone::Accent)
                } else {
                    theme::btn_tone(t, theme::BtnTone::Quiet)
                })
                .padding([3, 8]),
            button(text("测连通").size(body_px(10.5, u)))
                .on_press(Msg::GatewayProbeChannel(ch.channel_id.clone()))
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([3, 8]),
            button(text("刷新模型").size(body_px(10.5, u)))
                .on_press(Msg::GatewayRefresh(ch.channel_id.clone()))
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([3, 8]),
            button(text("下架").size(body_px(10.5, u)))
                .on_press(Msg::GatewayAskUnpublish(ch.channel_id.clone()))
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([3, 8]),
        ]
        .spacing(5)
        .align_y(Alignment::Center);

        let mut cbody = column![
            head,
            text(meta).size(body_px(11.0, u)).color(t.tx3),
            ops,
        ]
        .spacing(6);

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

        // 折叠「模型列表 (X/Y 可调用)」抽屉（左键切换白名单 · 右键模型测连通或复制 ID）
        cbody = cbody.push(
            button(
                row![
                    text(if drawer_open { "▾" } else { "▸" })
                        .size(body_px(10.5, u))
                        .color(t.tx3),
                    text(format!(
                        "模型列表（{}/{} 可调用）",
                        active_models.len(),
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
            let mut drawer = column![
                row![
                    text("左键切换白名单 · 右键模型可测连通或复制 ID")
                        .size(body_px(10.0, u))
                        .color(t.tx4)
                        .width(Length::Fill),
                    button(text("全选").size(body_px(10.0, u)))
                        .on_press(Msg::GatewayChannelWhitelistAll(ch.channel_id.clone(), true))
                        .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                        .padding([2, 7]),
                    button(text("全不选").size(body_px(10.0, u)))
                        .on_press(Msg::GatewayChannelWhitelistAll(ch.channel_id.clone(), false))
                        .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                        .padding([2, 7]),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            ]
            .spacing(5);

            if let Some((_, selected_model)) = g
                .model_menu
                .as_ref()
                .filter(|(cid, _)| cid == &ch.channel_id)
            {
                let full_id = format!("{}/{selected_model}", ch.alias);
                drawer = drawer.push(
                    container(
                        row![
                            text(selected_model.as_str())
                                .size(body_px(10.5, u))
                                .color(t.tx)
                                .width(Length::Fill),
                            button(text("测连通").size(body_px(10.0, u)))
                                .on_press(Msg::GatewayProbeModel(
                                    ch.channel_id.clone(),
                                    selected_model.clone(),
                                ))
                                .style(theme::btn_tone(t, theme::BtnTone::Accent))
                                .padding([2, 8]),
                            button(text("复制 ID").size(body_px(10.0, u)))
                                .on_press(Msg::CopyText(full_id))
                                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                                .padding([2, 7]),
                            button(text("×").size(body_px(10.5, u)))
                                .on_press(Msg::GatewayModelMenu(None))
                                .style(text_btn(t))
                                .padding([1, 5]),
                        ]
                        .spacing(5)
                        .align_y(Alignment::Center),
                    )
                    .padding([5, 8])
                    .width(Length::Fill)
                    .style(move |_| container::Style {
                        background: Some(t.bg3.into()),
                        border: Border {
                            color: t.ac,
                            width: 1.0,
                            radius: 7.0.into(),
                        },
                        ..Default::default()
                    }),
                );
            }

            if all_models.is_empty() {
                drawer = drawer.push(
                    text("暂无可用模型，点「刷新模型」探测或点「编辑」填写手动模型")
                        .size(body_px(10.5, u))
                        .color(t.tx4),
                );
            } else {
                drawer = drawer.push(pick_grid_2(t, u, &all_models, |m| {
                    let enabled = ch
                        .allowed_models
                        .as_ref()
                        .is_none_or(|allow| allow.iter().any(|a| a == m));
                    (
                        format!("{} {m}", if enabled { "✓" } else { "○" }),
                        enabled,
                        Msg::GatewayChannelWhitelistToggle(ch.channel_id.clone(), m.clone()),
                        Some(Msg::GatewayModelMenu(Some((ch.channel_id.clone(), m.clone())))),
                    )
                }));
            }
            cbody = cbody.push(drawer);
        }

        col = col.push(card(t, cbody));
    }

    col.into()
}
