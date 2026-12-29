use crate::credentials::SecretStore;
use focuscut_core::constants::AppConstants;
use focuscut_core::llm::{LlmError, RoughCutSuggestion, ScriptAlignedRoughCut};
use focuscut_core::model::{PrompterTelemetry, ScriptDocument, Transcript};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Debug, Clone)]
pub struct RoughCutRequestOptions {
    pub endpoint: String,
    pub model: String,
    pub account: String,
}

impl Default for RoughCutRequestOptions {
    fn default() -> Self {
        Self {
            endpoint: AppConstants::DEFAULT_LLM_ENDPOINT.into(),
            model: AppConstants::DEFAULT_LLM_MODEL.into(),
            account: "default".into(),
        }
    }
}

pub struct OpenAiCompatibleClient {
    http: reqwest::Client,
    calls_used: AtomicUsize,
}

impl Default for OpenAiCompatibleClient {
    fn default() -> Self {
        Self::new()
    }
}

impl OpenAiCompatibleClient {
    pub fn new() -> Self {
        Self {
            http: reqwest::Client::new(),
            calls_used: AtomicUsize::new(0),
        }
    }

    pub async fn suggest_rough_cut(
        &self,
        transcript: &Transcript,
        script: Option<&ScriptDocument>,
        telemetry: Option<&PrompterTelemetry>,
        opts: &RoughCutRequestOptions,
    ) -> Result<RoughCutSuggestion, LlmError> {
        let api_key = SecretStore::load(&opts.account)
            .map_err(|e| LlmError::Http(e.to_string()))?
            .filter(|k| !k.trim().is_empty())
            .ok_or_else(|| LlmError::MissingApiKey(opts.account.clone()))?;

        let current = self.calls_used.fetch_add(1, Ordering::SeqCst);
        if current >= AppConstants::LLM_MAX_CALLS_PER_SESSION {
            return Err(LlmError::CallLimitExceeded(AppConstants::LLM_MAX_CALLS_PER_SESSION));
        }

        let base_prompt = "你是专业口播视频粗剪助手。请基于带下标的逐字稿输出严格 JSON：\
{\"summary\":\"...\",\"actions\":[{\"type\":\"cut_word_range\",\"startIndex\":0,\"endIndex\":2,\"reason\":\"...\"},{\"type\":\"replace_text\",\"wordIndex\":3,\"corrected\":\"...\"}]}。\
仅返回 JSON，不要 markdown 代码块。";
        let instructions = match script {
            Some(s) => ScriptAlignedRoughCut::build_augmented_instructions(s, telemetry, base_prompt),
            None => base_prompt.into(),
        };

        let numbered_words: String = transcript
            .words
            .iter()
            .enumerate()
            .map(|(i, w)| format!("[{i}]{}", w.text))
            .collect::<Vec<_>>()
            .join(" ");

        let body = ChatRequest {
            model: &opts.model,
            messages: vec![
                ChatMessage { role: "system", content: &instructions },
                ChatMessage { role: "user", content: &numbered_words },
            ],
            temperature: 0.1,
        };

        let resp = self
            .http
            .post(&opts.endpoint)
            .bearer_auth(api_key)
            .json(&body)
            .send()
            .await
            .map_err(|e| LlmError::Http(e.to_string()))?;
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(LlmError::Http(format!("HTTP {status}: {text}")));
        }
        let parsed: ChatResponse = resp
            .json()
            .await
            .map_err(|e| LlmError::InvalidResponse(e.to_string()))?;
        let raw = parsed
            .choices
            .first()
            .map(|c| c.message.content.clone())
            .ok_or_else(|| LlmError::InvalidResponse("empty choices array".into()))?;
        let json_str = extract_json_object(&raw);
        serde_json::from_str(json_str).map_err(|e| LlmError::InvalidResponse(format!("{e}: {raw}")))
    }
}

fn extract_json_object(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let (Some(s), Some(e)) = (trimmed.find('{'), trimmed.rfind('}')) {
        if s <= e {
            return &trimmed[s..=e];
        }
    }
    trimmed
}

#[derive(Serialize)]
struct ChatRequest<'a> {
    model: &'a str,
    messages: Vec<ChatMessage<'a>>,
    temperature: f32,
}

#[derive(Serialize)]
struct ChatMessage<'a> {
    role: &'a str,
    content: &'a str,
}

#[derive(Deserialize)]
struct ChatResponse {
    choices: Vec<ChatChoice>,
}

#[derive(Deserialize)]
struct ChatChoice {
    message: ChatChoiceMessage,
}

#[derive(Deserialize)]
struct ChatChoiceMessage {
    content: String,
}
