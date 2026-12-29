use crate::constants::AppConstants;
use crate::edl::SchemaLimits;
use crate::model::{Easing, MouseEvent, MouseEventType, Style, TargetPoint, Zoom};
use crate::time::TimeRange;

#[derive(Debug, Clone, PartialEq)]
pub struct PortraitAvoidance {
    pub corner: String,
    pub normalized_width: f64,
    pub normalized_height: f64,
}

impl PortraitAvoidance {
    pub fn new(corner: impl Into<String>, portrait_scale: f64, portrait_shape: &str) -> Self {
        let h = portrait_scale.clamp(AppConstants::PORTRAIT_MIN_SCALE, AppConstants::PORTRAIT_MAX_SCALE);
        let w = if portrait_shape == "circle" {
            h * 9.0 / 16.0
        } else {
            h * 4.0 / 3.0 * 9.0 / 16.0
        };
        Self {
            corner: corner.into(),
            normalized_width: w + AppConstants::ZOOM_PORTRAIT_AVOID_PADDING,
            normalized_height: h + AppConstants::ZOOM_PORTRAIT_AVOID_PADDING,
        }
    }

    pub fn from_style(style: &Style) -> Option<Self> {
        if style.portrait_mode == "off" {
            None
        } else {
            Some(Self::new(&style.portrait_corner, style.portrait_scale, &style.portrait_shape))
        }
    }
}

pub struct ZoomClusterer;

impl ZoomClusterer {
    pub fn generate_zooms(
        events: &[MouseEvent],
        source_duration_us: i64,
        keep_ranges: Option<&[TimeRange]>,
        scale: f64,
        portrait_avoidance: Option<&PortraitAvoidance>,
        filter_scroll_clicks: bool,
        min_duration_us: i64,
    ) -> Vec<Zoom> {
        if source_duration_us <= 0 {
            return Vec::new();
        }
        let scroll_times: Vec<i64> = if filter_scroll_clicks {
            events
                .iter()
                .filter(|e| e.event_type == MouseEventType::Scroll)
                .map(|e| e.t_us)
                .collect()
        } else {
            Vec::new()
        };
        let mut raw: Vec<&MouseEvent> = events
            .iter()
            .filter(|e| match e.event_type {
                MouseEventType::ZoomBookmark => true,
                MouseEventType::LeftDown => {
                    !(filter_scroll_clicks
                        && scroll_times.iter().any(|&st| (st - e.t_us).abs() <= 400_000))
                }
                _ => false,
            })
            .collect();
        raw.sort_by_key(|e| e.t_us);

        let tagged: Vec<(&MouseEvent, Option<usize>)> = if let Some(keeps) = keep_ranges {
            raw.into_iter()
                .filter_map(|e| keeps.iter().position(|r| r.contains_us(e.t_us)).map(|i| (e, Some(i))))
                .collect()
        } else {
            raw.into_iter().map(|e| (e, None)).collect()
        };
        if tagged.is_empty() {
            return Vec::new();
        }

        let clamped_scale = scale.clamp(AppConstants::ZOOM_MIN_SCALE, AppConstants::ZOOM_MAX_SCALE);

        struct Cluster<'a> {
            events: Vec<&'a MouseEvent>,
            keep_idx: Option<usize>,
        }
        let mut clusters: Vec<Cluster<'_>> = Vec::new();
        for (ev, ki) in tagged {
            let can_merge = clusters.last().is_some_and(|c| {
                let prev = c.events.last().unwrap();
                c.keep_idx == ki
                    && ev.event_type != MouseEventType::ZoomBookmark
                    && prev.event_type != MouseEventType::ZoomBookmark
                    && ev.t_us - prev.t_us <= AppConstants::ZOOM_CLUSTER_WINDOW_US
                    && (ev.x - prev.x).hypot(ev.y - prev.y) <= AppConstants::ZOOM_CLUSTER_RADIUS
            });
            if can_merge {
                clusters.last_mut().unwrap().events.push(ev);
            } else {
                clusters.push(Cluster {
                    events: vec![ev],
                    keep_idx: ki,
                });
            }
        }

        struct Candidate {
            start_us: i64,
            end_us: i64,
            target: TargetPoint,
            weight: usize,
            keep_idx: Option<usize>,
        }
        let mut candidates: Vec<Candidate> = Vec::new();
        for c in clusters {
            let count = c.events.len();
            let cx = (c.events.iter().map(|e| e.x).sum::<f64>() / count as f64)
                .clamp(SchemaLimits::TARGET_POINT_MIN, SchemaLimits::TARGET_POINT_MAX);
            let cy = (c.events.iter().map(|e| e.y).sum::<f64>() / count as f64)
                .clamp(SchemaLimits::TARGET_POINT_MIN, SchemaLimits::TARGET_POINT_MAX);
            let first = c.events[0];
            let last = c.events[count - 1];
            let bookmark_only = c.events.iter().all(|e| e.event_type == MouseEventType::ZoomBookmark);
            let start = (first.t_us - AppConstants::ZOOM_TRANSITION_US).clamp(0, source_duration_us);
            let raw_end = if bookmark_only {
                last.t_us + AppConstants::ZOOM_BOOKMARK_DURATION_US - AppConstants::ZOOM_TRANSITION_US
            } else {
                last.t_us + AppConstants::ZOOM_HOLD_PADDING_US
            };
            let end = raw_end.clamp(0, source_duration_us);
            if start >= end {
                continue;
            }
            if let Some(prev) = candidates.last_mut() {
                if prev.keep_idx == c.keep_idx && start - prev.end_us < AppConstants::ZOOM_MIN_GAP_US {
                    let total_w = prev.weight + count;
                    prev.target = TargetPoint {
                        x: (prev.target.x * prev.weight as f64 + cx * count as f64) / total_w as f64,
                        y: (prev.target.y * prev.weight as f64 + cy * count as f64) / total_w as f64,
                    };
                    prev.end_us = prev.end_us.max(end);
                    prev.weight = total_w;
                    continue;
                }
            }
            candidates.push(Candidate {
                start_us: start,
                end_us: end,
                target: TargetPoint { x: cx, y: cy },
                weight: count,
                keep_idx: c.keep_idx,
            });
        }

        let mut out = Vec::new();
        let mut seq = 1usize;
        for cand in candidates {
            let (cs, ce) = if let (Some(keeps), Some(ki)) = (keep_ranges, cand.keep_idx) {
                (cand.start_us.max(keeps[ki].start_us), cand.end_us.min(keeps[ki].end_us))
            } else {
                (cand.start_us, cand.end_us)
            };
            if cs >= ce || ce - cs < min_duration_us {
                continue;
            }
            let target = adjust_target(cand.target, clamped_scale, portrait_avoidance);
            out.push(Zoom {
                id: format!("zoom_{seq:04}"),
                source_start_us: cs,
                source_end_us: ce,
                target_point: target,
                scale: clamped_scale,
                easing: Easing::Spring,
            });
            seq += 1;
        }
        out
    }
}

/// Exact inverse smart-framing formula matching macOS `ZoomClusterer.swift`:
/// Render maps point `p` to `p' = s * p - (s - 1) * T`.
/// Solve `T = (s * p - p_safe) / (s - 1)` so `p'` clears the portrait PiP zone.
pub fn adjust_target(
    point: TargetPoint,
    scale: f64,
    avoidance: Option<&PortraitAvoidance>,
) -> TargetPoint {
    let Some(av) = avoidance else {
        return point;
    };
    if scale <= 1.001 {
        return point;
    }
    let margin_y = 0.055;
    let margin_x = 0.055 * (9.0 / 16.0);
    let w = av.normalized_width;
    let h = av.normalized_height;

    let (min_x, max_x, min_y, max_y) = match av.corner.as_str() {
        "top_left" => (margin_x, (margin_x + w).min(1.0), margin_y, (margin_y + h).min(1.0)),
        "top_right" => ((1.0 - margin_x - w).max(0.0), 1.0 - margin_x, margin_y, (margin_y + h).min(1.0)),
        "center_left" => (margin_x, (margin_x + w).min(1.0), (0.5 - h * 0.5).max(0.0), (0.5 + h * 0.5).min(1.0)),
        "center_right" => ((1.0 - margin_x - w).max(0.0), 1.0 - margin_x, (0.5 - h * 0.5).max(0.0), (0.5 + h * 0.5).min(1.0)),
        "bottom_left" => (margin_x, (margin_x + w).min(1.0), (1.0 - margin_y - h).max(0.0), 1.0 - margin_y),
        _ => ((1.0 - margin_x - w).max(0.0), 1.0 - margin_x, (1.0 - margin_y - h).max(0.0), 1.0 - margin_y),
    };

    if point.x < min_x || point.x > max_x || point.y < min_y || point.y > max_y {
        return point;
    }

    let prefer_left = av.corner.ends_with("right");
    let prefer_up = av.corner.starts_with("bottom");
    let desired_x = if prefer_left { min_x - 0.02 } else { max_x + 0.02 };
    let desired_y = if prefer_up { min_y - 0.02 } else { max_y + 0.02 };
    let clamp_u = |v: f64| v.clamp(SchemaLimits::TARGET_POINT_MIN, SchemaLimits::TARGET_POINT_MAX);

    let tx = clamp_u((scale * point.x - desired_x) / (scale - 1.0));
    let ty = clamp_u((scale * point.y - desired_y) / (scale - 1.0));
    let rx = scale * point.x - (scale - 1.0) * tx;
    let ry = scale * point.y - (scale - 1.0) * ty;
    let tx_clears = if prefer_left { rx <= min_x } else { rx >= max_x };
    let ty_clears = if prefer_up { ry <= min_y } else { ry >= max_y };

    let (fx, fy) = if av.corner.starts_with("center") {
        (tx, point.y)
    } else if tx_clears && ty_clears {
        if (tx - point.x).abs() <= (ty - point.y).abs() {
            (tx, point.y)
        } else {
            (point.x, ty)
        }
    } else if tx_clears {
        (tx, point.y)
    } else if ty_clears {
        (point.x, ty)
    } else {
        (tx, ty)
    };
    TargetPoint {
        x: clamp_u(fx),
        y: clamp_u(fy),
    }
}
