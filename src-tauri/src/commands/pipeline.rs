use crate::commands::editor::{build_editor_state, load_timeline, EditorStatePayload};
use crate::state::AppState;
use focuscut_core::agent::{ProjectAuditReport, ProjectAuditor};
use focuscut_core::audio::{AutoSilenceCutter, IdleGapDetector, SilenceDetector};
use focuscut_core::constants::AppConstants;
use focuscut_core::llm::{RoughCutApplier, ScriptAlignedRoughCut};
use focuscut_core::model::{Layout, TrackType, Transcript};
use focuscut_core::subtitles::{
    ChapterGenerator, FillerWordDetector, SubtitleCleanupOptions, SubtitleCue, SubtitleGenerator,
    VideoChapter,
};
use focuscut_media::{
    ExportFormat, ExportMeasurement, ExportOptions, ExportService, FfmpegTools,
    RoughCutRequestOptions,
};
use std::path::PathBuf;
use tauri::State;

#[tauri::command]
pub async fn run_silence_cut(state: State<'_, AppState>) -> Result<EditorStatePayload, String> {
    let pkg = state.current_package()?;
    let store = state.current_store()?;
    tauri::async_runtime::spawn_blocking(move || {
        let project = pkg.load_project().map_err(|e| e.to_string())?;
        let base = load_timeline(&pkg, project.source_duration_us)?;
        let tr = pkg.load_transcript().ok();
        let silences = if let Some(s) = tr.as_ref().map(|t| &t.silences).filter(|s| !s.is_empty()) {
            s.clone()
        } else if let Some(mic) = project
            .tracks
            .iter()
            .find(|t| t.track_type == TrackType::Microphone && t.file.to_ascii_lowercase().ends_with(".wav"))
        {
            pkg.load_wave(mic)
                .map(|w| SilenceDetector::detect_default(&w))
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let words = tr.as_ref().map(|t| t.words.as_slice()).unwrap_or(&[]);
        let next_tl = AutoSilenceCutter::apply_to_timeline(
            &base,
            project.source_duration_us,
            &silences,
            words,
            AppConstants::AUTO_CUT_MIN_SILENCE_US,
            AppConstants::BREATH_DEFAULT_US,
            Layout::MacWithPip,
        );
        store.commit(&next_tl, project.source_duration_us).map_err(|e| e.to_string())?;
        build_editor_state(&pkg, &store, Some("已完成本地离线去静音（保留已有剪辑与缩放）".into()))
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
pub async fn run_filler_cut(state: State<'_, AppState>) -> Result<EditorStatePayload, String> {
    let pkg = state.current_package()?;
    let store = state.current_store()?;
    tauri::async_runtime::spawn_blocking(move || {
        let project = pkg.load_project().map_err(|e| e.to_string())?;
        let tr = pkg.load_transcript().map_err(|_| "当前工程暂无逐字稿（transcript.json）".to_string())?;
        let events = pkg.load_mouse_events().unwrap_or_default();
        let base = load_timeline(&pkg, project.source_duration_us)?;
        let sug = FillerWordDetector::build_rough_cut_suggestion(&tr, &events, false, true);
        if sug.actions.is_empty() {
            return build_editor_state(&pkg, &store, Some(sug.summary));
        }
        let (next_tl, _) =
            RoughCutApplier::apply(&sug, &tr, &base, project.source_duration_us, Layout::MacWithPip)
                .map_err(|e| e.to_string())?;
        store.commit(&next_tl, project.source_duration_us).map_err(|e| e.to_string())?;
        build_editor_state(&pkg, &store, Some(sug.summary))
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
pub async fn run_script_rough_cut(state: State<'_, AppState>) -> Result<EditorStatePayload, String> {
    let pkg = state.current_package()?;
    let store = state.current_store()?;
    tauri::async_runtime::spawn_blocking(move || {
        let project = pkg.load_project().map_err(|e| e.to_string())?;
        let tr = pkg.load_transcript().map_err(|_| "当前工程暂无逐字稿（transcript.json）".to_string())?;
        let script = pkg
            .load_script()
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "请先在「脚本」编辑器里保存提词脚本".to_string())?;
        let tel = pkg.load_prompter_telemetry().ok().flatten();
        let sug = ScriptAlignedRoughCut::analyze(&tr, &script, tel.as_ref());
        if sug.actions.is_empty() {
            return build_editor_state(&pkg, &store, Some(sug.summary));
        }
        let base = load_timeline(&pkg, project.source_duration_us)?;
        let (next_tl, next_tr) =
            RoughCutApplier::apply(&sug, &tr, &base, project.source_duration_us, Layout::MacWithPip)
                .map_err(|e| e.to_string())?;
        store
            .commit_with_transcript(&next_tl, Some(&next_tr), project.source_duration_us)
            .map_err(|e| e.to_string())?;
        build_editor_state(&pkg, &store, Some(sug.summary))
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
pub async fn run_idle_gap_cut(state: State<'_, AppState>) -> Result<EditorStatePayload, String> {
    let pkg = state.current_package()?;
    let store = state.current_store()?;
    tauri::async_runtime::spawn_blocking(move || {
        let project = pkg.load_project().map_err(|e| e.to_string())?;
        let base = load_timeline(&pkg, project.source_duration_us)?;
        let events = pkg.load_mouse_events().unwrap_or_default();
        let tr = pkg.load_transcript().ok();
        let words = tr.as_ref().map(|t| t.words.as_slice()).unwrap_or(&[]);
        let silences = tr.as_ref().map(|t| t.silences.as_slice()).unwrap_or(&[]);
        let (next_tl, gaps) = IdleGapDetector::build_timeline(
            project.source_duration_us,
            &base,
            &events,
            words,
            silences,
            AppConstants::IDLE_GAP_MIN_DURATION_US,
            AppConstants::IDLE_GAP_KEEP_PADDING_US,
            Layout::MacWithPip,
        );
        if gaps.is_empty() {
            return build_editor_state(&pkg, &store, Some("未检测到可收紧的无操作空档".into()));
        }
        store.commit(&next_tl, project.source_duration_us).map_err(|e| e.to_string())?;
        build_editor_state(&pkg, &store, Some(format!("已收紧 {} 处无操作空档", gaps.len())))
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
pub async fn run_llm_rough_cut(state: State<'_, AppState>) -> Result<EditorStatePayload, String> {
    let pkg = state.current_package()?;
    let store = state.current_store()?;
    let project = pkg.load_project().map_err(|e| e.to_string())?;
    let tr = pkg.load_transcript().map_err(|_| "当前工程暂无逐字稿（transcript.json）".to_string())?;
    let base = load_timeline(&pkg, project.source_duration_us)?;
    let settings = state.current_settings();
    let opts = RoughCutRequestOptions {
        endpoint: settings.llm_endpoint,
        model: settings.llm_model,
        account: "default".into(),
    };
    let script = pkg.load_script().ok().flatten();
    let tel = pkg.load_prompter_telemetry().ok().flatten();
    let (sug, next_tl, next_tr) = state
        .llm_client
        .suggest_and_apply_rough_cut(
            &tr,
            &base,
            project.source_duration_us,
            script.as_ref(),
            tel.as_ref(),
            &opts,
            Layout::MacWithPip,
        )
        .await
        .map_err(|e| e.to_string())?;

    // Guard against user closing or switching projects while the HTTP call was in flight.
    if !state.current_package().is_ok_and(|cur| cur.root == pkg.root) {
        return Err("工程已在请求期间切换，已取消写入 AI 粗剪结果".into());
    }
    store
        .commit_with_transcript(&next_tl, Some(&next_tr), project.source_duration_us)
        .map_err(|e| e.to_string())?;
    build_editor_state(&pkg, &store, Some(sug.summary))
}

#[tauri::command]
pub async fn run_audit(state: State<'_, AppState>) -> Result<ProjectAuditReport, String> {
    let pkg = state.current_package()?;
    tauri::async_runtime::spawn_blocking(move || ProjectAuditor::audit(&pkg).map_err(|e| e.to_string()))
        .await
        .map_err(|e| format!("task join error: {e}"))?
}

#[tauri::command]
pub fn get_subtitles(clean: bool, state: State<'_, AppState>) -> Result<Vec<SubtitleCue>, String> {
    let pkg = state.current_package()?;
    let project = pkg.load_project().map_err(|e| e.to_string())?;
    let tl = load_timeline(&pkg, project.source_duration_us)?;
    let tr = pkg.load_transcript().unwrap_or(Transcript {
        schema_version: AppConstants::SCHEMA_VERSION,
        language: "zh".into(),
        model: "none".into(),
        words: Vec::new(),
        silences: Vec::new(),
    });
    let opts = SubtitleCleanupOptions {
        strip_certain_fillers: clean,
        dedupe_stutter_repeats: clean,
        ..SubtitleCleanupOptions::default()
    };
    Ok(SubtitleGenerator::generate(&tr, &tl, &opts).0)
}

#[tauri::command]
pub fn get_chapters(state: State<'_, AppState>) -> Result<Vec<VideoChapter>, String> {
    let pkg = state.current_package()?;
    let project = pkg.load_project().map_err(|e| e.to_string())?;
    let tl = load_timeline(&pkg, project.source_duration_us)?;
    let tr = pkg.load_transcript().ok();
    let script = pkg.load_script().ok().flatten();
    let tel = pkg.load_prompter_telemetry().ok().flatten();
    Ok(ChapterGenerator::generate_default(&tl, tr.as_ref(), script.as_ref(), tel.as_ref()))
}

#[tauri::command]
pub async fn export_project(
    format: String,
    preset: String,
    output_path: String,
    normalize_loudness: bool,
    state: State<'_, AppState>,
) -> Result<ExportMeasurement, String> {
    let pkg = state.current_package()?;
    let custom_ff = state.current_settings().ffmpeg_path.map(PathBuf::from);
    tauri::async_runtime::spawn_blocking(move || {
        let fmt = match format.to_lowercase().as_str() {
            "mp4" => ExportFormat::Mp4,
            "gif" => ExportFormat::Gif,
            "fcpxml" => ExportFormat::Fcpxml,
            "srt" => ExportFormat::Srt,
            other => return Err(format!("unsupported export format: {other}")),
        };
        let tools = FfmpegTools::locate(custom_ff.as_deref()).ok();
        let opts = ExportOptions {
            format: fmt,
            preset,
            output_path: PathBuf::from(output_path),
            normalize_loudness,
            fps_override: None,
            max_gif_frames: None,
        };
        ExportService::export(&pkg, &opts, tools.as_ref()).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("task join error: {e}"))?
}
