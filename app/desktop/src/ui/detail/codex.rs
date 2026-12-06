//! Codex 重置顾问入口：档位判定、结论卡、重置卡摘要与三页签外壳（正文拆至 `codex_tabs.rs` / `codex_cards.rs`）。

use iced::widget::{button, column, container, row, Space};
use iced::{Alignment, Border, Element, Length};
use tokenscope_core::codex_reset::Advice;
use tokenscope_core::fetch::ChannelView;

use super::{codex_cards, codex_tabs};
use crate::detail_state::{CodexTab, DetailMsg, DetailState};
use crate::theme::{self, body_px, txt as text, Tokens};
use crate::Msg;

pub const SPEEDS: [f64; 7] = [10.0, 14.8, 16.0, 18.0, 20.0, 25.0, 30.0];
pub const NEEDS: [(&str, &str, &str); 4] = [
    ("urgent", "现在就要", "这次必须马上用"),
    ("soon", "今天要用", "能等，但今天要"),
    ("patient", "能等", "等自然重置再说"),
    ("idle", "暂时不用", "只是看看，不急"),
];
pub const AMOUNTS: [(f64, &str); 3] = [(25.0, "少量 25%"), (50.0, "一半 50%"), (100.0, "整窗 100%")];

pub(crate) fn warn_text(code: &str) -> String {
    match code {
        "verify_eligibility" => {
            "请在 Codex 核对兑换资格。官方要求重置涵盖的至少一项额度剩余不足 80%。".into()
        }
        "burn_unknown" => "本周期样本太短，消耗速度只是估算".into(),
        "low_value_now" => "同一计划范围内的净增供给较少，可能为负；本次明确的使用期限仍优先。".into(),
        "cards_derived" => "卡数是从明细推导的".into(),
        "count_mismatch" => "接口数量与明细条数不一致，以数量为准".into(),
        "card_expiry_unknown" => "有卡的到期日未知，计划没有假设它永久有效".into(),
        "card_expiry_loss" => "有卡会在下次重置前到期；这次不用可能浪费".into(),
        "data_time_unknown" => "数据更新时间未知".into(),
        "sub_ends_soon" => "订阅不到 1 天到期".into(),
        "sub_short" => "订阅不到 3 天到期".into(),
        "plan_unavailable" => "缺少有效卡到期时间、订阅截止或足够用量样本，计划暂不可用".into(),
        "subscription_unknown" => {
            "订阅到期日未填，暂按订阅持续有效规划至最后一张有效卡到期；续订情况变化后请更新日期。"
                .into()
        }
        "reset_imminent" => "自然恢复已不足一小时；本次按必须立即使用给出建议，若能等可保留卡。".into(),
        "five_hour_demand_unknown" => {
            "本次用量按周额度填写，五小时实际需求需在 Codex 核对；其百分比与周额度分别计算。".into()
        }
        "weekly_plan_only" => "计划仅试算周额度供给，五小时窗口可能另有限流。".into(),
        "scope_mismatch" => "账号范围不一致，设置没有串用".into(),
        "amount_defaulted" => "没有写用量，按 100% 算".into(),
        "need_defaulted" => "需求已过期或无效，按「能等」算".into(),
        other => other.to_string(),
    }
}

pub fn plan_raw(c: &ChannelView) -> Option<&str> {
    if c.id != "codex" {
        return None;
    }
    c.extra
        .iter()
        .find(|(k, _)| k == "套餐")
        .map(|(_, v)| v.trim())
        .filter(|v| !v.is_empty())
}

pub fn is_free(c: &ChannelView) -> bool {
    let Some(raw) = plan_raw(c) else {
        return false;
    };
    let lower = raw.to_ascii_lowercase();
    lower == "free"
        || lower.starts_with("free ")
        || lower.starts_with("free_")
        || lower.starts_with("free-")
}

pub fn plan_label(c: &ChannelView) -> Option<String> {
    let raw = plan_raw(c)?;
    if is_free(c) {
        Some("免费版".into())
    } else if raw.eq_ignore_ascii_case("plus") {
        Some("Plus".into())
    } else if raw.eq_ignore_ascii_case("pro") {
        Some("Pro".into())
    } else {
        Some(raw.to_string())
    }
}

pub(crate) fn verdict_view(verdict: &str, t: Tokens) -> (&'static str, &'static str, iced::Color) {
    match verdict {
        "now" => ("NOW", "现在要用", t.bad),
        "wait" => ("WAIT", "等自然重置", t.ok),
        "hold" => ("HOLD", "先留着", t.warn),
        _ => ("UNKNOWN", "不确定", t.tx3),
    }
}

fn badge<'a>(u: f32, label: String, color: iced::Color) -> Element<'a, crate::Msg> {
    container(text(label).size(body_px(9.5, u)).color(color))
        .padding([1, 5])
        .style(move |_| container::Style {
            background: Some(theme::hexa(0x000000, 0.0).into()),
            border: Border {
                color,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        })
        .into()
}

/// 结论入口卡：中英文状态词 + 右侧「周窗 X% · N 张可用」+ 结论摘要。
pub fn entry_card<'a>(
    t: Tokens,
    u: f32,
    c: &'a ChannelView,
    advice: Option<&'a Advice>,
    status: &'a str,
) -> Element<'a, Msg> {
    let (en, zh, color, headline, detail) = match advice {
        Some(a) => {
            let (en, zh, color) = verdict_view(&a.verdict, t);
            (en, zh, color, a.headline.clone(), a.detail.clone())
        }
        None if !status.is_empty() => (
            "UNKNOWN",
            "不确定",
            t.tx3,
            "建议暂时不可用".into(),
            status.to_string(),
        ),
        None => (
            "…",
            "计算中",
            t.tx3,
            "正在计算重置建议…".into(),
            "先刷新 Codex 周额度。".into(),
        ),
    };
    let meta = match advice {
        Some(a) => format!(
            "周窗 {:.1}% · {}",
            a.metrics.weekly_remain_percent,
            codex_cards::card_count_text(c)
        ),
        None => codex_cards::card_count_text(c),
    };
    container(
        column![
            row![
                badge(u, en.to_string(), color),
                text(zh).size(body_px(11.0, u)).color(color),
                Space::with_width(Length::Fill),
                text(meta).size(body_px(10.0, u)).color(t.tx3),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            text(headline).size(body_px(13.0, u)).color(color),
            if detail.is_empty() {
                Element::from(Space::with_height(0))
            } else {
                text(detail).size(body_px(11.0, u)).color(t.tx2).into()
            },
        ]
        .spacing(3),
    )
    .padding([9, 11])
    .width(Length::Fill)
    .style(move |_| container::Style {
        background: Some(t.bg2.into()),
        border: Border {
            color,
            width: 1.0,
            radius: 10.0.into(),
        },
        ..Default::default()
    })
    .into()
}

fn tab_bar<'a>(t: Tokens, u: f32, active: CodexTab) -> Element<'a, Msg> {
    let mut r = row![].spacing(4);
    for tab in [CodexTab::Advice, CodexTab::Plan, CodexTab::Basis] {
        let on = tab == active;
        r = r.push(
            button(
                text(tab.label())
                    .size(body_px(11.0, u))
                    .color(if on { t.btn_text } else { t.tx2 }),
            )
            .on_press(Msg::Detail(DetailMsg::SetCodexTab(tab)))
            .style(theme::text_btn_on(t, on))
            .padding([3, 10]),
        );
    }
    r.into()
}

pub fn view<'a>(
    t: Tokens,
    u: f32,
    c: &'a ChannelView,
    advice: Option<&'a Advice>,
    status: &'a str,
    state: &'a DetailState,
    now: i64,
    profile_sub_end: Option<i64>,
    _scope: Option<&'a str>,
) -> Element<'a, Msg> {
    let mut col = column![
        entry_card(t, u, c, advice, status),
        codex_cards::compact_cards_section(t, u, c, profile_sub_end, now),
    ]
    .spacing(7);
    if advice.is_some() || !status.is_empty() {
        col = col.push(tab_bar(t, u, state.codex_tab));
        match state.codex_tab {
            CodexTab::Advice => {
                col = col.push(codex_tabs::advice_tab(
                    t,
                    u,
                    advice,
                    status,
                    state,
                    now,
                    profile_sub_end,
                ));
            }
            CodexTab::Plan => {
                col = col.push(codex_tabs::plan_tab(
                    t,
                    u,
                    c,
                    advice,
                    state,
                    profile_sub_end,
                    now,
                ));
            }
            CodexTab::Basis => {
                col = col.push(codex_tabs::basis_tab(t, u, advice, status, state));
            }
        }
    }
    col = col.push(
        text("本工具只给建议。兑换前请在 Codex 用量页面核对卡涵盖的额度和有效期。")
            .size(body_px(10.0, u))
            .color(t.tx4),
    );
    col.into()
}
