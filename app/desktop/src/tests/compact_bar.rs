//! 紧凑条排版回归：中文简称放得进渲染槽宽；芯片预算既是上界也不多留，右端按钮不被挤掉。

use iced::advanced::layout::{Layout, Limits};
use iced::advanced::widget::Tree;
use iced::{Element, Size};
use tokenscope_core::config::Config;
use tokenscope_core::fetch::ChannelView;

use super::wave1_ui::sample_channel;
use crate::theme::{body_px, px, scale_of, txt, DARK};
use crate::ui::home::compact::{self, chip_width, overflow_text_width};

#[test]
fn compact_cjk_short_label_fits_the_rendered_slot() {
    let channels: Vec<_> = (0..2)
        .map(|n| ChannelView {
            name: format!("用于检查紧凑排版的合成余额渠道{n}"),
            short: "合成".into(),
            ..sample_channel(n)
        })
        .collect();
    let cfg = Config::default();
    let mut renderer = crate::theme::test_renderer();
    for scale in ["md", "lg", "xl"] {
        let u = scale_of(scale);
        let (width, index) = (220..=580)
            .find_map(|w| {
                let w = px(w as f32, u);
                let (plan, _) = compact::plan(&channels, None, &cfg, 0, false, w, u);
                plan.iter()
                    .position(|(_, level)| *level == 1)
                    .map(|i| (w, i))
            })
            .expect("至少有一种宽度会降级为简称");
        let limits = Limits::new(Size::ZERO, Size::new(width, px(46.0, u)));
        let full: Element<'_, crate::Msg> = txt("合成").size(body_px(10.0, u)).into();
        let full_node = full
            .as_widget()
            .layout(&mut Tree::new(&full), &mut renderer, &limits);

        let bar = compact::view(DARK, u, &channels, None, &cfg, 0, false, width);
        let node = bar
            .as_widget()
            .layout(&mut Tree::new(&bar), &mut renderer, &limits);
        let row = Layout::new(&node).children().next().unwrap();
        let chip = row
            .children()
            .next()
            .unwrap()
            .children()
            .nth(index)
            .unwrap();
        let label = chip.children().next().unwrap().children().next().unwrap();
        assert!(
            label.bounds().width + 0.1 >= full_node.size().width,
            "{scale}：简称槽宽 {}，但完整中文需要 {}",
            label.bounds().width,
            full_node.size().width
        );
    }
}

#[test]
fn compact_budget_covers_the_rendered_chips_and_never_starves_the_right_buttons() {
    // 真实里偏长的名字：全名含汉字与拉丁字母，数值带百分号。
    let names = [
        "WorkBuddy AI 团队版",
        "Qoder 国内版专业版",
        "OpenCode Go 周期额度",
        "Antigravity · 团队账号",
        "豆包工作企业版",
        "4SAPI 申请制额度",
    ];
    let channels: Vec<_> = names
        .iter()
        .enumerate()
        .map(|(n, name)| ChannelView {
            name: (*name).into(),
            short: "合成".into(),
            ..sample_channel(n)
        })
        .collect();
    let cfg = Config::default();
    let mut renderer = crate::theme::test_renderer();
    for scale in ["md", "lg", "xl"] {
        let u = scale_of(scale);
        for w in [220.0, 300.0, 380.0, 460.0, 580.0] {
            let width = px(w, u);
            let (planned, overflow) = compact::plan(&channels, None, &cfg, 0, false, width, u);
            let bar = compact::view(DARK, u, &channels, None, &cfg, 0, false, width);
            let node = bar.as_widget().layout(
                &mut Tree::new(&bar),
                &mut renderer,
                &Limits::new(Size::ZERO, Size::new(width, px(46.0, u))),
            );
            // 容器 → 行 → [芯片行, 拖拽留白, 展开, 收成胶囊]
            let row = Layout::new(&node).children().next().unwrap();
            let mut parts = row.children();
            let chips_row = parts.next().unwrap();
            let buttons: Vec<_> = chips_row.children().map(|c| c.bounds()).collect();
            assert_eq!(
                buttons.len(),
                planned.len() + usize::from(overflow > 0),
                "{scale}/{w}：芯片个数与排版方案不一致"
            );
            // 预算是上界：实际宽度不能超过它（否则右端被挤），也不能多留太多（否则白白降级）。
            for ((chip, level), bounds) in planned.iter().zip(&buttons) {
                let budget = chip_width(chip, *level, u);
                assert!(
                    bounds.width <= budget + 0.6,
                    "{scale}/{w}：芯片「{}」实际宽 {} 超过预算 {}",
                    chip.name,
                    bounds.width,
                    budget
                );
                assert!(
                    budget <= bounds.width + 16.0 * u,
                    "{scale}/{w}：芯片「{} / {}」预算 {} 比实际宽 {} 多留太多",
                    chip.name,
                    chip.value,
                    budget,
                    bounds.width
                );
            }
            if overflow > 0 {
                let more = buttons.last().unwrap().width;
                let budget = overflow_text_width(overflow, u);
                assert!(
                    more <= budget + 0.6 && budget <= more + 16.0 * u,
                    "{scale}/{w}：+{overflow} 实际宽 {more}，预算 {budget}"
                );
            }
            // 右端的拖拽留白、展开、收成胶囊三个节点都在，两个按钮保持完整宽度。
            let rest: Vec<_> = parts.map(|c| c.bounds()).collect();
            assert_eq!(rest.len(), 3, "{scale}/{w}");
            assert!(
                rest[1].width > 0.5 && rest[2].width > 0.5,
                "{scale}/{w}：右端按钮被挤压 {rest:?}"
            );
        }
    }
}
