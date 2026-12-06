//! 网关「接入设置」子模块：仅 3 个 CLI Agent（Claude Code / Codex / OpenCode）单客户端预览、写入、移除与回滚日志。

use iced::widget::{button, column, container, row, text_input, Space};
use iced::{Alignment, Border, Element, Length};
use tokenscope_core::inject::{ClientState, InjectRecord};

use crate::gateway_state::{GatewayField, GatewayState};
use crate::theme::{self, body_px, semibold, txt as text, Tokens};
use crate::Msg;

use super::gateway::card;

pub(crate) fn is_gateway_cli_client(id: &str) -> bool {
    matches!(id, "claude-code" | "codex" | "opencode")
}

pub(super) fn inject_section<'a>(
    t: Tokens,
    u: f32,
    g: &'a GatewayState,
    states: &'a [ClientState],
    inject_log: &'a [InjectRecord],
    inject_loading: bool,
) -> Element<'a, Msg> {
    let unified = g.unified_models();
    let has_group_alias = g.status.as_ref().is_some_and(|s| {
        s.settings
            .channels
            .iter()
            .any(|ch| ch.alias.eq_ignore_ascii_case("group"))
    });
    let target_model = if !g.test_model.trim().is_empty() {
        g.test_model.trim().to_string()
    } else {
        unified
            .first()
            .map(|(_, alias, m)| format!("{alias}/{m}"))
            .unwrap_or_default()
    };

    let mut col = column![
        row![
            semibold("接入本机 CLI Agent", body_px(12.5, u)).color(t.tx),
            Space::with_width(Length::Fill),
            button(text(if inject_loading { "检测中…" } else { "重新检测" }).size(body_px(10.0, u)))
                .on_press_maybe((!inject_loading).then_some(Msg::GatewayInjectStates))
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([2, 8]),
        ]
        .align_y(Alignment::Center),
        text("仅接入支持 API 配置的 Agent（Claude Code / Codex / OpenCode）；在跑不拒写，按单客户端预览后写入并保留值级快照。")
            .size(body_px(10.0, u))
            .color(t.tx4),
        text_input("选择或输入网关模型 ID（alias/model）", &g.test_model)
            .on_input(|v| Msg::GatewayField(GatewayField::TestModel, v))
            .width(Length::Fill)
            .style(theme::input_style(t)),
    ]
    .spacing(6);

    if !unified.is_empty() {
        for chunk in unified.iter().take(6).collect::<Vec<_>>().chunks(2) {
            let mut mrow = row![].spacing(4);
            for (cid, alias, m) in chunk {
                let full = format!("{alias}/{m}");
                let on = g.test_model == full || g.test_model == *m;
                mrow = mrow.push(
                    button(text(full.clone()).size(body_px(10.0, u)))
                        .on_press(Msg::GatewayPickModel(cid.clone(), full))
                        .style(theme::btn_tone(
                            t,
                            if on {
                                theme::BtnTone::Chip(true)
                            } else {
                                theme::BtnTone::Quiet
                            },
                        ))
                        .padding([2, 6]),
                );
            }
            col = col.push(mrow);
        }
    }

    // 仅展示 3 个网关支持的 CLI Agent
    let cli_states: Vec<&ClientState> = states
        .iter()
        .filter(|s| is_gateway_cli_client(&s.client))
        .collect();
    if cli_states.is_empty() {
        let hint = if inject_loading {
            "正在读取客户端状态…"
        } else {
            "暂无 CLI Agent 检测结果，点右上角「重新检测」"
        };
        col = col.push(text(hint).size(body_px(10.5, u)).color(t.tx4));
    }
    for c in cli_states {
        let gw_models: Vec<&str> = c
            .models
            .iter()
            .filter(|m| m.source == "gateway")
            .map(|m| m.id.as_str())
            .collect();
        let retired: Vec<&str> = if has_group_alias {
            Vec::new()
        } else {
            gw_models
                .iter()
                .copied()
                .filter(|id| id.to_ascii_lowercase().starts_with("group/"))
                .collect()
        };
        let active: Vec<&str> = gw_models
            .iter()
            .copied()
            .filter(|id| !retired.contains(id))
            .collect();
        let drifts: Vec<&str> = g
            .drift
            .iter()
            .filter(|(cid, _, _)| cid == &c.client)
            .map(|(_, _, msg)| msg.as_str())
            .collect();

        let can_preview = c.installed && !target_model.is_empty();
        let mut info = column![
            row![
                semibold(&c.label, body_px(12.0, u)).color(t.tx),
                text(if c.installed { "已检测到" } else { "未检测到" })
                    .size(body_px(10.0, u))
                    .color(if c.installed { t.ok } else { t.tx4 }),
                if c.running {
                    Element::from(
                        text(format!("运行中（{}）", c.process))
                            .size(body_px(10.0, u))
                            .color(t.warn),
                    )
                } else {
                    Element::from(Space::with_width(0))
                },
                Space::with_width(Length::Fill),
                button(text("预览接入").size(body_px(10.5, u)))
                    .on_press_maybe(
                        can_preview.then(|| Msg::GatewayInjectPreviewClient(c.client.clone())),
                    )
                    .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                    .padding([2, 8]),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        ]
        .spacing(3);

        if !active.is_empty() {
            info = info.push(
                text(format!("已接入：{}", active.join(", ")))
                    .size(body_px(10.5, u))
                    .color(t.ac),
            );
        }
        if !retired.is_empty() {
            info = info.push(
                text(format!(
                    "旧模型 {} 已停用，请选择具体模型重新接入。",
                    retired.join(", ")
                ))
                .size(body_px(10.0, u))
                .color(t.warn),
            );
        }
        for d in drifts {
            info = info.push(
                text(format!("配置被外部改写：{d}（点「预览接入」后确认写入可修复）"))
                    .size(body_px(10.0, u))
                    .color(t.bad),
            );
        }
        if let Some(note) = c.note.as_deref().filter(|s| !s.trim().is_empty()) {
            info = info.push(text(note).size(body_px(10.0, u)).color(t.tx4));
        }

        col = col.push(
            container(info)
                .padding([7, 9])
                .width(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(t.bg2.into()),
                    border: Border {
                        color: if g.inject_client == c.client && !g.inject_previews.is_empty() {
                            t.ac
                        } else {
                            t.line
                        },
                        width: 1.0,
                        radius: 8.0.into(),
                    },
                    ..Default::default()
                }),
        );
    }

    // 单客户端预览框（按 blocked / changed / configured 控制按钮）
    if !g.inject_previews.is_empty() {
        let all_blocked_or_unchanged = g
            .inject_previews
            .iter()
            .all(|p| p.blocked.is_some() || !p.changed);
        let any_configured = g.inject_previews.iter().any(|p| p.configured);
        let running_warn = g
            .inject_previews
            .iter()
            .find_map(|p| p.running_warning.as_deref());

        let mut pbox = column![
            row![
                semibold(
                    format!("接入写入预告：{} ← {target_model}", g.inject_client),
                    body_px(11.5, u),
                )
                .color(t.tx)
                .width(Length::Fill),
                button(text("收起").size(body_px(10.0, u)))
                    .on_press(Msg::GatewayInjectClosePreview)
                    .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                    .padding([2, 7]),
            ]
            .align_y(Alignment::Center),
        ]
        .spacing(4);

        for item in &g.inject_previews {
            pbox = pbox.push(
                text(format!("{} · {}", item.label, item.action))
                    .size(body_px(10.5, u))
                    .color(t.tx2),
            );
            if !item.source.is_empty() {
                pbox = pbox.push(
                    text(format!("当前来源：{}", item.source))
                        .size(body_px(10.0, u))
                        .color(t.tx3),
                );
            }
            if !item.files.is_empty() {
                pbox = pbox.push(
                    text(format!("目标文件：{}", item.files.join(" · ")))
                        .size(body_px(10.0, u))
                        .color(t.tx4),
                );
            }
            if let Some(w) = &item.running_warning {
                pbox = pbox.push(
                    text(format!("{w} 仍可写入，点确认时会再问一次。"))
                        .size(body_px(10.0, u))
                        .color(t.warn),
                );
            }
            if let Some(b) = &item.blocked {
                pbox = pbox.push(
                    text(format!("阻止写入：{b}"))
                        .size(body_px(10.0, u))
                        .color(t.bad),
                );
            }
            for n in &item.notes {
                pbox = pbox.push(text(n.as_str()).size(body_px(10.0, u)).color(t.tx4));
            }
        }

        let mut pacts = row![
            button(text("确认写入").size(body_px(10.5, u)))
                .on_press_maybe((!all_blocked_or_unchanged).then_some(Msg::GatewayInjectApply))
                .style(theme::btn_tone(t, theme::BtnTone::Accent))
                .padding([3, 9]),
        ]
        .spacing(5)
        .align_y(Alignment::Center);
        if any_configured {
            pacts = pacts.push(
                button(text("取消写入（移除网关配置）").size(body_px(10.5, u)))
                    .on_press(Msg::GatewayInjectRemove)
                    .style(theme::btn_tone(t, theme::BtnTone::Danger))
                    .padding([3, 8]),
            );
        }
        pacts = pacts.push(
            button(text("取消").size(body_px(10.5, u)))
                .on_press(Msg::GatewayInjectClosePreview)
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([3, 7]),
        );
        pbox = pbox.push(pacts);

        if g.inject_confirm {
            let warn = running_warn
                .map(|w| format!("{w} 仍要写入吗？写入后需重启该工具或开新会话生效。"))
                .unwrap_or_else(|| "确认将网关配置写入该客户端？写入前自动保存值级还原快照。".into());
            pbox = pbox.push(
                container(
                    row![
                        text(warn).size(body_px(10.0, u)).color(t.warn).width(Length::Fill),
                        button(text("仍要写入").size(body_px(10.0, u)))
                            .on_press(Msg::GatewayInjectConfirm)
                            .style(theme::btn_tone(t, theme::BtnTone::Accent))
                            .padding([2, 8]),
                        button(text("取消").size(body_px(10.0, u)))
                            .on_press(Msg::GatewayInjectCancelConfirm)
                            .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                            .padding([2, 6]),
                    ]
                    .spacing(5)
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
            container(pbox)
                .padding([8, 10])
                .width(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(t.bg3.into()),
                    border: Border {
                        color: t.ac,
                        width: 1.0,
                        radius: 8.0.into(),
                    },
                    ..Default::default()
                }),
        );
    }

    for line in &g.inject_lines {
        col = col.push(text(line).size(body_px(10.0, u)).color(t.tx3));
    }

    // 底部回滚备份列表（仅 3 个 CLI Agent，最近 6 条）
    let cli_logs: Vec<&InjectRecord> = inject_log
        .iter()
        .rev()
        .filter(|r| is_gateway_cli_client(&r.client))
        .take(6)
        .collect();
    if !cli_logs.is_empty() {
        col = col.push(
            text("最近接入回滚备份")
                .size(body_px(11.0, u))
                .color(t.tx2),
        );
        for rec in cli_logs {
            let can_rb = rec.backup_ok && !rec.backup_path.is_empty();
            col = col.push(
                row![
                    text(format!(
                        "{} · {} · {}",
                        crate::ui::fmt::local_mmdd_hhmm(rec.at),
                        rec.label,
                        rec.model
                    ))
                    .size(body_px(10.0, u))
                    .color(t.tx3)
                    .width(Length::Fill),
                    button(
                        text(if can_rb { "回滚备份" } else { "备份已清理" })
                            .size(body_px(10.0, u)),
                    )
                    .on_press_maybe(can_rb.then(|| Msg::InjectRollback(rec.backup_path.clone())))
                    .style(theme::btn_tone(
                        t,
                        if can_rb {
                            theme::BtnTone::Danger
                        } else {
                            theme::BtnTone::Quiet
                        },
                    ))
                    .padding([2, 7]),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            );
        }
    }

    card(t, col)
}
