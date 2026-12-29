use focuscut_core::package::MediaIntegrity;
use focuscut_core::package::ProjectPackage;
use focuscut_media::{
    ExportFormat, ExportOptions, ExportService, FfmpegTools, FrameAuditRenderer, MediaImporter,
};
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
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=2:size=320x180:rate=30",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:duration=2",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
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
        },
        Some(&tools),
    )
    .expect("MP4 export");
    assert!(mp4_meas.ok && mp4_meas.bytes > 0);
    let probed = tools.probe(&out_mp4).expect("probe exported MP4");
    assert!(probed.has_video && probed.has_audio);

    let out_gif = proj_dir.join("derived/out.gif");
    let gif_meas = ExportService::export(
        &pkg,
        &ExportOptions {
            format: ExportFormat::Gif,
            preset: "1080p".into(),
            output_path: out_gif.clone(),
            normalize_loudness: false,
            fps_override: Some(10),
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
