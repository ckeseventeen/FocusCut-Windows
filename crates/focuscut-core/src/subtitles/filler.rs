use crate::constants::AppConstants;
use crate::llm::{RoughCutAction, RoughCutSuggestion};
use crate::model::{MouseEvent, MouseEventType, Transcript, Word};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FillerCategory {
    #[serde(rename = "certain")]
    Certain,
    #[serde(rename = "contextual")]
    Contextual,
    #[serde(rename = "stutter_repeat")]
    StutterRepeat,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FillerCandidate {
    pub id: String,
    pub word_index: usize,
    pub text: String,
    pub start_us: i64,
    pub end_us: i64,
    pub category: FillerCategory,
    pub overlaps_activity: bool,
    pub recommended_decision: String,
}

const CERTAIN_ZH: &[&str] = &["嗯", "呃", "额", "唔", "嗯嗯", "呃呃", "啊哈"];
const CERTAIN_EN: &[&str] = &["um", "uh", "er", "erm", "hmm", "uhh", "umm"];
const CONTEXTUAL_ZH: &[&str] = &["那个", "就是", "然后", "其实", "就是说", "这个", "反正"];
const CONTEXTUAL_EN: &[&str] = &["like", "so", "actually", "basically", "well"];

pub struct FillerWordDetector;

impl FillerWordDetector {
    pub fn normalized_token(raw: &str) -> String {
        raw.trim_matches(|c: char| c.is_whitespace() || c.is_ascii_punctuation() || is_cjk_punct(c))
            .to_lowercase()
    }

    pub fn is_certain_filler(raw: &str) -> bool {
        let t = Self::normalized_token(raw);
        !t.is_empty() && (CERTAIN_ZH.contains(&t.as_str()) || CERTAIN_EN.contains(&t.as_str()))
    }

    pub fn is_contextual_filler(raw: &str) -> bool {
        let t = Self::normalized_token(raw);
        !t.is_empty() && (CONTEXTUAL_ZH.contains(&t.as_str()) || CONTEXTUAL_EN.contains(&t.as_str()))
    }

    pub fn is_stutter_repeat(prev: &Word, curr: &Word) -> bool {
        let pt = prev.text.trim();
        if pt.chars().last().is_none_or(is_sentence_breaker) {
            return false;
        }
        let gap = curr.start_us - prev.end_us;
        if !(0..=AppConstants::STUTTER_REPEAT_MAX_GAP_US).contains(&gap) {
            return false;
        }
        let pn = Self::normalized_token(&prev.text);
        let cn = Self::normalized_token(&curr.text);
        !pn.is_empty() && pn == cn
    }

    pub fn detect(transcript: &Transcript, mouse_events: &[MouseEvent]) -> Vec<FillerCandidate> {
        let mut activity_times: Vec<i64> = mouse_events
            .iter()
            .filter(|e| {
                matches!(
                    e.event_type,
                    MouseEventType::LeftDown | MouseEventType::KeyDown | MouseEventType::ZoomBookmark
                )
            })
            .map(|e| e.t_us)
            .collect();
        activity_times.sort_unstable();

        let pad = AppConstants::IDLE_ACTIVITY_PADDING_US;
        let mut out = Vec::new();
        let mut seq = 1usize;

        for (i, word) in transcript.words.iter().enumerate() {
            let category = if Self::is_certain_filler(&word.text) {
                Some(FillerCategory::Certain)
            } else if i > 0 && Self::is_stutter_repeat(&transcript.words[i - 1], word) {
                Some(FillerCategory::StutterRepeat)
            } else if Self::is_contextual_filler(&word.text) {
                Some(FillerCategory::Contextual)
            } else {
                None
            };
            let Some(category) = category else {
                continue;
            };
            let overlaps = has_activity(word.start_us - pad, word.end_us + pad, &activity_times);
            let decision = if overlaps {
                "review"
            } else if matches!(category, FillerCategory::Certain | FillerCategory::StutterRepeat) {
                "cut"
            } else {
                "keep"
            };
            out.push(FillerCandidate {
                id: format!("filler_{seq:04}"),
                word_index: i,
                text: word.text.clone(),
                start_us: word.start_us,
                end_us: word.end_us,
                category,
                overlaps_activity: overlaps,
                recommended_decision: decision.into(),
            });
            seq += 1;
        }
        out
    }

    pub fn build_rough_cut_suggestion(
        transcript: &Transcript,
        mouse_events: &[MouseEvent],
        include_contextual: bool,
        protect_active_interactions: bool,
    ) -> RoughCutSuggestion {
        let candidates = Self::detect(transcript, mouse_events);
        let selected: Vec<_> = candidates
            .iter()
            .filter(|c| {
                if protect_active_interactions && c.overlaps_activity {
                    return false;
                }
                match c.category {
                    FillerCategory::Certain | FillerCategory::StutterRepeat => true,
                    FillerCategory::Contextual => include_contextual,
                }
            })
            .collect();

        let protected_count = candidates
            .iter()
            .filter(|c| {
                matches!(c.category, FillerCategory::Certain | FillerCategory::StutterRepeat)
                    && c.overlaps_activity
            })
            .count();

        if selected.is_empty() {
            let msg = if protected_count > 0 {
                format!("检测到 {protected_count} 处口头禅与点击/按键操作重叠，已保护跳过")
            } else {
                "未检测到可安全自动清理的口头禅".into()
            };
            return RoughCutSuggestion {
                actions: Vec::new(),
                summary: msg,
            };
        }

        let mut indices: Vec<usize> = selected.iter().map(|c| c.word_index).collect();
        indices.sort_unstable();
        let mut ranges = Vec::new();
        let (mut rs, mut re) = (indices[0], indices[0]);
        for &idx in &indices[1..] {
            if idx == re + 1 {
                re = idx;
            } else {
                ranges.push((rs, re));
                rs = idx;
                re = idx;
            }
        }
        ranges.push((rs, re));

        let actions = ranges
            .into_iter()
            .map(|(s, e)| {
                let snippet: String = transcript.words[s..=e].iter().map(|w| w.text.as_str()).collect();
                RoughCutAction::CutWordRange {
                    start_index: s,
                    end_index: e,
                    reason: format!("清理口头禅「{snippet}」"),
                }
            })
            .collect::<Vec<_>>();

        let mut summary = format!("口头禅清理：共标记 {} 词（{} 处）", selected.len(), actions.len());
        if protected_count > 0 && protect_active_interactions {
            summary.push_str(&format!("，跳过 {protected_count} 处操作重叠词"));
        }
        RoughCutSuggestion { actions, summary }
    }
}

fn has_activity(low_bound: i64, high_bound: i64, sorted: &[i64]) -> bool {
    let idx = sorted.partition_point(|&t| t < low_bound);
    idx < sorted.len() && sorted[idx] <= high_bound
}

fn is_sentence_breaker(ch: char) -> bool {
    matches!(ch, '。' | '！' | '？' | '!' | '?' | '；' | ';' | '，' | ',' | '.' | ':')
}

fn is_cjk_punct(ch: char) -> bool {
    matches!(
        ch,
        '。' | '，' | '！' | '？' | '；' | '：' | '、' | '“' | '”' | '‘' | '’' | '（' | '）' | '《' | '》'
    )
}
