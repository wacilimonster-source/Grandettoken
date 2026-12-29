//! 手机同步页（对齐原版 `app-sync.js`：keyError不误判未建组、独立找回旧组卡、渠道过滤!hidden&&!auto_hidden且仅已建组显示、按钮按GitHub授权门控、载荷不截断）。

use iced::widget::{button, column, container, image, row, Space};
use iced::{Alignment, Border, Color, ContentFit, Element, Length};
use tokenscope_core::config::Config;

use crate::handlers::sync_admin::sync_error_text;
use crate::sync_state::SyncUiState;
use crate::theme::{self, body_px, card_style, px, semibold, txt as text, Tokens};
use crate::ui::manage::sync_cards::{github_auth_card, more_options_card};
use crate::ui::manage::sync_channels::{channels_and_labels_cards, setup_card};
use crate::ui::manage::sync_recovery::recovery_card;
use crate::ui::widgets::{dot, switch, DotKind};
use crate::Msg;

pub struct SyncCtx<'a> {
    pub state: &'a SyncUiState,
    pub cfg: &'a Config,
    pub channels: &'a [tokenscope_core::fetch::ChannelView],
}

fn card<'a>(t: Tokens, body: impl Into<Element<'a, Msg>>) -> Element<'a, Msg> {
    container(body.into())
        .padding([10, 12])
        .width(Length::Fill)
        .style(move |_| card_style(t))
        .into()
}

fn needs_reauth(error: Option<&str>) -> bool {
    error.is_some_and(|e| {
        e.starts_with(tokenscope_core::sync::error::AUTH)
            || e == "已断开 GitHub 授权"
            || e.contains("401")
            || e.contains("GitHub 授权已失效")
    })
}

fn cooldown_short(at: i64, now: i64) -> Option<String> {
    let left = at - now;
    if left <= 0 {
        return None;
    }
    let mins = (left + 59) / 60;
    Some(if left >= 60 {
        format!("限流至 {mins} 分钟后")
    } else {
        format!("限流至 {left} 秒后")
    })
}

pub fn view<'a>(t: Tokens, u: f32, ctx: SyncCtx<'a>) -> Element<'a, Msg> {
    let st = ctx.state;
    let p = st.preview.as_ref();
    let now = tokenscope_core::fetch::now_ts();
    // 以 cfg.sync_relay_id.is_some() 判定已建组，绝不把 keyError 误判为未建组死锁。
    let configured = ctx.cfg.sync_relay_id.is_some();
    let has_code = p.is_some_and(|p| !p.code.is_empty());
    let has_key = has_code && p.and_then(|p| p.key_error.as_ref()).is_none();
    let reauth = tokenscope_core::sync::profile::github_needs_reauth(ctx.cfg)
        || needs_reauth(p.and_then(|p| p.last_error.as_deref()));
    let has_github = p.and_then(|p| p.github_login.as_deref()).is_some() && !reauth;

    // 1. 顶部状态条
    let (dot_kind, status_word) = if reauth {
        (DotKind::Bad, "需要重新授权")
    } else if !configured {
        (DotKind::Off, "未启用")
    } else if !has_key {
        (DotKind::Warn, "同步码不可用")
    } else if p.and_then(|p| p.last_error.as_ref()).is_some() {
        (DotKind::Bad, "发布失败")
    } else if p.is_some_and(|p| !p.enabled) {
        (DotKind::Warn, "已暂停")
    } else {
        (DotKind::Ok, "已开启")
    };

    let mut meta_parts = Vec::new();
    if let Some(ts) = p.and_then(|p| p.last_upload_at) {
        meta_parts.push(format!("上次上传 {}", crate::ui::fmt::age_text(ts, now)));
    }
    if configured {
        meta_parts.push(if has_key {
            "主密钥在本机".to_string()
        } else {
            "主密钥缺失".to_string()
        });
    }
    if reauth {
        meta_parts.push("GitHub 授权已失效".to_string());
    } else if has_github {
        meta_parts.push("GitHub 已授权".to_string());
    }
    if let Some(cool) = p
        .and_then(|p| p.next_allowed_at)
        .and_then(|at| cooldown_short(at, now))
    {
        meta_parts.push(cool);
    }

    let mut col = column![
        row![
            dot(t, dot_kind, u),
            semibold(status_word, body_px(13.0, u)).color(t.tx),
            Space::with_width(Length::Fill),
            text(meta_parts.join(" · "))
                .size(body_px(10.5, u))
                .color(t.tx3),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
        container(Space::with_height(1))
            .width(Length::Fill)
            .height(Length::Fixed(1.0))
            .style(move |_| container::Style {
                background: Some(t.line.into()),
                ..Default::default()
            }),
    ]
    .spacing(8);

    if !st.note.is_empty() {
        col = col.push(text(&st.note).size(body_px(11.0, u)).color(t.warn));
    }

    // 1.5 状态加载失败卡（带重试）
    if let Some(err) = st.load_error.as_deref() {
        if st.preview.is_none() {
            col = col.push(
                container(
                    row![
                        text(format!("同步设置读取失败（未创建新组）：{err}"))
                            .size(body_px(11.0, u))
                            .color(t.bad)
                            .width(Length::Fill),
                        button(text("重试").size(body_px(10.5, u)))
                            .on_press(Msg::SyncLoad)
                            .style(theme::btn_tone(t, theme::BtnTone::Accent))
                            .padding([3, 9]),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .padding([10, 12])
                .width(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(t.bad_bg.into()),
                    border: Border {
                        color: t.bad,
                        width: 1.0,
                        radius: 9.0.into(),
                    },
                    ..Default::default()
                }),
            );
            return col.into();
        }
    }

    // 2. 错误提示 / 401 重授权卡
    if reauth {
        let keep = p
            .and_then(|p| p.pending_seq)
            .map_or_else(
                || "同步组和已暂存的数据都保留在本机，不会丢失".to_string(),
                |seq| format!("同步组和待发密文（seq {seq}）都保留在本机，不会丢失"),
            );
        col = col.push(
            container(
                column![
                    semibold("GitHub 授权已失效，需要重新授权", body_px(12.0, u)).color(t.bad),
                    text(format!("{keep}；重新授权后点「立即发布」即可继续。"))
                        .size(body_px(10.5, u))
                        .color(t.tx2),
                    button(text("重新授权 GitHub").size(body_px(11.0, u)))
                        .on_press_maybe((!st.oauth_busy).then_some(Msg::SyncOauthStart))
                        .style(theme::btn_tone(t, theme::BtnTone::Accent))
                        .padding([4, 10]),
                ]
                .spacing(5),
            )
            .padding([10, 12])
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(t.bad_bg.into()),
                border: Border {
                    color: t.bad,
                    width: 1.0,
                    radius: 9.0.into(),
                },
                ..Default::default()
            }),
        );
    } else if let Some(err) = p.and_then(|p| p.last_error.as_deref()) {
        col = col.push(
            row![
                text(sync_error_text(err))
                    .size(body_px(11.5, u))
                    .color(t.bad)
                    .width(Length::Fill),
                button(text("重试").size(body_px(10.5, u)))
                    .on_press_maybe((!st.busy && has_github && has_key).then_some(Msg::SyncPublish))
                    .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                    .padding([2, 8]),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        );
    }
    if let Some(err) = p.and_then(|p| p.key_error.as_deref()) {
        col = col.push(
            text(format!("本机同步密钥读取失败（{err}）· 可点「找回旧同步组」恢复"))
                .size(body_px(11.0, u))
                .color(t.bad),
        );
    }

    // 3. 已建组 / 未建组主区域
    if configured {
        let code_shown = if !has_code {
            "无法读取同步码，请重试或找回旧同步组"
        } else if st.code_hidden {
            "GT1.••••••••••••••••••••••••••••••••••••••••••••"
        } else {
            p.map(|p| p.code.as_str()).unwrap_or("")
        };
        let mut code_sec = column![
            semibold("当前同步码", body_px(12.5, u)).color(t.tx2),
            container(text(code_shown).size(body_px(11.5, u)).color(t.tx2))
                .padding([8, 10])
                .width(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(t.bg2.into()),
                    border: Border {
                        color: t.line,
                        width: 1.0,
                        radius: 8.0.into(),
                    },
                    ..Default::default()
                }),
        ]
        .spacing(8);

        if has_code && !st.code_hidden {
            if let Some(handle) = &st.qr_image {
                let qr_box = container(
                    image(handle.clone())
                        .width(Length::Fixed(px(164.0, u)))
                        .height(Length::Fixed(px(164.0, u)))
                        .content_fit(ContentFit::Contain),
                )
                .padding(12)
                .style(|_| container::Style {
                    background: Some(Color::WHITE.into()),
                    border: Border {
                        radius: 10.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                });
                code_sec = code_sec.push(
                    container(qr_box)
                        .width(Length::Fill)
                        .center_x(Length::Fill),
                );
            }
        }

        let copy_msg = p.filter(|p| !p.code.is_empty()).map(|p| Msg::CopyText(p.code.clone()));
        code_sec = code_sec.push(
            row![
                button(semibold("复制同步码", body_px(11.5, u)))
                    .on_press_maybe(copy_msg)
                    .style(theme::btn_tone(t, theme::BtnTone::Accent))
                    .padding([5, 11]),
                button(
                    text(if st.code_hidden { "显示同步码" } else { "隐藏同步码" })
                        .size(body_px(11.5, u)),
                )
                .on_press_maybe(has_code.then_some(Msg::SyncToggleCodeHidden))
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([5, 10]),
                button(
                    text(if st.more_open { "收起选项" } else { "更多选项" })
                        .size(body_px(11.5, u)),
                )
                .on_press(Msg::SyncToggleMore)
                .style(theme::btn_tone(
                    t,
                    if st.more_open {
                        theme::BtnTone::Chip(true)
                    } else {
                        theme::BtnTone::Quiet
                    },
                ))
                .padding([5, 10]),
                button(text("找回旧同步组").size(body_px(11.0, u)))
                    .on_press(Msg::SyncOpenRecovery)
                    .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                    .padding([5, 9]),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        );

        code_sec = code_sec.push(
            text("同步码保存在本机，切换页面或重启后保持不变。它包含解密密钥，请妥善保管。")
                .size(body_px(10.5, u))
                .color(t.tx3),
        );
        if let Some(rid) = ctx.cfg.sync_relay_id.as_deref() {
            let rid_prefix: String = rid.chars().take(10).collect();
            code_sec = code_sec.push(
                text(format!(
                    "中继 {rid_prefix}… · 可与手机设置中的中继辅助核对",
                ))
                .size(body_px(10.5, u))
                .color(t.tx4),
            );
        }
        col = col.push(code_sec);

        if st.more_open {
            col = col.push(more_options_card(t, u, st, has_github));
        }
        if st.recovery_open {
            col = col.push(recovery_card(t, u, st, has_github));
        }

        // 发布控制面板
        let enabled = p.is_some_and(|p| p.enabled);
        let interval_sec = p.map(|p| p.interval_sec).unwrap_or(ctx.cfg.sync_publish_interval_sec);
        let can_publish = has_key && has_github && !st.busy;
        let mut pub_col = column![
            row![
                semibold("发布控制", body_px(12.0, u)).color(t.tx),
                Space::with_width(Length::Fill),
                text("自动发布").size(body_px(11.0, u)).color(t.tx2),
                switch(t, u, enabled, Msg::SyncToggleEnabled(!enabled)),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            row![
                button(text(if st.busy { "发布中…" } else { "立即发布" }).size(body_px(11.0, u)))
                    .on_press_maybe(can_publish.then_some(Msg::SyncPublish))
                    .style(theme::btn_tone(t, theme::BtnTone::Accent))
                    .padding([4, 10]),
                button(text("预览上传内容").size(body_px(10.5, u)))
                    .on_press(Msg::SyncPreviewPayload)
                    .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                    .padding([4, 8]),
                if let Some(rid) = ctx.cfg.sync_relay_id.as_ref() {
                    Element::from(
                        button(text("查看组状态").size(body_px(10.5, u)))
                            .on_press_maybe(has_github.then(|| Msg::SyncReadGroup(rid.clone())))
                            .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                            .padding([4, 8]),
                    )
                } else {
                    Element::from(Space::with_width(0))
                },
            ]
            .spacing(5)
            .align_y(Alignment::Center),
        ]
        .spacing(6);

        let mut int_row = row![text("自动间隔").size(body_px(10.5, u)).color(t.tx3)]
            .spacing(4)
            .align_y(Alignment::Center);
        for (sec, lbl) in [(30, "30秒"), (60, "1分钟"), (300, "5分钟"), (900, "15分钟")] {
            int_row = int_row.push(
                button(text(lbl).size(body_px(10.5, u)))
                    .on_press(Msg::SyncSetIntervalPreset(sec))
                    .style(theme::btn_tone(
                        t,
                        if interval_sec == sec {
                            theme::BtnTone::Chip(true)
                        } else {
                            theme::BtnTone::Quiet
                        },
                    ))
                    .padding([2, 8]),
            );
        }
        pub_col = pub_col.push(int_row);

        // 远程访问链接同步开关与本机探测摘要
        let remote_on = p.map(|p| p.remote_links_enabled).unwrap_or(ctx.cfg.sync_remote_links);
        let mut remote_sec = column![
            row![
                text("同步远程访问链接（ZCode / Antigravity）")
                    .size(body_px(11.0, u))
                    .color(t.tx2),
                Space::with_width(Length::Fill),
                switch(t, u, remote_on, Msg::SyncToggleRemoteLinks(!remote_on)),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            text("经个人同步组加密传输；Antigravity 链接含登录邮箱以自动匹配账号，变更时自动同步。")
                .size(body_px(9.5, u))
                .color(t.tx4),
        ]
        .spacing(4);
        if let Some(links) = p.map(|p| &p.remote_links) {
            if links.is_empty() {
                remote_sec = remote_sec.push(
                    text("本机暂未检测到 ZCode 或 Antigravity 远程访问配置")
                        .size(body_px(10.0, u))
                        .color(t.tx4),
                );
            } else {
                for link in links {
                    let state_text = if link.enabled { "已就绪" } else { "未开启" };
                    let hint = if link.account_hint.is_empty() {
                        format!("{} · {} ({})", link.label, link.host, state_text)
                    } else {
                        format!("{} · {} · {} ({})", link.label, link.host, link.account_hint, state_text)
                    };
                    remote_sec = remote_sec.push(
                        row![
                            text(hint).size(body_px(10.0, u)).color(t.tx2),
                            Space::with_width(Length::Fill),
                            button(text("复制链接").size(body_px(9.5, u)))
                                .on_press(Msg::CopyText(link.url.clone()))
                                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                                .padding([2, 6]),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center),
                    );
                }
            }
        }
        pub_col = pub_col.push(remote_sec);
        if !st.diag_output.is_empty() {
            pub_col = pub_col.push(
                container(
                    column![
                        row![
                            text("载荷 / 组状态输出").size(body_px(10.0, u)).color(t.tx4),
                            Space::with_width(Length::Fill),
                            button(text("复制").size(body_px(10.0, u)))
                                .on_press(Msg::CopyText(st.diag_output.clone()))
                                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                                .padding([2, 7]),
                            button(text("收起").size(body_px(10.0, u)))
                                .on_press(Msg::Manage(
                                    crate::ui::manage::ManageUiMsg::SyncClearDiagOutput,
                                ))
                                .style(theme::text_btn(t))
                                .padding([2, 6]),
                        ]
                        .spacing(4)
                        .align_y(Alignment::Center),
                        text(st.diag_output.as_str())
                            .size(body_px(10.0, u))
                            .color(t.tx3),
                    ]
                    .spacing(4),
                )
                .padding([6, 8])
                .width(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(t.bg3.into()),
                    border: Border {
                        color: t.line,
                        width: 1.0,
                        radius: 6.0.into(),
                    },
                    ..Default::default()
                }),
            );
        }
        col = col.push(card(t, pub_col));
        // 4. GitHub OAuth 授权卡（已建组时置于发布控制下方）
        col = col.push(github_auth_card(t, u, st, p));
    } else {
        // 未建组首次上手：按步骤顺序先连 GitHub（第 1 步），再建组/加入（第 2 步）
        col = col.push(github_auth_card(t, u, st, p));
        col = col.push(setup_card(t, u, st, has_github));
        if st.recovery_open {
            col = col.push(recovery_card(t, u, st, has_github));
        }
    }

    // 5–6. 仅在已建组时展示参与同步渠道与自定义渠道标签（过滤 !hidden && !auto_hidden）
    if configured {
        for elem in channels_and_labels_cards(t, u, st, ctx.cfg, ctx.channels) {
            col = col.push(elem);
        }
    }
    col.into()
}
