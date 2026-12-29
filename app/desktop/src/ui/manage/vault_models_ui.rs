//! 密钥箱卡片展开区下半段：当前密钥可用模型列表、卡内筛选、逐项复制与内联详情（含网关联动）。

use iced::widget::{button, column, container, row, text_input, Space};
use iced::{Alignment, Border, Element, Length};
use tokenscope_core::models::ApiProtocol;
use tokenscope_core::store::VaultItem;
use tokenscope_core::vault_models::{
    detect_adapter, effective_base_url, format_config_no_key, VaultModelAdapter, VaultModelRow,
};
use tokenscope_runtime::gateway_svc::GatewayStatus;

use crate::theme::{self, body_px, semibold, txt as text, Tokens};
use crate::vault_models_state::{VaultModelsState, DEFAULT_MODEL_LIMIT};
use crate::Msg;

fn mdl_money(v: f64) -> String {
    if v < 1.0 {
        format!("¥{v:.3}")
    } else {
        crate::ui::fmt::money(Some(v), "CNY")
    }
}

fn format_price(r: &VaultModelRow) -> Option<String> {
    if let Some(pc) = r.price_per_call {
        return Some(format!("{} / 次", mdl_money(pc)));
    }
    let inp = r.price_input?;
    let out = r
        .price_output
        .map(mdl_money)
        .unwrap_or_else(|| "—".into());
    let star = if r.price_tiered { " *" } else { "" };
    Some(format!("入 {} · 出 {} / 百万 token{star}", mdl_money(inp), out))
}

fn price_color(t: Tokens, r: &VaultModelRow) -> iced::Color {
    match r.price_input {
        Some(v) if v >= 100.0 => t.bad,
        Some(v) if v >= 20.0 => t.warn,
        _ => t.tx2,
    }
}

fn proto_badge(proto: Option<ApiProtocol>) -> (&'static str, bool) {
    match proto {
        Some(ApiProtocol::OpenAiResponses) => ("Responses API", false),
        Some(ApiProtocol::AnthropicMessages) => ("Anthropic API", false),
        Some(ApiProtocol::GoogleGenerative) => ("Google API", false),
        Some(ApiProtocol::OpenAiChatCompletions) => ("Chat API", false),
        None => ("协议待确认", true),
    }
}

/// 渲染单张密钥卡片展开态的「可用模型」区块。
#[allow(clippy::too_many_arguments)]
pub(crate) fn models_section<'a>(
    t: Tokens,
    u: f32,
    item: &'a VaultItem,
    unavailable: bool,
    global_query: &'a str,
    vm: &'a VaultModelsState,
    gateway: Option<&'a GatewayStatus>,
    plain: Option<&'a str>,
) -> Element<'a, Msg> {
    let vid = item.id.as_str();
    let loading = vm.loading.contains(vid);
    let catalog = vm.catalog(vid);
    let err = vm.errors.get(vid).map(String::as_str);
    let has_endpoint = effective_base_url(item).is_some() || !item.manual_models.trim().is_empty();
    let adapter = detect_adapter(item);

    let title_str = match catalog {
        Some(c) if c.has_price => format!("可用模型（{} 个 · 单价 ¥高→低）", c.rows.len()),
        Some(c) => format!("可用模型（{} 个）", c.rows.len()),
        None => "可用模型".to_string(),
    };
    let refresh_btn = button(
        text(if loading { "拉取中…" } else if catalog.is_some() { "↻ 刷新" } else { "拉取模型" })
            .size(body_px(10.0, u)),
    )
    .on_press_maybe((!loading && !unavailable && has_endpoint).then(|| {
        Msg::VaultModelsLoad {
            vault_id: item.id.clone(),
            force: catalog.is_some(),
        }
    }))
    .style(theme::btn_tone(t, theme::BtnTone::Quiet))
    .padding([2, 8]);

    let mut col = column![
        container(Space::with_height(Length::Fixed(1.0)))
            .width(Length::Fill)
            .height(Length::Fixed(1.0))
            .style(move |_| container::Style {
                background: Some(t.line.into()),
                ..Default::default()
            }),
        row![
            semibold(title_str, body_px(11.5, u)).color(t.tx2),
            Space::with_width(Length::Fill),
            refresh_btn,
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    ]
    .spacing(6);

    if unavailable {
        return col
            .push(
                text("未配置密钥，无法获取可用模型（先在渠道管理中配置密钥）")
                    .size(body_px(10.5, u))
                    .color(t.warn),
            )
            .into();
    }
    if !has_endpoint {
        return col
            .push(
                text("填写 API 端点（或手动补充模型）后可在此查看并复制可用模型")
                    .size(body_px(10.5, u))
                    .color(t.tx4),
            )
            .into();
    }
    if let Some(e) = err {
        col = col.push(text(format!("拉取失败：{e}")).size(body_px(10.5, u)).color(t.bad));
    }
    let Some(cat) = catalog else {
        if loading {
            col = col.push(text("正在查询当前密钥的可用模型…").size(body_px(10.5, u)).color(t.tx3));
        } else {
            col = col.push(
                text(format!("适配器：{} · 点「拉取模型」查询当前密钥可用清单", adapter.label()))
                    .size(body_px(10.5, u))
                    .color(t.tx4),
            );
        }
        return col.into();
    };

    if let Some(note) = cat.note.as_deref().filter(|s| !s.is_empty()) {
        col = col.push(text(note).size(body_px(10.0, u)).color(t.warn));
    }
    if cat.rows.is_empty() {
        return col
            .push(
                text("当前密钥下暂无可用模型")
                    .size(body_px(10.5, u))
                    .color(t.tx4),
            )
            .into();
    }

    // 模型数 > 5 时展示卡内搜索框
    if cat.rows.len() > 5 {
        let local_q = vm.searches.get(vid).map(String::as_str).unwrap_or("");
        let vid_in = item.id.clone();
        let mut srow = row![
            text_input("筛选本密钥下的模型 / 厂商 / 标签…", local_q)
                .on_input(move |v| Msg::VaultModelsSearch(vid_in.clone(), v))
                .width(Length::Fill)
                .style(theme::input_style(t)),
        ]
        .spacing(4)
        .align_y(Alignment::Center);
        if !local_q.is_empty() {
            srow = srow.push(
                button(text("✕").size(body_px(10.0, u)))
                    .on_press(Msg::VaultModelsSearch(item.id.clone(), String::new()))
                    .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                    .padding([3, 6]),
            );
        }
        col = col.push(srow);
    }

    let (filtered, filtering) = vm.filtered_rows(vid, global_query);
    if filtered.is_empty() {
        return col
            .push(text("没有匹配的模型，换个关键词试试").size(body_px(10.5, u)).color(t.tx4))
            .into();
    }

    let show_all = filtering || vm.expanded_all.contains(vid);
    let limit = if show_all { filtered.len() } else { DEFAULT_MODEL_LIMIT.min(filtered.len()) };
    let card_base = effective_base_url(item).unwrap_or_default();

    for r in &filtered[..limit] {
        let detail_open = vm
            .detail
            .as_ref()
            .is_some_and(|(v, m)| v == vid && m == &r.id);
        col = col.push(model_row_card(
            t,
            u,
            item,
            cat.adapter,
            &card_base,
            r,
            detail_open,
            gateway,
            plain,
        ));
    }

    if !filtering && filtered.len() > DEFAULT_MODEL_LIMIT {
        let toggle_label = if show_all {
            format!("收起模型列表（仅显示前 {DEFAULT_MODEL_LIMIT} 个）")
        } else {
            format!("展开全部 {} 个模型", filtered.len())
        };
        col = col.push(
            button(
                text(toggle_label)
                    .size(body_px(10.5, u))
                    .color(if show_all { t.tx2 } else { t.ac }),
            )
            .on_press(Msg::VaultModelsExpandAll(item.id.clone()))
            .style(theme::btn_tone(t, theme::BtnTone::Quiet))
            .padding([3, 10]),
        );
    }
    col.into()
}

#[allow(clippy::too_many_arguments)]
fn model_row_card<'a>(
    t: Tokens,
    u: f32,
    item: &'a VaultItem,
    adapter: VaultModelAdapter,
    card_base: &str,
    r: &'a VaultModelRow,
    detail_open: bool,
    gateway: Option<&'a GatewayStatus>,
    _plain: Option<&'a str>,
) -> Element<'a, Msg> {
    let (proto_lbl, proto_unknown) = proto_badge(r.api_protocol);
    let has_base = !r.base_url.trim().is_empty();
    let custom_base = has_base && r.base_url.trim() != card_base.trim();
    let can_triple = r.api_protocol.is_some() && has_base;

    // 紧凑 2 行模型卡：首行含模型名 + 关键复制与详情动作，次行合并规格/协议/价格。
    let mut head = row![
        semibold(r.id.as_str(), body_px(11.5, u))
            .color(t.tx)
            .width(Length::Fill),
        button(text("复制名").size(body_px(9.5, u)))
            .on_press(Msg::CopyText(r.id.clone()))
            .style(theme::btn_tone(t, theme::BtnTone::Quiet))
            .padding([1, 6]),
    ]
    .spacing(4)
    .align_y(Alignment::Center);

    if custom_base {
        head = head.push(
            button(text("端点").size(body_px(9.5, u)))
                .on_press(Msg::CopyText(r.base_url.clone()))
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([1, 6]),
        );
    }
    head = head
        .push(
            button(text("三件套").size(body_px(9.5, u)))
                .on_press_maybe(can_triple.then(|| Msg::VaultModelCopyTriple {
                    vault_id: item.id.clone(),
                    model: r.id.clone(),
                    protocol: r.api_protocol,
                    base_url: r.base_url.clone(),
                    endpoint: r.endpoint.clone(),
                }))
                .style(theme::btn_tone(t, theme::BtnTone::Accent))
                .padding([1, 6]),
        )
        .push(
            button(text(if detail_open { "收起" } else { "详情" }).size(body_px(9.5, u)))
                .on_press(Msg::VaultModelToggleDetail(
                    item.id.clone(),
                    r.id.clone(),
                ))
                .style(theme::btn_tone(
                    t,
                    if detail_open {
                        theme::BtnTone::Chip(true)
                    } else {
                        theme::BtnTone::Quiet
                    },
                ))
                .padding([1, 6]),
        );

    let mut meta = Vec::new();
    if r.manual {
        meta.push("手动".to_string());
    }
    if adapter == VaultModelAdapter::OpenCodeGo || proto_unknown {
        meta.push(proto_lbl.to_string());
    }
    if let Some(c) = r.context.as_deref().filter(|s| !s.is_empty()) {
        meta.push(c.to_string());
    }
    if !r.vendor.is_empty() {
        meta.push(r.vendor.clone());
    }
    if r.multimodal == Some(true) {
        meta.push("多模态".into());
    }

    let mut inner = column![head].spacing(3);
    let price = format_price(r);
    if !meta.is_empty() || price.is_some() {
        let mut sub = row![].spacing(6).align_y(Alignment::Center);
        if !meta.is_empty() {
            sub = sub.push(
                text(meta.join(" · "))
                    .size(body_px(10.0, u))
                    .color(if proto_unknown { t.bad } else { t.tx3 })
                    .width(Length::Fill),
            );
        } else {
            sub = sub.push(Space::with_width(Length::Fill));
        }
        if let Some(p) = price {
            sub = sub.push(text(p).size(body_px(10.0, u)).color(price_color(t, r)));
        }
        inner = inner.push(sub);
    }

    if detail_open {
        inner = inner.push(model_inline_detail(t, u, item, r, gateway));
    }

    container(inner)
        .padding([5, 8])
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(t.bg3.into()),
            border: Border {
                color: if detail_open { t.ac } else { t.line },
                width: 1.0,
                radius: 7.0.into(),
            },
            ..Default::default()
        })
        .into()
}

fn model_inline_detail<'a>(
    t: Tokens,
    u: f32,
    item: &'a VaultItem,
    r: &'a VaultModelRow,
    gateway: Option<&'a GatewayStatus>,
) -> Element<'a, Msg> {
    let proto_label = r
        .api_protocol
        .map(ApiProtocol::label)
        .unwrap_or("官网未标注协议，暂停自动接入");
    let kv = |k: &'a str, v: String| {
        let copy = v.clone();
        let can_copy = !v.is_empty() && v != "—";
        row![
            text(k).size(body_px(10.0, u)).color(t.tx3).width(Length::Fixed(58.0)),
            text(if v.is_empty() { "—".to_string() } else { v })
                .size(body_px(10.5, u))
                .color(t.tx)
                .width(Length::Fill),
            button(text("复制").size(body_px(9.5, u)))
                .on_press_maybe(can_copy.then_some(Msg::CopyText(copy)))
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([1, 6]),
        ]
        .spacing(5)
        .align_y(Alignment::Center)
    };

    let all_no_key = format_config_no_key(r.api_protocol, &r.base_url, &r.endpoint, &r.id);
    let mut col = column![
        kv("模型名", r.id.clone()),
        kv("接口协议", proto_label.to_string()),
        kv("接入地址", r.base_url.clone()),
        kv("完整端点", r.endpoint.clone()),
    ]
    .spacing(4);

    // 若该密钥已上架本地模型网关且该模型在白名单内，附带网关调用信息复制。
    if let Some(st) = gateway {
        if let Some(ch) = st
            .settings
            .channels
            .iter()
            .find(|c| !c.no_upstream_key && c.vault_id == item.id)
        {
            let allowed = ch
                .allowed_models
                .as_ref()
                .is_none_or(|allow| allow.iter().any(|m| m == &r.id));
            if allowed {
                let gw_url = format!("http://127.0.0.1:{}/v1", st.settings.port);
                let gw_model = format!("{}/{}", ch.alias, r.id);
                col = col.push(
                    row![
                        text(format!("本地网关：{gw_model}"))
                            .size(body_px(10.0, u))
                            .color(t.ok)
                            .width(Length::Fill),
                        button(text("复制网关模型").size(body_px(9.5, u)))
                            .on_press(Msg::CopyText(gw_model))
                            .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                            .padding([1, 6]),
                        button(text("复制网关地址").size(body_px(9.5, u)))
                            .on_press(Msg::CopyText(gw_url))
                            .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                            .padding([1, 6]),
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center),
                );
            }
        }
    }

    col = col.push(
        row![
            button(text("复制全部(不含密钥)").size(body_px(10.0, u)))
                .on_press(Msg::CopyText(all_no_key))
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([2, 7]),
        ]
        .spacing(4),
    );

    container(col)
        .padding([6, 8])
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(t.bg2.into()),
            border: Border {
                color: t.line,
                width: 1.0,
                radius: 6.0.into(),
            },
            ..Default::default()
        })
        .into()
}
