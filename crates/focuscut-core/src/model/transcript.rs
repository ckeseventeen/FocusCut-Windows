use crate::constants::AppConstants;
use crate::time::TimeRange;
use serde::{Deserialize, Serialize};

fn default_schema_version() -> i32 {
    AppConstants::SCHEMA_VERSION
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Transcript {
    #[serde(default = "default_schema_version")]
    pub schema_version: i32,
    pub language: String,
    pub model: String,
    pub words: Vec<Word>,
    #[serde(default)]
    pub silences: Vec<Silence>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Word {
    pub text: String,
    pub start_us: i64,
    pub end_us: i64,
    pub confidence: f64,
}

impl Word {
    pub fn range(&self) -> TimeRange {
        TimeRange::new(self.start_us, self.end_us)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Silence {
    pub start_us: i64,
    pub end_us: i64,
}

impl Silence {
    pub fn range(&self) -> TimeRange {
        TimeRange::new(self.start_us, self.end_us)
    }

    pub fn midpoint_us(&self) -> i64 {
        self.start_us + (self.end_us.saturating_sub(self.start_us)) / 2
    }
}
