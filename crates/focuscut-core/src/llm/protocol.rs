use crate::edl::EdlValidationError;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RoughCutAction {
    CutWordRange {
        #[serde(rename = "startIndex")]
        start_index: usize,
        #[serde(rename = "endIndex")]
        end_index: usize,
        reason: String,
    },
    ReplaceText {
        #[serde(rename = "wordIndex")]
        word_index: usize,
        corrected: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoughCutSuggestion {
    pub actions: Vec<RoughCutAction>,
    pub summary: String,
}

#[derive(Debug, Error)]
pub enum LlmError {
    #[error("missing API key in credential store for account '{0}'")]
    MissingApiKey(String),
    #[error("session call limit exceeded (max {0} calls)")]
    CallLimitExceeded(usize),
    #[error("network/HTTP error: {0}")]
    Http(String),
    #[error("invalid LLM response: {0}")]
    InvalidResponse(String),
    #[error("EDL validation failed after rough-cut apply: {0:?}")]
    EdlValidationFailed(Vec<EdlValidationError>),
}
