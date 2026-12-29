use serde::{Deserialize, Serialize};

/// Half-open microsecond time range `[start_us, end_us)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimeRange {
    pub start_us: i64,
    pub end_us: i64,
}

impl TimeRange {
    pub const fn new(start_us: i64, end_us: i64) -> Self {
        Self { start_us, end_us }
    }

    pub const fn is_ordered(&self) -> bool {
        self.start_us < self.end_us
    }

    pub const fn duration_us(&self) -> i64 {
        if self.end_us > self.start_us {
            self.end_us.saturating_sub(self.start_us)
        } else {
            0
        }
    }

    pub const fn contains_us(&self, us: i64) -> bool {
        us >= self.start_us && us < self.end_us
    }

    pub const fn contains_range(&self, other: TimeRange) -> bool {
        other.start_us >= self.start_us && other.end_us <= self.end_us
    }

    pub const fn overlaps(&self, other: TimeRange) -> bool {
        self.start_us < other.end_us && other.start_us < self.end_us
    }

    pub const fn midpoint_us(&self) -> i64 {
        self.start_us + self.duration_us() / 2
    }
}

/// Exact integer frame clock converting between microsecond timestamps and frame indices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FrameClock {
    pub fps: i32,
}

impl FrameClock {
    pub fn new(fps: i32) -> Self {
        Self { fps: fps.max(1) }
    }

    pub fn us_to_frame(&self, us: i64) -> i64 {
        if us <= 0 {
            return 0;
        }
        (us as i128 * self.fps as i128 / 1_000_000) as i64
    }

    pub fn us_to_frame_rounded(&self, us: i64) -> i64 {
        if us <= 0 {
            return 0;
        }
        ((us as i128 * self.fps as i128 + 500_000) / 1_000_000) as i64
    }

    pub fn frame_to_us(&self, frame: i64) -> i64 {
        if frame <= 0 {
            return 0;
        }
        ((frame as i128 * 1_000_000 + (self.fps as i128 / 2)) / self.fps as i128) as i64
    }
}
