//! 网关「用量账本」页签（矩形时间窗分段、KPI 卡片、带占比条的两行统计项、可筛选请求流水）。

use iced::widget::{button, column, container, row, Space};
use iced::{Alignment, Border, Element, Length};

use super::gateway::card;
use crate::gateway_state::GatewayState;
use crate::theme::{self, body_px, semibold, txt as text, Tokens};
use crate::ui::widgets::{dot, progress, DotKind};
use crate::Msg;

fn fmt_tokens(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.2}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}K", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

fn fmt_cost(c: Option<f64>) -> String {
    c.map(|v| format!("¥{v:.4}")).unwrap_or_else(|| "—".into())
}

fn seg_btn<'a>(t: Tokens, u: f32, label: &'a str, on: bool, msg: Msg) -> Element<'a, Msg> {
    button(
        text(label)
            .size(body_px(10.5, u))
            .color(if on { t.btn_text } else { t.tx2 }),
    )
    .on_press(msg)
    .style(theme::seg_btn_style(t, on))
    .padding([3, 9])
    .into()
}

pub(super) fn usage_tab<'a>(t: Tokens, u: f32, g: &'a GatewayState) -> Element<'a, Msg> {
    let mut days = row![].spacing(2);
    for (d, label) in [(1, "1 天"), (7, "7 天"), (30, "30 天")] {
        days = days.push(seg_btn(t, u, label, g.usage_days == d, Msg::GatewayUsageDays(d)));
    }
    let days_box = container(days)
        .padding(2)
        .style(move |_| container::Style {
            background: Some(t.bg2.into()),
            border: Border {
                color: t.line,
                width: 1.0,
                radius: 7.0.into(),
            },
            ..Default::default()
        });
    let toolbar = row![
        days_box,
        Space::with_width(Length::Fill),
        button(text("刷新").size(body_px(10.5, u)))
            .on_press(Msg::GatewayUsage)
            .style(theme::btn_tone(t, theme::BtnTone::Quiet))
            .padding([3, 8]),
        if g.clear_usage_confirm {
            button(text("确认清空").size(body_px(10.5, u)))
                .on_press(Msg::GatewayClearUsage)
                .style(theme::btn_tone(t, theme::BtnTone::Danger))
                .padding([3, 8])
        } else {
            button(text("清空台账").size(body_px(10.5, u)))
                .on_press(Msg::GatewayAskClearUsage)
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([3, 8])
        },
        if g.clear_usage_confirm {
            Element::from(
                button(text("取消").size(body_px(10.5, u)))
                    .on_press(Msg::GatewayCancelClearUsage)
                    .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                    .padding([3, 6]),
            )
        } else {
            Element::from(Space::with_width(0))
        },
    ]
    .spacing(5)
    .align_y(Alignment::Center);

    let mut col = column![toolbar].spacing(8);

    if let Some(err) = &g.usage_error {
        col = col.push(card(
            t,
            text(format!("读取台账失败：{err}"))
                .size(body_px(11.0, u))
                .color(t.bad),
        ));
        return col.into();
    }
    let Some(s) = &g.usage_summary else {
        col = col.push(card(
            t,
            text("正在加载用量账本…").size(body_px(11.0, u)).color(t.tx3),
        ));
        return col.into();
    };

    if s.dropped_records > 0 {
        col = col.push(
            container(
                text(format!(
                    "自启动或清空账本以来，队列未能写入 {} 条记录",
                    s.dropped_records
                ))
                .size(body_px(10.5, u))
                .color(t.bad),
            )
            .padding([7, 10])
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(t.bad_bg.into()),
                border: Border {
                    color: t.bad,
                    width: 1.0,
                    radius: 8.0.into(),
                },
                ..Default::default()
            }),
        );
    }

    let kpi = |title: &'a str, val: String, sub: String, tone: iced::Color| {
        container(
            column![
                text(title).size(body_px(10.0, u)).color(t.tx3),
                semibold(val, body_px(15.0, u)).color(tone),
                text(sub).size(body_px(9.5, u)).color(t.tx4),
            ]
            .spacing(2),
        )
        .padding([8, 10])
        .width(Length::Fill)
        .style(move |_| theme::card_style(t))
    };

    let hit_val = s
        .cache_hit_rate
        .map(|r| format!("{:.1}%", r * 100.0))
        .unwrap_or_else(|| "—".into());
    let ttft_val = match (s.ttft_p50_ms, s.ttft_p95_ms) {
        (Some(p50), Some(p95)) => format!("{p50} / {p95}ms"),
        (Some(p50), None) => format!("{p50}ms"),
        _ => "—".into(),
    };

    col = col.push(
        row![
            kpi(
                "请求总数",
                s.total_requests.to_string(),
                format!("成功 {} · 失败 {}", s.ok_requests, s.error_requests),
                t.tx,
            ),
            kpi(
                "缓存命中率",
                hit_val,
                format!(
                    "命中 {} · 写入 {}",
                    fmt_tokens(s.cached_prompt_tokens),
                    fmt_tokens(s.cache_creation_tokens)
                ),
                t.ok,
            ),
        ]
        .spacing(6),
    );
    col = col.push(
        row![
            kpi(
                "首字节延迟 (P50/P95)",
                ttft_val,
                format!(
                    "输出 {} · 思考 {}",
                    fmt_tokens(s.completion_tokens),
                    fmt_tokens(s.reasoning_tokens)
                ),
                t.tx,
            ),
            kpi(
                "估算费用",
                fmt_cost(s.estimated_cost_cny),
                if s.priced_requests > 0 {
                    format!("{} 条按 4SAPI 目录价估算", s.priced_requests)
                } else {
                    "暂无可估价请求".into()
                },
                t.ac,
            ),
        ]
        .spacing(6),
    );

    let total_req = s.total_requests.max(1) as f32;
    if !s.by_channel.is_empty() {
        let mut ch_col = column![semibold("按渠道统计", body_px(12.0, u)).color(t.tx)].spacing(7);
        for g_row in &s.by_channel {
            let share = (g_row.requests as f32 / total_req).clamp(0.0, 1.0);
            let req_lbl = if g_row.errors > 0 {
                format!("{} 次 ({} 错)", g_row.requests, g_row.errors)
            } else {
                format!("{} 次", g_row.requests)
            };
            ch_col = ch_col.push(
                column![
                    row![
                        text(g_row.label.as_str())
                            .size(body_px(11.0, u))
                            .color(t.tx)
                            .width(Length::Fill),
                        text(req_lbl)
                            .size(body_px(10.0, u))
                            .color(if g_row.errors > 0 { t.bad } else { t.tx2 }),
                        text(fmt_cost(g_row.estimated_cost_cny))
                            .size(body_px(10.5, u))
                            .color(t.ac),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                    progress(t, share, if g_row.errors > 0 { t.warn } else { t.ac }, 3.0),
                    text(format!(
                        "输入 {} · 缓存 {} · 输出 {}",
                        fmt_tokens(g_row.prompt_tokens),
                        fmt_tokens(g_row.cached_prompt_tokens),
                        fmt_tokens(g_row.completion_tokens),
                    ))
                    .size(body_px(9.5, u))
                    .color(t.tx4),
                ]
                .spacing(3),
            );
        }
        col = col.push(card(t, ch_col));
    }

    if !s.by_model.is_empty() {
        let mut m_col = column![semibold("按模型统计", body_px(12.0, u)).color(t.tx)].spacing(7);
        for g_row in &s.by_model {
            let share = (g_row.requests as f32 / total_req).clamp(0.0, 1.0);
            m_col = m_col.push(
                column![
                    row![
                        text(g_row.key.as_str())
                            .size(body_px(11.0, u))
                            .color(t.tx)
                            .width(Length::Fill),
                        text(format!("{} 次", g_row.requests))
                            .size(body_px(10.0, u))
                            .color(t.tx2),
                        text(fmt_cost(g_row.estimated_cost_cny))
                            .size(body_px(10.5, u))
                            .color(t.ac),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                    progress(t, share, t.ac, 3.0),
                    text(format!(
                        "输入 {} · 缓存 {} · 输出 {} · 思考 {}",
                        fmt_tokens(g_row.prompt_tokens),
                        fmt_tokens(g_row.cached_prompt_tokens),
                        fmt_tokens(g_row.completion_tokens),
                        fmt_tokens(g_row.reasoning_tokens),
                    ))
                    .size(body_px(9.5, u))
                    .color(t.tx4),
                ]
                .spacing(3),
            );
        }
        col = col.push(card(t, m_col));
    }

    let filtered_recent: Vec<_> = s
        .recent
        .iter()
        .filter(|r| !g.usage_only_errors || !(200..400).contains(&r.status))
        .take(30)
        .collect();
    let filter_box = container(
        row![
            seg_btn(t, u, "全部", !g.usage_only_errors, Msg::GatewayUsageFilter(false)),
            seg_btn(t, u, "仅失败", g.usage_only_errors, Msg::GatewayUsageFilter(true)),
        ]
        .spacing(2),
    )
    .padding(2)
    .style(move |_| container::Style {
        background: Some(t.bg.into()),
        border: Border {
            color: t.line,
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    });

    let mut rec_col = column![
        row![
            semibold(
                format!("最近请求流水（{} 条）", filtered_recent.len()),
                body_px(12.0, u),
            )
            .color(t.tx),
            Space::with_width(Length::Fill),
            filter_box,
        ]
        .align_y(Alignment::Center),
    ]
    .spacing(6);

    if filtered_recent.is_empty() {
        rec_col = rec_col.push(
            text(if g.usage_only_errors {
                "该时间窗内没有失败请求"
            } else {
                "该时间窗内还没有请求记录"
            })
            .size(body_px(10.5, u))
            .color(t.tx4),
        );
    }
    for r in filtered_recent {
        let ok = (200..400).contains(&r.status);
        let expanded = g.usage_expanded_row == Some(r.id);
        let agent = r.agent.as_deref().unwrap_or("—");
        let latency = match r.first_byte_ms {
            Some(fb) => format!("{}ms (首字 {fb}ms)", r.latency_ms),
            None => format!("{}ms", r.latency_ms),
        };
        let toks = format!(
            "入 {} · 缓 {} · 出 {}",
            r.prompt_tokens.map(fmt_tokens).unwrap_or_else(|| "—".into()),
            r.cached_prompt_tokens.map(fmt_tokens).unwrap_or_else(|| "—".into()),
            r.completion_tokens.map(fmt_tokens).unwrap_or_else(|| "—".into()),
        );
        let matched_diag = g.diag_entries.iter().find(|d| {
            d.channel_alias == r.channel_alias
                && d.model == r.model
                && d.status == r.status
                && (d.timestamp - r.ts).abs() <= 2
        });
        let mut inner = column![
            button(
                column![
                    row![
                        dot(t, if ok { DotKind::Ok } else { DotKind::Bad }, u),
                        text(format!("{}/{}", r.channel_alias, r.model))
                            .size(body_px(10.5, u))
                            .color(t.tx)
                            .width(Length::Fill),
                        text(format!("{}", r.status))
                            .size(body_px(10.0, u))
                            .color(if ok { t.ok } else { t.bad }),
                        text(crate::ui::fmt::local_mmdd_hhmm(r.ts))
                            .size(body_px(10.0, u))
                            .color(t.tx4),
                        text(if expanded { "▾" } else { "▸" })
                            .size(body_px(9.5, u))
                            .color(t.tx4),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                    row![
                        text(format!("{toks} · {agent}"))
                            .size(body_px(9.5, u))
                            .color(t.tx3)
                            .width(Length::Fill),
                        text(latency).size(body_px(9.5, u)).color(t.tx4),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                ]
                .spacing(3),
            )
            .on_press(Msg::Manage(
                crate::ui::manage::ManageUiMsg::GatewayUsageToggleRow(r.id),
            ))
            .style(theme::text_btn(t))
            .padding(0)
            .width(Length::Fill),
        ]
        .spacing(4);

        if expanded {
            let mut diag_col = column![].spacing(2);
            if let Some(d) = matched_diag {
                diag_col = diag_col.push(
                    text(super::gateway_diag::format_diag_meta(d))
                        .size(body_px(9.5, u))
                        .color(if ok { t.tx2 } else { t.bad }),
                );
                if let Some(attr) = d.cache_attribution.as_deref().filter(|s| !s.is_empty()) {
                    let color = if attr.contains("被破坏")
                        || attr.contains("未命中")
                        || attr.contains("安全拦截")
                    {
                        t.warn
                    } else {
                        t.tx3
                    };
                    diag_col = diag_col.push(text(attr).size(body_px(9.5, u)).color(color));
                }
                if !d.transforms.is_empty() {
                    diag_col = diag_col.push(
                        text(format!("参数转换：{}", d.transforms.join(", ")))
                            .size(body_px(9.5, u))
                            .color(t.tx4),
                    );
                }
                if let Some(note) = d.diag_note.as_deref().filter(|s| !s.is_empty()) {
                    diag_col = diag_col.push(text(note).size(body_px(9.5, u)).color(t.warn));
                }
                if let Some(err) = d.error.as_deref().filter(|s| !s.is_empty()) {
                    diag_col = diag_col.push(text(err).size(body_px(10.0, u)).color(t.bad));
                }
            } else if let Some(code) = r.error_code.as_deref().filter(|s| !s.is_empty()) {
                diag_col = diag_col.push(
                    text(format!("错误码：{code}（实时诊断缓存仅保留最近 50 条）"))
                        .size(body_px(9.5, u))
                        .color(t.bad),
                );
            } else {
                diag_col = diag_col.push(
                    text(format!(
                        "协议 {} · {} · 实时诊断仅保留最近 50 条内存记录",
                        r.protocol,
                        if r.stream { "流式 SSE" } else { "非流式" }
                    ))
                    .size(body_px(9.5, u))
                    .color(t.tx4),
                );
            }
            inner = inner.push(
                container(diag_col)
                    .padding([5, 7])
                    .width(Length::Fill)
                    .style(move |_| container::Style {
                        background: Some(t.bg3.into()),
                        border: Border {
                            color: t.line,
                            width: 1.0,
                            radius: 5.0.into(),
                        },
                        ..Default::default()
                    }),
            );
        }

        let row_box = container(inner)
            .padding([6, 8])
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(t.bg.into()),
                border: Border {
                    color: if expanded {
                        t.ac
                    } else if ok {
                        t.line
                    } else {
                        t.bad
                    },
                    width: 1.0,
                    radius: 6.0.into(),
                },
                ..Default::default()
            });
        rec_col = rec_col.push(row_box);
    }
    col = col.push(card(t, rec_col));
    col.into()
}
