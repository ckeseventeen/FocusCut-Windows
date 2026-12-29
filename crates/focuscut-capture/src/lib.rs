pub mod win32_hud;

use focuscut_core::constants::AppConstants;
use focuscut_core::model::{Canvas, ProjectState};
use focuscut_core::package::{ProjectPackage, ProjectPackageError};
use serde::{Deserialize, Serialize};
use std::path::Path;
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CaptureScope {
    FullDisplay { display_id: Option<String> },
    Window { hwnd: isize, title: String },
    Region { x: f64, y: f64, width: f64, height: f64 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureConfig {
    pub scope: CaptureScope,
    pub excluded_hwnds: Vec<isize>,
    pub hide_system_cursor: bool,
    pub capture_system_audio: bool,
    pub capture_camera_id: Option<String>,
    pub capture_microphone_id: Option<String>,
    pub record_keystrokes: bool,
    pub canvas: Canvas,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureDeviceInfo {
    pub id: String,
    pub name: String,
    pub kind: String, // "display" | "window" | "camera" | "microphone" | "system_audio"
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskPreflightResult {
    pub required_bytes: u64,
    pub available_bytes: u64,
    pub is_sufficient: bool,
    pub can_soft_override: bool,
}

pub struct DiskPreflight;

impl DiskPreflight {
    pub fn estimate_bytes(
        minutes: i64,
        include_screen: bool,
        include_mobile: bool,
        include_camera: bool,
        include_mic: bool,
    ) -> u64 {
        let mins = minutes.max(1) as u64;
        let mut per_min = 0u64;
        if include_screen {
            per_min += AppConstants::MAC_SCREEN_BYTES_PER_MINUTE;
        }
        if include_mobile {
            per_min += AppConstants::IOS_SCREEN_BYTES_PER_MINUTE;
        }
        if include_camera {
            per_min += AppConstants::CAMERA_BYTES_PER_MINUTE;
        }
        if include_mic {
            per_min += AppConstants::MICROPHONE_BYTES_PER_MINUTE;
        }
        per_min * mins
    }

    pub fn evaluate(required_bytes: u64, available_bytes: u64) -> DiskPreflightResult {
        DiskPreflightResult {
            required_bytes,
            available_bytes,
            is_sufficient: available_bytes >= required_bytes,
            can_soft_override: available_bytes >= AppConstants::MINIMUM_RECORDING_DISK_BYTES,
        }
    }
}

#[derive(Debug, Error)]
pub enum CaptureError {
    #[error("Windows native capture (WGC + WASAPI + WH_MOUSE_LL) is scheduled for Phase 2")]
    NotImplementedPhase2,
    #[error("package error: {0}")]
    Package(#[from] ProjectPackageError),
}

pub trait CaptureBackend: Send + Sync {
    fn list_devices(&self) -> Result<Vec<CaptureDeviceInfo>, CaptureError>;
    fn start_recording(&self, config: &CaptureConfig, package_dir: &Path) -> Result<(), CaptureError>;
    fn pause_recording(&self) -> Result<(), CaptureError>;
    fn resume_recording(&self) -> Result<(), CaptureError>;
    fn stop_recording(&self) -> Result<(), CaptureError>;
}

pub struct CrashRecovery;

impl CrashRecovery {
    /// Recovers an interrupted `state: recording` package to `ready` (D6).
    pub fn recover_if_needed(
        pkg: &ProjectPackage,
        probed_duration_us: i64,
    ) -> Result<bool, CaptureError> {
        let mut project = pkg.load_project()?;
        if project.state == ProjectState::Ready {
            return Ok(false);
        }
        if project.source_duration_us <= 0 && probed_duration_us > 0 {
            project.source_duration_us = probed_duration_us;
        }
        project.state = ProjectState::Ready;
        pkg.write_json(&project, &pkg.project_json())?;
        Ok(true)
    }
}
