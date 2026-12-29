use focuscut_core::audio::{
    AudioCrossfadeRenderer, AudioLoudnessNormalizer, AudioMixSource, NormalizationReport,
};
use focuscut_core::model::{Project, Timeline, TrackType};
use focuscut_core::package::{write_bytes_atomically, ProjectPackage, ProjectPackageError};
use std::fs;
use std::path::Path;
use std::thread;
use std::time::Duration;

pub fn render_mixed_audio(
    pkg: &ProjectPackage,
    project: &Project,
    timeline: &Timeline,
    normalize_loudness: bool,
    out_wav: &Path,
) -> Result<Option<NormalizationReport>, ProjectPackageError> {
    let mut loaded = Vec::new();
    for track in &project.tracks {
        let is_audio = matches!(track.track_type, TrackType::Microphone | TrackType::SystemAudio);
        if !is_audio || !track.file.to_lowercase().ends_with(".wav") {
            continue;
        }
        let muted = if track.track_type == TrackType::Microphone {
            project.style.mic_muted
        } else {
            project.style.system_audio_muted
        };
        let gain = if muted {
            0.0
        } else if track.track_type == TrackType::Microphone {
            project.style.mic_volume
        } else {
            project.style.system_audio_volume
        };
        if let Ok(wave) = pkg.load_wave(track) {
            loaded.push((wave, track.start_offset_us, gain));
        }
    }
    if loaded.is_empty() {
        return Ok(None);
    }
    let sources: Vec<AudioMixSource<'_>> = loaded
        .iter()
        .map(|(w, off, g)| AudioMixSource {
            wave: w,
            start_offset_us: *off,
            gain: *g,
        })
        .collect();
    let mixed = AudioCrossfadeRenderer::render(timeline, &sources);
    let (final_wave, report) = if normalize_loudness {
        let (nw, rep) = AudioLoudnessNormalizer::normalize_default(&mixed);
        (nw, Some(rep))
    } else {
        (mixed, None)
    };
    write_bytes_atomically(&final_wave.encode(), out_wav)?;
    Ok(report)
}

/// Windows-safe atomic rename retry helper (handles transient Defender/indexer file locks).
pub fn rename_replacing(temp: &Path, dest: &Path) -> std::io::Result<()> {
    let mut last_err = None;
    for attempt in 0..6 {
        match fs::rename(temp, dest) {
            Ok(()) => return Ok(()),
            Err(err) => {
                let retryable = cfg!(windows)
                    && matches!(
                        err.kind(),
                        std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::AlreadyExists
                    );
                last_err = Some(err);
                if retryable && attempt < 5 {
                    thread::sleep(Duration::from_millis(15));
                    continue;
                }
                break;
            }
        }
    }
    let _ = fs::remove_file(temp);
    Err(last_err.unwrap_or_else(|| std::io::Error::other("rename failed")))
}
