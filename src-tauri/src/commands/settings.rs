use crate::state::{AppSettings, AppState};
use focuscut_media::{FfmpegTools, SecretStore};
use serde::Serialize;
use std::path::PathBuf;
use tauri::State;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvironmentStatus {
    pub os: String,
    pub ffmpeg_available: bool,
    pub ffmpeg_version: Option<String>,
    pub h264_encoder: Option<String>,
    pub capture_phase_status: String,
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> AppSettings {
    state.current_settings()
}

#[tauri::command]
pub fn update_settings(settings: AppSettings, state: State<'_, AppState>) -> Result<AppSettings, String> {
    state.save_settings(settings.clone())?;
    Ok(settings)
}

#[tauri::command]
pub fn save_llm_api_key(api_key: String) -> Result<(), String> {
    if api_key.trim().is_empty() {
        return Err("API key must not be empty".into());
    }
    SecretStore::save("default", api_key.trim()).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn has_llm_api_key() -> bool {
    SecretStore::load("default")
        .ok()
        .flatten()
        .is_some_and(|k| !k.trim().is_empty())
}

#[tauri::command]
pub fn delete_llm_api_key() -> Result<(), String> {
    SecretStore::delete("default").map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn check_environment(state: State<'_, AppState>) -> Result<EnvironmentStatus, String> {
    let custom_ff = state.current_settings().ffmpeg_path.map(PathBuf::from);
    tauri::async_runtime::spawn_blocking(move || match FfmpegTools::locate(custom_ff.as_deref()) {
        Ok(tools) => EnvironmentStatus {
            os: std::env::consts::OS.into(),
            ffmpeg_available: true,
            ffmpeg_version: tools.version_line().ok(),
            h264_encoder: Some(tools.detect_h264_encoder()),
            capture_phase_status: "Phase 2 (WGC + WASAPI + WH_MOUSE_LL + WDA_EXCLUDEFROMCAPTURE)".into(),
        },
        Err(_) => EnvironmentStatus {
            os: std::env::consts::OS.into(),
            ffmpeg_available: false,
            ffmpeg_version: None,
            h264_encoder: None,
            capture_phase_status: "Phase 2 (WGC + WASAPI + WH_MOUSE_LL + WDA_EXCLUDEFROMCAPTURE)".into(),
        },
    })
    .await
    .map_err(|e| format!("task join error: {e}"))
}

#[tauri::command]
pub fn set_exclude_from_capture(window: tauri::WebviewWindow, excluded: bool) -> Result<(), String> {
    // Wired directly to Win32 `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)` for Phase 2 HUD window.
    #[cfg(windows)]
    {
        let hwnd = window.hwnd().map_err(|e| e.to_string())?.0 as isize;
        focuscut_capture::win32_hud::set_window_exclude_from_capture(hwnd, excluded)
    }
    #[cfg(not(windows))]
    {
        let _ = (window, excluded);
        Ok(())
    }
}
