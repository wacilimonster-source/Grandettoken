//! 密钥箱（融合方案 B：搜索含跨卡模型名、实时渠道余量、网关上架感知、卡片内嵌当前密钥可用模型与一键复制）。

use std::collections::{HashMap, HashSet};

use iced::widget::{button, column, container, row, text_input, Space};
use iced::{Alignment, Border, Element, Length};
use tokenscope_core::fetch::ChannelView;
use tokenscope_core::store::VaultItem;
use tokenscope_core::vault_models::effective_base_url;
use tokenscope_runtime::gateway_svc::GatewayStatus;

use crate::theme::{self, body_px, card_style, px, semibold, text_btn, txt as text, Tokens};
use crate::ui::manage::helpers::fmt_datetime;
use crate::ui::manage::vault_form::{
    channel_display_name, delete_confirm_bar, editor_form, linked_channel_badge, meta_text,
    sort_items,
};
use crate::ui::manage::vault_models_ui::models_section;
use crate::ui::manage::ManageTab;
use crate::vault_models_state::VaultModelsState;
use crate::Msg;

#[derive(Debug, Clone, Default)]
pub struct VaultFormState {
    pub form_open: bool,
    pub more_presets_open: bool,
    pub probe_open: bool,
    pub help_open: bool,
    pub editor_rev: u64,
    pub saving_rev: Option<u64>,
    pub open_ids: HashSet<String>,
    pub load_error: Option<String>,
    pub default_channels: HashMap<String, String>,
    pub unavailable_defaults: HashSet<String>,
    pub referrers: HashMap<String, Vec<String>>,
    pub gateway_refs: HashMap<String, Vec<String>>,
    pub editing: Option<String>,
    pub platform: String,
    pub label: String,
    pub note: String,
    pub api_endpoint: String,
    pub website: String,
    pub api_kind: String,
    pub manual_models: String,
    pub key: String,
}

pub struct VaultCtx<'a> {
    pub query: &'a str,
    pub sort: u8,
    pub items: &'a [VaultItem],
    pub channels: &'a [ChannelView],
    pub revealed: Option<&'a (String, String)>,
    pub form: &'a VaultFormState,
    pub delete_pending: Option<&'a (String, Vec<String>, Vec<String>)>,
    pub vault_models: &'a VaultModelsState,
    pub gateway: Option<&'a GatewayStatus>,
}

pub fn view<'a>(t: Tokens, u: f32, ctx: VaultCtx<'a>) -> Element<'a, Msg> {
    let f = ctx.form;
    let q = ctx.query.trim().to_lowercase();
    let filtered = sort_items(ctx.items, &q, ctx.sort, ctx.vault_models);
    let meta_label = meta_text(ctx.items, filtered.len(), ctx.query, f.load_error.is_some());

    let mut search_bar = row![
        text_input("搜索平台 / 分组 / 端点 / 已缓存模型名…", ctx.query)
            .on_input(Msg::VaultQuery)
            .width(Length::Fill)
            .style(theme::input_style(t)),
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    if !ctx.query.is_empty() {
        search_bar = search_bar.push(
            button(text("✕").size(body_px(11.0, u)))
                .on_press(Msg::VaultQuery(String::new()))
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([4, 7]),
        );
    }
    search_bar = search_bar.push(
        button(
            semibold(
                if f.form_open && f.editing.is_none() { "收起" } else { "+ 新增" },
                body_px(11.5, u),
            ),
        )
        .on_press(Msg::VaultToggleForm)
        .style(theme::btn_tone(t, theme::BtnTone::Accent))
        .padding([5, 11]),
    );

    let sort_btn = |label: &'static str, idx: u8| {
        button(text(label).size(body_px(10.5, u)))
            .on_press(Msg::VaultSort(idx))
            .style(theme::btn_tone(
                t,
                if ctx.sort == idx {
                    theme::BtnTone::Chip(true)
                } else {
                    theme::BtnTone::Quiet
                },
            ))
            .padding([2, 7])
    };
    let meta_bar = row![
        text(meta_label)
            .size(body_px(11.0, u))
            .color(if f.load_error.is_some() { t.bad } else { t.tx3 }),
        Space::with_width(Length::Fill),
        sort_btn("最近更新", 0),
        sort_btn("最近创建", 1),
        sort_btn("平台名称", 2),
        sort_btn("分组名称", 3),
        button(text("?").size(body_px(10.5, u)))
            .on_press(Msg::VaultToggleHelp)
            .style(theme::btn_tone(
                t,
                if f.help_open { theme::BtnTone::Chip(true) } else { theme::BtnTone::Quiet },
            ))
            .padding([2, 7]),
    ]
    .spacing(4)
    .align_y(Alignment::Center);

    let mut col = column![search_bar, meta_bar].spacing(8);

    if f.help_open {
        col = col.push(
            container(
                text("密文保存在 Windows 凭据管理器（当前 Windows 账户可解密），SQLite 只存平台/分组/尾号索引；展开卡片可查看当前密钥可用模型并一键复制模型名、端点与三件套。")
                    .size(body_px(10.5, u))
                    .color(t.tx3),
            )
            .padding([7, 10])
            .width(Length::Fill)
            .style(move |_| card_style(t)),
        );
    }

    if let Some(err) = &f.load_error {
        col = col.push(
            container(
                row![
                    text(format!("读取密钥箱失败：{err}"))
                        .size(body_px(11.0, u))
                        .color(t.bad)
                        .width(Length::Fill),
                    button(text("重试").size(body_px(10.5, u)))
                        .on_press(Msg::LoadVault)
                        .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                        .padding([2, 8]),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding([7, 10])
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(t.bad_bg.into()),
                border: Border { color: t.bad, width: 1.0, radius: 8.0.into() },
                ..Default::default()
            }),
        );
    }

    // 顶部表单仅用于「+ 新增」；编辑已有密钥直接内嵌在目标卡片内。
    if f.form_open && f.editing.is_none() {
        col = col.push(editor_form(t, u, f));
    }

    if let Some((id, referrers, gw_refs)) = ctx.delete_pending {
        if !filtered.iter().any(|i| i.id == *id) {
            col = col.push(delete_confirm_bar(
                t, u, id, referrers, gw_refs, ctx.items, ctx.channels,
            ));
        }
    }

    if filtered.is_empty() && f.load_error.is_none() {
        let empty = if ctx.items.is_empty() {
            container(
                column![
                    semibold("密钥箱还是空的", body_px(12.5, u)).color(t.tx2),
                    text("点右上角「+ 新增」保存 API Key 与端点，即可查看可用模型并在渠道管理或本地网关中引用。")
                        .size(body_px(11.0, u))
                        .color(t.tx3),
                ]
                .spacing(4),
            )
            .padding([12, 12])
            .width(Length::Fill)
            .style(move |_| card_style(t))
        } else {
            container(
                row![
                    text(format!("没有匹配「{}」的密钥或模型", ctx.query.trim()))
                        .size(body_px(11.5, u))
                        .color(t.tx3)
                        .width(Length::Fill),
                    button(text("清空搜索").size(body_px(10.5, u)))
                        .on_press(Msg::VaultQuery(String::new()))
                        .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                        .padding([2, 8]),
                ]
                .align_y(Alignment::Center),
            )
            .padding([10, 12])
            .width(Length::Fill)
            .style(move |_| card_style(t))
        };
        col = col.push(empty);
    }

    for item in filtered {
        col = col.push(vault_card(t, u, item, &q, &ctx));
    }

    col = col.push(
        text("密文存放在 Windows 凭据管理器（绑定当前 Windows 账户），不上传、不导出 · 默认只显示尾号，明文 8 秒自动隐藏 · 复制后剪贴板对其他程序可见")
            .size(body_px(10.0, u))
            .color(t.tx4),
    );
    col.into()
}

fn vault_card<'a>(
    t: Tokens,
    u: f32,
    item: &'a VaultItem,
    q_lower: &str,
    ctx: &VaultCtx<'a>,
) -> Element<'a, Msg> {
    let f = ctx.form;
    let open = f.open_ids.contains(&item.id);
    let is_default = f.default_channels.contains_key(&item.id);
    let unavailable = is_default && f.unavailable_defaults.contains(&item.id);
    let refs = f.referrers.get(&item.id);
    let gw_aliases = f.gateway_refs.get(&item.id);
    let plain = ctx
        .revealed
        .filter(|(id, _)| id == &item.id)
        .map(|(_, val)| val.as_str());

    let mut head_row = row![
        text(if open { "▾" } else { "▸" })
            .size(body_px(11.0, u))
            .color(t.tx3),
        semibold(format!("{} · {}", item.platform, item.label), body_px(13.0, u))
            .color(t.tx)
            .width(Length::Fill),
    ]
    .spacing(7)
    .align_y(Alignment::Center);

    if let Some((badge, is_err)) = linked_channel_badge(&item.id, f, ctx.channels) {
        head_row = head_row.push(
            text(badge)
                .size(body_px(10.5, u))
                .color(if is_err { t.warn } else { t.ok }),
        );
    }
    if !unavailable {
        head_row = head_row.push(text(item.hint.as_str()).size(body_px(11.0, u)).color(t.tx4));
    }
    let head = button(head_row)
        .on_press(Msg::VaultToggleRow(item.id.clone()))
        .style(text_btn(t))
        .padding([3, 2])
        .width(Length::Fill);

    let mut sub_parts = Vec::new();
    if is_default {
        sub_parts.push("渠道默认 · 只读".to_string());
    } else if !item.note.is_empty() {
        sub_parts.push(format!("账号/备注：{}", item.note));
    }
    if unavailable {
        sub_parts.push("渠道未配置密钥".to_string());
    }
    if let Some(r) = refs.filter(|r| !r.is_empty()) {
        let names: Vec<String> = r
            .iter()
            .map(|c| channel_display_name(ctx.channels, c))
            .collect();
        sub_parts.push(format!("正被 {} 使用", names.join("、")));
    }
    if let Some(gw) = gw_aliases.filter(|g| !g.is_empty()) {
        sub_parts.push(format!("网关:{}", gw.join("/")));
    }
    let hit_models = ctx.vault_models.matching_model_count(&item.id, q_lower);
    if hit_models > 0 {
        sub_parts.push(format!("命中 {hit_models} 个模型"));
    }

    let ep_str = effective_base_url(item).unwrap_or_else(|| item.api_endpoint.trim().to_string());
    let has_endpoint = !ep_str.is_empty();
    let can_models = !unavailable && (has_endpoint || !item.manual_models.trim().is_empty());
    let (model_btn_lbl, model_btn_msg) = match (open, ctx.vault_models.model_count(&item.id)) {
        (true, Some(n)) => (format!("刷新 ({n})"), Msg::VaultModelsLoad { vault_id: item.id.clone(), force: true }),
        (true, None) => ("刷新模型".into(), Msg::VaultModelsLoad { vault_id: item.id.clone(), force: true }),
        (false, Some(n)) => (format!("模型 ({n})"), Msg::VaultOpenModels(item.id.clone())),
        (false, None) => ("模型".into(), Msg::VaultOpenModels(item.id.clone())),
    };

    let summary_row = row![
        text(sub_parts.join(" · "))
            .size(body_px(10.5, u))
            .color(if unavailable {
                t.bad
            } else if hit_models > 0 {
                t.ac
            } else if is_default {
                t.tx4
            } else {
                t.tx3
            })
            .width(Length::Fill),
        button(text("复制密钥").size(body_px(10.5, u)))
            .on_press_maybe((!unavailable).then(|| Msg::CopyVaultSecret(item.id.clone())))
            .style(theme::btn_tone(t, theme::BtnTone::Quiet))
            .padding([3, 7]),
        button(text("复制端点").size(body_px(10.5, u)))
            .on_press_maybe(has_endpoint.then(|| Msg::CopyText(ep_str)))
            .style(theme::btn_tone(t, theme::BtnTone::Quiet))
            .padding([3, 7]),
        button(text(model_btn_lbl).size(body_px(10.5, u)))
            .on_press_maybe(can_models.then_some(model_btn_msg))
            .style(theme::btn_tone(
                t,
                if open { theme::BtnTone::Chip(true) } else { theme::BtnTone::Quiet },
            ))
            .padding([3, 7]),
    ]
    .spacing(4)
    .align_y(Alignment::Center);

    let mut card = column![head, summary_row].spacing(6);

    if let Some((del_id, referrers, gw_refs)) = ctx.delete_pending {
        if del_id == &item.id {
            card = card.push(delete_confirm_bar(
                t, u, del_id, referrers, gw_refs, ctx.items, ctx.channels,
            ));
        }
    }
    if f.editing.as_deref() == Some(item.id.as_str()) {
        card = card.push(editor_form(t, u, f));
    } else if !open {
        if let Some(preview) =
            super::vault_search_preview::search_model_previews(t, u, item, q_lower, ctx.vault_models)
        {
            card = card.push(preview);
        }
    }

    if open {
        if is_default {
            card = card.push(
                text("请在渠道管理中修改默认密钥")
                    .size(body_px(10.5, u))
                    .color(t.tx3),
            );
        }
        if !item.api_endpoint.is_empty() {
            card = card.push(
                text(format!("接口端点：{}", item.api_endpoint))
                    .size(body_px(10.5, u))
                    .color(t.tx2),
            );
        }
        if !item.website.is_empty() {
            card = card.push(
                row![
                    text(format!("官网：{}", item.website))
                        .size(body_px(10.5, u))
                        .color(t.tx3)
                        .width(Length::Fill),
                    button(text("打开官网").size(body_px(10.0, u)))
                        .on_press(Msg::VaultOpenUrl(item.website.clone()))
                        .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                        .padding([2, 7]),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }
        if let Some(gw) = gw_aliases.filter(|g| !g.is_empty()) {
            let mut gw_row = row![
                text(format!("本地网关：已上架（{}）", gw.join("、")))
                    .size(body_px(10.5, u))
                    .color(t.ok)
                    .width(Length::Fill),
            ]
            .spacing(5)
            .align_y(Alignment::Center);
            if let Some(st) = ctx.gateway {
                let gw_url = format!("http://127.0.0.1:{}/v1", st.settings.port);
                gw_row = gw_row.push(
                    button(text("复制网关地址").size(body_px(10.0, u)))
                        .on_press(Msg::CopyText(gw_url))
                        .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                        .padding([2, 7]),
                );
            }
            gw_row = gw_row.push(
                button(text("管理网关").size(body_px(10.0, u)))
                    .on_press(Msg::SelectManageTab(ManageTab::Gateway))
                    .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                    .padding([2, 7]),
            );
            card = card.push(gw_row);
        }
        card = card.push(
            text(format!(
                "创建 {} · 更新 {}",
                fmt_datetime(item.created_at),
                fmt_datetime(item.updated_at)
            ))
            .size(body_px(10.0, u))
            .color(t.tx4),
        );

        let mut ops = row![
            button(
                text(if plain.is_some() { "隐藏明文" } else { "显示明文" })
                    .size(body_px(10.5, u)),
            )
            .on_press_maybe((!unavailable).then(|| {
                if plain.is_some() {
                    Msg::HideVaultSecret
                } else {
                    Msg::RevealVaultSecret(item.id.clone())
                }
            }))
            .style(theme::btn_tone(t, theme::BtnTone::Quiet))
            .padding([3, 8]),
        ]
        .spacing(5)
        .align_y(Alignment::Center);
        if !is_default {
            ops = ops
                .push(
                    button(text("编辑").size(body_px(10.5, u)))
                        .on_press(Msg::VaultEdit(Some(item.id.clone())))
                        .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                        .padding([3, 8]),
                )
                .push(
                    button(text("删除").size(body_px(10.5, u)))
                        .on_press(Msg::VaultAskDelete(item.id.clone()))
                        .style(theme::btn_tone(t, theme::BtnTone::Danger))
                        .padding([3, 8]),
                );
        }
        card = card.push(ops);

        if let Some(key) = plain {
            card = card.push(
                container(text(format!("明文（8 秒后自动隐藏）：{key}")).size(body_px(10.5, u)).color(t.warn))
                    .padding([5, 8])
                    .width(Length::Fill)
                    .style(move |_| container::Style {
                        background: Some(t.warn_bg.into()),
                        border: Border { color: t.warn, width: 1.0, radius: 6.0.into() },
                        ..Default::default()
                    }),
            );
        }

        // 下半段：当前密钥可用模型目录与一键复制
        card = card.push(models_section(t, u, item, unavailable, ctx.query, ctx.vault_models, ctx.gateway, plain));
    }

    container(card)
        .padding([px(8.0, u), px(12.0, u)])
        .width(Length::Fill)
        .style(move |_| card_style(t))
        .into()
}
