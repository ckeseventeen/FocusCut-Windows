use crate::audio::{IdleGap, IdleGapDetector};
use crate::constants::AppConstants;
use crate::model::{
    Layout, MouseEventType, RedactionRegion, Segment, SegmentStatus, Silence, Timeline, Track,
    Word, Zoom,
};
use crate::package::{ProjectPackage, ProjectPackageError};
use crate::subtitles::{
    ChapterGenerator, FillerCandidate, FillerWordDetector, SubtitleGenerator, VideoChapter,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectFingerprints {
    pub project_fingerprint: String,
    pub context_fingerprint: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UtteranceSummary {
    pub id: String,
    pub word_start_index: usize,
    pub word_end_index: usize,
    pub source_start_us: i64,
    pub source_end_us: i64,
    pub output_start_us: Option<i64>,
    pub output_end_us: Option<i64>,
    pub text: String,
    pub average_confidence: f64,
    pub is_cut: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivitySummary {
    pub click_count: usize,
    pub keystroke_count: usize,
    pub scroll_count: usize,
    pub bookmark_count: usize,
    pub click_times_us: Vec<i64>,
    pub keystroke_times_us: Vec<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectContextSnapshot {
    pub schema_version: i32,
    pub project_path: String,
    pub project_fingerprint: String,
    pub context_fingerprint: String,
    pub state: String,
    pub source_duration_us: i64,
    pub timeline_duration_us: i64,
    pub track_count: usize,
    pub tracks: Vec<Track>,
    pub utterances: Vec<UtteranceSummary>,
    pub filler_candidates: Vec<FillerCandidate>,
    pub silences: Vec<Silence>,
    pub idle_gaps: Vec<IdleGap>,
    pub zooms: Vec<Zoom>,
    pub redactions: Vec<RedactionRegion>,
    pub chapters: Vec<VideoChapter>,
    pub activity: ActivitySummary,
}

pub struct ProjectContextExporter;

impl ProjectContextExporter {
    /// Exact byte-layout parity with macOS `ProjectContextExporter.computeFingerprints`.
    pub fn compute_fingerprints(pkg: &ProjectPackage) -> Result<ProjectFingerprints, ProjectPackageError> {
        let project_bytes = fs::read(pkg.project_json()).map_err(|source| ProjectPackageError::Io {
            path: pkg.project_json().display().to_string(),
            source,
        })?;
        let timeline_bytes = read_if_exists(&pkg.timeline_json());
        let transcript_bytes = read_if_exists(&pkg.transcript_json());
        let mouse_bytes = read_if_exists(&pkg.mouse_events_jsonl());
        let redaction_bytes = read_if_exists(&pkg.redactions_json());

        let mut ph = Sha256::new();
        ph.update(&project_bytes);
        ph.update([0u8]);
        ph.update(&timeline_bytes);
        let proj_hash = hex::encode(ph.finalize());

        let mut ch = Sha256::new();
        ch.update(proj_hash.as_bytes());
        ch.update([0u8]);
        ch.update(&transcript_bytes);
        ch.update([0u8]);
        ch.update(&mouse_bytes);
        ch.update([0u8]);
        ch.update(&redaction_bytes);
        let ctx_hash = hex::encode(ch.finalize());

        Ok(ProjectFingerprints {
            project_fingerprint: proj_hash,
            context_fingerprint: ctx_hash,
        })
    }

    pub fn export(pkg: &ProjectPackage) -> Result<ProjectContextSnapshot, ProjectPackageError> {
        let project = pkg.load_project()?;
        let fps = Self::compute_fingerprints(pkg)?;
        let timeline = if pkg.timeline_json().exists() {
            serde_json::from_slice(&pkg.load_timeline_data()?)?
        } else {
            Timeline {
                schema_version: AppConstants::SCHEMA_VERSION,
                segments: vec![Segment::keep(
                    "seg_0001",
                    0,
                    project.source_duration_us,
                    Layout::MacWithPip,
                    None,
                )],
                zooms: Vec::new(),
            }
        };
        let transcript = if pkg.transcript_json().exists() {
            Some(pkg.load_transcript()?)
        } else {
            None
        };
        let events = if pkg.mouse_events_jsonl().exists() {
            pkg.load_mouse_events()?
        } else {
            Vec::new()
        };
        let redactions = pkg.load_redactions()?;
        let script = pkg.load_script().ok().flatten();
        let telemetry = pkg.load_prompter_telemetry().ok().flatten();

        let words = transcript.as_ref().map(|t| t.words.as_slice()).unwrap_or(&[]);
        let silences = transcript.as_ref().map(|t| t.silences.clone()).unwrap_or_default();
        let utterances = build_utterances(words, &timeline);
        let fillers = transcript
            .as_ref()
            .map(|t| FillerWordDetector::detect(t, &events))
            .unwrap_or_default();
        let idle_gaps = IdleGapDetector::detect(
            project.source_duration_us,
            &events,
            words,
            AppConstants::IDLE_GAP_MIN_DURATION_US,
            AppConstants::IDLE_GAP_KEEP_PADDING_US,
        );
        let chapters = ChapterGenerator::generate_default(
            &timeline,
            transcript.as_ref(),
            script.as_ref(),
            telemetry.as_ref(),
        );

        let mut clicks: Vec<i64> = events
            .iter()
            .filter(|e| e.event_type == MouseEventType::LeftDown)
            .map(|e| e.t_us)
            .collect();
        clicks.sort_unstable();
        let mut keys: Vec<i64> = events
            .iter()
            .filter(|e| e.event_type == MouseEventType::KeyDown)
            .map(|e| e.t_us)
            .collect();
        keys.sort_unstable();
        let scrolls = events.iter().filter(|e| e.event_type == MouseEventType::Scroll).count();
        let bookmarks = events
            .iter()
            .filter(|e| e.event_type == MouseEventType::ZoomBookmark)
            .count();

        Ok(ProjectContextSnapshot {
            schema_version: AppConstants::SCHEMA_VERSION,
            project_path: pkg.root.display().to_string(),
            project_fingerprint: fps.project_fingerprint,
            context_fingerprint: fps.context_fingerprint,
            state: serde_json::to_value(project.state)
                .ok()
                .and_then(|v| v.as_str().map(ToString::to_string))
                .unwrap_or_else(|| "ready".into()),
            source_duration_us: project.source_duration_us,
            timeline_duration_us: timeline.timeline_duration_us(),
            track_count: project.tracks.len(),
            tracks: project.tracks,
            utterances,
            filler_candidates: fillers,
            silences,
            idle_gaps,
            zooms: timeline.zooms,
            redactions,
            chapters,
            activity: ActivitySummary {
                click_count: clicks.len(),
                keystroke_count: keys.len(),
                scroll_count: scrolls,
                bookmark_count: bookmarks,
                click_times_us: clicks,
                keystroke_times_us: keys,
            },
        })
    }
}

fn build_utterances(words: &[Word], timeline: &Timeline) -> Vec<UtteranceSummary> {
    if words.is_empty() {
        return Vec::new();
    }
    let cuts: Vec<_> = timeline
        .segments
        .iter()
        .filter(|s| s.status == SegmentStatus::Cut)
        .map(Segment::range)
        .collect();
    let mut out = Vec::new();
    let mut bucket: Vec<(usize, &Word)> = Vec::new();
    let mut flush = |b: &mut Vec<(usize, &Word)>| {
        if b.is_empty() {
            return;
        }
        let first = b[0];
        let last = b[b.len() - 1];
        let s = first.1.start_us;
        let e = last.1.end_us;
        let mid = s + (e - s) / 2;
        let is_cut = cuts.iter().any(|r| r.contains_us(mid));
        let os = SubtitleGenerator::map_source_to_output_us(s, timeline);
        let oe = SubtitleGenerator::map_source_to_output_us(s.max(e - 1), timeline);
        let text: String = b.iter().map(|(_, w)| w.text.as_str()).collect();
        let avg = b.iter().map(|(_, w)| w.confidence).sum::<f64>() / b.len() as f64;
        out.push(UtteranceSummary {
            id: format!("U{:04}", out.len() + 1),
            word_start_index: first.0,
            word_end_index: last.0,
            source_start_us: s,
            source_end_us: e,
            output_start_us: os,
            output_end_us: oe,
            text,
            average_confidence: avg,
            is_cut,
        });
        b.clear();
    };
    for (idx, w) in words.iter().enumerate() {
        if let Some((_, prev)) = bucket.last() {
            if w.start_us - prev.end_us >= 700_000 {
                flush(&mut bucket);
            }
        }
        bucket.push((idx, w));
        if w.text
            .trim()
            .chars()
            .last()
            .is_some_and(|c| matches!(c, '。' | '！' | '？' | '!' | '?' | '；' | ';'))
        {
            flush(&mut bucket);
        }
    }
    flush(&mut bucket);
    out
}

fn read_if_exists(path: &Path) -> Vec<u8> {
    if !path.exists() {
        Vec::new()
    } else {
        fs::read(path).unwrap_or_default()
    }
}
