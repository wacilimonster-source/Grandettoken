//! 11 渠道官方 Logo（素材与 `app/src/logos` 同源）与字母方块兜底。

use iced::widget::{container, image};
use iced::{Border, ContentFit, Element, Length};

use crate::theme::{txt as label, Tokens};

/// 非活跃渠道不借用浅品牌色（如豆包 #cae4ff 会让白字只有 1.3:1）。
const OFF_BG: iced::Color = crate::theme::hex(0x343d4f);

struct Asset {
    id: &'static str,
    bytes: &'static [u8],
}

const ASSETS: &[Asset] = &[
    Asset {
        id: "opencode-go",
        bytes: include_bytes!("../assets/logos/opencode.png"),
    },
    Asset {
        id: "deepseek",
        bytes: include_bytes!("../assets/logos/deepseek.png"),
    },
    Asset {
        id: "trae",
        bytes: include_bytes!("../assets/logos/trae.png"),
    },
    Asset {
        id: "workbuddy",
        bytes: include_bytes!("../assets/logos/workbuddy.png"),
    },
    Asset {
        id: "codex",
        bytes: include_bytes!("../assets/logos/chatgpt.png"),
    },
    Asset {
        id: "qoder",
        bytes: include_bytes!("../assets/logos/qoder.png"),
    },
    Asset {
        id: "qoder-cn",
        bytes: include_bytes!("../assets/logos/qoder.png"),
    },
    Asset {
        id: "workbuddy-ai",
        bytes: include_bytes!("../assets/logos/workbuddy.png"),
    },
    Asset {
        id: "minimax",
        bytes: include_bytes!("../assets/logos/minimax.png"),
    },
    Asset {
        id: "doubao",
        bytes: include_bytes!("../assets/logos/doubao.png"),
    },
    Asset {
        id: "antigravity",
        bytes: include_bytes!("../assets/logos/antigravity.png"),
    },
];

fn canonical_logo_id(id: &str) -> &str {
    if id.starts_with("antigravity:") {
        "antigravity"
    } else {
        id
    }
}

/// `image::Handle::from_bytes` 每次都会新建句柄；在每帧重建卡片时会让
/// Iced 的图片缓存不断增长（实测 10 分钟涨到 300 MB）。句柄只建一次并复用。
#[cfg(test)]
fn asset_of(id: &str) -> Option<&'static Asset> {
    let key = canonical_logo_id(id);
    ASSETS.iter().find(|a| a.id == key)
}

/// 回归用：全部嵌入 Logo 素材的名称与字节。
#[cfg(test)]
pub(crate) fn logo_assets() -> Vec<(String, &'static [u8])> {
    ASSETS.iter().map(|a| (a.id.to_string(), a.bytes)).collect()
}

/// 嵌入的 256px Logo 不直接交给渲染器：渲染器只做双线性过滤，直接缩到三十来像素会出锯齿，
/// 所以按窗口的物理像素重采样（见 `icons`）。句柄只建一次并复用，Iced 的图片缓存不会每帧增长。
fn handle_of(id: &str, size: f32) -> Option<image::Handle> {
    let key = canonical_logo_id(id);
    let asset = ASSETS.iter().find(|a| a.id == key)?;
    crate::icons::fitted_bytes(asset.bytes, size, None)
}

/// 兜底字母：2 位大写；短名不足两位时取名称前两个字（绝不显示小写 x / ×）。
pub fn short_label(short: &str, name: &str) -> String {
    let raw = short.trim();
    let name = name.trim();
    let base = if raw.chars().count() >= 2 {
        raw
    } else if !name.is_empty() {
        name
    } else {
        raw
    };
    let out: String = base
        .chars()
        .filter(|c| !c.is_whitespace())
        .take(2)
        .collect::<String>()
        .to_uppercase();
    if out.is_empty() || out == "X" || out == "×" {
        "··".into()
    } else {
        out
    }
}

/// 渠道图标：官方 Logo（正常态）或字母方块（未配置 / 失败用深灰，无官方标的活跃渠道用品牌色）。
pub fn channel_logo<'a>(
    t: Tokens,
    channel_id: &str,
    short: &str,
    name: &str,
    color_hex: &str,
    size: f32,
    active: bool,
) -> Element<'a, crate::Msg> {
    // 官方 SVG 在 tiny-skia 下会按固有尺寸画在错误原点；已全部转成 PNG
    // （SVG 用 Edge 无头渲染成 256×256 圆角瓦片，再嵌入），PNG 走 image 正常。
    if active {
        if let Some(handle) = handle_of(channel_id, size) {
            return container(
                image(handle)
                    .width(Length::Fixed(size))
                    .height(Length::Fixed(size))
                    .content_fit(ContentFit::Contain),
            )
            .width(Length::Fixed(size))
            .height(Length::Fixed(size))
            .into();
        }
    }
    let brand = letter_bg(t, active, color_hex);
    let letter = short_label(short, name);
    container(label(letter).size((size * 0.36).max(8.0)).color(iced::Color::WHITE))
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .center_x(Length::Fixed(size))
        .center_y(Length::Fixed(size))
        .style(move |_| container::Style {
            background: Some(brand.into()),
            border: Border {
                radius: (size * 0.24).into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .into()
}

fn letter_bg(t: Tokens, active: bool, color_hex: &str) -> iced::Color {
    if active {
        parse_color(color_hex).unwrap_or(t.bg3)
    } else {
        OFF_BG
    }
}

fn parse_color(raw: &str) -> Option<iced::Color> {
    let hex = raw.trim().trim_start_matches('#');
    if hex.len() != 6 && hex.len() != 3 {
        return None;
    }
    if hex.len() == 3 {
        let mut expanded = String::with_capacity(6);
        for ch in hex.chars() {
            expanded.push(ch);
            expanded.push(ch);
        }
        return parse_color(&format!("#{expanded}"));
    }
    let v = u32::from_str_radix(hex, 16).ok()?;
    Some(crate::theme::hex(v))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_provider_has_a_logo_asset() {
        for id in [
            "opencode-go",
            "deepseek",
            "trae",
            "workbuddy",
            "workbuddy-ai",
            "codex",
            "qoder",
            "qoder-cn",
            "minimax",
            "doubao",
            "antigravity",
            "antigravity:0123456789abcdef01234567",
        ] {
            assert!(asset_of(id).is_some(), "missing logo for {id}");
        }
    }

    #[test]
    fn fallback_label_never_looks_like_close() {
        assert_eq!(short_label("X", ""), "··");
        assert_eq!(short_label("", "DeepSeek"), "DE");
        assert_eq!(short_label("qo", "Qoder"), "QO");
    }

    #[test]
    fn inactive_letter_tile_uses_dark_neutral_background() {
        assert_eq!(letter_bg(crate::theme::DARK, false, "#cae4ff"), OFF_BG);
        assert_eq!(
            letter_bg(crate::theme::DARK, true, "#cae4ff"),
            parse_color("#cae4ff").unwrap()
        );
    }
}
