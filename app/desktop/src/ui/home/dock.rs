//! 贴边吸附：8×64 多段状态色竖条；移入展开、移出收回。

use iced::widget::{column, container, mouse_area, Space};
use iced::{Color, Element, Length};
use tokenscope_core::config::Config;
use tokenscope_core::fetch::ChannelView;
use tokenscope_core::view::{HomeView, Tone};

use crate::theme::Tokens;
use crate::ui::home::row_for;
use crate::Msg;

pub(crate) fn dock_tone_color(t: Tokens, tone: Tone) -> Color {
    match tone {
        Tone::Ok => t.ok,
        Tone::Warn => t.warn,
        Tone::Bad => t.bad,
        Tone::Off => t.tx4,
    }
}

/// 按 `home.order` 顺序显示全部可见渠道的状态色竖条（对齐 `app-window.js:512-531`）。
pub fn strip<'a>(
    t: Tokens,
    channels: &'a [ChannelView],
    home: Option<&'a HomeView>,
    cfg: &'a Config,
    now: i64,
) -> Element<'a, Msg> {
    let visible: Vec<&ChannelView> = channels
        .iter()
        .filter(|c| c.has_key && !c.hidden)
        .collect();
    let ordered: Vec<&ChannelView> = if let Some(home) = home {
        let mut out = Vec::with_capacity(visible.len());
        for id in &home.order {
            if let Some(c) = visible.iter().find(|c| &c.id == id) {
                out.push(*c);
            }
        }
        for c in &visible {
            if !out.iter().any(|x| x.id == c.id) {
                out.push(*c);
            }
        }
        out
    } else {
        visible
    };

    let mut col = column![].spacing(1).width(Length::Fill).height(Length::Fill);
    if ordered.is_empty() {
        col = col.push(
            container(Space::with_width(Length::Fill))
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(t.tx4.into()),
                    ..Default::default()
                }),
        );
    } else {
        for c in ordered {
            let r = row_for(home, cfg, c, now);
            let color = dock_tone_color(t, r.tone);
            col = col.push(
                container(Space::with_width(Length::Fill))
                    .width(Length::Fill)
                    .height(Length::FillPortion(1))
                    .style(move |_| container::Style {
                        background: Some(color.into()),
                        ..Default::default()
                    }),
            );
        }
    }
    let strip = container(col)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| container::Style {
            background: Some(t.bg2.into()),
            border: iced::Border {
                color: t.line2,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        });
    mouse_area(strip)
        .on_press(Msg::DragWindow)
        .on_enter(Msg::DockHover(true))
        .on_exit(Msg::DockHover(false))
        .into()
}
