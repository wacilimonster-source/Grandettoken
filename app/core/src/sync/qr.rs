//! 同步码二维码：只在本机渲染 SVG，不经过网络、不写日志。
//!
//! 二维码内容就是完整同步码（含解密密钥），所以调用方默认应遮罩展示，
//! 用户主动点「显示」时才生成；生成结果只进当前 WebView。

use qrcode::render::svg;
use qrcode::QrCode;

use super::error::{SyncError, QR};

pub const MAX_QR_TEXT_BYTES: usize = 1024;

pub fn svg(text: &str) -> Result<String, SyncError> {
    if text.is_empty() || text.len() > MAX_QR_TEXT_BYTES {
        return Err(SyncError::new(QR, "同步码长度不适合生成二维码"));
    }
    let code = QrCode::new(text.as_bytes())
        .map_err(|e| SyncError::new(QR, format!("二维码生成失败: {e:?}")))?;
    Ok(code
        .render::<svg::Color>()
        .min_dimensions(220, 220)
        .quiet_zone(true)
        .build())
}

/// 直接给出 RGBA 像素：桌面端用 `image` 渲染，避免 SVG 在不同 DPI 下
/// 不按 150×150 预留布局、盖住下方文字。四周保留 4 模块静区。
pub fn pixels(text: &str, scale: u32) -> Result<(u32, u32, Vec<u8>), SyncError> {
    if text.is_empty() || text.len() > MAX_QR_TEXT_BYTES {
        return Err(SyncError::new(QR, "同步码长度不适合生成二维码"));
    }
    let code = QrCode::new(text.as_bytes())
        .map_err(|e| SyncError::new(QR, format!("二维码生成失败: {e:?}")))?;
    let scale = scale.clamp(1, 16);
    let quiet = 4u32;
    let modules = code.to_colors();
    let width = code.width() as u32;
    let total = (width + quiet * 2) * scale;
    let mut rgba = vec![255u8; (total * total * 4) as usize];
    for (i, color) in modules.iter().enumerate() {
        if *color != qrcode::Color::Dark {
            continue;
        }
        let x = (i as u32 % width) + quiet;
        let y = (i as u32 / width) + quiet;
        for dy in 0..scale {
            for dx in 0..scale {
                let px = (x * scale + dx) as usize;
                let py = (y * scale + dy) as usize;
                let at = (py * total as usize + px) * 4;
                rgba[at] = 0;
                rgba[at + 1] = 0;
                rgba[at + 2] = 0;
                rgba[at + 3] = 255;
            }
        }
    }
    Ok((total, total, rgba))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_svg_without_embedding_the_code_as_text() {
        let code = "GT1.AQEAABEiM0RVZneImaq7zN3u_wABAgMEBQYHCAkKCwwNDg8QERITFBUWFxgZGhscHR4fBJYDxA";
        let out = svg(code).unwrap();
        assert!(out.contains("<svg"));
        assert!(out.contains("<path"));
        assert!(!out.contains(code), "二维码图形不应把同步码当文本写进 SVG");
    }

    #[test]
    fn rejects_empty_and_oversized() {
        assert_eq!(svg("").unwrap_err().code, QR);
        assert_eq!(svg(&"x".repeat(MAX_QR_TEXT_BYTES + 1)).unwrap_err().code, QR);
    }

    #[test]
    fn pixels_have_square_rgba_buffer_and_quiet_zone() {
        let code = "GT1.AQEAABEiM0RVZneImaq7zN3u_wABAgMEBQYHCAkKCwwNDg8QERITFBUWFxgZGhscHR4fBJYDxA";
        let (w, h, data) = pixels(code, 4).unwrap();
        assert_eq!(w, h);
        assert_eq!(data.len(), (w * h * 4) as usize);
        // 左上角静区必须是白色不透明。
        assert_eq!(&data[0..4], &[255, 255, 255, 255]);
    }
}
