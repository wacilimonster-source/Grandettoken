//! Qoder 账户级有效期卡与就地登录条（从 `expiry.rs` 拆出，保证单文件 ≤480 行）。

use chrono::NaiveDate;
use iced::widget::{button, column, container, row, Space};
use iced::{Alignment, Border, Element, Length};
use tokenscope_core::fetch::ChannelView;
use tokenscope_core::providers::AccountExpiryState;

use crate::detail_state::DetailMsg;
use crate::theme::{self, body_px, num, px, txt as text, Tokens};
use crate::ui::fmt;
use crate::ui::widgets::hint;
use crate::Msg;

pub(super) fn is_qoder(id: &str) -> bool {
    id == "qoder" || id == "qoder-cn"
}

fn card<'a, M: 'a>(t: Tokens, body: Element<'a, M>) -> Element<'a, M> {
    container(body)
        .padding([10, 12])
        .width(Length::Fill)
        .style(move |_| theme::card_style(t))
        .into()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AccountExpiryView {
    Dated(i64),
    Never,
    Exhausted,
    DateOnly(String),
    Unknown,
}

pub(crate) fn account_state(c: &ChannelView) -> Option<AccountExpiryView> {
    if let Some(acc) = c.account_expiry {
        return Some(match acc.state {
            AccountExpiryState::Dated => match acc.at {
                Some(at) if at > 0 => AccountExpiryView::Dated(at),
                _ => AccountExpiryView::Unknown,
            },
            AccountExpiryState::Never => AccountExpiryView::Never,
            AccountExpiryState::Exhausted => AccountExpiryView::Exhausted,
            AccountExpiryState::Unknown => AccountExpiryView::Unknown,
        });
    }
    if !is_qoder(&c.id) {
        return None;
    }
    let line = c.extra.iter().find(|(k, _)| k == "账户额度到期")?;
    let v = line.1.trim();
    if v == "不过期" {
        Some(AccountExpiryView::Never)
    } else if v.len() == 10 && NaiveDate::parse_from_str(v, "%Y-%m-%d").is_ok() {
        Some(AccountExpiryView::DateOnly(v.to_string()))
    } else {
        Some(AccountExpiryView::Unknown)
    }
}

pub(super) fn account_card<'a>(
    t: Tokens,
    u: f32,
    c: &'a ChannelView,
    now: i64,
) -> Element<'a, Msg> {
    let state = account_state(c);
    if matches!(state, Some(AccountExpiryView::Exhausted)) {
        return Space::with_height(0).into();
    }
    let (date, time, meta, urgent) = match state {
        Some(AccountExpiryView::Dated(at)) => (
            fmt::local_ymd(at),
            fmt::local_hhmm(at),
            fmt::expiry_relative(at, now),
            at - now <= 7 * 86_400,
        ),
        Some(AccountExpiryView::Never) => (
            "长期有效".into(),
            String::new(),
            "账户额度不过期".into(),
            false,
        ),
        Some(AccountExpiryView::DateOnly(ymd)) => (
            ymd,
            String::new(),
            "旧快照只记录了日期".into(),
            false,
        ),
        _ => (
            "暂未提供".into(),
            String::new(),
            "尚无法确认账户有效期".into(),
            false,
        ),
    };
    let color = if urgent {
        t.warn
    } else if date == "暂未提供" {
        t.tx3
    } else {
        t.tx
    };
    card(
        t,
        column![
            hint(t, u, "账户额度到期"),
            row![
                num(date, px(19.0, u)).color(color),
                text(time).size(body_px(11.0, u)).color(t.tx3),
                Space::with_width(Length::Fill),
                text("账户级有效期").size(body_px(10.5, u)).color(t.tx4),
            ]
            .spacing(5)
            .align_y(Alignment::End),
            text(meta).size(body_px(11.0, u)).color(t.tx3),
        ]
        .spacing(3)
        .into(),
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QoderNotice {
    pub text: String,
    pub fresh: bool,
    pub button: &'static str,
}

/// 对齐 `expiry-ui.js::qoderNotice`：`stale || !valid` → 非「接口未提供」说明 → `expiry_stale`。
pub fn qoder_notice(c: &ChannelView) -> QoderNotice {
    if c.stale || !c.valid {
        return QoderNotice {
            text: "渠道数据未更新 · 逐笔明细可能是旧记录".into(),
            fresh: false,
            button: "重新登录",
        };
    }
    if c.expiry_complete && !c.expiry_stale {
        return QoderNotice {
            text: "已登录网页账号 · 逐笔明细可用".into(),
            fresh: true,
            button: "重新登录",
        };
    }
    let detail = c
        .extra
        .iter()
        .find(|(k, _)| k == "逐笔到期明细")
        .map(|(_, v)| v.trim())
        .filter(|v| !v.is_empty() && *v != "接口未提供");
    let text = if let Some(d) = detail {
        d.to_string()
    } else if c.expiry_stale {
        "逐笔明细沿用旧记录，当前状态未知".into()
    } else {
        "逐笔明细暂不可用，可登录网页账号获取".into()
    };
    QoderNotice {
        text,
        fresh: false,
        button: if c.expiry_stale {
            "重新登录"
        } else {
            "登录网页版"
        },
    }
}

/// Qoder 就地登录条：逐笔明细不完整或沿用旧数据时显示，登录中禁用按钮。
pub fn qoder_login_bar<'a>(
    t: Tokens,
    u: f32,
    c: &'a ChannelView,
    logging: bool,
) -> Element<'a, Msg> {
    if !is_qoder(&c.id) {
        return Space::with_height(0).into();
    }
    let notice = qoder_notice(c);
    if notice.fresh {
        return Space::with_height(0).into();
    }
    container(
        row![
            text(notice.text)
                .size(body_px(11.0, u))
                .color(t.tx2)
                .width(Length::Fill),
            button(
                text(if logging { "登录中…" } else { notice.button })
                    .size(body_px(11.0, u))
                    .color(if logging { t.tx4 } else { t.tx2 }),
            )
            .on_press_maybe(
                (!logging).then_some(Msg::Detail(DetailMsg::QoderLogin(c.id.clone())))
            )
            .style(theme::btn_style(t, false))
            .padding([3, 8]),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .padding([6, 9])
    .width(Length::Fill)
    .style(move |_| container::Style {
        background: Some(t.bg3.into()),
        border: Border {
            color: t.line,
            width: 1.0,
            radius: 8.0.into(),
        },
        ..Default::default()
    })
    .into()
}
