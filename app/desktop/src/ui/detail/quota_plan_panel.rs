//! 详情里的「套餐用量计划」排程摘要与设置表单（对照 `quota-plan-ui.js`）。

use iced::widget::{button, column, container, row, Space};
use iced::{Alignment, Element, Length};

use crate::detail_state::DetailMsg;
use crate::theme::{self, body_px, num, px, text_btn, txt as text};
use crate::ui::detail::quota_plan::{self as plan};
use crate::ui::detail::quota_plan_data::{self, PlanKind};
use crate::ui::detail::DetailCtx;
use crate::ui::fmt;
use crate::Msg;

pub fn panel<'a>(ctx: &DetailCtx<'a>) -> Element<'a, Msg> {
    let t = ctx.t;
    let u = ctx.u;
    let c = ctx.ch;
    let state = ctx.state;
    let draft = &state.plan_draft;
    let scope = quota_plan_data::scope(c);

    if scope.is_none() {
        return container(
            column![
                text("套餐用量计划").size(body_px(11.0, u)).color(t.tx3),
                text("刷新配额，确认当前账号后可安排用量")
                    .size(body_px(10.5, u))
                    .color(t.tx3),
            ]
            .spacing(4),
        )
        .padding([7, 9])
        .width(Length::Fill)
        .style(move |_| theme::card_style(t))
        .into();
    }

    let account = scope
        .as_ref()
        .and_then(|s| state.plan_settings.accounts.get(s))
        .cloned()
        .unwrap_or_default();
    let max_age = ctx.cfg.stale_after_sec.max(60);
    let prepared = quota_plan_data::prepare(
        c,
        &account,
        ctx.profile_sub_end,
        ctx.profile_scope,
        ctx.now,
        max_age,
    );
    let hours = plan::Hours::parse(&state.plan_settings.hours.start, &state.plan_settings.hours.end)
        .or_else(|| plan::Hours::parse(&draft.start, &draft.end));
    let result = match (prepared.to_plan_input(), hours) {
        (Some(input), Some(hours)) => Some(plan::schedule(&input, ctx.now, hours)),
        _ => None,
    };

    let kind = quota_plan_data::kind(c);
    let is_gemini = kind == Some(PlanKind::Gemini);
    let is_codex = kind == Some(PlanKind::Codex);
    let show_short_input =
        quota_plan_data::limits(c, &account).short.is_some() && kind != Some(PlanKind::Go);

    let mut col = column![].spacing(4);
    col = col.push(
        row![
            text("套餐用量计划").size(body_px(11.0, u)).color(t.tx3),
            Space::with_width(Length::Fill),
            if state.plan_dirty {
                Element::from(text("有未保存修改").size(body_px(10.0, u)).color(t.warn))
            } else {
                Element::from(Space::with_width(0))
            },
            button(
                text(if state.plan_open {
                    "收起设置"
                } else {
                    "设置计划"
                })
                .size(body_px(10.5, u))
                .color(t.tx2),
            )
            .on_press(Msg::Detail(DetailMsg::TogglePlanForm))
            .style(text_btn(t))
            .padding([1, 5]),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    );

    let status_text = match &result {
        Some(res) => status_line(res, ctx.now),
        None => prepared.reason.clone().unwrap_or_default(),
    };
    if !status_text.is_empty() {
        let urgent = result.as_ref().is_some_and(|r| r.urgent);
        col = col.push(
            text(status_text)
                .size(body_px(11.0, u))
                .color(if urgent { t.warn } else { t.tx2 }),
        );
    }

    let duration = format!(
        "每天 {}–{} · 三个渠道可以同时使用",
        state.plan_settings.hours.start, state.plan_settings.hours.end
    );
    let sub_line = match prepared.end {
        Some(end) => format!(
            "截止 {} {} · {duration}",
            fmt::expiry_date(end, ctx.now),
            fmt::local_hhmm(end)
        ),
        None => duration,
    };
    col = col.push(text(sub_line).size(body_px(10.0, u)).color(t.tx3));

    if is_codex {
        col = col.push(
            row![
                text("订阅到期日同步自重置顾问")
                    .size(body_px(10.0, u))
                    .color(t.tx4)
                    .width(Length::Fill),
                button(text("去编辑 ↗").size(body_px(10.0, u)).color(t.ac))
                    .on_press(Msg::Detail(DetailMsg::BeginSubEndEdit))
                    .style(text_btn(t))
                    .padding([1, 5]),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        );
    }

    if let Some(result) = &result {
        if let Some(target) = plan::today_target(result, ctx.now, prepared.unit) {
            col = col.push(
                text(format!("今天该用：{target}"))
                    .size(body_px(11.5, u))
                    .color(t.ac),
            );
        }
        for day in result.days.iter().take(7) {
            col = col.push(day_row(ctx, day, prepared.unit));
        }
        if result.days.len() > 7 {
            col = col.push(
                text("先显示最近 7 个安排日，计划随用量刷新")
                    .size(body_px(9.5, u))
                    .color(t.tx4),
            );
        }
    }

    if state.plan_open {
        let (auto_rate, auto_short) = super::quota_pace::pace(
            &account
                .observation
                .as_ref()
                .map(|o| o.history.clone())
                .unwrap_or_default(),
            ctx.now,
        );
        col = col.push(form_section(
            ctx,
            is_gemini,
            show_short_input,
            auto_rate,
            auto_short,
        ));
    }

    container(col)
        .padding([7, 9])
        .width(Length::Fill)
        .style(move |_| theme::card_style(t))
        .into()
}

fn form_section<'a>(
    ctx: &DetailCtx<'a>,
    is_gemini: bool,
    show_short_input: bool,
    auto_rate: Option<f64>,
    auto_short: Option<f64>,
) -> Element<'a, Msg> {
    let t = ctx.t;
    let u = ctx.u;
    let draft = &ctx.state.plan_draft;
    let rate_hint = auto_rate
        .map(|v| format!("自动约 {v:.1}"))
        .unwrap_or_else(|| "自动估算".into());
    let short_hint = auto_short
        .map(|v| format!("自动约 {v:.0}"))
        .unwrap_or_else(|| "自动估算".into());
    let mut col = column![].spacing(4);
    col = col.push(
        row![
            label(ctx, "每天开始"),
            iced::widget::text_input("09:00", &draft.start)
                .on_input(|v| Msg::Detail(DetailMsg::PlanStart(v)))
                .on_submit(Msg::Detail(DetailMsg::SavePlan))
                .width(Length::Fixed(px(64.0, u)))
                .style(theme::input_style(t)),
            label(ctx, "结束"),
            iced::widget::text_input("19:00", &draft.end)
                .on_input(|v| Msg::Detail(DetailMsg::PlanEnd(v)))
                .on_submit(Msg::Detail(DetailMsg::SavePlan))
                .width(Length::Fixed(px(64.0, u)))
                .style(theme::input_style(t)),
        ]
        .spacing(4)
        .align_y(Alignment::Center),
    );
    col = col.push(
        row![
            label(ctx, "每在线小时用量（主窗百分点）"),
            iced::widget::text_input(&rate_hint, &draft.rate)
                .on_input(|v| Msg::Detail(DetailMsg::PlanRate(v)))
                .on_submit(Msg::Detail(DetailMsg::SavePlan))
                .width(Length::Fixed(px(86.0, u)))
                .style(theme::input_style(t)),
        ]
        .spacing(4)
        .align_y(Alignment::Center),
    );
    if show_short_input {
        col = col.push(
            row![
                label(ctx, "满 5 小时窗相当于主窗百分点"),
                iced::widget::text_input(&short_hint, &draft.short_capacity)
                    .on_input(|v| Msg::Detail(DetailMsg::PlanShortCapacity(v)))
                    .on_submit(Msg::Detail(DetailMsg::SavePlan))
                    .width(Length::Fixed(px(82.0, u)))
                    .style(theme::input_style(t)),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        );
    }
    if is_gemini {
        col = col.push(
            row![
                label(ctx, "订阅截止"),
                iced::widget::text_input("YYYY-MM-DD 或 YYYY-MM-DD HH:MM", &draft.deadline)
                    .on_input(|v| Msg::Detail(DetailMsg::PlanDeadline(v)))
                    .on_submit(Msg::Detail(DetailMsg::SavePlan))
                    .width(Length::Fill)
                    .style(theme::input_style(t)),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        );
        col = col.push(
            row![
                button(
                    text("已确认此账号只有周窗")
                        .size(body_px(10.0, u))
                        .color(if draft.weekly_only { t.ac } else { t.tx2 }),
                )
                .on_press(Msg::Detail(DetailMsg::TogglePlanWeeklyOnly))
                .style(theme::chip_btn_style(t, draft.weekly_only))
                .padding([2, 8]),
            ]
            .align_y(Alignment::Center),
        );
    }
    col = col.push(
        row![
            button(text("保存计划设置").size(body_px(10.5, u)).color(t.btn_text))
                .on_press(Msg::Detail(DetailMsg::SavePlan))
                .style(theme::accent_btn(t))
                .padding([3, 9]),
            button(text("撤销").size(body_px(10.5, u)).color(t.tx2))
                .on_press(Msg::Detail(DetailMsg::RevertPlan))
                .style(theme::btn_style(t, false))
                .padding([3, 8]),
            Space::with_width(Length::Fill),
            text("在线时段全局生效，其余按账号隔离")
                .size(body_px(9.5, u))
                .color(t.tx4),
        ]
        .spacing(4)
        .align_y(Alignment::Center),
    );
    container(col).padding([4, 0]).width(Length::Fill).into()
}

fn label<'a>(ctx: &DetailCtx<'a>, value: &'a str) -> Element<'a, Msg> {
    text(value).size(body_px(10.0, ctx.u)).color(ctx.t.tx3).into()
}

fn day_row<'a>(ctx: &DetailCtx<'a>, day: &plan::PlanDay, unit: &str) -> Element<'a, Msg> {
    let t = ctx.t;
    let u = ctx.u;
    let target = plan::day_target(day, unit);
    let slots = day
        .slots
        .iter()
        .map(|s| {
            format!(
                "{}–{} 用 {}",
                fmt::local_hhmm(s.start),
                fmt::local_hhmm(s.end),
                plan::format_pct(s.amount)
            )
        })
        .collect::<Vec<_>>()
        .join(" · ");
    container(
        column![
            row![
                num(fmt::expiry_date(day.day_start, ctx.now), px(10.5, u)).color(t.tx2),
                text(format!(" · {target}"))
                    .size(body_px(10.5, u))
                    .color(t.tx2),
                Space::with_width(Length::Fill),
                text(plan::format_pct(day.used)).size(body_px(10.0, u)).color(t.tx3),
            ]
            .align_y(Alignment::Center),
            text(slots).size(body_px(9.5, u)).color(t.tx4),
        ]
        .spacing(1),
    )
    .padding([2, 0])
    .width(Length::Fill)
    .into()
}

pub(crate) fn status_line(result: &plan::PlanResult, now: i64) -> String {
    let mut parts: Vec<String> = Vec::new();
    parts.push(if result.urgent {
        "今天该用".into()
    } else if !result.days.is_empty() {
        "按计划使用".into()
    } else {
        "截止前没有可安排时段".into()
    });
    if result.incomplete {
        parts.push("按当前速度和时段来不及全部用完".into());
    }
    if let Some(at) = result.latest_start {
        parts.push(format!(
            "最晚约 {} {} 开始",
            fmt::expiry_date(at, now),
            fmt::local_hhmm(at)
        ));
    }
    parts.join(" · ")
}
