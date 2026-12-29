//! 渠道管理页子模块：可折叠的「新增 / 编辑自定义渠道」表单（基础项 + 可折叠高级项）。

use iced::widget::{button, column, container, row, text_input, Space};
use iced::{Alignment, Element, Length};

use crate::theme::{self, body_px, card_style, semibold, text_btn, txt as text, Tokens};
use crate::ui::manage::channels::ChannelFormState;
use crate::ui::manage::ManageUiMsg;
use crate::Msg;

fn label<'a>(t: Tokens, u: f32, s: &'a str) -> Element<'a, Msg> {
    text(s).size(body_px(10.5, u)).color(t.tx3).into()
}

/// 可折叠的「新增 / 编辑自定义渠道」表单（基础项直观呈现，低频协议项折叠收起）。
pub(super) fn custom_box<'a>(t: Tokens, u: f32, form: &'a ChannelFormState) -> Element<'a, Msg> {
    let editing = form.custom_editing_id.is_some();
    let title = if editing {
        "编辑自定义渠道"
    } else {
        "新增自定义渠道"
    };
    let head_row = row![
        text(if form.custom_box_open { "▾" } else { "▸" })
            .size(body_px(11.5, u))
            .color(t.tx3),
        semibold(title, body_px(12.5, u)).color(t.tx),
        Space::with_width(Length::Fill),
        text(if editing {
            "修改取数参数后建议先测试"
        } else {
            "先测试通过再保存"
        })
        .size(body_px(10.5, u))
        .color(t.tx4),
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    let head = button(head_row)
        .on_press(Msg::ToggleCustomBox)
        .style(text_btn(t))
        .padding([3, 2])
        .width(Length::Fill);

    let mut col = column![head].spacing(6);
    if !form.custom_box_open {
        return container(col)
            .padding([8, 12])
            .width(Length::Fill)
            .style(move |_| card_style(t))
            .into();
    }
    let tested = form.custom_tested_rev == Some(form.custom_rev);
    let testing = form.custom_testing_rev.is_some();
    let saving = form.custom_saving_rev.is_some();
    let can_save = tested && !saving;
    let submit_msg = if can_save {
        Msg::SubmitCustomChannel
    } else {
        Msg::TestCustomChannel
    };
    let field = |label_text: &'a str, placeholder: &'a str, value: &'a str, msg: fn(String) -> Msg| {
        row![
            label(t, u, label_text),
            text_input(placeholder, value)
                .on_input(msg)
                .on_submit(submit_msg.clone())
                .width(Length::Fill)
                .style(theme::input_style(t)),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
    };
    let method_cur = if form.custom_method.trim().eq_ignore_ascii_case("POST") {
        "POST"
    } else {
        "GET"
    };

    col = col
        .push(field("名称", "如 我的中转站", &form.custom_name, Msg::CustomName))
        .push(field("取数地址", "https://...", &form.custom_url, Msg::CustomUrl))
        .push(field("字段路径", "data.quota（探活模式可留空）", &form.custom_path, Msg::CustomPath))
        .push(
            text_input(
                if editing {
                    "API 密钥（留空 = 保持当前密钥）"
                } else {
                    "API 密钥"
                },
                &form.custom_key,
            )
            .on_input(Msg::CustomKey)
            .on_submit(submit_msg.clone())
            .secure(true)
            .style(theme::input_style(t)),
        )
        .push(
            button(
                row![
                    text(if form.custom_adv_open { "▾" } else { "▸" })
                        .size(body_px(10.0, u))
                        .color(t.tx3),
                    text("高级选项（简称 / 颜色 / POST / 单位 / 换算 / 探活）")
                        .size(body_px(10.5, u))
                        .color(t.tx3),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            )
            .on_press(Msg::Manage(ManageUiMsg::ToggleCustomAdv))
            .style(text_btn(t))
            .padding([2, 0]),
        );

    if form.custom_adv_open {
        let mut unit_row = row![label(t, u, "单位")].spacing(4).align_y(Alignment::Center);
        for unit in ["CNY", "USD", "credits", "%"] {
            let on = form.custom_unit.trim() == unit
                || (unit == "CNY" && form.custom_unit.trim().is_empty());
            unit_row = unit_row.push(
                button(text(unit).size(body_px(10.5, u)))
                    .on_press(Msg::CustomUnit(unit.into()))
                    .style(theme::btn_tone(
                        t,
                        if on {
                            theme::BtnTone::Chip(true)
                        } else {
                            theme::BtnTone::Quiet
                        },
                    ))
                    .padding([2, 7]),
            );
        }
        col = col
            .push(
                row![
                    field("简称", "1–2 字", &form.custom_short, Msg::CustomShort),
                    field("颜色", "#5b8def", &form.custom_color, Msg::CustomColor),
                ]
                .spacing(6),
            )
            .push(
                row![
                    label(t, u, "方法"),
                    button(text("GET").size(body_px(10.5, u)))
                        .on_press(Msg::CustomMethod("GET".into()))
                        .style(theme::btn_tone(
                            t,
                            if method_cur == "GET" {
                                theme::BtnTone::Chip(true)
                            } else {
                                theme::BtnTone::Quiet
                            },
                        ))
                        .padding([2, 8]),
                    button(text("POST").size(body_px(10.5, u)))
                        .on_press(Msg::CustomMethod("POST".into()))
                        .style(theme::btn_tone(
                            t,
                            if method_cur == "POST" {
                                theme::BtnTone::Chip(true)
                            } else {
                                theme::BtnTone::Quiet
                            },
                        ))
                        .padding([2, 8]),
                    field("换算倍数", "1", &form.custom_scale, Msg::CustomScale),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        if method_cur == "POST" {
            col = col.push(field(
                "POST 请求体",
                "JSON，{key} 会替换成密钥",
                &form.custom_body,
                Msg::CustomBody,
            ));
        }
        col = col
            .push(unit_row)
            .push(field("探活地址", "留空用取数地址", &form.custom_probe_url, Msg::CustomProbeUrl))
            .push(
                row![
                    button(
                        text(if form.custom_probe_only {
                            "探活模式:开"
                        } else {
                            "探活模式:关"
                        })
                        .size(body_px(10.5, u)),
                    )
                    .on_press(Msg::ToggleCustomProbeOnly)
                    .style(theme::chip_btn_style(t, form.custom_probe_only))
                    .padding([2, 7]),
                    text("探活模式只验通不通，不解析余额")
                        .size(body_px(10.0, u))
                        .color(t.tx4),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
    }

    if let Some(report) = &form.custom_test_report {
        col = col.push(
            text(if report.ok {
                let amount = report
                    .remaining
                    .map(|v| format!(" · 读到 {v} {}", report.unit))
                    .unwrap_or_default();
                let endpoint = report
                    .url_used
                    .as_ref()
                    .map(|url| format!(" · {url}"))
                    .unwrap_or_default();
                format!("✓ 测试通过 · {}ms{amount}{endpoint}", report.elapsed_ms)
            } else {
                format!("✗ 测试失败：{}", report.error.clone().unwrap_or_default())
            })
            .size(body_px(11.0, u))
            .color(if report.ok { t.ok } else { t.bad }),
        );
    }
    let mut act_row = row![
        button(text(if testing { "测试中…" } else { "测试连接" }).size(body_px(11.5, u)))
            .on_press_maybe((!saving && !testing).then_some(Msg::TestCustomChannel))
            .style(theme::btn_style(t, false))
            .padding([5, 10]),
        button(
            text(if saving {
                "保存中…"
            } else if tested {
                if editing { "保存修改" } else { "保存自定义渠道" }
            } else {
                "先测试才能保存"
            })
            .size(body_px(11.5, u)),
        )
        .on_press_maybe(can_save.then_some(Msg::SubmitCustomChannel))
        .style(theme::btn_tone(
            t,
            if tested {
                theme::BtnTone::Accent
            } else {
                theme::BtnTone::Quiet
            },
        ))
        .padding([5, 12]),
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    if editing {
        act_row = act_row.push(
            button(text("取消编辑").size(body_px(11.0, u)))
                .on_press(Msg::Manage(ManageUiMsg::CustomCancelEdit))
                .style(text_btn(t))
                .padding([4, 7]),
        );
    }
    act_row = act_row
        .push(Space::with_width(Length::Fill))
        .push(
            text(if testing { "" } else { form.feedback.as_str() })
                .size(body_px(10.5, u))
                .color(t.tx2),
        );
    col = col.push(act_row);
    container(col)
        .padding([10, 12])
        .width(Length::Fill)
        .style(move |_| card_style(t))
        .into()
}
