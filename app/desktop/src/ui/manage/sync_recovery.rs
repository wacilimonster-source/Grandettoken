//! 手机同步页独立「找回旧同步组」卡片（支持扫描本机旧组、粘贴 GT1.… 旧码恢复、空态反馈与行内二次确认）。

use iced::widget::{button, column, container, row, text_input, Space};
use iced::{Alignment, Border, Element, Length};

use crate::sync_state::SyncUiState;
use crate::theme::{self, body_px, card_style, semibold, txt as text, Tokens};
use crate::Msg;

pub(crate) fn recovery_card<'a>(
    t: Tokens,
    u: f32,
    st: &'a SyncUiState,
    has_github: bool,
) -> Element<'a, Msg> {
    let can_act = has_github && !st.busy;
    let mut col = column![
        row![
            semibold("找回旧同步组", body_px(12.0, u)).color(t.tx),
            Space::with_width(Length::Fill),
            button(text("扫描本机旧组").size(body_px(10.5, u)))
                .on_press_maybe(can_act.then_some(Msg::SyncRecovery))
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([2, 8]),
            button(text("收起").size(body_px(10.0, u)))
                .on_press(Msg::SyncOpenRecovery)
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([2, 7]),
        ]
        .spacing(5)
        .align_y(Alignment::Center),
        text(if has_github {
            "可从本机留存记录或粘贴旧同步码恢复；恢复后自动发布先暂停，确认状态后再开。"
        } else {
            "请先连接创建旧组时使用的 GitHub 账号，才能扫描或验证恢复旧组。"
        })
        .size(body_px(10.0, u))
        .color(if has_github { t.tx3 } else { t.warn }),
    ]
    .spacing(6);

    if st.recovery_scanned && st.recovery.is_empty() {
        col = col.push(
            text("没有找到可验证的旧组；如有旧同步码，可在下方粘贴恢复。")
                .size(body_px(10.5, u))
                .color(t.tx4),
        );
    }

    for id in &st.recovery {
        let id_prefix: String = id.chars().take(10).collect();
        col = col.push(
            row![
                text(format!("旧组中继 {id_prefix}…"))
                    .size(body_px(10.5, u))
                    .color(t.tx2)
                    .width(Length::Fill),
                button(text("查看").size(body_px(10.0, u)))
                    .on_press_maybe(can_act.then(|| Msg::SyncReadGroup(id.clone())))
                    .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                    .padding([2, 7]),
                button(text("恢复").size(body_px(10.0, u)))
                    .on_press_maybe(can_act.then(|| Msg::SyncAskRestore {
                        gist_id: Some(id.clone()),
                        code: None,
                    }))
                    .style(theme::btn_tone(t, theme::BtnTone::Accent))
                    .padding([2, 7]),
            ]
            .spacing(5)
            .align_y(Alignment::Center),
        );
    }

    // 粘贴旧同步码恢复（GT1.…）
    col = col.push(
        row![
            text_input("粘贴旧同步码（GT1.…）", &st.restore_code)
                .on_input(Msg::SyncRestoreCodeDraft)
                .on_submit_maybe(can_act.then(|| Msg::SyncAskRestore {
                    gist_id: None,
                    code: Some(st.restore_code.clone()),
                }))
                .width(Length::Fill)
                .style(theme::input_style(t)),
            button(text("粘贴恢复").size(body_px(10.5, u)))
                .on_press_maybe(can_act.then(|| Msg::SyncAskRestore {
                    gist_id: None,
                    code: Some(st.restore_code.clone()),
                }))
                .style(theme::btn_tone(t, theme::BtnTone::Accent))
                .padding([3, 9]),
        ]
        .spacing(5)
        .align_y(Alignment::Center),
    );

    if st.restore_confirm.is_some() {
        col = col.push(
            container(
                row![
                    text("恢复后切换到所选旧组，当前组保留；自动发布先暂停，确认发布状态后再开。")
                        .size(body_px(10.0, u))
                        .color(t.warn)
                        .width(Length::Fill),
                    button(text("确认恢复旧组").size(body_px(10.0, u)))
                        .on_press_maybe(can_act.then_some(Msg::SyncConfirmRestore))
                        .style(theme::btn_tone(t, theme::BtnTone::Danger))
                        .padding([3, 8]),
                    button(text("取消").size(body_px(10.0, u)))
                        .on_press(Msg::SyncCancelRestore)
                        .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                        .padding([3, 6]),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            )
            .padding([6, 8])
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(t.warn_bg.into()),
                border: Border {
                    color: t.warn,
                    width: 1.0,
                    radius: 7.0.into(),
                },
                ..Default::default()
            }),
        );
    }

    container(col)
        .padding([10, 12])
        .width(Length::Fill)
        .style(move |_| card_style(t))
        .into()
}
