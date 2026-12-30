use crate::commands::editor::{build_editor_state, EditorStatePayload};
use crate::state::AppState;
use focuscut_capture::CrashRecovery;
use focuscut_core::audio::SampleGenerator;
use focuscut_core::package::{MediaIntegrity, ProjectPackage};
use focuscut_media::import::{unique_project_dir, MediaImporter};
use focuscut_media::FfmpegTools;
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use tauri::State;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSummary {
    pub path: String,
    pub name: String,
    pub created_at: String,
    pub state: String,
    pub source_duration_us: i64,
    pub track_count: usize,
    pub width: u32,
    pub height: u32,
    pub fps: i32,
    pub integrity_ok: bool,
}

/// Lightweight manifest check for workspace listing: avoids full multi-GB SHA-256 reads on load.
/// Full cryptographic verification runs inside `open_project` and `run_audit`.
pub fn quick_integrity_check(pkg: &ProjectPackage) -> bool {
    let manifest = MediaIntegrity::manifest_path(pkg);
    if !manifest.exists() {
        return true;
    }
    let Ok(bytes) = fs::read(&manifest) else {
        return false;
    };
    let Ok(expected) = serde_json::from_slice::<BTreeMap<String, String>>(&bytes) else {
        return false;
    };
    for rel in expected.keys() {
        if !rel.starts_with("media/") || rel.contains("..") || rel.contains('\\') || rel.starts_with('/') {
            return false;
        }
        if !pkg.root.join(rel).is_file() {
            return false;
        }
    }
    true
}

#[tauri::command]
pub async fn list_projects(state: State<'_, AppState>) -> Result<Vec<ProjectSummary>, String> {
    let ws = state.workspace_path();
    tauri::async_runtime::spawn_blocking(move || scan_workspace_projects(&ws))
        .await
        .map_err(|e| format!("task join error: {e}"))?
}

pub fn scan_workspace_projects(ws: &Path) -> Result<Vec<ProjectSummary>, String> {
    let _ = fs::create_dir_all(ws);
    let mut out = Vec::new();
    let entries = fs::read_dir(ws).map_err(|e| format!("failed to read workspace: {e}"))?;
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_dir() || p.extension().and_then(|s| s.to_str()) != Some("focuscut") {
            continue;
        }
        let pkg = ProjectPackage::new(&p);
        let Ok(proj) = pkg.load_project() else {
            continue;
        };
        let integrity_ok = quick_integrity_check(&pkg);
        let name = p
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Project".into());
        let state_str = serde_json::to_value(proj.state)
            .ok()
            .and_then(|v| v.as_str().map(ToString::to_string))
            .unwrap_or_else(|| "ready".into());
        out.push(ProjectSummary {
            path: p.display().to_string(),
            name,
            created_at: proj.created_at,
            state: state_str,
            source_duration_us: proj.source_duration_us,
            track_count: proj.tracks.len(),
            width: proj.canvas.width,
            height: proj.canvas.height,
            fps: proj.canvas.fps,
            integrity_ok,
        });
    }
    out.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    Ok(out)
}

#[tauri::command]
pub async fn create_sample_project(state: State<'_, AppState>) -> Result<ProjectSummary, String> {
    let ws = state.workspace_path();
    tauri::async_runtime::spawn_blocking(move || {
        let dir = unique_project_dir(&ws, "Demo_Sample");
        SampleGenerator::generate(&dir).map_err(|e| e.to_string())?;
        let pkg = ProjectPackage::new(&dir);
        MediaIntegrity::record_checksums(&pkg).map_err(|e| e.to_string())?;
        let proj = pkg.load_project().map_err(|e| e.to_string())?;
        Ok(ProjectSummary {
            path: dir.display().to_string(),
            name: dir.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
            created_at: proj.created_at,
            state: "ready".into(),
            source_duration_us: proj.source_duration_us,
            track_count: proj.tracks.len(),
            width: proj.canvas.width,
            height: proj.canvas.height,
            fps: proj.canvas.fps,
            integrity_ok: true,
        })
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
pub async fn import_media_project(
    source_path: String,
    state: State<'_, AppState>,
) -> Result<EditorStatePayload, String> {
    let ws = state.workspace_path();
    let custom_ff = state.current_settings().ffmpeg_path.map(PathBuf::from);
    let dest = tauri::async_runtime::spawn_blocking(move || {
        let src = PathBuf::from(&source_path);
        let stem = src
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Imported".into());
        let dest = unique_project_dir(&ws, &stem);
        let tools = FfmpegTools::locate(custom_ff.as_deref()).ok();
        MediaImporter::create_project_from_file(&src, &dest, tools.as_ref())
            .map_err(|e| e.to_string())?;
        Ok::<PathBuf, String>(dest)
    })
    .await
    .map_err(|e| format!("task join error: {e}"))??;
    let pkg = ProjectPackage::new(&dest);
    let store = state.set_active_package(pkg.clone());
    tauri::async_runtime::spawn_blocking(move || build_editor_state(&pkg, &store, None))
        .await
        .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
pub async fn open_project(
    project_path: String,
    state: State<'_, AppState>,
) -> Result<EditorStatePayload, String> {
    let (pkg, warning) = tauri::async_runtime::spawn_blocking(move || {
        let pkg = ProjectPackage::new(&project_path);
        if !pkg.project_json().exists() {
            return Err("invalid .focuscut package: missing project.json".into());
        }
        let proj_pre = pkg.load_project().map_err(|e| e.to_string())?;
        let mut warning: Option<String> = None;
        if proj_pre.state != focuscut_core::model::ProjectState::Ready {
            let _ = CrashRecovery::recover_if_needed(&pkg, proj_pre.source_duration_us);
            warning = Some("已从异常中断的录制状态恢复工程".into());
        }
        let proj = pkg.load_project().map_err(|e| e.to_string())?;
        if proj.source_duration_us <= 0 {
            return Err("工程时长为 0，可能已损坏".into());
        }
        if MediaIntegrity::manifest_path(&pkg).exists() {
            if let Err(err) = MediaIntegrity::verify(&pkg) {
                warning = Some(format!("原始素材完整性告警：{err}"));
            }
        }
        Ok::<(ProjectPackage, Option<String>), String>((pkg, warning))
    })
    .await
    .map_err(|e| format!("task join error: {e}"))??;

    let store = state.set_active_package(pkg.clone());
    tauri::async_runtime::spawn_blocking(move || build_editor_state(&pkg, &store, warning))
        .await
        .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
pub async fn delete_project(project_path: String, state: State<'_, AppState>) -> Result<(), String> {
    let target = PathBuf::from(&project_path);
    if target.extension().and_then(|s| s.to_str()) != Some("focuscut") {
        return Err("refusing to delete non-.focuscut directory".into());
    }
    let target_clone = target.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if target_clone.exists() {
            fs::remove_dir_all(&target_clone)
                .map_err(|e| format!("failed to delete project: {e}"))?;
        }
        Ok::<(), String>(())
    })
    .await
    .map_err(|e| format!("task join error: {e}"))??;
    state.clear_active_if_matches(&target);
    Ok(())
}

#[tauri::command]
pub fn reveal_in_explorer(path: String) -> Result<(), String> {
    let p = Path::new(&path);
    if !p.exists() {
        return Err("path does not exist".into());
    }
    #[cfg(windows)]
    {
        std::process::Command::new("explorer.exe")
            .arg(p)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(p)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(p)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}
