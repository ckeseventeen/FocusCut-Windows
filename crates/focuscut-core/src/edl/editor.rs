use crate::constants::AppConstants;
use crate::edl::EdlValidator;
use crate::model::{Easing, Layout, Segment, SegmentStatus, TargetPoint, Timeline, Zoom};
use std::collections::HashSet;

/// Safe timeline editing primitives shared across CLI, Tauri backend, and tests.
pub struct TimelineEditor;

impl TimelineEditor {
    /// Generates a conflict-free `zoom_NNNN` identifier strictly higher than existing ones.
    pub fn next_zoom_id(zooms: &[Zoom]) -> String {
        let existing: HashSet<&str> = zooms.iter().map(|z| z.id.as_str()).collect();
        let mut max_seq = zooms
            .iter()
            .filter_map(|z| z.id.strip_prefix("zoom_")?.parse::<usize>().ok())
            .max()
            .unwrap_or(0);
        loop {
            max_seq += 1;
            let cand = format!("zoom_{max_seq:04}");
            if !existing.contains(cand.as_str()) {
                return cand;
            }
        }
    }

    /// Inserts or updates a zoom safely inside a keep segment without panicking at boundaries.
    #[allow(clippy::too_many_arguments)]
    pub fn upsert_zoom(
        timeline: &Timeline,
        source_duration_us: i64,
        id: Option<String>,
        raw_start_us: i64,
        raw_end_us: i64,
        target_x: f64,
        target_y: f64,
        scale: f64,
    ) -> Result<Timeline, String> {
        if source_duration_us <= 0 {
            return Err("source duration must be positive".into());
        }
        if !target_x.is_finite() || !target_y.is_finite() || !scale.is_finite() {
            return Err("zoom target/scale must be finite numbers".into());
        }
        let mut tl = timeline.clone();
        let clamped_scale = scale.clamp(AppConstants::ZOOM_MIN_SCALE, AppConstants::ZOOM_MAX_SCALE);

        if clamped_scale <= 1.001 {
            if let Some(target_id) = id {
                tl.zooms.retain(|z| z.id != target_id);
            }
            return Ok(tl);
        }

        let target_id = id.unwrap_or_else(|| Self::next_zoom_id(&tl.zooms));
        let desired_dur = raw_end_us.saturating_sub(raw_start_us).max(100_000);
        let anchor = raw_start_us.clamp(0, source_duration_us);

        let keep = find_keep_segment(&tl.segments, anchor)
            .ok_or_else(|| "当前时间线没有保留片段（keep），无法添加缩放".to_string())?;
        let keep_dur = keep.source_end_us.saturating_sub(keep.source_start_us);
        if keep_dur <= 0 {
            return Err("目标保留片段时长无效".into());
        }
        let eff_dur = desired_dur.min(keep_dur).max(1);
        let max_start = keep.source_end_us - eff_dur;
        let start_us = anchor.clamp(keep.source_start_us, max_start);
        let end_us = (start_us + eff_dur).min(keep.source_end_us);

        let zoom = Zoom {
            id: target_id.clone(),
            source_start_us: start_us,
            source_end_us: end_us,
            target_point: TargetPoint {
                x: target_x.clamp(0.0, 1.0),
                y: target_y.clamp(0.0, 1.0),
            },
            scale: clamped_scale,
            easing: Easing::Spring,
        };
        if let Some(existing) = tl.zooms.iter_mut().find(|item| item.id == target_id) {
            *existing = zoom;
        } else {
            tl.zooms.push(zoom);
        }
        tl.zooms.sort_by_key(|z| z.source_start_us);

        let check = EdlValidator::validate_timeline(&tl, source_duration_us);
        if !check.is_valid {
            return Err(check
                .errors
                .into_iter()
                .map(|e| e.to_string())
                .collect::<Vec<_>>()
                .join("; "));
        }
        Ok(tl)
    }

    /// Restores only the `[word_start_us, word_end_us)` sub-range inside intersecting cut segments,
    /// leaving surrounding cut portions untouched and coalescing adjacent same-status segments.
    pub fn restore_word_range(
        timeline: &Timeline,
        word_start_us: i64,
        word_end_us: i64,
        source_duration_us: i64,
        default_layout: Layout,
    ) -> Timeline {
        let rs = word_start_us.clamp(0, source_duration_us);
        let re = word_end_us.clamp(rs, source_duration_us);
        if rs >= re {
            return timeline.clone();
        }

        let mut split: Vec<Segment> = Vec::new();
        for seg in &timeline.segments {
            if seg.status != SegmentStatus::Cut || seg.source_end_us <= rs || seg.source_start_us >= re {
                split.push(seg.clone());
                continue;
            }
            if seg.source_start_us < rs {
                split.push(Segment::cut(
                    "",
                    seg.source_start_us,
                    rs,
                    seg.reason.clone(),
                ));
            }
            let os = seg.source_start_us.max(rs);
            let oe = seg.source_end_us.min(re);
            if os < oe {
                let mut restored = Segment::keep(
                    "",
                    os,
                    oe,
                    default_layout,
                    Some("已恢复".into()),
                );
                restored.audio_fade_us = Some(AppConstants::AUDIO_CROSSFADE_US);
                split.push(restored);
            }
            if seg.source_end_us > re {
                split.push(Segment::cut(
                    "",
                    re,
                    seg.source_end_us,
                    seg.reason.clone(),
                ));
            }
        }

        let mut coalesced: Vec<Segment> = Vec::new();
        for seg in split {
            if let Some(last) = coalesced.last_mut() {
                if last.status == seg.status && last.source_end_us == seg.source_start_us {
                    last.source_end_us = seg.source_end_us;
                    continue;
                }
            }
            coalesced.push(seg);
        }
        for (i, seg) in coalesced.iter_mut().enumerate() {
            seg.id = format!("seg_{:04}", i + 1);
        }

        Timeline {
            schema_version: AppConstants::SCHEMA_VERSION,
            segments: coalesced,
            zooms: timeline.zooms.clone(),
        }
    }
}

fn find_keep_segment(segments: &[Segment], anchor_us: i64) -> Option<&Segment> {
    if let Some(seg) = segments
        .iter()
        .find(|s| s.status == SegmentStatus::Keep && s.range().contains_us(anchor_us))
    {
        return Some(seg);
    }
    if let Some(seg) = segments
        .iter()
        .find(|s| s.status == SegmentStatus::Keep && s.source_end_us > anchor_us)
    {
        return Some(seg);
    }
    segments
        .iter()
        .rfind(|s| s.status == SegmentStatus::Keep && s.range().is_ordered())
}
