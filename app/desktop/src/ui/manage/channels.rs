//! 渠道管理页（1:1 对齐原版 `app-channel-cards.js`：按 channel_order 排序 + Qoder 快捷条 + 状态点 + 独立密钥草稿 + Google Cloud/签到/积分记录）。

use std::collections::{HashMap, HashSet};

use iced::widget::{button, column, container, row, Space};
use iced::{Alignment, Element, Length};
use tokenscope_core::config::Config;
use tokenscope_core::fetch::{ChannelView, ProbeReport};
use tokenscope_core::grants::Grant;
use tokenscope_core::store::VaultItem;
use tokenscope_core::view::HomeView;

use crate::logos;
use crate::theme::{self, body_px, card_style, px, text_btn, txt as text, Tokens};
use crate::ui::manage::channels_custom::custom_box;
use crate::ui::manage::channels_extra::{antigravity_card, claim_section};
use crate::ui::manage::channels_keyring::{keyring_controls, qoder_quick_bar, web_auth_controls};
use crate::ui::manage::channels_order::{
    embedded_checkin_row, full_order_ids, grant_section, is_ag_id, management_order_ids,
    probe_result_text, subtitle_of,
};
use crate::ui::widgets::{dot, DotKind};
use crate::Msg;

#[derive(Debug, Clone, Default)]
pub struct ChannelFormState {
    pub open_cards: HashSet<String>,
    pub custom_box_open: bool,
    pub editing_key_id: Option<String>,
    pub key_drafts: HashMap<String, String>,
    pub web_logging: HashSet<String>,
    pub key_hints: Vec<(String, Result<Option<String>, String>)>,
    pub key_links: Vec<(String, String)>,
    pub revealed: Option<(String, String)>,
    pub reveal_until: Option<std::time::Instant>,
    pub reveal_gen: u64,
    pub delete_confirm: Option<String>,
    pub ref_picker: Option<String>,
    pub probes: HashMap<String, Result<ProbeReport, String>>,
    pub probing: HashSet<String>,
    pub claim_amount: HashMap<String, String>,
    pub claim_days: HashMap<String, String>,
    pub claim_date: HashMap<String, String>,
    pub grant_open: HashSet<String>,
    pub grant_logs: HashMap<String, Vec<Grant>>,
    pub grant_loading: HashSet<String>,
    pub custom_editing_id: Option<String>,
    pub custom_adv_open: bool,
    pub custom_name: String,
    pub custom_short: String,
    pub custom_color: String,
    pub custom_url: String,
    pub custom_method: String,
    pub custom_body: String,
    pub custom_path: String,
    pub custom_scale: String,
    pub custom_unit: String,
    pub custom_probe_url: String,
    pub custom_key: String,
    pub custom_probe_only: bool,
    pub custom_testing_rev: Option<u64>,
    pub custom_tested_rev: Option<u64>,
    pub custom_test_report: Option<ProbeReport>,
    pub custom_rev: u64,
    pub custom_saving_rev: Option<u64>,
    pub custom_delete_confirm: Option<String>,
    pub feedback: String,
}

impl ChannelFormState {
    fn hint_of(&self, id: &str) -> Option<&Result<Option<String>, String>> {
        self.key_hints.iter().find(|(x, _)| x == id).map(|(_, h)| h)
    }

    fn link_of(&self, id: &str) -> Option<&str> {
        self.key_links
            .iter()
            .find(|(x, _)| x == id)
            .map(|(_, v)| v.as_str())
    }
}

pub struct ChannelsCtx<'a> {
    pub cfg: &'a Config,
    pub home: Option<&'a HomeView>,
    pub channels: &'a [ChannelView],
    pub form: &'a ChannelFormState,
    pub vault_items: &'a [VaultItem],
    pub vault_default_channels: &'a HashMap<String, String>,
    pub ag_names: &'a HashMap<String, String>,
    pub ag_path: &'a str,
    pub gc_busy: bool,
    pub checkin_busy: Option<&'a str>,
}

fn channel_dot(c: &ChannelView, hidden: bool, home: Option<&HomeView>, cfg: &Config, now: i64) -> DotKind {
    if hidden {
        return DotKind::Off;
    }
    let row = crate::ui::home::row_for(home, cfg, c, now);
    crate::ui::home::cards::dot_kind(c, &row)
}

fn hidden_restore_items(cfg: &Config, channels: &[ChannelView]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut push_unique = |id: String, name: String| {
        if !out.iter().any(|(x, _)| x == &id) {
            out.push((id, name));
        }
    };
    for id in &cfg.hidden_channels {
        if id == "antigravity" {
            push_unique(id.clone(), "Antigravity".into());
        } else if let Some(c) = channels.iter().find(|c| &c.id == id) {
            push_unique(c.id.clone(), c.name.clone());
        }
    }
    for c in channels.iter().filter(|c| c.hidden) {
        push_unique(c.id.clone(), c.name.clone());
    }
    out
}

pub fn view<'a>(t: Tokens, u: f32, ctx: ChannelsCtx<'a>) -> Element<'a, Msg> {
    let now = tokenscope_core::fetch::now_ts();
    let mut col = column![
        text("点卡片展开密钥与额度设置；右侧按钮可隐藏，隐藏后停止取数、快照保留。")
            .size(body_px(11.0, u))
            .color(t.tx3),
    ]
    .spacing(8);

    let hidden_list = hidden_restore_items(ctx.cfg, ctx.channels);
    if !hidden_list.is_empty() {
        let names: Vec<&str> = hidden_list.iter().take(3).map(|(_, n)| n.as_str()).collect();
        let more = if hidden_list.len() > 3 {
            format!(" 等 {} 个", hidden_list.len())
        } else {
            String::new()
        };
        col = col.push(
            container(
                row![
                    text(format!(
                        "已隐藏 {} 个（{}{more}）—— 隐藏期间不取数，历史快照保留",
                        hidden_list.len(),
                        names.join("、")
                    ))
                    .size(body_px(11.5, u))
                    .color(t.warn_text)
                    .width(Length::Fill),
                    button(text("全部恢复").size(body_px(10.5, u)))
                        .on_press(Msg::RestoreAllChannels)
                        .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                        .padding([3, 9]),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding([7, 9])
            .width(Length::Fill)
            // 原版 `.restorebar`：琥珀描边 + 暗琥珀底，与普通卡片区分开。
            .style(move |_| theme::restore_bar_style(t)),
        );
    }

    let full_order = full_order_ids(ctx.cfg, ctx.channels);
    let ag_accounts: Vec<&ChannelView> = full_order
        .iter()
        .filter(|id| is_ag_id(id))
        .filter_map(|id| ctx.channels.iter().find(|c| &c.id == id))
        .collect();
    let slots = management_order_ids(ctx.cfg, ctx.channels);
    let total_slots = slots.len();

    for (idx, slot_id) in slots.iter().enumerate() {
        if slot_id == "antigravity" {
            col = col.push(antigravity_card(
                t,
                u,
                ctx.cfg,
                &ag_accounts,
                idx,
                total_slots,
                ctx.ag_names,
                ctx.ag_path,
                ctx.form.open_cards.contains("__antigravity__"),
                now,
            ));
        } else if let Some(c) = ctx.channels.iter().find(|c| &c.id == slot_id) {
            col = col.push(channel_card(t, u, &ctx, c, idx, total_slots, now));
        }
    }

    col.push(custom_box(t, u, ctx.form)).into()
}

fn channel_card<'a>(
    t: Tokens,
    u: f32,
    ctx: &ChannelsCtx<'a>,
    c: &'a ChannelView,
    idx: usize,
    total_slots: usize,
    now: i64,
) -> Element<'a, Msg> {
    let hidden = c.hidden || ctx.cfg.hidden_channels.contains(&c.id);
    let open = ctx.form.open_cards.contains(&c.id);
    let hint = ctx.form.hint_of(&c.id);
    let link = ctx.form.link_of(&c.id);
    let link_label = link.map(|vid| {
        ctx.vault_items
            .iter()
            .find(|v| v.id == vid)
            .map(|v| format!("{} / {}", v.platform, v.label))
            .unwrap_or_else(|| "引用的条目已删除".into())
    });
    let sub = subtitle_of(c, hidden, hint, link_label.clone());
    let eye_label = if hidden {
        if c.auto_hidden { "显示" } else { "恢复" }
    } else {
        "隐藏"
    };

    let head = row![
        button(
            row![
                logos::channel_logo(
                    t,
                    &c.id,
                    &c.short,
                    &c.name,
                    &c.color,
                    px(28.0, u),
                    c.has_key && !hidden && c.valid,
                ),
                column![
                    row![
                        text(&c.name).size(body_px(12.5, u))
                            .color(if hidden { t.tx3 } else { t.tx }),
                        dot(t, channel_dot(c, hidden, ctx.home, ctx.cfg, now), u),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                    text(sub).size(body_px(11.5, u)).color(t.tx3),
                ]
                .spacing(2)
                .width(Length::Fill),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        )
        .on_press(Msg::ToggleChannelCard(c.id.clone()))
        .style(text_btn(t))
        .padding([3, 2])
        .width(Length::Fill),
        button(text(eye_label).size(body_px(11.0, u)))
            .on_press(Msg::ToggleChannelHidden(c.id.clone()))
            .style(theme::btn_tone(t, theme::BtnTone::Eye(hidden)))
            .padding([4, 9]),
        button(
            text(if open { "▾" } else { "▸" })
                .size(body_px(12.0, u))
                .color(t.tx3),
        )
        .on_press(Msg::ToggleChannelCard(c.id.clone()))
        .style(text_btn(t))
        .padding([3, 6]),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let mut card = column![head].spacing(7);
    let is_qoder = matches!(c.id.as_str(), "qoder" | "qoder-cn");
    let qoder_healthy = is_qoder && crate::ui::detail::expiry_qoder::qoder_notice(c).fresh;
    // Qoder 仅在会话待处理/未登录时在折叠态外露快捷登录条，健康态收进展开区降噪。
    if is_qoder && !qoder_healthy {
        let logging = ctx.form.web_logging.contains(&c.id);
        card = card.push(qoder_quick_bar(t, u, c, logging));
    }
    if open {
        card = card.push(expanded_body(
            t, u, ctx, c, hidden, idx, total_slots, now, hint, link, link_label, qoder_healthy,
        ));
    }
    container(card)
        .padding([8, 12])
        .width(Length::Fill)
        .style(move |_| card_style(t))
        .into()
}

#[allow(clippy::too_many_arguments)]
fn expanded_body<'a>(
    t: Tokens,
    u: f32,
    ctx: &ChannelsCtx<'a>,
    c: &'a ChannelView,
    hidden: bool,
    idx: usize,
    total_slots: usize,
    now: i64,
    hint: Option<&'a Result<Option<String>, String>>,
    link: Option<&'a str>,
    link_label: Option<String>,
    qoder_healthy: bool,
) -> Element<'a, Msg> {
    let form = ctx.form;
    let is_custom = c.id.starts_with("custom-");
    let probing = form.probing.contains(&c.id);
    let can_probe = c.has_key && !hidden && c.id != "google-cloud";

    let mut top_acts = row![].spacing(5).align_y(Alignment::Center);
    if can_probe {
        top_acts = top_acts.push(
            button(text(if probing { "测试中…" } else { "测试连接" }).size(body_px(10.5, u)))
                .on_press_maybe((!probing).then(|| Msg::ChannelProbe(c.id.clone())))
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([3, 8]),
        );
    }
    top_acts = top_acts
        .push(
            button(text("上移 ↑").size(body_px(10.5, u)))
                .on_press_maybe((idx > 0).then(|| Msg::MoveChannel(c.id.clone(), -1)))
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([3, 7]),
        )
        .push(
            button(text("下移 ↓").size(body_px(10.5, u)))
                .on_press_maybe((idx + 1 < total_slots).then(|| Msg::MoveChannel(c.id.clone(), 1)))
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([3, 7]),
        )
        .push(Space::with_width(Length::Fill));

    if is_custom {
        let confirm = form.custom_delete_confirm.as_deref() == Some(c.id.as_str());
        if !confirm {
            top_acts = top_acts.push(
                button(text("编辑").size(body_px(10.5, u)))
                    .on_press(Msg::Manage(
                        crate::ui::manage::ManageUiMsg::CustomEdit(c.id.clone()),
                    ))
                    .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                    .padding([3, 8]),
            );
        }
        top_acts = top_acts.push(
            button(
                text(if confirm { "确认删除渠道" } else { "删除渠道" }).size(body_px(10.5, u)),
            )
            .on_press(Msg::DeleteCustomChannel(c.id.clone()))
            .style(theme::btn_tone(t, theme::BtnTone::Danger))
            .padding([3, 8]),
        );
        if confirm {
            top_acts = top_acts.push(
                button(text("取消").size(body_px(10.5, u)))
                    .on_press(Msg::CancelDeleteCustom)
                    .style(text_btn(t))
                    .padding([3, 6]),
            );
        }
    }

    let mut body = column![
        container(Space::with_height(Length::Fixed(1.0)))
            .width(Length::Fill)
            .height(Length::Fixed(1.0))
            .style(move |_| container::Style {
                background: Some(t.line.into()),
                ..Default::default()
            }),
        top_acts,
    ]
    .spacing(7);

    if qoder_healthy {
        let logging = ctx.form.web_logging.contains(&c.id);
        body = body.push(qoder_quick_bar(t, u, c, logging));
    }

    if c.id == "google-cloud" {
        body = body.push(crate::ui::detail::google_cloud::view(
            t,
            u,
            c,
            ctx.gc_busy,
            now,
        ));
    } else if c.auth_source == "app" {
        let note = if c.id == "workbuddy-ai" {
            format!("只读复用本机登录，自动续期（{}）。", c.auth_label)
        } else {
            format!("由本机客户端自动读取登录态（{}），不写回、不刷新。", c.auth_label)
        };
        body = body.push(text(note).size(body_px(11.0, u)).color(t.tx3));
    } else if c.auth_source == "web" {
        body = body.push(web_auth_controls(t, u, c, form));
    } else {
        body = body.push(keyring_controls(
            t,
            u,
            c,
            form,
            ctx.vault_items,
            ctx.vault_default_channels,
            hint,
            link,
            link_label,
        ));
    }

    if let Some(res) = form.probes.get(&c.id) {
        let (msg, ok) = probe_result_text(res);
        body = body.push(text(msg).size(body_px(10.5, u)).color(if ok { t.ok } else { t.bad }));
    }

    body = body.push(claim_section(t, u, c, ctx.cfg, form));
    if let Some(grants_el) = grant_section(t, u, c, form) {
        body = body.push(grants_el);
    }
    if let Some(ck_el) = embedded_checkin_row(t, u, ctx.cfg, &c.id, ctx.checkin_busy, now) {
        body = body.push(ck_el);
    }
    body.into()
}
