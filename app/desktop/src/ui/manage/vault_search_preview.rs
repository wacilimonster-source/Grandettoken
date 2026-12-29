//! 密钥箱全局搜索命中已缓存模型时的行内预览（最多 3 条，支持一键复制模型名与三件套）。

use iced::widget::{button, column, container, row};
use iced::{Alignment, Border, Element, Length};
use tokenscope_core::store::VaultItem;

use crate::theme::{self, body_px, txt as text, Tokens};
use crate::vault_models_state::{row_matches, VaultModelsState};
use crate::Msg;

pub(super) fn search_model_previews<'a>(
    t: Tokens,
    u: f32,
    item: &'a VaultItem,
    q_lower: &str,
    vm: &'a VaultModelsState,
) -> Option<Element<'a, Msg>> {
    if q_lower.is_empty() {
        return None;
    }
    let cat = vm.catalog(&item.id)?;
    let hits: Vec<_> = cat.rows.iter().filter(|r| row_matches(r, q_lower)).collect();
    if hits.is_empty() {
        return None;
    }
    let mut col = column![].spacing(3);
    for r in hits.iter().take(3) {
        let can_triple = r.api_protocol.is_some() && !r.base_url.trim().is_empty();
        col = col.push(
            row![
                text(r.id.as_str())
                    .size(body_px(10.5, u))
                    .color(t.ac)
                    .width(Length::Fill),
                button(text("复制名").size(body_px(9.5, u)))
                    .on_press(Msg::CopyText(r.id.clone()))
                    .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                    .padding([1, 6]),
                button(text("三件套").size(body_px(9.5, u)))
                    .on_press_maybe(can_triple.then(|| Msg::VaultModelCopyTriple {
                        vault_id: item.id.clone(),
                        model: r.id.clone(),
                        protocol: r.api_protocol,
                        base_url: r.base_url.clone(),
                        endpoint: r.endpoint.clone(),
                    }))
                    .style(theme::btn_tone(t, theme::BtnTone::Accent))
                    .padding([1, 6]),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        );
    }
    if hits.len() > 3 {
        col = col.push(
            text(format!("另有 {} 个命中模型，展开卡片查看全部", hits.len() - 3))
                .size(body_px(9.5, u))
                .color(t.tx4),
        );
    }
    Some(
        container(col)
            .padding([5, 8])
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(t.bg3.into()),
                border: Border {
                    color: t.ac_border,
                    width: 1.0,
                    radius: 6.0.into(),
                },
                ..Default::default()
            })
            .into(),
    )
}
