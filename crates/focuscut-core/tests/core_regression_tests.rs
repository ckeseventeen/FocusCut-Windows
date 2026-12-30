use focuscut_core::agent::{
    EditProposal, EditProposalEngine, ProjectContextExporter, ProposedCut, ProposedTextReplacement,
};
use focuscut_core::audio::{
    AudioMeasurement, AutoSilenceCutter, PcmWaveFile, SampleGenerator, WavError,
};
use focuscut_core::edl::TimelineEditor;
use focuscut_core::export::FcpxmlExporter;
use focuscut_core::model::{
    Easing, Layout, Segment, SegmentStatus, Silence, TargetPoint, Timeline, TrackType, Transcript,
    Word, Zoom,
};
use focuscut_core::package::{write_bytes_atomically, ProjectPackage, TimelineSnapshotStore};
use focuscut_core::subtitles::{SubtitleCleanupOptions, SubtitleGenerator};
use std::fs;
use tempfile::TempDir;

#[test]
fn bare_filename_atomic_write_succeeds() {
    let tmp = TempDir::new().unwrap();
    let prev = std::env::current_dir().unwrap();
    std::env::set_current_dir(tmp.path()).unwrap();
    let res = write_bytes_atomically(b"hello", std::path::Path::new("bare.srt"));
    std::env::set_current_dir(prev).unwrap();
    res.expect("bare filename must write cleanly");
    assert_eq!(fs::read_to_string(tmp.path().join("bare.srt")).unwrap(), "hello");
}

#[test]
fn corrupt_timeline_returns_error_instead_of_silent_fallback() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("c.focuscut");
    SampleGenerator::generate(&dir).unwrap();
    let pkg = ProjectPackage::new(&dir);
    fs::write(pkg.timeline_json(), b"{ invalid json").unwrap();
    assert!(pkg.load_timeline_or_default(20_000_000).is_err());
}

#[test]
fn proposal_time_range_cut_applies_and_invalid_zoom_never_mutates_transcript() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("p.focuscut");
    SampleGenerator::generate(&dir).unwrap();
    let pkg = ProjectPackage::new(&dir);
    let tr = Transcript {
        schema_version: 1,
        language: "zh".into(),
        model: "test".into(),
        words: vec![
            Word { text: "hello".into(), start_us: 1_000_000, end_us: 1_500_000, confidence: 0.99 },
            Word { text: "world".into(), start_us: 2_000_000, end_us: 2_500_000, confidence: 0.99 },
        ],
        silences: Vec::new(),
    };
    pkg.write_json(&tr, &pkg.transcript_json()).unwrap();
    let fps = ProjectContextExporter::compute_fingerprints(&pkg).unwrap();

    // 1. Invalid zoom outside keep segment must fail BEFORE mutating transcript.json.
    let bad_prop = EditProposal {
        schema_version: 1,
        proposal_id: Some("bad_zoom".into()),
        project_fingerprint: fps.project_fingerprint.clone(),
        context_fingerprint: fps.context_fingerprint.clone(),
        summary: "bad zoom".into(),
        cuts: vec![ProposedCut {
            source_start_us: Some(1_000_000),
            source_end_us: Some(3_000_000),
            from_word_index: None,
            to_word_index: None,
            category: "silence".into(),
            reason: "cut 2s".into(),
            confidence: "high".into(),
            screen_action_redundant: Some(true),
        }],
        replacements: vec![ProposedTextReplacement {
            word_index: 0,
            expected_text: "hello".into(),
            replacement_text: "MUTATED".into(),
            reason: None,
        }],
        zooms: Some(vec![Zoom {
            id: "z1".into(),
            source_start_us: 1_500_000,
            source_end_us: 2_500_000,
            target_point: TargetPoint { x: 0.5, y: 0.5 },
            scale: 1.5,
            easing: Easing::Spring,
        }]),
        redactions: None,
    };
    assert!(EditProposalEngine::submit(&bad_prop, &pkg, true, false).is_err());
    assert_eq!(pkg.load_transcript().unwrap().words[0].text, "hello");

    // 2. Time-range-only cut actually reduces timeline duration.
    let good_prop = EditProposal {
        schema_version: 1,
        proposal_id: Some("time_cut".into()),
        project_fingerprint: fps.project_fingerprint,
        context_fingerprint: fps.context_fingerprint,
        summary: "time range cut".into(),
        cuts: vec![ProposedCut {
            source_start_us: Some(4_000_000),
            source_end_us: Some(6_000_000),
            from_word_index: None,
            to_word_index: None,
            category: "abandoned_take".into(),
            reason: "cut 2s".into(),
            confidence: "high".into(),
            screen_action_redundant: Some(true),
        }],
        replacements: Vec::new(),
        zooms: None,
        redactions: None,
    };
    let val = EditProposalEngine::validate(&good_prop, &pkg).unwrap();
    assert!(val.ok);
    let expected_dur = val.projected_duration_us.unwrap();
    let receipt = EditProposalEngine::submit(&good_prop, &pkg, true, false).unwrap();
    assert!(receipt.applied);
    assert_eq!(receipt.timeline_duration_us, Some(expected_dur));
    let proj = pkg.load_project().unwrap();
    assert!(expected_dur < proj.source_duration_us);
}

#[test]
fn silence_cut_preserves_existing_zooms_and_manual_cuts() {
    let base = Timeline {
        schema_version: 1,
        segments: vec![
            Segment::cut("seg_0001", 0, 1_000_000, Some("manual".into())),
            Segment::keep("seg_0002", 1_000_000, 10_000_000, Layout::MacWithPip, None),
        ],
        zooms: vec![Zoom {
            id: "zoom_0001".into(),
            source_start_us: 2_000_000,
            source_end_us: 4_000_000,
            target_point: TargetPoint { x: 0.4, y: 0.4 },
            scale: 1.6,
            easing: Easing::Spring,
        }],
    };
    let silences = vec![Silence { start_us: 6_000_000, end_us: 8_000_000 }];
    let updated = AutoSilenceCutter::apply_to_timeline(
        &base,
        10_000_000,
        &silences,
        &[],
        500_000,
        200_000,
        Layout::MacWithPip,
    );
    assert_eq!(updated.zooms.len(), 1);
    assert_eq!(updated.zooms[0].id, "zoom_0001");
    assert!(updated.segments.iter().any(|s| s.status == SegmentStatus::Cut && s.source_start_us == 0));
    assert!(updated.segments.iter().any(|s| s.status == SegmentStatus::Cut && s.source_start_us >= 6_000_000));
}

#[test]
fn partial_word_restore_splits_cut_and_coalesces_keeps() {
    let tl = Timeline {
        schema_version: 1,
        segments: vec![
            Segment::keep("seg_0001", 0, 2_000_000, Layout::MacWithPip, None),
            Segment::cut("seg_0002", 2_000_000, 6_000_000, Some("multi".into())),
            Segment::keep("seg_0003", 6_000_000, 10_000_000, Layout::MacWithPip, None),
        ],
        zooms: Vec::new(),
    };
    let restored = TimelineEditor::restore_word_range(&tl, 3_000_000, 4_000_000, 10_000_000, Layout::MacWithPip);
    assert_eq!(restored.segments.len(), 5);
    assert_eq!(restored.segments[1].status, SegmentStatus::Cut);
    assert_eq!(restored.segments[2].status, SegmentStatus::Keep);
    assert_eq!(restored.segments[2].source_start_us, 3_000_000);
    assert_eq!(restored.segments[2].source_end_us, 4_000_000);
    assert_eq!(restored.segments[3].status, SegmentStatus::Cut);

    let full = TimelineEditor::restore_word_range(&tl, 2_000_000, 6_000_000, 10_000_000, Layout::MacWithPip);
    assert_eq!(full.segments.len(), 1);
    assert_eq!(full.segments[0].status, SegmentStatus::Keep);
}

#[test]
fn snapshot_store_undoes_and_redoes_transcript_changes() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("s.focuscut");
    SampleGenerator::generate(&dir).unwrap();
    let pkg = ProjectPackage::new(&dir);
    let proj = pkg.load_project().unwrap();
    let base_tl = pkg.load_timeline_or_default(proj.source_duration_us).unwrap();
    let orig_tr = Transcript {
        schema_version: 1,
        language: "zh".into(),
        model: "t".into(),
        words: vec![Word { text: "old".into(), start_us: 0, end_us: 500_000, confidence: 0.9 }],
        silences: Vec::new(),
    };
    pkg.write_json(&orig_tr, &pkg.transcript_json()).unwrap();
    let mut new_tr = orig_tr.clone();
    new_tr.words[0].text = "new".into();

    let store = TimelineSnapshotStore::new(pkg.clone());
    store.commit_with_transcript(&base_tl, Some(&new_tr), proj.source_duration_us).unwrap();
    assert_eq!(pkg.load_transcript().unwrap().words[0].text, "new");
    store.undo().unwrap();
    assert_eq!(pkg.load_transcript().unwrap().words[0].text, "old");
    store.redo().unwrap();
    assert_eq!(pkg.load_transcript().unwrap().words[0].text, "new");
}

#[test]
fn wav_peak_decode_overflow_guards_and_fcpxml_uri_encoding() {
    let wave = PcmWaveFile {
        sample_rate: 48_000,
        channels: 1,
        bits_per_sample: 16,
        samples: vec![100, -200, 300],
    };
    assert_eq!(wave.peak(2, 1), 0);
    assert_eq!(wave.peak(10, 20), 0);
    assert!(PcmWaveFile { sample_rate: 48_000, channels: 1, bits_per_sample: 24, samples: Vec::new() }
        .try_encode()
        .is_ok());
    let _ = WavError::FileTooLarge(0);

    // Corrupt huge chunk_size must terminate cleanly without infinite loop or panic.
    let mut bad = wave.encode();
    bad[16..20].copy_from_slice(&u32::MAX.to_le_bytes());
    let _ = PcmWaveFile::decode(&bad);

    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("中文 项目 #1.focuscut");
    SampleGenerator::generate(&dir).unwrap();
    let pkg = ProjectPackage::new(&dir);
    let mut proj = pkg.load_project().unwrap();
    if let Some(mic) = proj.tracks.iter_mut().find(|t| t.track_type == TrackType::Microphone) {
        mic.file = "media/MIC.WAV".into();
    }
    let tl = pkg.load_timeline_or_default(proj.source_duration_us).unwrap();
    let xml = FcpxmlExporter::export(&proj, &tl, &dir, "FocusCut");
    let uri_lines: Vec<_> = xml.lines().filter(|l| l.contains("src=\"file://")).collect();
    assert!(!uri_lines.is_empty());
    assert!(uri_lines.iter().all(|l| l.contains("%20") && l.contains("%23") && !l.contains(" #1")));
    assert!(xml.contains("hasAudio=\"1\""));

    // Offset-aware splice measurement accepts explicit track offset cleanly.
    let rep = AudioMeasurement::measure_splices_with_offset(&tl, &wave, 200_000);
    assert!(rep.ok);

    // Subtitle generator cursor handles out-of-order words spanning keeps.
    let tr = Transcript {
        schema_version: 1,
        language: "zh".into(),
        model: "t".into(),
        words: vec![
            Word { text: "第二".into(), start_us: 5_000_000, end_us: 5_500_000, confidence: 0.9 },
            Word { text: "第一".into(), start_us: 1_000_000, end_us: 1_500_000, confidence: 0.9 },
        ],
        silences: Vec::new(),
    };
    let (cues, _) = SubtitleGenerator::generate(&tr, &tl, &SubtitleCleanupOptions::default());
    assert!(!cues.is_empty());
    assert!(cues[0].text.contains("第一"));
}
