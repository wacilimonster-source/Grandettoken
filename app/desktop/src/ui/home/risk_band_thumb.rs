//! 缩略布局风险带：三格紧凑展示（已确认临期/最早可确认/每日签到），1:1 对齐原版实机。

use iced::widget::{button, column, container, row};
use iced::{Alignment, Element, Length};
use tokenscope_core::view::HomeCheckin;
use tokenscope_runtime::sync_flow::RemoteLinksSnapshot;

use crate::icons::{png_icon, PngIcon};
use crate::theme::{body_px, num, px, text_btn, txt as text, Tokens};
use crate::ui::fmt;
use crate::ui::home::metrics::ExpirySummary;
use crate::ui::home::quota_banner::PlanEvent;
use crate::ui::manage::ManageTab;
use crate::Msg;

fn thumb_cell<'a>(
    t: Tokens,
    u: f32,
    header: Element<'a, Msg>,
    value: Element<'a, Msg>,
    selected: bool,
    portion: u16,
    action: Option<Msg>,
) -> Element<'a, Msg> {
    let box_el = container(column![header, value].spacing(px(1.0, u)))
        .padding([px(4.0, u), px(8.0, u)])
        .width(Length::Fill)
        .height(Length::Fill)
        .center_y(Length::Fill)
        .style(move |_| container::Style {
            background: Some(t.bg2.into()),
            border: iced::Border {
                color: if selected { t.ac } else { t.line },
                width: if selected { 1.5 } else { 1.0 },
                radius: 8.0.into(),
            },
            ..Default::default()
        });
    match action {
        Some(msg) => button(box_el)
            .on_press(msg)
            .style(text_btn(t))
            .padding(0)
            .width(Length::FillPortion(portion))
            .height(Length::Fill)
            .into(),
        None => container(box_el)
            .width(Length::FillPortion(portion))
            .height(Length::Fill)
            .into(),
    }
}

pub fn view<'a>(
    t: Tokens,
    u: f32,
    s: &ExpirySummary,
    checkin: Option<&HomeCheckin>,
    remote_links: &RemoteLinksSnapshot,
    package: Option<&PlanEvent>,
    expiry_only: bool,
    channel_count: usize,
) -> Element<'a, Msg> {
    let has_points = !s.entries.is_empty();
    let has_accounts = !s.accounts.is_empty();
    let has_confirmed = s.has_confirmed || package.is_some();

    let cell1_label = if has_confirmed && (!s.unknown.is_empty() || has_accounts || package.is_some()) {
        "已确认临期"
    } else {
        "临期积分"
    };
    let cell1_head: Element<'a, Msg> = row![
        png_icon(PngIcon::ClockGray, px(11.0, u)),
        text(cell1_label)
            .size(body_px(10.5, u))
            .color(if expiry_only { t.ac } else { t.tx3 }),
    ]
    .spacing(px(4.0, u))
    .align_y(Alignment::Center)
    .into();

    let cell1_val: Element<'a, Msg> = if has_points {
        row![
            num(fmt::points(s.total), px(20.0, u)).color(if expiry_only { t.ac } else { t.tx }),
            text("分")
                .size(body_px(11.0, u))
                .color(if expiry_only { t.ac } else { t.tx3 }),
        ]
        .spacing(px(2.0, u))
        .align_y(Alignment::End)
        .into()
    } else if package.is_some() {
        num("套餐临期", px(17.0, u))
            .color(if expiry_only { t.ac } else { t.warn })
            .into()
    } else if has_accounts {
        num("账户到期", px(17.0, u))
            .color(if expiry_only { t.ac } else { t.warn })
            .into()
    } else if !s.unknown.is_empty() {
        num("已知 0", px(18.0, u)).color(t.tx3).into()
    } else if channel_count > 0 {
        num("暂无", px(18.0, u)).color(t.tx3).into()
    } else {
        num("——", px(20.0, u)).color(t.tx3).into()
    };
    let cell1_action = if has_confirmed || expiry_only {
        Some(Msg::ToggleExpiryFilter)
    } else {
        None
    };

    let (ready_pcs, has_stale, _) = super::risk_band::remote_peer_summary(remote_links);
    let cell2_head: Element<'a, Msg> = text("远程访问").size(body_px(10.5, u)).color(t.tx3).into();
    let cell2_val: Element<'a, Msg> = if !remote_links.synced_group {
        num("未开启", px(17.0, u)).color(t.tx3).into()
    } else {
        let color = if ready_pcs > 0 {
            t.ac
        } else if has_stale {
            t.warn
        } else {
            t.tx3
        };
        row![
            num(ready_pcs.to_string(), px(20.0, u)).color(color),
            text("台可用").size(body_px(11.0, u)).color(t.tx3),
        ]
        .spacing(px(3.0, u))
        .align_y(Alignment::End)
        .into()
    };
    let cell2_action = Some(Msg::OpenRemoteOverlay);

    let cell3_head: Element<'a, Msg> = text("每日签到").size(body_px(10.5, u)).color(t.tx3).into();
    let (cell3_val, cell3_action): (Element<'a, Msg>, Option<Msg>) = match checkin {
        Some(c) if c.total > 0 => {
            let complete = c.done >= c.total;
            let mut r = row![].spacing(px(1.0, u)).align_y(Alignment::End);
            if complete {
                r = r.push(text("✓").size(body_px(13.0, u)).color(t.ok));
            }
            r = r.push(
                num(c.done.to_string(), px(20.0, u)).color(if complete { t.ok } else { t.tx }),
            );
            r = r.push(text(format!(" /{}", c.total)).size(body_px(11.0, u)).color(t.tx3));
            (r.into(), Some(Msg::OpenManageTab(ManageTab::Checkin)))
        }
        _ => (num("——", px(20.0, u)).color(t.tx3).into(), None),
    };

    container(
        row![
            thumb_cell(
                t,
                u,
                cell1_head,
                cell1_val,
                expiry_only,
                42,
                cell1_action,
            ),
            thumb_cell(t, u, cell2_head, cell2_val, false, 36, cell2_action),
            thumb_cell(t, u, cell3_head, cell3_val, false, 26, cell3_action),
        ]
        .spacing(px(6.0, u))
        .width(Length::Fill)
        .height(Length::Fixed(px(64.0, u))),
    )
    .padding(iced::Padding {
        top: px(6.0, u),
        right: px(12.0, u),
        bottom: px(6.0, u),
        left: px(12.0, u),
    })
    .width(Length::Fill)
    .into()
}
