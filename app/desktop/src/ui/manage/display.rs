//! 外观与显示页（外观 / 提醒 / 胶囊轮播）。
//! 主题固定深色，不提供浅色切换；渠道排序默认自定义，托盘图标常驻显示余额数字。

use iced::widget::{button, column, container, row, Space};
use iced::{Alignment, Element, Length};
use tokenscope_core::config::Config;
use tokenscope_core::fetch::ChannelView;

use crate::theme::{self, body_px, px, semibold, txt as text, Tokens};
use crate::ui::manage::helpers::pick_grid_2;
use crate::ui::widgets::switch;
use crate::Msg;

fn section<'a>(t: Tokens, u: f32, title: &'a str) -> Element<'a, Msg> {
    container(semibold(title, body_px(12.0, u)).color(t.tx2))
        .padding(iced::Padding {
            top: px(10.0, u),
            right: 0.0,
            bottom: px(2.0, u),
            left: 0.0,
        })
        .into()
}

fn divider<'a>(t: Tokens) -> Element<'a, Msg> {
    container(Space::with_height(Length::Fixed(1.0)))
        .width(Length::Fill)
        .height(Length::Fixed(1.0))
        .style(move |_| container::Style {
            background: Some(t.line.into()),
            ..Default::default()
        })
        .into()
}

fn field_row<'a>(
    t: Tokens,
    u: f32,
    title: &'a str,
    desc: &'a str,
    control: Element<'a, Msg>,
) -> Element<'a, Msg> {
    let mut left = column![text(title).size(body_px(12.5, u)).color(t.tx)].spacing(2);
    if !desc.is_empty() {
        left = left.push(text(desc).size(body_px(10.5, u)).color(t.tx3));
    }
    column![
        container(
            row![left.width(Length::Fill), control]
                .spacing(8)
                .align_y(Alignment::Center),
        )
        .padding([px(8.0, u), 0.0])
        .width(Length::Fill),
        divider(t),
    ]
    .spacing(0)
    .into()
}

fn seg_box<'a>(t: Tokens, items: Vec<Element<'a, Msg>>) -> Element<'a, Msg> {
    let mut r = row![].spacing(3).align_y(Alignment::Center);
    for it in items {
        r = r.push(it);
    }
    container(r)
        .padding([3, 3])
        .style(move |_| theme::seg_box_style(t))
        .into()
}

fn seg_btn<'a>(t: Tokens, u: f32, label: &'a str, on: bool, msg: Msg) -> Element<'a, Msg> {
    let content = if on {
        semibold(label, body_px(12.0, u)).color(t.btn_text)
    } else {
        text(label).size(body_px(12.0, u)).color(t.tx2)
    };
    button(content)
        .on_press(msg)
        .style(theme::seg_btn_style(t, on))
        .padding([5, 10])
        .into()
}

fn chip_btn<'a>(t: Tokens, u: f32, label: String, on: bool, msg: Msg) -> Element<'a, Msg> {
    button(text(label).size(body_px(10.5, u)))
        .on_press(msg)
        .style(theme::btn_tone(
            t,
            if on {
                theme::BtnTone::Chip(true)
            } else {
                theme::BtnTone::Quiet
            },
        ))
        .padding([3, 8])
        .into()
}

/// 等宽 2 列渠道多选网格：复用管理页统一 `pick_grid_2`。
fn channel_pick_grid<'a>(
    t: Tokens,
    u: f32,
    items: &[&ChannelView],
    is_on: impl Fn(&ChannelView) -> bool,
    on_toggle: impl Fn(String) -> Msg,
) -> Element<'a, Msg> {
    pick_grid_2(t, u, items, |c| {
        let on = is_on(c);
        (
            format!("{} {}", if on { "✓" } else { "○" }, c.name),
            on,
            on_toggle(c.id.clone()),
            None,
        )
    })
}

/// 将历史 `"antigravity"` 展开为全部 `antigravity:*` 账号 id（对齐原版 `antigravity.js::expandSelection`）。
pub(crate) fn expand_pill_selection(
    selection: &[String],
    channels: &[ChannelView],
) -> Vec<String> {
    let ag_accounts: Vec<&str> = channels
        .iter()
        .filter(|c| c.id.starts_with("antigravity:"))
        .map(|c| c.id.as_str())
        .collect();
    let mut out = Vec::new();
    for id in selection {
        if id == "antigravity" && !ag_accounts.is_empty() {
            for &acc in &ag_accounts {
                if !out.iter().any(|x| x == acc) {
                    out.push(acc.to_string());
                }
            }
        } else if !out.iter().any(|x| x == id) {
            out.push(id.clone());
        }
    }
    out
}

pub fn view<'a>(
    t: Tokens,
    u: f32,
    cfg: &'a Config,
    channels: &'a [ChannelView],
    folded: &'a [String],
) -> Element<'a, Msg> {
    let font_seg = seg_box(
        t,
        vec![
            seg_btn(t, u, "标准", cfg.font_scale == "md", Msg::SetFontScale("md".into())),
            seg_btn(t, u, "大", cfg.font_scale == "lg", Msg::SetFontScale("lg".into())),
            seg_btn(t, u, "特大", cfg.font_scale == "xl", Msg::SetFontScale("xl".into())),
        ],
    );

    let visible_folded: Vec<&ChannelView> = channels
        .iter()
        .filter(|c| c.has_key && !c.hidden)
        .collect();
    let fold_grid = channel_pick_grid(
        t,
        u,
        &visible_folded,
        |c| folded.iter().any(|x| x == &c.id),
        Msg::ToggleFoldedChannel,
    );

    let expanded_pill = expand_pill_selection(&cfg.pill_channels, channels);
    let visible_pill: Vec<&ChannelView> = channels.iter().filter(|c| !c.hidden).collect();
    let pill_grid = channel_pick_grid(
        t,
        u,
        &visible_pill,
        |c| expanded_pill.iter().any(|x| x == &c.id),
        Msg::TogglePillChannel,
    );

    let mut dwell_chips = row![].spacing(4).align_y(Alignment::Center);
    for (sec, label) in [(8u64, "8 秒"), (12, "12 秒"), (20, "20 秒"), (30, "30 秒")] {
        dwell_chips = dwell_chips.push(chip_btn(
            t,
            u,
            label.into(),
            cfg.pill_dwell_sec == sec,
            Msg::SetPillDwell(sec),
        ));
    }

    let folded_count = visible_folded
        .iter()
        .filter(|c| folded.iter().any(|x| x == &c.id))
        .count();
    let pill_count = visible_pill
        .iter()
        .filter(|c| expanded_pill.iter().any(|x| x == &c.id))
        .count();

    let mut fold_head = row![
        semibold("单列默认收起的渠道", body_px(12.0, u)).color(t.tx2),
        Space::with_width(Length::Fill),
        text(if folded_count > 0 {
            format!("已选 {folded_count} 个")
        } else {
            "未选择".into()
        })
        .size(body_px(10.5, u))
        .color(if folded_count > 0 { t.ac } else { t.tx4 }),
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    if !folded.is_empty() {
        fold_head = fold_head.push(
            button(text("清空").size(body_px(10.0, u)))
                .on_press(Msg::Manage(
                    crate::ui::manage::ManageUiMsg::DisplayClearFolded,
                ))
                .style(theme::text_btn(t))
                .padding([1, 5]),
        );
    }

    let mut pill_head = row![
        text("不选 = 自动显示最紧张的一个。")
            .size(body_px(10.5, u))
            .color(t.tx3)
            .width(Length::Fill),
        text(if pill_count > 0 {
            format!("已选 {pill_count} 个")
        } else {
            "自动".into()
        })
        .size(body_px(10.5, u))
        .color(if pill_count > 0 { t.ac } else { t.tx4 }),
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    if !cfg.pill_channels.is_empty() {
        pill_head = pill_head.push(
            button(text("清空").size(body_px(10.0, u)))
                .on_press(Msg::Manage(
                    crate::ui::manage::ManageUiMsg::DisplayClearPill,
                ))
                .style(theme::text_btn(t))
                .padding([1, 5]),
        );
    }

    column![
        section(t, u, "外观"),
        field_row(t, u, "字号", "文字与窗口随字号调整，并适配屏幕大小", font_seg),
        container(
            column![
                fold_head,
                text("可多选，回到首页后可以整组展开。")
                    .size(body_px(10.5, u))
                    .color(t.tx3),
                fold_grid,
            ]
            .spacing(6)
            .width(Length::Fill),
        )
        .width(Length::Fill)
        .padding([px(8.0, u), 0.0]),
        divider(t),
        field_row(
            t,
            u,
            "启用紧凑条",
            "开启后可用 Ctrl+2 切换紧凑条；关闭后顶栏仍可用「胶囊」收起",
            switch(t, u, cfg.compact_enabled, Msg::ToggleCompactEnabled),
        ),
        section(t, u, "提醒"),
        field_row(
            t,
            u,
            "签到需要处理时提醒",
            "凭据失效 / 接口变化时，同一天只提示一次",
            switch(t, u, cfg.checkin_notify, Msg::ToggleCheckinNotify),
        ),
        section(t, u, "胶囊轮播"),
        pill_head,
        container(pill_grid)
            .width(Length::Fill)
            .padding([px(4.0, u), 0.0]),
        field_row(
            t,
            u,
            "单击胶囊看速览",
            "三行速览，4.5 秒自收",
            switch(t, u, cfg.peek_on_click, Msg::TogglePeek),
        ),
        field_row(t, u, "轮播停留", "多渠道轮播切换间隔", dwell_chips.into()),
    ]
    .spacing(2)
    .width(Length::Fill)
    .into()
}
