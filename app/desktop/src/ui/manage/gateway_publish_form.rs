//! 网关上架与编辑表单：快捷模板、密钥搜索、免密钥禁用态与可勾选白名单芯片。

use iced::widget::{button, column, container, row, text_input, Space};
use iced::{Alignment, Border, Element, Length};
use tokenscope_core::gateway::all_channel_models;
use tokenscope_core::gateway_proto::sources::{OPENAI_PRESETS, VERTEX_LOCATION_PRESETS};
use tokenscope_core::store::VaultItem;

use crate::gateway_state::{GatewayField, GatewayState};
use crate::handlers::gateway_helpers::form_allowed_models;
use crate::theme::{self, body_px, semibold, txt as text, Tokens};
use crate::Msg;

use super::gateway::{card, chip, chip_owned};
use super::gateway_channels::source_label;
use super::helpers::pick_grid_2;

pub(super) fn publish_form<'a>(
    t: Tokens,
    u: f32,
    g: &'a GatewayState,
    vault_items: &'a [VaultItem],
) -> Element<'a, Msg> {
    let mut source_row = row![text("接入类型").size(body_px(10.5, u)).color(t.tx3)].spacing(4);
    if g.editing.is_some() {
        source_row =
            source_row.push(text(source_label(&g.source)).size(body_px(11.0, u)).color(t.tx2));
    } else {
        for (id, label) in [
            ("openai_compat", "OpenAI 兼容"),
            ("agent_platform", "Agent Platform"),
            ("gemini_aistudio", "Gemini AI Studio"),
        ] {
            source_row = source_row.push(chip(
                t,
                u,
                label,
                g.source == id,
                Msg::GatewayField(GatewayField::Source, id.into()),
            ));
        }
    }

    let mut form = column![
        row![
            semibold(
                if g.editing.is_some() {
                    "编辑已上架渠道"
                } else {
                    "上架新渠道"
                },
                body_px(12.5, u),
            )
            .color(t.tx),
            Space::with_width(Length::Fill),
            button(text("取消").size(body_px(10.5, u)))
                .on_press(Msg::GatewayCancelEdit)
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([2, 8]),
        ]
        .align_y(Alignment::Center),
        source_row,
    ]
    .spacing(5);

    // OpenAI 兼容快捷模板
    if g.source == "openai_compat" {
        let tpl_col = column![
            text("快捷模板").size(body_px(10.0, u)).color(t.tx3),
            pick_grid_2(t, u, OPENAI_PRESETS, |p| {
                (
                    p.name.to_string(),
                    g.template == p.id,
                    Msg::GatewayField(GatewayField::Template, p.id.into()),
                    None,
                )
            }),
        ]
        .spacing(4)
        .width(Length::Fill);
        form = form.push(tpl_col);
    }

    form = form
        .push(
            row![
                text("别名").size(body_px(10.5, u)).color(t.tx3),
                text_input("例如 main / agent", &g.alias)
                    .on_input(|v| Msg::GatewayField(GatewayField::Alias, v))
                    .width(Length::Fill)
                    .style(theme::input_style(t)),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .push(
            row![
                text("Base URL").size(body_px(10.5, u)).color(t.tx3),
                text_input("https://api.example.com/v1", &g.base_url)
                    .on_input(|v| Msg::GatewayField(GatewayField::BaseUrl, v))
                    .width(Length::Fill)
                    .style(theme::input_style(t)),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .push(
            row![
                text("协议").size(body_px(10.5, u)).color(t.tx3),
                chip(t, u, "默认", g.wire.is_empty(), Msg::GatewayField(GatewayField::Wire, String::new())),
                chip(t, u, "Chat", g.wire == "chat_completions", Msg::GatewayField(GatewayField::Wire, "chat_completions".into())),
                chip(t, u, "Responses", g.wire == "responses", Msg::GatewayField(GatewayField::Wire, "responses".into())),
                chip(t, u, "Vertex", g.wire == "vertex_native", Msg::GatewayField(GatewayField::Wire, "vertex_native".into())),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        )
        .push(
            row![
                text("手动模型").size(body_px(10.5, u)).color(t.tx3),
                text_input("逗号分隔，可选", &g.manual_models)
                    .on_input(|v| Msg::GatewayField(GatewayField::ManualModels, v))
                    .width(Length::Fill)
                    .style(theme::input_style(t)),
            ]
            .spacing(5)
            .align_y(Alignment::Center),
        );

    let allowed_models = form_allowed_models(g);
    form = form.push(
        row![
            text("模型白名单").size(body_px(10.5, u)).color(t.tx3),
            chip(t, u, "不限", allowed_models.is_none(), Msg::GatewaySetWhitelistLimited(false)),
            chip(t, u, "指定模型", allowed_models.is_some(), Msg::GatewaySetWhitelistLimited(true)),
        ]
        .spacing(4)
        .align_y(Alignment::Center),
    );
    if let Some(raw) = &g.model_whitelist {
        form = form.push(
            text_input("逗号分隔；留空停用全部模型", raw)
                .on_input(|v| Msg::GatewayField(GatewayField::ModelWhitelist, v))
                .width(Length::Fill)
                .style(theme::input_style(t)),
        );
        if allowed_models.as_ref().is_some_and(Vec::is_empty) {
            form = form.push(text("保存后不提供任何模型").size(body_px(10.0, u)).color(t.warn));
        }
    }

    // 编辑已有渠道时：为已探测模型提供可勾选白名单芯片 + 全选/全不选
    if let Some(eid) = &g.editing {
        let avail = g
            .status
            .as_ref()
            .and_then(|s| s.settings.channels.iter().find(|c| &c.channel_id == eid))
            .map(all_channel_models)
            .unwrap_or_default();
        if !avail.is_empty() {
            let wl = column![
                row![
                    text("快速勾选可见模型（与上方手输同步）")
                        .size(body_px(10.0, u))
                        .color(t.tx4)
                        .width(Length::Fill),
                    button(text("全选").size(body_px(10.0, u)))
                        .on_press(Msg::GatewayWhitelistAll(true))
                        .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                        .padding([2, 6]),
                    button(text("全不选").size(body_px(10.0, u)))
                        .on_press(Msg::GatewayWhitelistAll(false))
                        .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                        .padding([2, 6]),
                ]
                .spacing(4)
                .align_y(Alignment::Center),
                pick_grid_2(t, u, &avail, |m| {
                    let on = allowed_models.as_ref().is_none_or(|models| models.contains(m));
                    (
                        format!("{} {m}", if on { "✓" } else { "○" }),
                        on,
                        Msg::GatewayToggleWhitelistModel(m.clone()),
                        None,
                    )
                }),
            ]
            .spacing(4)
            .width(Length::Fill);
            form = form.push(wl);
        }
    }

    let save_ep_btn = button(
        text(if g.save_endpoint && !g.no_key {
            "回写端点:开"
        } else {
            "回写端点:关"
        })
        .size(body_px(10.5, u)),
    )
    .on_press_maybe(
        (!g.no_key).then(|| Msg::GatewayField(GatewayField::SaveEndpoint, (!g.save_endpoint).to_string())),
    )
    .style(theme::btn_tone(
        t,
        if g.save_endpoint && !g.no_key {
            theme::BtnTone::Chip(true)
        } else {
            theme::BtnTone::Quiet
        },
    ))
    .padding([3, 8]);

    form = form
        .push(
            row![
                text("思考模式").size(body_px(10.5, u)).color(t.tx3),
                chip(t, u, "自动", g.thinking == "auto" || g.thinking.is_empty(), Msg::GatewayField(GatewayField::Thinking, "auto".into())),
                chip(t, u, "仅字段", g.thinking == "fields_only", Msg::GatewayField(GatewayField::Thinking, "fields_only".into())),
                chip(t, u, "透传", g.thinking == "passthrough", Msg::GatewayField(GatewayField::Thinking, "passthrough".into())),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        )
        .push(
            row![
                text("思考请求").size(body_px(10.5, u)).color(t.tx3),
                chip(t, u, "跟随客户端", g.thought == "follow_client" || g.thought.is_empty(), Msg::GatewayField(GatewayField::Thought, "follow_client".into())),
                chip(t, u, "强制开启", g.thought == "force_include", Msg::GatewayField(GatewayField::Thought, "force_include".into())),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        );

    if g.source == "agent_platform" || g.wire == "vertex_native" {
        let cur_loc = g.vertex_location.trim();
        let loc_col = column![
            text("优先区域").size(body_px(10.5, u)).color(t.tx3),
            pick_grid_2(t, u, VERTEX_LOCATION_PRESETS, |(loc_id, label)| {
                let active = if loc_id.is_empty() {
                    cur_loc.is_empty() || cur_loc.eq_ignore_ascii_case("global")
                } else {
                    cur_loc.eq_ignore_ascii_case(loc_id)
                };
                (
                    (*label).to_string(),
                    active,
                    Msg::GatewayField(GatewayField::VertexLocation, (*loc_id).into()),
                    None,
                )
            }),
        ]
        .spacing(4)
        .width(Length::Fill);
        form = form
            .push(loc_col)
            .push(
                row![
                    text("自定义区域").size(body_px(10.0, u)).color(t.tx3),
                    text_input("留空用 global，或填如 us-west1", &g.vertex_location)
                        .on_input(|v| Msg::GatewayField(GatewayField::VertexLocation, v))
                        .width(Length::Fill)
                        .style(theme::input_style(t)),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .push(
                text("区域端点可提升隐式缓存副本局部性；仅在 global 开放的模型遇 404 会自动回落 global。")
                    .size(body_px(9.5, u))
                    .color(t.tx4),
            )
            .push(
                row![
                    text("安全过滤").size(body_px(10.5, u)).color(t.tx3),
                    chip(
                        t,
                        u,
                        "上游默认",
                        g.safety != "off",
                        Msg::GatewayField(GatewayField::Safety, "default".into()),
                    ),
                    chip(
                        t,
                        u,
                        "关闭 (OFF)",
                        g.safety == "off",
                        Msg::GatewayField(GatewayField::Safety, "off".into()),
                    ),
                ]
                .spacing(4)
                .align_y(Alignment::Center),
            )
            .push(
                text("仅对 5 类可配置安全类别生效，不覆盖客户端显式传入；PROHIBITED_CONTENT 仍由上游决定。Vertex 原生渠道下若频繁触发 SAFETY 拦截，秒拒不会写热缓存并导致整段对话缓存断链；长剧情/创作对话可按需设为 OFF。")
                    .size(body_px(9.5, u))
                    .color(if g.safety != "off" { t.warn } else { t.tx4 }),
            );
    }

    let mut flag_row = row![
        chip(
            t,
            u,
            if g.system_proxy { "系统代理:开" } else { "系统代理:关" },
            g.system_proxy,
            Msg::GatewayField(GatewayField::SystemProxy, (!g.system_proxy).to_string()),
        ),
        chip(
            t,
            u,
            if g.no_key { "免上游密钥:开" } else { "免上游密钥:关" },
            g.no_key,
            Msg::GatewayField(GatewayField::NoKey, (!g.no_key).to_string()),
        ),
    ]
    .spacing(4)
    .align_y(Alignment::Center);
    if g.editing.is_none() {
        flag_row = flag_row.push(save_ep_btn);
    }

    form = form
        .push(flag_row)
        .push(
            row![
                text("自定义头").size(body_px(10.5, u)).color(t.tx3),
                text_input("Name: Value（换行或分号分隔）", &g.headers)
                    .on_input(|v| Msg::GatewayField(GatewayField::Headers, v))
                    .width(Length::Fill)
                    .style(theme::input_style(t)),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        );

    // 密钥箱选择器（支持搜索过滤、展示 platform/hint/api_endpoint；免密钥时禁用）
    if !vault_items.is_empty() {
        let q = g.vault_search.trim().to_lowercase();
        let filtered: Vec<&VaultItem> = vault_items
            .iter()
            .filter(|v| {
                q.is_empty()
                    || v.platform.to_lowercase().contains(&q)
                    || v.label.to_lowercase().contains(&q)
                    || v.api_endpoint.to_lowercase().contains(&q)
                    || v.hint.to_lowercase().contains(&q)
            })
            .collect();
        let mut picks = column![
            text(if g.no_key {
                "关联密钥箱条目（已勾选免上游密钥，已禁用）"
            } else {
                "关联密钥箱条目（选中可自动带入端点与别名）："
            })
            .size(body_px(10.0, u))
            .color(t.tx4),
        ]
        .spacing(4);
        if !g.no_key {
            picks = picks.push(
                text_input("筛选密钥（平台 / 名称 / 端点 / 尾号）…", &g.vault_search)
                    .on_input(|v| Msg::GatewayField(GatewayField::VaultSearch, v))
                    .width(Length::Fill)
                    .style(theme::input_style(t)),
            );
            for item in filtered {
                let mut desc = format!("{} · {} ({})", item.platform, item.label, item.hint);
                if !item.api_endpoint.trim().is_empty() {
                    desc.push_str(&format!(" — {}", item.api_endpoint.trim()));
                }
                picks = picks.push(chip_owned(
                    t,
                    u,
                    desc,
                    g.vault_id == item.id,
                    Msg::GatewayField(GatewayField::Vault, item.id.clone()),
                ));
            }
        }
        form = form.push(picks);
    }

    form = form.push(
        row![
            button(
                text(if g.editing.is_some() {
                    "保存修改并探测"
                } else {
                    "上架并探测模型"
                })
                .size(body_px(11.0, u)),
            )
            .on_press(Msg::GatewayPublish)
            .style(theme::btn_tone(t, theme::BtnTone::Accent))
            .padding([5, 11]),
            Space::with_width(Length::Fill),
            text(if g.alias.trim().is_empty() {
                "别名必填"
            } else {
                ""
            })
            .size(body_px(10.0, u))
            .color(t.tx4),
        ]
        .align_y(Alignment::Center),
    );
    if g.editing.is_some() {
        container(form)
            .width(Length::Fill)
            .padding(10)
            .style(move |_| container::Style {
                background: Some(t.bg.into()),
                border: Border { color: t.line, width: 1.0, radius: 8.0.into() },
                ..Default::default()
            })
            .into()
    } else {
        card(t, form)
    }
}
