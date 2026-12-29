use crate::audio::PcmWaveFile;
use crate::constants::AppConstants;

#[derive(Debug, Clone, Copy)]
pub struct RmsFrame {
    pub start_us: i64,
    pub end_us: i64,
    pub center_us: i64,
    pub dbfs: f64,
}

pub struct RmsEnvelope;

impl RmsEnvelope {
    pub const SILENCE_FLOOR_DBFS: f64 = -96.0;

    pub fn compute(wave: &PcmWaveFile) -> Vec<RmsFrame> {
        let total_frames = wave.frame_count();
        if total_frames == 0 || wave.sample_rate == 0 || wave.channels == 0 {
            return Vec::new();
        }
        let win_frames = wave.frame_index_for_us(AppConstants::SILENCE_FRAME_WINDOW_US).max(1);
        let hop_frames = wave.frame_index_for_us(AppConstants::SILENCE_FRAME_HOP_US).max(1);
        let full_scale = wave.full_scale();
        let mut out = Vec::new();

        let mut start = 0usize;
        while start < total_frames {
            let end = (start + win_frames).min(total_frames);
            let db = Self::frame_dbfs(wave, start, end, full_scale);
            let start_us = (start as i128 * 1_000_000 / wave.sample_rate as i128) as i64;
            let end_us = (end as i128 * 1_000_000 / wave.sample_rate as i128) as i64;
            out.push(RmsFrame {
                start_us,
                end_us,
                center_us: start_us + (end_us - start_us) / 2,
                dbfs: db,
            });
            if end == total_frames {
                break;
            }
            start += hop_frames;
        }
        out
    }

    pub fn frame_dbfs(wave: &PcmWaveFile, start_frame: usize, end_frame: usize, full_scale: f64) -> f64 {
        let ch = wave.channels as usize;
        let s = (start_frame * ch).min(wave.samples.len());
        let e = (end_frame * ch).min(wave.samples.len());
        if s >= e || full_scale <= 0.0 {
            return Self::SILENCE_FLOOR_DBFS;
        }
        let mut sum_sq = 0.0;
        for &sample in &wave.samples[s..e] {
            let norm = sample as f64 / full_scale;
            sum_sq += norm * norm;
        }
        let mean_sq = sum_sq / (e - s) as f64;
        if mean_sq <= 1e-10 {
            Self::SILENCE_FLOOR_DBFS
        } else {
            (10.0 * mean_sq.log10()).max(Self::SILENCE_FLOOR_DBFS)
        }
    }
}
