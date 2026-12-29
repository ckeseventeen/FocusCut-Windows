use crate::compositor::{CompositorResources, FrameCompositor};
use crate::export_audio::{rename_replacing, render_mixed_audio};
use crate::ffmpeg::{FfmpegError, FfmpegTools};
use crate::video_decoder::PrimaryFrameSource;
use focuscut_core::audio::NormalizationReport;
use focuscut_core::constants::AppConstants;
use focuscut_core::export::FcpxmlExporter;
use focuscut_core::model::{SegmentStatus, Timeline};
use focuscut_core::package::{write_bytes_atomically, ProjectPackage, ProjectPackageError};
use focuscut_core::subtitles::{SubtitleCleanupOptions, SubtitleGenerator};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportFormat {
    Mp4,
    Gif,
    Fcpxml,
    Srt,
}

#[derive(Debug, Clone)]
pub struct ExportOptions {
    pub format: ExportFormat,
    pub preset: String,
    pub output_path: PathBuf,
    pub normalize_loudness: bool,
    pub fps_override: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportMeasurement {
    pub ok: bool,
    pub format: String,
    pub output_path: String,
    pub bytes: u64,
    pub elapsed_ms: u128,
    pub frame_count: u64,
    pub encoder: Option<String>,
    pub lufs_report: Option<NormalizationReport>,
}

#[derive(Debug, Error)]
pub enum ExportError {
    #[error("invalid export output path: {0}")]
    InvalidOutputPath(String),
    #[error("ffmpeg error: {0}")]
    Ffmpeg(#[from] FfmpegError),
    #[error("package error: {0}")]
    Package(#[from] ProjectPackageError),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
}

pub struct ExportService;

impl ExportService {
    pub fn validate_output_path(pkg: &ProjectPackage, out: &Path) -> Result<(), ExportError> {
        if out.as_os_str().to_string_lossy().trim().is_empty() {
            return Err(ExportError::InvalidOutputPath("output path is empty".into()));
        }
        if out.is_dir() {
            return Err(ExportError::InvalidOutputPath(format!(
                "output path is an existing directory: {}",
                out.display()
            )));
        }
        let media_dir = fs::canonicalize(pkg.media_dir()).unwrap_or_else(|_| pkg.media_dir());
        let parent = out.parent().unwrap_or_else(|| Path::new("."));
        if let Ok(canon_parent) = fs::canonicalize(parent) {
            if canon_parent.starts_with(&media_dir) {
                return Err(ExportError::InvalidOutputPath(
                    "refusing to write exported file inside read-only media/ directory (D4)".into(),
                ));
            }
        } else if out.starts_with(pkg.media_dir()) {
            return Err(ExportError::InvalidOutputPath(
                "refusing to write exported file inside read-only media/ directory (D4)".into(),
            ));
        }
        Ok(())
    }

    pub fn export(
        pkg: &ProjectPackage,
        opts: &ExportOptions,
        tools: Option<&FfmpegTools>,
    ) -> Result<ExportMeasurement, ExportError> {
        Self::validate_output_path(pkg, &opts.output_path)?;
        let started = Instant::now();
        let project = pkg.load_project()?;
        let timeline: Timeline = if pkg.timeline_json().exists() {
            serde_json::from_slice(&pkg.load_timeline_data()?)?
        } else {
            Timeline::default()
        };
        if let Some(parent) = opts.output_path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }

        match opts.format {
            ExportFormat::Fcpxml => {
                let xml = FcpxmlExporter::export(&project, &timeline, &pkg.root, "FocusCut");
                write_bytes_atomically(xml.as_bytes(), &opts.output_path)?;
                Ok(receipt("fcpxml", &opts.output_path, started, 0, None, None)?)
            }
            ExportFormat::Srt => {
                let tr = if pkg.transcript_json().exists() {
                    pkg.load_transcript()?
                } else {
                    focuscut_core::model::Transcript {
                        schema_version: 1,
                        language: "zh".into(),
                        model: "none".into(),
                        words: Vec::new(),
                        silences: Vec::new(),
                    }
                };
                let (cues, _) =
                    SubtitleGenerator::generate(&tr, &timeline, &SubtitleCleanupOptions::default());
                let srt = SubtitleGenerator::format_srt(&cues);
                write_bytes_atomically(srt.as_bytes(), &opts.output_path)?;
                Ok(receipt("srt", &opts.output_path, started, cues.len() as u64, None, None)?)
            }
            ExportFormat::Mp4 => Self::export_mp4(pkg, &project, &timeline, opts, tools, started),
            ExportFormat::Gif => Self::export_gif(pkg, &project, &timeline, opts, tools, started),
        }
    }

    fn export_mp4(
        pkg: &ProjectPackage,
        project: &focuscut_core::model::Project,
        timeline: &Timeline,
        opts: &ExportOptions,
        tools_opt: Option<&FfmpegTools>,
        started: Instant,
    ) -> Result<ExportMeasurement, ExportError> {
        let ff = match tools_opt {
            Some(t) => t.clone(),
            None => FfmpegTools::locate(None)?,
        };
        let (out_w, out_h) = if opts.preset == "4k" { (3840u32, 2160u32) } else { (1920u32, 1080u32) };
        let fps = opts.fps_override.unwrap_or(30).clamp(1, 60);
        let encoder = ff.detect_h264_encoder();

        let temp_dir = pkg.derived_dir().join(format!("export_{}", Uuid::new_v4().simple()));
        fs::create_dir_all(&temp_dir)?;
        let temp_wav = temp_dir.join("mix.wav");
        let lufs_report =
            render_mixed_audio(pkg, project, timeline, opts.normalize_loudness, &temp_wav)?;

        let temp_mp4 = opts
            .output_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(format!(".fc_export_{}.mp4", Uuid::new_v4().simple()));

        let events = pkg.load_mouse_events().unwrap_or_default();
        let redactions = pkg.load_redactions().unwrap_or_default();
        let cues = if project.style.subtitles_burn_enabled && pkg.transcript_json().exists() {
            pkg.load_transcript()
                .ok()
                .map(|tr| SubtitleGenerator::generate(&tr, timeline, &SubtitleCleanupOptions::default()).0)
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let res = CompositorResources::build(&events, &pkg.root, &project.style);
        let render_w = out_w.min(1280);
        let render_h = ((out_h as u64 * render_w as u64) / out_w as u64).max(2) as u32;
        let mut frame_src = PrimaryFrameSource::open(pkg, project, render_w, render_h, fps, Some(&ff));
        let sample_times = collect_output_sample_times_us(timeline, fps);
        let has_audio = temp_wav.exists() && fs::metadata(&temp_wav).is_ok_and(|m| m.len() > 44);

        let mut cmd = Command::new(&ff.ffmpeg);
        cmd.args(["-y", "-hide_banner", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "rgba"])
            .args(["-s", &format!("{render_w}x{render_h}"), "-r", &fps.to_string(), "-i", "pipe:0"]);
        if has_audio {
            cmd.arg("-i").arg(&temp_wav);
        }
        if render_w != out_w || render_h != out_h {
            cmd.args(["-vf", &format!("scale={out_w}:{out_h}:flags=fast_bilinear")]);
        }
        cmd.args(["-c:v", &encoder, "-pix_fmt", "yuv420p"]);
        if encoder == "libx264" {
            cmd.args(["-preset", "veryfast", "-crf", "20"]);
        }
        if has_audio {
            cmd.args(["-c:a", "aac", "-b:a", "128k", "-shortest"]);
        }
        cmd.args(["-movflags", "+faststart"]).arg(&temp_mp4);
        cmd.stdin(Stdio::piped()).stderr(Stdio::piped());

        let mut child = cmd.spawn()?;
        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| ExportError::InvalidOutputPath("failed to open ffmpeg stdin".into()))?;

        for source_us in &sample_times {
            let cue = SubtitleGenerator::active_cue(*source_us, &cues);
            let src_img = frame_src.frame_at(*source_us);
            let frame = FrameCompositor::render_frame(
                render_w, render_h, *source_us, &project.style, timeline, src_img, None, &events,
                &redactions, cue, &res, false,
            );
            if stdin.write_all(frame.as_raw()).is_err() {
                break;
            }
        }
        drop(stdin);
        let output = child.wait_with_output()?;
        let _ = fs::remove_dir_all(&temp_dir);
        if !output.status.success() {
            let _ = fs::remove_file(&temp_mp4);
            return Err(ExportError::Ffmpeg(FfmpegError::CommandFailed(
                String::from_utf8_lossy(&output.stderr).trim().to_string(),
            )));
        }
        rename_replacing(&temp_mp4, &opts.output_path)?;
        Ok(receipt("mp4", &opts.output_path, started, sample_times.len() as u64, Some(encoder), lufs_report)?)
    }

    fn export_gif(
        pkg: &ProjectPackage,
        project: &focuscut_core::model::Project,
        timeline: &Timeline,
        opts: &ExportOptions,
        tools_opt: Option<&FfmpegTools>,
        started: Instant,
    ) -> Result<ExportMeasurement, ExportError> {
        let ff = match tools_opt {
            Some(t) => t.clone(),
            None => FfmpegTools::locate(None)?,
        };
        let fps = opts.fps_override.unwrap_or(AppConstants::GIF_DEFAULT_FPS).clamp(1, 30);
        let (w, h) = (640u32, 360u32);
        let temp_gif = opts
            .output_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(format!(".fc_export_{}.gif", Uuid::new_v4().simple()));

        let events = pkg.load_mouse_events().unwrap_or_default();
        let redactions = pkg.load_redactions().unwrap_or_default();
        let res = CompositorResources::build(&events, &pkg.root, &project.style);
        let all_times = collect_output_sample_times_us(timeline, fps);
        let sample_times = &all_times[..all_times.len().min(90)];
        let mut frame_src = PrimaryFrameSource::open(pkg, project, w, h, fps, Some(&ff));

        let mut child = Command::new(&ff.ffmpeg)
            .args([
                "-y", "-hide_banner", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "rgba",
                "-s", &format!("{w}x{h}"), "-r", &fps.to_string(), "-i", "pipe:0",
                "-vf", "split[s0][s1];[s0]palettegen=max_colors=128[p];[s1][p]paletteuse=dither=bayer",
            ])
            .arg(&temp_gif)
            .stdin(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;

        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| ExportError::InvalidOutputPath("failed to open ffmpeg stdin".into()))?;
        for source_us in sample_times {
            let src_img = frame_src.frame_at(*source_us);
            let frame = FrameCompositor::render_frame(
                w, h, *source_us, &project.style, timeline, src_img, None, &events,
                &redactions, None, &res, false,
            );
            if stdin.write_all(frame.as_raw()).is_err() {
                break;
            }
        }
        drop(stdin);
        let out = child.wait_with_output()?;
        if !out.status.success() {
            let _ = fs::remove_file(&temp_gif);
            return Err(ExportError::Ffmpeg(FfmpegError::CommandFailed(
                String::from_utf8_lossy(&out.stderr).trim().to_string(),
            )));
        }
        rename_replacing(&temp_gif, &opts.output_path)?;
        Ok(receipt("gif", &opts.output_path, started, sample_times.len() as u64, Some("gif_palette".into()), None)?)
    }
}

fn receipt(
    format: &str,
    out_path: &Path,
    started: Instant,
    frame_count: u64,
    encoder: Option<String>,
    lufs_report: Option<NormalizationReport>,
) -> std::io::Result<ExportMeasurement> {
    let bytes = fs::metadata(out_path)?.len();
    Ok(ExportMeasurement {
        ok: true,
        format: format.into(),
        output_path: out_path.display().to_string(),
        bytes,
        elapsed_ms: started.elapsed().as_millis(),
        frame_count,
        encoder,
        lufs_report,
    })
}

fn collect_output_sample_times_us(timeline: &Timeline, fps: u32) -> Vec<i64> {
    let step_us = (1_000_000i64 / fps.max(1) as i64).max(1);
    let mut times = Vec::new();
    for seg in &timeline.segments {
        if seg.status != SegmentStatus::Keep || !seg.range().is_ordered() {
            continue;
        }
        let mut t = seg.source_start_us;
        while t < seg.source_end_us {
            times.push(t);
            t += step_us;
        }
    }
    if times.is_empty() {
        times.push(0);
    }
    times
}
