use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use image::{Rgba, RgbaImage};
use std::fs;
use std::sync::OnceLock;

struct FontSet {
    fonts: Vec<Vec<u8>>,
}

static FONTS: OnceLock<FontSet> = OnceLock::new();

fn loaded_fonts() -> &'static FontSet {
    FONTS.get_or_init(|| {
        let candidates: &[&str] = if cfg!(windows) {
            &[
                r"C:\Windows\Fonts\msyhbd.ttc",
                r"C:\Windows\Fonts\msyh.ttc",
                r"C:\Windows\Fonts\simhei.ttf",
                r"C:\Windows\Fonts\segoeuib.ttf",
                r"C:\Windows\Fonts\segoeui.ttf",
                r"C:\Windows\Fonts\arialbd.ttf",
                r"C:\Windows\Fonts\arial.ttf",
            ]
        } else if cfg!(target_os = "macos") {
            &[
                "/System/Library/Fonts/PingFang.ttc",
                "/System/Library/Fonts/Hiragino Sans GB.ttc",
                "/System/Library/Fonts/Helvetica.ttc",
            ]
        } else {
            &[
                "/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc",
                "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
                "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
                "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
                "/usr/share/fonts/opentype/ipafont-gothic/ipag.ttf",
            ]
        };
        let mut fonts = Vec::new();
        for path in candidates {
            if let Ok(bytes) = fs::read(path) {
                if FontRef::try_from_slice_and_index(&bytes, 0).is_ok() {
                    fonts.push(bytes);
                }
            }
        }
        FontSet { fonts }
    })
}

fn find_font_for_char<'a>(ch: char, set: &'a FontSet) -> Option<FontRef<'a>> {
    for bytes in &set.fonts {
        if let Ok(font) = FontRef::try_from_slice_and_index(bytes, 0) {
            if font.glyph_id(ch).0 != 0 {
                return Some(font);
            }
        }
    }
    None
}

pub fn measure_text_width(text: &str, px_size: f32) -> u32 {
    let set = loaded_fonts();
    if set.fonts.is_empty() {
        let char_w = (px_size * 0.62).max(4.0);
        return (text.chars().count() as f32 * char_w).ceil() as u32;
    }
    let scale = PxScale::from(px_size.max(8.0));
    let mut width = 0.0f32;
    for ch in text.chars() {
        if let Some(font) = find_font_for_char(ch, set) {
            let scaled = font.as_scaled(scale);
            width += scaled.h_advance(font.glyph_id(ch));
        } else {
            width += px_size * 0.6;
        }
    }
    width.ceil().max(0.0) as u32
}

/// Renders UTF-8 text (including CJK via OS font fallback, plus 5x7 ASCII bitmap fallback).
pub fn draw_text_centered(
    img: &mut RgbaImage,
    text: &str,
    center_x: i32,
    center_y: i32,
    px_size: f32,
    rgb: [u8; 3],
    alpha: f64,
) {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return;
    }
    let size = px_size.max(8.0);
    let set = loaded_fonts();
    let total_w = measure_text_width(trimmed, size) as i32;
    let mut pen_x = (center_x - total_w / 2) as f32;

    if set.fonts.is_empty() {
        draw_bitmap_fallback(img, trimmed, pen_x.round() as i32, center_y, size, rgb, alpha);
        return;
    }

    let scale = PxScale::from(size);
    let baseline_y = center_y as f32 + size * 0.34;
    let a_scale = alpha.clamp(0.0, 1.0);
    let (img_w, img_h) = (img.width() as i32, img.height() as i32);

    for ch in trimmed.chars() {
        let Some(font) = find_font_for_char(ch, set) else {
            draw_bitmap_char(img, ch, pen_x.round() as i32, center_y, size, rgb, a_scale);
            pen_x += size * 0.6;
            continue;
        };
        let scaled = font.as_scaled(scale);
        let glyph_id = font.glyph_id(ch);
        let advance = scaled.h_advance(glyph_id);
        let glyph = glyph_id.with_scale_and_position(scale, ab_glyph::point(pen_x, baseline_y));
        if let Some(outlined) = font.outline_glyph(glyph) {
            let bounds = outlined.px_bounds();
            outlined.draw(|gx, gy, cov| {
                let px = bounds.min.x as i32 + gx as i32;
                let py = bounds.min.y as i32 + gy as i32;
                if px >= 0 && py >= 0 && px < img_w && py < img_h {
                    let a = (cov as f64) * a_scale;
                    if a > 0.01 {
                        blend_px(img, px as u32, py as u32, rgb, a);
                    }
                }
            });
        }
        pen_x += advance;
    }
}

fn draw_bitmap_fallback(
    img: &mut RgbaImage,
    text: &str,
    start_x: i32,
    center_y: i32,
    px_size: f32,
    rgb: [u8; 3],
    alpha: f64,
) {
    let step = (px_size * 0.62).max(4.0);
    let mut x = start_x as f32;
    for ch in text.chars() {
        draw_bitmap_char(img, ch, x.round() as i32, center_y, px_size, rgb, alpha);
        x += step;
    }
}

fn draw_bitmap_char(
    img: &mut RgbaImage,
    ch: char,
    x0: i32,
    center_y: i32,
    px_size: f32,
    rgb: [u8; 3],
    alpha: f64,
) {
    let dot = (px_size / 7.0).round().max(1.0) as i32;
    let y0 = center_y - (dot * 7) / 2;
    let glyph = ascii_5x7(ch);
    let (iw, ih) = (img.width() as i32, img.height() as i32);
    for (row, &bits) in glyph.iter().enumerate() {
        for col in 0..5 {
            if ((bits >> (4 - col)) & 1) == 1 {
                for dy in 0..dot {
                    for dx in 0..dot {
                        let px = x0 + col * dot + dx;
                        let py = y0 + row as i32 * dot + dy;
                        if px >= 0 && py >= 0 && px < iw && py < ih {
                            blend_px(img, px as u32, py as u32, rgb, alpha);
                        }
                    }
                }
            }
        }
    }
}

fn blend_px(img: &mut RgbaImage, x: u32, y: u32, rgb: [u8; 3], alpha: f64) {
    let a = alpha.clamp(0.0, 1.0);
    let dst = img.get_pixel(x, y);
    img.put_pixel(
        x,
        y,
        Rgba([
            (dst[0] as f64 * (1.0 - a) + rgb[0] as f64 * a) as u8,
            (dst[1] as f64 * (1.0 - a) + rgb[1] as f64 * a) as u8,
            (dst[2] as f64 * (1.0 - a) + rgb[2] as f64 * a) as u8,
            255,
        ]),
    );
}

fn ascii_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        'C' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        'D' => [0b11100, 0b10010, 0b10001, 0b10001, 0b10001, 0b10010, 0b11100],
        'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01110],
        'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100],
        'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b10000, 0b11110, 0b00001, 0b00001, 0b11110],
        '6' => [0b01110, 0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110],
        '+' => [0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000],
        '-' => [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000],
        ' ' => [0; 7],
        _ => [0b11111, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11111],
    }
}
