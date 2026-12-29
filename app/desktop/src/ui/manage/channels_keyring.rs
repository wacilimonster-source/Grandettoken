//! 渠道管理页子模块：凭据管理器密钥输入、回显、复制、清除与密钥箱引用选择器。

use iced::widget::{button, column, container, row, text_input};
use iced::{Alignment, Border, Element, Length};
use tokenscope_core::fetch::ChannelView;
use tokenscope_core::store::VaultItem;

use crate::theme::{self, body_px, text_btn, txt as text, Tokens};
use crate::ui::detail::expiry_qoder;
use crate::ui::manage::channels::ChannelFormState;
use crate::Msg;

/// Qoder / Qoder 国内版网页会话快捷条（常驻在卡片 head 下方，对齐 `app-channel-cards.js:117-128`）。
pub(super) fn qoder_quick_bar<'a>(
    t: Tokens,
    u: f32,
    c: &'a ChannelView,
    logging: bool,
) -> Element<'a, Msg> {
    let notice = expiry_qoder::qoder_notice(c);
    let login_label = if logging { "登录中…" } else { notice.button };
    container(
        row![
            text(notice.text)
                .size(body_px(10.5, u))
                .color(if notice.fresh { t.ok } else { t.tx3 })
                .width(Length::Fill),
            button(text(login_label).size(body_px(10.0, u)))
                .on_press_maybe((!logging).then(|| Msg::ChannelWebLogin(c.id.clone())))
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([2, 8]),
            button(text("切换账号").size(body_px(10.0, u)))
                .on_press_maybe((!logging).then(|| Msg::ChannelWebSwitch(c.id.clone())))
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([2, 8]),
        ]
        .spacing(5)
        .align_y(Alignment::Center),
    )
    .padding([5, 8])
    .width(Length::Fill)
    .style(move |_| container::Style {
        background: Some(t.bg3.into()),
        border: Border {
            color: t.line,
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    })
    .into()
}

/// 网页登录渠道控件（WorkBuddy / 豆包）：登录按钮 + 自救粘贴密钥 + 仅已登录显示清除登录。
pub(super) fn web_auth_controls<'a>(
    t: Tokens,
    u: f32,
    c: &'a ChannelView,
    form: &'a ChannelFormState,
) -> Element<'a, Msg> {
    let logging = form.web_logging.contains(&c.id);
    let login_label = if logging {
        "登录中…"
    } else if c.id == "doubao" {
        if c.has_key { "重新登录豆包账号" } else { "登录豆包账号" }
    } else if c.has_key {
        "重新登录 WorkBuddy 账号"
    } else {
        "登录 WorkBuddy 账号"
    };
    let draft = form.key_drafts.get(&c.id).map(String::as_str).unwrap_or("");
    let ph = if c.has_key {
        "也可粘贴访问密钥 · 留空则不修改"
    } else {
        "或粘贴访问密钥(登录窗口不通时自救)"
    };
    let cid_in = c.id.clone();
    let confirm = form.delete_confirm.as_deref() == Some(c.id.as_str());
    let mut rescue = row![
        text_input(ph, draft)
            .on_input(move |v| Msg::ChannelKeyDraft(cid_in.clone(), v))
            .on_submit(Msg::SaveChannelKey(c.id.clone()))
            .secure(true)
            .width(Length::Fill)
            .style(theme::input_style(t)),
        button(text("保存").size(body_px(10.5, u)))
            .on_press(Msg::SaveChannelKey(c.id.clone()))
            .style(theme::btn_tone(t, theme::BtnTone::Quiet))
            .padding([4, 9]),
    ]
    .spacing(5)
    .align_y(Alignment::Center);
    if c.has_key {
        rescue = rescue.push(
            button(text(if confirm { "确认清除" } else { "清除登录" }).size(body_px(10.5, u)))
                .on_press(Msg::DeleteChannelKey(c.id.clone()))
                .style(theme::btn_tone(t, theme::BtnTone::Danger))
                .padding([4, 9]),
        );
        if confirm {
            rescue = rescue.push(
                button(text("取消").size(body_px(10.5, u)))
                    .on_press(Msg::CancelDeleteChannelKey)
                    .style(text_btn(t))
                    .padding([4, 6]),
            );
        }
    }
    column![
        row![
            button(text(login_label).size(body_px(11.0, u)))
                .on_press_maybe((!logging).then(|| Msg::ChannelWebLogin(c.id.clone())))
                .style(theme::btn_tone(t, theme::BtnTone::Accent))
                .padding([4, 10]),
        ]
        .spacing(5)
        .align_y(Alignment::Center),
        rescue,
    ]
    .spacing(6)
    .into()
}

#[allow(clippy::too_many_arguments)]
pub(super) fn keyring_controls<'a>(
    t: Tokens,
    u: f32,
    c: &'a ChannelView,
    form: &'a ChannelFormState,
    vault_items: &'a [VaultItem],
    vault_default_channels: &'a std::collections::HashMap<String, String>,
    hint: Option<&'a Result<Option<String>, String>>,
    link: Option<&'a str>,
    link_label: Option<String>,
) -> Element<'a, Msg> {
    let has_saved = hint.is_some_and(|h| matches!(h, Ok(Some(_))));
    let revealed = form.revealed.as_ref().filter(|(id, _)| id == &c.id);
    let confirm = form.delete_confirm.as_deref() == Some(c.id.as_str());
    let mut col = column![].spacing(6);

    if let Some(lbl) = link_label {
        let dangling = lbl.contains("已删除");
        col = col.push(
            container(
                row![
                    text(format!("当前引用：{lbl}"))
                        .size(body_px(11.0, u))
                        .color(if dangling { t.bad } else { t.tx2 })
                        .width(Length::Fill),
                    button(text("更换引用").size(body_px(10.5, u)))
                        .on_press(Msg::ToggleChannelRefPicker(c.id.clone()))
                        .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                        .padding([2, 8]),
                    button(text("解除引用").size(body_px(10.5, u)))
                        .on_press(Msg::ClearChannelKeyRef(c.id.clone()))
                        .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                        .padding([2, 8]),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            )
            .padding([6, 8])
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(t.bg3.into()),
                border: Border {
                    color: if dangling { t.bad } else { t.line },
                    width: 1.0,
                    radius: 6.0.into(),
                },
                ..Default::default()
            }),
        );
    } else {
        let draft_val = form.key_drafts.get(&c.id).map(String::as_str).unwrap_or("");
        let cid = c.id.clone();
        col = col.push(
            row![
                text_input(
                    if c.has_key {
                        "已保存 · 留空则不修改"
                    } else {
                        "粘贴新密钥（写入 Windows 凭据管理器）"
                    },
                    draft_val,
                )
                .on_input(move |v| Msg::ChannelKeyDraft(cid.clone(), v))
                .on_submit(Msg::SaveChannelKey(c.id.clone()))
                .secure(true)
                .width(Length::Fill)
                .style(theme::input_style(t)),
                button(text("保存").size(body_px(11.0, u)))
                    .on_press(Msg::SaveChannelKey(c.id.clone()))
                    .style(theme::btn_tone(t, theme::BtnTone::Accent))
                    .padding([4, 10]),
            ]
            .spacing(5)
            .align_y(Alignment::Center),
        );
    }

    let mut ops = row![].spacing(5).align_y(Alignment::Center);
    if has_saved && link.is_none() {
        ops = ops
            .push(
                button(
                    text(if revealed.is_some() { "收起明文" } else { "显示明文" })
                        .size(body_px(10.5, u)),
                )
                .on_press(Msg::RevealChannelKey(c.id.clone()))
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([3, 8]),
            )
            .push(
                button(text("复制密钥").size(body_px(10.5, u)))
                    .on_press(Msg::CopyChannelKey(c.id.clone()))
                    .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                    .padding([3, 8]),
            )
            .push(
                button(
                    text(if confirm { "确认清除" } else { "清除密钥" }).size(body_px(10.5, u)),
                )
                .on_press(Msg::DeleteChannelKey(c.id.clone()))
                .style(theme::btn_tone(
                    t,
                    if confirm {
                        theme::BtnTone::Danger
                    } else {
                        theme::BtnTone::Quiet
                    },
                ))
                .padding([3, 8]),
            );
        if confirm {
            ops = ops.push(
                button(text("取消").size(body_px(10.5, u)))
                    .on_press(Msg::CancelDeleteChannelKey)
                    .style(text_btn(t))
                    .padding([3, 6]),
            );
        }
    }
    if link.is_none() {
        ops = ops.push(
            button(text("引用密钥箱…").size(body_px(10.5, u)))
                .on_press(Msg::ToggleChannelRefPicker(c.id.clone()))
                .style(text_btn(t))
                .padding([3, 6]),
        );
        col = col.push(ops);
    }

    if let Some((_, key)) = revealed {
        col = col.push(
            container(
                row![
                    text("明文 8 秒后自动隐藏：")
                        .size(body_px(10.5, u))
                        .color(t.tx3),
                    text(key.as_str()).size(body_px(11.0, u)).color(t.warn),
                ]
                .spacing(4),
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

    if form.ref_picker.as_deref() == Some(c.id.as_str()) {
        // 过滤渠道只读默认投影条目，避免引用到自身或只读镜像。
        let eligible: Vec<&VaultItem> = vault_items
            .iter()
            .filter(|v| !vault_default_channels.contains_key(&v.id))
            .collect();
        let mut picks = column![text("选择密钥箱条目：").size(body_px(10.5, u)).color(t.tx3)]
            .spacing(4);
        if eligible.is_empty() {
            picks = picks.push(
                text("密钥箱里还没有可引用的自建密钥")
                    .size(body_px(10.5, u))
                    .color(t.tx4),
            );
        } else {
            picks = picks.push(super::helpers::pick_grid_2(t, u, &eligible, |item| {
                (
                    format!("{} / {}", item.platform, item.label),
                    link == Some(item.id.as_str()),
                    Msg::SetChannelKeyRef {
                        channel: c.id.clone(),
                        vault: item.id.clone(),
                    },
                    None,
                )
            }));
        }
        col = col.push(picks);
    }
    col.into()
}
