//! 字体栈与字号规则。

use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer;
use iced::advanced::widget::{self, Tree};
use iced::advanced::Widget;
use iced::font::Weight;
use iced::widget::text::{self, Rich, Span};
use iced::widget::text::Wrapping;
use iced::{mouse, Color, Element, Font, Length, Pixels, Rectangle, Size};

/// 西文与数字沿用原版的 Segoe UI，汉字与全角标点沿用微软雅黑。
pub const UI_FONT: Font = Font::with_name("Segoe UI");
const CJK_FONT: Font = Font::with_name("Microsoft YaHei");

fn run_font(cjk: bool, emphasized: bool) -> Font {
    // 雅黑没有 600 字重。请求不存在的档位会让部分汉字回退到日文字体。
    match (cjk, emphasized) {
        (true, true) => Font {
            weight: Weight::Bold,
            ..CJK_FONT
        },
        (false, true) => Font {
            weight: Weight::Semibold,
            ..UI_FONT
        },
        (true, false) => CJK_FONT,
        (false, false) => UI_FONT,
    }
}

fn is_cjk(ch: char) -> bool {
    matches!(ch,
        '\u{2E80}'..='\u{303F}'  // 部首、CJK 符号与标点
        | '\u{3105}'..='\u{312F}'
        | '\u{31C0}'..='\u{31EF}'
        | '\u{3200}'..='\u{33FF}'
        | '\u{3400}'..='\u{4DBF}'
        | '\u{4E00}'..='\u{9FFF}'
        | '\u{F900}'..='\u{FAFF}'
        | '\u{FE30}'..='\u{FE4F}'
        | '\u{FF01}'..='\u{FF60}'  // 全角标点与字母
        | '\u{FFE0}'..='\u{FFE6}'
        | '\u{20000}'..='\u{323AF}'
    )
}

fn font_spans<'a>(fragment: text::Fragment<'a>, emphasized: bool) -> Vec<Span<'a, crate::Msg>> {
    let mut spans = Vec::new();
    let mut start = 0;
    let mut cjk = fragment.chars().next().is_some_and(is_cjk);
    for (i, ch) in fragment.char_indices() {
        let next = is_cjk(ch);
        if cjk == next {
            continue;
        }
        spans.push(Span::new(slice(&fragment, start, i)).font(run_font(cjk, emphasized)));
        start = i;
        cjk = next;
    }
    // 单一字体的文字可以直接移动原字符串，不必复制。
    let last = if start == 0 {
        fragment
    } else {
        slice(&fragment, start, fragment.len())
    };
    spans.push(Span::new(last).font(run_font(cjk, emphasized)));
    spans
}

fn slice<'a>(fragment: &text::Fragment<'a>, start: usize, end: usize) -> text::Fragment<'a> {
    match fragment {
        text::Fragment::Borrowed(s) => (&s[start..end]).into(),
        text::Fragment::Owned(s) => s[start..end].to_owned().into(),
    }
}

/// 显式分配中西文字体，避免系统字体安装顺序改变汉字与标点的字形。
pub fn txt<'a>(content: impl text::IntoFragment<'a>) -> Label<'a> {
    Label(Rich::with_spans(font_spans(content.into_fragment(), false)))
}

pub fn num<'a>(content: impl text::IntoFragment<'a>, size: f32) -> Label<'a> {
    semibold(content, size)
}

pub fn semibold<'a>(content: impl text::IntoFragment<'a>, size: f32) -> Label<'a> {
    Label(Rich::with_spans(font_spans(content.into_fragment(), true))).size(size)
}

/// 应用里所有文字的控件：按中西文分配字体的富文本，外面再包一层不接鼠标的包装。
///
/// Iced 0.13 的 `Rich` 只要左键落在文字上就自己捕获按下（不看那段文字是不是链接），而按钮、
/// 鼠标热区都先把事件交给内容，内容捕获了就不再处理：点在标签文字上的点击全部失效，只有落在
/// 内边距空白处的才管用（顶栏按钮因此几乎点不动，底栏与详情的按钮时灵时不灵）。
/// 应用里没有链接，这里统一让文字不参与鼠标事件。只接 [`txt`] / [`semibold`] 用到的几个排版方法。
pub struct Label<'a>(Rich<'a, crate::Msg>);

impl<'a> Label<'a> {
    pub fn size(mut self, size: impl Into<Pixels>) -> Self {
        self.0 = self.0.size(size);
        self
    }

    pub fn color(mut self, color: impl Into<Color>) -> Self {
        self.0 = self.0.color(color);
        self
    }

    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.0 = self.0.width(width);
        self
    }

    pub fn wrapping(mut self, wrapping: Wrapping) -> Self {
        self.0 = self.0.wrapping(wrapping);
        self
    }
}

impl<'a> From<Label<'a>> for Element<'a, crate::Msg> {
    fn from(label: Label<'a>) -> Self {
        Element::new(label)
    }
}

impl<'a> Widget<crate::Msg, iced::Theme, iced::Renderer> for Label<'a> {
    fn tag(&self) -> widget::tree::Tag {
        Widget::tag(&self.0)
    }

    fn state(&self) -> widget::tree::State {
        Widget::state(&self.0)
    }

    fn size(&self) -> Size<Length> {
        Widget::size(&self.0)
    }

    fn layout(
        &self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        Widget::layout(&self.0, tree, renderer, limits)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        Widget::draw(&self.0, tree, renderer, theme, style, layout, cursor, viewport)
    }

    // 鼠标事件与指针形状沿用 trait 的默认值：文字不捕获点击，也不显示手形。
}

/// 字号阶梯（原版 CSS 的 42 / 30 / 27 / 22 / 17 / 14.5 / 13.5 / 12 / 11 层级）。
pub mod size {
    /// 详情页大数字
    pub const DETAIL_NUM: f32 = 42.0;
    /// 卡片大数字：原版 panel 单列/双列都是 30px
    pub const CARD_NUM: f32 = 30.0;
    pub const CARD_NUM_URGENT: f32 = 30.0;
    /// 风险带主数字
    pub const RISK_NUM: f32 = 27.0;
    /// 卡片名称：原版面板 `body.form-panel .row .nm .n` 是 13.5u（基础规则是 13u，面板里覆盖）
    pub const NAME: f32 = 13.5;
    /// 副标题
    pub const SUB: f32 = 12.0;
}

/// 正文最小字号：中文在 11px 以下笔画发糊。原版多数说明文字用 `max(11.5px, …)` 兜底，
/// 底栏与顶栏按钮是 `max(12px, …)`；原生软渲染没有字形微调、同字号笔画偏细，下限取更高的 12px。
pub const TEXT_MIN: f32 = 12.0;

/// 12px 以下的小字号整体抬高的基准像素数。
///
/// 移植时这些位置取的是原版 `max(下限, 基准*u)` 里靠下限一侧的值（10 / 10.5 / 11 / 11.5），
/// 而原版同位置在 lg 及以上实际按 11u–12u 排版（按钮 `.btn` 是 `max(11.5px,12u)`、
/// 说明 `.khint` 是 `max(12px,12u)`、备注 `.note` 是 `max(11px,11u)`）；再加上软渲染没有
/// 字形微调、同字号看着更细，并排比原版小一号。12 及以上的档位与原版一致，不动。
pub const SMALL_TEXT_BOOST: f32 = 1.0;

/// 尺寸换算（间距、图标、窗口几何）：只乘 `u`，不设下限。
pub fn px(base: f32, u: f32) -> f32 {
    base * u
}

/// 文本字号：12 以下的基准先加 [`SMALL_TEXT_BOOST`]，再取 `max(12px, 基准 * u)`。
/// `body_px(12.0, u)` 即原版底栏与顶栏按钮的口径，不受加成影响。
pub fn body_px(base: f32, u: f32) -> f32 {
    let base = if base < 12.0 {
        base + SMALL_TEXT_BOOST
    } else {
        base
    };
    (base * u).max(TEXT_MIN)
}

/// 一行文字的排版高度：Iced 固定按字号的 1.3 倍给行高。
///
/// 给「只显示一行、超出裁掉」的位置钉高度用。Iced 0.13 的文本后端不执行 `Wrapping::None`
/// （创建段落时从不设置换行模式，一律按词 / 字换行），所以单行只能靠钉住高度加裁切来实现。
pub fn line_height(font: f32) -> f32 {
    font * 1.3
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(actual: f32, expected: f32) -> bool {
        (actual - expected).abs() < 1e-3
    }

    #[test]
    fn line_height_matches_the_real_renderer() {
        // 用真实渲染器量一行中西文混排的高度；Iced 改了行高系数时这里先红。
        let mut renderer = crate::theme::test_renderer();
        for font in [12.0, 13.5, 30.0] {
            let el: iced::Element<'_, crate::Msg> = txt("渠道 Channel 0").size(font).into();
            let node = el.as_widget().layout(
                &mut iced::advanced::widget::Tree::new(&el),
                &mut renderer,
                &iced::advanced::layout::Limits::new(
                    iced::Size::ZERO,
                    iced::Size::new(f32::MAX, f32::MAX),
                ),
            );
            assert!(
                close(node.size().height, line_height(font)),
                "字号 {font}：实测一行高 {}，line_height 给 {}",
                node.size().height,
                line_height(font)
            );
        }
    }

    #[test]
    fn label_leaves_a_press_on_its_text_to_the_widget_behind_it() {
        // 富文本自己会捕获落在文字上的按下（不看是不是链接）；包装层必须放行，
        // 否则外层按钮只在点到内边距空白时才生效。
        let mut el: Element<'_, crate::Msg> = txt("刷新 Refresh").size(13.0).into();
        let mut renderer = crate::theme::test_renderer();
        let mut tree = Tree::new(&el);
        let node = el.as_widget_mut().layout(
            &mut tree,
            &mut renderer,
            &layout::Limits::new(Size::ZERO, Size::new(f32::MAX, f32::MAX)),
        );
        let layout = Layout::new(&node);
        let b = layout.bounds();
        let mut messages = Vec::new();
        let mut shell = iced::advanced::Shell::new(&mut messages);
        // 点在第一个字上，而不是字与字之间的空隙。
        let status = el.as_widget_mut().on_event(
            &mut tree,
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
            layout,
            mouse::Cursor::Available(iced::Point::new(b.x + b.width * 0.1, b.y + b.height / 2.0)),
            &mut renderer,
            &mut iced::advanced::clipboard::Null,
            &mut shell,
            &Rectangle::with_size(Size::new(f32::MAX, f32::MAX)),
        );
        assert_eq!(status, iced::event::Status::Ignored, "文字吞掉了鼠标按下");
    }

    #[test]
    fn text_sizes_never_drop_below_the_cjk_legibility_floor() {
        assert_eq!(body_px(10.5, 1.0), TEXT_MIN);
        assert_eq!(body_px(10.0, 1.0), TEXT_MIN);
        assert_eq!(body_px(9.5, 1.0), TEXT_MIN);
        assert_eq!(body_px(13.0, 1.0), 13.0);
        // 间距与图标尺寸不设下限，否则 2px 分隔线会被撑成一行文字高。
        assert_eq!(px(2.0, 1.0), 2.0);
    }

    #[test]
    fn small_text_sits_on_the_original_stylesheet_steps() {
        // 原版阶梯（lg）：`.tb-live` 10.5u=12.075、`.note` 11u=12.65、`.mini` 11.5u=13.225、`.btn` 12u=13.8。
        // 原生 9.5–11.5 这几档抬 1px 基准后正好落在同一组台阶上。
        assert!(close(body_px(9.5, 1.15), 12.075), "{}", body_px(9.5, 1.15));
        assert!(close(body_px(10.0, 1.15), 12.65), "{}", body_px(10.0, 1.15));
        assert!(
            close(body_px(10.5, 1.15), 13.225),
            "{}",
            body_px(10.5, 1.15)
        );
        assert!(close(body_px(11.0, 1.15), 13.8), "{}", body_px(11.0, 1.15));
        assert!(
            close(body_px(11.5, 1.15), 14.375),
            "{}",
            body_px(11.5, 1.15)
        );
        // md 下：小字抬到 12–12.5，仍以 12px 为下限。
        assert_eq!(body_px(10.5, 1.0), 12.0);
        assert_eq!(body_px(11.0, 1.0), 12.0);
        assert_eq!(body_px(11.5, 1.0), 12.5);
    }

    #[test]
    fn footer_and_top_bar_rule_matches_the_original_stylesheet() {
        // 原版 `.foot` / `.layout-picker button` / `.foot .btn`：`max(12px, calc(12px * u))`
        assert_eq!(body_px(12.0, 1.0), 12.0);
        assert!(close(body_px(12.0, 1.15), 13.8));
        assert!(close(body_px(12.0, 1.3), 15.6));
        // 12.5u / 13u / 13.5u 等标题档位不参与小字加成。
        assert!(close(body_px(12.5, 1.15), 14.375));
        assert!(close(body_px(13.0, 1.15), 14.95));
    }

    #[test]
    fn mixed_labels_keep_complete_text_and_use_existing_font_weights() {
        let label = "Codex：余额 42.5 元";
        for fragment in [
            text::Fragment::Borrowed(label),
            text::Fragment::Owned(label.to_owned()),
        ] {
            let spans = font_spans(fragment, true);
            let parts: Vec<_> = spans
                .iter()
                .map(|span| (span.text.as_ref(), span.font))
                .collect();
            assert_eq!(
                parts,
                [
                    (
                        "Codex",
                        Some(Font {
                            weight: Weight::Semibold,
                            ..UI_FONT
                        })
                    ),
                    (
                        "：余额",
                        Some(Font {
                            weight: Weight::Bold,
                            ..CJK_FONT
                        })
                    ),
                    (
                        " 42.5 ",
                        Some(Font {
                            weight: Weight::Semibold,
                            ..UI_FONT
                        })
                    ),
                    (
                        "元",
                        Some(Font {
                            weight: Weight::Bold,
                            ..CJK_FONT
                        })
                    ),
                ]
            );
        }
        assert_eq!(
            font_spans("（未配置）".into(), false)[0].font,
            Some(CJK_FONT)
        );
    }

    #[test]
    fn semibold_and_num_render_with_emphasized_weights() {
        let mut renderer = crate::theme::test_renderer();
        let measure = |renderer: &mut iced::Renderer, el: Element<'_, crate::Msg>| {
            let mut tree = Tree::new(&el);
            el.as_widget()
                .layout(
                    &mut tree,
                    renderer,
                    &layout::Limits::new(Size::ZERO, Size::new(f32::MAX, f32::MAX)),
                )
                .size()
        };
        let regular = measure(&mut renderer, txt("Grandettoken 88.8% 渠道").size(20.0).into());
        let bold = measure(&mut renderer, semibold("Grandettoken 88.8% 渠道", 20.0).into());
        let digits = measure(&mut renderer, num("Grandettoken 88.8% 渠道", 20.0).into());
        assert!(
            bold.width > regular.width,
            "semibold 须使用加粗字重（regular={}, bold={}）",
            regular.width,
            bold.width
        );
        assert!(
            close(digits.width, bold.width),
            "num 须与 semibold 保持一致字重（num={}, bold={}）",
            digits.width,
            bold.width
        );
    }
}
