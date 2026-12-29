use crate::constants::AppConstants;
use crate::edl::limits::SchemaLimits;
use crate::edl::structure;
use crate::model::{Segment, SegmentStatus, Timeline, Zoom};
use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdlValidationErrorCode {
    MalformedJson,
    MissingField,
    InvalidFieldType,
    InvalidEnumValue,
    UnsupportedSchemaVersion,
    TimeOutOfRange,
    StartNotBeforeEnd,
    SegmentsNotAscending,
    SegmentsOverlap,
    SegmentsHaveGap,
    ZoomOutsideKeepSegment,
    TargetPointOutOfRange,
    ScaleOutOfRange,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EdlValidationError {
    pub code: EdlValidationErrorCode,
    pub path: String,
    pub message: String,
}

impl EdlValidationError {
    pub fn new(code: EdlValidationErrorCode, path: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code,
            path: path.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for EdlValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{:?}] {}: {}", self.code, self.path, self.message)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EdlValidationResult {
    pub is_valid: bool,
    pub errors: Vec<EdlValidationError>,
}

impl EdlValidationResult {
    pub fn from_errors(errors: Vec<EdlValidationError>) -> Self {
        Self {
            is_valid: errors.is_empty(),
            errors,
        }
    }
}

/// Strictly read-only EDL validator (D8).
pub struct EdlValidator;

impl EdlValidator {
    pub fn validate_bytes(data: &[u8], source_duration_us: i64) -> EdlValidationResult {
        let root: serde_json::Value = match serde_json::from_slice(data) {
            Ok(v) => v,
            Err(e) => {
                return EdlValidationResult::from_errors(vec![EdlValidationError::new(
                    EdlValidationErrorCode::MalformedJson,
                    "$",
                    format!("JSON parse failed: {e}"),
                )]);
            }
        };

        let struct_errors = structure::check_root(&root);
        if !struct_errors.is_empty() {
            return EdlValidationResult::from_errors(struct_errors);
        }

        let timeline: Timeline = match serde_json::from_slice(data) {
            Ok(t) => t,
            Err(e) => {
                return EdlValidationResult::from_errors(vec![EdlValidationError::new(
                    EdlValidationErrorCode::MalformedJson,
                    "$",
                    format!("structure passed but Timeline decode failed: {e}"),
                )]);
            }
        };

        Self::validate_timeline(&timeline, source_duration_us)
    }

    pub fn validate_timeline(timeline: &Timeline, source_duration_us: i64) -> EdlValidationResult {
        let mut errors = Vec::new();
        if timeline.schema_version != AppConstants::SCHEMA_VERSION {
            errors.push(EdlValidationError::new(
                EdlValidationErrorCode::UnsupportedSchemaVersion,
                "$.schemaVersion",
                format!(
                    "schemaVersion={}, expected {}",
                    timeline.schema_version,
                    AppConstants::SCHEMA_VERSION
                ),
            ));
        }

        check_segments(&timeline.segments, source_duration_us, &mut errors);
        check_zooms(&timeline.zooms, &timeline.segments, source_duration_us, &mut errors);

        EdlValidationResult::from_errors(errors)
    }
}

fn check_segments(segments: &[Segment], source_duration_us: i64, errors: &mut Vec<EdlValidationError>) {
    for (idx, seg) in segments.iter().enumerate() {
        let path = format!("$.segments[{idx}]");
        check_range(seg.source_start_us, seg.source_end_us, source_duration_us, &path, errors);
        if let Some(fade_us) = seg.audio_fade_us {
            if fade_us < 0 {
                errors.push(EdlValidationError::new(
                    EdlValidationErrorCode::TimeOutOfRange,
                    format!("{path}.audioFadeUs"),
                    format!("audioFadeUs={fade_us} must be >= 0"),
                ));
            }
        }
    }

    for idx in 1..segments.len() {
        let prev = &segments[idx - 1];
        let curr = &segments[idx];
        let path = format!("$.segments[{idx}]");
        if curr.source_start_us < prev.source_start_us {
            errors.push(EdlValidationError::new(
                EdlValidationErrorCode::SegmentsNotAscending,
                format!("{path}.sourceStartUs"),
                format!(
                    "segments must be ascending: {} < {}",
                    curr.source_start_us, prev.source_start_us
                ),
            ));
            continue;
        }
        if curr.source_start_us < prev.source_end_us {
            errors.push(EdlValidationError::new(
                EdlValidationErrorCode::SegmentsOverlap,
                format!("{path}.sourceStartUs"),
                format!(
                    "segment starts at {} inside previous [{}, {})",
                    curr.source_start_us, prev.source_start_us, prev.source_end_us
                ),
            ));
        } else if curr.source_start_us > prev.source_end_us {
            let gap = (curr.source_start_us as i128 - prev.source_end_us as i128).unsigned_abs();
            errors.push(EdlValidationError::new(
                EdlValidationErrorCode::SegmentsHaveGap,
                format!("{path}.sourceStartUs"),
                format!(
                    "gap of {gap} us between {} and {}",
                    prev.source_end_us, curr.source_start_us
                ),
            ));
        }
    }
}

fn check_zooms(
    zooms: &[Zoom],
    segments: &[Segment],
    source_duration_us: i64,
    errors: &mut Vec<EdlValidationError>,
) {
    let keep_ranges: Vec<_> = segments
        .iter()
        .filter(|s| s.status == SegmentStatus::Keep)
        .map(Segment::range)
        .collect();

    for (idx, z) in zooms.iter().enumerate() {
        let path = format!("$.zooms[{idx}]");
        check_range(z.source_start_us, z.source_end_us, source_duration_us, &path, errors);

        if !keep_ranges.iter().any(|r| r.contains_range(z.range())) {
            errors.push(EdlValidationError::new(
                EdlValidationErrorCode::ZoomOutsideKeepSegment,
                path.clone(),
                format!(
                    "zoom [{}, {}) is not contained inside any keep segment",
                    z.source_start_us, z.source_end_us
                ),
            ));
        }

        let tp = z.target_point;
        if !(SchemaLimits::TARGET_POINT_MIN..=SchemaLimits::TARGET_POINT_MAX).contains(&tp.x) {
            errors.push(EdlValidationError::new(
                EdlValidationErrorCode::TargetPointOutOfRange,
                format!("{path}.targetPoint.x"),
                format!("x={} outside [0.0, 1.0]", tp.x),
            ));
        }
        if !(SchemaLimits::TARGET_POINT_MIN..=SchemaLimits::TARGET_POINT_MAX).contains(&tp.y) {
            errors.push(EdlValidationError::new(
                EdlValidationErrorCode::TargetPointOutOfRange,
                format!("{path}.targetPoint.y"),
                format!("y={} outside [0.0, 1.0]", tp.y),
            ));
        }
        if !(SchemaLimits::SCALE_MIN..=SchemaLimits::SCALE_MAX).contains(&z.scale) {
            errors.push(EdlValidationError::new(
                EdlValidationErrorCode::ScaleOutOfRange,
                format!("{path}.scale"),
                format!(
                    "scale={} outside [{}, {}]",
                    z.scale,
                    SchemaLimits::SCALE_MIN,
                    SchemaLimits::SCALE_MAX
                ),
            ));
        }
    }
}

fn check_range(
    start_us: i64,
    end_us: i64,
    source_duration_us: i64,
    path: &str,
    errors: &mut Vec<EdlValidationError>,
) {
    if start_us < 0 || start_us > source_duration_us {
        errors.push(EdlValidationError::new(
            EdlValidationErrorCode::TimeOutOfRange,
            format!("{path}.sourceStartUs"),
            format!("sourceStartUs={start_us} outside [0, {source_duration_us}]"),
        ));
    }
    if end_us < 0 || end_us > source_duration_us {
        errors.push(EdlValidationError::new(
            EdlValidationErrorCode::TimeOutOfRange,
            format!("{path}.sourceEndUs"),
            format!("sourceEndUs={end_us} outside [0, {source_duration_us}]"),
        ));
    }
    if start_us >= end_us {
        errors.push(EdlValidationError::new(
            EdlValidationErrorCode::StartNotBeforeEnd,
            path,
            format!("expected sourceStartUs < sourceEndUs, got {start_us} >= {end_us}"),
        ));
    }
}
