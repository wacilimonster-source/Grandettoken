//! 渠道管理页辅助：可见排序与移动、副标题与探测格式化、内嵌签到行与 30 天积分获取记录。

use iced::widget::{button, column, container, row, Space};
use iced::{Alignment, Border, Element, Length};
use tokenscope_core::config::Config;
use tokenscope_core::fetch::{ChannelView, ProbeReport};

use crate::theme::{self, body_px, txt as text, Tokens};
use crate::ui::fmt;
use crate::ui::manage::channels::ChannelFormState;
use crate::ui::manage::checkin_text::{activity_label, ck_row_status, CkBtn};
use crate::Msg;

pub(crate) fn is_ag_id(id: &str) -> bool {
    id == "antigravity" || id.starts_with("antigravity:")
}

/// 完整渠道顺序（对齐原版 `currentOrderIds()`）：按 `cfg.channel_order` 排已知渠道，末尾补未列入渠道。
pub(crate) fn full_order_ids(cfg: &Config, channels: &[ChannelView]) -> Vec<String> {
    let mut order: Vec<String> = cfg
        .channel_order
        .iter()
        .filter(|id| channels.iter().any(|c| &c.id == *id))
        .cloned()
        .collect();
    for c in channels {
        if !order.iter().any(|x| x == &c.id) {
            order.push(c.id.clone());
        }
    }
    order
}

/// 管理页可见卡片顺序（对齐 `antigravity.js::managementList`）：把所有 `antigravity:*` 归位到首个出现位置。
pub(crate) fn management_order_ids(cfg: &Config, channels: &[ChannelView]) -> Vec<String> {
    let full = full_order_ids(cfg, channels);
    let mut out = Vec::new();
    let mut ag_inserted = false;
    for id in full {
        if is_ag_id(&id) {
            if !ag_inserted {
                ag_inserted = true;
                out.push("antigravity".to_string());
            }
        } else {
            out.push(id);
        }
    }
    if !ag_inserted {
        out.push("antigravity".to_string());
    }
    out
}

/// 按同源可见列表计算移动后的完整 `channel_order`：
/// - `antigravity:*` 仅在 Antigravity 账号组内互换，不漂移进其他渠道；
/// - `antigravity` 及常规渠道在顶层可见列表中整组移动。
pub(crate) fn move_in_order(
    cfg: &Config,
    channels: &[ChannelView],
    id: &str,
    delta: i32,
) -> Option<Vec<String>> {
    let mut full = full_order_ids(cfg, channels);
    if id.starts_with("antigravity:") {
        let ag_positions: Vec<usize> = full
            .iter()
            .enumerate()
            .filter(|(_, x)| x.starts_with("antigravity:"))
            .map(|(i, _)| i)
            .collect();
        let pos_in_ag = ag_positions.iter().position(|&i| full[i] == id)?;
        let target_in_ag =
            (pos_in_ag as i32 + delta).clamp(0, ag_positions.len().saturating_sub(1) as i32)
                as usize;
        if target_in_ag == pos_in_ag {
            return None;
        }
        full.swap(ag_positions[pos_in_ag], ag_positions[target_in_ag]);
        return Some(full);
    }
    let mut vis = management_order_ids(cfg, channels);
    let at = vis.iter().position(|x| x == id)?;
    let target = (at as i32 + delta).clamp(0, vis.len().saturating_sub(1) as i32) as usize;
    if target == at {
        return None;
    }
    let item = vis.remove(at);
    vis.insert(target, item);
    let ag_ids: Vec<String> = full.into_iter().filter(|x| is_ag_id(x)).collect();
    let mut expanded = Vec::new();
    for slot in vis {
        if slot == "antigravity" {
            expanded.extend(ag_ids.iter().cloned());
        } else {
            expanded.push(slot);
        }
    }
    Some(expanded)
}

/// 渠道卡副标题（对齐原版 `app-channel-cards.js:179-192`，含「取数失败」分支）。
pub(crate) fn subtitle_of(
    c: &ChannelView,
    hidden: bool,
    hint: Option<&Result<Option<String>, String>>,
    link_label: Option<String>,
) -> String {
    if hidden {
        return if c.auto_hidden {
            "未检测到登录 · 已自动隐藏(登录后自动出现)".into()
        } else {
            "已隐藏 · 不再取数(历史快照保留)".into()
        };
    }
    if let Some(lbl) = link_label {
        if c.has_key && !c.valid {
            return format!("引用密钥箱 · {lbl} · 取数失败");
        }
        return format!("引用密钥箱 · {lbl}");
    }
    let is_app = c.auth_source == "app";
    let is_web = c.auth_source == "web";
    if !c.has_key {
        return if is_app {
            "未检测到登录".into()
        } else if is_web {
            "未登录 · 点开网页登录".into()
        } else if let Some(Err(e)) = hint {
            format!("凭据库错误：{e}")
        } else {
            "未配置密钥 · 点开填写".into()
        };
    }
    if !c.valid {
        let prefix = if is_app {
            "已读取本机登录"
        } else if is_web {
            "已登录"
        } else {
            "已配置"
        };
        let suffix = if is_web { "(令牌可能已过期)" } else { "" };
        return format!("{prefix} · 取数失败{suffix}");
    }
    if is_app {
        format!("已读取本机登录 · {}", c.auth_label)
    } else if is_web {
        format!("已登录 · {}", c.auth_label)
    } else {
        match hint {
            Some(Ok(Some(h))) => format!("已配置 · {h}"),
            Some(Err(e)) => format!("凭据库错误：{e}"),
            _ => format!("已配置 · {}", c.auth_label),
        }
    }
}

/// 探测结果完整文案（对齐原版 `app-settings.js:577-596`）。
pub(crate) fn probe_result_text(res: &Result<ProbeReport, String>) -> (String, bool) {
    match res {
        Ok(r) if r.ok => {
            let val = match r.remaining {
                None => "—".to_string(),
                Some(v) if r.unit == "%" => format!("{v:.0}%"),
                Some(v) if r.unit == "CNY" => format!("¥{v:.2}"),
                Some(v) if r.unit == "USD" => format!("${v:.2}"),
                Some(v) => format!("{v:.0}"),
            };
            let host = r
                .url_used
                .as_deref()
                .and_then(|u| u.split('/').nth(2))
                .filter(|h| !h.is_empty())
                .unwrap_or("(未记录)");
            let multi = if r.accounts > 1 {
                format!(" · 这个渠道用过 {} 把密钥", r.accounts)
            } else {
                String::new()
            };
            (
                format!(
                    "✓ 通了 · {}ms · 域名 {host} · 读到 {val} · 凭据来自 {}{multi}",
                    r.elapsed_ms, r.auth_label
                ),
                true,
            )
        }
        Ok(r) => (
            format!(
                "✗ {} · 凭据来源：{} —— 界面上的数字仍是本地快照",
                r.error.as_deref().unwrap_or("没通"),
                r.auth_label
            ),
            false,
        ),
        Err(e) => (format!("✗ {e} —— 界面上的数字仍是本地快照"), false),
    }
}

/// 渠道卡内嵌的每日签到行（对齐 `app-channel-cards.js:316`）。
pub(crate) fn embedded_checkin_row<'a>(
    t: Tokens,
    u: f32,
    cfg: &'a Config,
    channel_id: &'a str,
    checkin_busy: Option<&'a str>,
    now: i64,
) -> Option<Element<'a, Msg>> {
    let def = tokenscope_core::checkin::find(channel_id)?;
    let entry = cfg.checkin.get(channel_id).cloned().unwrap_or_default();
    let today = tokenscope_core::checkin::cycle_day(now, def.day_roll_hour);
    let busy = checkin_busy.is_some_and(|b| b == channel_id || b == "*");
    let st = ck_row_status(&entry, &today, now, busy);

    let mut line = row![
        text(st.text)
            .size(body_px(10.5, u))
            .color(if st.warn { t.warn } else { t.tx2 })
            .width(Length::Fill),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    if let Some(btn) = st.btn {
        let cid = channel_id.to_string();
        line = line.push(match btn {
            CkBtn::Login => button(text("去登录").size(body_px(10.0, u)))
                .on_press(Msg::CheckinLogin(cid))
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([2, 8]),
            CkBtn::Enable => button(text("开启监测").size(body_px(10.0, u)))
                .on_press(Msg::ToggleCheckinEnabled(cid))
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([2, 8]),
            CkBtn::Run {
                label,
                accent,
                disabled,
            } => button(text(label).size(body_px(10.0, u)))
                .on_press_maybe((!disabled).then_some(Msg::CheckinNow(cid)))
                .style(theme::btn_tone(
                    t,
                    if accent && !disabled {
                        theme::BtnTone::Accent
                    } else {
                        theme::BtnTone::Quiet
                    },
                ))
                .padding([2, 8]),
        });
    }

    let mut box_col = column![
        row![
            text("每日签到").size(body_px(10.5, u)).color(t.tx3),
            Space::with_width(Length::Fill),
            button(text("签到中心 ›").size(body_px(10.0, u)))
                .on_press(Msg::SelectManageTab(crate::ui::manage::ManageTab::Checkin))
                .style(theme::text_btn(t))
                .padding([1, 4]),
        ]
        .align_y(Alignment::Center),
        line,
    ]
    .spacing(4);

    if entry.enabled {
        if let Some(act) = entry.activity_state.as_ref().filter(|a| a.period == today) {
            box_col = box_col.push(
                text(format!(
                    "活动监测 · {} · {}",
                    act.title,
                    activity_label(&act.status)
                ))
                .size(body_px(10.0, u))
                .color(t.tx4),
            );
        }
    }

    let border = if st.warn { t.warn } else { t.line };
    Some(
        container(box_col)
            .padding([6, 8])
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(t.bg3.into()),
                border: Border {
                    color: border,
                    width: 1.0,
                    radius: 7.0.into(),
                },
                ..Default::default()
            })
            .into(),
    )
}

/// 渠道卡内积分获取摘要 + 30 天记录懒加载（对齐 `app-channel-cards.js:255-264`）。
pub(crate) fn grant_section<'a>(
    t: Tokens,
    u: f32,
    c: &'a ChannelView,
    form: &'a ChannelFormState,
) -> Option<Element<'a, Msg>> {
    let gt = c.grant_today.as_ref()?;
    let today_line = if gt.has_activity {
        let time = gt
            .last_at
            .map(|ts| format!(" · {}", fmt::local_hhmm(ts)))
            .unwrap_or_default();
        format!("今日活跃 +{}{time}", fmt::points(gt.activity_total))
    } else if gt.total > 0.0 {
        format!("今日新增 +{} · 非活跃", fmt::points(gt.total))
    } else {
        "今日未获取积分".to_string()
    };
    let week_tail = c
        .grant_week
        .as_ref()
        .filter(|w| w.days > 0)
        .map(|w| format!(" · 近 7 天 {} 天有获取", w.days))
        .unwrap_or_default();
    let open = form.grant_open.contains(&c.id);
    let loading = form.grant_loading.contains(&c.id);

    let mut col = column![
        row![
            column![
                text("积分获取").size(body_px(11.0, u)).color(t.tx2),
                text(format!("{today_line}{week_tail}"))
                    .size(body_px(10.0, u))
                    .color(t.tx3),
            ]
            .spacing(1)
            .width(Length::Fill),
            button(text(if open { "收起" } else { "查看 30 天记录" }).size(body_px(10.0, u)))
                .on_press(Msg::ToggleChannelGrants(c.id.clone()))
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([2, 8]),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    ]
    .spacing(5);

    if open {
        if loading {
            col = col.push(text("正在读取 30 天记录…").size(body_px(10.0, u)).color(t.tx4));
        } else if let Some(list) = form.grant_logs.get(&c.id) {
            if list.is_empty() {
                col = col.push(
                    text("近 30 天暂无积分获取记录")
                        .size(body_px(10.0, u))
                        .color(t.tx4),
                );
            } else {
                for g in crate::ui::detail::grants::sorted_grants(list).into_iter().take(30) {
                    col = col.push(
                        row![
                            text(format!("{} {}", g.day, fmt::local_hhmm(g.ts)))
                                .size(body_px(10.0, u))
                                .color(t.tx3),
                            Space::with_width(Length::Fill),
                            text(format!("+{} 分", fmt::points(g.amount)))
                                .size(body_px(10.5, u))
                                .color(t.ok),
                            text(crate::ui::detail::grants::source_label(&g.source))
                                .size(body_px(9.5, u))
                                .color(t.tx4),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center),
                    );
                }
            }
        }
    }

    Some(
        container(col)
            .padding([6, 8])
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(t.bg3.into()),
                border: Border {
                    color: t.line,
                    width: 1.0,
                    radius: 7.0.into(),
                },
                ..Default::default()
            })
            .into(),
    )
}
