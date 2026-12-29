use crate::audio::snapper::{CutSnapper, SnapOutcome};
use crate::constants::AppConstants;
use crate::edl::EdlValidator;
use crate::model::{Layout, MouseEvent, MouseEventType, Segment, SegmentStatus, Silence, Timeline, Word};
use crate::time::TimeRange;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IdleGap {
    pub start_us: i64,
    pub end_us: i64,
    pub cut_start_us: i64,
    pub cut_end_us: i64,
    pub saved_us: i64,
}

impl IdleGap {
    pub fn new(start_us: i64, end_us: i64, cut_start_us: i64, cut_end_us: i64) -> Self {
        Self {
            start_us,
            end_us,
            cut_start_us,
            cut_end_us,
            saved_us: (cut_end_us - cut_start_us).max(0),
        }
    }
}

pub struct IdleGapDetector;

impl IdleGapDetector {
    pub fn detect(
        source_duration_us: i64,
        mouse_events: &[MouseEvent],
        words: &[Word],
        threshold_us: i64,
        keep_padding_us: i64,
    ) -> Vec<IdleGap> {
        if source_duration_us <= 0 {
            return Vec::new();
        }
        let mut active = Vec::new();
        let pad = 250_000i64;
        for w in words {
            let s = w.start_us.clamp(0, source_duration_us);
            let e = w.end_us.clamp(0, source_duration_us);
            if s < e {
                active.push(TimeRange::new(s, e));
            }
        }
        let mut sorted = mouse_events.to_vec();
        sorted.sort_by_key(|e| e.t_us);
        let mut last_move: Option<MouseEvent> = None;
        for ev in sorted {
            let significant = match ev.event_type {
                MouseEventType::LeftDown
                | MouseEventType::LeftUp
                | MouseEventType::Scroll
                | MouseEventType::KeyDown
                | MouseEventType::ZoomBookmark => {
                    last_move = Some(ev.clone());
                    true
                }
                MouseEventType::Move => {
                    let sig = match &last_move {
                        Some(prev) => (ev.x - prev.x).hypot(ev.y - prev.y) >= 0.015,
                        None => true,
                    };
                    if sig {
                        last_move = Some(ev.clone());
                    }
                    sig
                }
            };
            if significant {
                let s = (ev.t_us - pad).clamp(0, source_duration_us);
                let e = (ev.t_us + pad).clamp(0, source_duration_us);
                if s < e {
                    active.push(TimeRange::new(s, e));
                }
            }
        }

        let merged = merge_ranges(&active);
        let mut raw_gaps = Vec::new();
        let mut cursor = 0i64;
        for iv in merged {
            if iv.start_us > cursor {
                raw_gaps.push(TimeRange::new(cursor, iv.start_us));
            }
            cursor = cursor.max(iv.end_us);
        }
        if cursor < source_duration_us {
            raw_gaps.push(TimeRange::new(cursor, source_duration_us));
        }

        let keep_pad = keep_padding_us.max(0);
        raw_gaps
            .into_iter()
            .filter_map(|g| {
                if g.duration_us() < threshold_us {
                    return None;
                }
                let cs = g.start_us + keep_pad;
                let ce = g.end_us - keep_pad;
                if cs < ce {
                    Some(IdleGap::new(g.start_us, g.end_us, cs, ce))
                } else {
                    None
                }
            })
            .collect()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn build_timeline(
        source_duration_us: i64,
        base: &Timeline,
        mouse_events: &[MouseEvent],
        words: &[Word],
        silences: &[Silence],
        threshold_us: i64,
        keep_padding_us: i64,
        default_layout: Layout,
    ) -> (Timeline, Vec<IdleGap>) {
        if source_duration_us <= 0 {
            return (base.clone(), Vec::new());
        }
        let gaps = Self::detect(source_duration_us, mouse_events, words, threshold_us, keep_padding_us);
        if gaps.is_empty() {
            return (base.clone(), Vec::new());
        }

        let mut cuts: Vec<(TimeRange, String)> = base
            .segments
            .iter()
            .filter(|s| s.status == SegmentStatus::Cut && s.range().is_ordered())
            .map(|s| (s.range(), s.reason.clone().unwrap_or_else(|| "已删除".into())))
            .collect();

        for g in &gaps {
            let mut cs = g.cut_start_us;
            let mut ce = g.cut_end_us;
            if let SnapOutcome::Snapped { cut_us, .. } = CutSnapper::snap(cs, silences, words, 120_000) {
                if cut_us >= g.start_us && cut_us < ce {
                    cs = cut_us;
                }
            }
            if let SnapOutcome::Snapped { cut_us, .. } = CutSnapper::snap(ce, silences, words, 120_000) {
                if cut_us > cs && cut_us <= g.end_us {
                    ce = cut_us;
                }
            }
            cuts.push((
                TimeRange::new(cs, ce),
                format!("自动删除 {:.1}s 无操作空档", (ce - cs) as f64 / 1_000_000.0),
            ));
        }

        cuts.sort_by_key(|(r, _)| r.start_us);
        let mut merged_cuts: Vec<(TimeRange, String)> = Vec::new();
        for item in cuts {
            if !item.0.is_ordered() {
                continue;
            }
            if let Some(last) = merged_cuts.last_mut() {
                if item.0.start_us <= last.0.end_us {
                    last.0.end_us = last.0.end_us.max(item.0.end_us);
                    continue;
                }
            }
            merged_cuts.push(item);
        }

        let mut segments = Vec::new();
        let mut cursor = 0i64;
        let mut seq = 1usize;
        let mut next_id = || {
            let id = format!("seg_{seq:04}");
            seq += 1;
            id
        };
        for (r, reason) in merged_cuts {
            let s = r.start_us.clamp(cursor, source_duration_us);
            let e = r.end_us.clamp(s, source_duration_us);
            if s >= e {
                continue;
            }
            if s > cursor {
                segments.push(Segment::keep(next_id(), cursor, s, default_layout, Some("保留片段".into())));
            }
            segments.push(Segment::cut(next_id(), s, e, Some(reason)));
            cursor = e;
        }
        if cursor < source_duration_us {
            segments.push(Segment::keep(
                next_id(),
                cursor,
                source_duration_us,
                default_layout,
                Some("保留片段".into()),
            ));
        }
        let keep_ranges: Vec<_> = segments
            .iter()
            .filter(|s| s.status == SegmentStatus::Keep)
            .map(Segment::range)
            .collect();
        let preserved_zooms = base
            .zooms
            .iter()
            .filter(|z| keep_ranges.iter().any(|r| r.contains_range(z.range())))
            .cloned()
            .collect();
        let candidate = Timeline {
            schema_version: AppConstants::SCHEMA_VERSION,
            segments,
            zooms: preserved_zooms,
        };
        if !EdlValidator::validate_timeline(&candidate, source_duration_us).is_valid {
            return (base.clone(), Vec::new());
        }
        (candidate, gaps)
    }
}

fn merge_ranges(ranges: &[TimeRange]) -> Vec<TimeRange> {
    let mut sorted: Vec<TimeRange> = ranges.iter().copied().filter(|r| r.is_ordered()).collect();
    sorted.sort_by_key(|r| r.start_us);
    let Some(&first) = sorted.first() else {
        return Vec::new();
    };
    let mut out = vec![first];
    for r in &sorted[1..] {
        let last = out.last_mut().unwrap();
        if r.start_us <= last.end_us {
            last.end_us = last.end_us.max(r.end_us);
        } else {
            out.push(*r);
        }
    }
    out
}
