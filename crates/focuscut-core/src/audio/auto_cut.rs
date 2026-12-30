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

    pub fn apply_to_timeline(
        base: &Timeline,
        source_duration_us: i64,
        silences: &[Silence],
        words: &[Word],
        min_cut_silence_us: i64,
        breath_us: i64,
        default_layout: Layout,
    ) -> Timeline {
        if source_duration_us <= 0 {
            return base.clone();
        }
        let silence_tl = Self::build_timeline(
            source_duration_us,
            silences,
            words,
            min_cut_silence_us,
            breath_us,
            default_layout,
        );
        let mut cuts: Vec<(TimeRange, String)> = base
            .segments
            .iter()
            .filter(|s| s.status == crate::model::SegmentStatus::Cut && s.range().is_ordered())
            .map(|s| (s.range(), s.reason.clone().unwrap_or_else(|| "已删除".into())))
            .collect();
        for seg in silence_tl.segments {
            if seg.status == crate::model::SegmentStatus::Cut && seg.range().is_ordered() {
                cuts.push((seg.range(), seg.reason.unwrap_or_else(|| "自动删减静音".into())));
            }
        }
        cuts.sort_by_key(|(r, _)| r.start_us);
        let mut merged: Vec<(TimeRange, String)> = Vec::new();
        for (r, reason) in cuts {
            let s = r.start_us.clamp(0, source_duration_us);
            let e = r.end_us.clamp(s, source_duration_us);
            if s >= e {
                continue;
            }
            if let Some(last) = merged.last_mut() {
                if s <= last.0.end_us {
                    last.0.end_us = last.0.end_us.max(e);
                    continue;
                }
            }
            merged.push((TimeRange::new(s, e), reason));
        }
        let base_keeps: Vec<Segment> = base
            .segments
            .iter()
            .filter(|s| s.status == crate::model::SegmentStatus::Keep && s.range().is_ordered())
            .cloned()
            .collect();
        let segments = build_merged_segments(&merged, &base_keeps, source_duration_us, default_layout);
        let keep_ranges: Vec<TimeRange> = segments
            .iter()
            .filter(|s| s.status == crate::model::SegmentStatus::Keep)
            .map(Segment::range)
            .collect();
        let zooms = base
            .zooms
            .iter()
            .filter(|z| keep_ranges.iter().any(|r| r.contains_range(z.range())))
            .cloned()
            .collect();
        let candidate = Timeline {
            schema_version: AppConstants::SCHEMA_VERSION,
            segments,
            zooms,
        };
        if crate::edl::EdlValidator::validate_timeline(&candidate, source_duration_us).is_valid {
            candidate
        } else {
            base.clone()
        }
    }
}

fn build_merged_segments(
    cuts: &[(TimeRange, String)],
    base_keeps: &[Segment],
    source_duration_us: i64,
    default_layout: Layout,
) -> Vec<Segment> {
    let mut sorted_keeps = base_keeps.to_vec();
    sorted_keeps.sort_by_key(|s| s.source_start_us);
    let mut segments = Vec::new();
    let mut cursor = 0i64;
    let mut seq = 1usize;
    let mut next_id = || {
        let id = format!("seg_{seq:04}");
        seq += 1;
        id
    };
    let push_keep = |rs: i64, re: i64, segs: &mut Vec<Segment>, nid: &mut dyn FnMut() -> String| {
        let mut sub = rs;
        for b in &sorted_keeps {
            if b.source_end_us <= sub || b.source_start_us >= re {
                continue;
            }
            let os = sub.max(b.source_start_us);
            let oe = re.min(b.source_end_us);
            if os > sub {
                segs.push(Segment::keep(nid(), sub, os, default_layout, Some("保留片段".into())));
            }
            if os < oe {
                let mut k = Segment::keep(
                    nid(),
                    os,
                    oe,
                    b.layout.unwrap_or(default_layout),
                    Some(b.reason.clone().unwrap_or_else(|| "保留片段".into())),
                );
                k.audio_fade_us = b.audio_fade_us.or(Some(AppConstants::AUDIO_CROSSFADE_US));
                segs.push(k);
                sub = oe;
            }
        }
        if sub < re {
            let reason = if segs.is_empty() { "完整片段" } else { "保留片段" };
            segs.push(Segment::keep(nid(), sub, re, default_layout, Some(reason.into())));
        }
    };
    for (r, reason) in cuts {
        let s = r.start_us.clamp(cursor, source_duration_us);
        let e = r.end_us.clamp(s, source_duration_us);
        if s >= e {
            continue;
        }
        if s > cursor {
            push_keep(cursor, s, &mut segments, &mut next_id);
        }
        segments.push(Segment::cut(next_id(), s, e, Some(reason.clone())));
        cursor = e;
    }
    if cursor < source_duration_us {
        push_keep(cursor, source_duration_us, &mut segments, &mut next_id);
    }
    segments
}
