//! 模型与客户端（对齐原版 `app-models.js`：人民币折算单价、不列不可用、按来源隔离已配置、5 直写客户端+DSH 免退）。

use std::collections::HashSet;

use iced::widget::{button, column, container, row, text_input};
use iced::{Alignment, Border, Element, Length};
use tokenscope_core::inject::{ClientState, InjectRecord};
use tokenscope_core::models::ApiProtocol;
use tokenscope_core::store::VaultItem;

use crate::models_state::ModelsState;
use crate::theme::{self, body_px, card_style, px, semibold, txt as text, Tokens};
use crate::ui::manage::models_client::{client_detail_panel, is_hot_client};
use crate::ui::manage::models_sheets::{inject_preview_panel, model_detail_panel};
use crate::Msg;

pub struct ModelsCtx<'a> {
    pub state: &'a ModelsState,
    pub vault_items: &'a [VaultItem],
    pub clients: &'a [ClientState],
    pub inject_log: &'a [InjectRecord],
    pub inject_loading: bool,
}

const DIRECT_CLIENTS: [(&str, &str); 5] = [
    ("trae", "T"),
    ("workbuddy", "WB"),
    ("workbuddy-ai", "WBA"),
    ("zcode", "ZC"),
    ("dsh", "DSH"),
];

fn mdl_money(v: f64) -> String {
    if v < 1.0 {
        format!("¥{v:.3}")
    } else {
        crate::ui::fmt::money(Some(v), "CNY")
    }
}

/// 4SAPI 人民币折算单价：`入 ¥XX · 出 ¥XX / 百万 token`（<¥1 保留 3 位，阶梯加 `*`）或 `¥XX / 次`。
pub(crate) fn format_price(rowv: &serde_json::Value) -> Option<String> {
    let p = rowv.get("price")?;
    if let Some(pc) = p.get("perCall").and_then(|v| v.as_f64()) {
        return Some(format!("{} / 次", mdl_money(pc)));
    }
    let inp = p.get("input").and_then(|v| v.as_f64())?;
    let out = p
        .get("output")
        .and_then(|v| v.as_f64())
        .map(mdl_money)
        .unwrap_or_else(|| "—".into());
    let star = if p.get("tiered").and_then(|v| v.as_bool()) == Some(true) {
        " *"
    } else {
        ""
    };
    Some(format!("入 {} · 出 {} / 百万 token{star}", mdl_money(inp), out))
}

fn price_color(t: Tokens, rowv: &serde_json::Value) -> iced::Color {
    let inp = rowv
        .get("price")
        .and_then(|p| p.get("input"))
        .and_then(|v| v.as_f64());
    match inp {
        Some(v) if v >= 100.0 => t.bad,
        Some(v) if v >= 20.0 => t.warn,
        _ => t.tx2,
    }
}

/// 返回 `(文案, 是否标红未确认协议)`。
pub(crate) fn proto_badge(source: &str, id: &str) -> (&'static str, bool) {
    match tokenscope_core::models::api_protocol(source, id) {
        Some(ApiProtocol::OpenAiResponses) => ("Responses API", false),
        Some(ApiProtocol::AnthropicMessages) => ("Anthropic API", false),
        Some(ApiProtocol::GoogleGenerative) => ("Google API", false),
        Some(ApiProtocol::OpenAiChatCompletions) => ("Chat API", false),
        None => ("协议待确认", true),
    }
}

fn warn_banner<'a>(t: Tokens, u: f32, msg: String) -> Element<'a, Msg> {
    container(text(msg).size(body_px(10.5, u)).color(t.warn))
        .padding([6, 9])
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(t.warn_bg.into()),
            border: Border {
                color: t.warn,
                width: 1.0,
                radius: 7.0.into(),
            },
            ..Default::default()
        })
        .into()
}

pub fn view<'a>(t: Tokens, u: f32, ctx: ModelsCtx<'a>) -> Element<'a, Msg> {
    let m = ctx.state;
    // 严格按 cm.source == m.source 隔离「已配置」，绝不跨来源串标。
    let configured_ids: HashSet<String> = ctx
        .clients
        .iter()
        .flat_map(|c| {
            c.models
                .iter()
                .filter(|cm| cm.source == m.source)
                .map(|cm| cm.id.clone())
        })
        .collect();

    // 1. 顶部搜索 + 强制刷新
    let mut top = row![
        text_input("搜索模型 / 厂商 / 标签…", &m.search)
            .on_input(Msg::ModelsSearch)
            .width(Length::Fill)
            .style(theme::input_style(t)),
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    if !m.search.is_empty() {
        top = top.push(
            button(text("✕").size(body_px(11.0, u)))
                .on_press(Msg::ModelsSearch(String::new()))
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([4, 7]),
        );
    }
    top = top.push(
        button(text(if m.loading { "…" } else { "↻" }).size(body_px(13.0, u)))
            .on_press(Msg::ModelsForceReload)
            .style(theme::btn_tone(t, theme::BtnTone::Quiet))
            .padding([4, 9]),
    );

    // 2. 来源页签：N 个可用 / 可用数未知 / —
    let mut sources = row![].spacing(5).align_y(Alignment::Center);
    for (id, label) in [
        ("4sapi", "4SAPI"),
        ("hapi", "Hapi"),
        ("opencode-go", "OpenCode Go"),
    ] {
        let active = m.source == id;
        let sub = match m.source_counts.get(id) {
            Some(n) => format!("{n} 个可用"),
            None if m.catalogs.contains_key(id) => "可用数未知".to_string(),
            None => "—".to_string(),
        };
        sources = sources.push(
            button(text(format!("{label} ({sub})")).size(body_px(11.0, u)))
                .on_press(Msg::ModelsSource(id.into()))
                .style(theme::btn_tone(
                    t,
                    if active {
                        theme::BtnTone::Chip(true)
                    } else {
                        theme::BtnTone::Quiet
                    },
                ))
                .padding([3, 9]),
        );
    }

    let rows = m.rows(&configured_ids);
    let status_line = if m.loading {
        "正在取价目表…".to_string()
    } else if let Some(err) = &m.error {
        format!("读取失败：{err}")
    } else if m.catalog.is_some() {
        let usable_part = match m.source_counts.get(&m.source) {
            Some(n) => format!("可用 {n}"),
            None => "可用数未知".to_string(),
        };
        let sort_hint = if m.has_price() {
            "价格 ¥高→低"
        } else {
            "按 已配置 → 名称"
        };
        let host = m.host();
        let host_part = if host.is_empty() {
            String::new()
        } else {
            format!(" · {host}")
        };
        format!(
            "显示 {} · {usable_part} · 已配置 {} · {sort_hint}{host_part}",
            rows.len(),
            configured_ids.len()
        )
    } else {
        "选择来源后自动加载可用模型".to_string()
    };

    let mut col = column![
        top,
        sources,
        text(status_line)
            .size(body_px(10.5, u))
            .color(if m.error.is_some() { t.bad } else { t.tx3 }),
    ]
    .spacing(8);

    // 3. 8 个客户端状态胶囊（空态区分探测失败与未装客户端；DSH 豁免运行中黄标）
    if ctx.clients.is_empty() {
        let empty_msg = match &m.clients_error {
            Some(err) => format!("检测客户端失败：{err}"),
            None if ctx.inject_loading => "正在读取客户端状态…".into(),
            None => "没检测到可写入的客户端（Trae / WorkBuddy / ZCode / DeepSeek Harness）".into(),
        };
        col = col.push(
            text(empty_msg)
                .size(body_px(10.5, u))
                .color(if m.clients_error.is_some() { t.bad } else { t.tx4 }),
        );
    } else {
        let mut pills = row![].spacing(4).width(Length::Fill);
        for c in ctx.clients {
            let selected = m.client_detail.as_deref() == Some(c.client.as_str());
            let hot = is_hot_client(&c.client);
            let sub = if !c.installed {
                "未装".to_string()
            } else if c.running {
                if hot {
                    "热生效".to_string()
                } else {
                    "运行中".to_string()
                }
            } else if !c.models.is_empty() {
                format!("{} 条", c.models.len())
            } else {
                "未配".to_string()
            };
            let sub_color = if !c.installed {
                t.tx4
            } else if c.running && !hot {
                t.warn
            } else if !c.models.is_empty() || (c.running && hot) {
                t.ok
            } else {
                t.tx3
            };
            pills = pills.push(
                button(
                    column![
                        semibold(c.short.as_str(), body_px(11.0, u))
                            .color(if c.installed { t.tx } else { t.tx4 }),
                        text(sub).size(body_px(9.5, u)).color(sub_color),
                    ]
                    .spacing(2)
                    .align_x(Alignment::Center)
                    .width(Length::Fill),
                )
                .on_press(Msg::ModelsOpenClient(if selected {
                    None
                } else {
                    Some(c.client.clone())
                }))
                .style(move |th, status| {
                    let mut s = theme::card_btn_style(t)(th, status);
                    if selected {
                        s.border.color = t.ac;
                        s.border.width = 1.5;
                    }
                    s
                })
                .padding([px(6.0, u), px(2.0, u)])
                .width(Length::Fill),
            );
        }
        col = col.push(pills);
    }

    // 4. 可用集合未知 / 未配密钥 / usableError 黄色告警条
    if m.catalog.is_some() && m.usable_at() == 0 {
        let reason = if m.has_key() || m.list_public() {
            "可用集合没取到（刷新试试）".to_string()
        } else {
            format!("未配 {} 密钥", m.source_name())
        };
        col = col.push(warn_banner(
            t,
            u,
            format!("{reason}：按「不列不可用模型」规则，这里只显示已配置到客户端的模型"),
        ));
    }
    if let Some(uerr) = m.usable_error() {
        col = col.push(warn_banner(t, u, format!("可用模型查询异常：{uerr}")));
    }

    // 5. 内联展开的客户端详情 / 模型详情 / 注入预览面板
    if let Some(cid) = &m.client_detail {
        if let Some(c) = ctx.clients.iter().find(|x| &x.client == cid) {
            col = col.push(client_detail_panel(t, u, c, ctx.inject_log));
        }
    }
    if let Some(mid) = &m.detail_id {
        col = col.push(model_detail_panel(t, u, m, mid));
    }
    if m.target_client.is_some()
        || m.preview_loading
        || !m.busy.is_empty()
        || !m.previews.is_empty()
        || !m.reports.is_empty()
    {
        col = col.push(inject_preview_panel(t, u, m, ctx.vault_items));
    }

    // 6. 模型列表（不静默截断，保留全部 5 个直写客户端按钮）
    if rows.is_empty() && !m.loading && m.error.is_none() {
        let msg = if m.catalog.is_none() {
            "点右上角 ↻ 拉取价目表".to_string()
        } else if !m.search.trim().is_empty() {
            "没有匹配的模型，换个关键词试试".to_string()
        } else if m.usable_at() == 0 {
            format!(
                "还没取到 {} 的可用模型清单{} —— 按规则这里只显示已配置到客户端的模型",
                m.source_name(),
                if m.has_key() || m.list_public() {
                    "（刷新试试）"
                } else {
                    "：先在「渠道」页签填密钥"
                }
            )
        } else {
            "没有符合条件的模型 —— 只列这个来源能用的、以及已配置到客户端的".to_string()
        };
        col = col.push(
            container(text(msg).size(body_px(11.5, u)).color(t.tx3))
                .padding([12, 12])
                .width(Length::Fill)
                .style(move |_| card_style(t)),
        );
        return col.into();
    }

    for rowv in &rows {
        let id = rowv
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if id.is_empty() {
            continue;
        }
        let configured = configured_ids.contains(&id);
        let unusable = rowv.get("usable").and_then(|v| v.as_bool()) == Some(false);
        let price = if m.has_price() && !unusable {
            format_price(rowv)
        } else {
            None
        };
        let ctx_len = rowv
            .get("context")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let vendor = rowv
            .get("vendor")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let (proto_lbl, proto_unknown) = proto_badge(&m.source, &id);

        let mut meta = Vec::new();
        if let Some(c) = ctx_len {
            meta.push(c);
        }
        if let Some(v) = vendor {
            meta.push(v);
        }
        if m.source != "opencode-go" {
            meta.push(proto_lbl.to_string());
        }

        let mut actions = row![
            button(text("ⓘ 详情").size(body_px(10.0, u)))
                .on_press(Msg::ModelsOpenDetail(Some(id.clone())))
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([2, 6]),
            button(text("复制").size(body_px(10.0, u)))
                .on_press(Msg::ModelsCopy(id.clone()))
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([2, 6]),
        ]
        .spacing(4)
        .align_y(Alignment::Center);

        for (cid, fallback_short) in DIRECT_CLIENTS {
            let st = ctx.clients.iter().find(|c| c.client == cid);
            let installed = st.is_some_and(|c| c.installed);
            let running = st.is_some_and(|c| c.running);
            let hot = is_hot_client(cid);
            let has_model = st.is_some_and(|c| {
                c.models
                    .iter()
                    .any(|cm| cm.id == id && cm.source == m.source)
            });
            let short = st.map(|c| c.short.as_str()).unwrap_or(fallback_short);
            let btn = button(text(short).size(body_px(10.0, u)))
                .on_press_maybe(installed.then(|| Msg::ModelsTargetClient {
                    model: id.clone(),
                    client: cid.to_string(),
                }))
                .style(move |th, status| {
                    if has_model {
                        return theme::btn_tone(t, theme::BtnTone::Chip(true))(th, status);
                    }
                    let mut s = theme::btn_tone(t, theme::BtnTone::Quiet)(th, status);
                    if !installed {
                        s.text_color = t.tx4;
                    } else if running && !hot {
                        s.border.color = t.warn;
                        s.text_color = t.warn;
                    }
                    s
                })
                .padding([2, 6]);
            actions = actions.push(btn);
        }

        let mut head = row![
            semibold(id.clone(), body_px(12.0, u))
                .color(t.tx)
                .width(Length::Fill),
        ]
        .spacing(6)
        .align_y(Alignment::Center);
        if m.source == "opencode-go" {
            head = head.push(
                text(proto_lbl)
                    .size(body_px(10.0, u))
                    .color(if proto_unknown { t.bad } else { t.tx3 }),
            );
        }
        if unusable {
            head = head.push(text("不可用").size(body_px(10.0, u)).color(t.bad));
        }
        if configured {
            head = head.push(text("● 已配置").size(body_px(10.0, u)).color(t.ok));
        }

        let mut card_col = column![head].spacing(4);
        if !meta.is_empty() {
            card_col = card_col.push(text(meta.join(" · ")).size(body_px(10.0, u)).color(t.tx3));
        }
        if let Some(p) = price {
            card_col = card_col.push(
                text(p)
                    .size(body_px(10.5, u))
                    .color(price_color(t, rowv)),
            );
        }
        card_col = card_col.push(actions);

        col = col.push(
            container(card_col)
                .padding([7, 10])
                .width(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(t.bg2.into()),
                    border: Border {
                        color: if m.selected == id { t.ac } else { t.line },
                        width: 1.0,
                        radius: 8.0.into(),
                    },
                    ..Default::default()
                }),
        );
    }

    col.into()
}
