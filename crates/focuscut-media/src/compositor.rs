use crate::compositor_draw::{
    blit_rounded, draw_cursor_arrow, draw_keystroke_pill, draw_ripple, draw_soft_shadow,
    draw_subtitle_backing,
};
use focuscut_core::constants::AppConstants;
use focuscut_core::model::{MouseEvent, RedactionRegion, RedactionStyle, Style, Timeline};
use focuscut_core::subtitles::SubtitleCue;
use focuscut_core::zoom::{CursorSample, CursorSmoother, ZoomEvaluator};
use image::{imageops, Rgba, RgbaImage};
use std::path::Path;

pub struct CompositorResources {
    pub custom_wallpaper: Option<RgbaImage>,
    pub smoothed_cursor: Vec<CursorSample>,
}

impl CompositorResources {
    pub fn build(events: &[MouseEvent], project_root: &Path, style: &Style) -> Self {
        let custom_wallpaper = if style.wallpaper.starts_with("assets/")
            || style.wallpaper.starts_with("derived/")
        {
            image::open(project_root.join(&style.wallpaper))
                .ok()
                .map(|im| im.to_rgba8())
        } else {
            None
        };
        Self {
            custom_wallpaper,
            smoothed_cursor: CursorSmoother::smoothed_samples(events),
        }
    }
}

pub struct FrameCompositor;

impl FrameCompositor {
    #[allow(clippy::too_many_arguments)]
    pub fn render_frame(
        out_w: u32,
        out_h: u32,
        source_us: i64,
        style: &Style,
        timeline: &Timeline,
        screen_frame: Option<&RgbaImage>,
        camera_frame: Option<&RgbaImage>,
        events: &[MouseEvent],
        redactions: &[RedactionRegion],
        active_subtitle: Option<&SubtitleCue>,
        res: &CompositorResources,
        disable_zoom: bool,
    ) -> RgbaImage {
        let mut canvas =
            build_wallpaper(out_w, out_h, &style.wallpaper, res.custom_wallpaper.as_ref());

        let scale_factor = (out_h as f64 / 1080.0).max(0.25);
        let pad = (style.padding_px.max(0) as f64 * scale_factor).round() as u32;
        let max_pad_x = (out_w / 4).min(pad);
        let max_pad_y = (out_h / 4).min(pad);
        let inner_w = out_w.saturating_sub(max_pad_x * 2).max(16);
        let inner_h = out_h.saturating_sub(max_pad_y * 2).max(16);

        let mut content = match screen_frame {
            Some(src) => imageops::resize(src, inner_w, inner_h, imageops::FilterType::Triangle),
            None => build_placeholder_desktop(inner_w, inner_h),
        };

        for region in redactions {
            if region.is_valid() && region.range().contains_us(source_us) {
                apply_redaction(&mut content, region);
            }
        }

        let zoom = if disable_zoom {
            focuscut_core::zoom::EvaluatedZoom {
                scale: 1.0,
                target: focuscut_core::model::TargetPoint { x: 0.5, y: 0.5 },
            }
        } else {
            ZoomEvaluator::evaluate(source_us, &timeline.zooms)
        };
        if zoom.scale > 1.001 {
            content = apply_zoom(&content, zoom.scale, zoom.target.x, zoom.target.y);
        }

        if style.cursor_enabled || style.click_effect_enabled || style.keystroke_overlay_enabled {
            if let Some(cs) = CursorSmoother::state(
                source_us,
                events,
                Some(&res.smoothed_cursor),
                style.cursor_idle_fade_enabled,
            ) {
                let px = (cs.x * content.width() as f64).round() as i32;
                let py = (cs.y * content.height() as f64).round() as i32;
                if style.click_effect_enabled {
                    if let Some(progress) = cs.click_ripple_progress {
                        draw_ripple(&mut content, px, py, progress, scale_factor);
                    }
                }
                if style.cursor_enabled && cs.opacity > 0.02 {
                    draw_cursor_arrow(&mut content, px, py, cs.opacity, scale_factor);
                }
                if style.keystroke_overlay_enabled && cs.active_keystroke.is_some() {
                    draw_keystroke_pill(&mut content, scale_factor);
                }
            }
        }

        let radius = (style.corner_radius_px.max(0) as f64 * scale_factor).round() as u32;
        let off_x = ((out_w - inner_w) / 2) as i64;
        let off_y = ((out_h - inner_h) / 2) as i64;
        draw_soft_shadow(&mut canvas, off_x, off_y, inner_w, inner_h, radius);
        blit_rounded(&mut canvas, &content, off_x, off_y, radius);

        if style.portrait_mode != "off" {
            let mut pip_scale = style
                .portrait_scale
                .clamp(AppConstants::PORTRAIT_MIN_SCALE, AppConstants::PORTRAIT_MAX_SCALE);
            if style.portrait_shrink_on_zoom && zoom.scale > 1.001 {
                let t = ((zoom.scale - 1.0) / 0.6).clamp(0.0, 1.0);
                pip_scale *= 1.0 - t * (1.0 - AppConstants::PORTRAIT_ZOOM_SHRINK_SCALE);
            }
            draw_portrait_pip(&mut canvas, style, pip_scale, camera_frame);
        }

        if style.subtitles_burn_enabled && active_subtitle.is_some() {
            draw_subtitle_backing(&mut canvas, scale_factor);
        }

        canvas
    }
}

fn build_wallpaper(w: u32, h: u32, name: &str, custom: Option<&RgbaImage>) -> RgbaImage {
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

fn build_placeholder_desktop(w: u32, h: u32) -> RgbaImage {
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
        let lw = ((panel_w * ((row * 37 + 45) % 60 + 25)) / 100).min(panel_w - 20);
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

fn apply_redaction(img: &mut RgbaImage, r: &RedactionRegion) {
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
                    if cnt > 0 {
                        let col = Rgba([(sr / cnt) as u8, (sg / cnt) as u8, (sb / cnt) as u8, 255]);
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

fn apply_zoom(src: &RgbaImage, scale: f64, tx: f64, ty: f64) -> RgbaImage {
    let (w, h) = (src.width(), src.height());
    let crop_w = ((w as f64 / scale).round() as u32).clamp(1, w);
    let crop_h = ((h as f64 / scale).round() as u32).clamp(1, h);
    let left_f = ((scale - 1.0) * tx * w as f64) / scale;
    let top_f = ((scale - 1.0) * ty * h as f64) / scale;
    let x = left_f.round().clamp(0.0, (w - crop_w) as f64) as u32;
    let y = top_f.round().clamp(0.0, (h - crop_h) as f64) as u32;
    let cropped = imageops::crop_imm(src, x, y, crop_w, crop_h).to_image();
    imageops::resize(&cropped, w, h, imageops::FilterType::Triangle)
}

fn draw_portrait_pip(canvas: &mut RgbaImage, style: &Style, pip_scale: f64, cam: Option<&RgbaImage>) {
    let (cw, ch) = (canvas.width(), canvas.height());
    let ph = ((ch as f64 * pip_scale).round() as u32).clamp(32, ch / 2);
    let pw = if style.portrait_shape == "circle" {
        ph
    } else {
        (ph * 4 / 3).min(cw / 2)
    };
    let margin = ((ch as f64 * 0.055).round() as u32).max(12);
    let (px, py) = match style.portrait_corner.as_str() {
        "top_left" => (margin, margin),
        "top_right" => (cw.saturating_sub(margin + pw), margin),
        "center_left" => (margin, ch.saturating_sub(ph) / 2),
        "center_right" => (cw.saturating_sub(margin + pw), ch.saturating_sub(ph) / 2),
        "bottom_left" => (margin, ch.saturating_sub(margin + ph)),
        _ => (cw.saturating_sub(margin + pw), ch.saturating_sub(margin + ph)),
    };
    let mut pip = match cam {
        Some(im) => imageops::resize(im, pw, ph, imageops::FilterType::Triangle),
        None => {
            let mut ph_img = RgbaImage::from_pixel(pw, ph, Rgba([58, 72, 98, 255]));
            let (cx, cy) = (pw as f64 * 0.5, ph as f64 * 0.38);
            let head_r = (pw.min(ph) as f64 * 0.18).max(4.0);
            for y in 0..ph {
                for x in 0..pw {
                    let dx = x as f64 - cx;
                    let dy = y as f64 - cy;
                    if dx * dx + dy * dy <= head_r * head_r {
                        ph_img.put_pixel(x, y, Rgba([220, 228, 240, 255]));
                    }
                }
            }
            ph_img
        }
    };
    if style.portrait_mirrored {
        imageops::flip_horizontal_in_place(&mut pip);
    }
    let rad = match style.portrait_shape.as_str() {
        "circle" => ph.min(pw) / 2,
        "rounded_rect" => (ph / 8).max(8),
        _ => 0,
    };
    blit_rounded(canvas, &pip, px as i64, py as i64, rad);
}
