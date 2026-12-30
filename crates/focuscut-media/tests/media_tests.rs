use focuscut_core::model::{
    Easing, Layout, MouseEvent, MouseEventType, Segment, Style, TargetPoint, Timeline, Track,
    TrackType,
};
use focuscut_core::package::{MediaIntegrity, ProjectPackage};
use focuscut_core::subtitles::SubtitleCue;
use focuscut_media::{
    CompositorResources, ExportFormat, ExportOptions, ExportService, FfmpegTools,
    FrameAuditRenderer, FrameCompositor, MediaImporter,
};
use image::{Rgba, RgbaImage};
use std::fs;
use std::process::Command;
use tempfile::TempDir;

#[test]
fn import_real_mp4_verify_integrity_and_export_all_formats() {
    let tools = FfmpegTools::locate(None).expect("ffmpeg must be installed");
    let dir = TempDir::new().unwrap();
    let input_mp4 = dir.path().join("input_demo.mp4");

    // Generate a 2-second 320x180 MP4 with audio tone using ffmpeg.
    let status = Command::new(&tools.ffmpeg)
        .args([
            "-y", "-hide_banner", "-loglevel", "error",
            "-f", "lavfi", "-i", "testsrc=duration=2:size=320x180:rate=30",
            "-f", "lavfi", "-i", "sine=frequency=440:duration=2",
            "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest",
        ])
        .arg(&input_mp4)
        .status()
        .expect("spawn ffmpeg");
    assert!(status.success(), "failed to generate synthetic test MP4");

    let proj_dir = dir.path().join("Imported.focuscut");
    let proj = MediaImporter::create_project_from_file(&input_mp4, &proj_dir, Some(&tools))
        .expect("import MP4");
    assert!(proj.source_duration_us >= 1_800_000);
    assert!(proj.tracks.len() >= 2);

    let pkg = ProjectPackage::new(&proj_dir);
    MediaIntegrity::verify(&pkg).expect("D4 integrity must pass right after import");

    let out_mp4 = proj_dir.join("derived/out.mp4");
    let mp4_meas = ExportService::export(
        &pkg,
        &ExportOptions {
            format: ExportFormat::Mp4,
            preset: "1080p".into(),
            output_path: out_mp4.clone(),
            normalize_loudness: true,
            fps_override: Some(15),
            max_gif_frames: None,
        },
        Some(&tools),
    )
    .expect("MP4 export");
    assert!(mp4_meas.ok && mp4_meas.bytes > 0);
    let probed = tools.probe(&out_mp4).expect("probe exported MP4");
    assert!(probed.has_video && probed.has_audio);
    assert_eq!(probed.width, 1920);
    assert_eq!(probed.height, 1080);

    let out_gif = proj_dir.join("derived/out.gif");
    let gif_meas = ExportService::export(
        &pkg,
        &ExportOptions {
            format: ExportFormat::Gif,
            preset: "1080p".into(),
            output_path: out_gif.clone(),
            normalize_loudness: false,
            fps_override: Some(10),
            max_gif_frames: None,
        },
        Some(&tools),
    )
    .expect("GIF export");
    assert!(gif_meas.ok && gif_meas.bytes > 0);

    let frame_png = proj_dir.join("derived/frame.png");
    let fr = FrameAuditRenderer::export_frame(&pkg, 500_000, false, false, &frame_png, Some(&tools))
        .expect("frame export");
    assert!(fr.width == 960 && frame_png.exists());

    let sb_png = proj_dir.join("derived/sb.png");
    let sb = FrameAuditRenderer::export_storyboard(&pkg, 0, 1_500_000, 500_000, &sb_png, Some(&tools))
        .expect("storyboard export");
    assert!(sb.frame_count >= 2 && sb_png.exists());

    // Refuse writing export inside media/
    let bad_out = pkg.media_dir().join("forbidden.mp4");
    assert!(ExportService::validate_output_path(&pkg, &bad_out).is_err());

    MediaIntegrity::verify(&pkg).expect("D4 integrity must remain unchanged after all exports");
}

#[test]
fn compositor_renders_subtitle_keystroke_text_and_ios_bezel() {
    let dir = TempDir::new().unwrap();
    let mut style = Style::new("solid_dark", 40, 16, "off", true);
    style.subtitles_burn_enabled = true;
    style.keystroke_overlay_enabled = true;
    let timeline = Timeline {
        schema_version: 1,
        segments: vec![Segment::keep("seg_0001", 0, 5_000_000, Layout::MacWithPip, None)],
        zooms: vec![],
    };
    let events = vec![MouseEvent {
        t_us: 1_000_000,
        event_type: MouseEventType::KeyDown,
        x: 0.5,
        y: 0.5,
        delta_y: None,
        key_combo: Some("Ctrl+K".into()),
    }];
    let cue = SubtitleCue {
        id: "cue_0001".into(),
        index: 1,
        source_start_us: 0,
        source_end_us: 3_000_000,
        output_start_us: 0,
        output_end_us: 3_000_000,
        text: "测试字幕 FocusCut".into(),
        word_indices: vec![],
        average_confidence: 0.99,
        warnings: vec![],
    };
    let res = CompositorResources::build(&events, dir.path(), &style);
    let mut plain_style = style.clone();
    plain_style.subtitles_burn_enabled = false;
    plain_style.keystroke_overlay_enabled = false;

    let base = FrameCompositor::render_frame(
        640, 360, 1_100_000, &plain_style, &timeline, None, None, &events, &[], None, &res, true,
    );
    let with_text = FrameCompositor::render_frame(
        640, 360, 1_100_000, &style, &timeline, None, None, &events, &[], Some(&cue), &res, true,
    );

    // Count bright glyph pixels in subtitle region (bottom band) and keystroke band.
    let bright_sub = (0..640)
        .flat_map(|x| (310..355).map(move |y| (x, y)))
        .filter(|&(x, y)| with_text.get_pixel(x, y)[0] > 200 && base.get_pixel(x, y)[0] < 100)
        .count();
    let bright_key = (200..440)
        .flat_map(|x| (260..325).map(move |y| (x, y)))
        .filter(|&(x, y)| with_text.get_pixel(x, y)[0] > 200 && base.get_pixel(x, y)[0] < 100)
        .count();
    assert!(bright_sub > 10, "expected rendered subtitle glyph pixels, got {bright_sub}");
    assert!(bright_key > 10, "expected rendered keystroke glyph pixels, got {bright_key}");

    // Verify iOS showcase bezel frames screen narrowly rather than full 16:9 width.
    let ios_tl = Timeline {
        schema_version: 1,
        segments: vec![Segment::keep("seg_0001", 0, 5_000_000, Layout::IosShowcase, None)],
        zooms: vec![],
    };
    let white_screen = RgbaImage::from_pixel(300, 600, Rgba([255, 255, 255, 255]));
    let ios_frame = FrameCompositor::render_frame(
        640, 360, 500_000, &plain_style, &ios_tl, Some(&white_screen), None, &[], &[], None, &res, true,
    );
    assert!(ios_frame.get_pixel(80, 180)[0] < 60, "outer left side must show dark wallpaper, not wide screen");
    assert!(ios_frame.get_pixel(320, 180)[0] > 240, "center must show iOS screen content");

    // Verify cursor stays zoomed near the left edge when zooming onto (0.2, 0.5).
    let zoom_tl = Timeline {
        schema_version: 1,
        segments: vec![Segment::keep("seg_0001", 0, 5_000_000, Layout::MacWithPip, None)],
        zooms: vec![focuscut_core::model::Zoom {
            id: "z1".into(),
            source_start_us: 0,
            source_end_us: 5_000_000,
            target_point: TargetPoint { x: 0.2, y: 0.5 },
            scale: 2.0,
            easing: Easing::Spring,
        }],
    };
    let bg = RgbaImage::from_pixel(640, 360, Rgba([20, 20, 20, 255]));
    let cursor_ev = vec![MouseEvent {
        t_us: 2_500_000,
        event_type: MouseEventType::Move,
        x: 0.2,
        y: 0.5,
        delta_y: None,
        key_combo: None,
    }];
    let res_z = CompositorResources::build(&cursor_ev, dir.path(), &plain_style);
    let zoomed = FrameCompositor::render_frame(
        640, 360, 2_500_000, &plain_style, &zoom_tl, Some(&bg), None, &cursor_ev, &[], None, &res_z, false,
    );
    let cursor_pixels = (100..220)
        .flat_map(|x| (160..210).map(move |y| (x, y)))
        .filter(|&(x, y)| zoomed.get_pixel(x, y)[0] > 230)
        .count();
    assert!(cursor_pixels > 0, "cursor must remain locked at zoomed target x=0.2");
}

#[test]
fn non_wav_audio_import_avoids_orphan_file_and_cut_preview_clamps_short_audio() {
    let tools = FfmpegTools::locate(None).expect("ffmpeg must be installed");
    let dir = TempDir::new().unwrap();
    let src_mp3 = dir.path().join("voice.mp3");
    let st = Command::new(&tools.ffmpeg)
        .args([
            "-y", "-hide_banner", "-loglevel", "error",
            "-f", "lavfi", "-i", "sine=frequency=440:duration=1",
        ])
        .arg(&src_mp3)
        .status()
        .unwrap();
    assert!(st.success());

    let proj_dir = dir.path().join("Audio.focuscut");
    MediaImporter::create_project_from_file(&src_mp3, &proj_dir, Some(&tools)).unwrap();
    let media_files: Vec<_> = fs::read_dir(proj_dir.join("media"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(media_files, vec!["mic.wav"], "must not leave orphan mic.mp3 behind");

    // Force a timeline longer than the 1s WAV and confirm cut_preview doesn't panic.
    let pkg = ProjectPackage::new(&proj_dir);
    let mut proj = pkg.load_project().unwrap();
    proj.source_duration_us = 10_000_000;
    pkg.write_json(&proj, &pkg.project_json()).unwrap();
    let tl = Timeline {
        schema_version: 1,
        segments: vec![
            Segment::keep("seg_0001", 0, 8_000_000, Layout::MacWithPip, None),
            Segment::cut("seg_0002", 8_000_000, 10_000_000, Some("tail".into())),
        ],
        zooms: vec![],
    };
    pkg.write_json(&tl, &pkg.timeline_json()).unwrap();
    let seam = proj_dir.join("derived/seam.wav");
    FrameAuditRenderer::export_cut_preview_wav(&pkg, 0, &seam).expect("short audio seam preview");
    assert!(seam.exists());

    // Confirm GIF export supports >90 frames without silent truncation.
    let gif_out = proj_dir.join("derived/long.gif");
    let _ = Track {
        id: "t_dummy".into(),
        track_type: TrackType::Camera,
        device: None,
        file: "media/none.mp4".into(),
        start_offset_us: 0,
    };
    let meas = ExportService::export(
        &pkg,
        &ExportOptions {
            format: ExportFormat::Gif,
            preset: "1080p".into(),
            output_path: gif_out,
            normalize_loudness: false,
            fps_override: Some(12),
            max_gif_frames: None,
        },
        Some(&tools),
    )
    .unwrap();
    assert!(meas.frame_count > 90, "expected >90 frames (8s * 12fps = 96), got {}", meas.frame_count);
}

#[cfg(windows)]
#[test]
fn windows_credential_manager_round_trip() {
    use focuscut_media::SecretStore;
    let account = "focuscut_ci_test_account";
    let secret = "sk-test-focuscut-windows-123";
    SecretStore::save(account, secret).expect("CredWriteW");
    assert_eq!(SecretStore::load(account).unwrap().as_deref(), Some(secret));
    SecretStore::delete(account).expect("CredDeleteW");
    assert_eq!(SecretStore::load(account).unwrap(), None);
}
