use crate::ffmpeg::{FfmpegError, FfmpegTools};
use focuscut_core::constants::AppConstants;
use focuscut_core::model::{
    Canvas, Layout, Project, ProjectState, Segment, Style, Timeline, Track, TrackType,
};
use focuscut_core::package::{MediaIntegrity, ProjectPackage, ProjectPackageError};
use chrono::Utc;
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportRole {
    MacScreen,
    IosScreen,
    Camera,
    Microphone,
    SystemAudio,
    Wallpaper,
}

impl ImportRole {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "screen" | "mac_screen" | "desktop" => Some(Self::MacScreen),
            "ios" | "ios_screen" | "mobile" => Some(Self::IosScreen),
            "camera" | "webcam" => Some(Self::Camera),
            "mic" | "microphone" | "audio" => Some(Self::Microphone),
            "system_audio" | "sys_audio" => Some(Self::SystemAudio),
            "wallpaper" => Some(Self::Wallpaper),
            _ => None,
        }
    }
}

#[derive(Debug, Error)]
pub enum MediaImportError {
    #[error("unsupported media file extension: {0}")]
    UnsupportedExtension(String),
    #[error("source file does not exist: {0}")]
    MissingSource(String),
    #[error("track role '{0}' already exists in this project")]
    DuplicateRole(String),
    #[error("ffmpeg error: {0}")]
    Ffmpeg(#[from] FfmpegError),
    #[error("package error: {0}")]
    Package(#[from] ProjectPackageError),
    #[error("integrity error: {0}")]
    Integrity(#[from] focuscut_core::package::MediaIntegrityError),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

const VIDEO_EXTS: &[&str] = &["mp4", "mov", "m4v", "mkv", "webm"];
const AUDIO_EXTS: &[&str] = &["wav", "m4a", "mp3", "aac", "flac", "aiff"];
const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp"];

pub struct MediaImporter;

impl MediaImporter {
    pub fn create_project_from_file(
        source: &Path,
        destination_root: &Path,
        tools: Option<&FfmpegTools>,
    ) -> Result<Project, MediaImportError> {
        if !source.is_file() {
            return Err(MediaImportError::MissingSource(source.display().to_string()));
        }
        let ext = ext_lower(source);
        let is_video = VIDEO_EXTS.contains(&ext.as_str());
        let is_audio = AUDIO_EXTS.contains(&ext.as_str());
        let is_image = IMAGE_EXTS.contains(&ext.as_str());
        if !is_video && !is_audio && !is_image {
            return Err(MediaImportError::UnsupportedExtension(ext));
        }

        let pkg = ProjectPackage::new(destination_root);
        for d in [pkg.media_dir(), pkg.data_dir(), pkg.history_dir(), pkg.derived_dir(), pkg.assets_dir()] {
            fs::create_dir_all(d)?;
        }

        let mut tracks = Vec::new();
        let mut width = 1920u32;
        let mut height = 1080u32;
        let mut fps = 30i32;
        let duration_us: i64;

        if is_video {
            let dest_name = format!("mac_screen.{ext}");
            let dest_path = pkg.media_dir().join(&dest_name);
            fs::copy(source, &dest_path)?;
            tracks.push(Track {
                id: "t_mac".into(),
                track_type: TrackType::MacScreen,
                device: Some("Imported Video".into()),
                file: format!("media/{dest_name}"),
                start_offset_us: 0,
            });

            if let Some(ff) = tools {
                let info = ff.probe(&dest_path)?;
                if info.width > 0 && info.height > 0 {
                    width = info.width;
                    height = info.height;
                }
                fps = info.fps;
                duration_us = info.duration_us.max(1_000_000);
                if info.has_audio {
                    let wav_path = pkg.media_dir().join("mic.wav");
                    ff.extract_wav_48k_pcm24(&dest_path, &wav_path)?;
                    tracks.push(Track {
                        id: "t_mic".into(),
                        track_type: TrackType::Microphone,
                        device: Some("Embedded Audio".into()),
                        file: "media/mic.wav".into(),
                        start_offset_us: 0,
                    });
                }
            } else {
                duration_us = AppConstants::DEFAULT_IMPORTED_IMAGE_DURATION_US;
            }
        } else if is_audio {
            let probe_target = if ext != "wav" {
                if let Some(ff) = tools {
                    let wav_path = pkg.media_dir().join("mic.wav");
                    ff.extract_wav_48k_pcm24(source, &wav_path)?;
                    tracks.push(Track {
                        id: "t_mic".into(),
                        track_type: TrackType::Microphone,
                        device: Some("Imported Audio".into()),
                        file: "media/mic.wav".into(),
                        start_offset_us: 0,
                    });
                    wav_path
                } else {
                    let dest_name = format!("mic.{ext}");
                    let dest_path = pkg.media_dir().join(&dest_name);
                    fs::copy(source, &dest_path)?;
                    tracks.push(Track {
                        id: "t_mic".into(),
                        track_type: TrackType::Microphone,
                        device: Some("Imported Audio".into()),
                        file: format!("media/{dest_name}"),
                        start_offset_us: 0,
                    });
                    dest_path
                }
            } else {
                let dest_name = format!("mic.{ext}");
                let dest_path = pkg.media_dir().join(&dest_name);
                fs::copy(source, &dest_path)?;
                tracks.push(Track {
                    id: "t_mic".into(),
                    track_type: TrackType::Microphone,
                    device: Some("Imported Audio".into()),
                    file: format!("media/{dest_name}"),
                    start_offset_us: 0,
                });
                dest_path
            };
            duration_us = if let Some(ff) = tools {
                ff.probe(&probe_target)?.duration_us.max(1_000_000)
            } else {
                AppConstants::DEFAULT_IMPORTED_IMAGE_DURATION_US
            };
        } else {
            let dest_name = format!("mac_screen.{ext}");
            let dest_path = pkg.media_dir().join(&dest_name);
            fs::copy(source, &dest_path)?;
            if let Ok(img) = image::open(&dest_path) {
                width = img.width().max(1);
                height = img.height().max(1);
            }
            tracks.push(Track {
                id: "t_mac".into(),
                track_type: TrackType::MacScreen,
                device: Some("Imported Image".into()),
                file: format!("media/{dest_name}"),
                start_offset_us: 0,
            });
            duration_us = AppConstants::DEFAULT_IMPORTED_IMAGE_DURATION_US;
        }

        let project = Project {
            schema_version: AppConstants::SCHEMA_VERSION,
            created_at: Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            state: ProjectState::Ready,
            canvas: Canvas { width, height, fps },
            style: Style::new("gradient_midnight", 64, 20, "blur_background", true),
            tracks,
            source_duration_us: duration_us,
        };
        let timeline = Timeline {
            schema_version: AppConstants::SCHEMA_VERSION,
            segments: vec![Segment::keep(
                "seg_0001",
                0,
                duration_us,
                Layout::MacWithPip,
                Some("完整片段".into()),
            )],
            zooms: Vec::new(),
        };
        pkg.write_json(&project, &pkg.project_json())?;
        pkg.write_json(&timeline, &pkg.timeline_json())?;
        pkg.write_atomically(b"", &pkg.mouse_events_jsonl())?;
        MediaIntegrity::record_checksums(&pkg)?;
        Ok(project)
    }

    pub fn attach_media(
        pkg: &ProjectPackage,
        source: &Path,
        role: ImportRole,
        tools: Option<&FfmpegTools>,
    ) -> Result<Project, MediaImportError> {
        if !source.is_file() {
            return Err(MediaImportError::MissingSource(source.display().to_string()));
        }
        let ext = ext_lower(source);
        let mut project = pkg.load_project()?;

        if role == ImportRole::Wallpaper {
            if !IMAGE_EXTS.contains(&ext.as_str()) {
                return Err(MediaImportError::UnsupportedExtension(ext));
            }
            fs::create_dir_all(pkg.assets_dir())?;
            let filename = format!("wallpaper_{}.{}", uuid::Uuid::new_v4().simple(), ext);
            let dest = pkg.assets_dir().join(&filename);
            fs::copy(source, &dest)?;
            project.style.wallpaper = format!("assets/{filename}");
            pkg.write_json(&project, &pkg.project_json())?;
            return Ok(project);
        }

        let (track_id, track_type, base_name) = match role {
            ImportRole::MacScreen => ("t_mac", TrackType::MacScreen, "mac_screen"),
            ImportRole::IosScreen => ("t_ios", TrackType::IosScreen, "ios_screen"),
            ImportRole::Camera => ("t_cam", TrackType::Camera, "camera"),
            ImportRole::Microphone => ("t_mic", TrackType::Microphone, "mic"),
            ImportRole::SystemAudio => ("t_sys", TrackType::SystemAudio, "sys_audio"),
            ImportRole::Wallpaper => unreachable!(),
        };
        if project.tracks.iter().any(|t| t.track_type == track_type) {
            return Err(MediaImportError::DuplicateRole(track_type.as_str().into()));
        }

        let is_audio_role = matches!(role, ImportRole::Microphone | ImportRole::SystemAudio);
        if is_audio_role && !AUDIO_EXTS.contains(&ext.as_str()) && !VIDEO_EXTS.contains(&ext.as_str()) {
            return Err(MediaImportError::UnsupportedExtension(ext));
        }
        if !is_audio_role && !VIDEO_EXTS.contains(&ext.as_str()) && !IMAGE_EXTS.contains(&ext.as_str()) {
            return Err(MediaImportError::UnsupportedExtension(ext));
        }

        fs::create_dir_all(pkg.media_dir())?;
        let rel_path: String;
        if is_audio_role && ext != "wav" {
            if let Some(ff) = tools {
                let dest = pkg.media_dir().join(format!("{base_name}.wav"));
                ff.extract_wav_48k_pcm24(source, &dest)?;
                rel_path = format!("media/{base_name}.wav");
            } else {
                let dest = pkg.media_dir().join(format!("{base_name}.{ext}"));
                fs::copy(source, &dest)?;
                rel_path = format!("media/{base_name}.{ext}");
            }
        } else {
            let dest = pkg.media_dir().join(format!("{base_name}.{ext}"));
            fs::copy(source, &dest)?;
            rel_path = format!("media/{base_name}.{ext}");
        }

        project.tracks.push(Track {
            id: track_id.into(),
            track_type,
            device: Some(
                source
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "Imported".into()),
            ),
            file: rel_path,
            start_offset_us: 0,
        });
        pkg.write_json(&project, &pkg.project_json())?;
        MediaIntegrity::record_checksums(pkg)?;
        Ok(project)
    }
}

fn ext_lower(path: &Path) -> String {
    path.extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default()
}

pub fn unique_project_dir(workspace: &Path, stem: &str) -> PathBuf {
    let clean: String = stem
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let base = clean.trim().trim_matches('.');
    let base = if base.is_empty() { "Project" } else { base };
    let first = workspace.join(format!("{base}.focuscut"));
    if !first.exists() {
        return first;
    }
    for i in 2..999 {
        let cand = workspace.join(format!("{base}_{i}.focuscut"));
        if !cand.exists() {
            return cand;
        }
    }
    workspace.join(format!("{base}_{}.focuscut", uuid::Uuid::new_v4().simple()))
}
