use crate::compositor_draw::{
    blit_rounded, draw_cursor_arrow, draw_dynamic_island, draw_ios_bezel, draw_keystroke_pill,
    draw_ripple, draw_soft_shadow, draw_subtitle_backing,
};
use crate::compositor_fx::{apply_redaction, build_placeholder_desktop, build_wallpaper};
use focuscut_core::constants::AppConstants;
use focuscut_core::model::{Layout, MouseEvent, RedactionRegion, Style, Timeline};
use focuscut_core::subtitles::SubtitleCue;
use focuscut_core::zoom::{CursorSample, CursorSmoother, ZoomEvaluator};
use image::{imageops, Rgba, RgbaImage};
use std::path::Path;
use std::sync::Mutex;

#[derive(Clone, PartialEq, Eq)]
struct BackdropKey {
    out_w: u32,
    out_h: u32,
    off_x: i64,
    off_y: i64,
    inner_w: u32,
    inner_h: u32,
    radius: u32,
    ios_bezel: bool,
}

pub struct CompositorResources {
    pub custom_wallpaper: Option<RgbaImage>,
    pub smoothed_cursor: Vec<CursorSample>,
    backdrop_cache: Mutex<Option<(BackdropKey, RgbaImage)>>,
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
            backdrop_cache: Mutex::new(None),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn get_or_build_backdrop(
        &self,
        out_w: u32,
        out_h: u32,
        off_x: i64,
        off_y: i64,
        inner_w: u32,
        inner_h: u32,
        radius: u32,
        ios_bezel: bool,
        wallpaper: &str,
        sf: f64,
    ) -> RgbaImage {
        let key = BackdropKey {
            out_w,
            out_h,
            off_x,
            off_y,
            inner_w,
            inner_h,
            radius,
            ios_bezel,
        };
        if let Ok(guard) = self.backdrop_cache.lock() {
            if let Some((cached_key, img)) = guard.as_ref() {
                if *cached_key == key {
                    return img.clone();
                }
            }
        }
        let mut bg = build_wallpaper(out_w, out_h, wallpaper, self.custom_wallpaper.as_ref());
        if ios_bezel {
            let pad = (10.0 * sf).round().max(4.0) as i64;
            draw_soft_shadow(
                &mut bg,
                off_x - pad,
                off_y - pad,
                inner_w + (pad * 2) as u32,
                inner_h + (pad * 2) as u32,
                radius + pad as u32,
            );
            draw_ios_bezel(&mut bg, off_x, off_y, inner_w, inner_h, radius, sf);
        } else {
            draw_soft_shadow(&mut bg, off_x, off_y, inner_w, inner_h, radius);
        }
        if let Ok(mut guard) = self.backdrop_cache.lock() {
            *guard = Some((key, bg.clone()));
        }
        bg
    }
}

pub fn active_layout_at(source_us: i64, timeline: &Timeline) -> Layout {
    timeline
        .segments
        .iter()
        .find(|s| s.range().contains_us(source_us))
        .and_then(|s| s.layout)
        .unwrap_or(Layout::MacWithPip)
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
        let scale_factor = (out_h as f64 / 1080.0).max(0.25);
        let pad = (style.padding_px.max(0) as f64 * scale_factor).round() as u32;
        let max_pad_x = (out_w / 4).min(pad);
        let max_pad_y = (out_h / 4).min(pad);
        let is_ios = active_layout_at(source_us, timeline) == Layout::IosShowcase;
        let show_ios_bezel = is_ios && style.ios_bezel_enabled;

        let (inner_w, inner_h) = if is_ios {
            let ih = out_h.saturating_sub(max_pad_y * 2).max(64);
            let iw = ((ih as f64 * 9.0 / 19.5).round() as u32)
                .clamp(36, out_w.saturating_sub(max_pad_x * 2).max(36));
            (iw, ih)
        } else {
            (
                out_w.saturating_sub(max_pad_x * 2).max(16),
                out_h.saturating_sub(max_pad_y * 2).max(16),
            )
        };
        let off_x = ((out_w - inner_w) / 2) as i64;
        let off_y = ((out_h - inner_h) / 2) as i64;
        let radius = if show_ios_bezel {
            (inner_w / 9).max(12)
        } else {
            (style.corner_radius_px.max(0) as f64 * scale_factor).round() as u32
        };

        let mut canvas = res.get_or_build_backdrop(
            out_w,
            out_h,
            off_x,
            off_y,
            inner_w,
            inner_h,
            radius,
            show_ios_bezel,
            &style.wallpaper,
            scale_factor,
        );

        let mut content = match screen_frame {
            Some(src) if src.width() == inner_w && src.height() == inner_h => src.clone(),
            Some(src) => imageops::resize(src, inner_w, inner_h, imageops::FilterType::Triangle),
            None => build_placeholder_desktop(inner_w, inner_h),
        };

        for region in redactions {
            if region.is_valid() && region.range().contains_us(source_us) {
                apply_redaction(&mut content, region);
            }
        }

        // Draw cursor and click ripple in source coordinates BEFORE zoom crop so they stay locked to UI targets.
        let mut active_keystroke: Option<String> = None;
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
                if style.keystroke_overlay_enabled {
                    active_keystroke = cs.active_keystroke;
                }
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

        blit_rounded(&mut canvas, &content, off_x, off_y, radius);
        if show_ios_bezel {
            draw_dynamic_island(&mut canvas, off_x, off_y, inner_w, inner_h, scale_factor);
        }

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

        if let Some(combo) = active_keystroke.as_deref() {
            draw_keystroke_pill(&mut canvas, combo, scale_factor);
        }

        if style.subtitles_burn_enabled {
            if let Some(cue) = active_subtitle {
                draw_subtitle_backing(&mut canvas, &cue.text, scale_factor);
            }
        }

        canvas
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
