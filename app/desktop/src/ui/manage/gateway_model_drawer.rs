//! 网关渠道卡模型列表抽屉：内置搜索 + 每行直显控件（白名单切换 / 复制 ID / 测连通），
//! 移除隐式右键菜单，配合 350ms 防抖静默批量落盘。

use iced::widget::{button, column, container, row, text_input, Space};
use iced::{Alignment, Border, Element, Length};
use tokenscope_core::gateway::Published;

use crate::gateway_state::GatewayState;
use crate::theme::{self, body_px, txt as text, Tokens};
use crate::ui::manage::ManageUiMsg;
use crate::Msg;

pub(super) fn drawer<'a>(
    t: Tokens,
    u: f32,
    g: &'a GatewayState,
    ch: &'a Published,
    all_models: &[String],
) -> Element<'a, Msg> {
    let allow = g.effective_allowed(ch);
    let q_raw = g
        .drawer_searches
        .get(&ch.channel_id)
        .map(String::as_str)
        .unwrap_or("");
    let q = q_raw.trim().to_lowercase();
    let cid_search = ch.channel_id.clone();

    let mut head = row![
        text(if g.pending_whitelists.contains_key(&ch.channel_id) {
            "白名单自动保存中…"
        } else {
            "点击模型名切换白名单，右侧可复制或测连通"
        })
        .size(body_px(10.0, u))
        .color(if g.pending_whitelists.contains_key(&ch.channel_id) {
            t.ac
        } else {
            t.tx4
        })
        .width(Length::Fill),
        button(text("全选").size(body_px(10.0, u)))
            .on_press(Msg::GatewayChannelWhitelistAll(ch.channel_id.clone(), true))
            .style(theme::btn_tone(t, theme::BtnTone::Quiet))
            .padding([2, 7]),
        button(text("全不选").size(body_px(10.0, u)))
            .on_press(Msg::GatewayChannelWhitelistAll(ch.channel_id.clone(), false))
            .style(theme::btn_tone(t, theme::BtnTone::Quiet))
            .padding([2, 7]),
    ]
    .spacing(5)
    .align_y(Alignment::Center);
    let _ = &mut head;

    let mut box_col = column![head].spacing(5);

    if all_models.len() > 5 {
        let mut srow = row![
            text_input("筛选本渠道模型…", q_raw)
                .on_input(move |v| Msg::Manage(ManageUiMsg::GatewayDrawerSearch(
                    cid_search.clone(),
                    v,
                )))
                .width(Length::Fill)
                .style(theme::input_style(t)),
        ]
        .spacing(4)
        .align_y(Alignment::Center);
        if !q_raw.is_empty() {
            srow = srow.push(
                button(text("✕").size(body_px(10.0, u)))
                    .on_press(Msg::Manage(ManageUiMsg::GatewayDrawerSearch(
                        ch.channel_id.clone(),
                        String::new(),
                    )))
                    .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                    .padding([3, 6]),
            );
        }
        box_col = box_col.push(srow);
    }

    if all_models.is_empty() {
        return box_col
            .push(
                text("暂无可用模型，点「刷新模型」探测或点「编辑」填写手动模型")
                    .size(body_px(10.5, u))
                    .color(t.tx4),
            )
            .into();
    }

    let filtered: Vec<&String> = all_models
        .iter()
        .filter(|m| q.is_empty() || m.to_lowercase().contains(&q))
        .collect();
    if filtered.is_empty() {
        return box_col
            .push(
                text("没有匹配的模型，换个关键词试试")
                    .size(body_px(10.5, u))
                    .color(t.tx4),
            )
            .into();
    }

    let probing = !g.busy.is_empty();
    for m in filtered {
        let enabled = allow.is_none_or(|list| list.iter().any(|a| a == m));
        let full_id = format!("{}/{m}", ch.alias);
        let row_line = row![
            button(
                row![
                    text(if enabled { "✓" } else { "○" })
                        .size(body_px(10.5, u))
                        .color(if enabled { t.ac } else { t.tx4 }),
                    text(m.clone())
                        .size(body_px(10.5, u))
                        .color(if enabled { t.tx } else { t.tx3 })
                        .wrapping(iced::widget::text::Wrapping::None),
                    Space::with_width(Length::Fill),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            )
            .on_press(Msg::GatewayChannelWhitelistToggle(
                ch.channel_id.clone(),
                m.clone(),
            ))
            .style(theme::text_btn(t))
            .padding([3, 5])
            .width(Length::Fill),
            button(text("复制").size(body_px(9.5, u)))
                .on_press(Msg::CopyText(full_id))
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([2, 6]),
            button(text("测连通").size(body_px(9.5, u)))
                .on_press_maybe((!probing).then(|| {
                    Msg::GatewayProbeModel(ch.channel_id.clone(), m.clone())
                }))
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([2, 6]),
        ]
        .spacing(4)
        .align_y(Alignment::Center);

        box_col = box_col.push(
            container(row_line)
                .padding([2, 4])
                .width(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(if enabled { t.bg3 } else { t.bg }.into()),
                    border: Border {
                        color: if enabled { t.ac_border } else { t.line },
                        width: 1.0,
                        radius: 6.0.into(),
                    },
                    ..Default::default()
                }),
        );
    }

    box_col.into()
}
