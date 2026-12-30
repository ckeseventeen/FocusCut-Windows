use crate::commands_pipeline::load_timeline;
use crate::print_json;
use focuscut_core::constants::AppConstants;
use focuscut_core::model::{MouseEvent, MouseEventJsonl, MouseEventType, SegmentStatus};
use focuscut_core::package::{ProjectPackage, TimelineSnapshotStore};
use focuscut_core::zoom::{PortraitAvoidance, ZoomClusterer};
use focuscut_media::{ExportFormat, ExportOptions, ExportService, FfmpegTools, FrameAuditRenderer};
use std::path::Path;

pub fn frame(
    root: &Path,
    source_ms: Option<i64>,
    output_ms: Option<i64>,
    zoom_none: bool,
    ocr: bool,
    out: Option<&Path>,
) -> u8 {
    let pkg = ProjectPackage::new(root);
    let project = match pkg.load_project() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    let timeline = match load_timeline(&pkg, project.source_duration_us) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("error: failed to load timeline.json: {e}");
            return 1;
        }
    };
    let source_us = if let Some(oms) = output_ms {
        map_output_to_source_us(oms * 1_000, &timeline)
    } else if let Some(sms) = source_ms {
        (sms * 1_000).clamp(0, project.source_duration_us)
    } else {
        0
    };
    let default_out = pkg.derived_dir().join(format!("frame_{}ms.png", source_us / 1_000));
    let out_path = out.unwrap_or(&default_out);
    let tools = FfmpegTools::locate(None).ok();
    match FrameAuditRenderer::export_frame(&pkg, source_us, zoom_none, ocr, out_path, tools.as_ref()) {
        Ok(res) => {
            let _ = print_json(&res);
            0
        }
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

pub fn storyboard(root: &Path, from_ms: i64, to_ms: i64, every_ms: i64, out: Option<&Path>) -> u8 {
    let pkg = ProjectPackage::new(root);
    let default_out = pkg.derived_dir().join(format!("storyboard_{from_ms}-{to_ms}ms.png"));
    let out_path = out.unwrap_or(&default_out);
    let tools = FfmpegTools::locate(None).ok();
    match FrameAuditRenderer::export_storyboard(
        &pkg,
        from_ms.max(0) * 1_000,
        to_ms.max(0) * 1_000,
        every_ms.max(100) * 1_000,
        out_path,
        tools.as_ref(),
    ) {
        Ok(res) => {
            let _ = print_json(&res);
            0
        }
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

pub fn cut_preview(root: &Path, cut_index: usize, out: Option<&Path>) -> u8 {
    let pkg = ProjectPackage::new(root);
    let default_out = pkg.derived_dir().join(format!("cut_preview_{cut_index}.wav"));
    let out_path = out.unwrap_or(&default_out);
    match FrameAuditRenderer::export_cut_preview_wav(&pkg, cut_index, out_path) {
        Ok(path) => {
            let _ = print_json(&serde_json::json!({ "ok": true, "cutIndex": cut_index, "path": path }));
            0
        }
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn declare_click(
    root: &Path,
    t_ms: i64,
    x: f64,
    y: f64,
    event_type_raw: &str,
    key_combo: Option<String>,
    recluster: bool,
) -> u8 {
    if !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) {
        eprintln!("error: normalized x and y must be in [0.0, 1.0]");
        return 2;
    }
    let Some(event_type) = MouseEventType::parse(event_type_raw) else {
        eprintln!("error: unknown event type '{event_type_raw}'");
        return 2;
    };
    let pkg = ProjectPackage::new(root);
    let project = match pkg.load_project() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    let mut events = pkg.load_mouse_events().unwrap_or_default();
    let t_us = (t_ms * 1_000).clamp(0, project.source_duration_us);
    events.push(MouseEvent {
        t_us,
        event_type,
        x,
        y,
        delta_y: None,
        key_combo,
    });
    events.sort_by_key(|e| e.t_us);
    let jsonl = match MouseEventJsonl::encode(&events) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    if let Err(e) = pkg.write_atomically(jsonl.as_bytes(), &pkg.mouse_events_jsonl()) {
        eprintln!("error: {e}");
        return 1;
    }

    let mut zoom_count = None;
    if recluster {
        let mut tl = match load_timeline(&pkg, project.source_duration_us) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("error: failed to load timeline.json: {e}");
                return 1;
            }
        };
        let keeps: Vec<_> = tl
            .segments
            .iter()
            .filter(|s| s.status == SegmentStatus::Keep)
            .map(|s| s.range())
            .collect();
        let av = PortraitAvoidance::from_style(&project.style);
        tl.zooms = ZoomClusterer::generate_zooms(
            &events,
            project.source_duration_us,
            Some(&keeps),
            AppConstants::ZOOM_DEFAULT_SCALE,
            av.as_ref(),
            true,
            AppConstants::ZOOM_MIN_EFFECTIVE_DURATION_US,
        );
        let store = TimelineSnapshotStore::new(pkg.clone());
        if let Err(e) = store.commit(&tl, project.source_duration_us) {
            eprintln!("error: {e}");
            return 1;
        }
        zoom_count = Some(tl.zooms.len());
    }
    let _ = print_json(&serde_json::json!({
        "ok": true,
        "eventCount": events.len(),
        "recordedTUs": t_us,
        "zoomCount": zoom_count,
    }));
    0
}

fn map_output_to_source_us(output_us: i64, timeline: &focuscut_core::model::Timeline) -> i64 {
    let mut cursor = 0i64;
    for seg in &timeline.segments {
        if seg.status != SegmentStatus::Keep || !seg.range().is_ordered() {
            continue;
        }
        let dur = seg.range().duration_us();
        if output_us < cursor + dur {
            return seg.source_start_us + (output_us - cursor).max(0);
        }
        cursor += dur;
    }
    timeline
        .segments
        .iter()
        .rfind(|s| s.status == SegmentStatus::Keep)
        .map(|s| s.source_end_us)
        .unwrap_or(0)
}

pub fn export(
    root: &Path,
    format: &str,
    preset: &str,
    out: &Path,
    _measure: bool,
    normalize_loudness: bool,
) -> u8 {
    let fmt = match format.to_lowercase().as_str() {
        "mp4" => ExportFormat::Mp4,
        "gif" => ExportFormat::Gif,
        "fcpxml" => ExportFormat::Fcpxml,
        "srt" => ExportFormat::Srt,
        other => {
            eprintln!("error: unknown export format '{other}' (expected mp4|gif|fcpxml|srt)");
            return 2;
        }
    };
    if out.as_os_str().to_string_lossy().trim().is_empty() {
        eprintln!("error: --out must not be empty");
        return 2;
    }
    let pkg = ProjectPackage::new(root);
    let tools = FfmpegTools::locate(None).ok();
    let opts = ExportOptions {
        format: fmt,
        preset: preset.into(),
        output_path: out.to_path_buf(),
        normalize_loudness,
        fps_override: None,
        max_gif_frames: None,
    };
    match ExportService::export(&pkg, &opts, tools.as_ref()) {
        Ok(meas) => {
            let _ = print_json(&meas);
            eprintln!("exported {} -> {} ({} bytes)", meas.format, meas.output_path, meas.bytes);
            0
        }
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}
