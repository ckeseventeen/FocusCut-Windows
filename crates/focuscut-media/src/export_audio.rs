use crate::export::ExportMeasurement;
use crate::ffmpeg::FfmpegTools;
use crate::video_decoder::PrimaryFrameSource;
use focuscut_core::audio::{
    AudioCrossfadeRenderer, AudioLoudnessNormalizer, AudioMixSource, NormalizationReport,
};
use focuscut_core::constants::AppConstants;
use focuscut_core::model::{Project, SegmentStatus, Timeline, TrackType, Transcript};
use focuscut_core::package::{write_bytes_atomically, ProjectPackage, ProjectPackageError};
use focuscut_core::subtitles::{SubtitleCleanupOptions, SubtitleCue, SubtitleGenerator};
use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

pub struct TempPathGuard {
    path: PathBuf,
    is_dir: bool,
    armed: bool,
}

impl TempPathGuard {
    pub fn file(path: PathBuf) -> Self {
        Self { path, is_dir: false, armed: true }
    }
    pub fn dir(path: PathBuf) -> Self {
        Self { path, is_dir: true, armed: true }
    }
    pub fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for TempPathGuard {
    fn drop(&mut self) {
        if self.armed && self.path.exists() {
            let _ = if self.is_dir {
                fs::remove_dir_all(&self.path)
            } else {
                fs::remove_file(&self.path)
            };
        }
    }
}

pub fn render_mixed_audio(
    pkg: &ProjectPackage,
    project: &Project,
    timeline: &Timeline,
    normalize_loudness: bool,
    out_wav: &Path,
) -> Result<Option<NormalizationReport>, ProjectPackageError> {
    let mut loaded = Vec::new();
    for track in &project.tracks {
        let is_audio = matches!(track.track_type, TrackType::Microphone | TrackType::SystemAudio);
        if !is_audio || !track.file.to_ascii_lowercase().ends_with(".wav") {
            continue;
        }
        let muted = if track.track_type == TrackType::Microphone {
            project.style.mic_muted
        } else {
            project.style.system_audio_muted
        };
        let gain = if muted {
            0.0
        } else if track.track_type == TrackType::Microphone {
            project.style.mic_volume
        } else {
            project.style.system_audio_volume
        };
        if let Ok(wave) = pkg.load_wave(track) {
            loaded.push((wave, track.start_offset_us, gain));
        }
    }
    if loaded.is_empty() {
        return Ok(None);
    }
    let sources: Vec<AudioMixSource<'_>> = loaded
        .iter()
        .map(|(w, off, g)| AudioMixSource {
            wave: w,
            start_offset_us: *off,
            gain: *g,
        })
        .collect();
    let mut mixed = AudioCrossfadeRenderer::render(timeline, &sources);
    let target_frames = mixed.frame_index_for_us(timeline.timeline_duration_us().max(0));
    let target_samples = target_frames.saturating_mul(mixed.channels.max(1) as usize);
    if mixed.samples.len() < target_samples {
        mixed.samples.resize(target_samples, 0);
    }
    let (final_wave, report) = if normalize_loudness {
        let (nw, rep) = AudioLoudnessNormalizer::normalize_default(&mixed);
        (nw, Some(rep))
    } else {
        (mixed, None)
    };
    let encoded = final_wave.try_encode()?;
    write_bytes_atomically(&encoded, out_wav)?;
    Ok(report)
}

/// Windows-safe atomic rename retry helper (handles transient Defender/indexer file locks).
pub fn rename_replacing(temp: &Path, dest: &Path) -> std::io::Result<()> {
    let mut last_err = None;
    for attempt in 0..6 {
        match fs::rename(temp, dest) {
            Ok(()) => return Ok(()),
            Err(err) => {
                let retryable = cfg!(windows)
                    && matches!(
                        err.kind(),
                        std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::AlreadyExists
                    );
                last_err = Some(err);
                if retryable && attempt < 5 {
                    thread::sleep(Duration::from_millis(15));
                    continue;
                }
                break;
            }
        }
    }
    let _ = fs::remove_file(temp);
    Err(last_err.unwrap_or_else(|| std::io::Error::other("rename failed")))
}

pub fn open_sources(
    pkg: &ProjectPackage,
    project: &Project,
    w: u32,
    h: u32,
    fps: u32,
    ff: &FfmpegTools,
) -> (PrimaryFrameSource, PrimaryFrameSource, PrimaryFrameSource) {
    let primary = PrimaryFrameSource::open(pkg, project, w, h, fps, Some(ff));
    let ios = PrimaryFrameSource::open_for_track_type(pkg, project, TrackType::IosScreen, w, h, fps, Some(ff));
    let cam = if project.style.portrait_mode != "off" {
        let pip_h = ((h as f64 * project.style.portrait_scale).round() as u32).clamp(32, h / 2);
        let pip_w = if project.style.portrait_shape == "circle" {
            pip_h
        } else {
            (pip_h * 4 / 3).min(w / 2)
        };
        PrimaryFrameSource::open_for_track_type(pkg, project, TrackType::Camera, pip_w, pip_h, fps, Some(ff))
    } else {
        PrimaryFrameSource::None
    };
    (primary, ios, cam)
}

pub fn load_cues(pkg: &ProjectPackage, project: &Project, timeline: &Timeline) -> Vec<SubtitleCue> {
    if project.style.subtitles_burn_enabled && pkg.transcript_json().exists() {
        pkg.load_transcript()
            .ok()
            .map(|tr| SubtitleGenerator::generate(&tr, timeline, &SubtitleCleanupOptions::default()).0)
            .unwrap_or_default()
    } else {
        Vec::new()
    }
}

pub fn empty_transcript() -> Transcript {
    Transcript {
        schema_version: AppConstants::SCHEMA_VERSION,
        language: "zh".into(),
        model: "none".into(),
        words: Vec::new(),
        silences: Vec::new(),
    }
}

pub fn receipt(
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

pub fn collect_output_sample_times_us(timeline: &Timeline, fps: u32) -> Vec<i64> {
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
