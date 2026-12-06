//! 主面板辅助块：顶部待签到条、通用状态横幅、缩略列表头与冷启动空态（从 `ui/home/mod.rs` 拆出）。

use iced::widget::{button, column, container, row, Space};
use iced::{Alignment, Border, Element, Length};
use tokenscope_core::view::HomeCheckin;

use crate::theme::{self, body_px, px, text_btn, txt as text, Tokens};
use crate::ui::manage::ManageTab;
use crate::ui::widgets::hint;
use crate::Msg;

use super::PanelCtx;

/// 列表前的横幅与风险带/渠道卡共用 12px 左右内边距。
pub(super) fn inset<'a>(child: Element<'a, Msg>, u: f32) -> Element<'a, Msg> {
    container(child)
        .width(Length::Fill)
        .padding([0.0, px(12.0, u)])
        .into()
}

pub(super) fn banner<'a>(
    t: Tokens,
    u: f32,
    message: String,
    color: iced::Color,
    bg: iced::Color,
    action: Option<(&'a str, Msg)>,
) -> Element<'a, Msg> {
    let mut r = row![
        text(message).size(body_px(11.5, u)).color(color),
        Space::with_width(Length::Fill),
    ]
    .align_y(Alignment::Center);
    if let Some((label, msg)) = action {
        r = r.push(
            button(text(label).size(body_px(11.0, u)).color(t.tx2))
                .on_press(msg)
                .style(text_btn(t))
                .padding([2, 6]),
        );
    }
    container(r)
        .padding([5, 10])
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(bg.into()),
            border: Border {
                color,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        })
        .into()
}

/// 首页顶部待签到条（对齐 `app-checkin.js:218-257`）：
/// 仅剩 1 个渠道时直接给出渠道名与「领取」或短原因分流；多个时汇总。
pub(super) fn checkin_strip<'a>(ctx: &PanelCtx<'a>, ck: &HomeCheckin) -> Element<'a, Msg> {
    let t = ctx.t;
    let u = ctx.u;
    if ck.pending.len() == 1 {
        let id = &ck.pending[0];
        let name = ctx
            .channels
            .iter()
            .find(|c| &c.id == id)
            .map(|c| c.name.as_str())
            .unwrap_or(id.as_str());
        let today = tokenscope_runtime::checkin::cycle_day_of(id, ctx.now);
        let entry = ctx.cfg.checkin.get(id);
        let same_day = entry.and_then(|s| s.last_day.as_deref()) == Some(today.as_str());
        let outcome = if same_day {
            entry.and_then(|s| s.last_code.as_deref()).unwrap_or("")
        } else {
            ""
        };
        let no_cred = outcome.starts_with("no_cred");
        let hold_left = entry
            .and_then(|s| s.next_try_at)
            .map(|at| at - ctx.now)
            .filter(|left| *left > 0);
        let can_try = entry
            .map(|s| {
                (!s.blocks_today(&today, crate::APP_VERSION)
                    || tokenscope_runtime::checkin::activity_ready_today(s, &today))
                    && hold_left.is_none()
            })
            .unwrap_or(true);
        if can_try && !no_cred {
            return banner(
                t,
                u,
                format!("{name} 还没签"),
                t.warn,
                t.warn_bg,
                Some(("领取", Msg::CheckinNow(id.clone()))),
            );
        }
        let reason = if let Some(left) = hold_left {
            if left >= 60 {
                format!("{} 分钟后再试", ((left as f64) / 60.0).round() as i64)
            } else {
                format!("{left} 秒后再试")
            }
        } else if outcome.starts_with("auth") {
            "凭据失效".into()
        } else if no_cred {
            "本机没读到凭据".into()
        } else if outcome.starts_with("shape") {
            "接口有变动".into()
        } else if outcome == "recheck" {
            "正在重新确认".into()
        } else if outcome.starts_with("retry") {
            "等自动重试".into()
        } else {
            "点开看详情".into()
        };
        return banner(
            t,
            u,
            format!("{name} 签到待处理：{reason}"),
            t.warn,
            t.warn_bg,
            Some(("去处理", Msg::OpenManageTab(ManageTab::Checkin))),
        );
    }
    let count = ck.pending.len().max(ck.total.saturating_sub(ck.done));
    banner(
        t,
        u,
        format!("今天还有 {count} 个渠道没签到"),
        t.warn,
        t.warn_bg,
        Some(("去查看", Msg::OpenManageTab(ManageTab::Checkin))),
    )
}

pub(super) fn thumbnail_heading<'a>(ctx: &PanelCtx<'a>, shown: usize) -> Element<'a, Msg> {
    let t = ctx.t;
    let u = ctx.u;
    let total = ctx
        .channels
        .iter()
        .filter(|c| c.has_key && !c.hidden)
        .count();
    let count_text = if ctx.expiry_only && shown != total {
        format!("显示 {shown} / {total} 个渠道")
    } else {
        format!("全部 {total} 个渠道")
    };
    let right_text = if ctx.cfg.show_used {
        "余额 / 已用额度"
    } else {
        "余额 / 剩余额度"
    };
    container(
        row![
            text(count_text).size(body_px(10.5, u)).color(t.tx3),
            Space::with_width(Length::Fill),
            text(right_text).size(body_px(10.5, u)).color(t.tx4),
        ]
        .align_y(Alignment::Center),
    )
    .padding([px(4.0, u), px(14.0, u)])
    .width(Length::Fill)
    .into()
}

pub(super) fn empty_state<'a>(ctx: &PanelCtx<'a>) -> Element<'a, Msg> {
    let t = ctx.t;
    let u = ctx.u;
    let any_channel = ctx.channels.iter().any(|c| c.has_key);
    let all_hidden = ctx.channels.iter().any(|c| c.has_key && c.hidden);
    let (title, desc, action) = if ctx.channels.is_empty() {
        (
            "正在取数…",
            "首个渠道返回后会自动出现，不需要手动刷新",
            ("立即刷新", Msg::RefreshNow),
        )
    } else if ctx.expiry_only {
        (
            "没有临期的渠道",
            "当前筛选只显示 7 天内有到期记录的渠道",
            ("取消筛选", Msg::ToggleExpiryFilter),
        )
    } else if !any_channel {
        (
            "还没有可监控的渠道",
            "打开设置配置密钥，或登录已安装的客户端后自动识别",
            ("打开设置", Msg::OpenManage),
        )
    } else if all_hidden {
        (
            "所有渠道都已隐藏",
            "隐藏的渠道停止取数，历史快照仍保留",
            ("渠道管理", Msg::OpenManageTab(ManageTab::Channels)),
        )
    } else {
        (
            "正在取数…",
            "首个渠道返回后会自动出现，不需要手动刷新",
            ("立即刷新", Msg::RefreshNow),
        )
    };
    container(
        column![
            text(title).size(body_px(14.0, u)).color(t.tx2),
            hint(t, u, desc),
            button(text(action.0).size(body_px(12.0, u)).color(t.tx2))
                .on_press(action.1)
                .style(theme::btn_style(t, false))
                .padding([5, 12]),
        ]
        .spacing(px(8.0, u))
        .align_x(Alignment::Center),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .center_x(Length::Fill)
    .center_y(Length::Fill)
    .into()
}
