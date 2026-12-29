use crate::constants::AppConstants;
use crate::edl::{EdlValidationError, EdlValidator};
use crate::model::Timeline;
use crate::package::io::{ProjectPackage, ProjectPackageError};
use chrono::Utc;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum SnapshotError {
    #[error("EDL validation failed: {0:?}")]
    ValidationFailed(Vec<EdlValidationError>),
    #[error("nothing to undo")]
    NothingToUndo,
    #[error("nothing to redo")]
    NothingToRedo,
    #[error("missing data/timeline.json")]
    MissingTimelineFile,
    #[error("package error: {0}")]
    Package(#[from] ProjectPackageError),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
}

/// Atomic snapshot store backing undo/redo via `timeline.history/` (D5 + D8).
pub struct TimelineSnapshotStore {
    pub package: ProjectPackage,
    pub retention_count: usize,
    redo_stack: Mutex<Vec<Vec<u8>>>,
}

impl TimelineSnapshotStore {
    pub fn new(package: ProjectPackage) -> Self {
        Self::with_retention(package, AppConstants::SNAPSHOT_RETENTION_COUNT)
    }

    pub fn with_retention(package: ProjectPackage, retention_count: usize) -> Self {
        Self {
            package,
            retention_count: retention_count.max(1),
            redo_stack: Mutex::new(Vec::new()),
        }
    }

    pub fn list_snapshots(&self) -> Result<Vec<PathBuf>, SnapshotError> {
        let _guard = self.redo_stack.lock().unwrap_or_else(|e| e.into_inner());
        self.list_unlocked()
    }

    pub fn can_undo(&self) -> bool {
        self.list_snapshots().is_ok_and(|s| !s.is_empty())
    }

    pub fn can_redo(&self) -> bool {
        let guard = self.redo_stack.lock().unwrap_or_else(|e| e.into_inner());
        !guard.is_empty()
    }

    pub fn commit(&self, candidate: &Timeline, source_duration_us: i64) -> Result<Vec<u8>, SnapshotError> {
        let encoded = serde_json::to_vec_pretty(candidate)?;
        let validation = EdlValidator::validate_bytes(&encoded, source_duration_us);
        if !validation.is_valid {
            return Err(SnapshotError::ValidationFailed(validation.errors));
        }

        let mut redo = self.redo_stack.lock().unwrap_or_else(|e| e.into_inner());
        let tl_path = self.package.timeline_json();
        let created_snapshot = if tl_path.exists() {
            let prev_bytes = fs::read(&tl_path)?;
            Some(self.write_snapshot_unlocked(&prev_bytes)?)
        } else {
            None
        };

        if let Err(err) = self.package.write_atomically(&encoded, &tl_path) {
            if let Some(snap) = created_snapshot {
                let _ = fs::remove_file(snap);
            }
            return Err(err.into());
        }

        if created_snapshot.is_some() {
            self.prune_unlocked()?;
        }
        redo.clear();
        Ok(encoded)
    }

    pub fn undo(&self) -> Result<(Vec<u8>, Timeline), SnapshotError> {
        let mut redo = self.redo_stack.lock().unwrap_or_else(|e| e.into_inner());
        let snaps = self.list_unlocked()?;
        let latest = snaps.last().ok_or(SnapshotError::NothingToUndo)?.clone();
        let tl_path = self.package.timeline_json();
        if !tl_path.exists() {
            return Err(SnapshotError::MissingTimelineFile);
        }

        let current_bytes = fs::read(&tl_path)?;
        let restored_bytes = fs::read(&latest)?;
        let decoded: Timeline = serde_json::from_slice(&restored_bytes)?;

        self.package.write_atomically(&restored_bytes, &tl_path)?;
        fs::remove_file(&latest)?;
        redo.push(current_bytes);
        Ok((restored_bytes, decoded))
    }

    pub fn redo(&self) -> Result<(Vec<u8>, Timeline), SnapshotError> {
        let mut redo = self.redo_stack.lock().unwrap_or_else(|e| e.into_inner());
        let next_bytes = redo.last().ok_or(SnapshotError::NothingToRedo)?.clone();
        let decoded: Timeline = serde_json::from_slice(&next_bytes)?;

        let tl_path = self.package.timeline_json();
        let created_snapshot = if tl_path.exists() {
            let current_bytes = fs::read(&tl_path)?;
            Some(self.write_snapshot_unlocked(&current_bytes)?)
        } else {
            None
        };

        if let Err(err) = self.package.write_atomically(&next_bytes, &tl_path) {
            if let Some(snap) = created_snapshot {
                let _ = fs::remove_file(snap);
            }
            return Err(err.into());
        }

        if created_snapshot.is_some() {
            self.prune_unlocked()?;
        }
        redo.pop();
        Ok((next_bytes, decoded))
    }

    fn list_unlocked(&self) -> Result<Vec<PathBuf>, SnapshotError> {
        let dir = self.package.history_dir();
        if !dir.exists() {
            return Ok(Vec::new());
        }
        let mut items = Vec::new();
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            if path.extension().and_then(|s| s.to_str()) == Some("json")
                && !path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .is_some_and(|n| n.starts_with('.'))
            {
                items.push(path);
            }
        }
        items.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
        Ok(items)
    }

    fn write_snapshot_unlocked(&self, bytes: &[u8]) -> Result<PathBuf, SnapshotError> {
        let dir = self.package.history_dir();
        fs::create_dir_all(&dir)?;
        let existing = self.list_unlocked()?;
        let next_seq = existing
            .last()
            .and_then(|p| p.file_name().and_then(|s| s.to_str()))
            .and_then(parse_seq)
            .unwrap_or(0)
            + 1;
        let ts_ms = Utc::now().timestamp_millis();
        let dest = dir.join(format!("{next_seq:06}_{ts_ms}.json"));
        self.package.write_atomically(bytes, &dest)?;
        Ok(dest)
    }

    fn prune_unlocked(&self) -> Result<(), SnapshotError> {
        let items = self.list_unlocked()?;
        if items.len() > self.retention_count {
            let overflow = items.len() - self.retention_count;
            for stale in &items[..overflow] {
                fs::remove_file(stale)?;
            }
        }
        Ok(())
    }
}

fn parse_seq(filename: &str) -> Option<usize> {
    filename.split('_').next()?.parse().ok()
}
