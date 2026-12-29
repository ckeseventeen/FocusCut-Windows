use crate::audio::{PcmWaveFile, RmsEnvelope};
use crate::constants::AppConstants;
use crate::model::Silence;
use crate::time::TimeRange;

pub struct SilenceDetector;

impl SilenceDetector {
    pub fn detect(wave: &PcmWaveFile, threshold_dbfs: f64, min_duration_us: i64) -> Vec<Silence> {
        let envelope = RmsEnvelope::compute(wave);
        if envelope.is_empty() {
            return Vec::new();
        }

        let mut sorted_db: Vec<f64> = envelope.iter().map(|f| f.dbfs).collect();
        sorted_db.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        if let Some(&min_db) = sorted_db.first() {
            let p95_idx = ((sorted_db.len().saturating_sub(1) as f64) * 0.95) as usize;
            let p95 = sorted_db[p95_idx];
            if (p95 - min_db) < AppConstants::SILENCE_MIN_DYNAMIC_RANGE_DB
                && min_db > RmsEnvelope::SILENCE_FLOOR_DBFS + 1.0
            {
                return Vec::new();
            }
        }

        let mut raw_ranges = Vec::new();
        let mut active_start: Option<i64> = None;

        for (idx, frame) in envelope.iter().enumerate() {
            if frame.dbfs <= threshold_dbfs {
                if active_start.is_none() {
                    active_start = Some(if idx == 0 {
                        frame.start_us
                    } else {
                        frame.center_us
                    });
                }
            } else if let Some(s) = active_start.take() {
                if frame.center_us > s {
                    raw_ranges.push(TimeRange::new(s, frame.center_us));
                }
            }
        }
        if let (Some(s), Some(last)) = (active_start, envelope.last()) {
            if last.end_us > s {
                raw_ranges.push(TimeRange::new(s, last.end_us));
            }
        }

        let merged = merge_glitches(&raw_ranges, AppConstants::SILENCE_GLITCH_MERGE_US);
        let mut refined: Vec<TimeRange> = merged
            .into_iter()
            .map(|r| refine_boundaries(r, wave, threshold_dbfs))
            .filter(|r| r.is_ordered())
            .collect();
        refined.sort_by_key(|r| r.start_us);
        let non_overlapping = merge_glitches(&refined, 0);

        non_overlapping
            .into_iter()
            .filter(|r| r.duration_us() >= min_duration_us)
            .map(|r| Silence {
                start_us: r.start_us,
                end_us: r.end_us,
            })
            .collect()
    }

    pub fn detect_default(wave: &PcmWaveFile) -> Vec<Silence> {
        Self::detect(
            wave,
            AppConstants::SILENCE_THRESHOLD_DBFS,
            AppConstants::SILENCE_MIN_DURATION_US,
        )
    }
}

fn merge_glitches(ranges: &[TimeRange], max_gap_us: i64) -> Vec<TimeRange> {
    let Some(&first) = ranges.first() else {
        return Vec::new();
    };
    let mut out = vec![first];
    for &cur in &ranges[1..] {
        let last = out.last_mut().unwrap();
        if cur.start_us - last.end_us <= max_gap_us {
            last.end_us = last.end_us.max(cur.end_us);
        } else {
            out.push(cur);
        }
    }
    out
}

fn refine_boundaries(range: TimeRange, wave: &PcmWaveFile, threshold_dbfs: f64) -> TimeRange {
    let fine_window_us = 2_000i64;
    let step_us = 1_000i64;
    let span_us = AppConstants::SILENCE_FRAME_WINDOW_US;
    let full_scale = wave.full_scale();
    let fine_frames = wave.frame_index_for_us(fine_window_us).max(1);
    let dur_us = wave.duration_us();

    let is_quiet = |us: i64| -> bool {
        let frame = wave.frame_index_for_us(us);
        if frame >= wave.frame_count() {
            return false;
        }
        RmsEnvelope::frame_dbfs(wave, frame, frame + fine_frames, full_scale) <= threshold_dbfs
    };

    let mut refined_start = range.start_us;
    if range.start_us > 0 {
        let low = (range.start_us - span_us).max(0);
        let high = (range.start_us + span_us).min((dur_us - fine_window_us).max(0));
        let mut cursor = low;
        while cursor <= high {
            if is_quiet(cursor) {
                refined_start = cursor;
                break;
            }
            cursor += step_us;
        }
    }

    let mut refined_end = range.end_us;
    if range.end_us < dur_us {
        let low = (range.end_us - span_us).max(refined_start);
        let high = (range.end_us + span_us).min((dur_us - fine_window_us).max(0));
        let mut cursor = high;
        while cursor >= low {
            if is_quiet(cursor) {
                refined_end = (cursor + fine_window_us).min(dur_us);
                break;
            }
            cursor -= step_us;
        }
    }

    TimeRange::new(refined_start, refined_end.max(refined_start))
}
