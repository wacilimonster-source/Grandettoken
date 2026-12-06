//! 位图图标：嵌入的 PNG 按窗口的实际缩放比重采样后再交给 Iced。
//!
//! Iced 0.13 的 tiny-skia 后端只做双线性过滤：把 128px 的品牌标直接缩到约 29px 会跳过
//! 源像素，边缘出现锯齿。这里先做一次 Lanczos 低通，让位图与屏幕物理像素一一对应。
//! 单色蒙版（底栏/顶栏线性图标）在同一处按主题色着色，形状只来自源图透明度。

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};

use iced::widget::{container, image, Space};
use iced::{Color, ContentFit, Element, Length};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PngIcon {
    BrandMark,
    ClockGray,
    ClockWarn,
    InfoGray,
    SvcPower,
    SvcPowerOff,
    SvcRefresh,
    SvcAlert,
    SvcInfo,
    ManageLayers,
    ManageSpark,
    ManageDisplay,
    ManageCalendar,
    ManageRefresh,
    ManageKey,
    ManageSync,
    ManageInfo,
    ManageChevron,
}

impl PngIcon {
    fn bytes(self) -> &'static [u8] {
        match self {
            Self::BrandMark => include_bytes!("../assets/brand/mark.png"),
            Self::ClockGray => include_bytes!("../assets/icons/clock-gray.png"),
            Self::ClockWarn => include_bytes!("../assets/icons/clock-warn.png"),
            Self::InfoGray => include_bytes!("../assets/icons/info-gray.png"),
            Self::SvcPower => include_bytes!("../assets/icons/svc-power.png"),
            Self::SvcPowerOff => include_bytes!("../assets/icons/svc-power-off.png"),
            Self::SvcRefresh => include_bytes!("../assets/icons/svc-refresh.png"),
            Self::SvcAlert => include_bytes!("../assets/icons/svc-alert.png"),
            Self::SvcInfo => include_bytes!("../assets/icons/svc-info.png"),
            Self::ManageLayers => include_bytes!("../assets/icons/manage-layers.png"),
            Self::ManageSpark => include_bytes!("../assets/icons/manage-spark.png"),
            Self::ManageDisplay => include_bytes!("../assets/icons/manage-display.png"),
            Self::ManageCalendar => include_bytes!("../assets/icons/manage-calendar.png"),
            Self::ManageRefresh => include_bytes!("../assets/icons/manage-refresh.png"),
            Self::ManageKey => include_bytes!("../assets/icons/manage-key.png"),
            Self::ManageSync => include_bytes!("../assets/icons/manage-sync.png"),
            Self::ManageInfo => include_bytes!("../assets/icons/manage-info.png"),
            Self::ManageChevron => include_bytes!("../assets/icons/manage-chevron.png"),
        }
    }
}

/// 窗口缩放比（百分比）。Iced 不把缩放比交给控件，由窗口事件同步；单窗口应用全局一份。
static SCALE: AtomicU32 = AtomicU32::new(100);

pub fn set_scale_factor(scale: f32) {
    if scale.is_finite() && scale > 0.0 {
        SCALE.store(
            (scale * 100.0).round().clamp(50.0, 600.0) as u32,
            Ordering::Relaxed,
        );
    }
}

fn physical_px(logical: f32, scale_percent: u32) -> u32 {
    ((logical * scale_percent as f32 / 100.0).round() as u32).max(1)
}

/// 嵌入 PNG 的身份：`include_bytes!` 得到的静态切片地址在进程内稳定，可作缓存键。
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Source(usize, usize);

impl Source {
    fn of(bytes: &'static [u8]) -> Self {
        Self(bytes.as_ptr() as usize, bytes.len())
    }
}

/// 嵌入素材只有有限的一组，解码结果常驻；缓存键含尺寸与着色，重复取用不再重采样。
static DECODED: OnceLock<Mutex<HashMap<Source, &'static ::image::RgbaImage>>> = OnceLock::new();
static FITTED: OnceLock<Mutex<HashMap<(Source, u32, [u8; 4]), image::Handle>>> = OnceLock::new();

fn decoded(source: Source, bytes: &'static [u8]) -> Option<&'static ::image::RgbaImage> {
    let cache = DECODED.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = cache.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(src) = guard.get(&source) {
        return Some(src);
    }
    let src = ::image::load_from_memory_with_format(bytes, ::image::ImageFormat::Png)
        .ok()?
        .to_rgba8();
    let src: &'static ::image::RgbaImage = Box::leak(Box::new(src));
    guard.insert(source, src);
    Some(src)
}

fn color_bytes(color: Color) -> [u8; 4] {
    [
        (color.r.clamp(0.0, 1.0) * 255.0).round() as u8,
        (color.g.clamp(0.0, 1.0) * 255.0).round() as u8,
        (color.b.clamp(0.0, 1.0) * 255.0).round() as u8,
        (color.a.clamp(0.0, 1.0) * 255.0).round() as u8,
    ]
}

/// 把源图缩到 `px` 个物理像素；`tint` 只替换 RGB，透明度仍来自源图。
/// 返回实际尺寸：源图不比目标大时保持原样，由渲染器按 Contain 放大。
fn resample(bytes: &'static [u8], px: u32, tint: Option<Color>) -> Option<((u32, u32), Vec<u8>)> {
    let src = decoded(Source::of(bytes), bytes)?;
    let ((width, height), mut raw) = if px < src.width() && px < src.height() {
        let out = ::image::imageops::resize(src, px, px, ::image::imageops::FilterType::Lanczos3);
        ((out.width(), out.height()), out.into_raw())
    } else {
        ((src.width(), src.height()), src.clone().into_raw())
    };
    if let Some(color) = tint {
        let [r, g, b, a] = color_bytes(color);
        for pixel in raw.chunks_exact_mut(4) {
            pixel[3] = ((pixel[3] as u16 * a as u16) / 255) as u8;
            pixel[0] = r;
            pixel[1] = g;
            pixel[2] = b;
        }
    }
    Some(((width, height), raw))
}

/// 任意嵌入 PNG（品牌标、渠道 Logo）按窗口缩放比换算成物理像素后再重采样。
pub fn fitted_bytes(
    bytes: &'static [u8],
    logical: f32,
    tint: Option<Color>,
) -> Option<image::Handle> {
    fitted_at(bytes, logical, SCALE.load(Ordering::Relaxed), tint)
}

/// 缩放比显式传入：回归用例不改全局缩放比（其它用例按 100% 断言，并行时会串扰）。
fn fitted_at(
    bytes: &'static [u8],
    logical: f32,
    scale_percent: u32,
    tint: Option<Color>,
) -> Option<image::Handle> {
    let source = Source::of(bytes);
    let px = physical_px(logical, scale_percent);
    let key = (source, px, tint.map(color_bytes).unwrap_or([0; 4]));
    let cache = FITTED.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = cache.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(handle) = guard.get(&key) {
        return Some(handle.clone());
    }
    // 声明尺寸必须取自像素数据：渲染器对尺寸对不上的句柄直接拒绝加载（量成 0×0）。
    let ((width, height), rgba) = resample(bytes, px, tint)?;
    let handle = image::Handle::from_rgba(width, height, rgba);
    guard.insert(key, handle.clone());
    Some(handle)
}

pub(crate) fn fitted(kind: PngIcon, logical: f32, tint: Option<Color>) -> Option<image::Handle> {
    fitted_bytes(kind.bytes(), logical, tint)
}

pub fn png_icon<'a, M: 'a>(kind: PngIcon, size: f32) -> Element<'a, M> {
    png_icon_tinted(kind, size, None)
}

/// `size` 为逻辑像素；实际位图按窗口缩放比生成，高 DPI 下不靠渲染器插值。
pub fn png_icon_tinted<'a, M: 'a>(kind: PngIcon, size: f32, tint: Option<Color>) -> Element<'a, M> {
    let side = Length::Fixed(size);
    match fitted(kind, size, tint) {
        Some(handle) => container(
            image(handle)
                .width(side)
                .height(side)
                .content_fit(ContentFit::Contain),
        )
        .center_x(side)
        .center_y(side)
        .into(),
        // 嵌入素材损坏由单测兜住；界面保留同尺寸占位，不挤动旁边的内容。
        None => container(Space::new(side, side)).into(),
    }
}

#[cfg(test)]
mod tests {
    use iced::advanced::image::Renderer as _;
    use iced::Size;

    use super::*;

    #[test]
    fn icons_are_decodable_cached_and_sized_to_physical_pixels() {
        let renderer = crate::theme::test_renderer();
        // 测试进程不接窗口，缩放比保持 100%：逻辑像素等于物理像素。
        let invalid = image::Handle::from_bytes(b"not a png".as_slice());
        assert_ne!(renderer.measure_image(&invalid), Size::new(20, 20));
        for kind in [
            PngIcon::BrandMark,
            PngIcon::ClockGray,
            PngIcon::ClockWarn,
            PngIcon::InfoGray,
            PngIcon::SvcPower,
            PngIcon::SvcPowerOff,
            PngIcon::SvcRefresh,
            PngIcon::SvcAlert,
            PngIcon::SvcInfo,
            PngIcon::ManageLayers,
            PngIcon::ManageSpark,
            PngIcon::ManageDisplay,
            PngIcon::ManageCalendar,
            PngIcon::ManageRefresh,
            PngIcon::ManageKey,
            PngIcon::ManageSync,
            PngIcon::ManageInfo,
            PngIcon::ManageChevron,
        ] {
            let asset = fitted(kind, 20.0, None).unwrap_or_else(|| panic!("{kind:?} 无法解码"));
            assert_eq!(
                renderer.measure_image(&asset),
                Size::new(20, 20),
                "{kind:?}"
            );
            assert_eq!(
                asset,
                fitted(kind, 20.0, None).expect("cached"),
                "{kind:?} 须复用同一份位图，否则 Iced 图像缓存每帧增长"
            );
        }
    }

    #[test]
    fn masks_take_the_theme_color_and_keep_their_shape() {
        let tint = Color {
            r: 0.2,
            g: 0.8,
            b: 0.4,
            a: 1.0,
        };
        let (_, plain) = resample(PngIcon::SvcAlert.bytes(), 16, None).expect("mask");
        let (_, colored) =
            resample(PngIcon::SvcAlert.bytes(), 16, Some(tint)).expect("tinted mask");
        let mut ink = 0;
        for (mask, pixel) in plain.chunks_exact(4).zip(colored.chunks_exact(4)) {
            assert_eq!(mask[3], pixel[3], "着色不能改变形状");
            assert_eq!(&pixel[..3], &[51, 204, 102]);
            ink += usize::from(pixel[3] > 0);
        }
        assert!(ink > 0, "蒙版不能是空的");
    }

    #[test]
    fn physical_pixels_round_to_the_nearest_screen_pixel() {
        assert_eq!(physical_px(20.0, 100), 20);
        assert_eq!(physical_px(23.0, 125), 29);
        assert_eq!(physical_px(30.0, 200), 60);
        assert_eq!(physical_px(0.2, 100), 1);
    }

    /// 回归：MiniMax Logo 源图只有 32×32。目标物理像素不小于源图时不重采样，句柄却按目标尺寸声明，
    /// 渲染器拒绝加载、量成 0×0，图片边界与局部重绘区域全是 NaN，Iced 给重绘区域排序时 panic
    /// （release 下 panic=abort，整个程序退出）。每一档缩放下，量出来的尺寸必须非零，画出来的边界必须有限。
    #[test]
    fn fitted_images_load_and_keep_finite_bounds_at_every_window_scale() {
        use iced::advanced::image::Renderer as _;
        use iced::advanced::layout::Limits;
        use iced::advanced::renderer;
        use iced::advanced::widget::Tree;
        use iced::widget::image;
        use iced::{mouse, ContentFit, Length, Rectangle, Size};

        let mut renderer = crate::theme::test_renderer();
        let viewport = Rectangle::with_size(Size::new(240.0, 240.0));
        let icons = [
            PngIcon::BrandMark,
            PngIcon::ClockGray,
            PngIcon::ClockWarn,
            PngIcon::InfoGray,
            PngIcon::SvcPower,
            PngIcon::SvcPowerOff,
            PngIcon::SvcRefresh,
            PngIcon::SvcAlert,
            PngIcon::SvcInfo,
            PngIcon::ManageLayers,
            PngIcon::ManageSpark,
            PngIcon::ManageDisplay,
            PngIcon::ManageCalendar,
            PngIcon::ManageRefresh,
            PngIcon::ManageKey,
            PngIcon::ManageSync,
            PngIcon::ManageInfo,
            PngIcon::ManageChevron,
        ]
        .map(|kind| (format!("{kind:?}"), kind.bytes()));
        let logos = crate::logos::logo_assets();
        let mut checked = 0usize;

        for scale_percent in [100u32, 125, 150, 175, 200, 250, 300] {
            for logical in [11.0f32, 14.0, 24.0, 30.0] {
                for (name, bytes) in icons.iter().chain(logos.iter()) {
                    let Some(handle) = fitted_at(bytes, logical, scale_percent, None) else {
                        continue;
                    };
                    let at = format!("{name} @ {logical}px x {scale_percent}%");
                    checked += 1;

                    let measured = renderer.measure_image(&handle);
                    assert!(
                        measured.width > 0 && measured.height > 0,
                        "{at} 量成 {measured:?}：渲染器没能加载这张图"
                    );

                    let widget: iced::Element<()> = image(handle)
                        .width(Length::Fixed(40.0))
                        .height(Length::Fixed(40.0))
                        .content_fit(ContentFit::Contain)
                        .into();
                    let mut tree = Tree::new(&widget);
                    let node = widget.as_widget().layout(
                        &mut tree,
                        &renderer,
                        &Limits::new(Size::ZERO, viewport.size()),
                    );
                    widget.as_widget().draw(
                        &tree,
                        &mut renderer,
                        &iced::Theme::Dark,
                        &renderer::Style::default(),
                        iced::advanced::layout::Layout::new(&node),
                        mouse::Cursor::Unavailable,
                        &viewport,
                    );

                    let iced::Renderer::Secondary(skia) = &mut renderer else {
                        unreachable!("test_renderer always uses tiny-skia")
                    };
                    for layer in skia.layers() {
                        for drawn in &layer.images {
                            let b = drawn.bounds();
                            assert!(
                                b.x.is_finite()
                                    && b.y.is_finite()
                                    && b.width.is_finite()
                                    && b.height.is_finite(),
                                "{at} 画出了非有限边界 {b:?}"
                            );
                        }
                    }
                }
            }
        }

        assert!(checked > 0);
    }
}
