//! 手机同步页子卡片：GitHub Device Flow 授权卡（防重入 + 断开确认含取消与后果）与「更多选项」（核对旧码、换码、找回入口、忘记确认含取消与后果）。

use iced::widget::{button, column, container, row, text_input, Space};
use iced::{Alignment, Border, Element, Length};

use crate::sync_state::SyncUiState;
use crate::theme::{self, body_px, card_style, semibold, text_btn, txt as text, Tokens};
use crate::Msg;

fn card<'a>(t: Tokens, body: impl Into<Element<'a, Msg>>) -> Element<'a, Msg> {
    container(body.into())
        .padding([10, 12])
        .width(Length::Fill)
        .style(move |_| card_style(t))
        .into()
}

pub(super) fn github_auth_card<'a>(
    t: Tokens,
    u: f32,
    st: &'a SyncUiState,
    p: Option<&'a tokenscope_runtime::sync_flow::SyncPreview>,
) -> Element<'a, Msg> {
    let login = p.and_then(|p| p.github_login.as_deref());
    let start_label = if st.oauth_busy {
        "正在连接…"
    } else if st.oauth.is_some() {
        "重新发起"
    } else if login.is_some() {
        "重新授权"
    } else {
        "开始授权"
    };
    let mut auth = column![
        row![
            semibold("GitHub 授权", body_px(12.0, u)).color(t.tx),
            Space::with_width(Length::Fill),
            text(
                login
                    .map(|l| format!("已登录 {l}"))
                    .unwrap_or_else(|| "尚未授权".into()),
            )
            .size(body_px(10.5, u))
            .color(if login.is_some() { t.ok } else { t.tx3 }),
        ]
        .align_y(Alignment::Center),
        row![
            button(text(start_label).size(body_px(10.5, u)))
                .on_press_maybe((!st.oauth_busy).then_some(Msg::SyncOauthStart))
                .style(theme::btn_tone(
                    t,
                    if login.is_none() {
                        theme::BtnTone::Accent
                    } else {
                        theme::BtnTone::Quiet
                    },
                ))
                .padding([3, 9]),
            if login.is_some() && !st.disconnect_confirm {
                Element::from(
                    button(text("断开授权").size(body_px(10.5, u)))
                        .on_press(Msg::SyncDisconnectGithub)
                        .style(theme::btn_tone(t, theme::BtnTone::Danger))
                        .padding([3, 8]),
                )
            } else {
                Element::from(Space::with_width(0))
            },
            Space::with_width(Length::Fill),
            button(text("自定义 Client ID").size(body_px(10.0, u)))
                .on_press(Msg::SyncToggleClientId)
                .style(text_btn(t))
                .padding([2, 4]),
        ]
        .spacing(5)
        .align_y(Alignment::Center),
    ]
    .spacing(6);

    if st.disconnect_confirm {
        auth = auth.push(
            container(
                row![
                    text("断开后本机停止发布；手机仍可用同步码匿名读取。重新授权即可恢复。")
                        .size(body_px(10.0, u))
                        .color(t.warn)
                        .width(Length::Fill),
                    button(text("确认断开").size(body_px(10.0, u)))
                        .on_press(Msg::SyncDisconnectGithub)
                        .style(theme::btn_tone(t, theme::BtnTone::Danger))
                        .padding([3, 8]),
                    button(text("取消").size(body_px(10.0, u)))
                        .on_press(Msg::SyncCancelDisconnect)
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

    if let Some(oauth) = &st.oauth {
        auth = auth.push(
            container(
                column![
                    text(format!("授权码：{}（正在自动等待授权完成…）", oauth.user_code))
                        .size(body_px(11.5, u))
                        .color(t.warn),
                    row![
                        button(text("复制授权码并打开 GitHub").size(body_px(10.5, u)))
                            .on_press(Msg::SyncCopyOauthAndOpen)
                            .style(theme::btn_tone(t, theme::BtnTone::Accent))
                            .padding([3, 9]),
                        button(text("立即检查").size(body_px(10.5, u)))
                            .on_press_maybe((!st.oauth_busy).then_some(Msg::SyncOauthPoll))
                            .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                            .padding([3, 8]),
                        button(text("取消").size(body_px(10.5, u)))
                            .on_press(Msg::SyncOauthCancel)
                            .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                            .padding([3, 7]),
                    ]
                    .spacing(5),
                ]
                .spacing(5),
            )
            .padding([7, 9])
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

    if st.client_id_open {
        auth = auth.push(
            row![
                text_input("留空使用内置 OAuth Client ID", &st.client_id)
                    .on_input(Msg::SyncClientId)
                    .on_submit(Msg::SyncSaveClientId)
                    .width(Length::Fill)
                    .style(theme::input_style(t)),
                button(text("保存").size(body_px(10.5, u)))
                    .on_press(Msg::SyncSaveClientId)
                    .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                    .padding([3, 8]),
                button(text("GitHub 开发者设置").size(body_px(10.0, u)))
                    .on_press(Msg::OpenUrl("https://github.com/settings/developers".into()))
                    .style(text_btn(t))
                    .padding([2, 4]),
            ]
            .spacing(5)
            .align_y(Alignment::Center),
        );
    }
    card(t, auth)
}

pub(super) fn more_options_card<'a>(
    t: Tokens,
    u: f32,
    st: &'a SyncUiState,
    has_github: bool,
) -> Element<'a, Msg> {
    let mut col = column![
        semibold("核对旧同步码", body_px(11.5, u)).color(t.tx2),
        row![
            text_input("粘贴要核对的 GT1.… 同步码（本地比对，不发网）", &st.compare_code)
                .on_input(Msg::SyncCompareDraft)
                .on_submit(Msg::SyncCompareRun)
                .width(Length::Fill)
                .style(theme::input_style(t)),
            button(text("核对").size(body_px(10.5, u)))
                .on_press(Msg::SyncCompareRun)
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([3, 8]),
        ]
        .spacing(5)
        .align_y(Alignment::Center),
    ]
    .spacing(6);

    if !st.compare_result.is_empty() {
        col = col.push(
            text(st.compare_result.as_str())
                .size(body_px(10.5, u))
                .color(if st.compare_result.starts_with('✓') {
                    t.ok
                } else {
                    t.warn
                }),
        );
    }

    col = col.push(
        row![
            if !st.rotate_confirm {
                Element::from(
                    button(text("重新生成同步码").size(body_px(10.5, u)))
                        .on_press_maybe((has_github && !st.busy).then_some(Msg::SyncRotate))
                        .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                        .padding([3, 8]),
                )
            } else {
                Element::from(Space::with_width(0))
            },
            if st.forget_confirm.is_none() {
                Element::from(
                    button(text("忘记本机同步组").size(body_px(10.5, u)))
                        .on_press(Msg::SyncForget)
                        .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                        .padding([3, 8]),
                )
            } else {
                Element::from(Space::with_width(0))
            },
        ]
        .spacing(5)
        .align_y(Alignment::Center),
    );

    if st.rotate_confirm {
        col = col.push(
            container(
                row![
                    text("重新生成后旧同步码立即失效，已配对手机需要重新扫码。")
                        .size(body_px(10.0, u))
                        .color(t.warn)
                        .width(Length::Fill),
                    button(text("确认重新生成").size(body_px(10.0, u)))
                        .on_press_maybe((has_github && !st.busy).then_some(Msg::SyncRotate))
                        .style(theme::btn_tone(t, theme::BtnTone::Danger))
                        .padding([3, 8]),
                    button(text("取消").size(body_px(10.0, u)))
                        .on_press(Msg::SyncCancelRotate)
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

    if st.forget_confirm.is_some() {
        col = col.push(
            container(
                row![
                    text("退出会删除本机主密钥和发布状态；GitHub 上的密文不会自动删除。")
                        .size(body_px(10.0, u))
                        .color(t.bad)
                        .width(Length::Fill),
                    button(text("确认忘记本机同步组").size(body_px(10.0, u)))
                        .on_press(Msg::SyncForget)
                        .style(theme::btn_tone(t, theme::BtnTone::Danger))
                        .padding([3, 8]),
                    button(text("取消").size(body_px(10.0, u)))
                        .on_press(Msg::SyncCancelForget)
                        .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                        .padding([3, 6]),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            )
            .padding([6, 8])
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(t.bad_bg.into()),
                border: Border {
                    color: t.bad,
                    width: 1.0,
                    radius: 7.0.into(),
                },
                ..Default::default()
            }),
        );
    }

    card(t, col)
}
