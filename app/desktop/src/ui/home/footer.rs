//! 底栏：左侧优惠 + 更新入口；右侧代理/网关状态图标、布局分段器、设置、退出。
//! 字号与几何对齐原版 `.foot`：所有入口共用 `max(12px, 12u)`；
//! 代理/网关沿用原版的「一枚图标 = 形状 + 颜色」表示状态，不另加状态点。

use iced::widget::{button, column, container, row, tooltip};
use iced::{Alignment, Border, Color, Element, Length};
use tokenscope_runtime::commander::CommanderSnapshot;
use tokenscope_runtime::ServiceRuntimeStatus;

use crate::icons::{png_icon_tinted, PngIcon};
use crate::theme::{body_px, px, semibold, text_btn, text_btn_on, txt as text, Tokens};
use crate::ui::manage::ManageTab;
use crate::ui::widgets::tall_button;
use crate::window_form::PanelLayout;
use crate::Msg;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FooterActive {
    Home,
    Promo,
    Settings,
    Commander,
    Gateway,
}

pub struct FooterCtx<'a> {
    pub active: FooterActive,
    pub layout: PanelLayout,
    pub commander: &'a CommanderSnapshot,
    pub services: &'a ServiceRuntimeStatus,
    pub promo_new: usize,
    pub promo_failed: bool,
    pub update_version: Option<&'a str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SvcTone {
    Ok,
    Warn,
    Bad,
    Off,
    Unknown,
}

/// 将 `commander.phase` 映射为 5 态服务灯与中文提示（对齐 `app-services.js:12-23`）。
pub fn commander_lamp_state(phase: &str) -> (SvcTone, &'static str, &'static str) {
    match phase {
        "stopped" => (SvcTone::Off, "已停止", "在设置页启动"),
        "starting" => (SvcTone::Warn, "正在启动", ""),
        "preparing" => (SvcTone::Warn, "正在安装依赖", "首次下载可能需要几分钟"),
        "connecting" => (SvcTone::Warn, "正在连接", ""),
        "pairing" => (SvcTone::Warn, "等待设备验证", "在设置页获取配对码"),
        "online" => (SvcTone::Ok, "设备已在线", ""),
        "reconnecting" => (SvcTone::Warn, "正在重连", "网络恢复后自动重连"),
        "needs-node" | "needsNode" => (
            SvcTone::Bad,
            "缺少 Node.js",
            "需要 Node.js 22.12 或更高版本",
        ),
        "failed" => (SvcTone::Bad, "运行失败", "进入设置查看原因"),
        _ => (SvcTone::Unknown, "状态未知", "可稍后重试或进入设置查看"),
    }
}

/// 图标形状即状态（`app-services.js` 的 `ICONS`）：运行=电源、停止=电源斜杠、过渡=刷新、失败=告警、未知=信息。
fn svc_icon(tone: SvcTone) -> PngIcon {
    match tone {
        SvcTone::Ok => PngIcon::SvcPower,
        SvcTone::Off => PngIcon::SvcPowerOff,
        SvcTone::Warn => PngIcon::SvcRefresh,
        SvcTone::Bad => PngIcon::SvcAlert,
        SvcTone::Unknown => PngIcon::SvcInfo,
    }
}

/// 图标颜色即结论（原版 `.svc[data-tone]`）：正常绿、过渡琥珀、失败红、停止与未知灰。
fn svc_color(t: Tokens, tone: SvcTone) -> Color {
    match tone {
        SvcTone::Ok => t.ok,
        SvcTone::Warn => t.warn,
        SvcTone::Bad => t.bad,
        SvcTone::Off | SvcTone::Unknown => t.tx4,
    }
}

/// 优惠入口文案（`promo-page.js` 的 `promoEntry.textContent`）：有新条目、更新失败、平常三种。
fn promo_label(new: usize, failed: bool) -> String {
    if new > 0 {
        format!("优惠 · {} 条新", promo_count_label(new))
    } else if failed {
        "优惠 · 更新失败".into()
    } else {
        "优惠".into()
    }
}

pub fn view<'a>(t: Tokens, u: f32, ctx: FooterCtx<'a>) -> Element<'a, Msg> {
    // 原版 `.foot`：`font-size:max(12px,calc(12px*u))`，入口、服务名、分段器与按钮共用同一字号。
    let font = body_px(12.0, u);
    let gap = px(8.0, u);

    let promo = {
        let active = ctx.active == FooterActive::Promo;
        let has_new = ctx.promo_new > 0;
        let mut content = row![].align_y(Alignment::Center).spacing(4.0);
        if has_new {
            // 原版 `.promo-entry.has-new:before`：8px 圆点，不随字号缩放。
            content = content.push(text("●").size(8.0).color(if active { t.btn_text } else { t.ac }));
        }
        let label_color = if active { t.btn_text } else if has_new { t.ac } else { t.tx2 };
        content = content.push(text(promo_label(ctx.promo_new, ctx.promo_failed)).size(font).color(label_color));
        button(content)
            .on_press(Msg::TogglePromoOverlay)
            .style(text_btn_on(t, active))
            .padding([px(3.0, u), px(6.0, u)])
    };

    let update: Element<'a, Msg> = match ctx.update_version {
        Some(_) => button(text("新版本").size(font).color(t.tx2))
            .on_press(Msg::ToggleUpdateCard)
            .style(text_btn(t))
            .padding([2, 4])
            .into(),
        None => container(iced::widget::Space::with_width(0)).into(),
    };

    let (cmd_tone, cmd_state, cmd_hint) = commander_lamp_state(&ctx.commander.phase);
    let cmd_meta = if cmd_hint.is_empty() {
        cmd_state.to_string()
    } else {
        format!("{cmd_state} · {cmd_hint}")
    };
    let commander = svc_lamp(
        t,
        u,
        "代理",
        cmd_tone,
        cmd_meta,
        ctx.active == FooterActive::Commander,
        Msg::ToggleManageTab(ManageTab::Commander),
    );

    let (gw_tone, gw_meta) = if ctx.services.gateway_running {
        (
            SvcTone::Ok,
            format!("运行中 · 127.0.0.1:{}", ctx.services.gateway_port),
        )
    } else if let Some(e) = &ctx.services.gateway_startup_error {
        (SvcTone::Bad, format!("启动失败 · {e}"))
    } else {
        (SvcTone::Off, "已停止 · 点击打开设置".into())
    };
    let gateway = svc_lamp(
        t,
        u,
        "网关",
        gw_tone,
        gw_meta,
        ctx.active == FooterActive::Gateway,
        Msg::ToggleManageTab(ManageTab::Gateway),
    );

    // 原版 `.layout-picker`：分段器自身的间距、内边距与圆角不随字号缩放，按钮内边距随字号缩放。
    let pick = |label: &'static str, target: PanelLayout| {
        let active = ctx.active == FooterActive::Home && ctx.layout == target;
        button(
            text(label)
                .size(font)
                .color(if active { t.btn_text } else { t.tx2 }),
        )
        .on_press(Msg::PickHomeLayout(target))
        .style(text_btn_on(t, active))
        .padding([px(3.0, u), px(8.0, u)])
    };
    let picker = container(
        row![
            pick("单列", PanelLayout::Single),
            pick("双列", PanelLayout::Double),
            pick("缩略", PanelLayout::Thumbnail),
        ]
        .spacing(2.0),
    )
    .padding(2.0)
    .style(move |_| container::Style {
        border: Border {
            color: t.line2,
            width: 1.0,
            radius: 7.0.into(),
        },
        ..Default::default()
    });

    // 原版 `.foot .btn`：`padding:3u 8u; border-radius:4u`。
    let settings_on = ctx.active == FooterActive::Settings;
    let settings = button(text("设置").size(font).color(if settings_on { t.btn_text } else { t.tx2 }))
        .on_press(Msg::ToggleManage)
        .style(text_btn_on(t, settings_on))
        .padding([px(3.0, u), px(8.0, u)]);
    let quit = button(text("退出").size(font).color(t.tx2))
        .on_press(Msg::Quit)
        .style(text_btn(t))
        .padding([px(3.0, u), px(8.0, u)]);

    let left = container(row![promo, update].spacing(gap).align_y(Alignment::Center))
        .width(Length::Fill)
        .clip(true);
    let right = row![commander, gateway, picker, settings, quit]
        .spacing(gap)
        .align_y(Alignment::Center);

    container(
        container(
            row![left, right]
                .spacing(gap)
                .align_y(Alignment::Center)
                .width(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fill)
        .align_y(iced::alignment::Vertical::Center),
    )
    .padding(iced::Padding {
        top: 0.0,
        right: px(12.0, u),
        bottom: 0.0,
        left: px(12.0, u),
    })
    .height(Length::Fixed(px(44.0, u)))
    .width(Length::Fill)
    .style(move |_| container::Style {
        background: Some(t.bg2.into()),
        border: Border {
            color: t.line,
            width: 1.0,
            radius: 0.0.into(),
        },
        ..Default::default()
    })
    .into()
}

/// 底栏新条目计数上限：超过 99 条显示 `99+`，避免长数字挤压右侧按钮。
fn promo_count_label(n: usize) -> String {
    if n > 99 {
        "99+".into()
    } else {
        n.to_string()
    }
}

/// 单行服务入口（原版 `.foot .svc`）：13u 的状态图标 + 服务名，整块可点、悬停出详情。
fn svc_lamp<'a>(
    t: Tokens,
    u: f32,
    name: &'a str,
    tone: SvcTone,
    meta: String,
    active: bool,
    on_press: Msg,
) -> Element<'a, Msg> {
    let icon_color = if active { t.btn_text } else { svc_color(t, tone) };
    let lamp = tall_button(
        row![
            png_icon_tinted(svc_icon(tone), px(13.0, u), Some(icon_color)),
            text(name).size(body_px(12.0, u)).color(if active { t.btn_text } else { t.tx2 }),
        ]
        .spacing(px(4.0, u))
        .align_y(Alignment::Center),
        px(26.0, u),
    )
    .on_press(on_press)
    .style(text_btn_on(t, active))
    .padding([0.0, px(5.0, u)]);

    let title = if name == "代理" {
        "Gemini 本机代理"
    } else {
        "本地模型网关"
    };
    let tip = container(
        column![
            semibold(title, px(11.5, u)).color(t.tx),
            text(meta).size(body_px(10.5, u)).color(t.tx3),
            text("点击打开设置").size(body_px(10.0, u)).color(t.tx4),
        ]
        .spacing(2),
    )
    .padding([px(7.0, u), px(9.0, u)])
    .style(move |_| container::Style {
        background: Some(t.bg3.into()),
        border: Border {
            color: t.line2,
            width: 1.0,
            radius: px(7.0, u).into(),
        },
        ..Default::default()
    });

    tooltip(lamp, tip, tooltip::Position::Top).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn promo_count_caps_at_99_plus() {
        assert_eq!(promo_count_label(1), "1");
        assert_eq!(promo_count_label(99), "99");
        assert_eq!(promo_count_label(100), "99+");
    }

    #[test]
    fn promo_entry_text_matches_the_original() {
        // 「更新失败」与「优惠」是同一段文字，不再单独缩小或改成告警色。
        assert_eq!(promo_label(0, true), "优惠 · 更新失败");
        assert_eq!(promo_label(3, true), "优惠 · 3 条新");
        assert_eq!(promo_label(120, false), "优惠 · 99+ 条新");
        assert_eq!(promo_label(0, false), "优惠");
    }

    #[test]
    fn commander_phase_maps_to_chinese_five_state_lamp() {
        assert_eq!(commander_lamp_state("online").0, SvcTone::Ok);
        assert_eq!(commander_lamp_state("pairing").0, SvcTone::Warn);
        assert_eq!(commander_lamp_state("needs-node").0, SvcTone::Bad);
        assert_eq!(commander_lamp_state("stopped").0, SvcTone::Off);
        assert_eq!(commander_lamp_state("unknown-x").0, SvcTone::Unknown);
        assert!(!commander_lamp_state("reconnecting")
            .1
            .contains("reconnecting"));
    }

    #[test]
    fn service_icon_shape_and_color_carry_the_state() {
        let t = crate::theme::DARK;
        // 形状：ok=power / off=power-off / warn=refresh / bad=alert / unknown=info
        assert_eq!(svc_icon(SvcTone::Ok), PngIcon::SvcPower);
        assert_eq!(svc_icon(SvcTone::Off), PngIcon::SvcPowerOff);
        assert_eq!(svc_icon(SvcTone::Warn), PngIcon::SvcRefresh);
        assert_eq!(svc_icon(SvcTone::Bad), PngIcon::SvcAlert);
        assert_eq!(svc_icon(SvcTone::Unknown), PngIcon::SvcInfo);
        // 颜色：ok 绿、warn 琥珀、bad 红，off 与 unknown 同为次级灰
        assert_eq!(svc_color(t, SvcTone::Ok), t.ok);
        assert_eq!(svc_color(t, SvcTone::Warn), t.warn);
        assert_eq!(svc_color(t, SvcTone::Bad), t.bad);
        assert_eq!(svc_color(t, SvcTone::Off), t.tx4);
        assert_eq!(svc_color(t, SvcTone::Unknown), t.tx4);
    }

    /// 用真实渲染器量一段参考文字的尺寸：被测节点必须与它逐像素一致。
    fn measured(renderer: &mut iced::Renderer, element: Element<'_, crate::Msg>) -> iced::Size {
        let node = element.as_widget().layout(
            &mut iced::advanced::widget::Tree::new(&element),
            renderer,
            &iced::advanced::layout::Limits::new(
                iced::Size::ZERO,
                iced::Size::new(f32::MAX, f32::MAX),
            ),
        );
        node.size()
    }

    #[test]
    fn footer_text_and_chrome_follow_the_original_stylesheet() {
        use iced::advanced::layout::{Layout, Limits};
        use iced::advanced::widget::Tree;
        use iced::{Element, Size};
        use tokenscope_runtime::ServiceRuntimeStatus;

        let mut renderer = crate::theme::test_renderer();
        let mut commander = CommanderSnapshot::default();
        commander.phase = "pairing".into();
        let services = ServiceRuntimeStatus {
            gateway_running: true,
            gateway_port: 28775,
            ..Default::default()
        };
        for scale in ["md", "lg", "xl"] {
            let u = crate::theme::scale_of(scale);
            // 原版 `.foot`：`font-size:max(12px,calc(12px*u))`
            let font = body_px(12.0, u);
            let (width, height) = (px(480.0, u), px(44.0, u));
            let footer = view(
                crate::theme::DARK,
                u,
                FooterCtx {
                    active: FooterActive::Home,
                    layout: PanelLayout::Thumbnail,
                    commander: &commander,
                    services: &services,
                    promo_new: 120,
                    promo_failed: true,
                    update_version: Some("9.9.9"),
                },
            );
            let node = footer.as_widget().layout(
                &mut Tree::new(&footer),
                &mut renderer,
                &Limits::new(Size::ZERO, Size::new(width, height)),
            );
            // container → 居中容器 → 行 → [左侧入口(占满剩余), 右侧按钮组]
            let row = Layout::new(&node)
                .children()
                .next()
                .unwrap()
                .children()
                .next()
                .unwrap();
            let mut children = row.children();
            let (left, right) = (children.next().unwrap(), children.next().unwrap());
            assert!(children.next().is_none(), "{scale}：底栏只应有左右两组");
            assert!(
                right.bounds().x + right.bounds().width <= width - px(12.0, u) + 0.5,
                "{scale}：右侧按钮组右缘 {} 超出可用宽度 {}",
                right.bounds().x + right.bounds().width,
                width - px(12.0, u)
            );
            assert!(
                left.bounds().width >= px(32.0, u),
                "{scale}：左侧入口被挤到 {}，低于原版 `.promo-entry` 的最小宽度",
                left.bounds().width
            );
            assert!(
                right.bounds().height <= height,
                "{scale}：按钮组高度 {}",
                right.bounds().height
            );

            let mut group = right.children();
            let (commander, _gateway, picker, settings, _quit) = (
                group.next().unwrap(),
                group.next().unwrap(),
                group.next().unwrap(),
                group.next().unwrap(),
                group.next().unwrap(),
            );
            assert!(
                group.next().is_none(),
                "{scale}：右侧应为两个服务入口、分段器和两个按钮"
            );

            // 服务名（原版 `.svc`：字号继承底栏）与 26u 的整行高度。悬停提示的布局就是内容按钮
            // 本身；按钮里是 居中容器 → 行 → [图标, 服务名]。
            let svc_text = commander
                .children()
                .next()
                .unwrap()
                .children()
                .next()
                .unwrap()
                .children()
                .nth(1)
                .unwrap();
            let expect: Element<'_, crate::Msg> = text("代理").size(font).into();
            assert_eq!(
                svc_text.bounds().size(),
                measured(&mut renderer, expect),
                "{scale}：服务名字号"
            );
            assert!(
                (commander.bounds().height - px(26.0, u)).abs() < 0.5,
                "{scale}：服务入口高度 {}",
                commander.bounds().height
            );

            // 分段器按钮（原版 `.layout-picker button`：字号 12u，内边距 3u 8u）
            let double = picker.children().next().unwrap().children().nth(1).unwrap();
            let label = double.children().next().unwrap();
            let expect: Element<'_, crate::Msg> = text("双列").size(font).into();
            assert_eq!(
                label.bounds().size(),
                measured(&mut renderer, expect),
                "{scale}：布局切换按钮字号"
            );
            assert!(
                (double.bounds().width - label.bounds().width - 2.0 * px(8.0, u)).abs() < 0.5,
                "{scale}：分段器水平内边距"
            );
            assert!(
                (double.bounds().height - label.bounds().height - 2.0 * px(3.0, u)).abs() < 0.5,
                "{scale}：分段器竖直内边距"
            );

            // 设置 / 退出（原版 `.foot .btn`：字号 12u，内边距 3u 8u）
            let label = settings.children().next().unwrap();
            let expect: Element<'_, crate::Msg> = text("设置").size(font).into();
            assert_eq!(
                label.bounds().size(),
                measured(&mut renderer, expect),
                "{scale}：设置/退出字号"
            );
            assert!(
                (settings.bounds().width - label.bounds().width - 2.0 * px(8.0, u)).abs() < 0.5,
                "{scale}：按钮水平内边距"
            );
        }
    }
}
