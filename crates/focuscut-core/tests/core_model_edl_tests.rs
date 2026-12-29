use focuscut_core::audio::{
    AudioCrossfadeRenderer, AudioLoudnessNormalizer, AudioMeasurement, AutoSilenceCutter,
    CutSnapper, PcmWaveFile, SampleGenerator, SampleSpec, SilenceDetector, SnapOutcome,
    SyntheticAudio, SyntheticAudioSpec,
};
use focuscut_core::constants::AppConstants;
use focuscut_core::edl::{EdlValidationErrorCode, EdlValidator};
use focuscut_core::model::{
    Layout, Project, Segment, SegmentStatus, Silence, TargetPoint, Timeline, Word, Zoom,
};
use focuscut_core::package::{MediaIntegrity, ProjectPackage, TimelineSnapshotStore};
use focuscut_core::{FrameClock, TimeRange};
use std::fs;
use tempfile::TempDir;

#[test]
fn time_range_and_frame_clock_exact() {
    let r = TimeRange::new(1_000_000, 2_500_000);
    assert!(r.is_ordered());
    assert_eq!(r.duration_us(), 1_500_000);
    assert!(r.contains_us(1_000_000));
    assert!(!r.contains_us(2_500_000));
    assert!(r.contains_range(TimeRange::new(1_200_000, 2_000_000)));
    assert!(!r.contains_range(TimeRange::new(900_000, 2_000_000)));
    let clk = FrameClock::new(60);
    assert_eq!(clk.us_to_frame(1_000_000), 60);
    assert_eq!(clk.frame_to_us(60), 1_000_000);
    assert_eq!(clk.us_to_frame_rounded(16_667), 1);
}

#[test]
fn macos_v1_project_and_timeline_backward_compat_decode() {
    let json = r#"{
        "schemaVersion": 1,
        "createdAt": "2026-12-11T10:00:00Z",
        "state": "ready",
        "canvas": { "width": 3840, "height": 2160, "fps": 60 },
        "style": {
            "wallpaper": "gradient_midnight",
            "paddingPx": 64,
            "cornerRadiusPx": 20,
            "portraitMode": "blur_background",
            "iosBezelEnabled": true
        },
        "tracks": [
            { "id": "t_mac", "type": "mac_screen", "file": "media/mac_screen.mov", "startOffsetUs": 0 }
        ],
        "sourceDurationUs": 10000000
    }"#;
    let p: Project = serde_json::from_str(json).expect("decode minimal macOS v1 project");
    assert_eq!(p.schema_version, 1);
    assert!(p.style.cursor_enabled);
    assert!(p.style.click_effect_enabled);
    assert!(!p.style.keystroke_overlay_enabled);
    assert_eq!(p.style.portrait_corner, "bottom_right");
    assert_eq!(p.style.portrait_shape, "circle");
    assert!(p.style.cursor_idle_fade_enabled);
    assert!(p.style.portrait_shrink_on_zoom);
    assert_eq!(p.tracks[0].track_type.as_str(), "mac_screen");

    let back = serde_json::to_value(&p).unwrap();
    assert_eq!(back["tracks"][0]["type"], "mac_screen");
    assert_eq!(back["style"]["subtitlesBurnEnabled"], false);
}

#[test]
fn edl_validator_rejects_all_invalid_classes_and_floats() {
    let float_json = br#"{"schemaVersion":1,"segments":[{"id":"s1","sourceStartUs":0.5,"sourceEndUs":1000,"status":"keep"}],"zooms":[]}"#;
    let res = EdlValidator::validate_bytes(float_json, 10_000);
    assert!(!res.is_valid);
    assert_eq!(res.errors[0].code, EdlValidationErrorCode::InvalidFieldType);

    let bool_json = br#"{"schemaVersion":true,"segments":[],"zooms":[]}"#;
    assert!(!EdlValidator::validate_bytes(bool_json, 10_000).is_valid);

    let gap_tl = Timeline {
        schema_version: 1,
        segments: vec![
            Segment::keep("s1", 0, 1000, Layout::MacWithPip, None),
            Segment::keep("s2", 1500, 3000, Layout::MacWithPip, None),
        ],
        zooms: vec![],
    };
    assert!(EdlValidator::validate_timeline(&gap_tl, 5000)
        .errors
        .iter()
        .any(|e| e.code == EdlValidationErrorCode::SegmentsHaveGap));

    let overlap_tl = Timeline {
        schema_version: 1,
        segments: vec![
            Segment::keep("s1", 0, 2000, Layout::MacWithPip, None),
            Segment::keep("s2", 1500, 3000, Layout::MacWithPip, None),
        ],
        zooms: vec![],
    };
    assert!(EdlValidator::validate_timeline(&overlap_tl, 5000)
        .errors
        .iter()
        .any(|e| e.code == EdlValidationErrorCode::SegmentsOverlap));

    let zoom_in_cut = Timeline {
        schema_version: 1,
        segments: vec![Segment::cut("s1", 0, 3000, None)],
        zooms: vec![Zoom {
            id: "z1".into(),
            source_start_us: 100,
            source_end_us: 500,
            target_point: TargetPoint { x: 0.5, y: 0.5 },
            scale: 1.6,
            easing: focuscut_core::model::Easing::Spring,
        }],
    };
    assert!(EdlValidator::validate_timeline(&zoom_in_cut, 5000)
        .errors
        .iter()
        .any(|e| e.code == EdlValidationErrorCode::ZoomOutsideKeepSegment));

    assert!(EdlValidator::validate_timeline(&SampleSpec::timeline(), SampleSpec::SOURCE_DURATION_US).is_valid);
}

#[test]
fn snapshot_store_10_step_undo_redo_byte_identical() {
    let dir = TempDir::new().unwrap();
    SampleGenerator::generate(dir.path()).unwrap();
    let pkg = ProjectPackage::new(dir.path());
    let initial_bytes = pkg.load_timeline_data().unwrap();
    let store = TimelineSnapshotStore::new(pkg.clone());

    let base_tl: Timeline = serde_json::from_slice(&initial_bytes).unwrap();
    for step in 1..=10 {
        let mut next = base_tl.clone();
        next.zooms[0].scale = 1.1 + step as f64 * 0.1;
        store.commit(&next, SampleSpec::SOURCE_DURATION_US).unwrap();
    }

    let mut bad = base_tl.clone();
    bad.segments[0].source_end_us = 99_999_999;
    assert!(store.commit(&bad, SampleSpec::SOURCE_DURATION_US).is_err());

    for _ in 0..10 {
        store.undo().unwrap();
    }
    assert_eq!(pkg.load_timeline_data().unwrap(), initial_bytes);
    assert!(!store.can_undo());
    assert!(store.can_redo());

    for _ in 0..10 {
        store.redo().unwrap();
    }
    assert!(!store.can_redo());
}

#[test]
fn media_integrity_detects_tamper_and_unexpected_file() {
    let dir = TempDir::new().unwrap();
    SampleGenerator::generate(dir.path()).unwrap();
    let pkg = ProjectPackage::new(dir.path());
    MediaIntegrity::record_checksums(&pkg).unwrap();
    MediaIntegrity::verify(&pkg).unwrap();

    fs::write(pkg.media_dir().join("extra.tmp"), b"bad").unwrap();
    assert!(MediaIntegrity::verify(&pkg).is_err());
    fs::remove_file(pkg.media_dir().join("extra.tmp")).unwrap();
    MediaIntegrity::verify(&pkg).unwrap();

    let mic = pkg.media_dir().join("mic.wav");
    let mut bytes = fs::read(&mic).unwrap();
    let last_idx = bytes.len() - 1;
    bytes[last_idx] ^= 0xFF;
    fs::write(&mic, bytes).unwrap();
    assert!(MediaIntegrity::verify(&pkg).is_err());
}

#[test]
fn sample_sync_cuts_silence_and_loudness_metrics() {
    let dir = TempDir::new().unwrap();
    let exp = SampleGenerator::generate(dir.path()).unwrap();
    let pkg = ProjectPackage::new(dir.path());

    let sync = AudioMeasurement::measure_sync(&pkg, &exp.start_offsets_us).unwrap();
    assert!(sync.ok, "sync failed: {sync:?}");

    let mic = pkg.load_project().unwrap().tracks.into_iter().find(|t| t.id == "t_mic").unwrap();
    let wave = pkg.load_wave(&mic).unwrap();
    let cuts = AudioMeasurement::measure_splices(&SampleSpec::timeline(), &wave);
    assert!(cuts.ok, "cut jump failed: {cuts:?}");

    let silences = SilenceDetector::detect_default(&wave);
    assert_eq!(silences.len(), 2, "expected 2 silences, got {silences:?}");
    assert!((silences[0].start_us - 3_000_000).abs() <= 10_000);
    assert!((silences[1].start_us - 8_000_000).abs() <= 10_000);

    let flat_noise = PcmWaveFile {
        sample_rate: 48_000,
        channels: 1,
        bits_per_sample: 24,
        samples: vec![50_000; 48_000],
    };
    assert!(SilenceDetector::detect_default(&flat_noise).is_empty());

    let quiet = SyntheticAudio::render(&SyntheticAudioSpec {
        sample_rate: 48_000,
        bits_per_sample: 24,
        duration_us: 1_000_000,
        start_offset_us: 0,
        silences: vec![],
    });
    let (_, report) = AudioLoudnessNormalizer::normalize_default(&quiet);
    assert!(report.output_peak_dbfs <= AppConstants::AUDIO_TRUE_PEAK_LIMIT_DBFS + 0.05);
    assert!((report.output_integrated_lufs - AppConstants::AUDIO_TARGET_LUFS).abs() < 3.5);
}

#[test]
fn cut_snapper_auto_cut_and_crossfade() {
    let silences = vec![Silence { start_us: 1_000_000, end_us: 2_200_000 }];
    let words = vec![Word { text: "keep".into(), start_us: 1_500_000, end_us: 1_900_000, confidence: 0.99 }];
    match CutSnapper::snap(1_600_000, &silences, &words, 50_000) {
        SnapOutcome::Snapped { cut_us, .. } => assert!(!(1_500_000..1_900_000).contains(&cut_us)),
        other => panic!("unexpected {other:?}"),
    }
    let tl = AutoSilenceCutter::build_timeline(3_000_000, &silences, &[], 900_000, 160_000, Layout::MacWithPip);
    assert!(tl.segments.iter().any(|s| s.status == SegmentStatus::Cut));
    assert!(EdlValidator::validate_timeline(&tl, 3_000_000).is_valid);

    let wave = SyntheticAudio::render(&SyntheticAudioSpec {
        sample_rate: 48_000,
        bits_per_sample: 16,
        duration_us: 3_000_000,
        start_offset_us: 0,
        silences: vec![TimeRange::new(1_000_000, 2_200_000)],
    });
    let rendered = AudioCrossfadeRenderer::render_single(&tl, &wave, 0);
    assert!(rendered.frame_count() > 0);
}
