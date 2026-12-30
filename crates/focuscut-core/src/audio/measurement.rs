use crate::audio::{AudioCrossfadeRenderer, PcmWaveFile, RmsEnvelope};
use crate::constants::AppConstants;
use crate::model::{SegmentStatus, Timeline};
use crate::package::ProjectPackage;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackSyncEntry {
    pub track_id: String,
    pub expected_offset_us: i64,
    pub measured_offset_us: i64,
    pub error_us: i64,
    pub within_tolerance: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncReport {
    pub ok: bool,
    pub tolerance_us: i64,
    pub tracks: Vec<TrackSyncEntry>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CutJumpEntry {
    pub cut_us: i64,
    pub before_peak_db: f64,
    pub after_peak_db: f64,
    pub jump_db: f64,
    pub within_limit: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CutJumpReport {
    pub ok: bool,
    pub limit_db: f64,
    pub cuts: Vec<CutJumpEntry>,
}

pub struct AudioMeasurement;

impl AudioMeasurement {
    pub fn measure_leading_silence_us(wave: &PcmWaveFile) -> i64 {
        let full_scale = wave.full_scale();
        let threshold = 10f64.powf(AppConstants::SILENCE_THRESHOLD_DBFS / 20.0);
        let ch = wave.channels.max(1) as usize;
        for f in 0..wave.frame_count() {
            let mut max_amp = 0.0f64;
            for c in 0..ch {
                let amp = (wave.samples[f * ch + c] as f64).abs() / full_scale;
                max_amp = max_amp.max(amp);
            }
            if max_amp > threshold {
                return (f as i128 * 1_000_000 / wave.sample_rate.max(1) as i128) as i64;
            }
        }
        wave.duration_us()
    }

    pub fn measure_sync(
        package: &ProjectPackage,
        expected_offsets: &BTreeMap<String, i64>,
    ) -> Result<SyncReport, crate::package::ProjectPackageError> {
        let project = package.load_project()?;
        let mut entries = Vec::new();
        let mut all_ok = true;
        for track in &project.tracks {
            let Some(&expected_us) = expected_offsets.get(&track.id) else {
                continue;
            };
            let wave = package.load_wave(track)?;
            let measured_us = Self::measure_leading_silence_us(&wave);
            let error_us = (measured_us - expected_us).abs();
            let within = error_us <= AppConstants::SYNC_TOLERANCE_US;
            if !within {
                all_ok = false;
            }
            entries.push(TrackSyncEntry {
                track_id: track.id.clone(),
                expected_offset_us: expected_us,
                measured_offset_us: measured_us,
                error_us,
                within_tolerance: within,
            });
        }
        Ok(SyncReport {
            ok: all_ok,
            tolerance_us: AppConstants::SYNC_TOLERANCE_US,
            tracks: entries,
        })
    }

    pub fn measure_splices(timeline: &Timeline, wave: &PcmWaveFile) -> CutJumpReport {
        Self::measure_splices_with_offset(timeline, wave, 0)
    }

    pub fn measure_splices_with_offset(
        timeline: &Timeline,
        wave: &PcmWaveFile,
        start_offset_us: i64,
    ) -> CutJumpReport {
        let rendered = AudioCrossfadeRenderer::render_single(timeline, wave, start_offset_us);
        let full_scale = rendered.full_scale();
        let win_frames = rendered.frame_index_for_us(10_000).max(1);
        let mut cuts = Vec::new();
        let mut all_ok = true;
        let mut out_cursor = 0i64;

        let keeps: Vec<_> = timeline
            .segments
            .iter()
            .filter(|s| s.status == SegmentStatus::Keep && s.range().is_ordered())
            .collect();

        for (i, seg) in keeps.iter().enumerate() {
            out_cursor += seg.range().duration_us();
            if i + 1 >= keeps.len() {
                break;
            }
            if seg.source_end_us == keeps[i + 1].source_start_us {
                continue;
            }
            let seam_f = rendered.frame_index_for_us(out_cursor);
            let before_s = seam_f.saturating_sub(win_frames);
            let after_e = (seam_f + win_frames).min(rendered.frame_count());
            let before_db = peak_dbfs(&rendered, before_s, seam_f, full_scale);
            let after_db = peak_dbfs(&rendered, seam_f, after_e, full_scale);
            let jump_db = (after_db - before_db).abs();
            let within = jump_db <= AppConstants::CUT_JUMP_LIMIT_DB;
            if !within {
                all_ok = false;
            }
            cuts.push(CutJumpEntry {
                cut_us: seg.source_end_us,
                before_peak_db: before_db,
                after_peak_db: after_db,
                jump_db,
                within_limit: within,
            });
        }
        CutJumpReport {
            ok: all_ok,
            limit_db: AppConstants::CUT_JUMP_LIMIT_DB,
            cuts,
        }
    }
}

fn peak_dbfs(wave: &PcmWaveFile, start_f: usize, end_f: usize, full_scale: f64) -> f64 {
    if start_f >= end_f || full_scale <= 0.0 {
        return RmsEnvelope::SILENCE_FLOOR_DBFS;
    }
    let pk = wave.peak(start_f, end_f) as f64 / full_scale;
    if pk <= 1e-5 {
        RmsEnvelope::SILENCE_FLOOR_DBFS
    } else {
        (20.0 * pk.log10()).max(RmsEnvelope::SILENCE_FLOOR_DBFS)
    }
}
