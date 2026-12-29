//! 关于与诊断页（版本 / 分享下载 / 诊断与日志 / 底部隐私提示）。

use iced::widget::{button, column, container, row, Space};
use iced::{Alignment, Element, Length};
use tokenscope_core::config::Config;
use tokenscope_runtime::updater::UpdateState;

use crate::overlay_state::{update_progress_text, UpdatePhase};
use crate::run_state::RunState;
use crate::theme::{self, body_px, card_style, px, semibold, txt as text, Tokens};
use crate::ui::manage::helpers::{fmt_bytes, fmt_datetime};
use crate::ui::smooth_scroll::vscroll_shrink;
use crate::ui::widgets::{progress, switch};
use crate::Msg;

pub struct AboutCtx<'a> {
    pub cfg: &'a Config,
    pub state: &'a RunState,
    pub update: Option<&'a UpdateState>,
    pub update_phase: UpdatePhase,
    pub update_msg: &'a str,
    pub update_progress: Option<(u64, Option<u64>)>,
    pub log_tail: &'a str,
}

fn section<'a>(t: Tokens, u: f32, title: &'a str) -> Element<'a, Msg> {
    container(semibold(title, body_px(12.0, u)).color(t.tx2))
        .padding(iced::Padding {
            top: px(10.0, u),
            right: 0.0,
            bottom: px(4.0, u),
            left: 0.0,
        })
        .into()
}

fn divider<'a>(t: Tokens) -> Element<'a, Msg> {
    container(Space::with_height(Length::Fixed(1.0)))
        .width(Length::Fill)
        .height(Length::Fixed(1.0))
        .style(move |_| container::Style {
            background: Some(t.line.into()),
            ..Default::default()
        })
        .into()
}

pub fn view<'a>(t: Tokens, u: f32, ctx: AboutCtx<'a>) -> Element<'a, Msg> {
    let s = ctx.state;
    let last_check = ctx
        .cfg
        .last_check_at
        .filter(|ts| *ts > 0)
        .map(fmt_datetime)
        .unwrap_or_else(|| "从未".into());

    let mut col = column![
        section(t, u, "版本"),
        row![
            column![
                row![
                    semibold("Grandettoken", body_px(13.0, u)).color(t.tx),
                    text(format!("v{}", env!("CARGO_PKG_VERSION")))
                        .size(body_px(11.5, u))
                        .color(t.tx3),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
                text(format!("上次检查：{last_check}"))
                    .size(body_px(10.5, u))
                    .color(t.tx3),
            ]
            .spacing(2)
            .width(Length::Fill),
            button(text("检查更新").size(body_px(11.5, u)))
                .on_press(Msg::CheckUpdate)
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([5, 11]),
        ]
        .align_y(Alignment::Center),
    ]
    .spacing(6);

    if !ctx.update_msg.is_empty() {
        col = col.push(
            text(ctx.update_msg)
                .size(body_px(11.0, u))
                .color(if ctx.update.is_some_and(|u| u.error.is_some()) {
                    t.bad
                } else {
                    t.tx2
                }),
        );
    }

    if let Some(st) = ctx
        .update
        .filter(|st| st.available && (!s.about_update_dismissed || ctx.update_phase.is_busy()))
    {
        let busy = ctx.update_phase.is_busy();
        let go_label = match ctx.update_phase {
            UpdatePhase::Failed => "重试更新",
            UpdatePhase::Installing => "安装中…",
            UpdatePhase::Downloading => "下载中…",
            _ => "立即更新",
        };
        let notes = if st.notes.trim().is_empty() {
            "本次更新没有附加说明。"
        } else {
            st.notes.as_str()
        };
        let mut up = column![
            row![
                semibold(format!("v{}", st.version), body_px(13.5, u)).color(t.tx),
                text(st.date.clone().unwrap_or_default())
                    .size(body_px(10.5, u))
                    .color(t.tx3),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            container(vscroll_shrink(t, text(notes).size(body_px(11.0, u)).color(t.tx2)))
                .width(Length::Fill)
                .max_height(px(140.0, u)),
        ]
        .spacing(6);
        if busy {
            let ratio = if ctx.update_phase == UpdatePhase::Installing {
                1.0
            } else {
                ctx.update_progress
                    .and_then(|(got, total)| {
                        total.filter(|t| *t > 0).map(|t| (got as f32 / t as f32).clamp(0.0, 1.0))
                    })
                    .unwrap_or(0.0)
            };
            up = up.push(progress(t, ratio, t.ac, px(4.0, u)));
            let prog = update_progress_text(ctx.update_phase, ctx.update_progress);
            if !prog.is_empty() {
                up = up.push(text(prog).size(body_px(10.5, u)).color(t.tx2));
            }
        } else if ctx.update_phase == UpdatePhase::Failed {
            let fail_txt = if ctx.update_msg.is_empty() {
                "上次下载未完成，点「重试更新」继续".to_string()
            } else {
                format!("上次下载未完成 · {}", ctx.update_msg)
            };
            up = up.push(text(fail_txt).size(body_px(10.5, u)).color(t.bad));
        }
        up = up.push(
            row![
                button(text(go_label).size(body_px(11.5, u)))
                    .on_press_maybe((!busy).then_some(Msg::UpdateInstall))
                    .style(theme::btn_tone(t, theme::BtnTone::Accent))
                    .padding([5, 11]),
                button(text("跳过此版本").size(body_px(11.5, u)))
                    .on_press_maybe((!busy).then_some(Msg::SkipUpdateVersion))
                    .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                    .padding([5, 10]),
                button(text("稍后").size(body_px(11.5, u)))
                    .on_press_maybe((!busy).then_some(Msg::DismissAboutUpdate))
                    .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                    .padding([5, 10]),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        );
        col = col.push(
            container(up)
                .padding([10, 12])
                .width(Length::Fill)
                .style(move |_| card_style(t)),
        );
    }

    col = col.push(divider(t));
    col = col.push(section(t, u, "分享下载"));
    col = col.push(
        text("复制最新正式版的安装包直链，可直接发送给别人。")
            .size(body_px(10.5, u))
            .color(t.tx3),
    );
    let win_busy = s.share_busy.as_deref() == Some("windows");
    let and_busy = s.share_busy.as_deref() == Some("android");
    col = col.push(
        row![
            column![
                text("Windows 安装包").size(body_px(12.5, u)).color(t.tx),
                text("适用于 64 位 Windows").size(body_px(10.5, u)).color(t.tx3),
            ]
            .spacing(1)
            .width(Length::Fill),
            button(
                text(if win_busy { "正在获取…" } else { "复制下载直链" }).size(body_px(11.0, u)),
            )
            .on_press_maybe(s.share_busy.is_none().then_some(Msg::CopyShareLink("windows".into())))
            .style(theme::btn_tone(t, theme::BtnTone::Quiet))
            .padding([4, 10]),
        ]
        .align_y(Alignment::Center),
    );
    col = col.push(
        row![
            column![
                text("安卓 APK").size(body_px(12.5, u)).color(t.tx),
                text("手机端安装包").size(body_px(10.5, u)).color(t.tx3),
            ]
            .spacing(1)
            .width(Length::Fill),
            button(
                text(if and_busy { "正在获取…" } else { "复制下载直链" }).size(body_px(11.0, u)),
            )
            .on_press_maybe(s.share_busy.is_none().then_some(Msg::CopyShareLink("android".into())))
            .style(theme::btn_tone(t, theme::BtnTone::Quiet))
            .padding([4, 10]),
        ]
        .align_y(Alignment::Center),
    );

    col = col.push(divider(t));
    col = col.push(section(t, u, "诊断与日志"));
    col = col.push(
        text("接口与本机体检结果、排查日志均不含任何密钥。")
            .size(body_px(10.5, u))
            .color(t.tx3),
    );
    let path_str = if s.log_path.is_empty() {
        "—"
    } else {
        s.log_path.as_str()
    };
    let size_label = if s.log_enabled {
        fmt_bytes(s.log_size)
    } else {
        "已关闭".into()
    };
    col = col.push(
        column![
            text(path_str).size(body_px(10.0, u)).color(t.tx3),
            text(format!(
                "大小 {size_label} · 会话 {}",
                if s.log_session.is_empty() { "—" } else { s.log_session.as_str() }
            ))
            .size(body_px(10.0, u))
            .color(t.tx4),
        ]
        .spacing(2),
    );
    let mut diag_acts = row![
        button(
            text(if s.diag_busy { "体检中…" } else { "运行体检" }).size(body_px(11.5, u)),
        )
        .on_press_maybe((!s.diag_busy).then_some(Msg::RunDiagnostic))
        .style(theme::btn_tone(t, theme::BtnTone::Accent))
        .padding([4, 11]),
        button(
            text(if s.export_busy { "复制中…" } else { "复制诊断包" }).size(body_px(11.0, u)),
        )
        .on_press_maybe((!s.export_busy).then_some(Msg::DiagExport))
        .style(theme::btn_tone(t, theme::BtnTone::Quiet))
        .padding([4, 10]),
    ]
    .spacing(5)
    .align_y(Alignment::Center);
    if !s.report.is_empty() {
        diag_acts = diag_acts.push(
            button(text("复制体检报告").size(body_px(11.0, u)))
                .on_press(Msg::CopyDiagReport)
                .style(theme::btn_tone(t, theme::BtnTone::Quiet))
                .padding([4, 9]),
        );
    }
    col = col.push(diag_acts);
    let mut log_ops = row![
        button(
            text(if s.log_copy_busy { "读取中…" } else { "复制最近日志" })
                .size(body_px(11.0, u)),
        )
        .on_press_maybe((!s.log_copy_busy).then_some(Msg::CopyDiagLog))
        .style(theme::btn_tone(t, theme::BtnTone::Quiet))
        .padding([4, 9]),
        button(text("打开目录").size(body_px(11.0, u)))
            .on_press(Msg::OpenLogDir)
            .style(theme::btn_tone(t, theme::BtnTone::Quiet))
            .padding([4, 9]),
        button(
            text(if s.clear_confirm { "确认清空" } else { "清空日志" }).size(body_px(11.0, u)),
        )
        .on_press(Msg::ClearDiagLog)
        .style(theme::btn_tone(
            t,
            if s.clear_confirm {
                theme::BtnTone::Danger
            } else {
                theme::BtnTone::Quiet
            },
        ))
        .padding([4, 9]),
    ]
    .spacing(5)
    .align_y(Alignment::Center);
    if s.clear_confirm {
        log_ops = log_ops.push(
            button(text("取消").size(body_px(11.0, u)))
                .on_press(Msg::Manage(
                    crate::ui::manage::ManageUiMsg::AboutCancelClearLog,
                ))
                .style(theme::text_btn(t))
                .padding([4, 6]),
        );
    }
    col = col.push(log_ops);
    if !s.note.is_empty() {
        let is_err_note = s.note.contains("失败") || s.note.contains("错误");
        col = col.push(
            text(&s.note)
                .size(body_px(10.5, u))
                .color(if is_err_note { t.bad } else { t.tx2 }),
        );
    }
    if !s.report.is_empty() {
        col = col.push(
            container(
                column![
                    row![
                        text("体检报告").size(body_px(10.5, u)).color(t.tx3),
                        Space::with_width(Length::Fill),
                        button(text("收起").size(body_px(10.0, u)))
                            .on_press(Msg::Manage(
                                crate::ui::manage::ManageUiMsg::AboutCloseReport,
                            ))
                            .style(theme::text_btn(t))
                            .padding([1, 5]),
                    ]
                    .align_y(Alignment::Center),
                    container(vscroll_shrink(
                        t,
                        text(&s.report).size(body_px(10.0, u)).color(t.tx2),
                    ))
                    .width(Length::Fill)
                    .max_height(px(180.0, u)),
                ]
                .spacing(4),
            )
            .padding([8, 10])
            .width(Length::Fill)
            .style(move |_| card_style(t)),
        );
    }
    col = col.push(
        row![
            column![
                text("详细日志").size(body_px(12.0, u)).color(t.tx),
                text("连成功的请求也记").size(body_px(10.0, u)).color(t.tx3),
            ]
            .spacing(1)
            .width(Length::Fill),
            switch(t, u, s.verbose, Msg::ToggleDiagVerbose),
        ]
        .align_y(Alignment::Center),
    );
    if !s.log_enabled {
        col = col.push(
            text("日志已被环境变量 TOKENSCOPE_NODIAG 关闭；去掉变量并重启后恢复记录。")
                .size(body_px(10.5, u))
                .color(t.bad),
        );
    }
    if !ctx.log_tail.is_empty() {
        col = col.push(
            container(
                column![
                    row![
                        text("最近日志预览").size(body_px(10.5, u)).color(t.tx3),
                        Space::with_width(Length::Fill),
                        button(text("收起").size(body_px(10.0, u)))
                            .on_press(Msg::Manage(
                                crate::ui::manage::ManageUiMsg::AboutCloseLogTail,
                            ))
                            .style(theme::text_btn(t))
                            .padding([1, 5]),
                    ]
                    .align_y(Alignment::Center),
                    container(vscroll_shrink(
                        t,
                        text(ctx.log_tail).size(body_px(9.5, u)).color(t.tx3),
                    ))
                    .width(Length::Fill)
                    .max_height(px(180.0, u)),
                ]
                .spacing(4),
            )
            .padding([8, 10])
            .width(Length::Fill)
            .style(move |_| card_style(t)),
        );
    }

    col = col.push(divider(t));
    col = col.push(
        text("密钥仅存 Windows 凭据管理器，配置与快照库均保存在本机。")
            .size(body_px(10.5, u))
            .color(t.tx3),
    );
    col.into()
}
