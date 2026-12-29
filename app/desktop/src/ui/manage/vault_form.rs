//! 密钥箱子模块：新增与编辑密钥表单（含平台预设自动填端点与折叠模型探测设置）、搜索筛选与排序。

use std::collections::HashSet;

use iced::widget::{button, column, container, row, text_input, Space};
use iced::{Alignment, Border, Element, Length};
use tokenscope_core::fetch::ChannelView;
use tokenscope_core::gateway_proto::sources::{
    AGENT_PLATFORM_DEFAULT_BASE_URL, GEMINI_AISTUDIO_OPENAI_BASE_URL,
};
use tokenscope_core::providers::Kind;
use tokenscope_core::store::VaultItem;

use crate::theme::{self, body_px, card_style, semibold, text_btn, txt as text, Tokens};
use crate::ui::manage::vault::VaultFormState;
use crate::vault_models_state::VaultModelsState;
use crate::Msg;

pub(crate) struct PlatformPreset {
    pub name: &'static str,
    pub api_endpoint: &'static str,
    pub website: &'static str,
    pub api_kind: &'static str,
}

pub(crate) const PLATFORM_PRESETS: &[PlatformPreset] = &[
    PlatformPreset {
        name: "4SAPI",
        api_endpoint: "https://4sapi.com/v1",
        website: "https://4sapi.com",
        api_kind: "",
    },
    PlatformPreset {
        name: "Hapi",
        api_endpoint: "https://ai.yuchuantest.com/v1",
        website: "https://ai.yuchuantest.com",
        api_kind: "",
    },
    PlatformPreset {
        name: "OpenCode Go",
        api_endpoint: "https://opencode.ai/inference/go/openai/v1",
        website: "https://opencode.ai",
        api_kind: "",
    },
    PlatformPreset {
        name: "DeepSeek",
        api_endpoint: "https://api.deepseek.com/v1",
        website: "https://platform.deepseek.com",
        api_kind: "",
    },
    PlatformPreset {
        name: "OpenRouter",
        api_endpoint: "https://openrouter.ai/api/v1",
        website: "https://openrouter.ai",
        api_kind: "",
    },
    PlatformPreset {
        name: "硅基流动",
        api_endpoint: "https://api.siliconflow.cn/v1",
        website: "https://cloud.siliconflow.cn",
        api_kind: "",
    },
    PlatformPreset {
        name: "OpenAI",
        api_endpoint: "https://api.openai.com/v1",
        website: "https://platform.openai.com",
        api_kind: "",
    },
    PlatformPreset {
        name: "Gemini AI Studio",
        api_endpoint: GEMINI_AISTUDIO_OPENAI_BASE_URL,
        website: "https://aistudio.google.com",
        api_kind: "gemini_aistudio",
    },
    PlatformPreset {
        name: "Agent Platform",
        api_endpoint: AGENT_PLATFORM_DEFAULT_BASE_URL,
        website: "https://console.cloud.google.com/vertex-ai",
        api_kind: "agent_platform",
    },
    PlatformPreset {
        name: "书生端砚",
        api_endpoint: "https://discovery-api.intern-ai.org.cn/v1",
        website: "https://internlm.intern-ai.org.cn",
        api_kind: "",
    },
];

pub(crate) fn find_platform_preset(name: &str) -> Option<&'static PlatformPreset> {
    PLATFORM_PRESETS
        .iter()
        .find(|p| p.name.eq_ignore_ascii_case(name.trim()))
}

pub(crate) fn item_matches(item: &VaultItem, q: &str) -> bool {
    q.is_empty()
        || item.platform.to_lowercase().contains(q)
        || item.label.to_lowercase().contains(q)
        || item.note.to_lowercase().contains(q)
        || item.hint.to_lowercase().contains(q)
        || item.api_endpoint.to_lowercase().contains(q)
        || item.website.to_lowercase().contains(q)
        || item.manual_models.to_lowercase().contains(q)
}

pub(crate) fn item_matches_with_models(
    item: &VaultItem,
    q: &str,
    vm: &VaultModelsState,
) -> bool {
    item_matches(item, q) || vm.matching_model_count(&item.id, q) > 0
}

pub(crate) fn sort_items<'a>(
    items: &'a [VaultItem],
    q: &str,
    sort: u8,
    vm: &VaultModelsState,
) -> Vec<&'a VaultItem> {
    let mut filtered: Vec<&VaultItem> = items
        .iter()
        .filter(|i| item_matches_with_models(i, q, vm))
        .collect();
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

    let mut primary_presets = row![text("常用").size(body_px(10.0, u)).color(t.tx4)]
        .spacing(4)
        .align_y(Alignment::Center);
    for p in &PLATFORM_PRESETS[..5] {
        primary_presets = primary_presets.push(
            button(text(p.name).size(body_px(10.0, u)))
                .on_press(Msg::VaultPickPreset(p.name.into()))
                .style(theme::btn_tone(
                    t,
                    if f.platform.eq_ignore_ascii_case(p.name) {
                        theme::BtnTone::Chip(true)
                    } else {
                        theme::BtnTone::Quiet
                    },
                ))
                .padding([2, 6]),
        );
    }
    primary_presets = primary_presets.push(
        button(
            text(if f.more_presets_open {
                "收起预设 ▴"
            } else {
                "更多预设 ▾"
            })
            .size(body_px(10.0, u)),
        )
        .on_press(Msg::Manage(
            crate::ui::manage::ManageUiMsg::VaultToggleMorePresets,
        ))
        .style(text_btn(t))
        .padding([2, 5]),
    );

    let mut form = column![
        row![
            semibold(if editing { "编辑密钥" } else { "新增密钥" }, body_px(12.5, u)).color(t.tx),
            Space::with_width(Length::Fill),
            button(text("取消").size(body_px(10.5, u)))
                .on_press(Msg::VaultEdit(None))
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([2, 8]),
        ]
        .align_y(Alignment::Center),
        primary_presets,
    ]
    .spacing(6);

    if f.more_presets_open {
        let mut extra_row = row![].spacing(4).align_y(Alignment::Center);
        for p in &PLATFORM_PRESETS[5..] {
            extra_row = extra_row.push(
                button(text(p.name).size(body_px(10.0, u)))
                    .on_press(Msg::VaultPickPreset(p.name.into()))
                    .style(theme::btn_tone(
                        t,
                        if f.platform.eq_ignore_ascii_case(p.name) {
                            theme::BtnTone::Chip(true)
                        } else {
                            theme::BtnTone::Quiet
                        },
                    ))
                    .padding([2, 6]),
            );
        }
        form = form.push(extra_row);
    }

    form = form
        .push(
            row![
                field("平台 *", "如 4SAPI", &f.platform, Msg::VaultPlatform),
                field("分组 *", "如 主账号", &f.label, Msg::VaultLabel),
            ]
            .spacing(6),
        )
        .push(field("API 端点", "https://.../v1（完整地址便于自动拉模型）", &f.api_endpoint, Msg::VaultApi))
        .push(field("官网", "https://...（可选）", &f.website, Msg::VaultWebsite))
        .push(field("账号/备注", "可选", &f.note, Msg::VaultNote))
        .push(
            button(
                row![
                    text(if f.probe_open { "▾" } else { "▸" })
                        .size(body_px(10.0, u))
                        .color(t.tx3),
                    text("模型探测设置（可选：接入类型 / 手动模型）")
                        .size(body_px(10.5, u))
                        .color(t.tx3),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            )
            .on_press(Msg::VaultToggleProbeSettings)
            .style(text_btn(t))
            .padding([2, 0]),
        );

    if f.probe_open {
        let kind_chip = |label_txt: &'static str, val: &'static str| {
            let on = f.api_kind.eq_ignore_ascii_case(val)
                || (val.is_empty() && f.api_kind.trim().is_empty());
            button(text(label_txt).size(body_px(10.0, u)))
                .on_press(Msg::VaultApiKind(val.into()))
                .style(theme::btn_tone(
                    t,
                    if on {
                        theme::BtnTone::Chip(true)
                    } else {
                        theme::BtnTone::Quiet
                    },
                ))
                .padding([2, 7])
        };
        form = form
            .push(
                row![
                    text("接入类型").size(body_px(10.5, u)).color(t.tx3),
                    kind_chip("自动 (OpenAI 兼容)", ""),
                    kind_chip("Gemini AI Studio", "gemini_aistudio"),
                    kind_chip("Agent Platform", "agent_platform"),
                ]
                .spacing(4)
                .align_y(Alignment::Center),
            )
            .push(field(
                "手动模型",
                "逗号分隔，用于无 /models 的端点",
                &f.manual_models,
                Msg::VaultManualModels,
            ));
    }

    let missing_hint = if f.platform.trim().is_empty() {
        Some("请填写平台名称")
    } else if f.label.trim().is_empty() {
        Some("请填写分组/标签")
    } else if !editing && f.key.trim().is_empty() {
        Some("新建密钥须填写 API Key")
    } else {
        None
    };
    form = form.push(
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
    );
    if let Some(hint_str) = missing_hint {
        form = form.push(text(hint_str).size(body_px(9.5, u)).color(t.tx4));
    }

    container(form)
        .padding([10, 12])
        .width(Length::Fill)
        .style(move |_| card_style(t))
        .into()
}

pub(super) fn delete_confirm_bar<'a>(
    t: Tokens,
    u: f32,
    id: &'a str,
    referrers: &'a [String],
    gw_refs: &'a [String],
    items: &'a [VaultItem],
    channels: &'a [ChannelView],
) -> Element<'a, Msg> {
    let item_name = items
        .iter()
        .find(|x| x.id == id)
        .map(|x| format!("{} · {}", x.platform, x.label))
        .unwrap_or_else(|| id.to_string());
    let has_refs = !referrers.is_empty() || !gw_refs.is_empty();
    let (message, confirm_label, confirm_msg) = if !has_refs {
        (
            format!("确认删除「{item_name}」？删除后密文无法恢复。"),
            "确认删除",
            Msg::VaultDelete(id.to_string()),
        )
    } else {
        let mut parts = Vec::new();
        if !referrers.is_empty() {
            let names: Vec<String> = referrers
                .iter()
                .map(|c| channel_display_name(channels, c))
                .collect();
            parts.push(format!("渠道 {}", names.join("、")));
        }
        if !gw_refs.is_empty() {
            parts.push(format!("本地网关 {}", gw_refs.join("、")));
        }
        (
            format!("「{item_name}」正被 {} 使用，强删将断开引用并下架对应网关渠道。", parts.join(" 与 ")),
            "仍然删除",
            Msg::VaultDeleteForce,
        )
    };
    let tone = if has_refs { t.warn } else { t.bad };
    let bg = if has_refs { t.warn_bg } else { t.bad_bg };
    container(
        row![
            text(message).size(body_px(11.0, u)).color(tone).width(Length::Fill),
            button(text(confirm_label).size(body_px(10.5, u)))
                .on_press(confirm_msg)
                .style(theme::btn_tone(t, theme::BtnTone::Danger))
                .padding([3, 8]),
            button(text("取消").size(body_px(10.5, u)))
                .on_press(Msg::VaultCancelDelete)
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([3, 6]),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .padding([7, 10])
    .width(Length::Fill)
    .style(move |_| container::Style {
        background: Some(bg.into()),
        border: Border { color: tone, width: 1.0, radius: 8.0.into() },
        ..Default::default()
    })
    .into()
}

/// 从内存中的监控渠道快照只读提取该密钥关联渠道的实时余量摘要（零额外网络请求）。
pub(super) fn linked_channel_badge(
    item_id: &str,
    form: &VaultFormState,
    channels: &[ChannelView],
) -> Option<(String, bool)> {
    let ch_id = form
        .default_channels
        .get(item_id)
        .map(String::as_str)
        .or_else(|| {
            form.referrers
                .get(item_id)
                .and_then(|v| v.first())
                .map(String::as_str)
        })?;
    let c = channels.iter().find(|x| x.id == ch_id)?;
    if !c.has_key || c.hidden {
        return None;
    }
    if !c.valid && c.remaining.is_none() && c.windows.is_empty() {
        return Some(("取数异常".into(), true));
    }
    let label = match c.kind {
        Kind::Amount => c
            .remaining
            .map(|r| format!("剩 {}", crate::ui::fmt::money(Some(r), &c.unit))),
        Kind::Points => c
            .remaining
            .map(|r| format!("剩 {:.0} 分", r)),
        Kind::Percent => c
            .windows
            .first()
            .map(|w| format!("剩 {:.0}%", w.remain_percent.clamp(0.0, 100.0))),
    }?;
    Some((label, !c.valid))
}
