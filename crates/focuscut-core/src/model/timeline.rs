use crate::constants::AppConstants;
use crate::time::TimeRange;
use serde::{Deserialize, Serialize};

fn default_schema_version() -> i32 {
    AppConstants::SCHEMA_VERSION
}

fn default_easing() -> Easing {
    Easing::Spring
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Timeline {
    #[serde(default = "default_schema_version")]
    pub schema_version: i32,
    #[serde(default)]
    pub segments: Vec<Segment>,
    #[serde(default)]
    pub zooms: Vec<Zoom>,
}

impl Default for Timeline {
    fn default() -> Self {
        Self {
            schema_version: AppConstants::SCHEMA_VERSION,
            segments: Vec::new(),
            zooms: Vec::new(),
        }
    }
}

impl Timeline {
    /// Derived output duration in microseconds = sum of keep segments (D3, never persisted).
    pub fn timeline_duration_us(&self) -> i64 {
        self.segments
            .iter()
            .filter(|s| s.status == SegmentStatus::Keep)
            .map(|s| s.range().duration_us())
            .sum()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SegmentStatus {
    Keep,
    Cut,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Layout {
    #[serde(rename = "mac_with_pip")]
    MacWithPip,
    #[serde(rename = "ios_showcase")]
    IosShowcase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Easing {
    Spring,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Segment {
    pub id: String,
    pub source_start_us: i64,
    pub source_end_us: i64,
    pub status: SegmentStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<Layout>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_fade_us: Option<i64>,
}

impl Segment {
    pub fn range(&self) -> TimeRange {
        TimeRange::new(self.source_start_us, self.source_end_us)
    }

    pub fn keep(
        id: impl Into<String>,
        source_start_us: i64,
        source_end_us: i64,
        layout: Layout,
        reason: Option<String>,
    ) -> Self {
        Self {
            id: id.into(),
            source_start_us,
            source_end_us,
            status: SegmentStatus::Keep,
            reason,
            layout: Some(layout),
            audio_fade_us: Some(AppConstants::AUDIO_CROSSFADE_US),
        }
    }

    pub fn cut(
        id: impl Into<String>,
        source_start_us: i64,
        source_end_us: i64,
        reason: Option<String>,
    ) -> Self {
        Self {
            id: id.into(),
            source_start_us,
            source_end_us,
            status: SegmentStatus::Cut,
            reason,
            layout: None,
            audio_fade_us: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TargetPoint {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Zoom {
    pub id: String,
    pub source_start_us: i64,
    pub source_end_us: i64,
    pub target_point: TargetPoint,
    pub scale: f64,
    #[serde(default = "default_easing")]
    pub easing: Easing,
}

impl Zoom {
    pub fn range(&self) -> TimeRange {
        TimeRange::new(self.source_start_us, self.source_end_us)
    }
}
