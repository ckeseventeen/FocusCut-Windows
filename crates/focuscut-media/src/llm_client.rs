use crate::credentials::SecretStore;
use focuscut_core::constants::AppConstants;
use focuscut_core::llm::{LlmError, RoughCutApplier, RoughCutSuggestion, ScriptAlignedRoughCut};
use focuscut_core::model::{Layout, PrompterTelemetry, ScriptDocument, Timeline, Transcript};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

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
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(60))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            http,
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
        self.suggest_rough_cut_with_feedback(transcript, script, telemetry, opts, None)
            .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn suggest_and_apply_rough_cut(
        &self,
        transcript: &Transcript,
        base_timeline: &Timeline,
        source_duration_us: i64,
        script: Option<&ScriptDocument>,
        telemetry: Option<&PrompterTelemetry>,
        opts: &RoughCutRequestOptions,
        default_layout: Layout,
    ) -> Result<(RoughCutSuggestion, Timeline, Transcript), LlmError> {
        let mut feedback: Option<String> = None;
        let max_attempts = AppConstants::LLM_MAX_RETRIES.saturating_add(1);
        let mut last_err: Option<LlmError> = None;
        for attempt in 0..max_attempts {
            match self
                .suggest_rough_cut_with_feedback(
                    transcript,
                    script,
                    telemetry,
                    opts,
                    feedback.as_deref(),
                )
                .await
            {
                Ok(sug) => match RoughCutApplier::apply(
                    &sug,
                    transcript,
                    base_timeline,
                    source_duration_us,
                    default_layout,
                ) {
                    Ok((tl, next_tr)) => return Ok((sug, tl, next_tr)),
                    Err(err @ LlmError::EdlValidationFailed(_)) => {
                        feedback = Some(format!(
                            "上一次输出未通过 EDL 校验：{err}。请修正下标与时间范围后仅返回合法 JSON。"
                        ));
                        last_err = Some(err);
                    }
                    Err(err) => return Err(err),
                },
                Err(err @ LlmError::InvalidResponse(_)) if attempt + 1 < max_attempts => {
                    feedback = Some(format!(
                        "上一次输出不是合法 JSON（{err}）。请严格只返回 JSON 对象，不要 markdown。"
                    ));
                    last_err = Some(err);
                }
                Err(err) => return Err(err),
            }
        }
        Err(last_err.unwrap_or_else(|| LlmError::InvalidResponse("exhausted retries".into())))
    }

    async fn suggest_rough_cut_with_feedback(
        &self,
        transcript: &Transcript,
        script: Option<&ScriptDocument>,
        telemetry: Option<&PrompterTelemetry>,
        opts: &RoughCutRequestOptions,
        feedback: Option<&str>,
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
        let mut instructions = match script {
            Some(s) => ScriptAlignedRoughCut::build_augmented_instructions(s, telemetry, base_prompt),
            None => base_prompt.into(),
        };
        if let Some(fb) = feedback {
            instructions.push_str("\n\n修正提示：");
            instructions.push_str(fb);
        }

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
