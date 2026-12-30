use focuscut_core::model::{RedactionRegion, RedactionStyle};
use image::{imageops, Rgba, RgbaImage};

pub fn build_wallpaper(w: u32, h: u32, name: &str, custom: Option<&RgbaImage>) -> RgbaImage {
    if let Some(img) = custom {
        return imageops::resize(img, w, h, imageops::FilterType::Triangle);
    }
    let (c0, c1) = match name {
        "gradient_sunset" => ([255.0, 120.0, 90.0], [110.0, 48.0, 130.0]),
        "gradient_ocean" => ([20.0, 90.0, 150.0], [18.0, 180.0, 165.0]),
        "gradient_forest" => ([22.0, 62.0, 48.0], [64.0, 130.0, 92.0]),
        "solid_dark" => ([24.0, 26.0, 32.0], [24.0, 26.0, 32.0]),
        "solid_light" => ([236.0, 240.0, 246.0], [225.0, 231.0, 240.0]),
        _ => ([18.0, 24.0, 48.0], [52.0, 36.0, 92.0]),
    };
    let mut img = RgbaImage::new(w, h);
    let wf = w.max(1) as f64;
    let hf = h.max(1) as f64;
    for y in 0..h {
        let vy = y as f64 / hf;
        for x in 0..w {
            let t = ((x as f64 / wf) * 0.65 + vy * 0.35).clamp(0.0, 1.0);
            img.put_pixel(
                x,
                y,
                Rgba([
                    (c0[0] + (c1[0] - c0[0]) * t) as u8,
                    (c0[1] + (c1[1] - c0[1]) * t) as u8,
                    (c0[2] + (c1[2] - c0[2]) * t) as u8,
                    255,
                ]),
            );
        }
    }
    img
}

pub fn build_placeholder_desktop(w: u32, h: u32) -> RgbaImage {
    let mut img = RgbaImage::from_pixel(w, h, Rgba([28, 32, 42, 255]));
    let bar_h = (h / 18).clamp(18, 42);
    for y in 0..bar_h.min(h) {
        for x in 0..w {
            img.put_pixel(x, y, Rgba([40, 46, 60, 255]));
        }
    }
    let panel_x = (w / 10).min(w);
    let panel_y = (h / 6).min(h);
    let panel_w = (w * 4 / 5).min(w - panel_x);
    let panel_h = (h * 2 / 3).min(h - panel_y);
    for y in panel_y..panel_y + panel_h {
        for x in panel_x..panel_x + panel_w {
            img.put_pixel(x, y, Rgba([20, 23, 30, 255]));
        }
    }
    let line_h = (panel_h / 26).max(3);
    for row in 0..10 {
        let ly = panel_y + line_h * 2 + row * line_h * 2;
        let lw = ((panel_w * ((row * 37 + 45) % 60 + 25)) / 100).min(panel_w.saturating_sub(20));
        if ly + line_h >= panel_y + panel_h {
            break;
        }
        let col = if row % 3 == 0 {
            Rgba([88, 166, 255, 255])
        } else if row % 3 == 1 {
            Rgba([139, 233, 180, 255])
        } else {
            Rgba([198, 206, 224, 255])
        };
        for y in ly..ly + line_h {
            for x in (panel_x + 16)..(panel_x + 16 + lw) {
                if x < w && y < h {
                    img.put_pixel(x, y, col);
                }
            }
        }
    }
    img
}

pub fn apply_redaction(img: &mut RgbaImage, r: &RedactionRegion) {
    let x0 = (r.x * img.width() as f64).round().clamp(0.0, img.width() as f64) as u32;
    let y0 = (r.y * img.height() as f64).round().clamp(0.0, img.height() as f64) as u32;
    let x1 = (x0 + (r.width * img.width() as f64).round() as u32).min(img.width());
    let y1 = (y0 + (r.height * img.height() as f64).round() as u32).min(img.height());
    match r.style {
        RedactionStyle::Solid => {
            for y in y0..y1 {
                for x in x0..x1 {
                    img.put_pixel(x, y, Rgba([16, 18, 22, 255]));
                }
            }
        }
        RedactionStyle::Mosaic | RedactionStyle::Blur => {
            let block = if r.style == RedactionStyle::Mosaic { 12u32 } else { 6u32 };
            let mut by = y0;
            while by < y1 {
                let mut bx = x0;
                while bx < x1 {
                    let ex = (bx + block).min(x1);
                    let ey = (by + block).min(y1);
                    let (mut sr, mut sg, mut sb, mut cnt) = (0u64, 0u64, 0u64, 0u64);
                    for y in by..ey {
                        for x in bx..ex {
                            let p = img.get_pixel(x, y);
                            sr += p[0] as u64;
                            sg += p[1] as u64;
                            sb += p[2] as u64;
                            cnt += 1;
                        }
                    }
                    if let (Some(r), Some(g), Some(b)) =
                        (sr.checked_div(cnt), sg.checked_div(cnt), sb.checked_div(cnt))
                    {
                        let col = Rgba([r as u8, g as u8, b as u8, 255]);
                        for y in by..ey {
                            for x in bx..ex {
                                img.put_pixel(x, y, col);
                            }
                        }
                    }
                    bx = ex;
                }
                by = (by + block).min(y1);
            }
        }
    }
}
