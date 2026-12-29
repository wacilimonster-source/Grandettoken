//! 单列与宽窗双列卡片外形（缩略卡片已拆至 `cards_thumb.rs`）。
//!
//! 字号取原版 `body.form-panel` 的规则：名称 13.5u，副标题 / 数值脚注 / 状态轨 / 预警
//! `max(12px, 12u)`，大数字 30u。名称、副标题与状态轨文案在原版都是单行、超出裁掉
//! （`.nm .n` / `.nm .s` / `.r2 .rt`），这里同样只给一行的高度并裁掉放不下的部分。

use iced::widget::{column, container, row, tooltip, Space};
use iced::{Alignment, Color, Element, Length};
use tokenscope_core::fetch::ChannelView;
use tokenscope_core::providers::Kind;
use tokenscope_core::view::{FormRow, Tone};

use super::cards::{
    binding, dot_kind, main_text, name_badges, open_button, rail_of, secondary_of, sub_value_of,
    tone_color, CardCtx,
};
use super::cards_rail::{main_window, reset_window, window_reset_ts};
use crate::icons::{png_icon, PngIcon};
use crate::logos;
use crate::theme::{self, body_px, line_height, num, px, semibold, txt as text, Tokens};
use crate::ui::widgets::{dot, progress};
use crate::Msg;

/// 单行裁切：高度钉成一行、宽度撑满，放不下的部分裁掉。
///
/// 不能靠 `Wrapping::None`：Iced 0.13 的文本后端不执行它，文字一律按词 / 字换行。
/// 钉住一行的高度后，折下去的行被容器裁掉，看上去就是单行截断。
fn single_line<'a>(
    inner: impl Into<Element<'a, Msg>>,
    font: f32,
) -> iced::widget::Container<'a, Msg> {
    container(inner)
        .width(Length::Fill)
        .height(Length::Fixed(line_height(font)))
        .clip(true)
}

pub(super) fn hint_tip<'a>(
    t: Tokens,
    u: f32,
    content: impl Into<Element<'a, Msg>>,
    tip: Option<String>,
) -> Element<'a, Msg> {
    let Some(tip) = tip else {
        return content.into();
    };
    let box_tip = container(text(tip).size(body_px(10.5, u)).color(t.tx))
        .padding([4, 7])
        .style(move |_| theme::card_style(t));
    tooltip(content, box_tip, tooltip::Position::Top)
        .gap(4.0)
        .into()
}

/// 卡片状态轨右侧的精确时间悬浮提示（周重置 / 积分最近到期）。
pub(super) fn rail_right_tip(c: &ChannelView, now: i64) -> Option<String> {
    if let Some(at) = reset_window(c).and_then(window_reset_ts) {
        return Some(format!("精确重置：{}", crate::ui::fmt::exact_local_time(at)));
    }
    if c.kind == Kind::Points {
        let next_pt = if c.stale || c.expiry_stale {
            None
        } else {
            c.expiring
                .iter()
                .filter(|e| e.amount > 0.0 && e.at > now)
                .min_by_key(|e| e.at)
                .map(|e| e.at)
        };
        let next_acc = c
            .account_expiry
            .as_ref()
            .filter(|a| a.state == tokenscope_core::providers::AccountExpiryState::Dated)
            .and_then(|a| a.at)
            .filter(|at| *at > now);
        let earliest = match (next_pt, next_acc) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        if let Some(at) = earliest {
            return Some(format!("精确到期：{}", crate::ui::fmt::exact_local_time(at)));
        }
    }
    None
}

/// 名称行（原版 `.nm .n`）：名称、状态圆点、徽章。名称只占一行、不撑满名称列，
/// 圆点与徽章紧跟其后；名称超过名称列的剩余宽度时被截断，悬浮可看全称。
fn name_line<'a>(ctx: &CardCtx<'a>, c: &'a ChannelView, r: &FormRow) -> Element<'a, Msg> {
    let t = ctx.t;
    let u = ctx.u;
    let font = px(theme::size::NAME, u);
    let max_cols = match ctx.layout {
        crate::window_form::PanelLayout::Double => 24,
        _ => 22,
    };
    let truncated = crate::ui::fmt::display_width(&c.name) > max_cols;
    let name = crate::ui::fmt::ellipsis_cols(&c.name, max_cols);
    let title = hint_tip(
        t,
        u,
        container(semibold(name, font).color(t.tx))
            .height(Length::Fixed(line_height(font)))
            .clip(true),
        truncated.then(|| c.name.clone()),
    );
    row![title, dot(t, dot_kind(c, r), u), name_badges(ctx, c, r)]
        .spacing(px(5.0, u))
        .align_y(Alignment::Center)
        .into()
}

/// 名称列：名称行 + 副标题（单行省略）。
fn head_col<'a>(ctx: &CardCtx<'a>, c: &'a ChannelView, r: &FormRow) -> Element<'a, Msg> {
    let sub = secondary_of(c, r, ctx.now);
    let sub_font = body_px(theme::size::SUB, ctx.u);
    let max_cols = match ctx.layout {
        crate::window_form::PanelLayout::Double => 32,
        _ => 28,
    };
    let mut col = column![name_line(ctx, c, r)]
        .spacing(px(1.0, ctx.u))
        .width(Length::Fill);
    if !sub.is_empty() {
        col = col.push(single_line(
            text(crate::ui::fmt::ellipsis_cols(&sub, max_cols))
                .size(sub_font)
                .color(ctx.t.tx3),
            sub_font,
        ));
    }
    col.into()
}

/// 状态轨（原版 `.r2`）：时钟 / 说明图标、左侧文案（tx2，单行省略）、右侧结尾（tx3，靠右）。
/// 触发预警时整行用警示色。
fn rail_line<'a>(ctx: &CardCtx<'a>, c: &'a ChannelView, r: &FormRow) -> Element<'a, Msg> {
    let t = ctx.t;
    let u = ctx.u;
    let (left, right, warn) = rail_of(c, r, ctx.cfg, ctx.now);
    let font = body_px(theme::size::SUB, u);
    let mut line = row![].spacing(px(6.0, u)).align_y(Alignment::Center);
    if !left.is_empty() || !right.is_empty() {
        let kind = if c.kind == Kind::Points || binding(c).is_some() {
            if warn {
                PngIcon::ClockWarn
            } else {
                PngIcon::ClockGray
            }
        } else {
            PngIcon::InfoGray
        };
        line = line.push(png_icon(kind, px(11.0, u)));
        if left.is_empty() {
            line = line.push(Space::with_width(Length::Fill));
        } else {
            let rail_cols = if right.is_empty() { 42 } else { 30 };
            line = line.push(single_line(
                text(crate::ui::fmt::ellipsis_cols(&left, rail_cols))
                    .size(font)
                    .color(if warn { t.warn } else { t.tx2 }),
                font,
            ));
        }
        if !right.is_empty() {
            let right_node = container(
                text(right)
                    .size(font)
                    .color(if warn { t.warn } else { t.tx3 }),
            )
            .height(Length::Fixed(line_height(font)))
            .clip(true);
            line = line.push(hint_tip(t, u, right_node, rail_right_tip(c, ctx.now)));
        }
    }
    line.into()
}

/// 分隔线 + 状态轨：原版 `.r2` 的上边线与上内边距。
fn rail_block<'a>(ctx: &CardCtx<'a>, c: &'a ChannelView, r: &FormRow) -> Element<'a, Msg> {
    let line = ctx.t.line;
    let divider = container(Space::with_height(Length::Fixed(1.0)))
        .width(Length::Fill)
        .height(Length::Fixed(1.0))
        .style(move |_| container::Style {
            background: Some(line.into()),
            ..Default::default()
        });
    container(
        column![
            divider,
            container(rail_line(ctx, c, r)).padding([px(7.0, ctx.u), 0.0]),
        ]
        .spacing(0),
    )
    .padding([px(2.0, ctx.u), 0.0])
    .into()
}

/// 预警文字（原版 `.win-warn` / `.claim-warn`）：`max(12px, 12u)`，距上方 6u。
fn warnings<'a>(ctx: &CardCtx<'a>, c: &'a ChannelView) -> Vec<Element<'a, Msg>> {
    let t = ctx.t;
    let u = ctx.u;
    let mut out = Vec::new();
    // 配额组合预警（原版 app-rows.js）：余量低于红线且距重置 > 3 天才提示。
    let failed = c.has_key && !c.valid && !c.stale;
    if c.kind == Kind::Percent && c.has_key && !failed {
        if let Some(mw) = main_window(c) {
            if let Some(at) = window_reset_ts(mw) {
                let rem = mw.remain_percent.clamp(0.0, 100.0);
                if rem < ctx.cfg.crit_percent && at - ctx.now > 3 * 86_400 {
                    let days = ((at - ctx.now) as f64 / 86_400.0).round().max(1.0) as i64;
                    out.push(
                        text(format!(
                            "周期余量仅 {rem:.1}%，距重置还有 {days} 天 —— 省着用或等重置"
                        ))
                        .size(body_px(theme::size::SUB, u))
                        .color(t.bad)
                        .into(),
                    );
                }
            }
        }
    }
    if let Some(claim) = &c.claim {
        if claim.shortage_risk {
            out.push(
                text(format!(
                    "按当前速度余额约可用 {} 天，可能撑不到下次可申请",
                    claim
                        .days_of_balance
                        .map(|d| d.max(1.0).round() as i64)
                        .unwrap_or(1)
                ))
                .size(body_px(theme::size::SUB, u))
                .color(t.warn)
                .into(),
            );
        }
    }
    out
}

/// 主数字的颜色、字号与陈旧波浪号：余量未知或快照陈旧时用次要色。
fn main_style(t: Tokens, u: f32, c: &ChannelView, r: &FormRow) -> (Color, f32, &'static str) {
    let is_old = c.stale || (!c.valid && c.has_key);
    let color = if !c.has_key || c.remaining.is_none() || is_old {
        t.tx3
    } else {
        tone_color(t, r.tone)
    };
    let size = if r.tier == 0 || r.tone == Tone::Bad {
        px(theme::size::CARD_NUM_URGENT, u)
    } else {
        px(theme::size::CARD_NUM, u)
    };
    let tilde = if is_old && c.remaining.is_some() {
        "~"
    } else {
        ""
    };
    (color, size, tilde)
}

/// 大数字一行：有陈旧波浪号时带在数字前面。空字符串不生成文本节点。
fn main_row<'a>(
    main_color: Color,
    main_size: f32,
    tilde: &str,
    value: String,
) -> iced::widget::Row<'a, crate::Msg> {
    let mut line = row![];
    if !tilde.is_empty() {
        line = line.push(text(tilde.to_owned()).size(main_size).color(main_color));
    }
    line.push(num(value, main_size).color(main_color))
}

pub(super) fn single<'a>(ctx: &CardCtx<'a>, c: &'a ChannelView, r: FormRow) -> Element<'a, Msg> {
    let t = ctx.t;
    let u = ctx.u;
    let cfg = ctx.cfg;
    let (main_color, main_size, tilde) = main_style(t, u, c, &r);
    let sub_font = body_px(theme::size::SUB, u);

    let value_col = column![
        main_row(main_color, main_size, tilde, main_text(c, cfg),),
        text(sub_value_of(c, &r, cfg, ctx.now))
            .size(sub_font)
            .color(t.tx3),
    ]
    .spacing(px(1.0, u))
    .align_x(iced::alignment::Horizontal::Right);

    let mut body = column![row![
        logos::channel_logo(
            t,
            &c.id,
            &c.short,
            &c.name,
            &c.color,
            px(30.0, u),
            c.has_key && c.valid,
        ),
        head_col(ctx, c, &r),
        value_col,
    ]
    .spacing(px(10.0, u))
    .align_y(Alignment::Center),]
    .spacing(px(6.0, u))
    .padding([px(14.0, u), px(14.0, u)]);

    if let Some(w) = binding(c) {
        if c.has_key && !c.stale && (c.valid || c.limited) {
            let color = match r.tone {
                Tone::Bad => t.bad,
                Tone::Warn => t.warn,
                Tone::Off => t.tx3,
                Tone::Ok => t.ok,
            };
            let remain = (w.remain_percent / 100.0) as f32;
            let ratio = if cfg.show_used {
                (1.0 - remain).clamp(0.0, 1.0)
            } else {
                remain
            };
            body = body.push(progress(t, ratio, color, px(4.0, u)));
        }
    }

    body = body.push(rail_block(ctx, c, &r));
    for warning in warnings(ctx, c) {
        body = body.push(warning);
    }

    open_button(ctx, c, &r, body.into())
}

/// 宽窗双列（原版 `data-w="lg"`）：名称与副标题在上，大数字与脚注同一行、数值靠左脚注靠右，
/// 状态轨贴底。字号与单列一致。
pub(super) fn double<'a>(ctx: &CardCtx<'a>, c: &'a ChannelView, r: FormRow) -> Element<'a, Msg> {
    let t = ctx.t;
    let u = ctx.u;
    let (main_color, num_size, tilde) = main_style(t, u, c, &r);
    let sub_font = body_px(theme::size::SUB, u);

    let mut body = column![
        row![
            logos::channel_logo(
                t,
                &c.id,
                &c.short,
                &c.name,
                &c.color,
                px(24.0, u),
                c.has_key && c.valid,
            ),
            head_col(ctx, c, &r),
        ]
        .spacing(px(7.0, u))
        .align_y(Alignment::Center),
        row![
            main_row(main_color, num_size, tilde, main_text(c, ctx.cfg)),
            Space::with_width(Length::Fill),
            text(sub_value_of(c, &r, ctx.cfg, ctx.now))
                .size(sub_font)
                .color(t.tx3),
        ]
        .align_y(Alignment::Center),
        container(rail_line(ctx, c, &r)),
    ]
    .spacing(px(3.0, u))
    .padding([px(7.0, u), px(10.0, u)]);

    for warning in warnings(ctx, c) {
        body = body.push(warning);
    }

    open_button(ctx, c, &r, body.into())
}

#[cfg(test)]
mod tests {
    use super::super::cards_thumb::thumbnail_projection;
    use super::*;
    use tokenscope_core::config::Config;
    use tokenscope_core::providers::Window;

    #[test]
    fn antigravity_thumbnail_ignores_claude_gpt_rate_limit() {
        let now = 1_764_720_000;
        let mut c = ChannelView::default();
        c.id = "antigravity:test".into();
        c.name = "Antigravity · test".into();
        c.kind = Kind::Percent;
        c.has_key = true;
        c.valid = true;
        c.limited = true;
        c.remaining = Some(80.0);
        c.windows = vec![
            Window {
                key: "gemini-5h".into(),
                label: "Gemini 5 小时".into(),
                percent: 0.0,
                remain_percent: 100.0,
                resets_at: None,
                status: "ok".into(),
                main: false,
            },
            Window {
                key: "gemini-weekly".into(),
                label: "Gemini 本周".into(),
                percent: 20.0,
                remain_percent: 80.0,
                resets_at: None,
                status: "ok".into(),
                main: true,
            },
            Window {
                key: "claude-weekly".into(),
                label: "Claude/GPT 本周".into(),
                percent: 100.0,
                remain_percent: 0.0,
                resets_at: None,
                status: "rate-limited".into(),
                main: false,
            },
        ];
        let cfg = Config::default();
        let (proj, row) = thumbnail_projection(&c, &cfg, now).expect("should project");
        assert!(
            !proj.limited,
            "Claude/GPT 0% must not mark Gemini thumbnail limited"
        );
        assert_eq!(row.tone, Tone::Ok);
        assert_eq!(main_text(&proj, &cfg), "80.0%");
        let (rail_left, _, _) = rail_of(&proj, &row, &cfg, now);
        assert!(
            !rail_left.contains("Claude"),
            "status leaked Claude: {rail_left}"
        );
    }
}
