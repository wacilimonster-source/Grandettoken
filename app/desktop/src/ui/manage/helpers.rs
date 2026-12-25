//! 设置索引排序、动态副标题与通用格式化辅助。

use iced::widget::{button, column, container, mouse_area, row, Space};
use iced::{Alignment, Element, Length};
use tokenscope_core::config::Config;
use tokenscope_core::fetch::ChannelView;
use tokenscope_core::view::HomeView;
use tokenscope_runtime::sync_svc::SyncBrief;

use crate::theme::{self, body_px, txt as text, Tokens};
use crate::ui::manage::ManageTab;
use crate::ui::widgets::DotKind;
use crate::Msg;

/// 设置索引 9 项与顺序（「密钥箱」保持第 2 位，按 核心监控 / 本机扩展 / 偏好与系统 三组排布）。
pub const INDEX_TABS: &[ManageTab] = &[
    ManageTab::Channels,
    ManageTab::Vault,
    ManageTab::Checkin,
    ManageTab::Gateway,
    ManageTab::Commander,
    ManageTab::Sync,
    ManageTab::Display,
    ManageTab::Run,
    ManageTab::About,
];

/// 与 `INDEX_TABS` 严格同序的三段分组，供设置索引页绘制轻量分组头。
pub(super) const INDEX_GROUPS: &[(&str, &[ManageTab])] = &[
    ("核心监控", &[ManageTab::Channels, ManageTab::Vault, ManageTab::Checkin]),
    ("本机扩展", &[ManageTab::Gateway, ManageTab::Commander, ManageTab::Sync]),
    ("偏好与系统", &[ManageTab::Display, ManageTab::Run, ManageTab::About]),
];

/// 本机扩展类设置项的实时状态灯（未启动时不显示，保持界面克制）。
pub(super) fn index_service_dot(
    tab: ManageTab,
    services: &tokenscope_runtime::ServiceRuntimeStatus,
    commander: &tokenscope_runtime::commander::CommanderSnapshot,
    sync: &SyncBrief,
) -> Option<DotKind> {
    index_service_dot_at(tab, services, commander, sync, tokenscope_core::fetch::now_ts())
}

pub(super) fn index_service_dot_at(
    tab: ManageTab,
    services: &tokenscope_runtime::ServiceRuntimeStatus,
    commander: &tokenscope_runtime::commander::CommanderSnapshot,
    sync: &SyncBrief,
    now: i64,
) -> Option<DotKind> {
    match tab {
        ManageTab::Gateway => {
            if services.gateway_running {
                Some(DotKind::Ok)
            } else if services.gateway_startup_error.is_some() {
                Some(DotKind::Bad)
            } else {
                None
            }
        }
        ManageTab::Commander => match commander.phase.as_str() {
            "online" => Some(DotKind::Ok),
            "starting" | "preparing" | "connecting" | "pairing" | "reconnecting" => {
                Some(DotKind::Warn)
            }
            "needs-node" | "needsNode" | "failed" => Some(DotKind::Bad),
            _ => None,
        },
        ManageTab::Sync => sync_summary_and_dot(Some(sync), now).1,
        _ => None,
    }
}

pub(super) fn index_title(tab: ManageTab) -> &'static str {
    match tab {
        ManageTab::Index => "设置与管理",
        ManageTab::Channels => "渠道管理",
        ManageTab::Commander => "Gemini 本机代理",
        ManageTab::Checkin => "每日签到",
        ManageTab::Display => "外观与显示",
        ManageTab::Run => "刷新与启动",
        ManageTab::Vault => "密钥箱",
        ManageTab::Gateway => "本地模型网关",
        ManageTab::Sync => "同步到手机",
        ManageTab::Promo => "AI 优惠",
        ManageTab::About => "关于与诊断",
    }
}

pub(super) fn font_name(scale: &str) -> &'static str {
    match scale {
        "lg" => "大",
        "xl" => "特大",
        _ => "标准",
    }
}

pub(super) fn sort_name(sort: &str) -> &'static str {
    match sort {
        "percent" => "剩余百分比",
        "balance" => "余额",
        "dayUsage" => "今日消耗",
        "custom" => "自定义",
        _ => "紧迫度",
    }
}

fn idx_min(sec: u64) -> String {
    format!("{} 分钟", ((sec as f64) / 60.0).round().max(1.0) as u64)
}

/// 索引行实时副标题（对齐原版 `renderManageIndex()`）。
pub(crate) fn index_subtitle(
    tab: ManageTab,
    cfg: &Config,
    channels: &[ChannelView],
    home: Option<&HomeView>,
    sync: &SyncBrief,
) -> String {
    match tab {
        ManageTab::Channels => {
            let n = channels.iter().filter(|c| c.has_key && !c.hidden).count();
            if n > 0 {
                format!("{n} 个渠道")
            } else {
                "尚未配置渠道".into()
            }
        }
        ManageTab::Commander => "在 Gemini 网页版连接这台电脑".into(),
        ManageTab::Checkin => {
            let now = tokenscope_core::fetch::now_ts();
            let mut total = 0usize;
            let mut done = 0usize;
            for def in tokenscope_core::checkin::CHECKINS {
                let entry = cfg.checkin.get(def.id).cloned().unwrap_or_default();
                let hidden = cfg.hidden_channels.iter().any(|h| h == def.id);
                if entry.enabled && !hidden {
                    total += 1;
                    let today = tokenscope_core::checkin::cycle_day(now, def.day_roll_hour);
                    if crate::ui::manage::checkin_text::is_done_today(&entry, &today) {
                        done += 1;
                    }
                }
            }
            if total > 0 {
                let tail = if done >= total { " · 已完成" } else { "" };
                format!("今日 {done}/{total}{tail}")
            } else if let Some(ck) = home.and_then(|h| h.checkin.as_ref()).filter(|ck| ck.total > 0) {
                format!("今日 {}/{}", ck.done, ck.total)
            } else {
                "未开启签到".into()
            }
        }
        ManageTab::Display => {
            let compact = if cfg.compact_enabled { "紧凑条开" } else { "紧凑条关" };
            format!(
                "{}字号 · {compact} · 排序: {}",
                font_name(&cfg.font_scale),
                sort_name(&cfg.sort)
            )
        }
        ManageTab::Run => format!(
            "面板 {} · 折叠 {}{}",
            idx_min(cfg.active_interval_sec),
            idx_min(cfg.idle_interval_sec),
            if cfg.autostart { " · 开机自启" } else { "" }
        ),
        ManageTab::Vault => "查看密钥、端点与当前可用模型".into(),
        ManageTab::Gateway => "汇总模型 · 本机或局域网调用".into(),
        ManageTab::Sync => sync_summary(Some(sync), tokenscope_core::fetch::now_ts()),
        ManageTab::About => {
            let last = cfg
                .last_check_at
                .filter(|t| *t > 0)
                .map(fmt_date)
                .unwrap_or_else(|| "从未".into());
            format!("v{} · 上次检查 {last}", env!("CARGO_PKG_VERSION"))
        }
        _ => String::new(),
    }
}

fn fmt_date(ts: i64) -> String {
    use chrono::{Local, TimeZone};
    Local
        .timestamp_opt(ts, 0)
        .single()
        .map(|d| d.format("%Y/%m/%d").to_string())
        .unwrap_or_else(|| "从未".into())
}

pub(crate) fn fmt_datetime(ts: i64) -> String {
    use chrono::{Local, TimeZone};
    Local
        .timestamp_opt(ts, 0)
        .single()
        .map(|d| d.format("%Y/%m/%d %H:%M:%S").to_string())
        .unwrap_or_else(|| "从未".into())
}

pub(super) fn fmt_bytes(bytes: u64) -> String {
    if bytes == 0 {
        "空".into()
    } else if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn until_time(ts: i64, now: i64) -> String {
    let delta = (ts - now).max(0);
    if delta < 60 {
        format!("{delta} 秒后")
    } else if delta < 3600 {
        format!("{} 分钟后", (delta + 59) / 60)
    } else {
        format!("{} 小时后", (delta + 3599) / 3600)
    }
}

fn is_unloaded_brief(s: &SyncBrief) -> bool {
    !s.configured
        && !s.enabled
        && s.relay_id.is_none()
        && s.interval_sec == 0
        && s.last_error.is_none()
        && !s.has_github
        && !s.has_key
        && !s.has_source
        && s.last_upload_at.is_none()
        && s.next_allowed_at.is_none()
        && !s.needs_reauth
        && s.load_error.is_none()
}

/// 对齐原版 `app-manage.js:409-431` 全部 11 种状态分支与优先级；文案与状态灯共用单一真源。
pub(crate) fn sync_summary(sync: Option<&SyncBrief>, now: i64) -> String {
    sync_summary_and_dot(sync, now).0
}

fn sync_summary_and_dot(sync: Option<&SyncBrief>, now: i64) -> (String, Option<DotKind>) {
    let Some(s) = sync else {
        return ("打开查看 · 手机只读".into(), None);
    };
    if s.load_error.is_some() {
        return ("同步设置读取失败 · 点击重试".into(), Some(DotKind::Warn));
    }
    if is_unloaded_brief(s) {
        return ("打开查看 · 手机只读".into(), None);
    }
    if s.needs_reauth {
        return ("GitHub 授权已失效 · 请重新授权".into(), Some(DotKind::Warn));
    }
    if let Some(next) = s.next_allowed_at.filter(|&t| t > now) {
        return (
            format!("限流中 · {}重试", until_time(next, now)),
            Some(DotKind::Warn),
        );
    }
    if !s.configured && s.relay_id.is_none() {
        let txt = if s.has_github {
            "未建组 · 已连接 GitHub"
        } else {
            "未启用 · 手机只读"
        };
        return (txt.into(), None);
    }
    if !s.has_key {
        return ("同步码读取失败 · 请找回旧组".into(), Some(DotKind::Bad));
    }
    if !s.has_source {
        return ("本机发布来源缺失 · 已暂停".into(), Some(DotKind::Warn));
    }
    if !s.has_github {
        return ("已暂停 · GitHub 未连接".into(), Some(DotKind::Warn));
    }
    if !s.enabled {
        return ("已暂停 · 手机只读".into(), Some(DotKind::Off));
    }
    if let Some(err) = s.last_error.as_deref().filter(|e| !e.is_empty()) {
        let short: String = err.chars().take(42).collect();
        return (format!("发布失败 · {short}"), Some(DotKind::Bad));
    }
    let txt = match s.last_upload_at.filter(|&ts| ts > 0) {
        Some(ts) => format!("已开启 · 上次 {}", crate::ui::fmt::age_text(ts, now)),
        None => "已开启 · 等待首次发布".into(),
    };
    (txt, Some(DotKind::Ok))
}

/// 等宽 2 列选择网格（铺满横向宽度、单行截断、奇数末项补占位，全管理页统一口径）。
pub(super) fn pick_grid_2<'a, T>(
    t: Tokens,
    u: f32,
    items: &[T],
    render_item: impl Fn(&T) -> (String, bool, Msg, Option<Msg>),
) -> Element<'a, Msg> {
    let mut grid = column![].spacing(5).width(Length::Fill);
    for pair in items.chunks(2) {
        let mut line = row![].spacing(6).width(Length::Fill).align_y(Alignment::Center);
        for item in pair {
            let (label, on, on_press, on_right) = render_item(item);
            let btn = button(
                text(label)
                    .size(body_px(11.0, u))
                    .wrapping(iced::widget::text::Wrapping::None),
            )
            .on_press(on_press)
            .style(theme::btn_tone(
                t,
                if on {
                    theme::BtnTone::Chip(true)
                } else {
                    theme::BtnTone::Quiet
                },
            ))
            .padding([5, 9]);
            let cell: Element<'a, Msg> = if let Some(right_msg) = on_right {
                container(mouse_area(btn.width(Length::Fill)).on_right_press(right_msg))
                    .width(Length::FillPortion(1))
                    .into()
            } else {
                btn.width(Length::FillPortion(1)).into()
            };
            line = line.push(cell);
        }
        if pair.len() == 1 {
            line = line.push(Space::with_width(Length::FillPortion(1)));
        }
        grid = grid.push(line);
    }
    grid.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_groups_flatten_exactly_to_index_tabs_with_vault_second() {
        let flat: Vec<ManageTab> = INDEX_GROUPS
            .iter()
            .flat_map(|(_, tabs)| tabs.iter().copied())
            .collect();
        assert_eq!(flat.as_slice(), INDEX_TABS);
        assert_eq!(INDEX_TABS[0], ManageTab::Channels);
        assert_eq!(INDEX_TABS[1], ManageTab::Vault);
    }

    #[test]
    fn service_dots_reflect_running_warning_and_error_states() {
        let mut services = tokenscope_runtime::ServiceRuntimeStatus::default();
        let mut commander = tokenscope_runtime::commander::CommanderSnapshot::default();
        let mut sync = SyncBrief::default();

        assert_eq!(index_service_dot(ManageTab::Gateway, &services, &commander, &sync), None);
        services.gateway_running = true;
        assert_eq!(
            index_service_dot(ManageTab::Gateway, &services, &commander, &sync),
            Some(DotKind::Ok)
        );
        services.gateway_running = false;
        services.gateway_startup_error = Some("port in use".into());
        assert_eq!(
            index_service_dot(ManageTab::Gateway, &services, &commander, &sync),
            Some(DotKind::Bad)
        );

        commander.phase = "pairing".into();
        assert_eq!(
            index_service_dot(ManageTab::Commander, &services, &commander, &sync),
            Some(DotKind::Warn)
        );
        commander.phase = "online".into();
        assert_eq!(
            index_service_dot(ManageTab::Commander, &services, &commander, &sync),
            Some(DotKind::Ok)
        );

        sync.needs_reauth = true;
        assert_eq!(
            index_service_dot_at(ManageTab::Sync, &services, &commander, &sync, 1_000),
            Some(DotKind::Warn)
        );
    }

    #[test]
    fn sync_service_dot_matches_every_sync_summary_branch() {
        let services = tokenscope_runtime::ServiceRuntimeStatus::default();
        let commander = tokenscope_runtime::commander::CommanderSnapshot::default();
        let now = 2_000_000;
        let base_ok = || SyncBrief {
            configured: true,
            enabled: true,
            has_github: true,
            has_key: true,
            has_source: true,
            ..Default::default()
        };

        // 正常运行
        assert_eq!(index_service_dot_at(ManageTab::Sync, &services, &commander, &base_ok(), now), Some(DotKind::Ok));
        // 未建组
        assert_eq!(index_service_dot_at(ManageTab::Sync, &services, &commander, &SyncBrief::default(), now), None);
        // 限流
        let mut s = base_ok();
        s.next_allowed_at = Some(now + 120);
        assert_eq!(index_service_dot_at(ManageTab::Sync, &services, &commander, &s, now), Some(DotKind::Warn));
        // 缺发布来源
        let mut s = base_ok();
        s.has_source = false;
        assert_eq!(index_service_dot_at(ManageTab::Sync, &services, &commander, &s, now), Some(DotKind::Warn));
        // 缺 GitHub 连接
        let mut s = base_ok();
        s.has_github = false;
        assert_eq!(index_service_dot_at(ManageTab::Sync, &services, &commander, &s, now), Some(DotKind::Warn));
        // 同步码读取失败
        let mut s = base_ok();
        s.has_key = false;
        assert_eq!(index_service_dot_at(ManageTab::Sync, &services, &commander, &s, now), Some(DotKind::Bad));
        // 手动暂停
        let mut s = base_ok();
        s.enabled = false;
        assert_eq!(index_service_dot_at(ManageTab::Sync, &services, &commander, &s, now), Some(DotKind::Off));
        // 上次发布失败
        let mut s = base_ok();
        s.last_error = Some("network".into());
        assert_eq!(index_service_dot_at(ManageTab::Sync, &services, &commander, &s, now), Some(DotKind::Bad));
        // 读取配置失败
        let mut s = base_ok();
        s.load_error = Some("db".into());
        assert_eq!(index_service_dot_at(ManageTab::Sync, &services, &commander, &s, now), Some(DotKind::Warn));
    }
}
