//! 胶囊：状态光环、底部 2px 进度、多渠道轮播、T0 锁定与单击三行速览。

use iced::widget::{button, container, mouse_area, row, Space};
use iced::{mouse, Alignment, Element, Length};
use tokenscope_core::config::Config;
use tokenscope_core::fetch::ChannelView;
use tokenscope_core::providers::Kind;
use tokenscope_core::view::{FormRow, Headline, HomeView, Tone, ViewState};

use crate::theme::{body_px, num, px, text_btn, txt as text, Tokens};
use crate::ui::fmt;
use crate::ui::home::cards::{dot_kind, main_text, tone_color};
use crate::ui::home::row_for;
use crate::ui::widgets::{dot, DotKind};
use crate::Msg;

/// 轮播序列：显式选择优先；未选时按原版 tightness 只取最紧张的一个。
/// 直接复用 `tray_icon::rotation`，同时获得 Antigravity 分组展开语义。
pub fn sequence<'a>(
    channels: &'a [ChannelView],
    _home: Option<&HomeView>,
    cfg: &Config,
) -> Vec<&'a ChannelView> {
    tokenscope_core::tray_icon::rotation(channels, cfg, tokenscope_core::fetch::now_ts())
}

/// T0 锁定：有需要立刻处理的渠道时，胶囊固定在它上面。
pub fn locked<'a>(
    seq: &[&'a ChannelView],
    home: Option<&HomeView>,
) -> Option<&'a ChannelView> {
    let home = home?;
    let row = home.rows.iter().find(|r| r.tier == 0)?;
    seq.iter().copied().find(|c| c.id == row.id)
}

pub fn pick<'a>(
    seq: &[&'a ChannelView],
    home: Option<&HomeView>,
    index: usize,
) -> Option<&'a ChannelView> {
    if let Some(c) = locked(seq, home) {
        return Some(c);
    }
    if seq.is_empty() {
        return None;
    }
    Some(seq[index % seq.len()])
}

/// 与 `FormRow.headline` 绑定窗一致的胶囊主数字文案（对齐 `app-tray.js:202-209`）。
pub fn pill_headline_text(c: &ChannelView, r: &FormRow, cfg: &Config) -> String {
    let h: &Headline = &r.headline;
    let body = if let Some(p) = h.percent {
        format!("{:.1}%", fmt::pct(p, cfg.show_used))
    } else if let Some(a) = h.amount {
        fmt::money(Some(a), h.unit.as_deref().unwrap_or("CNY"))
    } else if let Some(pts) = h.points {
        format!("{} 分", fmt::points(pts))
    } else {
        "——".into()
    };
    let tilde = if (c.stale || r.state == ViewState::Stale) && body != "——" {
        "~"
    } else {
        ""
    };
    format!("{tilde}{body}")
}

/// 胶囊空态文案：区分「取数失败」与「未配置」（对齐 `app-tray.js:176-180`）。
pub fn empty_state_text(channels: &[ChannelView]) -> (&'static str, DotKind) {
    let has_configured = channels.iter().any(|c| c.has_key && !c.hidden);
    if has_configured {
        ("取数失败", DotKind::Stale)
    } else {
        ("未配置", DotKind::Off)
    }
}

/// 估算胶囊内容宽度（逻辑像素），上限 280。
pub fn desired_width(
    c: Option<&ChannelView>,
    home: Option<&HomeView>,
    cfg: &Config,
    now: i64,
    u: f32,
) -> f32 {
    let Some(c) = c else {
        return px(140.0, u);
    };
    let r = row_for(home, cfg, c, now);
    let value = pill_headline_text(c, &r, cfg);
    let qual_len = r
        .qualifier
        .as_deref()
        .filter(|q| *q != "~")
        .map(|q| q.chars().count() as f32 + 1.0)
        .unwrap_or(0.0);
    let name = if c.name.chars().count() <= 7 {
        c.name.clone()
    } else {
        c.short.clone()
    };
    let len = name.chars().count() as f32 + value.chars().count() as f32 + qual_len;
    // 100 含状态点、可拖分隔线、数值与省略号间距、可点击省略号、▴ 按钮与内外边距。
    (px(100.0, u) + len * 7.8 * u).clamp(px(120.0, u), px(280.0, u))
}

#[allow(clippy::too_many_arguments)]
pub fn view<'a>(
    t: Tokens,
    u: f32,
    c: Option<&'a ChannelView>,
    channels: &'a [ChannelView],
    home: Option<&'a HomeView>,
    cfg: &'a Config,
    now: i64,
    peek: bool,
    index: usize,
    total: usize,
) -> Element<'a, Msg> {
    let Some(c) = c else {
        let (empty_msg, kind) = empty_state_text(channels);
        let grip = mouse_area(
            container(
                row![dot(t, kind, u), text(empty_msg).size(body_px(12.0, u)).color(t.tx3)]
                    .spacing(px(5.0, u))
                    .align_y(Alignment::Center),
            )
            .padding([px(2.0, u), px(2.0, u)]),
        )
        .on_press(Msg::DragWindow)
        .interaction(mouse::Interaction::Grab);
        return container(
            row![
                grip,
                Space::with_width(Length::Fill),
                button(text("▲").size(body_px(11.0, u)).color(t.tx3))
                    .on_press(Msg::SwitchForm(crate::window_form::WindowForm::Panel))
                    .style(text_btn(t))
                    .padding([1, 3]),
            ]
            .spacing(px(5.0, u))
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .padding(px(4.0, u))
        .style(move |_| container::Style {
            background: Some(t.bg2.into()),
            border: iced::Border {
                color: t.line2,
                width: 1.0,
                radius: px(23.0, u).into(),
            },
            ..Default::default()
        })
        .into();
    };
    let r = row_for(home, cfg, c, now);
    let tone = r.tone;
    let ring = match tone {
        Tone::Ok => t.line2,
        Tone::Warn => t.warn,
        Tone::Bad => t.bad,
        Tone::Off => t.line2,
    };
    let value_color = if c.stale || r.state == ViewState::Stale {
        t.tx3
    } else {
        tone_color(t, tone)
    };
    let name = if c.name.chars().count() <= 7 {
        c.name.clone()
    } else {
        c.short.clone()
    };
    let dot_el = dot(t, dot_kind(c, &r), u);

    let grip = mouse_area(
        container(
            row![dot_el, text(name).size(body_px(12.0, u)).color(t.tx2)]
                .spacing(px(5.0, u))
                .align_y(Alignment::Center),
        )
        .padding([px(2.0, u), px(2.0, u)]),
    )
    .on_press(Msg::DragWindow)
    .interaction(mouse::Interaction::Grab);
    let divider: Element<'a, Msg> = container(Space::with_width(Length::Fill))
        .width(Length::Fixed(1.0))
        .height(Length::Fixed(px(12.0, u)))
        .style(move |_| container::Style {
            background: Some(t.line2.into()),
            ..Default::default()
        })
        .into();
    let value = num(pill_headline_text(c, &r, cfg), px(14.0, u)).color(value_color);
    let mut tail = row![Space::with_width(Length::Fill), value]
        .spacing(px(3.0, u))
        .width(Length::Fill)
        .align_y(Alignment::Center);
    if let Some(q) = r.qualifier.as_deref().filter(|q| *q != "~") {
        tail = tail.push(
            text(q.to_string())
                .size(body_px(9.5, u))
                .color(tone_color(t, tone)),
        );
    }
    if cfg.peek_on_click {
        tail = tail.push(text("…").size(body_px(10.0, u)).color(if peek { t.tx2 } else { t.tx4 }));
    }
    let tail: Element<'a, Msg> = if cfg.peek_on_click {
        mouse_area(
            container(tail)
                .width(Length::Fill)
                .padding([px(2.0, u), 0.0]),
        )
        .on_press(Msg::TogglePillPeek)
        .interaction(mouse::Interaction::Pointer)
        .into()
    } else {
        tail.into()
    };
    let body = row![
        grip,
        divider,
        tail,
        button(text("▴").size(body_px(11.0, u)).color(t.tx3))
            .on_press(Msg::SwitchForm(crate::window_form::WindowForm::Panel))
            .style(text_btn(t))
            .padding([1, 3]),
    ]
    .spacing(px(5.0, u))
    .align_y(Alignment::Center);

    let hair = match tokenscope_core::view::binding_window(c) {
        Some(w) => {
            let remain = (w.remain_percent / 100.0) as f32;
            let ratio = if cfg.show_used {
                (1.0 - remain).clamp(0.0, 1.0)
            } else {
                remain
            };
            crate::ui::widgets::progress(
                t,
                ratio,
                if c.limited || tone == Tone::Bad {
                    t.bad
                } else if tone == Tone::Warn {
                    t.warn
                } else {
                    t.ac
                },
                px(2.0, u),
            )
        }
        None => Space::with_height(0).into(),
    };

    let mut col = column_limited(t, u, body.into(), hair, pill_dots(t, u, index, total));
    if peek {
        col = col.push(peek_body(t, u, c, channels, home, cfg, now, total, index));
    }
    container(col)
        .width(Length::Fill)
        .padding(px(4.0, u))
        .style(move |_| container::Style {
            background: Some(t.bg2.into()),
            border: iced::Border {
                color: ring,
                width: 1.0,
                radius: px(23.0, u).into(),
            },
            ..Default::default()
        })
        .into()
}

fn pill_dot_spec(index: usize, total: usize) -> Vec<bool> {
    if total <= 1 { return Vec::new(); }
    let shown = total.min(7);
    (0..shown).map(|i| i == index % shown).collect()
}

/// 多渠道轮播指示点（`total > 1` 时显示，当前页高亮拉长）。
fn pill_dots<'a>(t: Tokens, u: f32, index: usize, total: usize) -> Option<Element<'a, Msg>> {
    let spec = pill_dot_spec(index, total);
    if spec.is_empty() { return None; }
    let h = px(2.5, u).max(2.0);
    let mut dots = row![].spacing(px(3.0, u)).align_y(Alignment::Center);
    for is_active in spec {
        let (w, col) = if is_active { (px(8.0, u), t.ac) } else { (px(3.0, u), t.line2) };
        dots = dots.push(
            container(Space::with_width(Length::Fixed(w))).width(Length::Fixed(w)).height(Length::Fixed(h))
                .style(move |_| container::Style {
                    background: Some(col.into()),
                    border: iced::Border { radius: 999.0.into(), ..Default::default() },
                    ..Default::default()
                }),
        );
    }
    Some(
        container(dots).width(Length::Fill).center_x(Length::Fill).padding(iced::Padding { top: px(2.0, u), right: 0.0,
                bottom: 0.0,
                left: 0.0,
            })
            .into(),
    )
}

fn column_limited<'a>(
    _t: Tokens,
    u: f32,
    body: Element<'a, Msg>,
    hair: Element<'a, Msg>,
    dots: Option<Element<'a, Msg>>,
) -> iced::widget::Column<'a, Msg> {
    let mut col = iced::widget::column![
        container(body).padding([px(2.0, u), px(9.0, u)]),
        container(hair).padding([0.0, px(16.0, u)])
    ]
    .spacing(0)
    .width(Length::Fill);
    if let Some(d) = dots {
        col = col.push(d);
    }
    col
}

/// 全局最紧渠道：取 `home.risk` 或 `home.order[0]` 对应的可见渠道，不随轮播变动。
pub(crate) fn tightest_channel<'a>(
    channels: &'a [ChannelView],
    home: Option<&HomeView>,
    fallback: &'a ChannelView,
) -> &'a ChannelView {
    let target_id = home.and_then(|h| {
        h.risk
            .as_deref()
            .or_else(|| h.order.first().map(String::as_str))
    });
    target_id
        .and_then(|id| {
            channels
                .iter()
                .find(|c| c.id == id && c.has_key && !c.hidden)
        })
        .unwrap_or(fallback)
}

#[allow(clippy::too_many_arguments)]
fn peek_body<'a>(
    t: Tokens,
    u: f32,
    c: &'a ChannelView,
    channels: &'a [ChannelView],
    home: Option<&'a HomeView>,
    cfg: &'a Config,
    now: i64,
    total: usize,
    index: usize,
) -> Element<'a, Msg> {
    let today = home
        .map(|h| {
            h.totals
                .today
                .map(|v| fmt::money(Some(v), "CNY"))
                .unwrap_or_else(|| "——".into())
        })
        .unwrap_or_else(|| "——".into());
    let tight = tightest_channel(channels, home, c);
    let tight_row = row_for(home, cfg, tight, now);
    let tight_name = if tight.name.chars().count() <= 7 {
        tight.name.clone()
    } else {
        tight.short.clone()
    };
    let tight_val = if tight.kind == Kind::Percent {
        tight_row
            .headline
            .percent
            .map(|p| format!("{:.0}%", fmt::pct(p, cfg.show_used)))
            .unwrap_or_else(|| "—".into())
    } else {
        main_text(tight, cfg)
    };
    let ck_line = home
        .and_then(|h| h.checkin.as_ref())
        .filter(|ck| ck.total > 0)
        .map(|ck| format!("签到 {}/{}", ck.done, ck.total))
        .unwrap_or_default();
    let mut col = iced::widget::column![
        row![
            text("今日").size(body_px(10.5, u)).color(t.tx3),
            Space::with_width(Length::Fill),
            num(today, px(11.0, u)).color(t.tx),
        ]
        .align_y(Alignment::Center),
        row![
            text("最紧").size(body_px(10.5, u)).color(t.tx3),
            text(tight_name).size(body_px(10.5, u)).color(t.tx2),
            Space::with_width(Length::Fill),
            num(tight_val, px(11.0, u)).color(tone_color(t, tight_row.tone)),
        ]
        .spacing(px(4.0, u))
        .align_y(Alignment::Center),
    ]
    .spacing(px(2.0, u))
    .padding([px(4.0, u), px(10.0, u)]);
    if !ck_line.is_empty() {
        col = col.push(text(ck_line).size(body_px(10.5, u)).color(t.tx2));
    }
    if total > 1 {
        col = col.push(
            text(format!(
                "{}/{} 轮播 · {}",
                index % total + 1,
                total,
                fmt::age_text(c.updated_at, now)
            ))
            .size(body_px(9.5, u))
            .color(t.tx4),
        );
    }
    col.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pill_desired_width_leaves_room_for_percent_and_controls() {
        let mut c = ChannelView::default();
        c.id = "opencode-go".into();
        c.name = "OpenCode Go".into();
        c.short = "OC".into();
        c.kind = Kind::Percent;
        c.has_key = true;
        c.valid = true;
        c.remaining = Some(68.0);
        let cfg = Config::default();
        let w = desired_width(Some(&c), None, &cfg, 0, 1.0);
        assert!(w >= 150.0, "width {w} too tight for 'OC | 68.0% … ▴'");
    }

    #[test]
    fn pill_carousel_dots_appear_only_for_multiple_channels_and_fit_height() {
        use iced::advanced::layout::Limits;
        use iced::advanced::widget::Tree;
        use iced::Size;

        let t = crate::theme::DARK;
        assert!(pill_dots(t, 1.0, 0, 1).is_none());
        assert!(pill_dots(t, 1.0, 1, 3).is_some());
        assert_eq!(pill_dot_spec(0, 3), vec![true, false, false]);
        assert_eq!(pill_dot_spec(1, 3), vec![false, true, false]);
        assert_eq!(pill_dot_spec(8, 10), vec![false, true, false, false, false, false, false]);

        let mut c = ChannelView::default();
        c.id = "codex".into();
        c.name = "Codex".into();
        c.short = "CX".into();
        c.kind = Kind::Percent;
        c.has_key = true;
        c.valid = true;
        c.remaining = Some(82.0);
        let cfg = Config::default();
        let list = [c.clone()];
        let mut renderer = crate::theme::test_renderer();
        for scale in ["md", "lg", "xl"] {
            let u = crate::theme::scale_of(scale);
            let w = desired_width(Some(&c), None, &cfg, 0, u);
            let h = px(46.0, u);
            let el = view(t, u, Some(&c), &list, None, &cfg, 0, false, 1, 3);
            let node = el.as_widget().layout(
                &mut Tree::new(&el),
                &mut renderer,
                &Limits::new(Size::ZERO, Size::new(w, h)),
            );
            assert!(
                node.size().height <= h + 0.5,
                "{scale}: 胶囊高度 {} 超出 {h}",
                node.size().height
            );
        }
    }
}
