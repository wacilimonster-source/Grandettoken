//! 密钥箱子模块：新增与编辑密钥表单、搜索筛选、排序与元数据文案。

use std::collections::HashSet;

use iced::widget::{button, column, container, row, text_input, Space};
use iced::{Alignment, Element, Length};
use tokenscope_core::fetch::ChannelView;
use tokenscope_core::store::VaultItem;

use crate::theme::{self, body_px, card_style, semibold, txt as text, Tokens};
use crate::ui::manage::vault::VaultFormState;
use crate::Msg;

pub(crate) fn item_matches(item: &VaultItem, q: &str) -> bool {
    q.is_empty()
        || item.platform.to_lowercase().contains(q)
        || item.label.to_lowercase().contains(q)
        || item.note.to_lowercase().contains(q)
        || item.hint.to_lowercase().contains(q)
        || item.api_endpoint.to_lowercase().contains(q)
        || item.website.to_lowercase().contains(q)
}

pub(crate) fn sort_items<'a>(items: &'a [VaultItem], q: &str, sort: u8) -> Vec<&'a VaultItem> {
    let mut filtered: Vec<&VaultItem> = items.iter().filter(|i| item_matches(i, q)).collect();
    match sort {
        1 => filtered.sort_by(|a, b| {
            b.created_at
                .cmp(&a.created_at)
                .then(b.updated_at.cmp(&a.updated_at))
                .then(a.id.cmp(&b.id))
        }),
        2 => filtered.sort_by(|a, b| {
            a.platform
                .to_lowercase()
                .cmp(&b.platform.to_lowercase())
                .then(a.label.to_lowercase().cmp(&b.label.to_lowercase()))
                .then(b.updated_at.cmp(&a.updated_at))
                .then(a.id.cmp(&b.id))
        }),
        3 => filtered.sort_by(|a, b| {
            a.label
                .to_lowercase()
                .cmp(&b.label.to_lowercase())
                .then(a.platform.to_lowercase().cmp(&b.platform.to_lowercase()))
                .then(b.updated_at.cmp(&a.updated_at))
                .then(a.id.cmp(&b.id))
        }),
        _ => filtered.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then(a.id.cmp(&b.id))),
    }
    filtered
}

pub(crate) fn meta_text(
    items: &[VaultItem],
    filtered_len: usize,
    query: &str,
    has_error: bool,
) -> String {
    if has_error {
        return "读取失败".into();
    }
    if !query.trim().is_empty() {
        return format!("匹配 {filtered_len} 把 / 共 {} 把", items.len());
    }
    let platforms: HashSet<String> = items
        .iter()
        .map(|i| i.platform.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    format!("{} 把 · {} 个平台", items.len(), platforms.len())
}

pub(super) fn channel_display_name(channels: &[ChannelView], id: &str) -> String {
    channels
        .iter()
        .find(|c| c.id == id)
        .map(|c| c.name.clone())
        .unwrap_or_else(|| id.to_string())
}

const PLATFORM_PRESETS: &[&str] = &[
    "4SAPI",
    "Hapi",
    "OpenCode Go",
    "DeepSeek",
    "MiniMax",
    "OpenAI",
    "Anthropic",
    "Gemini",
];

pub(super) fn editor_form<'a>(t: Tokens, u: f32, f: &'a VaultFormState) -> Element<'a, Msg> {
    let editing = f.editing.is_some();
    let field = |label_text: &'a str, placeholder: &'a str, value: &'a str, msg: fn(String) -> Msg| {
        row![
            text(label_text).size(body_px(10.5, u)).color(t.tx3),
            text_input(placeholder, value)
                .on_input(msg)
                .on_submit(Msg::VaultSave)
                .width(Length::Fill)
                .style(theme::input_style(t)),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
    };
    let mut presets = row![text("常用平台").size(body_px(10.0, u)).color(t.tx4)].spacing(4);
    for p in PLATFORM_PRESETS.iter().take(4) {
        presets = presets.push(
            button(text(*p).size(body_px(10.0, u)))
                .on_press(Msg::VaultPlatform((*p).into()))
                .style(theme::btn_tone(
                    t,
                    if f.platform.eq_ignore_ascii_case(p) {
                        theme::BtnTone::Chip(true)
                    } else {
                        theme::BtnTone::Quiet
                    },
                ))
                .padding([2, 6]),
        );
    }
    let mut presets2 = row![].spacing(4);
    for p in PLATFORM_PRESETS.iter().skip(4) {
        presets2 = presets2.push(
            button(text(*p).size(body_px(10.0, u)))
                .on_press(Msg::VaultPlatform((*p).into()))
                .style(theme::btn_tone(
                    t,
                    if f.platform.eq_ignore_ascii_case(p) {
                        theme::BtnTone::Chip(true)
                    } else {
                        theme::BtnTone::Quiet
                    },
                ))
                .padding([2, 6]),
        );
    }
    let form = column![
        row![
            semibold(if editing { "编辑密钥" } else { "新增密钥" }, body_px(12.5, u)).color(t.tx),
            Space::with_width(Length::Fill),
            button(text("取消").size(body_px(10.5, u)))
                .on_press(Msg::VaultEdit(None))
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([2, 8]),
        ]
        .align_y(Alignment::Center),
        presets,
        presets2,
        row![
            field("平台", "如 4SAPI", &f.platform, Msg::VaultPlatform),
            field("分组/标签", "如 主账号", &f.label, Msg::VaultLabel),
        ]
        .spacing(6),
        field("账号/备注", "可选", &f.note, Msg::VaultNote),
        row![
            field("API 端点", "https://...", &f.api_endpoint, Msg::VaultApi),
            field("官网", "https://...", &f.website, Msg::VaultWebsite),
        ]
        .spacing(6),
        row![
            text_input(
                if editing { "留空 = 不修改密钥" } else { "密钥（新建必填）" },
                &f.key,
            )
            .on_input(Msg::VaultKey)
            .on_submit(Msg::VaultSave)
            .secure(true)
            .width(Length::Fill)
            .style(theme::input_style(t)),
            button(
                text(if f.saving_rev.is_some() {
                    "保存中…"
                } else if editing {
                    "保存修改"
                } else {
                    "新建条目"
                })
                .size(body_px(11.0, u)),
            )
            .on_press_maybe(f.saving_rev.is_none().then_some(Msg::VaultSave))
            .style(theme::btn_tone(t, theme::BtnTone::Accent))
            .padding([4, 10]),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    ]
    .spacing(6);
    container(form)
        .padding([10, 12])
        .width(Length::Fill)
        .style(move |_| card_style(t))
        .into()
}
