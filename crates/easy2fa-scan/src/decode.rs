//! QR-code decoding helpers built on `rqrr`.
//!
//! The decoders accept raw pixel buffers so every camera backend can feed
//! frames directly without going through an image file format.

use rqrr::PreparedImage;

/// Convert an RGB888 buffer (row-major, 3 bytes per pixel) to 8-bit luma.
pub fn rgb_to_gray(rgb: &[u8], width: u32, height: u32) -> Vec<u8> {
    let pixels = width as usize * height as usize;
    let mut gray = Vec::with_capacity(pixels);
    for px in rgb.as_chunks::<3>().0.iter().take(pixels) {
        let luma = (77 * u32::from(px[0]) + 150 * u32::from(px[1]) + 29 * u32::from(px[2])) >> 8;
        gray.push(luma as u8);
    }
    gray
}

/// Decode every QR code found in an 8-bit grayscale image (row-major).
///
/// Returns the distinct non-empty payloads in detection order. Invalid or
/// unreadable grids are skipped.
pub fn decode_grayscale(gray: &[u8], width: u32, height: u32) -> Vec<String> {
    let (w, h) = (width as usize, height as usize);
    if w == 0 || h == 0 || gray.len() < w.saturating_mul(h) {
        return Vec::new();
    }
    let mut prepared = PreparedImage::prepare_from_greyscale(w, h, |x, y| gray[y * w + x]);
    let mut out: Vec<String> = Vec::new();
    for grid in prepared.detect_grids() {
        if let Ok((_meta, content)) = grid.decode() {
            let text = content.trim().to_owned();
            if !text.is_empty() && !out.contains(&text) {
                out.push(text);
            }
        }
    }
    out
}

/// Decode every QR code found in an RGB888 buffer (row-major).
pub fn decode_rgb(rgb: &[u8], width: u32, height: u32) -> Vec<String> {
    let needed = width as usize * height as usize * 3;
    if width == 0 || height == 0 || rgb.len() < needed {
        return Vec::new();
    }
    let gray = rgb_to_gray(rgb, width, height);
    decode_grayscale(&gray, width, height)
}

/// Decode QR codes from an encoded image (PNG, JPEG, WebP, GIF, BMP).
///
/// Very large photos are downscaled first so scanning a screenshot or camera
/// roll photo stays fast.
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
pub fn decode_image_bytes(bytes: &[u8]) -> Result<Vec<String>, String> {
    use image::GenericImageView;

    const MAX_EDGE: u32 = 1600;

    let image =
        image::load_from_memory(bytes).map_err(|err| format!("Unsupported image: {err}"))?;
    let (w, h) = image.dimensions();
    if w == 0 || h == 0 {
        return Err("The image is empty".into());
    }
    let mut rgb = image.to_rgb8();
    if w > MAX_EDGE || h > MAX_EDGE {
        let scale = f64::from(MAX_EDGE) / f64::from(w.max(h));
        let nw = ((f64::from(w) * scale).round() as u32).max(1);
        let nh = ((f64::from(h) * scale).round() as u32).max(1);
        rgb = image::imageops::resize(&rgb, nw, nh, image::imageops::FilterType::Triangle);
    }
    let (w, h) = rgb.dimensions();
    Ok(decode_rgb(rgb.as_raw(), w, h))
}

/// Encode an RGB888 preview frame as baseline JPEG for the desktop WebView.
#[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
pub fn encode_preview_jpeg(
    rgb: &[u8],
    width: u32,
    height: u32,
    quality: u8,
) -> Result<Vec<u8>, String> {
    use image::ExtendedColorType;
    use image::codecs::jpeg::JpegEncoder;

    let expected = width as usize * height as usize * 3;
    if width == 0 || height == 0 || rgb.len() != expected {
        return Err("Invalid preview frame".into());
    }
    let mut out = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut out, quality);
    encoder
        .encode(rgb, width, height, ExtendedColorType::Rgb8)
        .map_err(|err| format!("Failed to encode preview: {err}"))?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::RgbImage;
    use qrcode::{Color, QrCode};

    fn render_qr(payload: &str) -> (Vec<u8>, Vec<u8>, u32, u32) {
        let code = QrCode::new(payload.as_bytes()).expect("encode QR");
        let modules = code.width();
        let colors = code.to_colors();
        let scale = 4usize;
        let quiet = 4usize;
        let side = (modules + quiet * 2) * scale;
        let mut gray = vec![255u8; side * side];
        for my in 0..modules {
            for mx in 0..modules {
                if colors[my * modules + mx] != Color::Dark {
                    continue;
                }
                let x0 = (mx + quiet) * scale;
                let y0 = (my + quiet) * scale;
                for y in y0..y0 + scale {
                    for x in x0..x0 + scale {
                        gray[y * side + x] = 0;
                    }
                }
            }
        }
        let mut rgb = Vec::with_capacity(side * side * 3);
        for luma in &gray {
            rgb.extend_from_slice(&[*luma, *luma, *luma]);
        }
        (gray, rgb, side as u32, side as u32)
    }

    #[test]
    fn decodes_greyscale_and_rgb() {
        let payload = "otpauth://totp/GitHub:alice?secret=JBSWY3DPEHPK3PXP&issuer=GitHub";
        let (gray, rgb, width, height) = render_qr(payload);
        assert_eq!(
            decode_grayscale(&gray, width, height),
            vec![payload.to_owned()]
        );
        assert_eq!(decode_rgb(&rgb, width, height), vec![payload.to_owned()]);
    }

    #[test]
    fn decodes_steam_uri_and_rotated_code() {
        let payload = "steam://S1234567890ABC";
        let (_gray, rgb, width, height) = render_qr(payload);
        let rotated = image::imageops::rotate90(&RgbImage::from_raw(width, height, rgb).unwrap());
        assert_eq!(
            decode_rgb(rotated.as_raw(), rotated.width(), rotated.height()),
            vec![payload.to_owned()]
        );
    }

    #[test]
    fn ignores_blank_and_invalid_input() {
        assert!(decode_grayscale(&[255; 64], 8, 8).is_empty());
        assert!(decode_rgb(&[], 0, 0).is_empty());
        assert!(decode_rgb(&[0; 10], 10, 10).is_empty());
        assert!(decode_grayscale(&[0; 10], 4, 4).is_empty());
    }

    #[cfg(any(target_os = "macos", target_os = "windows", target_os = "linux"))]
    #[test]
    fn decodes_encoded_image_and_builds_jpeg_preview() {
        let payload = "otpauth://totp/Example:alice?secret=JBSWY3DPEHPK3PXP";
        let (_gray, rgb, width, height) = render_qr(payload);
        let png = {
            let mut out = std::io::Cursor::new(Vec::new());
            image::DynamicImage::ImageRgb8(RgbImage::from_raw(width, height, rgb).unwrap())
                .write_to(&mut out, image::ImageFormat::Png)
                .unwrap();
            out.into_inner()
        };
        assert_eq!(decode_image_bytes(&png).unwrap(), vec![payload.to_owned()]);

        let jpeg = encode_preview_jpeg(&[128; 16 * 16 * 3], 16, 16, 70).unwrap();
        assert_eq!(&jpeg[..3], &[0xff, 0xd8, 0xff]);
        assert!(encode_preview_jpeg(&[0; 3], 16, 16, 70).is_err());
    }
}
