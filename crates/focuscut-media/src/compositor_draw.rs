use crate::text_render::{draw_text_centered, measure_text_width};
use image::{Rgba, RgbaImage};

pub fn draw_soft_shadow(canvas: &mut RgbaImage, ox: i64, oy: i64, w: u32, h: u32, radius: u32) {
    let spread = 12i64;
    let x0 = (ox - spread).max(0) as u32;
    let y0 = (oy - spread / 2 + 6).max(0) as u32;
    let x1 = (ox + w as i64 + spread).min(canvas.width() as i64) as u32;
    let y1 = (oy + h as i64 + spread + 8).min(canvas.height() as i64) as u32;
    let r = radius as i64;
    for y in y0..y1 {
        for x in x0..x1 {
            if !inside_rounded_rect(x as i64 - ox, y as i64 - oy, w as i64, h as i64, r) {
                blend_pixel(canvas, x, y, [0, 0, 0], 0.16);
            }
        }
    }
}

pub fn blit_rounded(canvas: &mut RgbaImage, src: &RgbaImage, ox: i64, oy: i64, radius: u32) {
    let r = radius as i64;
    let sw = src.width();
    let sh = src.height();
    let cw = canvas.width();
    let ch = canvas.height();
    let w = sw as i64;
    let h = sh as i64;
    let full_x_in_bounds = ox >= 0 && ox + w <= cw as i64;

    if full_x_in_bounds {
        let ox_u = ox as usize;
        let row_bytes = sw as usize * 4;
        let dst_stride = cw as usize * 4;
        let src_raw = src.as_raw();
        let dst_raw = canvas.as_mut();
        for y in 0..sh {
            let cy = oy + y as i64;
            if cy < 0 || cy >= ch as i64 {
                continue;
            }
            let yi = y as i64;
            if r == 0 || (yi >= r && yi < h - r) {
                let s_off = y as usize * row_bytes;
                let d_off = cy as usize * dst_stride + ox_u * 4;
                dst_raw[d_off..d_off + row_bytes].copy_from_slice(&src_raw[s_off..s_off + row_bytes]);
            } else {
                for x in 0..sw {
                    if inside_rounded_rect(x as i64, yi, w, h, r) {
                        let s_off = (y as usize * sw as usize + x as usize) * 4;
                        let d_off = cy as usize * dst_stride + (ox_u + x as usize) * 4;
                        dst_raw[d_off..d_off + 4].copy_from_slice(&src_raw[s_off..s_off + 4]);
                    }
                }
            }
        }
        return;
    }

    for y in 0..sh {
        let cy = oy + y as i64;
        if cy < 0 || cy >= ch as i64 {
            continue;
        }
        for x in 0..sw {
            let cx = ox + x as i64;
            if cx < 0 || cx >= cw as i64 {
                continue;
            }
            if r == 0 || inside_rounded_rect(x as i64, y as i64, w, h, r) {
                canvas.put_pixel(cx as u32, cy as u32, *src.get_pixel(x, y));
            }
        }
    }
}

pub fn draw_ios_bezel(
    canvas: &mut RgbaImage,
    inner_x: i64,
    inner_y: i64,
    inner_w: u32,
    inner_h: u32,
    inner_radius: u32,
    sf: f64,
) {
    let border = (10.0 * sf).round().max(4.0) as i64;
    let bx = inner_x - border;
    let by = inner_y - border;
    let bw = inner_w as i64 + border * 2;
    let bh = inner_h as i64 + border * 2;
    let br = inner_radius as i64 + border;
    let x0 = bx.max(0) as u32;
    let y0 = by.max(0) as u32;
    let x1 = (bx + bw).min(canvas.width() as i64) as u32;
    let y1 = (by + bh).min(canvas.height() as i64) as u32;
    for y in y0..y1 {
        for x in x0..x1 {
            let lx = x as i64 - bx;
            let ly = y as i64 - by;
            if inside_rounded_rect(lx, ly, bw, bh, br) {
                let is_rim = lx < 2 || ly < 2 || lx >= bw - 2 || ly >= bh - 2;
                let rgb = if is_rim { [94, 100, 114] } else { [20, 22, 26] };
                canvas.put_pixel(x, y, Rgba([rgb[0], rgb[1], rgb[2], 255]));
            }
        }
    }
}

pub fn draw_dynamic_island(
    canvas: &mut RgbaImage,
    inner_x: i64,
    inner_y: i64,
    inner_w: u32,
    inner_h: u32,
    sf: f64,
) {
    let island_w = (inner_w as f64 * 0.28).round().max(24.0) as i64;
    let island_h = (inner_h as f64 * 0.036).round().max(8.0) as i64;
    let ix = inner_x + (inner_w as i64 - island_w) / 2;
    let iy = inner_y + (10.0 * sf).round().max(4.0) as i64;
    let r = island_h / 2;
    let x0 = ix.max(0) as u32;
    let y0 = iy.max(0) as u32;
    let x1 = (ix + island_w).min(canvas.width() as i64) as u32;
    let y1 = (iy + island_h).min(canvas.height() as i64) as u32;
    for y in y0..y1 {
        for x in x0..x1 {
            if inside_rounded_rect(x as i64 - ix, y as i64 - iy, island_w, island_h, r) {
                canvas.put_pixel(x, y, Rgba([10, 11, 14, 255]));
            }
        }
    }
}

pub fn draw_ripple(img: &mut RgbaImage, cx: i32, cy: i32, progress: f64, sf: f64) {
    let rad = ((12.0 + progress * 34.0) * sf).round() as i32;
    let alpha = (1.0 - progress).clamp(0.0, 1.0) * 0.72;
    for dy in -rad..=rad {
        for dx in -rad..=rad {
            let d = ((dx * dx + dy * dy) as f64).sqrt();
            if (d - rad as f64).abs() <= 2.5 * sf {
                let px = cx + dx;
                let py = cy + dy;
                if px >= 0 && py >= 0 && (px as u32) < img.width() && (py as u32) < img.height() {
                    blend_pixel(img, px as u32, py as u32, [96, 175, 255], alpha);
                }
            }
        }
    }
}

pub fn draw_cursor_arrow(img: &mut RgbaImage, x: i32, y: i32, opacity: f64, sf: f64) {
    let size = (20.0 * sf).round().max(10.0) as i32;
    for dy in 0..size {
        let max_dx = (dy * 2 / 3).max(1);
        for dx in 0..=max_dx {
            let px = x + dx;
            let py = y + dy;
            if px >= 0 && py >= 0 && (px as u32) < img.width() && (py as u32) < img.height() {
                let edge = dx == 0 || dx == max_dx || dy == size - 1;
                let rgb = if edge { [15, 18, 24] } else { [255, 255, 255] };
                blend_pixel(img, px as u32, py as u32, rgb, opacity);
            }
        }
    }
}

pub fn draw_keystroke_pill(canvas: &mut RgbaImage, key_combo: &str, sf: f64) {
    let label = key_combo.trim();
    if label.is_empty() {
        return;
    }
    let font_px = (20.0 * sf).max(11.0) as f32;
    let text_w = measure_text_width(label, font_px);
    let pad_x = (24.0 * sf).round().max(10.0) as u32;
    let w = (text_w + pad_x * 2).min(canvas.width().saturating_sub(24)).max(64);
    let h = (38.0 * sf).round().max(22.0) as u32;
    let x0 = canvas.width().saturating_sub(w) / 2;
    let y0 = canvas.height().saturating_sub(h + (76.0 * sf).round().max(32.0) as u32);
    let r = (10.0 * sf).round().max(4.0) as i64;
    for y in y0..(y0 + h).min(canvas.height()) {
        for x in x0..(x0 + w).min(canvas.width()) {
            if inside_rounded_rect((x - x0) as i64, (y - y0) as i64, w as i64, h as i64, r) {
                blend_pixel(canvas, x, y, [18, 22, 32], 0.86);
            }
        }
    }
    draw_text_centered(
        canvas,
        label,
        (x0 + w / 2) as i32,
        (y0 + h / 2) as i32,
        font_px,
        [255, 255, 255],
        0.96,
    );
}

pub fn draw_subtitle_backing(canvas: &mut RgbaImage, text: &str, sf: f64) {
    let label = text.trim();
    if label.is_empty() {
        return;
    }
    let max_bar_w = (canvas.width() * 88 / 100).max(80);
    let font_px = (28.0 * sf).max(12.0) as f32;
    let text_w = measure_text_width(label, font_px);
    let pad_x = (32.0 * sf).round().max(12.0) as u32;
    let w = (text_w + pad_x * 2).min(max_bar_w).max(80);
    let h = (48.0 * sf).round().max(22.0) as u32;
    let x0 = canvas.width().saturating_sub(w) / 2;
    let y0 = canvas.height().saturating_sub(h + (20.0 * sf).round().max(10.0) as u32);
    let r = (12.0 * sf).round().max(4.0) as i64;
    for y in y0..(y0 + h).min(canvas.height()) {
        for x in x0..(x0 + w).min(canvas.width()) {
            if inside_rounded_rect((x - x0) as i64, (y - y0) as i64, w as i64, h as i64, r) {
                blend_pixel(canvas, x, y, [10, 12, 16], 0.78);
            }
        }
    }
    let eff_px = if text_w + pad_x * 2 > max_bar_w {
        let ratio = (max_bar_w.saturating_sub(pad_x * 2).max(40) as f32) / text_w.max(1) as f32;
        (font_px * ratio).max(10.0)
    } else {
        font_px
    };
    draw_text_centered(
        canvas,
        label,
        (x0 + w / 2) as i32,
        (y0 + h / 2) as i32,
        eff_px,
        [255, 255, 255],
        0.98,
    );
}

fn inside_rounded_rect(x: i64, y: i64, w: i64, h: i64, r: i64) -> bool {
    if r <= 0 {
        return true;
    }
    let rx = if x < r {
        r - x
    } else if x >= w - r {
        x - (w - r - 1)
    } else {
        return true;
    };
    let ry = if y < r {
        r - y
    } else if y >= h - r {
        y - (h - r - 1)
    } else {
        return true;
    };
    rx * rx + ry * ry <= r * r
}

fn blend_pixel(img: &mut RgbaImage, x: u32, y: u32, rgb: [u8; 3], alpha: f64) {
    let a = alpha.clamp(0.0, 1.0);
    let dst = img.get_pixel(x, y);
    let r = (dst[0] as f64 * (1.0 - a) + rgb[0] as f64 * a) as u8;
    let g = (dst[1] as f64 * (1.0 - a) + rgb[1] as f64 * a) as u8;
    let b = (dst[2] as f64 * (1.0 - a) + rgb[2] as f64 * a) as u8;
    img.put_pixel(x, y, Rgba([r, g, b, 255]));
}
