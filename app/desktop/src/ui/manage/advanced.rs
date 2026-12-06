//! Gemini 本机代理与 AI 优惠页（对齐原版 `commander.js`：仅 online 显示折叠引导、严格由 guide_open 控制展开、pairing 等待态与异步启停）。

use iced::widget::{button, column, container, row, Space};
use iced::{Alignment, Border, Element, Length};
use tokenscope_runtime::commander::CommanderSnapshot;

use crate::theme::{self, body_px, card_style, semibold, text_btn, txt as text, Tokens};
use crate::ui::widgets::{dot, switch, DotKind};
use crate::Msg;

const MCP_ADDRESS: &str = "https://mcp.desktopcommander.app/mcp";
const GEMINI_URL: &str = "https://gemini.google.com/app";
const NODE_URL: &str = "https://nodejs.org/en/download/";
const GEMINI_HELP_URL: &str = "https://support.google.com/gemini/answer/17209137?hl=en";

fn phase_label(phase: &str) -> &'static str {
    match phase {
        "stopped" | "" => "代理未启动",
        "starting" => "正在启动代理",
        "preparing" => "正在安装代理依赖",
        "connecting" => "正在连接设备",
        "pairing" => "等待设备验证",
        "online" => "设备已在线",
        "reconnecting" => "正在重连",
        "needs-node" => "需要 Node.js",
        "failed" => "代理运行失败",
        _ => "暂时无法读取代理状态",
    }
}

pub(crate) fn phase_hint(phase: &str) -> &'static str {
    match phase {
        "stopped" | "" => {
            "首次使用需要在浏览器验证这台电脑：点「启动代理」，按提示在验证页登录并核对配对码。"
        }
        "starting" => "正在检查运行环境，通常几秒内完成。",
        "preparing" => "首次下载可能需要几分钟；期间可最小化面板，代理会继续运行。",
        "connecting" => "正在连接 Desktop Commander，请保持网络畅通。",
        "pairing" => "在验证页登录 Desktop Commander，核对两边显示的配对码后确认。",
        "online" => {
            "代理在面板隐藏或进入托盘后继续运行；手机或网页端使用同一 Desktop Commander 账号连接。"
        }
        "reconnecting" => "请检查网络；代理会自动尝试恢复连接，无需手动重启。",
        "needs-node" => {
            "首次安装或 Node 版本过旧：请安装 Node.js 22.12 或更新版本（含 npm），然后重新打开 Grandettoken。"
        }
        "failed" => "检查网络与 Node.js 后点「重试」；若仍失败，停止代理再重新启动。",
        _ => "可点「刷新状态」重新读取代理状态。",
    }
}

pub(crate) fn commander_description<'a>(snap: &'a CommanderSnapshot) -> &'a str {
    let phase = snap.phase.as_str();
    let can_verify = phase == "pairing" && snap.code.is_some() && snap.verification_url.is_some();
    if phase == "failed" && !snap.status.trim().is_empty() {
        snap.status.as_str()
    } else if phase == "pairing" && !can_verify {
        "正在获取配对码和验证地址。"
    } else {
        phase_hint(phase)
    }
}

fn phase_dot(phase: &str) -> DotKind {
    match phase {
        "online" => DotKind::Ok,
        "pairing" | "reconnecting" | "needs-node" | "preparing" | "connecting" | "starting" => {
            DotKind::Warn
        }
        "failed" => DotKind::Bad,
        _ => DotKind::Stale,
    }
}

fn guide_line<'a>(t: Tokens, u: f32, n: &'static str, body: &'static str) -> Element<'a, Msg> {
    row![
        text(n)
            .size(body_px(10.5, u))
            .color(t.ac)
            .width(Length::Fixed(body_px(14.0, u))),
        text(body)
            .size(body_px(11.0, u))
            .color(t.tx2)
            .width(Length::Fill),
    ]
    .spacing(4)
    .align_y(iced::alignment::Vertical::Top)
    .into()
}

pub fn commander_view<'a>(
    t: Tokens,
    u: f32,
    snap: &'a CommanderSnapshot,
    autostart: bool,
    guide_open: bool,
    busy: Option<&'a str>,
) -> Element<'a, Msg> {
    let phase = snap.phase.as_str();
    let can_verify = phase == "pairing" && snap.code.is_some() && snap.verification_url.is_some();
    let mut state_row = row![
        dot(t, phase_dot(phase), u),
        semibold(phase_label(phase), body_px(15.0, u)).color(t.tx),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    if phase == "preparing" {
        if let Some(secs) = snap.elapsed_secs {
            state_row = state_row.push(
                text(format!("已等待 {secs} 秒"))
                    .size(body_px(11.0, u))
                    .color(t.tx3),
            );
        }
    }
    state_row = state_row.push(Space::with_width(Length::Fill)).push(
        button(text("刷新").size(body_px(10.5, u)))
            .on_press(Msg::CommanderRefresh)
            .style(theme::btn_tone(t, theme::BtnTone::Quiet))
            .padding([3, 9]),
    );

    let mut card = column![
        state_row,
        text(commander_description(snap))
            .size(body_px(11.5, u))
            .color(t.tx2),
    ]
    .spacing(8);

    if phase == "pairing" {
        if let Some(code) = &snap.code {
            card = card.push(
                container(
                    row![
                        text("本次配对码").size(body_px(11.0, u)).color(t.tx3),
                        semibold(code, body_px(13.5, u)).color(t.warn),
                        Space::with_width(Length::Fill),
                        button(text("复制").size(body_px(10.5, u)))
                            .on_press(Msg::CommanderCopy(code.clone()))
                            .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                            .padding([2, 7]),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .padding([6, 10])
                .width(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(t.bg3.into()),
                    border: Border {
                        color: t.line2,
                        width: 1.0,
                        radius: 7.0.into(),
                    },
                    ..Default::default()
                }),
            );
        }
    }

    let mut actions = row![].spacing(6).align_y(Alignment::Center);
    if phase == "pairing" {
        let verify_msg = if can_verify {
            snap.verification_url
                .clone()
                .map(Msg::CommanderOpenUrl)
        } else {
            None
        };
        actions = actions.push(
            button(text("打开验证页").size(body_px(11.5, u)))
                .on_press_maybe(verify_msg)
                .style(theme::btn_tone(
                    t,
                    if can_verify {
                        theme::BtnTone::Accent
                    } else {
                        theme::BtnTone::Quiet
                    },
                ))
                .padding([5, 11]),
        );
    }
    if phase == "online" {
        actions = actions.push(
            button(text("打开 Gemini").size(body_px(11.5, u)))
                .on_press(Msg::CommanderOpenUrl(GEMINI_URL.into()))
                .style(theme::btn_tone(t, theme::BtnTone::Accent))
                .padding([5, 11]),
        );
    }
    if phase == "needs-node" {
        actions = actions.push(
            button(text("下载 Node.js").size(body_px(11.5, u)))
                .on_press(Msg::CommanderOpenUrl(NODE_URL.into()))
                .style(theme::btn_tone(t, theme::BtnTone::Accent))
                .padding([5, 11]),
        );
    }
    let toggle_label = busy.unwrap_or(if snap.active {
        "停止代理"
    } else if phase == "needs-node" || phase == "failed" {
        "重试"
    } else {
        "启动代理"
    });
    let toggle_tone = if snap.active || busy.is_some() {
        theme::BtnTone::Quiet
    } else {
        theme::BtnTone::Accent
    };
    actions = actions.push(
        button(text(toggle_label).size(body_px(11.5, u)))
            .on_press_maybe(busy.is_none().then_some(if snap.active {
                Msg::CommanderStop
            } else {
                Msg::CommanderStart
            }))
            .style(theme::btn_tone(t, toggle_tone))
            .padding([5, 11]),
    );
    card = card.push(actions).push(
        text("授权后，Gemini 可通过 Desktop Commander 访问当前 Windows 用户的文件和终端。")
            .size(body_px(10.5, u))
            .color(t.tx4),
    );

    let mut col = column![
        container(card)
            .padding([12, 14])
            .width(Length::Fill)
            .style(move |_| card_style(t)),
    ]
    .spacing(10);

    // 随 Grandettoken 启动开关（统一收进卡片，与主状态卡、日志卡对齐）
    let mut cfg_col = column![
        row![
            column![
                text("随 Grandettoken 启动").size(body_px(12.5, u)).color(t.tx),
                text("修改从下次打开 Grandettoken 生效")
                    .size(body_px(10.5, u))
                    .color(t.tx3),
            ]
            .spacing(2)
            .width(Length::Fill),
            switch(t, u, autostart, Msg::ToggleCommanderAutostart),
        ]
        .align_y(Alignment::Center),
    ]
    .spacing(8);

    // 首次连接 Gemini 折叠引导：仅在 phase == "online" 时渲染，且展开严格只由 guide_open 控制。
    if phase == "online" {
        cfg_col = cfg_col.push(
            container(Space::with_height(Length::Fixed(1.0)))
                .width(Length::Fill)
                .height(Length::Fixed(1.0))
                .style(move |_| container::Style {
                    background: Some(t.line.into()),
                    ..Default::default()
                }),
        );
        cfg_col = cfg_col.push(
            button(
                row![
                    text(if guide_open { "▾" } else { "▸" })
                        .size(body_px(11.0, u))
                        .color(t.tx3),
                    text("首次连接 Gemini 引导").size(body_px(12.0, u)).color(t.tx2),
                    Space::with_width(Length::Fill),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .on_press(Msg::ToggleCommanderGuide)
            .style(text_btn(t))
            .padding([2, 0])
            .width(Length::Fill),
        );
        if guide_open {
            cfg_col = cfg_col.push(
                column![
                    guide_line(
                        t,
                        u,
                        "1",
                        "在 Gemini 网页版打开「自定义（Customize）→ 连接器（Connectors）→ + Custom」。",
                    ),
                    guide_line(t, u, "2", "填入下方 MCP 服务器地址，高级设置留空。"),
                    row![
                        container(text(MCP_ADDRESS).size(body_px(10.5, u)).color(t.tx))
                            .padding([4, 8])
                            .width(Length::Fill)
                            .style(move |_| container::Style {
                                background: Some(t.bg3.into()),
                                border: Border {
                                    color: t.line2,
                                    width: 1.0,
                                    radius: 6.0.into(),
                                },
                                ..Default::default()
                            }),
                        button(text("复制服务器地址").size(body_px(10.5, u)))
                            .on_press(Msg::CopyText(MCP_ADDRESS.into()))
                            .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                            .padding([4, 8]),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                    guide_line(
                        t,
                        u,
                        "3",
                        "用配对时的 Desktop Commander 账号登录，确认授权并在 Gemini 保存。",
                    ),
                    button(text("查看 Gemini 使用条件").size(body_px(10.5, u)))
                        .on_press(Msg::CommanderOpenUrl(GEMINI_HELP_URL.into()))
                        .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                        .padding([3, 8]),
                    text("在新对话输入 @，选择 Desktop Commander Remote MCP，试着发送「列出已连接的设备，告诉我哪些在线」。")
                        .size(body_px(10.5, u))
                        .color(t.tx3),
                ]
                .spacing(5),
            );
        }
    }
    col = col.push(
        container(cfg_col)
            .padding([10, 14])
            .width(Length::Fill)
            .style(move |_| card_style(t)),
    );

    // 常驻运行日志卡（去折叠，直接展示白名单状态行；不含配对码）
    let log_count = snap.logs.len();
    let log_meta = if log_count == 0 {
        "暂无记录".to_string()
    } else {
        format!("最近 {log_count} 条")
    };
    let mut log_head = row![
        semibold("运行日志", body_px(12.5, u)).color(t.tx),
        text(log_meta).size(body_px(10.5, u)).color(t.tx4),
        Space::with_width(Length::Fill),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    if log_count > 0 {
        log_head = log_head.push(
            button(text("复制日志").size(body_px(10.5, u)))
                .on_press(Msg::CopyText(snap.logs.join("\n")))
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([2, 8]),
        );
    }
    let log_body = if snap.logs.is_empty() {
        "暂无运行记录".to_string()
    } else {
        snap.logs.join("\n")
    };
    let log_box = container(
        text(log_body)
            .size(body_px(10.5, u))
            .color(if snap.logs.is_empty() { t.tx4 } else { t.tx2 }),
    )
    .padding([8, 10])
    .width(Length::Fill)
    .style(move |_| container::Style {
        background: Some(t.bg.into()),
        border: Border {
            color: t.line,
            width: 1.0,
            radius: 7.0.into(),
        },
        ..Default::default()
    });
    col = col.push(
        container(column![log_head, log_box].spacing(8))
            .padding([10, 14])
            .width(Length::Fill)
            .style(move |_| card_style(t)),
    );
    col.into()
}

pub fn promo_view<'a>(
    t: Tokens,
    u: f32,
    promo_text: &'a str,
    items: &'a [tokenscope_runtime::promo::PromoItem],
) -> Element<'a, Msg> {
    let mut body = column![
        row![
            text("AI 优惠").size(body_px(13.5, u)).color(t.tx),
            Space::with_width(Length::Fill),
            button(text("立即刷新").size(body_px(11.5, u)))
                .on_press(Msg::FetchPromo)
                .style(theme::btn_tone(t, theme::BtnTone::Accent))
                .padding([4, 10]),
        ]
        .align_y(Alignment::Center),
        text(if promo_text.is_empty() {
            "点击「立即刷新」获取最新优惠"
        } else {
            promo_text
        })
        .size(body_px(12.0, u))
        .color(t.tx2),
    ]
    .spacing(6);
    for item in items {
        body = body.push(
            container(
                column![
                    text(&item.title).size(body_px(12.5, u)).color(t.tx),
                    text(&item.summary).size(body_px(11.0, u)).color(t.tx3),
                    row![
                        button(text("查看详情").size(body_px(10.5, u)))
                            .on_press(Msg::OpenUrl(item.url.clone()))
                            .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                            .padding([2, 7]),
                        button(text("复制链接").size(body_px(10.5, u)))
                            .on_press(Msg::CopyText(item.url.clone()))
                            .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                            .padding([2, 7]),
                    ]
                    .spacing(4),
                ]
                .spacing(3),
            )
            .padding([7, 9])
            .width(Length::Fill)
            .style(move |_| card_style(t)),
        );
    }
    container(body)
        .padding([12, 14])
        .width(Length::Fill)
        .style(move |_| card_style(t))
        .into()
}
