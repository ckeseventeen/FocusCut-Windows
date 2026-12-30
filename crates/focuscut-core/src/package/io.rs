use crate::audio::PcmWaveFile;
use crate::model::{
    MouseEvent, MouseEventJsonl, Project, PrompterTelemetry, RedactionDocument, RedactionRegion,
    ScriptDocument, Track, Transcript,
};
use serde::Serialize;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum ProjectPackageError {
    #[error("missing file: {0}")]
    MissingFile(String),
    #[error("atomic rename failed for {path}: {reason}")]
    RenameFailed { path: String, reason: String },
    #[error("io error at {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("jsonl error: {0}")]
    Jsonl(#[from] crate::model::MouseEventJsonlError),
    #[error("wav error: {0}")]
    Wav(#[from] crate::audio::WavError),
}

#[derive(Debug, Clone)]
pub struct ProjectPackage {
    pub root: PathBuf,
}

impl ProjectPackage {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn project_json(&self) -> PathBuf {
        self.root.join("project.json")
    }
    pub fn timeline_json(&self) -> PathBuf {
        self.root.join("data").join("timeline.json")
    }
    pub fn transcript_json(&self) -> PathBuf {
        self.root.join("data").join("transcript.json")
    }
    pub fn mouse_events_jsonl(&self) -> PathBuf {
        self.root.join("data").join("mouse_events.jsonl")
    }
    pub fn script_json(&self) -> PathBuf {
        self.root.join("data").join("script.json")
    }
    pub fn prompter_telemetry_json(&self) -> PathBuf {
        self.root.join("data").join("prompter_telemetry.json")
    }
    pub fn redactions_json(&self) -> PathBuf {
        self.root.join("data").join("redactions.json")
    }
    pub fn expected_json(&self) -> PathBuf {
        self.root.join("expected.json")
    }
    pub fn media_dir(&self) -> PathBuf {
        self.root.join("media")
    }
    pub fn data_dir(&self) -> PathBuf {
        self.root.join("data")
    }
    pub fn history_dir(&self) -> PathBuf {
        self.root.join("timeline.history")
    }
    pub fn derived_dir(&self) -> PathBuf {
        self.root.join("derived")
    }
    pub fn proposals_dir(&self) -> PathBuf {
        self.derived_dir().join("proposals")
    }
    pub fn assets_dir(&self) -> PathBuf {
        self.root.join("assets")
    }
    pub fn track_path(&self, track: &Track) -> PathBuf {
        self.root.join(&track.file)
    }

    pub fn load_project(&self) -> Result<Project, ProjectPackageError> {
        let bytes = read_bytes(&self.project_json())?;
        Ok(serde_json::from_slice(&bytes)?)
    }

    pub fn load_timeline_data(&self) -> Result<Vec<u8>, ProjectPackageError> {
        read_bytes(&self.timeline_json())
    }

    pub fn load_timeline_or_default(
        &self,
        source_duration_us: i64,
    ) -> Result<crate::model::Timeline, ProjectPackageError> {
        let p = self.timeline_json();
        if !p.exists() {
            let segs = if source_duration_us > 0 {
                vec![crate::model::Segment::keep(
                    "seg_0001",
                    0,
                    source_duration_us,
                    crate::model::Layout::MacWithPip,
                    None,
                )]
            } else {
                Vec::new()
            };
            return Ok(crate::model::Timeline {
                schema_version: crate::constants::AppConstants::SCHEMA_VERSION,
                segments: segs,
                zooms: Vec::new(),
            });
        }
        let bytes = read_bytes(&p)?;
        Ok(serde_json::from_slice(&bytes)?)
    }

    pub fn load_transcript(&self) -> Result<Transcript, ProjectPackageError> {
        let bytes = read_bytes(&self.transcript_json())?;
        Ok(serde_json::from_slice(&bytes)?)
    }

    pub fn load_mouse_events(&self) -> Result<Vec<MouseEvent>, ProjectPackageError> {
        let text = String::from_utf8_lossy(&read_bytes(&self.mouse_events_jsonl())?).into_owned();
        Ok(MouseEventJsonl::decode(&text)?)
    }

    pub fn load_script(&self) -> Result<Option<ScriptDocument>, ProjectPackageError> {
        let p = self.script_json();
        if !p.exists() {
            return Ok(None);
        }
        Ok(Some(serde_json::from_slice(&read_bytes(&p)?)?))
    }

    pub fn load_prompter_telemetry(&self) -> Result<Option<PrompterTelemetry>, ProjectPackageError> {
        let p = self.prompter_telemetry_json();
        if !p.exists() {
            return Ok(None);
        }
        Ok(Some(serde_json::from_slice(&read_bytes(&p)?)?))
    }

    pub fn load_redactions(&self) -> Result<Vec<RedactionRegion>, ProjectPackageError> {
        let p = self.redactions_json();
        if !p.exists() {
            return Ok(Vec::new());
        }
        let doc: RedactionDocument = serde_json::from_slice(&read_bytes(&p)?)?;
        Ok(doc.regions)
    }

    pub fn load_wave(&self, track: &Track) -> Result<PcmWaveFile, ProjectPackageError> {
        let bytes = read_bytes(&self.track_path(track))?;
        Ok(PcmWaveFile::decode(&bytes)?)
    }

    pub fn load_expected(&self) -> Result<crate::audio::SampleExpectation, ProjectPackageError> {
        Ok(serde_json::from_slice(&read_bytes(&self.expected_json())?)?)
    }

    pub fn save_script(&self, script: &ScriptDocument) -> Result<(), ProjectPackageError> {
        self.write_json(script, &self.script_json())
    }

    pub fn save_prompter_telemetry(&self, t: &PrompterTelemetry) -> Result<(), ProjectPackageError> {
        self.write_json(t, &self.prompter_telemetry_json())
    }

    pub fn save_redactions(&self, regions: Vec<RedactionRegion>) -> Result<(), ProjectPackageError> {
        let doc = RedactionDocument {
            schema_version: crate::constants::AppConstants::SCHEMA_VERSION,
            regions,
        };
        self.write_json(&doc, &self.redactions_json())
    }

    /// Windows-safe atomic write: temp file in same directory -> sync_all -> drop -> retry rename.
    pub fn write_atomically(&self, data: &[u8], dest: &Path) -> Result<(), ProjectPackageError> {
        write_bytes_atomically(data, dest)
    }

    pub fn write_json<T: Serialize>(&self, value: &T, dest: &Path) -> Result<(), ProjectPackageError> {
        let bytes = serde_json::to_vec_pretty(value)?;
        self.write_atomically(&bytes, dest)
    }
}

pub fn read_bytes(path: &Path) -> Result<Vec<u8>, ProjectPackageError> {
    fs::read(path).map_err(|source| ProjectPackageError::Io {
        path: path.display().to_string(),
        source,
    })
}

pub fn write_bytes_atomically(data: &[u8], dest: &Path) -> Result<(), ProjectPackageError> {
    let dir = match dest.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    if dir != Path::new(".") {
        fs::create_dir_all(dir).map_err(|source| ProjectPackageError::Io {
            path: dir.display().to_string(),
            source,
        })?;
    }

    let file_name = dest
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".into());
    let temp = dir.join(format!(".{file_name}.{}.tmp", Uuid::new_v4()));

    {
        let mut f = File::create(&temp).map_err(|source| ProjectPackageError::Io {
            path: temp.display().to_string(),
            source,
        })?;
        f.write_all(data).map_err(|source| ProjectPackageError::Io {
            path: temp.display().to_string(),
            source,
        })?;
        let _ = f.sync_all();
    }

    let mut last_err = None;
    for attempt in 0..6 {
        match fs::rename(&temp, dest) {
            Ok(()) => return Ok(()),
            Err(err) => {
                // On Windows, antivirus/indexer handles can briefly hold target files open.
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

    let _ = fs::remove_file(&temp);
    Err(ProjectPackageError::RenameFailed {
        path: dest.display().to_string(),
        reason: last_err
            .map(|e| e.to_string())
            .unwrap_or_else(|| "unknown error".into()),
    })
}
