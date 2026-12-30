use crate::commands_pipeline::load_timeline;
use crate::print_json;
use focuscut_core::agent::{
    EditProposal, EditProposalEngine, EditProposalError, ProjectAuditor, ProjectContextExporter,
};
use focuscut_core::audio::IdleGapDetector;
use focuscut_core::model::Layout;
use focuscut_core::package::{write_bytes_atomically, ProjectPackage, TimelineSnapshotStore};
use focuscut_core::subtitles::{ChapterGenerator, SubtitleCleanupOptions, SubtitleGenerator};
use serde::Serialize;
use std::fs;
use std::path::Path;

pub fn context(root: &Path, out: Option<&Path>) -> u8 {
    let pkg = ProjectPackage::new(root);
    match ProjectContextExporter::export(&pkg) {
        Ok(snap) => {
            if let Some(p) = out {
                if let Err(e) = pkg.write_json(&snap, p) {
                    eprintln!("error: {e}");
                    return 1;
                }
            }
            let _ = print_json(&snap);
            0
        }
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

pub fn plan(root: &Path, file: &Path, submit: bool, apply: bool, apply_all: bool) -> u8 {
    let pkg = ProjectPackage::new(root);
    let data = match fs::read(file) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    let proposal: EditProposal = match serde_json::from_slice(&data) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("error: invalid proposal JSON: {e}");
            return 2;
        }
    };

    if submit {
        return match EditProposalEngine::submit(&proposal, &pkg, apply || apply_all, apply_all) {
            Ok(receipt) => {
                let _ = print_json(&receipt);
                0
            }
            Err(EditProposalError::FingerprintMismatch) => {
                eprintln!("error: dual fingerprint mismatch");
                4
            }
            Err(e) => {
                eprintln!("error: {e}");
                1
            }
        };
    }

    match EditProposalEngine::validate(&proposal, &pkg) {
        Ok(report) => {
            let _ = print_json(&report);
            if !report.fingerprint_matched {
                4
            } else if report.ok {
                0
            } else {
                1
            }
        }
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

pub fn audit(root: &Path) -> u8 {
    let pkg = ProjectPackage::new(root);
    match ProjectAuditor::audit(&pkg) {
        Ok(report) => {
            let _ = print_json(&report);
            if report.error_count > 0 { 1 } else { 0 }
        }
        Err(e) => {
            eprintln!("error: {e}");
            1
        }
    }
}

pub fn subtitles(root: &Path, clean: bool, srt: bool, out: Option<&Path>) -> u8 {
    let pkg = ProjectPackage::new(root);
    let project = match pkg.load_project() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    let timeline = match load_timeline(&pkg, project.source_duration_us) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("error: failed to load timeline.json: {e}");
            return 1;
        }
    };
    let tr = match pkg.load_transcript() {
        Ok(t) => t,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    let opts = SubtitleCleanupOptions {
        strip_certain_fillers: clean,
        dedupe_stutter_repeats: clean,
        ..SubtitleCleanupOptions::default()
    };
    let (cues, diagnostics) = SubtitleGenerator::generate(&tr, &timeline, &opts);

    if srt {
        let content = SubtitleGenerator::format_srt(&cues);
        if let Some(p) = out {
            if let Err(e) = write_bytes_atomically(content.as_bytes(), p) {
                eprintln!("error: {e}");
                return 1;
            }
            eprintln!("exported SRT -> {} ({} cues)", p.display(), cues.len());
        } else {
            print!("{content}");
        }
        return 0;
    }

    #[derive(Serialize)]
    struct Payload {
        diagnostics: focuscut_core::subtitles::SubtitleDiagnosticSummary,
        cues: Vec<focuscut_core::subtitles::SubtitleCue>,
    }
    let payload = Payload { diagnostics, cues };
    if let Some(p) = out {
        let _ = pkg.write_json(&payload, p);
    }
    let _ = print_json(&payload);
    0
}

pub fn chapters(root: &Path, format: &str, out: Option<&Path>) -> u8 {
    let pkg = ProjectPackage::new(root);
    let project = match pkg.load_project() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    let timeline = match load_timeline(&pkg, project.source_duration_us) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("error: failed to load timeline.json: {e}");
            return 1;
        }
    };
    let tr = pkg.load_transcript().ok();
    let script = pkg.load_script().ok().flatten();
    let tel = pkg.load_prompter_telemetry().ok().flatten();
    let list = ChapterGenerator::generate_default(&timeline, tr.as_ref(), script.as_ref(), tel.as_ref());

    if format.eq_ignore_ascii_case("youtube") {
        let text = ChapterGenerator::format_youtube_timestamps(&list);
        if let Some(p) = out {
            if let Err(e) = write_bytes_atomically(text.as_bytes(), p) {
                eprintln!("error: {e}");
                return 1;
            }
        } else {
            println!("{text}");
        }
        return 0;
    }
    if let Some(p) = out {
        let _ = pkg.write_json(&list, p);
    }
    let _ = print_json(&list);
    0
}

pub fn idle(root: &Path, threshold_ms: i64, keep_ms: i64, apply: bool) -> u8 {
    let pkg = ProjectPackage::new(root);
    let project = match pkg.load_project() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("error: {e}");
            return 1;
        }
    };
    let base = match load_timeline(&pkg, project.source_duration_us) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("error: failed to load timeline.json: {e}");
            return 1;
        }
    };
    let events = pkg.load_mouse_events().unwrap_or_default();
    let tr = pkg.load_transcript().ok();
    let words = tr.as_ref().map(|t| t.words.as_slice()).unwrap_or(&[]);
    let silences = tr.as_ref().map(|t| t.silences.as_slice()).unwrap_or(&[]);
    let (updated, gaps) = IdleGapDetector::build_timeline(
        project.source_duration_us,
        &base,
        &events,
        words,
        silences,
        threshold_ms.max(1) * 1_000,
        keep_ms.max(0) * 1_000,
        Layout::MacWithPip,
    );
    let mut applied = false;
    if apply && !gaps.is_empty() && updated != base {
        let store = TimelineSnapshotStore::new(pkg.clone());
        if let Err(e) = store.commit(&updated, project.source_duration_us) {
            eprintln!("error: {e}");
            return 1;
        }
        applied = true;
    }
    let saved: i64 = gaps.iter().map(|g| g.saved_us).sum();
    let _ = print_json(&serde_json::json!({
        "applied": applied,
        "gapCount": gaps.len(),
        "totalSavedUs": saved,
        "gaps": gaps,
    }));
    0
}
