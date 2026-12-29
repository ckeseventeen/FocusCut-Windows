use crate::compositor::{CompositorResources, FrameCompositor};
use crate::ffmpeg::FfmpegTools;
use focuscut_core::audio::AudioCrossfadeRenderer;
use focuscut_core::model::{SegmentStatus, Timeline, TrackType};
use focuscut_core::package::{write_bytes_atomically, ProjectPackage, ProjectPackageError};
use focuscut_core::subtitles::{SubtitleCleanupOptions, SubtitleGenerator};
use image::{imageops, RgbaImage};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use thiserror::Error;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameAuditResult {
    pub path: String,
    pub source_us: i64,
    pub width: u32,
    pub height: u32,
    pub ocr_lines: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoryboardResult {
    pub path: String,
    pub width: u32,
    pub height: u32,
    pub frame_count: usize,
}

#[derive(Debug, Error)]
pub enum AuditRenderError {
    #[error("cut index {0} out of bounds")]
    InvalidCutIndex(usize),
    #[error("no microphone WAV track found for seam preview")]
    MissingMicTrack,
    #[error("package error: {0}")]
    Package(#[from] ProjectPackageError),
    #[error("image error: {0}")]
    Image(#[from] image::ImageError),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
}

pub struct FrameAuditRenderer;

impl FrameAuditRenderer {
    pub fn export_frame(
        pkg: &ProjectPackage,
        source_us: i64,
        disable_zoom: bool,
        run_ocr: bool,
        out_path: &Path,
        tools: Option<&FfmpegTools>,
    ) -> Result<FrameAuditResult, AuditRenderError> {
        let project = pkg.load_project()?;
        let timeline: Timeline = if pkg.timeline_json().exists() {
            serde_json::from_slice(&pkg.load_timeline_data()?)?
        } else {
            Timeline::default()
        };
        let events = if pkg.mouse_events_jsonl().exists() {
            pkg.load_mouse_events().unwrap_or_default()
        } else {
            Vec::new()
        };
        let redactions = pkg.load_redactions().unwrap_or_default();
        let cues = if project.style.subtitles_burn_enabled && pkg.transcript_json().exists() {
            pkg.load_transcript()
                .ok()
                .map(|tr| SubtitleGenerator::generate(&tr, &timeline, &SubtitleCleanupOptions::default()).0)
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let res = CompositorResources::build(&events, &pkg.root, &project.style);
        let (w, h) = (960u32, 540u32);
        let src_frame = decode_source_frame(pkg, &project, source_us, w, h, tools);
        let frame = FrameCompositor::render_frame(
            w,
            h,
            source_us,
            &project.style,
            &timeline,
            src_frame.as_ref(),
            None,
            &events,
            &redactions,
            SubtitleGenerator::active_cue(source_us, &cues),
            &res,
            disable_zoom,
        );
        if let Some(parent) = out_path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        frame.save(out_path)?;
        let ocr_lines = if run_ocr {
            vec!["OCR pending Windows Media.Ocr integration (Phase 2)".into()]
        } else {
            Vec::new()
        };
        Ok(FrameAuditResult {
            path: out_path.display().to_string(),
            source_us,
            width: w,
            height: h,
            ocr_lines,
        })
    }

    pub fn export_storyboard(
        pkg: &ProjectPackage,
        from_us: i64,
        to_us: i64,
        every_us: i64,
        out_path: &Path,
        tools: Option<&FfmpegTools>,
    ) -> Result<StoryboardResult, AuditRenderError> {
        let project = pkg.load_project()?;
        let timeline: Timeline = if pkg.timeline_json().exists() {
            serde_json::from_slice(&pkg.load_timeline_data()?)?
        } else {
            Timeline::default()
        };
        let events = if pkg.mouse_events_jsonl().exists() {
            pkg.load_mouse_events().unwrap_or_default()
        } else {
            Vec::new()
        };
        let redactions = pkg.load_redactions().unwrap_or_default();
        let res = CompositorResources::build(&events, &pkg.root, &project.style);

        let end = to_us.min(project.source_duration_us.max(from_us));
        let step = every_us.max(100_000);
        let mut times = Vec::new();
        let mut t = from_us.max(0);
        while t <= end && times.len() < 16 {
            times.push(t);
            t += step;
        }
        if times.is_empty() {
            times.push(0);
        }

        let (tw, th) = (480u32, 270u32);
        let cols = 3usize.min(times.len()).max(1);
        let rows = times.len().div_ceil(cols);
        let sheet_w = cols as u32 * tw;
        let sheet_h = rows as u32 * th;
        let mut sheet = RgbaImage::new(sheet_w, sheet_h);

        for (i, &ts) in times.iter().enumerate() {
            let src_frame = decode_source_frame(pkg, &project, ts, tw, th, tools);
            let tile = FrameCompositor::render_frame(
                tw,
                th,
                ts,
                &project.style,
                &timeline,
                src_frame.as_ref(),
                None,
                &events,
                &redactions,
                None,
                &res,
                false,
            );
            let cx = (i % cols) as i64 * tw as i64;
            let cy = (i / cols) as i64 * th as i64;
            imageops::overlay(&mut sheet, &tile, cx, cy);
        }
        if let Some(parent) = out_path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        sheet.save(out_path)?;
        Ok(StoryboardResult {
            path: out_path.display().to_string(),
            width: sheet_w,
            height: sheet_h,
            frame_count: times.len(),
        })
    }

    pub fn export_cut_preview_wav(
        pkg: &ProjectPackage,
        cut_index: usize,
        out_path: &Path,
    ) -> Result<String, AuditRenderError> {
        let project = pkg.load_project()?;
        let timeline: Timeline = serde_json::from_slice(&pkg.load_timeline_data()?)?;
        let cuts: Vec<_> = timeline
            .segments
            .iter()
            .filter(|s| s.status == SegmentStatus::Cut)
            .collect();
        let target = cuts.get(cut_index).ok_or(AuditRenderError::InvalidCutIndex(cut_index))?;
        let mic = project
            .tracks
            .iter()
            .find(|t| t.track_type == TrackType::Microphone && t.file.to_lowercase().ends_with(".wav"))
            .ok_or(AuditRenderError::MissingMicTrack)?;
        let wave = pkg.load_wave(mic)?;
        let rendered = AudioCrossfadeRenderer::render_single(&timeline, &wave, mic.start_offset_us);

        let seam_out_us = timeline
            .segments
            .iter()
            .take_while(|s| s.source_end_us <= target.source_start_us)
            .filter(|s| s.status == SegmentStatus::Keep)
            .map(|s| s.range().duration_us())
            .sum::<i64>();
        let half = 1_000_000i64;
        let start_f = rendered.frame_index_for_us((seam_out_us - half).max(0));
        let end_f = rendered
            .frame_index_for_us((seam_out_us + half).min(rendered.duration_us()))
            .min(rendered.frame_count());
        let ch = rendered.channels as usize;
        let snippet = focuscut_core::audio::PcmWaveFile {
            sample_rate: rendered.sample_rate,
            channels: rendered.channels,
            bits_per_sample: rendered.bits_per_sample,
            samples: rendered.samples[start_f * ch..end_f * ch].to_vec(),
        };
        write_bytes_atomically(&snippet.encode(), out_path)?;
        Ok(out_path.display().to_string())
    }
}

fn decode_source_frame(
    pkg: &ProjectPackage,
    project: &focuscut_core::model::Project,
    source_us: i64,
    w: u32,
    h: u32,
    tools: Option<&FfmpegTools>,
) -> Option<RgbaImage> {
    let track = project
        .tracks
        .iter()
        .find(|t| t.track_type == TrackType::MacScreen || t.track_type == TrackType::IosScreen)?;
    let path = pkg.track_path(track);
    let lower = track.file.to_lowercase();
    if lower.ends_with(".wav") {
        return None;
    }
    if lower.ends_with(".png")
        || lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".webp")
    {
        return image::open(&path)
            .ok()
            .map(|im| imageops::resize(&im.to_rgba8(), w, h, imageops::FilterType::Triangle));
    }
    let ff = tools?;
    let raw = ff.decode_video_frame_rgba(&path, source_us, w, h).ok()?;
    RgbaImage::from_raw(w, h, raw)
}
