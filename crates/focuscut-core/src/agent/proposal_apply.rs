use crate::agent::proposal::{EditProposal, ProposalItemReview};
use crate::audio::{CutSnapper, SnapOutcome};
use crate::constants::AppConstants;
use crate::edl::EdlValidator;
use crate::llm::LlmError;
use crate::model::{Layout, Segment, SegmentStatus, Silence, Timeline, Transcript, Word};
use crate::time::TimeRange;
use std::collections::HashSet;

pub fn build_proposal_candidate(
    proposal: &EditProposal,
    base_tl: &Timeline,
    transcript: Option<&Transcript>,
    reviews: &[ProposalItemReview],
    source_duration_us: i64,
    apply_unchecked: bool,
    default_layout: Layout,
) -> Result<(Timeline, Option<Transcript>), LlmError> {
    let mut updated_tr = transcript.cloned();
    let mut cut_word_indices = HashSet::new();

    if let Some(tr) = updated_tr.as_ref() {
        for (idx, cut) in proposal.cuts.iter().enumerate() {
            let allow = apply_unchecked || reviews.get(idx).is_some_and(|r| r.default_checked);
            if !allow {
                continue;
            }
            if cut.source_start_us.is_none() || cut.source_end_us.is_none() {
                if let (Some(fw), Some(tw)) = (cut.from_word_index, cut.to_word_index) {
                    if fw <= tw && tw < tr.words.len() {
                        for wi in fw..=tw {
                            cut_word_indices.insert(wi);
                        }
                    }
                }
            }
        }
    }

    let protected: Vec<Word> = updated_tr
        .as_ref()
        .map(|tr| {
            tr.words
                .iter()
                .enumerate()
                .filter(|(i, _)| !cut_word_indices.contains(i))
                .map(|(_, w)| w.clone())
                .collect()
        })
        .unwrap_or_default();
    if let Some(tr) = updated_tr.as_mut() {
        for rep in &proposal.replacements {
            if let Some(w) = tr.words.get_mut(rep.word_index) {
                if !rep.replacement_text.is_empty() {
                    w.text = rep.replacement_text.clone();
                }
            }
        }
    }
    let silences: &[Silence] = updated_tr
        .as_ref()
        .map(|tr| tr.silences.as_slice())
        .unwrap_or(&[]);

    let mut cut_intervals: Vec<(TimeRange, String)> = base_tl
        .segments
        .iter()
        .filter(|s| s.status == SegmentStatus::Cut && s.range().is_ordered())
        .map(|s| (s.range(), s.reason.clone().unwrap_or_else(|| "已删除".into())))
        .collect();

    for (idx, cut) in proposal.cuts.iter().enumerate() {
        let allow = apply_unchecked || reviews.get(idx).is_some_and(|r| r.default_checked);
        if !allow {
            continue;
        }
        if let (Some(s), Some(e)) = (cut.source_start_us, cut.source_end_us) {
            let cs = s.clamp(0, source_duration_us);
            let ce = e.clamp(cs, source_duration_us);
            if cs < ce {
                cut_intervals.push((TimeRange::new(cs, ce), cut.reason.clone()));
            }
        } else if let (Some(fw), Some(tw), Some(tr)) =
            (cut.from_word_index, cut.to_word_index, updated_tr.as_ref())
        {
            if fw <= tw && tw < tr.words.len() {
                let first_start = tr.words[fw].start_us.clamp(0, source_duration_us);
                let last_end = tr.words[tw].end_us.clamp(first_start, source_duration_us);
                let left = snap_boundary(
                    first_start,
                    (first_start - AppConstants::BREATH_DEFAULT_US / 2).max(0),
                    true,
                    silences,
                    &protected,
                    0,
                    first_start,
                );
                let right = snap_boundary(
                    last_end,
                    (last_end + AppConstants::BREATH_DEFAULT_US / 2).min(source_duration_us),
                    false,
                    silences,
                    &protected,
                    last_end,
                    source_duration_us,
                );
                if left < right {
                    cut_intervals.push((TimeRange::new(left, right), cut.reason.clone()));
                }
            }
        }
    }

    let merged = merge_intervals(cut_intervals);
    let base_keeps: Vec<Segment> = base_tl
        .segments
        .iter()
        .filter(|s| s.status == SegmentStatus::Keep && s.range().is_ordered())
        .cloned()
        .collect();
    let segments = build_segments(&merged, &base_keeps, source_duration_us, default_layout);
    let keep_ranges: Vec<TimeRange> = segments
        .iter()
        .filter(|s| s.status == SegmentStatus::Keep)
        .map(Segment::range)
        .collect();

    let zooms = if let Some(proposed_zooms) = &proposal.zooms {
        proposed_zooms.clone()
    } else {
        base_tl
            .zooms
            .iter()
            .filter(|z| keep_ranges.iter().any(|r| r.contains_range(z.range())))
            .cloned()
            .collect()
    };

    let candidate = Timeline {
        schema_version: AppConstants::SCHEMA_VERSION,
        segments,
        zooms,
    };
    let validation = EdlValidator::validate_timeline(&candidate, source_duration_us);
    if !validation.is_valid {
        return Err(LlmError::EdlValidationFailed(validation.errors));
    }
    let tr_out = if !proposal.replacements.is_empty() {
        updated_tr
    } else {
        None
    };
    Ok((candidate, tr_out))
}

fn snap_boundary(
    candidate_us: i64,
    fallback_us: i64,
    is_left: bool,
    silences: &[Silence],
    protected: &[Word],
    clamp_low: i64,
    clamp_high: i64,
) -> i64 {
    let (eff_low, eff_high) = if is_left {
        let floor = protected
            .iter()
            .filter(|w| w.start_us < clamp_high)
            .map(|w| w.end_us.min(clamp_high))
            .max()
            .unwrap_or(clamp_low);
        (floor.max(clamp_low).min(clamp_high), clamp_high)
    } else {
        let ceil = protected
            .iter()
            .filter(|w| w.end_us > clamp_low)
            .map(|w| w.start_us.max(clamp_low))
            .min()
            .unwrap_or(clamp_high);
        (clamp_low, ceil.min(clamp_high).max(clamp_low))
    };

    let search = AppConstants::SILENCE_SNAP_SEARCH_RADIUS_US.max(AppConstants::BREATH_MAX_US * 2);
    if let SnapOutcome::Snapped { cut_us, .. } =
        CutSnapper::snap(candidate_us, silences, protected, search)
    {
        if (eff_low..=eff_high).contains(&cut_us) {
            return cut_us;
        }
    }
    fallback_us.clamp(eff_low, eff_high)
}

fn merge_intervals(mut raw: Vec<(TimeRange, String)>) -> Vec<(TimeRange, String)> {
    raw.retain(|(r, _)| r.is_ordered());
    raw.sort_by_key(|(r, _)| r.start_us);
    let mut out: Vec<(TimeRange, String)> = Vec::new();
    for item in raw {
        if let Some(last) = out.last_mut() {
            if item.0.start_us <= last.0.end_us {
                last.0.end_us = last.0.end_us.max(item.0.end_us);
                continue;
            }
        }
        out.push(item);
    }
    out
}

fn build_segments(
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

    let append_keep = |rs: i64, re: i64, segs: &mut Vec<Segment>, nid: &mut dyn FnMut() -> String| {
        if rs >= re {
            return;
        }
        let mut sub = rs;
        for b in &sorted_keeps {
            if b.source_end_us <= sub || b.source_start_us >= re {
                continue;
            }
            let os = sub.max(b.source_start_us);
            let oe = re.min(b.source_end_us);
            if os > sub {
                segs.push(Segment::keep(nid(), sub, os, default_layout, Some("保留内容".into())));
            }
            if os < oe {
                let mut kept = Segment::keep(
                    nid(),
                    os,
                    oe,
                    b.layout.unwrap_or(default_layout),
                    Some(b.reason.clone().unwrap_or_else(|| "保留内容".into())),
                );
                kept.audio_fade_us = Some(b.audio_fade_us.unwrap_or(AppConstants::AUDIO_CROSSFADE_US));
                segs.push(kept);
                sub = oe;
            }
        }
        if sub < re {
            let reason = if segs.is_empty() { "完整片段" } else { "保留内容" };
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
            append_keep(cursor, s, &mut segments, &mut next_id);
        }
        segments.push(Segment::cut(next_id(), s, e, Some(reason.clone())));
        cursor = e;
    }
    if cursor < source_duration_us {
        append_keep(cursor, source_duration_us, &mut segments, &mut next_id);
    }
    segments
}
