//! 模型目录页子面板：模型详情（动态协议端点、display_name_of、multimodal、密钥掩码与8s自动隐）与写入预览确认。

use iced::widget::{button, column, container, row, Space};
use iced::{Alignment, Border, Element, Length};
use tokenscope_core::inject::Preview;
use tokenscope_core::models::ApiProtocol;
use tokenscope_core::store::VaultItem;

use crate::handlers::models_admin::resolve_model_endpoint;
use crate::models_state::ModelsState;
use crate::theme::{self, body_px, card_style, semibold, txt as text, Tokens};
use crate::Msg;

pub(crate) fn model_detail_panel<'a>(
    t: Tokens,
    u: f32,
    m: &'a ModelsState,
    model_id: &'a str,
) -> Element<'a, Msg> {
    let row_val = m.find_row(model_id);
    let (proto, base_url, endpoint) =
        resolve_model_endpoint(&m.source, model_id, m.base_url());
    let proto_label = proto
        .map(ApiProtocol::label)
        .unwrap_or("官网未标注协议，暂停自动接入");
    let display_name = tokenscope_core::inject::display_name_of(&m.source, model_id);
    let ctx_len = row_val
        .and_then(|r| r.get("context"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("—");
    let multimodal = row_val
        .and_then(|r| r.get("multimodal"))
        .and_then(|v| v.as_bool())
        .map(|b| if b { "支持" } else { "不支持" })
        .unwrap_or("—");

    let kv = |k: &'a str, v: String| {
        let copy = v.clone();
        let can_copy = !v.is_empty() && v != "—";
        row![
            text(k).size(body_px(10.5, u)).color(t.tx3).width(Length::Fixed(64.0)),
            text(if v.is_empty() { "—".to_string() } else { v })
                .size(body_px(11.0, u))
                .color(t.tx)
                .width(Length::Fill),
            button(text("复制").size(body_px(10.0, u)))
                .on_press_maybe(can_copy.then_some(Msg::CopyText(copy)))
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([2, 6]),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
    };
    let all_no_key = format!(
        "模型名: {model_id}\n显示名: {display_name}\n接口协议: {proto_label}\n接口地址: {base_url}\n完整端点: {endpoint}"
    );

    let key_hint = m.source_key_hint.get(&m.source);
    let has_source_key = m.has_key() || key_hint.is_some();
    let key_mask = key_hint.map(String::as_str).unwrap_or("••••");

    let mut col = column![
        row![
            semibold("模型详情", body_px(13.0, u)).color(t.tx),
            Space::with_width(Length::Fill),
            button(text("关闭").size(body_px(10.5, u)))
                .on_press(Msg::ModelsOpenDetail(None))
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([2, 8]),
        ]
        .align_y(Alignment::Center),
        kv("模型名", model_id.to_string()),
        kv("显示名", display_name),
        kv("接口协议", proto_label.to_string()),
        kv("接口地址", base_url),
        kv("完整端点", endpoint),
        text(format!("上下文：{ctx_len} · 图片多模态：{multimodal}"))
            .size(body_px(10.5, u))
            .color(t.tx3),
    ]
    .spacing(5);

    if has_source_key {
        col = col.push(
            row![
                text(format!("API Key · {key_mask}"))
                    .size(body_px(10.5, u))
                    .color(t.tx2)
                    .width(Length::Fill),
                button(text("复制密钥").size(body_px(10.0, u)))
                    .on_press(Msg::ModelsCopySourceKey)
                    .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                    .padding([2, 7]),
                button(
                    text(if m.source_key_revealed.is_some() {
                        "收起密钥"
                    } else {
                        "显示密钥（8秒自动隐）"
                    })
                    .size(body_px(10.0, u)),
                )
                .on_press(Msg::ModelsRevealSourceKey)
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([2, 7]),
            ]
            .spacing(5)
            .align_y(Alignment::Center),
        );
    } else {
        col = col.push(
            text(format!(
                "尚未配置 {} 密钥 —— 先在「渠道」页签填一次，这里才有可复制的密钥。",
                m.source_name()
            ))
            .size(body_px(10.5, u))
            .color(t.warn),
        );
    }

    if let Some(key) = &m.source_key_revealed {
        col = col.push(
            container(
                row![
                    text(key.as_str())
                        .size(body_px(10.5, u))
                        .color(t.warn)
                        .width(Length::Fill),
                    button(text("复制").size(body_px(10.0, u)))
                        .on_press(Msg::CopyText(key.clone()))
                        .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                        .padding([2, 6]),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding([5, 8])
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(t.warn_bg.into()),
                border: Border {
                    color: t.warn,
                    width: 1.0,
                    radius: 6.0.into(),
                },
                ..Default::default()
            }),
        );
    }

    col = col.push(
        row![
            button(text("复制全部(不含密钥)").size(body_px(10.5, u)))
                .on_press(Msg::CopyText(all_no_key))
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([3, 8]),
            button(text("复制三件套").size(body_px(10.5, u)))
                .on_press_maybe(proto.map(|_| Msg::ModelsCopyTriple(model_id.to_string())))
                .style(theme::btn_tone(t, theme::BtnTone::Accent))
                .padding([3, 8]),
        ]
        .spacing(5)
        .align_y(Alignment::Center),
    );

    container(col)
        .padding([10, 12])
        .width(Length::Fill)
        .style(move |_| card_style(t))
        .into()
}

pub(crate) fn inject_preview_panel<'a>(
    t: Tokens,
    u: f32,
    m: &'a ModelsState,
    vault_items: &'a [VaultItem],
) -> Element<'a, Msg> {
    let target_label = m.target_client.as_deref().unwrap_or("全部 5 个桌面客户端");
    let mut vaults = column![
        row![
            text("注入密钥（留空默认用当前渠道密钥）")
                .size(body_px(10.0, u))
                .color(t.tx3),
            Space::with_width(Length::Fill),
            if !m.vault_id.is_empty() {
                Element::from(
                    button(text("用渠道默认").size(body_px(10.0, u)))
                        .on_press(Msg::ModelsVault(String::new()))
                        .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                        .padding([2, 6]),
                )
            } else {
                Element::from(Space::with_width(0))
            },
        ]
        .align_y(Alignment::Center),
    ]
    .spacing(4);
    vaults = vaults.push(super::helpers::pick_grid_2(t, u, vault_items, |item| {
        let on = m.vault_id == item.id;
        (
            format!("{} {}/{}", if on { "✓" } else { "○" }, item.platform, item.label),
            on,
            Msg::ModelsVault(item.id.clone()),
            None,
        )
    }));

    let blocked = m.previews.iter().find(|p| p.blocked.is_some());
    let blocked_is_runtime = blocked
        .and_then(|p| p.blocked.as_deref())
        .is_some_and(|b| b.contains("正在运行"));
    let changed = m.previews.iter().any(|p| p.changed);
    let has_removals = m.previews.iter().any(|p| p.removal.is_some());
    let busy = m.preview_loading || !m.busy.is_empty();

    let primary_btn: Element<'a, Msg> = if let Some(b) = blocked {
        if blocked_is_runtime {
            button(
                text(format!("写入（{} 在运行 · 点这里重查）", b.label))
                    .size(body_px(10.5, u)),
            )
            .on_press_maybe((!busy).then_some(Msg::ModelsPreview))
            .style(theme::btn_tone(t, theme::BtnTone::Accent))
            .padding([3, 10])
            .into()
        } else {
            button(text("写入（当前不可写）").size(body_px(10.5, u)))
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([3, 10])
                .into()
        }
    } else if m.previews.is_empty() {
        button(text("生成预览").size(body_px(10.5, u)))
            .on_press_maybe((!busy).then_some(Msg::ModelsPreview))
            .style(theme::btn_tone(t, theme::BtnTone::Accent))
            .padding([3, 10])
            .into()
    } else if changed {
        button(text("确认写入").size(body_px(10.5, u)))
            .on_press_maybe((!busy).then_some(Msg::ModelsApply))
            .style(theme::btn_tone(t, theme::BtnTone::Accent))
            .padding([3, 10])
            .into()
    } else {
        button(text("内容一致 · 无需写入").size(body_px(10.5, u)))
            .style(theme::btn_tone(t, theme::BtnTone::Quiet))
            .padding([3, 10])
            .into()
    };

    let mut actions = row![
        button(text("刷新预览").size(body_px(10.5, u)))
            .on_press_maybe((!busy).then_some(Msg::ModelsPreview))
            .style(theme::btn_tone(t, theme::BtnTone::Quiet))
            .padding([3, 8]),
        primary_btn,
    ]
    .spacing(5)
    .align_y(Alignment::Center);

    if has_removals {
        actions = actions.push(
            button(text("取消写入（移除这条）").size(body_px(10.5, u)))
                .on_press_maybe((!busy && blocked.is_none()).then_some(Msg::ModelsRemove))
                .style(theme::btn_tone(t, theme::BtnTone::Danger))
                .padding([3, 8]),
        );
    }

    let mut col = column![
        row![
            semibold(
                format!("写入客户端 · {} → {target_label}", m.selected),
                body_px(12.0, u),
            )
            .color(t.tx)
            .width(Length::Fill),
            button(text("关闭").size(body_px(10.5, u)))
                .on_press(Msg::ModelsCloseInject)
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([2, 8]),
        ]
        .align_y(Alignment::Center),
        text("写入前自动保存 DPAPI 加密备份，可随时在客户端详情里一键回滚。")
            .size(body_px(10.0, u))
            .color(t.tx4),
        vaults,
        actions,
    ]
    .spacing(6);

    if m.preview_loading {
        col = col.push(text("生成写入预览…").size(body_px(10.5, u)).color(t.warn));
    } else if !m.busy.is_empty() {
        col = col.push(text(m.busy.as_str()).size(body_px(10.5, u)).color(t.warn));
    }
    for p in &m.previews {
        col = col.push(preview_line(t, u, p));
    }
    for r in &m.reports {
        col = col.push(text(r.as_str()).size(body_px(10.5, u)).color(t.tx2));
    }

    container(col)
        .padding([10, 12])
        .width(Length::Fill)
        .style(move |_| card_style(t))
        .into()
}

fn preview_line<'a>(t: Tokens, u: f32, p: &Preview) -> Element<'a, Msg> {
    let color = if p.blocked.is_some() {
        t.bad
    } else if p.running_warning.is_some() {
        t.warn
    } else {
        t.tx3
    };
    text(format!(
        "{} · {}{}{}{}",
        p.label,
        p.action,
        if p.writes_secret { " · 写密钥" } else { "" },
        if p.writes_selection { " · 改选中" } else { "" },
        p.blocked
            .as_ref()
            .map(|b| format!(" · 禁止：{b}"))
            .or_else(|| p.running_warning.clone().map(|w| format!(" · {w}")))
            .unwrap_or_default()
    ))
    .size(body_px(10.5, u))
    .color(color)
    .into()
}
