use crate::commands::editor::{build_editor_state, EditorStatePayload};
use crate::state::AppState;
use focuscut_capture::CrashRecovery;
use focuscut_core::audio::SampleGenerator;
use focuscut_core::package::{MediaIntegrity, ProjectPackage};
use focuscut_media::import::{unique_project_dir, MediaImporter};
use focuscut_media::FfmpegTools;
use serde::Serialize;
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

#[tauri::command]
pub fn list_projects(state: State<'_, AppState>) -> Result<Vec<ProjectSummary>, String> {
    let ws = state.workspace_path();
    let _ = fs::create_dir_all(&ws);
    let mut out = Vec::new();
    let entries = fs::read_dir(&ws).map_err(|e| format!("failed to read workspace: {e}"))?;
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_dir() || p.extension().and_then(|s| s.to_str()) != Some("focuscut") {
            continue;
        }
        let pkg = ProjectPackage::new(&p);
        let Ok(proj) = pkg.load_project() else {
            continue;
        };
        let integrity_ok = if MediaIntegrity::manifest_path(&pkg).exists() {
            MediaIntegrity::verify(&pkg).is_ok()
        } else {
            true
        };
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
pub fn create_sample_project(state: State<'_, AppState>) -> Result<ProjectSummary, String> {
    let ws = state.workspace_path();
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
}

#[tauri::command]
pub fn import_media_project(source_path: String, state: State<'_, AppState>) -> Result<EditorStatePayload, String> {
    let src = PathBuf::from(&source_path);
    let stem = src
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Imported".into());
    let dest = unique_project_dir(&state.workspace_path(), &stem);
    let custom_ff = state.current_settings().ffmpeg_path.map(PathBuf::from);
    let tools = FfmpegTools::locate(custom_ff.as_deref()).ok();
    MediaImporter::create_project_from_file(&src, &dest, tools.as_ref()).map_err(|e| e.to_string())?;
    let pkg = ProjectPackage::new(&dest);
    let store = state.set_active_package(pkg.clone());
    build_editor_state(&pkg, &store, None)
}

#[tauri::command]
pub fn open_project(project_path: String, state: State<'_, AppState>) -> Result<EditorStatePayload, String> {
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
    let store = state.set_active_package(pkg.clone());
    build_editor_state(&pkg, &store, warning)
}

#[tauri::command]
pub fn delete_project(project_path: String, state: State<'_, AppState>) -> Result<(), String> {
    let target = Path::new(&project_path);
    if target.extension().and_then(|s| s.to_str()) != Some("focuscut") {
        return Err("refusing to delete non-.focuscut directory".into());
    }
    if target.exists() {
        fs::remove_dir_all(target).map_err(|e| format!("failed to delete project: {e}"))?;
    }
    state.clear_active_if_matches(target);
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
