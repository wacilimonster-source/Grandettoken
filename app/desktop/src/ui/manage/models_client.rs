//! 模型目录页子面板：客户端详情（DSH 运行中豁免、已配置模型可点击、配置路径/说明与备份/回滚）。

use std::collections::BTreeMap;

use iced::widget::{button, column, container, row, Space};
use iced::{Alignment, Element, Length};
use tokenscope_core::inject::{ClientState, InjectRecord};

use crate::theme::{self, body_px, card_style, semibold, txt as text, Tokens};
use crate::Msg;

pub(crate) fn is_hot_client(client_id: &str) -> bool {
    client_id == "dsh"
}

fn source_display_name(src: &str) -> &str {
    if src.is_empty() {
        "其他来源"
    } else {
        tokenscope_core::models::find_source(src)
            .map(|d| d.name)
            .unwrap_or(src)
    }
}

pub(crate) fn client_detail_panel<'a>(
    t: Tokens,
    u: f32,
    client: &'a ClientState,
    inject_log: &'a [InjectRecord],
) -> Element<'a, Msg> {
    let hot = is_hot_client(&client.client);
    let status = if !client.installed {
        "没检测到配置文件".to_string()
    } else if client.running {
        if hot {
            "正在运行（不用退出 · 下一个请求生效）".to_string()
        } else if client.process.is_empty() {
            "正在运行（写入前需先退出）".to_string()
        } else {
            format!("正在运行（{} · 写入前需先退出）", client.process)
        }
    } else if hot {
        "未运行（不用退出 · 下一个请求生效）".to_string()
    } else {
        "已安装 · 未运行".to_string()
    };
    let status_color = if client.running && !hot { t.warn } else { t.tx3 };

    let mut col = column![
        row![
            semibold(format!("{}（{}）", client.label, client.short), body_px(13.0, u)).color(t.tx),
            Space::with_width(Length::Fill),
            button(text("关闭").size(body_px(10.5, u)))
                .on_press(Msg::ModelsOpenClient(None))
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([2, 8]),
        ]
        .align_y(Alignment::Center),
        text(format!(
            "状态：{status}{}",
            client
                .selected
                .as_ref()
                .map(|s| format!(" · 当前选中 {s}"))
                .unwrap_or_else(|| " · 当前选中：读不到（客户端自己的选中项）".into())
        ))
        .size(body_px(11.0, u))
        .color(status_color),
    ]
    .spacing(6);

    if !client.files.is_empty() {
        col = col.push(
            text(format!("配置文件：{}", client.files.join(" · ")))
                .size(body_px(10.5, u))
                .color(t.tx3),
        );
    }

    if let Some(root) = client.roots.first() {
        col = col.push(
            row![
                text(format!("配置目录：{root}"))
                    .size(body_px(10.5, u))
                    .color(t.tx3)
                    .width(Length::Fill),
                button(text("打开配置目录").size(body_px(10.5, u)))
                    .on_press(Msg::ModelsOpenDir(root.clone()))
                    .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                    .padding([2, 8]),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        );
    }

    if let Some(note) = client.note.as_deref().filter(|s| !s.trim().is_empty()) {
        col = col.push(text(note).size(body_px(10.5, u)).color(t.tx4));
    }

    let mut grouped: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for m in &client.models {
        grouped.entry(m.source.as_str()).or_default().push(m.id.as_str());
    }
    if grouped.is_empty() {
        col = col.push(
            text("已写入：还没有 —— 去下方模型列表挑一个")
                .size(body_px(11.0, u))
                .color(t.tx4),
        );
    } else {
        col = col.push(
            text(format!("已配置模型（{} 条 · 点开可更新或取消写入）", client.models.len()))
                .size(body_px(11.0, u))
                .color(t.tx2),
        );
        for (src, ids) in grouped {
            col = col.push(
                text(format!("{}：", source_display_name(src)))
                    .size(body_px(10.5, u))
                    .color(t.tx3),
            );
            col = col.push(super::helpers::pick_grid_2(t, u, &ids, |&mid| {
                (
                    mid.to_string(),
                    false,
                    Msg::ModelsTargetClientSource {
                        source: src.to_string(),
                        model: mid.to_string(),
                        client: client.client.clone(),
                    },
                    None,
                )
            }));
        }
    }

    let logs: Vec<&InjectRecord> = inject_log
        .iter()
        .rev()
        .filter(|r| r.client == client.client)
        .take(5)
        .collect();
    if !logs.is_empty() {
        col = col.push(
            text("最近写入与回滚（备份已 DPAPI 加密）")
                .size(body_px(11.0, u))
                .color(t.tx2),
        );
        for rec in logs {
            let mut summary = rec.model.clone();
            if rec.added > 0 {
                summary.push_str(&format!(" · 新增 {}", rec.added));
            }
            if rec.updated > 0 {
                summary.push_str(&format!(" · 更新 {}", rec.updated));
            }
            if rec.removed > 0 {
                summary.push_str(&format!(" · 移除 {}", rec.removed));
            }
            if !rec.backup.is_empty() {
                summary.push_str(&format!(" · {}", rec.backup));
            }
            let mut line = row![
                text(summary)
                    .size(body_px(10.5, u))
                    .color(t.tx3)
                    .width(Length::Fill),
            ]
            .spacing(5)
            .align_y(Alignment::Center);
            if rec.backup_ok && !rec.backup_path.is_empty() {
                line = line
                    .push(
                        button(text("打开备份").size(body_px(10.0, u)))
                            .on_press(Msg::ModelsOpenDir(rec.backup_path.clone()))
                            .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                            .padding([2, 7]),
                    )
                    .push(
                        button(text("回滚").size(body_px(10.0, u)))
                            .on_press(Msg::InjectRollback(rec.backup_path.clone()))
                            .style(theme::btn_tone(t, theme::BtnTone::Danger))
                            .padding([2, 7]),
                    );
            } else {
                line = line.push(
                    text("备份已清理")
                        .size(body_px(10.0, u))
                        .color(t.tx4),
                );
            }
            col = col.push(line);
        }
    }

    container(col)
        .padding([10, 12])
        .width(Length::Fill)
        .style(move |_| card_style(t))
        .into()
}
