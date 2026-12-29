//! Antigravity 多账号详情：按模型族分组（Gemini 置顶展开、其它默认折叠）与账号快照提示（对齐 `antigravity.js`）。

use std::collections::HashSet;

use iced::widget::{button, column, container, row, Space};
use iced::{Alignment, Element, Length};
use tokenscope_core::config::Config;
use tokenscope_core::fetch::ChannelView;
use tokenscope_core::providers::Window;

use crate::detail_state::{DetailMsg, DetailState};
use crate::theme::{self, body_px, num, px, text_btn, txt as text, Tokens};
use crate::ui::fmt;
use crate::ui::widgets::progress;
use crate::Msg;

pub fn is_antigravity(id: &str) -> bool {
    id == "antigravity" || id.starts_with("antigravity:")
}

pub fn is_account(id: &str) -> bool {
    id.strip_prefix("antigravity:")
        .is_some_and(super::quota_plan_data::is_hex24)
}

pub fn owns_extra(key: &str) -> bool {
    key.starts_with("模型 · ")
}

pub fn hide_hero(c: &ChannelView) -> bool {
    is_antigravity(&c.id) && c.has_key && !c.windows.is_empty()
}

fn reset_ts(w: &Window) -> Option<i64> {
    w.resets_at
        .as_deref()
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.timestamp())
}

fn group_name(w: &Window) -> String {
    if w.key == "gemini-weekly" || w.key == "gemini-5h" {
        return "Gemini".into();
    }
    w.label
        .trim_end_matches(" 本周")
        .trim_end_matches(" 5 小时")
        .trim()
        .to_string()
}

pub(crate) fn groups(c: &ChannelView) -> Vec<(String, Vec<&Window>)> {
    let mut order: Vec<String> = Vec::new();
    let mut grouped: std::collections::HashMap<String, Vec<&Window>> =
        std::collections::HashMap::new();
    for w in &c.windows {
        let name = group_name(w);
        if !grouped.contains_key(&name) {
            order.push(name.clone());
        }
        grouped.entry(name).or_default().push(w);
    }
    let mut out: Vec<(String, Vec<&Window>)> = order
        .into_iter()
        .filter_map(|k| Some((k.clone(), grouped.remove(&k)?)))
        .collect();
    out.sort_by_key(|(name, _)| if name == "Gemini" { 0 } else { 1 });
    out
}

fn exhausted(w: &Window) -> bool {
    let r = w.remain_percent.clamp(0.0, 100.0);
    r <= 0.0 || w.status == "rate-limited"
}

fn tone_color(t: Tokens, cfg: &Config, w: &Window) -> iced::Color {
    let r = w.remain_percent.clamp(0.0, 100.0);
    if exhausted(w) || r < cfg.crit_percent {
        t.bad
    } else if r < cfg.warn_percent {
        t.warn
    } else {
        t.ok
    }
}

fn reset_text(w: &Window, now: i64) -> String {
    let Some(at) = reset_ts(w) else {
        return "重置时间未知".into();
    };
    let date = if fmt::same_local_day(at, now) {
        "今日".to_string()
    } else {
        fmt::local_mmdd(at)
    };
    let overdue = if at <= now {
        " · 重置已到，待刷新"
    } else {
        ""
    };
    let cd = fmt::quota_reset_countdown(at, now);
    format!("{date} {} 重置{overdue} · {cd}", fmt::local_hhmm(at))
}

fn window_block<'a>(
    t: Tokens,
    u: f32,
    cfg: &Config,
    w: &'a Window,
    now: i64,
    primary: bool,
) -> Element<'a, Msg> {
    let remain = w.remain_percent.clamp(0.0, 100.0);
    let color = tone_color(t, cfg, w);
    let ratio = if cfg.show_used {
        (1.0 - remain as f32 / 100.0).clamp(0.0, 1.0)
    } else {
        (remain as f32 / 100.0).clamp(0.0, 1.0)
    };
    let short_label = w.label.strip_prefix("Gemini ").unwrap_or(&w.label);
    let suffix = if cfg.show_used { "已用" } else { "剩余" };
    let val = format!("{:.1}%", fmt::pct(remain, cfg.show_used));
    let mut reset_row = row![].spacing(4).align_y(Alignment::Center);
    if exhausted(w) {
        reset_row = reset_row.push(text("已耗尽 ·").size(body_px(10.0, u)).color(t.bad));
    }
    reset_row = reset_row.push(text(reset_text(w, now)).size(body_px(10.0, u)).color(t.tx3));

    column![
        row![
            text(format!("{short_label}{suffix}"))
                .size(body_px(if primary { 12.0 } else { 11.0 }, u))
                .color(if primary { t.tx } else { t.tx2 }),
            Space::with_width(Length::Fill),
            num(val, px(if primary { 13.0 } else { 11.5 }, u)).color(color),
        ]
        .align_y(Alignment::Center),
        progress(t, ratio, color, px(if primary { 5.0 } else { 4.0 }, u)),
        reset_row,
    ]
    .spacing(3)
    .into()
}

fn descriptions<'a>(c: &'a ChannelView, name: &str) -> Vec<&'a str> {
    let key = format!("模型 · {name}");
    c.extra
        .iter()
        .filter(|(k, _)| k == &key)
        .map(|(_, v)| v.as_str())
        .collect()
}

pub fn windows_section<'a>(
    t: Tokens,
    u: f32,
    cfg: &'a Config,
    c: &'a ChannelView,
    state: &'a DetailState,
    now: i64,
) -> Element<'a, Msg> {
    let all = groups(c);
    let mut col = column![row![
        text("配额窗口").size(body_px(10.5, u)).color(t.tx3),
        Space::with_width(Length::Fill),
        text(fmt::local_zone_label()).size(body_px(9.5, u)).color(t.tx4),
    ]
    .align_y(Alignment::Center)]
    .spacing(8);

    let mut matched_keys: HashSet<String> = HashSet::new();
    for (name, mut wins) in all {
        matched_keys.insert(format!("模型 · {name}"));
        wins.sort_by_key(|w| if w.key == "gemini-weekly" { 0 } else { 1 });
        let descs = descriptions(c, &name);

        if name == "Gemini" {
            let mut gcol = column![text("Gemini").size(body_px(12.0, u)).color(t.tx)].spacing(6);
            for w in &wins {
                gcol = gcol.push(window_block(t, u, cfg, w, now, w.key == "gemini-weekly"));
            }
            if !descs.is_empty() {
                gcol = gcol.push(
                    button(
                        text(if state.ag_models_open {
                            "适用模型 ▴"
                        } else {
                            "适用模型 ▾"
                        })
                        .size(body_px(10.5, u))
                        .color(t.tx3),
                    )
                    .on_press(Msg::Detail(DetailMsg::ToggleAgModels))
                    .style(text_btn(t))
                    .padding([1, 4]),
                );
                if state.ag_models_open {
                    for d in descs {
                        gcol = gcol.push(text(d).size(body_px(10.0, u)).color(t.tx4));
                    }
                }
            }
            col = col.push(gcol);
        } else {
            let open = state.ag_open_groups.contains(&name);
            let any_exhausted = wins.iter().any(|w| exhausted(w));
            let summary = wins
                .iter()
                .map(|w| {
                    let short = w.label.replace(&name, "").trim().to_string();
                    let pct = format!(
                        "{:.1}%",
                        fmt::pct(w.remain_percent.clamp(0.0, 100.0), cfg.show_used)
                    );
                    let exh = if exhausted(w) { " · 已耗尽" } else { "" };
                    format!("{short} {pct}{exh}")
                })
                .collect::<Vec<_>>()
                .join(" / ");
            let mut gcol = column![button(
                row![
                    text(format!("{} {name}", if open { "▾" } else { "▸" }))
                        .size(body_px(11.0, u))
                        .color(if any_exhausted { t.bad } else { t.tx2 }),
                    Space::with_width(Length::Fill),
                    text(summary)
                        .size(body_px(10.5, u))
                        .color(if any_exhausted { t.bad } else { t.tx3 }),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .on_press(Msg::Detail(DetailMsg::ToggleAgGroup(name.clone())))
            .style(text_btn(t))
            .width(Length::Fill)
            .padding([3, 2])]
            .spacing(5);

            if open {
                for w in &wins {
                    gcol = gcol.push(window_block(t, u, cfg, w, now, false));
                }
                for d in descs {
                    gcol = gcol.push(text(d).size(body_px(10.0, u)).color(t.tx4));
                }
            }
            col = col.push(gcol);
        }
    }

    for (k, v) in &c.extra {
        if owns_extra(k) && !matched_keys.contains(k) {
            col = col.push(text(format!("{k} · {v}")).size(body_px(10.0, u)).color(t.tx4));
        }
    }

    container(col)
        .padding([9, 11])
        .width(Length::Fill)
        .style(move |_| theme::card_style(t))
        .into()
}

pub(crate) fn snapshot_notice_text(c: &ChannelView, now: i64) -> Option<String> {
    if !is_account(&c.id) {
        return None;
    }
    let at = if c.updated_at > 0 {
        let day = if fmt::same_local_day(c.updated_at, now) {
            "今天".to_string()
        } else {
            fmt::local_md_slash(c.updated_at)
        };
        format!("{day} {}", fmt::local_hhmm(c.updated_at))
    } else {
        "时间未知".into()
    };
    let remote = c.auth_label == tokenscope_core::antigravity_accounts::REMOTE_SYNC_LABEL;
    let status = if remote {
        tokenscope_core::antigravity_accounts::REMOTE_SYNC_LABEL
    } else if c.stale {
        "上次记录"
    } else {
        "当前账号"
    };
    let mut out = format!("{status} · {at}");
    let overdue = c.stale
        && c.windows
            .iter()
            .any(|w| reset_ts(w).is_some_and(|ts| ts <= now));
    if overdue {
        out.push_str(" · 重置已到，待刷新");
    }
    if c.stale {
        out.push_str(if remote {
            " · 等待远程电脑刷新或切回此账号"
        } else {
            " · 切回此账号后刷新可更新记录"
        });
    }
    Some(out)
}

pub fn snapshot_notice<'a>(t: Tokens, u: f32, c: &'a ChannelView, now: i64) -> Element<'a, Msg> {
    let Some(line) = snapshot_notice_text(c, now) else {
        return Space::with_height(0).into();
    };
    text(line).size(body_px(10.0, u)).color(t.tx4).into()
}
