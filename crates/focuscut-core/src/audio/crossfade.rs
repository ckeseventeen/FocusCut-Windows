use crate::audio::PcmWaveFile;
use crate::constants::AppConstants;
use crate::model::{SegmentStatus, Timeline};

#[derive(Debug, Clone)]
pub struct AudioMixSource<'a> {
    pub wave: &'a PcmWaveFile,
    pub start_offset_us: i64,
    pub gain: f64,
}

pub struct AudioCrossfadeRenderer;

impl AudioCrossfadeRenderer {
    pub fn render_single(timeline: &Timeline, wave: &PcmWaveFile, start_offset_us: i64) -> PcmWaveFile {
        Self::render(
            timeline,
            &[AudioMixSource {
                wave,
                start_offset_us,
                gain: 1.0,
            }],
        )
    }

    pub fn render(timeline: &Timeline, sources: &[AudioMixSource<'_>]) -> PcmWaveFile {
        let ordered: Vec<_> = timeline
            .segments
            .iter()
            .filter(|s| s.range().is_ordered())
            .collect();
        let keeps: Vec<_> = ordered
            .iter()
            .copied()
            .filter(|s| s.status == SegmentStatus::Keep)
            .collect();
        let active: Vec<_> = sources
            .iter()
            .filter(|s| {
                s.gain > 0.001
                    && s.wave.sample_rate > 0
                    && s.wave.channels > 0
                    && s.wave.frame_count() > 0
                    && s.wave.peak(0, s.wave.frame_count()) > 16
            })
            .collect();

        let reference = active.first().copied().or_else(|| {
            sources
                .iter()
                .find(|s| s.wave.sample_rate > 0 && s.wave.channels > 0)
        });
        let output_rate = reference
            .map(|s| s.wave.sample_rate)
            .unwrap_or(AppConstants::DEFAULT_AUDIO_SAMPLE_RATE);
        let check_pool: Vec<_> = if active.is_empty() {
            sources.iter().collect()
        } else {
            active.clone()
        };
        let output_channels: u16 = if check_pool.iter().any(|s| s.wave.channels > 1) {
            2
        } else {
            1
        };
        if keeps.is_empty() || active.is_empty() {
            return PcmWaveFile {
                sample_rate: output_rate,
                channels: output_channels,
                bits_per_sample: 24,
                samples: Vec::new(),
            };
        }

        let has_leading_cut = ordered.first().is_some_and(|s| s.status == SegmentStatus::Cut);
        let has_trailing_cut = ordered.last().is_some_and(|s| s.status == SegmentStatus::Cut);
        let total_gain: f64 = active.iter().map(|s| s.gain.max(0.0)).sum();
        let mix_norm = if total_gain > 1.0 { 1.0 / total_gain } else { 1.0 };

        let total_frames: usize = keeps
            .iter()
            .map(|s| {
                frame_index(s.source_end_us, output_rate)
                    .saturating_sub(frame_index(s.source_start_us, output_rate))
            })
            .sum();
        let mut output = vec![0i32; total_frames * output_channels as usize];
        let mut out_frame = 0usize;

        for (seg_idx, seg) in keeps.iter().enumerate() {
            let start_f = frame_index(seg.source_start_us, output_rate);
            let end_f = frame_index(seg.source_end_us, output_rate);
            let count = end_f.saturating_sub(start_f);
            if count == 0 {
                continue;
            }
            let needs_fade_in = (seg_idx == 0 && has_leading_cut)
                || (seg_idx > 0 && keeps[seg_idx - 1].source_end_us != seg.source_start_us);
            let needs_fade_out = (seg_idx == keeps.len() - 1 && has_trailing_cut)
                || (seg_idx + 1 < keeps.len()
                    && keeps[seg_idx + 1].source_start_us != seg.source_end_us);
            let fade_us = seg.audio_fade_us.unwrap_or(AppConstants::AUDIO_CROSSFADE_US).max(0);
            let desired = frame_index(fade_us, output_rate);
            let fade_in = if needs_fade_in { desired.min(count / 2) } else { 0 };
            let fade_out = if needs_fade_out { desired.min(count / 2) } else { 0 };

            for local in 0..count {
                let source_us =
                    seg.source_start_us + (local as i128 * 1_000_000 / output_rate as i128) as i64;
                let mut g = 1.0;
                if fade_in > 0 && local < fade_in {
                    g *= local as f64 / fade_in as f64;
                }
                if fade_out > 0 && local >= count - fade_out {
                    g *= (count - 1 - local) as f64 / fade_out as f64;
                }

                for ch in 0..output_channels as usize {
                    let mut mixed = 0.0;
                    for src in &active {
                        let rel_us = source_us - src.start_offset_us;
                        if rel_us < 0 {
                            continue;
                        }
                        let src_f = frame_index(rel_us, src.wave.sample_rate);
                        if src_f >= src.wave.frame_count() {
                            continue;
                        }
                        let src_ch = if src.wave.channels == 1 {
                            0
                        } else {
                            ch.min(src.wave.channels as usize - 1)
                        };
                        let s_idx = src_f * src.wave.channels as usize + src_ch;
                        if let Some(&sample) = src.wave.samples.get(s_idx) {
                            let scaled = if src.wave.bits_per_sample == 16 {
                                sample as i64 * 256
                            } else {
                                sample as i64
                            };
                            mixed += scaled as f64 * g * src.gain.max(0.0) * mix_norm;
                        }
                    }
                    let dst = (out_frame + local) * output_channels as usize + ch;
                    output[dst] = mixed.round().clamp(-8_388_608.0, 8_388_607.0) as i32;
                }
            }
            out_frame += count;
        }

        PcmWaveFile {
            sample_rate: output_rate,
            channels: output_channels,
            bits_per_sample: 24,
            samples: output,
        }
    }
}

fn frame_index(us: i64, sample_rate: u32) -> usize {
    if us <= 0 || sample_rate == 0 {
        return 0;
    }
    ((us as i128 * sample_rate as i128) / 1_000_000) as usize
}
