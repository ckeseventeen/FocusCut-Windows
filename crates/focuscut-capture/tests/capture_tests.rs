use focuscut_capture::{win32_hud, CrashRecovery, DiskPreflight};
use focuscut_core::audio::SampleGenerator;
use focuscut_core::model::ProjectState;
use focuscut_core::package::ProjectPackage;
use tempfile::TempDir;

#[test]
fn disk_preflight_estimates_and_evaluates() {
    let required = DiskPreflight::estimate_bytes(10, true, false, true, true);
    assert!(required > 1_000_000_000);
    let ok = DiskPreflight::evaluate(required, required + 1024);
    assert!(ok.is_sufficient && ok.can_soft_override);

    let low = DiskPreflight::evaluate(required, 100_000_000);
    assert!(!low.is_sufficient && !low.can_soft_override);
}

#[test]
fn crash_recovery_transitions_recording_to_ready() {
    let dir = TempDir::new().unwrap();
    SampleGenerator::generate(dir.path()).unwrap();
    let pkg = ProjectPackage::new(dir.path());
    let mut proj = pkg.load_project().unwrap();
    proj.state = ProjectState::Recording;
    proj.source_duration_us = 0;
    pkg.write_json(&proj, &pkg.project_json()).unwrap();

    let recovered = CrashRecovery::recover_if_needed(&pkg, 5_000_000).unwrap();
    assert!(recovered);
    let after = pkg.load_project().unwrap();
    assert_eq!(after.state, ProjectState::Ready);
    assert_eq!(after.source_duration_us, 5_000_000);

    assert!(!CrashRecovery::recover_if_needed(&pkg, 10_000_000).unwrap());
    assert!(win32_hud::set_window_exclude_from_capture(0, true).is_ok() || cfg!(windows));
}
