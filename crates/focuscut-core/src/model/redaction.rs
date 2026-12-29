use crate::constants::AppConstants;
use crate::time::TimeRange;
use serde::{Deserialize, Serialize};

fn default_schema_version() -> i32 {
    AppConstants::SCHEMA_VERSION
}

fn default_style() -> RedactionStyle {
    RedactionStyle::Mosaic
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RedactionStyle {
    Mosaic,
    Blur,
    Solid,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RedactionRegion {
    pub id: String,
    pub source_start_us: i64,
    pub source_end_us: i64,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    #[serde(default = "default_style")]
    pub style: RedactionStyle,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

impl RedactionRegion {
    pub fn range(&self) -> TimeRange {
        TimeRange::new(self.source_start_us, self.source_end_us)
    }

    pub fn is_valid(&self) -> bool {
        if self.source_start_us < 0 || self.source_start_us >= self.source_end_us {
            return false;
        }
        if !self.x.is_finite()
            || !self.y.is_finite()
            || !self.width.is_finite()
            || !self.height.is_finite()
        {
            return false;
        }
        if !(0.0..=1.0).contains(&self.x) || !(0.0..=1.0).contains(&self.y) {
            return false;
        }
        if self.width <= 0.0 || self.height <= 0.0 {
            return false;
        }
        self.x + self.width <= 1.0001 && self.y + self.height <= 1.0001
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RedactionDocument {
    #[serde(default = "default_schema_version")]
    pub schema_version: i32,
    #[serde(default)]
    pub regions: Vec<RedactionRegion>,
}

impl Default for RedactionDocument {
    fn default() -> Self {
        Self {
            schema_version: AppConstants::SCHEMA_VERSION,
            regions: Vec::new(),
        }
    }
}
