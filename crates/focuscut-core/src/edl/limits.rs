pub struct SchemaLimits;

impl SchemaLimits {
    pub const SCALE_MIN: f64 = 1.0;
    pub const SCALE_MAX: f64 = 4.0;
    pub const TARGET_POINT_MIN: f64 = 0.0;
    pub const TARGET_POINT_MAX: f64 = 1.0;
    pub const ALLOWED_STATUSES: &'static [&'static str] = &["keep", "cut"];
    pub const ALLOWED_LAYOUTS: &'static [&'static str] = &["mac_with_pip", "ios_showcase"];
    pub const ALLOWED_EASINGS: &'static [&'static str] = &["spring"];
}
