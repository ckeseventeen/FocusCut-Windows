use crate::package::io::{ProjectPackage, ProjectPackageError};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use thiserror::Error;

const MANIFEST_FILENAME: &str = "media_checksums.json";
const CHUNK_SIZE: usize = 1_048_576;

#[derive(Debug, Error)]
pub enum MediaIntegrityError {
    #[error("missing derived/media_checksums.json manifest")]
    MissingChecksumManifest,
    #[error("missing original media file: {0}")]
    MissingMediaFile(String),
    #[error("invalid manifest path: {0}")]
    InvalidManifestPath(String),
    #[error("unexpected file inside media/: {0}")]
    UnexpectedMediaFile(String),
    #[error("original media {file} tampered (expected {expected:.12}..., actual {actual:.12}...)")]
    ChecksumMismatch {
        file: String,
        expected: String,
        actual: String,
    },
    #[error("package error: {0}")]
    Package(#[from] ProjectPackageError),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
}

pub struct MediaIntegrity;

impl MediaIntegrity {
    pub fn manifest_path(package: &ProjectPackage) -> PathBuf {
        package.derived_dir().join(MANIFEST_FILENAME)
    }

    pub fn compute_checksums(package: &ProjectPackage) -> Result<BTreeMap<String, String>, MediaIntegrityError> {
        let dir = package.media_dir();
        if !dir.exists() {
            return Ok(BTreeMap::new());
        }
        let mut files = Vec::new();
        for entry in fs::read_dir(&dir)? {
            let path = entry?.path();
            if path.is_file()
                && !path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .is_some_and(|n| n.starts_with('.'))
            {
                files.push(path);
            }
        }
        files.sort();
        let mut result = BTreeMap::new();
        for file in files {
            if let Some(name) = file.file_name().and_then(|s| s.to_str()) {
                let rel = format!("media/{name}");
                result.insert(rel, sha256_hex(&file)?);
            }
        }
        Ok(result)
    }

    pub fn record_checksums(package: &ProjectPackage) -> Result<BTreeMap<String, String>, MediaIntegrityError> {
        let checksums = Self::compute_checksums(package)?;
        package.write_json(&checksums, &Self::manifest_path(package))?;
        Ok(checksums)
    }

    pub fn verify(package: &ProjectPackage) -> Result<(), MediaIntegrityError> {
        let manifest = Self::manifest_path(package);
        if !manifest.exists() {
            return Err(MediaIntegrityError::MissingChecksumManifest);
        }
        let expected: BTreeMap<String, String> = serde_json::from_slice(&fs::read(&manifest)?)?;
        let actual = Self::compute_checksums(package)?;
        let media_root = fs::canonicalize(package.media_dir())
            .unwrap_or_else(|_| package.media_dir());

        for (rel, exp_hash) in &expected {
            if !rel.starts_with("media/")
                || rel.contains("..")
                || rel.contains('\\')
                || rel.starts_with('/')
            {
                return Err(MediaIntegrityError::InvalidManifestPath(rel.clone()));
            }
            let target = package.root.join(rel);
            if let Ok(canon) = fs::canonicalize(&target) {
                if !canon.starts_with(&media_root) {
                    return Err(MediaIntegrityError::InvalidManifestPath(rel.clone()));
                }
            }
            let Some(act_hash) = actual.get(rel) else {
                return Err(MediaIntegrityError::MissingMediaFile(rel.clone()));
            };
            if act_hash != exp_hash {
                return Err(MediaIntegrityError::ChecksumMismatch {
                    file: rel.clone(),
                    expected: exp_hash.clone(),
                    actual: act_hash.clone(),
                });
            }
        }

        for act_file in actual.keys() {
            if !expected.contains_key(act_file) {
                return Err(MediaIntegrityError::UnexpectedMediaFile(act_file.clone()));
            }
        }
        Ok(())
    }
}

pub fn sha256_hex(path: &Path) -> Result<String, std::io::Error> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; CHUNK_SIZE];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}
