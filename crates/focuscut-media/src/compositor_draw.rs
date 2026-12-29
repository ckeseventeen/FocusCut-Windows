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
                blend_pixel(canvas, x, y, [0, 0, 0], 0.14);
            }
        }
    }
}

pub fn blit_rounded(canvas: &mut RgbaImage, src: &RgbaImage, ox: i64, oy: i64, radius: u32) {
    let r = radius as i64;
    let w = src.width() as i64;
    let h = src.height() as i64;
    for y in 0..src.height() {
        let cy = oy + y as i64;
        if cy < 0 || cy >= canvas.height() as i64 {
            continue;
        }
        for x in 0..src.width() {
            let cx = ox + x as i64;
            if cx < 0 || cx >= canvas.width() as i64 {
                continue;
            }
            if r == 0 || inside_rounded_rect(x as i64, y as i64, w, h, r) {
                canvas.put_pixel(cx as u32, cy as u32, *src.get_pixel(x, y));
            }
        }
    }
}

pub fn draw_ripple(img: &mut RgbaImage, cx: i32, cy: i32, progress: f64, sf: f64) {
    let rad = ((12.0 + progress * 34.0) * sf).round() as i32;
    let alpha = (1.0 - progress).clamp(0.0, 1.0) * 0.7;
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

pub fn draw_keystroke_pill(img: &mut RgbaImage, sf: f64) {
    let w = (120.0 * sf).round() as u32;
    let h = (34.0 * sf).round() as u32;
    let x0 = img.width().saturating_sub(w) / 2;
    let y0 = img.height().saturating_sub(h + (28.0 * sf) as u32);
    for y in y0..(y0 + h).min(img.height()) {
        for x in x0..(x0 + w).min(img.width()) {
            blend_pixel(img, x, y, [18, 22, 32], 0.82);
        }
    }
}

pub fn draw_subtitle_backing(canvas: &mut RgbaImage, sf: f64) {
    let h = (44.0 * sf).round().max(18.0) as u32;
    let w = (canvas.width() * 3 / 5).max(80);
    let x0 = canvas.width().saturating_sub(w) / 2;
    let y0 = canvas.height().saturating_sub(h + (20.0 * sf) as u32);
    for y in y0..(y0 + h).min(canvas.height()) {
        for x in x0..(x0 + w).min(canvas.width()) {
            blend_pixel(canvas, x, y, [10, 12, 16], 0.72);
        }
    }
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
