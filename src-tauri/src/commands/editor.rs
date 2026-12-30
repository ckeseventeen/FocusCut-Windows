use crate::state::AppState;
use base64::Engine;
use focuscut_core::constants::AppConstants;
use focuscut_core::edl::TimelineEditor;
use focuscut_core::llm::{RoughCutAction, RoughCutApplier, RoughCutSuggestion};
use focuscut_core::model::{
    Layout, MouseEvent, PrompterMode, RedactionRegion, ScriptDocument, SegmentStatus, Style,
    Timeline, Transcript,
};
use focuscut_core::package::{ProjectPackage, TimelineSnapshotStore};
use focuscut_core::subtitles::{SubtitleCleanupOptions, SubtitleCue, SubtitleGenerator};
use focuscut_core::zoom::{PortraitAvoidance, ZoomClusterer};
use focuscut_media::audit_render::{decode_screen_frame, decode_track_frame};
use focuscut_media::compositor::active_layout_at;
use focuscut_media::import::{ImportRole, MediaImporter};
use focuscut_media::{CompositorResources, FfmpegTools, FrameCompositor};
use image::codecs::jpeg::JpegEncoder;
use serde::Serialize;
use std::path::PathBuf;
use tauri::State;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorStatePayload {
    pub project_path: String,
    pub project_title: String,
    pub project: focuscut_core::model::Project,
    pub timeline: Timeline,
    pub timeline_duration_us: i64,
    pub transcript: Option<Transcript>,
    pub mouse_events: Vec<MouseEvent>,
    pub script: Option<ScriptDocument>,
    pub redactions: Vec<RedactionRegion>,
    pub subtitle_cues: Vec<SubtitleCue>,
    pub can_undo: bool,
    pub can_redo: bool,
    pub message: Option<String>,
}

pub fn build_editor_state(
    pkg: &ProjectPackage,
    store: &TimelineSnapshotStore,
    message: Option<String>,
) -> Result<EditorStatePayload, String> {
    let project = pkg.load_project().map_err(|e| e.to_string())?;
    let timeline = load_timeline(pkg, project.source_duration_us)?;
    let transcript = pkg.load_transcript().ok();
    let mouse_events = pkg.load_mouse_events().unwrap_or_default();
    let script = pkg.load_script().ok().flatten();
    let redactions = pkg.load_redactions().unwrap_or_default();
    let subtitle_cues = transcript
        .as_ref()
        .map(|tr| SubtitleGenerator::generate(tr, &timeline, &SubtitleCleanupOptions::default()).0)
        .unwrap_or_default();
    let title = pkg
        .root
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "FocusCut".into());
    Ok(EditorStatePayload {
        project_path: pkg.root.display().to_string(),
        project_title: title,
        timeline_duration_us: timeline.timeline_duration_us(),
        project,
        timeline,
        transcript,
        mouse_events,
        script,
        redactions,
        subtitle_cues,
        can_undo: store.can_undo(),
        can_redo: store.can_redo(),
        message,
    })
}

pub fn load_timeline(pkg: &ProjectPackage, source_duration_us: i64) -> Result<Timeline, String> {
    pkg.load_timeline_or_default(source_duration_us)
        .map_err(|e| format!("failed to load data/timeline.json: {e}"))
}

#[tauri::command]
pub fn get_editor_state(state: State<'_, AppState>) -> Result<EditorStatePayload, String> {
    let pkg = state.current_package()?;
    let store = state.current_store()?;
    build_editor_state(&pkg, &store, None)
}

#[tauri::command]
pub fn update_style(style: Style, state: State<'_, AppState>) -> Result<EditorStatePayload, String> {
    let pkg = state.current_package()?;
    let store = state.current_store()?;
    let mut project = pkg.load_project().map_err(|e| e.to_string())?;
    project.style = style;
    pkg.write_json(&project, &pkg.project_json()).map_err(|e| e.to_string())?;
    build_editor_state(&pkg, &store, None)
}

#[tauri::command]
pub fn toggle_word_cut(word_index: usize, state: State<'_, AppState>) -> Result<EditorStatePayload, String> {
    let pkg = state.current_package()?;
    let store = state.current_store()?;
    let project = pkg.load_project().map_err(|e| e.to_string())?;
    let tr = pkg.load_transcript().map_err(|e| e.to_string())?;
    let Some(word) = tr.words.get(word_index) else {
        return Err(format!("word index {word_index} out of bounds"));
    };
    let mid = word.start_us + (word.end_us - word.start_us) / 2;
    let base = load_timeline(&pkg, project.source_duration_us)?;
    let already_cut = base
        .segments
        .iter()
        .any(|s| s.status == SegmentStatus::Cut && s.range().contains_us(mid));

    let next_tl = if already_cut {
        TimelineEditor::restore_word_range(
            &base,
            word.start_us,
            word.end_us,
            project.source_duration_us,
            Layout::MacWithPip,
        )
    } else {
        let sug = RoughCutSuggestion {
            actions: vec![RoughCutAction::CutWordRange {
                start_index: word_index,
                end_index: word_index,
                reason: format!("手动删除「{}」", word.text),
            }],
            summary: "manual word cut".into(),
        };
        RoughCutApplier::apply(&sug, &tr, &base, project.source_duration_us, Layout::MacWithPip)
            .map_err(|e| e.to_string())?
            .0
    };
    store.commit(&next_tl, project.source_duration_us).map_err(|e| e.to_string())?;
    build_editor_state(&pkg, &store, None)
}

#[tauri::command]
pub fn add_or_update_zoom(
    id: Option<String>,
    source_start_us: i64,
    source_end_us: i64,
    target_x: f64,
    target_y: f64,
    scale: f64,
    state: State<'_, AppState>,
) -> Result<EditorStatePayload, String> {
    let pkg = state.current_package()?;
    let store = state.current_store()?;
    let project = pkg.load_project().map_err(|e| e.to_string())?;
    let base = load_timeline(&pkg, project.source_duration_us)?;
    let next = TimelineEditor::upsert_zoom(
        &base,
        project.source_duration_us,
        id,
        source_start_us,
        source_end_us,
        target_x,
        target_y,
        scale,
    )?;
    store.commit(&next, project.source_duration_us).map_err(|e| e.to_string())?;
    build_editor_state(&pkg, &store, None)
}

#[tauri::command]
pub fn adjust_zoom_scale(id: String, delta: f64, state: State<'_, AppState>) -> Result<EditorStatePayload, String> {
    let pkg = state.current_package()?;
    let store = state.current_store()?;
    let project = pkg.load_project().map_err(|e| e.to_string())?;
    let mut tl = load_timeline(&pkg, project.source_duration_us)?;
    let mut msg = None;
    if let Some(idx) = tl.zooms.iter().position(|z| z.id == id) {
        let next = ((tl.zooms[idx].scale + delta) * 10.0).round() / 10.0;
        if next < AppConstants::ZOOM_MANUAL_MIN_SCALE {
            tl.zooms.remove(idx);
            msg = Some("已缩回 1.0× 并移除该缩放块".into());
        } else {
            tl.zooms[idx].scale = next.min(AppConstants::ZOOM_MAX_SCALE);
        }
    }
    store.commit(&tl, project.source_duration_us).map_err(|e| e.to_string())?;
    build_editor_state(&pkg, &store, msg)
}

#[tauri::command]
pub fn delete_zoom(id: String, state: State<'_, AppState>) -> Result<EditorStatePayload, String> {
    let pkg = state.current_package()?;
    let store = state.current_store()?;
    let project = pkg.load_project().map_err(|e| e.to_string())?;
    let mut tl = load_timeline(&pkg, project.source_duration_us)?;
    tl.zooms.retain(|z| z.id != id);
    store.commit(&tl, project.source_duration_us).map_err(|e| e.to_string())?;
    build_editor_state(&pkg, &store, None)
}

#[tauri::command]
pub async fn recluster_zooms(state: State<'_, AppState>) -> Result<EditorStatePayload, String> {
    let pkg = state.current_package()?;
    let store = state.current_store()?;
    tauri::async_runtime::spawn_blocking(move || {
        let project = pkg.load_project().map_err(|e| e.to_string())?;
        let events = pkg.load_mouse_events().unwrap_or_default();
        let mut tl = load_timeline(&pkg, project.source_duration_us)?;
        let keeps: Vec<_> = tl
            .segments
            .iter()
            .filter(|s| s.status == SegmentStatus::Keep)
            .map(|s| s.range())
            .collect();
        let av = PortraitAvoidance::from_style(&project.style);
        tl.zooms = ZoomClusterer::generate_zooms(
            &events,
            project.source_duration_us,
            Some(&keeps),
            AppConstants::ZOOM_DEFAULT_SCALE,
            av.as_ref(),
            true,
            AppConstants::ZOOM_MIN_EFFECTIVE_DURATION_US,
        );
        let count = tl.zooms.len();
        store.commit(&tl, project.source_duration_us).map_err(|e| e.to_string())?;
        build_editor_state(&pkg, &store, Some(format!("已智能聚类生成 {count} 个缩放区间（含人像避让）")))
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
pub fn update_redactions(regions: Vec<RedactionRegion>, state: State<'_, AppState>) -> Result<EditorStatePayload, String> {
    let pkg = state.current_package()?;
    let store = state.current_store()?;
    pkg.save_redactions(regions).map_err(|e| e.to_string())?;
    build_editor_state(&pkg, &store, Some("已更新隐私打码区域".into()))
}

#[tauri::command]
pub fn save_script(markdown: String, state: State<'_, AppState>) -> Result<EditorStatePayload, String> {
    let pkg = state.current_package()?;
    let store = state.current_store()?;
    let title = pkg
        .root
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "录制脚本".into());
    let doc = ScriptDocument::parse(&markdown, &title, PrompterMode::Script);
    pkg.save_script(&doc).map_err(|e| e.to_string())?;
    build_editor_state(
        &pkg,
        &store,
        Some(format!(
            "脚本已保存：{} 句 · {} 个术语",
            doc.sentences.len(),
            doc.technical_vocabulary().len()
        )),
    )
}

#[tauri::command]
pub fn undo_timeline(state: State<'_, AppState>) -> Result<EditorStatePayload, String> {
    let pkg = state.current_package()?;
    let store = state.current_store()?;
    store.undo().map_err(|e| e.to_string())?;
    build_editor_state(&pkg, &store, Some("已撤销".into()))
}

#[tauri::command]
pub fn redo_timeline(state: State<'_, AppState>) -> Result<EditorStatePayload, String> {
    let pkg = state.current_package()?;
    let store = state.current_store()?;
    store.redo().map_err(|e| e.to_string())?;
    build_editor_state(&pkg, &store, Some("已重做".into()))
}

#[tauri::command]
pub async fn attach_track(
    source_path: String,
    role: String,
    state: State<'_, AppState>,
) -> Result<EditorStatePayload, String> {
    let pkg = state.current_package()?;
    let store = state.current_store()?;
    let custom_ff = state.current_settings().ffmpeg_path.map(PathBuf::from);
    tauri::async_runtime::spawn_blocking(move || {
        let parsed = ImportRole::parse(&role).ok_or_else(|| format!("unknown track role: {role}"))?;
        let tools = FfmpegTools::locate(custom_ff.as_deref()).ok();
        MediaImporter::attach_media(&pkg, &PathBuf::from(source_path), parsed, tools.as_ref())
            .map_err(|e| e.to_string())?;
        build_editor_state(&pkg, &store, Some("已补充素材轨道".into()))
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
pub async fn render_preview_frame(
    source_us: i64,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let pkg = state.current_package()?;
    let custom_ff = state.current_settings().ffmpeg_path.map(PathBuf::from);
    tauri::async_runtime::spawn_blocking(move || {
        let project = pkg.load_project().map_err(|e| e.to_string())?;
        let timeline = load_timeline(&pkg, project.source_duration_us)?;
        let events = pkg.load_mouse_events().unwrap_or_default();
        let redactions = pkg.load_redactions().unwrap_or_default();
        let cues = if project.style.subtitles_burn_enabled && pkg.transcript_json().exists() {
            pkg.load_transcript()
                .ok()
                .map(|tr| SubtitleGenerator::generate(&tr, &timeline, &SubtitleCleanupOptions::default()).0)
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let tools = FfmpegTools::locate(custom_ff.as_deref()).ok();
        let (w, h) = (640u32, 360u32);
        let is_ios = active_layout_at(source_us, &timeline) == Layout::IosShowcase;
        let src_frame = decode_screen_frame(&pkg, &project, is_ios, source_us, w, h, tools.as_ref());
        let cam_frame = if project.style.portrait_mode != "off" {
            let pip_h = ((h as f64 * project.style.portrait_scale).round() as u32).clamp(32, h / 2);
            let pip_w = if project.style.portrait_shape == "circle" {
                pip_h
            } else {
                (pip_h * 4 / 3).min(w / 2)
            };
            decode_track_frame(&pkg, &project, focuscut_core::model::TrackType::Camera, source_us, pip_w, pip_h, tools.as_ref())
        } else {
            None
        };
        let res = CompositorResources::build(&events, &pkg.root, &project.style);
        let frame = FrameCompositor::render_frame(
            w, h, source_us, &project.style, &timeline, src_frame.as_ref(), cam_frame.as_ref(),
            &events, &redactions, SubtitleGenerator::active_cue(source_us, &cues), &res, false,
        );
        let mut jpeg = Vec::new();
        let rgb = image::DynamicImage::ImageRgba8(frame).into_rgb8();
        let mut enc = JpegEncoder::new_with_quality(&mut jpeg, 82);
        enc.encode(rgb.as_raw(), w, h, image::ExtendedColorType::Rgb8)
            .map_err(|e| e.to_string())?;
        Ok(format!(
            "data:image/jpeg;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(jpeg)
        ))
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}
