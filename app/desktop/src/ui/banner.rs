//! 启动错误横幅与配置损坏只读横幅（对应原版启动期提示条）。

use iced::widget::{button, container, row};
use iced::{Alignment, Element, Length};

use crate::theme::{body_px, text_btn, txt as text, Tokens};
use crate::Msg;

pub fn view<'a>(
    t: Tokens,
    u: f32,
    startup_note: Option<&'a str>,
    config_broken: bool,
) -> Option<Element<'a, Msg>> {
    if config_broken {
        return Some(bar(
            t,
            u,
            "配置读取失败，现按默认设置运行；保存设置已暂停，以免覆盖还能修复的原始配置。",
            true,
            None,
        ));
    }
    startup_note.map(|note| {
        let note: &'a str = note;
        bar(t, u, note, true, Some(Msg::DismissBanner))
    })
}

fn bar<'a>(
    t: Tokens,
    u: f32,
    message: &'a str,
    is_error: bool,
    dismiss: Option<Msg>,
) -> Element<'a, Msg> {
    let color = if is_error { t.bad } else { t.tx2 };
    let bg = if is_error { t.bad_bg } else { t.bg3 };
    let line = if is_error { t.bad } else { t.line2 };
    // 长启动错误必须被裁在消息区内，否则会把右侧「×」挤出窗口。
    let mut content = row![
        text("!")
            .size(body_px(14.0, u))
            .color(if is_error { t.bad } else { t.tx3 }),
        container(text(message).size(body_px(11.5, u)).color(color))
            .width(Length::Fill)
            .clip(true),
    ]
    .spacing(7)
    .align_y(Alignment::Center);
    if let Some(msg) = dismiss {
        content = content.push(
            button(text("×").size(body_px(14.0, u)).color(t.tx3))
                .on_press(msg)
                .style(text_btn(t))
                .padding([2, 4]),
        );
    }
    container(content)
        .padding([6, 10])
        .width(Length::Fill)
        .style(move |_| container::Style {
            background: Some(bg.into()),
            border: iced::Border {
                color: line,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        })
        .into()
}
