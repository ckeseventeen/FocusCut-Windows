use crate::audio::PcmWaveFile;
use crate::constants::AppConstants;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NormalizationReport {
    pub input_integrated_lufs: f64,
    pub output_integrated_lufs: f64,
    pub applied_gain_db: f64,
    pub output_peak_dbfs: f64,
}

pub struct AudioLoudnessNormalizer;

impl AudioLoudnessNormalizer {
    pub fn estimate_integrated_lufs(wave: &PcmWaveFile) -> f64 {
        let total_frames = wave.frame_count();
        if wave.samples.is_empty() || total_frames == 0 || wave.channels == 0 {
            return -120.0;
        }
        let full_scale = wave.full_scale();
        let win_frames = (wave.sample_rate as usize / 10).max(1);
        let ch = wave.channels as usize;
        let mut active = Vec::new();
        let mut frame = 0usize;
        while frame < total_frames {
            let end = (frame + win_frames).min(total_frames);
            let mut sum_sq = 0.0;
            let mut count = 0usize;
            for f in frame..end {
                for c in 0..ch {
                    let s = wave.samples[f * ch + c] as f64 / full_scale;
                    sum_sq += s * s;
                    count += 1;
                }
            }
            let mean_sq = sum_sq / count.max(1) as f64;
            let db = if mean_sq > 1e-12 {
                10.0 * mean_sq.log10()
            } else {
                -120.0
            };
            if db > -70.0 {
                active.push(mean_sq);
            }
            frame = end;
        }
        if active.is_empty() {
            return -120.0;
        }
        let avg = active.iter().sum::<f64>() / active.len() as f64;
        if avg > 1e-12 {
            10.0 * avg.log10() - 0.691
        } else {
            -120.0
        }
    }

    pub fn normalize(
        wave: &PcmWaveFile,
        target_lufs: f64,
        true_peak_limit_dbfs: f64,
        max_boost_db: f64,
    ) -> (PcmWaveFile, NormalizationReport) {
        let input_lufs = Self::estimate_integrated_lufs(wave);
        if wave.samples.is_empty() || input_lufs <= -70.0 {
            return (
                wave.clone(),
                NormalizationReport {
                    input_integrated_lufs: input_lufs,
                    output_integrated_lufs: input_lufs,
                    applied_gain_db: 0.0,
                    output_peak_dbfs: -120.0,
                },
            );
        }

        let gain_db = (target_lufs - input_lufs).clamp(-24.0, max_boost_db);
        let linear_gain = 10f64.powf(gain_db / 20.0);
        let peak_ceiling = 10f64.powf(true_peak_limit_dbfs / 20.0);
        let full_scale = wave.full_scale();
        let max_int = (full_scale - 1.0) as i32;
        let min_int = -(full_scale as i32);

        let win_frames = (wave.sample_rate as usize / 10).max(1);
        let win_samples = win_frames * wave.channels.max(1) as usize;
        let mut output = vec![0i32; wave.samples.len()];
        let mut peak_norm = 0.0f64;
        let mut win_sum_sq = 0.0;
        let mut win_count = 0usize;
        let mut out_energy_sum = 0.0;
        let mut out_active_windows = 0usize;
        let last_idx = wave.samples.len().saturating_sub(1);

        for (i, &sample) in wave.samples.iter().enumerate() {
            let norm = (sample as f64 / full_scale) * linear_gain;
            let limited = soft_limit(norm, peak_ceiling);
            peak_norm = peak_norm.max(limited.abs());
            let q = (limited * full_scale).round().clamp(min_int as f64, max_int as f64) as i32;
            output[i] = q;

            let out_norm = q as f64 / full_scale;
            win_sum_sq += out_norm * out_norm;
            win_count += 1;
            if win_count == win_samples || i == last_idx {
                let mean_sq = win_sum_sq / win_count.max(1) as f64;
                let db = if mean_sq > 1e-12 {
                    10.0 * mean_sq.log10()
                } else {
                    -120.0
                };
                if db > -70.0 {
                    out_energy_sum += mean_sq;
                    out_active_windows += 1;
                }
                win_sum_sq = 0.0;
                win_count = 0;
            }
        }

        let out_lufs = if out_active_windows > 0 {
            let avg = out_energy_sum / out_active_windows as f64;
            if avg > 1e-12 {
                10.0 * avg.log10() - 0.691
            } else {
                -120.0
            }
        } else {
            -120.0
        };
        let out_peak_db = if peak_norm > 1e-6 {
            20.0 * peak_norm.log10()
        } else {
            -120.0
        };

        (
            PcmWaveFile {
                sample_rate: wave.sample_rate,
                channels: wave.channels,
                bits_per_sample: wave.bits_per_sample,
                samples: output,
            },
            NormalizationReport {
                input_integrated_lufs: input_lufs,
                output_integrated_lufs: out_lufs,
                applied_gain_db: gain_db,
                output_peak_dbfs: out_peak_db,
            },
        )
    }

    pub fn normalize_default(wave: &PcmWaveFile) -> (PcmWaveFile, NormalizationReport) {
        Self::normalize(
            wave,
            AppConstants::AUDIO_TARGET_LUFS,
            AppConstants::AUDIO_TRUE_PEAK_LIMIT_DBFS,
            18.0,
        )
    }
}

fn soft_limit(sample: f64, ceiling: f64) -> f64 {
    let sign = if sample < 0.0 { -1.0 } else { 1.0 };
    let mag = sample.abs();
    let knee = ceiling * 0.85;
    if mag <= knee {
        return sample;
    }
    let headroom = (ceiling - knee).max(1e-6);
    let compressed = knee + headroom * ((mag - knee) / headroom).tanh();
    sign * compressed.min(ceiling)
}
