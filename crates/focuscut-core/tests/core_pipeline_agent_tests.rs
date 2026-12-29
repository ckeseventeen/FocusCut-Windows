use focuscut_core::agent::{
    EditProposal, EditProposalEngine, ProjectAuditor, ProjectContextExporter, ProposedCut,
    ProposedTextReplacement,
};
use focuscut_core::audio::{IdleGapDetector, SampleGenerator, SampleSpec};
use focuscut_core::edl::EdlValidator;
use focuscut_core::export::FcpxmlExporter;
use focuscut_core::llm::{RoughCutAction, RoughCutApplier, RoughCutSuggestion, ScriptAlignedRoughCut};
use focuscut_core::model::{
    Layout, MouseEvent, MouseEventJsonl, MouseEventType, PrompterMode, RedactionRegion,
    RedactionStyle, ScriptDocument, Segment, Silence, TargetPoint, Timeline, Transcript, Word,
};
use focuscut_core::package::ProjectPackage;
use focuscut_core::subtitles::{
    ChapterGenerator, FillerWordDetector, SubtitleCleanupOptions, SubtitleGenerator,
};
use focuscut_core::teleprompter::{PrompterAlignmentEngine, PrompterTrackerState};
use focuscut_core::zoom::{
    adjust_target, CursorSmoother, PortraitAvoidance, SpringInterpolator, ZoomClusterer,
    ZoomEvaluator,
};
use tempfile::TempDir;

#[test]
fn spring_zoom_smart_framing_and_cursor_idle_fade() {
    let mut prev = 0.0;
    for i in 0..=20 {
        let v = SpringInterpolator::evaluate_default(i as f64 / 20.0);
        assert!(v >= prev - 1e-9 && v <= 1.0 + 1e-9);
        prev = v;
    }

    let av = PortraitAvoidance::new("bottom_right", 0.28, "circle");
    let raw = TargetPoint { x: 0.90, y: 0.85 };
    let scale = 2.0;
    let adjusted = adjust_target(raw, scale, Some(&av));
    let rendered_x = scale * raw.x - (scale - 1.0) * adjusted.x;
    let rendered_y = scale * raw.y - (scale - 1.0) * adjusted.y;
    assert!(rendered_x < raw.x || rendered_y < raw.y);

    let events = vec![
        MouseEvent { t_us: 0, event_type: MouseEventType::Move, x: 0.2, y: 0.2, delta_y: None, key_combo: None },
        MouseEvent { t_us: 500_000, event_type: MouseEventType::LeftDown, x: 0.3, y: 0.3, delta_y: None, key_combo: None },
        MouseEvent { t_us: 600_000, event_type: MouseEventType::KeyDown, x: 0.3, y: 0.3, delta_y: None, key_combo: Some("Ctrl+K".into()) },
    ];
    let zooms = ZoomClusterer::generate_zooms(&events, 5_000_000, None, 1.6, Some(&av), true, 900_000);
    assert_eq!(zooms.len(), 1);
    let ev = ZoomEvaluator::evaluate(500_000, &zooms);
    assert!(ev.scale > 1.0);

    let st_active = CursorSmoother::state(700_000, &events, None, true).unwrap();
    assert_eq!(st_active.active_keystroke.as_deref(), Some("Ctrl+K"));
    assert!((st_active.opacity - 1.0).abs() < 0.01);
    let st_idle = CursorSmoother::state(4_000_000, &events, None, true).unwrap();
    assert!(st_idle.opacity < 0.05);

    let encoded = MouseEventJsonl::encode(&events).unwrap();
    assert_eq!(MouseEventJsonl::decode(&encoded).unwrap(), events);
}

#[test]
fn fillers_subtitles_chapters_script_and_agent_protocol() {
    let dir = TempDir::new().unwrap();
    SampleGenerator::generate(dir.path()).unwrap();
    let pkg = ProjectPackage::new(dir.path());

    let tr = Transcript {
        schema_version: 1,
        language: "zh".into(),
        model: "test".into(),
        words: vec![
            Word { text: "um".into(), start_us: 100_000, end_us: 250_000, confidence: 0.9 },
            Word { text: "summer".into(), start_us: 300_000, end_us: 600_000, confidence: 0.95 },
            Word { text: "hello".into(), start_us: 700_000, end_us: 900_000, confidence: 0.92 },
            Word { text: "hello".into(), start_us: 950_000, end_us: 1_100_000, confidence: 0.92 },
            Word { text: "Screencapturekit".into(), start_us: 2_000_000, end_us: 2_500_000, confidence: 0.85 },
        ],
        silences: vec![Silence { start_us: 250_000, end_us: 300_000 }],
    };
    let fillers = FillerWordDetector::detect(&tr, &[]);
    assert_eq!(fillers.len(), 2);

    let tl = Timeline {
        schema_version: 1,
        segments: vec![Segment::keep("s1", 0, 10_000_000, Layout::MacWithPip, None)],
        zooms: vec![],
    };
    let (cues, diag) = SubtitleGenerator::generate(&tr, &tl, &SubtitleCleanupOptions::default());
    assert_eq!(diag.stripped_filler_count, 1);
    assert_eq!(diag.deduped_repeat_count, 1);
    assert!(SubtitleGenerator::format_srt(&cues).contains("00:00:00,300 -->"));

    let script = ScriptDocument::parse(
        "# Intro\nWe use ScreenCaptureKit here, and keep this very long comma separated clause intact so that it splits nicely without losing any word, and finishes cleanly.\n",
        "Demo",
        PrompterMode::Script,
    );
    assert!(script.technical_vocabulary().contains(&"ScreenCaptureKit".to_string()));
    assert!(script.sentences.len() >= 2);

    let mut engine = PrompterAlignmentEngine::new(script.clone(), 0);
    let u = engine.process_cumulative_transcript("We use ScreenCaptureKit here", 500_000);
    assert!(u.matched_anchor.is_some());
    assert!(matches!(engine.state, PrompterTrackerState::Tracking { .. }));

    let aligned = ScriptAlignedRoughCut::analyze(&tr, &script, None);
    assert!(aligned.actions.iter().any(|a| matches!(a, RoughCutAction::ReplaceText { corrected, .. } if corrected == "ScreenCaptureKit")));

    let (applied_tl, applied_tr) = RoughCutApplier::apply(
        &RoughCutSuggestion {
            actions: aligned.actions,
            summary: aligned.summary,
        },
        &tr,
        &tl,
        10_000_000,
        Layout::MacWithPip,
    )
    .unwrap();
    assert!(EdlValidator::validate_timeline(&applied_tl, 10_000_000).is_valid);
    assert_eq!(applied_tr.words[4].text, "ScreenCaptureKit");

    let chapters = ChapterGenerator::generate_default(&tl, Some(&tr), Some(&script), None);
    assert!(!chapters.is_empty());
    assert!(ChapterGenerator::format_youtube_timestamps(&chapters).starts_with("00:00 "));

    let good_red = RedactionRegion {
        id: "r1".into(),
        source_start_us: 0,
        source_end_us: 1_000_000,
        x: 0.1,
        y: 0.2,
        width: 0.3,
        height: 0.2,
        style: RedactionStyle::Mosaic,
        label: Some("API key".into()),
    };
    assert!(good_red.is_valid());
    let mut bad_red = good_red.clone();
    bad_red.width = 1.5;
    assert!(!bad_red.is_valid());

    assert!(!IdleGapDetector::detect(10_000_000, &[], &tr.words, 1_500_000, 400_000).is_empty());
    assert!(FcpxmlExporter::export(&SampleSpec::project(), &SampleSpec::timeline(), dir.path(), "FocusCut").contains("<fcpxml version=\"1.10\">"));

    let ctx = ProjectContextExporter::export(&pkg).unwrap();
    let prop = EditProposal {
        schema_version: 1,
        proposal_id: Some("p_test".into()),
        project_fingerprint: ctx.project_fingerprint.clone(),
        context_fingerprint: ctx.context_fingerprint.clone(),
        summary: "Test cut".into(),
        cuts: vec![ProposedCut {
            source_start_us: None,
            source_end_us: None,
            from_word_index: Some(2),
            to_word_index: Some(2),
            category: "filler".into(),
            reason: "drop extra word".into(),
            confidence: "high".into(),
            screen_action_redundant: Some(true),
        }],
        replacements: vec![ProposedTextReplacement {
            word_index: 0,
            expected_text: "今天".into(),
            replacement_text: "今日".into(),
            reason: None,
        }],
        zooms: None,
        redactions: Some(vec![good_red]),
    };
    let val = EditProposalEngine::validate(&prop, &pkg).unwrap();
    assert!(val.ok && val.fingerprint_matched, "errors={:?}", val.errors);

    let mut stale = prop.clone();
    stale.project_fingerprint = "0000".into();
    assert!(matches!(
        EditProposalEngine::submit(&stale, &pkg, false, false),
        Err(focuscut_core::agent::EditProposalError::FingerprintMismatch)
    ));
    assert_eq!(ProjectAuditor::audit(&pkg).unwrap().error_count, 0);
}
