use crate::constants::AppConstants;
use crate::time::FrameClock;
use serde::{Deserialize, Serialize};

fn default_schema_version() -> i32 {
    AppConstants::SCHEMA_VERSION
}
fn default_true() -> bool {
    true
}
fn default_one() -> f64 {
    1.0
}
fn default_portrait_corner() -> String {
    "bottom_right".to_string()
}
fn default_portrait_scale() -> f64 {
    AppConstants::PORTRAIT_DEFAULT_SCALE
}
fn default_portrait_shape() -> String {
    "circle".to_string()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    #[serde(default = "default_schema_version")]
    pub schema_version: i32,
    pub created_at: String,
    pub state: ProjectState,
    pub canvas: Canvas,
    pub style: Style,
    pub tracks: Vec<Track>,
    pub source_duration_us: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProjectState {
    Recording,
    Finalizing,
    Ready,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Canvas {
    pub width: u32,
    pub height: u32,
    pub fps: i32,
}

impl Canvas {
    pub fn clock(&self) -> FrameClock {
        FrameClock::new(self.fps)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Style {
    pub wallpaper: String,
    pub padding_px: i32,
    pub corner_radius_px: i32,
    pub portrait_mode: String,
    pub ios_bezel_enabled: bool,
    #[serde(default = "default_true")]
    pub cursor_enabled: bool,
    #[serde(default = "default_true")]
    pub click_effect_enabled: bool,
    #[serde(default)]
    pub keystroke_overlay_enabled: bool,
    #[serde(default = "default_portrait_corner")]
    pub portrait_corner: String,
    #[serde(default = "default_portrait_scale")]
    pub portrait_scale: f64,
    #[serde(default = "default_portrait_shape")]
    pub portrait_shape: String,
    #[serde(default)]
    pub portrait_mirrored: bool,
    #[serde(default = "default_one")]
    pub mic_volume: f64,
    #[serde(default = "default_one")]
    pub system_audio_volume: f64,
    #[serde(default)]
    pub mic_muted: bool,
    #[serde(default)]
    pub system_audio_muted: bool,
    #[serde(default)]
    pub subtitles_burn_enabled: bool,
    #[serde(default = "default_true")]
    pub cursor_idle_fade_enabled: bool,
    #[serde(default = "default_true")]
    pub portrait_shrink_on_zoom: bool,
}

impl Style {
    pub fn new(
        wallpaper: impl Into<String>,
        padding_px: i32,
        corner_radius_px: i32,
        portrait_mode: impl Into<String>,
        ios_bezel_enabled: bool,
    ) -> Self {
        Self {
            wallpaper: wallpaper.into(),
            padding_px,
            corner_radius_px,
            portrait_mode: portrait_mode.into(),
            ios_bezel_enabled,
            cursor_enabled: true,
            click_effect_enabled: true,
            keystroke_overlay_enabled: false,
            portrait_corner: default_portrait_corner(),
            portrait_scale: default_portrait_scale(),
            portrait_shape: default_portrait_shape(),
            portrait_mirrored: false,
            mic_volume: 1.0,
            system_audio_volume: 1.0,
            mic_muted: false,
            system_audio_muted: false,
            subtitles_burn_enabled: false,
            cursor_idle_fade_enabled: true,
            portrait_shrink_on_zoom: true,
        }
    }
}

/// On disk, primary desktop screen remains `"mac_screen"` for 100% `.focuscut` v1 interop with macOS.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TrackType {
    #[serde(rename = "mac_screen")]
    MacScreen,
    #[serde(rename = "ios_screen")]
    IosScreen,
    #[serde(rename = "camera")]
    Camera,
    #[serde(rename = "microphone")]
    Microphone,
    #[serde(rename = "system_audio")]
    SystemAudio,
}

impl TrackType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::MacScreen => "mac_screen",
            Self::IosScreen => "ios_screen",
            Self::Camera => "camera",
            Self::Microphone => "microphone",
            Self::SystemAudio => "system_audio",
        }
    }

    pub fn display_label(&self) -> &'static str {
        match self {
            Self::MacScreen => "桌面屏幕",
            Self::IosScreen => "手机 / 平板画面",
            Self::Camera => "摄像头",
            Self::Microphone => "麦克风",
            Self::SystemAudio => "系统音频",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub id: String,
    #[serde(rename = "type")]
    pub track_type: TrackType,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    pub file: String,
    pub start_offset_us: i64,
}
