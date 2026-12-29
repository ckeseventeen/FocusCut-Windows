use focuscut_core::constants::AppConstants;
use focuscut_core::package::{write_bytes_atomically, ProjectPackage, TimelineSnapshotStore};
use focuscut_media::OpenAiCompatibleClient;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub workspace_directory: String,
    pub llm_endpoint: String,
    pub llm_model: String,
    pub transcription_language: String,
    pub ffmpeg_path: Option<String>,
    pub whisper_binary_path: Option<String>,
    pub whisper_model_path: Option<String>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            workspace_directory: default_workspace_dir().display().to_string(),
            llm_endpoint: AppConstants::DEFAULT_LLM_ENDPOINT.into(),
            llm_model: AppConstants::DEFAULT_LLM_MODEL.into(),
            transcription_language: "zh-CN".into(),
            ffmpeg_path: None,
            whisper_binary_path: None,
            whisper_model_path: None,
        }
    }
}

pub struct AppState {
    pub settings: Mutex<AppSettings>,
    pub settings_path: PathBuf,
    pub active_package: Mutex<Option<ProjectPackage>>,
    pub active_store: Mutex<Option<Arc<TimelineSnapshotStore>>>,
    pub llm_client: OpenAiCompatibleClient,
}

impl AppState {
    pub fn init() -> Self {
        let settings_path = config_dir().join("settings.json");
        let settings = fs::read(&settings_path)
            .ok()
            .and_then(|b| serde_json::from_slice::<AppSettings>(&b).ok())
            .unwrap_or_default();
        let _ = fs::create_dir_all(&settings.workspace_directory);
        Self {
            settings: Mutex::new(settings),
            settings_path,
            active_package: Mutex::new(None),
            active_store: Mutex::new(None),
            llm_client: OpenAiCompatibleClient::new(),
        }
    }

    pub fn current_settings(&self) -> AppSettings {
        self.settings.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn save_settings(&self, next: AppSettings) -> Result<(), String> {
        fs::create_dir_all(&next.workspace_directory)
            .map_err(|e| format!("failed to create workspace directory: {e}"))?;
        let bytes = serde_json::to_vec_pretty(&next).map_err(|e| e.to_string())?;
        write_bytes_atomically(&bytes, &self.settings_path).map_err(|e| e.to_string())?;
        *self.settings.lock().unwrap_or_else(|e| e.into_inner()) = next;
        Ok(())
    }

    pub fn workspace_path(&self) -> PathBuf {
        PathBuf::from(self.current_settings().workspace_directory)
    }

    pub fn set_active_package(&self, pkg: ProjectPackage) -> Arc<TimelineSnapshotStore> {
        let store = Arc::new(TimelineSnapshotStore::new(pkg.clone()));
        *self.active_package.lock().unwrap_or_else(|e| e.into_inner()) = Some(pkg);
        *self.active_store.lock().unwrap_or_else(|e| e.into_inner()) = Some(store.clone());
        store
    }

    pub fn clear_active_if_matches(&self, path: &std::path::Path) {
        let mut active = self.active_package.lock().unwrap_or_else(|e| e.into_inner());
        if active.as_ref().is_some_and(|p| p.root == path) {
            *active = None;
            *self.active_store.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
    }

    pub fn current_package(&self) -> Result<ProjectPackage, String> {
        self.active_package
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .ok_or_else(|| "no project currently open".into())
    }

    pub fn current_store(&self) -> Result<Arc<TimelineSnapshotStore>, String> {
        self.active_store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .ok_or_else(|| "no project currently open".into())
    }
}

fn config_dir() -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(base) = std::env::var_os("APPDATA") {
            return PathBuf::from(base).join("FocusCut");
        }
    }
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
        return PathBuf::from(xdg).join("focuscut");
    }
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        return PathBuf::from(home).join(".config").join("focuscut");
    }
    std::env::temp_dir().join("focuscut")
}

fn default_workspace_dir() -> PathBuf {
    if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        return PathBuf::from(home).join("Videos").join("FocusCut");
    }
    std::env::temp_dir().join("FocusCut")
}
