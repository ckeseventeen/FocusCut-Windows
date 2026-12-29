use crate::print_json;
use focuscut_core::audio::{
    AudioMeasurement, AutoSilenceCutter, SampleGenerator, SilenceDetector,
};
use focuscut_core::constants::AppConstants;
use focuscut_core::edl::EdlValidator;
use focuscut_core::llm::{RoughCutApplier, ScriptAlignedRoughCut};
use focuscut_core::model::{Layout, Segment, Timeline, TrackType, Transcript};
use focuscut_core::package::{MediaIntegrity, ProjectPackage, TimelineSnapshotStore};
use focuscut_core::subtitles::FillerWordDetector;
use focuscut_media::{
    ExportFormat, ExportOptions, ExportService, FfmpegTools, OpenAiCompatibleClient,
    RoughCutRequestOptions,
};
use serde::Serialize;
use std::path::Path;

pub fn make_sample(out: &Path) -> u8 {
    if out.as_os_str().to_string_lossy().trim().is_empty() {
        eprintln!("error: --out must not be empty");
        return 2;
    }
    match SampleGenerator::generate(out) {
        Ok(exp) => {
            let pkg = ProjectPackage::new(out);
            let _ = MediaIntegrity::record_checksums(&pkg);
            if let Err(e) = print_json(&exp) {
                eprintln!("error: {e}");
                return 1;
            }
            eprintln!("generated synthetic sample at {}", out.display());
            0
        }
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

pub fn inspect(root: &Path) -> u8 {
    let pkg = ProjectPackage::new(root);
    let project = match pkg.load_project() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    let timeline_dur = load_timeline(&pkg, project.source_duration_us).timeline_duration_us();
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct InspectInfo<'a> {
        project_path: String,
        schema_version: i32,
        state: String,
        source_duration_us: i64,
        timeline_duration_us: i64,
        canvas: focuscut_core::model::Canvas,
        style: &'a focuscut_core::model::Style,
        tracks: &'a [focuscut_core::model::Track],
    }
    let state = serde_json::to_value(project.state)
        .ok()
        .and_then(|v| v.as_str().map(ToString::to_string))
        .unwrap_or_else(|| "ready".into());
    let info = InspectInfo {
        project_path: root.display().to_string(),
        schema_version: project.schema_version,
        state,
        source_duration_us: project.source_duration_us,
        timeline_duration_us: timeline_dur,
        canvas: project.canvas,
        style: &project.style,
        tracks: &project.tracks,
    };
    if let Err(e) = print_json(&info) {
        eprintln!("error: {e}");
        return 1;
    }
    0
}

pub fn validate(root: &Path) -> u8 {
    let pkg = ProjectPackage::new(root);
    let project = match pkg.load_project() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    let data = match pkg.load_timeline_data() {
        Ok(b) => b,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    let res = EdlValidator::validate_bytes(&data, project.source_duration_us);
    let _ = print_json(&res);
    if res.is_valid { 0 } else { 1 }
}

pub fn measure_sync(root: &Path) -> u8 {
    let pkg = ProjectPackage::new(root);
    let exp = match pkg.load_expected() {
        Ok(e) => e,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    match AudioMeasurement::measure_sync(&pkg, &exp.start_offsets_us) {
        Ok(rep) => {
            let _ = print_json(&rep);
            if rep.ok { 0 } else { 1 }
        }
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

pub fn measure_cuts(root: &Path) -> u8 {
    let pkg = ProjectPackage::new(root);
    let project = match pkg.load_project() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    let tl = load_timeline(&pkg, project.source_duration_us);
    let Some(mic) = project.tracks.iter().find(|t| t.track_type == TrackType::Microphone) else {
        eprintln!("error: missing microphone track");
        return 1;
    };
    let wave = match pkg.load_wave(mic) {
        Ok(w) => w,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    let rep = AudioMeasurement::measure_splices(&tl, &wave);
    let _ = print_json(&rep);
    if rep.ok { 0 } else { 1 }
}

pub fn transcribe(root: &Path, engine: &str, language: &str) -> u8 {
    if engine != "silence" && engine != "auto" {
        eprintln!("error: Windows Phase 1 supports --engine silence|auto (Whisper integration is Phase 3)");
        return 2;
    }
    let pkg = ProjectPackage::new(root);
    let project = match pkg.load_project() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    let silences = if let Some(mic) = project.tracks.iter().find(|t| t.track_type == TrackType::Microphone && t.file.ends_with(".wav")) {
        pkg.load_wave(mic).map(|w| SilenceDetector::detect_default(&w)).unwrap_or_default()
    } else {
        Vec::new()
    };
    let mut tr = if pkg.transcript_json().exists() {
        pkg.load_transcript().unwrap_or(Transcript {
            schema_version: AppConstants::SCHEMA_VERSION,
            language: language.into(),
            model: "silence_envelope".into(),
            words: Vec::new(),
            silences: Vec::new(),
        })
    } else {
        Transcript {
            schema_version: AppConstants::SCHEMA_VERSION,
            language: language.into(),
            model: "silence_envelope".into(),
            words: Vec::new(),
            silences: Vec::new(),
        }
    };
    tr.silences = silences;
    if let Err(e) = pkg.write_json(&tr, &pkg.transcript_json()) {
        eprintln!("error: {e}");
        return 1;
    }
    let _ = print_json(&tr);
    0
}

pub async fn rough_cut(
    root: &Path,
    offline: bool,
    fillers: bool,
    script_mode: bool,
    model: Option<String>,
    endpoint: Option<String>,
    account: &str,
) -> u8 {
    let pkg = ProjectPackage::new(root);
    let project = match pkg.load_project() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    let base_tl = load_timeline(&pkg, project.source_duration_us);
    let store = TimelineSnapshotStore::new(pkg.clone());

    if offline {
        let tr = pkg.load_transcript().unwrap_or(Transcript {
            schema_version: 1,
            language: "zh".into(),
            model: "offline".into(),
            words: Vec::new(),
            silences: Vec::new(),
        });
        let events = pkg.load_mouse_events().unwrap_or_default();
        let (next_tl, summary) = if fillers {
            let sug = FillerWordDetector::build_rough_cut_suggestion(&tr, &events, false, true);
            match RoughCutApplier::apply(&sug, &tr, &base_tl, project.source_duration_us, Layout::MacWithPip) {
                Ok((tl, _)) => (tl, sug.summary),
                Err(e) => {
                    eprintln!("error: {e}");
                    return 1;
                }
            }
        } else if script_mode {
            let Ok(Some(script_doc)) = pkg.load_script() else {
                eprintln!("error: data/script.json not found for --script rough cut");
                return 1;
            };
            let tel = pkg.load_prompter_telemetry().ok().flatten();
            let sug = ScriptAlignedRoughCut::analyze(&tr, &script_doc, tel.as_ref());
            match RoughCutApplier::apply(&sug, &tr, &base_tl, project.source_duration_us, Layout::MacWithPip) {
                Ok((tl, next_tr)) => {
                    let _ = pkg.write_json(&next_tr, &pkg.transcript_json());
                    (tl, sug.summary)
                }
                Err(e) => {
                    eprintln!("error: {e}");
                    return 1;
                }
            }
        } else {
            let silences = if !tr.silences.is_empty() {
                tr.silences.clone()
            } else if let Some(mic) = project.tracks.iter().find(|t| t.track_type == TrackType::Microphone && t.file.ends_with(".wav")) {
                pkg.load_wave(mic).map(|w| SilenceDetector::detect_default(&w)).unwrap_or_default()
            } else {
                Vec::new()
            };
            let tl = AutoSilenceCutter::build_timeline(
                project.source_duration_us,
                &silences,
                &tr.words,
                AppConstants::AUTO_CUT_MIN_SILENCE_US,
                AppConstants::BREATH_DEFAULT_US,
                Layout::MacWithPip,
            );
            (tl, "offline silence rough cut complete".into())
        };
        if let Err(e) = store.commit(&next_tl, project.source_duration_us) {
            eprintln!("error: {e}");
            return 1;
        }
        let _ = print_json(&serde_json::json!({
            "ok": true,
            "mode": "offline",
            "summary": summary,
            "timelineDurationUs": next_tl.timeline_duration_us(),
        }));
        return 0;
    }

    // Online LLM mode must fail cleanly if no API key exists (never fabricate success).
    let tr = match pkg.load_transcript() {
        Ok(t) => t,
        Err(_) => {
            // Check credential first so missing-key calls fail clearly even on bare dirs.
            let has_key = focuscut_media::SecretStore::load(account)
                .ok()
                .flatten()
                .is_some_and(|k| !k.trim().is_empty());
            if !has_key {
                eprintln!("error: missing API key for account '{account}'");
                return 1;
            }
            eprintln!("error: missing data/transcript.json");
            return 1;
        }
    };
    let client = OpenAiCompatibleClient::new();
    let opts = RoughCutRequestOptions {
        endpoint: endpoint.unwrap_or_else(|| AppConstants::DEFAULT_LLM_ENDPOINT.into()),
        model: model.unwrap_or_else(|| AppConstants::DEFAULT_LLM_MODEL.into()),
        account: account.into(),
    };
    let script_doc = pkg.load_script().ok().flatten();
    let tel = pkg.load_prompter_telemetry().ok().flatten();
    let sug = match client.suggest_rough_cut(&tr, script_doc.as_ref(), tel.as_ref(), &opts).await {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    match RoughCutApplier::apply(&sug, &tr, &base_tl, project.source_duration_us, Layout::MacWithPip) {
        Ok((next_tl, next_tr)) => {
            if let Err(e) = store.commit(&next_tl, project.source_duration_us) {
                eprintln!("error: {e}");
                return 1;
            }
            let _ = pkg.write_json(&next_tr, &pkg.transcript_json());
            let _ = print_json(&serde_json::json!({
                "ok": true,
                "mode": "online",
                "summary": sug.summary,
                "timelineDurationUs": next_tl.timeline_duration_us(),
            }));
            0
        }
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

pub fn export(
    root: &Path,
    format: &str,
    preset: &str,
    out: &Path,
    _measure: bool,
    normalize_loudness: bool,
) -> u8 {
    let fmt = match format.to_lowercase().as_str() {
        "mp4" => ExportFormat::Mp4,
        "gif" => ExportFormat::Gif,
        "fcpxml" => ExportFormat::Fcpxml,
        "srt" => ExportFormat::Srt,
        other => {
            eprintln!("error: unknown export format '{other}' (expected mp4|gif|fcpxml|srt)");
            return 2;
        }
    };
    if out.as_os_str().to_string_lossy().trim().is_empty() {
        eprintln!("error: --out must not be empty");
        return 2;
    }
    let pkg = ProjectPackage::new(root);
    let tools = FfmpegTools::locate(None).ok();
    let opts = ExportOptions {
        format: fmt,
        preset: preset.into(),
        output_path: out.to_path_buf(),
        normalize_loudness,
        fps_override: None,
    };
    match ExportService::export(&pkg, &opts, tools.as_ref()) {
        Ok(meas) => {
            let _ = print_json(&meas);
            eprintln!("exported {} -> {} ({} bytes)", meas.format, meas.output_path, meas.bytes);
            0
        }
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

pub fn load_timeline(pkg: &ProjectPackage, source_duration_us: i64) -> Timeline {
    if pkg.timeline_json().exists() {
        if let Ok(bytes) = pkg.load_timeline_data() {
            if let Ok(tl) = serde_json::from_slice::<Timeline>(&bytes) {
                return tl;
            }
        }
    }
    Timeline {
        schema_version: AppConstants::SCHEMA_VERSION,
        segments: vec![Segment::keep("seg_0001", 0, source_duration_us, Layout::MacWithPip, None)],
        zooms: Vec::new(),
    }
}
