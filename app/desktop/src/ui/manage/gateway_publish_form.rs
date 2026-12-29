//! 网关上架与编辑表单：密钥箱选择置顶、基础配置直观展开、低频协议项折叠收起、防连点。

use iced::widget::{button, column, container, row, text_input, Space};
use iced::{Alignment, Border, Element, Length};
use tokenscope_core::gateway_proto::sources::{OPENAI_PRESETS, VERTEX_LOCATION_PRESETS};
use tokenscope_core::store::VaultItem;

use crate::gateway_state::{GatewayField, GatewayState};
use crate::handlers::gateway_helpers::form_allowed_models;
use crate::theme::{self, body_px, semibold, text_btn, txt as text, Tokens};
use crate::ui::manage::ManageUiMsg;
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
    ]
    .spacing(6);

    // 1. 密钥箱选择器置顶（选中自动带入端点与别名；展示前 6 条，输入筛选避免拉长页面）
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
                "关联密钥（已启用免上游密钥）"
            } else {
                "1. 选择密钥箱条目（自动带入端点与别名）"
            })
            .size(body_px(10.5, u))
            .color(t.tx3),
        ]
        .spacing(4);
        if !g.no_key {
            if vault_items.len() > 6 || !g.vault_search.is_empty() {
                picks = picks.push(
                    text_input("筛选密钥（平台 / 名称 / 端点 / 尾号）…", &g.vault_search)
                        .on_input(|v| Msg::GatewayField(GatewayField::VaultSearch, v))
                        .width(Length::Fill)
                        .style(theme::input_style(t)),
                );
            }
            for item in filtered.iter().take(6) {
                let ep = item.api_endpoint.trim();
                let desc = if ep.is_empty() {
                    format!("{} · {} ({})", item.platform, item.label, item.hint)
                } else {
                    format!("{} · {} — {}", item.platform, item.label, ep)
                };
                picks = picks.push(chip_owned(
                    t,
                    u,
                    desc,
                    g.vault_id == item.id,
                    Msg::GatewayField(GatewayField::Vault, item.id.clone()),
                ));
            }
            if filtered.len() > 6 {
                picks = picks.push(
                    text(format!("另有 {} 把密钥，输入关键词筛选", filtered.len() - 6))
                        .size(body_px(9.5, u))
                        .color(t.tx4),
                );
            }
        }
        form = form.push(picks);
    }

    // 2. 接入类型与快捷模板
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
    form = form.push(source_row);

    if g.source == "openai_compat" && g.editing.is_none() {
        form = form.push(
            column![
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
            .width(Length::Fill),
        );
    }

    // 3. 核心必填字段：别名 / Base URL / 协议 / Vertex 区域
    form = form
        .push(
            row![
                text("别名 *").size(body_px(10.5, u)).color(t.tx3),
                text_input("例如 main / agent", &g.alias)
                    .on_input(|v| Msg::GatewayField(GatewayField::Alias, v))
                    .on_submit(Msg::GatewayPublish)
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
                    .on_submit(Msg::GatewayPublish)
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
        );

    if g.source == "agent_platform" || g.wire == "vertex_native" {
        let cur_loc = g.vertex_location.trim();
        form = form
            .push(
                column![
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
                .width(Length::Fill),
            )
            .push(
                row![
                    text("自定义区域").size(body_px(10.0, u)).color(t.tx3),
                    text_input("留空用 global，或填如 us-west1", &g.vertex_location)
                        .on_input(|v| Msg::GatewayField(GatewayField::VertexLocation, v))
                        .on_submit(Msg::GatewayPublish)
                        .width(Length::Fill)
                        .style(theme::input_style(t)),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
    }

    // 4. 高级选项折叠区（思考/安全/代理/免密钥/手动模型/自定义头）
    form = form.push(
        button(
            row![
                text(if g.publish_adv_open { "▾" } else { "▸" })
                    .size(body_px(10.0, u))
                    .color(t.tx3),
                text("高级选项（思考 / 代理 / 免密钥 / 手动模型 / 自定义头）")
                    .size(body_px(10.5, u))
                    .color(t.tx3),
            ]
            .spacing(5)
            .align_y(Alignment::Center),
        )
        .on_press(Msg::Manage(ManageUiMsg::GatewayTogglePublishAdv))
        .style(text_btn(t))
        .padding([2, 0]),
    );

    if g.publish_adv_open {
        let allowed_models = form_allowed_models(g);
        form = form
            .push(
                row![
                    text("手动模型").size(body_px(10.5, u)).color(t.tx3),
                    text_input("逗号分隔，可选", &g.manual_models)
                        .on_input(|v| Msg::GatewayField(GatewayField::ManualModels, v))
                        .on_submit(Msg::GatewayPublish)
                        .width(Length::Fill)
                        .style(theme::input_style(t)),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            )
            .push(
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
                    .on_submit(Msg::GatewayPublish)
                    .width(Length::Fill)
                    .style(theme::input_style(t)),
            );
        }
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
            form = form.push(
                row![
                    text("安全过滤").size(body_px(10.5, u)).color(t.tx3),
                    chip(t, u, "上游默认", g.safety != "off", Msg::GatewayField(GatewayField::Safety, "default".into())),
                    chip(t, u, "关闭 (OFF)", g.safety == "off", Msg::GatewayField(GatewayField::Safety, "off".into())),
                ]
                .spacing(4)
                .align_y(Alignment::Center),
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
            flag_row = flag_row.push(
                button(
                    text(if g.save_endpoint && !g.no_key {
                        "回写端点:开"
                    } else {
                        "回写端点:关"
                    })
                    .size(body_px(10.5, u)),
                )
                .on_press_maybe(
                    (!g.no_key).then(|| {
                        Msg::GatewayField(
                            GatewayField::SaveEndpoint,
                            (!g.save_endpoint).to_string(),
                        )
                    }),
                )
                .style(theme::btn_tone(
                    t,
                    if g.save_endpoint && !g.no_key {
                        theme::BtnTone::Chip(true)
                    } else {
                        theme::BtnTone::Quiet
                    },
                ))
                .padding([3, 8]),
            );
        }
        form = form.push(flag_row).push(
            row![
                text("自定义头").size(body_px(10.5, u)).color(t.tx3),
                text_input("Name: Value（换行或分号分隔）", &g.headers)
                    .on_input(|v| Msg::GatewayField(GatewayField::Headers, v))
                    .on_submit(Msg::GatewayPublish)
                    .width(Length::Fill)
                    .style(theme::input_style(t)),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        );
    }

    let can_submit = g.busy.is_empty();
    form = form.push(
        row![
            button(
                text(if !g.busy.is_empty() {
                    g.busy.as_str()
                } else if g.editing.is_some() {
                    "保存修改"
                } else {
                    "上架并探测模型"
                })
                .size(body_px(11.0, u)),
            )
            .on_press_maybe(can_submit.then_some(Msg::GatewayPublish))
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
