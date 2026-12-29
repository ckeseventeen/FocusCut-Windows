use crate::constants::AppConstants;
use crate::model::{Layout, Segment, Silence, Timeline, Word};
use crate::time::TimeRange;

pub struct AutoSilenceCutter;

impl AutoSilenceCutter {
    pub fn build_timeline(
        source_duration_us: i64,
        silences: &[Silence],
        words: &[Word],
        min_cut_silence_us: i64,
        breath_us: i64,
        default_layout: Layout,
    ) -> Timeline {
        if source_duration_us <= 0 {
            return Timeline::default();
        }
        let half_breath = (breath_us / 2).max(0);
        let mut sorted = silences.to_vec();
        sorted.sort_by_key(|s| s.start_us);

        let mut cut_ranges: Vec<TimeRange> = Vec::new();
        for silence in sorted {
            let cs = silence.start_us.max(0);
            let ce = silence.end_us.min(source_duration_us);
            if ce - cs < min_cut_silence_us {
                continue;
            }
            let mut clear = vec![TimeRange::new(cs, ce)];
            for word in words {
                if word.end_us <= cs || word.start_us >= ce {
                    continue;
                }
                let mut next = Vec::new();
                for iv in clear {
                    if word.end_us <= iv.start_us || word.start_us >= iv.end_us {
                        next.push(iv);
                    } else {
                        if word.start_us > iv.start_us {
                            next.push(TimeRange::new(iv.start_us, word.start_us));
                        }
                        if word.end_us < iv.end_us {
                            next.push(TimeRange::new(word.end_us, iv.end_us));
                        }
                    }
                }
                clear = next;
                if clear.is_empty() {
                    break;
                }
            }

            for iv in clear {
                if iv.duration_us() < min_cut_silence_us {
                    continue;
                }
                let s = iv.start_us + half_breath;
                let e = iv.end_us - half_breath;
                if s < e {
                    if let Some(last) = cut_ranges.last_mut() {
                        if last.end_us >= s {
                            last.end_us = last.end_us.max(e);
                            continue;
                        }
                    }
                    cut_ranges.push(TimeRange::new(s, e));
                }
            }
        }

        let mut segments = Vec::new();
        let mut cursor = 0i64;
        let mut seq = 1usize;
        let mut next_id = || {
            let id = format!("seg_{seq:04}");
            seq += 1;
            id
        };

        for cut in cut_ranges {
            if cut.start_us > cursor {
                segments.push(Segment::keep(
                    next_id(),
                    cursor,
                    cut.start_us,
                    default_layout,
                    Some("保留片段".into()),
                ));
            }
            segments.push(Segment::cut(
                next_id(),
                cut.start_us,
                cut.end_us,
                Some(format!("自动删减 {:.1}s 静音", cut.duration_us() as f64 / 1_000_000.0)),
            ));
            cursor = cut.end_us;
        }
        if cursor < source_duration_us {
            let reason = if segments.is_empty() {
                "完整片段"
            } else {
                "保留片段"
            };
            segments.push(Segment::keep(
                next_id(),
                cursor,
                source_duration_us,
                default_layout,
                Some(reason.into()),
            ));
        }

        Timeline {
            schema_version: AppConstants::SCHEMA_VERSION,
            segments,
            zooms: Vec::new(),
        }
    }
}
