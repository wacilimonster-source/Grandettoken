//! 手机同步页子卡片：未建组引导卡、参与同步渠道卡（!hidden && !auto_hidden）与自定义渠道标签卡。

use iced::widget::{button, column, container, row, text_input};
use iced::{Alignment, Element, Length};
use tokenscope_core::config::Config;
use tokenscope_core::fetch::ChannelView;

use crate::handlers::sync_admin::{is_sync_channel_selected, sync_eligible_channel};
use crate::sync_state::SyncUiState;
use crate::theme::{self, body_px, card_style, semibold, txt as text, Tokens};
use crate::Msg;

fn card<'a>(t: Tokens, body: impl Into<Element<'a, Msg>>) -> Element<'a, Msg> {
    container(body.into())
        .padding([10, 12])
        .width(Length::Fill)
        .style(move |_| card_style(t))
        .into()
}

pub(super) fn setup_card<'a>(
    t: Tokens,
    u: f32,
    st: &'a SyncUiState,
    has_github: bool,
) -> Element<'a, Msg> {
    card(
        t,
        column![
            semibold("开始使用手机同步", body_px(12.5, u)).color(t.tx),
            text("先完成下方 GitHub 授权（仅申请 gist 权限），再创建新同步组或粘贴另一台设备的同步码加入。")
                .size(body_px(10.5, u))
                .color(t.tx3),
            row![
                button(
                    text(if st.busy {
                        "处理中…"
                    } else if st.create_confirm {
                        "仍要新建"
                    } else {
                        "建新组并生成同步码"
                    })
                    .size(body_px(11.0, u)),
                )
                .on_press_maybe((has_github && !st.busy).then_some(Msg::SyncCreateGroup))
                .style(theme::btn_tone(t, theme::BtnTone::Accent))
                .padding([4, 10]),
                button(text("找回旧同步组").size(body_px(10.5, u)))
                    .on_press(Msg::SyncOpenRecovery)
                    .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                    .padding([4, 8]),
            ]
            .spacing(6),
            row![
                text_input("粘贴 GT1.… 同步码加入", &st.join_code)
                    .on_input(Msg::SyncJoinCode)
                    .on_submit_maybe((has_github && !st.busy).then_some(Msg::SyncJoin))
                    .width(Length::Fill)
                    .style(theme::input_style(t)),
                button(text("加入").size(body_px(11.0, u)))
                    .on_press_maybe((has_github && !st.busy).then_some(Msg::SyncJoin))
                    .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                    .padding([4, 9]),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        ]
        .spacing(6),
    )
}

pub(super) fn channels_and_labels_cards<'a>(
    t: Tokens,
    u: f32,
    st: &'a SyncUiState,
    cfg: &'a Config,
    channels: &'a [ChannelView],
) -> Vec<Element<'a, Msg>> {
    let mut out = Vec::new();
    let mut picks = column![
        semibold("参与同步的渠道", body_px(12.0, u)).color(t.tx),
        text("至少保留 1 个渠道（留空 = 同步全部可见渠道）")
            .size(body_px(10.0, u))
            .color(t.tx4),
    ]
    .spacing(4);
    let visible: Vec<_> = channels.iter().filter(|c| sync_eligible_channel(c)).collect();
    picks = picks.push(super::helpers::pick_grid_2(t, u, &visible, |c| {
        let on = is_sync_channel_selected(&c.id, &cfg.sync_channels);
        (
            format!("{} {}", if on { "✓" } else { "○" }, c.name),
            on,
            Msg::SyncToggleChannel(c.id.clone()),
            None,
        )
    }));
    out.push(card(t, picks));

    let customs: Vec<_> = channels
        .iter()
        .filter(|c| c.id.starts_with("custom-"))
        .collect();
    if !customs.is_empty() {
        let mut labels = column![
            semibold("自定义渠道同步标签", body_px(12.0, u)).color(t.tx),
            text("多台电脑使用同一标签时，手机端会自动合并展示")
                .size(body_px(10.0, u))
                .color(t.tx4),
        ]
        .spacing(4);
        for c in customs {
            let draft = st.labels.get(&c.id).map(String::as_str).unwrap_or("");
            let id = c.id.clone();
            labels = labels.push(
                row![
                    text(c.name.as_str())
                        .size(body_px(11.0, u))
                        .color(t.tx2)
                        .width(Length::Fixed(104.0)),
                    text_input("如 my-relay", draft)
                        .on_input(move |v| Msg::SyncLabelDraft(id.clone(), v))
                        .on_submit(Msg::SyncSaveLabel(c.id.clone()))
                        .width(Length::Fill)
                        .style(theme::input_style(t)),
                    button(text("保存").size(body_px(10.0, u)))
                        .on_press(Msg::SyncSaveLabel(c.id.clone()))
                        .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                        .padding([2, 7]),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            );
        }
        out.push(card(t, labels));
    }
    out
}
