use crate::constants::AppConstants;
use crate::time::TimeRange;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

fn default_schema_version() -> i32 {
    AppConstants::SCHEMA_VERSION
}

fn default_mode() -> PrompterMode {
    PrompterMode::Script
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PrompterMode {
    #[serde(rename = "script")]
    Script,
    #[serde(rename = "cue_cards")]
    CueCards,
    #[serde(rename = "auto_scroll")]
    AutoScroll,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScriptAnchor {
    pub text: String,
    pub normalized: String,
    pub weight: f64,
    #[serde(default)]
    pub is_technical_term: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScriptSentence {
    pub id: String,
    pub index: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chapter_title: Option<String>,
    pub text: String,
    pub anchors: Vec<ScriptAnchor>,
    pub cue_keywords: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScriptDocument {
    #[serde(default = "default_schema_version")]
    pub schema_version: i32,
    pub title: String,
    #[serde(default = "default_mode")]
    pub mode: PrompterMode,
    pub raw_markdown: String,
    pub sentences: Vec<ScriptSentence>,
    pub chapters: Vec<String>,
}

impl ScriptDocument {
    pub fn technical_vocabulary(&self) -> Vec<String> {
        let mut seen = HashSet::new();
        let mut result = Vec::new();
        for s in &self.sentences {
            for a in &s.anchors {
                if a.is_technical_term && seen.insert(a.normalized.clone()) {
                    result.push(a.text.clone());
                }
            }
        }
        result
    }

    pub fn parse(markdown: &str, title: &str, mode: PrompterMode) -> Self {
        let mut current_chapter: Option<String> = None;
        let mut chapters = Vec::new();
        let mut sentences = Vec::new();
        let mut doc_title = title.to_string();

        for raw_line in markdown.lines() {
            let trimmed = raw_line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if trimmed.starts_with('#') {
                let heading = trimmed.trim_start_matches(['#', ' ']).trim();
                if heading.is_empty() {
                    continue;
                }
                if trimmed.starts_with("# ") && doc_title == title {
                    doc_title = heading.to_string();
                }
                current_chapter = Some(heading.to_string());
                if !chapters.iter().any(|c| c == heading) {
                    chapters.push(heading.to_string());
                }
                continue;
            }
            let cleaned = strip_list_prefix(trimmed);
            for part in split_sentences(cleaned) {
                let text = part.trim();
                if text.is_empty() {
                    continue;
                }
                let idx = sentences.len();
                let anchors = extract_anchors(text);
                let mut sorted_anchors = anchors.clone();
                sorted_anchors.sort_by(|a, b| {
                    b.weight
                        .partial_cmp(&a.weight)
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
                let cue_keywords: Vec<String> =
                    sorted_anchors.into_iter().take(4).map(|a| a.text).collect();
                sentences.push(ScriptSentence {
                    id: format!("sent_{:04}", idx + 1),
                    index: idx,
                    chapter_title: current_chapter.clone(),
                    text: text.to_string(),
                    anchors,
                    cue_keywords,
                });
            }
        }

        Self {
            schema_version: AppConstants::SCHEMA_VERSION,
            title: doc_title,
            mode,
            raw_markdown: markdown.to_string(),
            sentences,
            chapters,
        }
    }
}

fn strip_list_prefix(line: &str) -> &str {
    for prefix in ["- ", "* ", "• "] {
        if let Some(rest) = line.strip_prefix(prefix) {
            return rest;
        }
    }
    line
}

fn split_sentences(text: &str) -> Vec<String> {
    let mut results = Vec::new();
    let mut buffer = String::new();
    for ch in text.chars() {
        buffer.push(ch);
        if matches!(ch, '。' | '！' | '？' | '!' | '?' | '；' | ';') {
            let piece = buffer.trim();
            if !piece.is_empty() {
                results.extend(split_overlong_clause(piece));
            }
            buffer.clear();
        }
    }
    let remainder = buffer.trim();
    if !remainder.is_empty() {
        results.extend(split_overlong_clause(remainder));
    }
    results
}

fn split_overlong_clause(sentence: &str) -> Vec<String> {
    let chars: Vec<char> = sentence.chars().collect();
    if chars.len() <= AppConstants::PROMPTER_SOFT_CLAUSE_MAX_CHARS {
        return vec![sentence.to_string()];
    }
    let mut chunks = Vec::new();
    let mut buffer = String::new();
    let mut buf_len = 0usize;
    for (idx, &ch) in chars.iter().enumerate() {
        buffer.push(ch);
        buf_len += 1;
        let remaining = chars.len().saturating_sub(idx + 1);
        if matches!(ch, '，' | ',' | '、') && buf_len >= 24 && remaining >= 16 {
            let piece = buffer.trim();
            if !piece.is_empty() {
                chunks.push(piece.to_string());
            }
            buffer.clear();
            buf_len = 0;
        }
    }
    let remainder = buffer.trim();
    if !remainder.is_empty() {
        chunks.push(remainder.to_string());
    }
    if chunks.is_empty() {
        vec![sentence.to_string()]
    } else {
        chunks
    }
}

const STOP_WORDS: &[&str] = &[
    "我们", "大家", "这里", "这个", "那个", "其实", "然后", "就是", "可以", "一下", "因为", "所以",
    "如果", "但是", "还是", "或者", "非常", "比较", "已经", "现在", "the", "and", "for", "that",
    "this", "with", "from", "have", "will", "into", "just",
];

fn is_stop_word(token: &str) -> bool {
    STOP_WORDS.contains(&token)
}

pub fn extract_anchors(sentence: &str) -> Vec<ScriptAnchor> {
    let mut anchors = Vec::new();
    let mut seen = HashSet::new();
    let mut latin_buf = String::new();
    let mut cjk_buf: Vec<char> = Vec::new();

    let flush_latin = |buf: &mut String, seen: &mut HashSet<String>, out: &mut Vec<ScriptAnchor>| {
        if buf.is_empty() {
            return;
        }
        let token = buf.trim_matches(['.', '_', '-', '/']).to_string();
        buf.clear();
        if token.chars().count() < 2 {
            return;
        }
        let lower = token.to_lowercase();
        if is_stop_word(&lower) || !seen.insert(lower.clone()) {
            return;
        }
        let has_letter = token.chars().any(|c| c.is_ascii_alphabetic());
        let has_digit = token.chars().any(|c| c.is_ascii_digit());
        let upper_count = token.chars().filter(|c| c.is_ascii_uppercase()).count();
        let has_internal_upper = token.chars().skip(1).any(|c| c.is_ascii_uppercase());
        let is_tech = has_letter
            && (token.contains('.')
                || token.contains('_')
                || token.contains('-')
                || has_internal_upper
                || upper_count >= 2
                || has_digit);
        out.push(ScriptAnchor {
            text: token,
            normalized: lower,
            weight: if is_tech { 2.0 } else { 1.3 },
            is_technical_term: is_tech,
        });
    };

    let flush_cjk = |buf: &mut Vec<char>, seen: &mut HashSet<String>, out: &mut Vec<ScriptAnchor>| {
        if buf.is_empty() {
            return;
        }
        if buf.len() == 1 {
            let s: String = buf.iter().collect();
            if seen.insert(s.clone()) {
                out.push(ScriptAnchor {
                    text: s.clone(),
                    normalized: s,
                    weight: 0.6,
                    is_technical_term: false,
                });
            }
            buf.clear();
            return;
        }
        for i in 0..buf.len() - 1 {
            let gram: String = buf[i..=i + 1].iter().collect();
            if !is_stop_word(&gram) && seen.insert(gram.clone()) {
                out.push(ScriptAnchor {
                    text: gram.clone(),
                    normalized: gram,
                    weight: 1.0,
                    is_technical_term: false,
                });
            }
        }
        buf.clear();
    };

    for ch in sentence.chars() {
        if ch.is_ascii() && (ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-')) {
            flush_cjk(&mut cjk_buf, &mut seen, &mut anchors);
            latin_buf.push(ch);
        } else if is_cjk(ch) {
            flush_latin(&mut latin_buf, &mut seen, &mut anchors);
            cjk_buf.push(ch);
        } else {
            flush_latin(&mut latin_buf, &mut seen, &mut anchors);
            flush_cjk(&mut cjk_buf, &mut seen, &mut anchors);
        }
    }
    flush_latin(&mut latin_buf, &mut seen, &mut anchors);
    flush_cjk(&mut cjk_buf, &mut seen, &mut anchors);
    anchors
}

pub fn is_cjk(ch: char) -> bool {
    let v = ch as u32;
    (0x4E00..=0x9FFF).contains(&v) || (0x3400..=0x4DBF).contains(&v)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrompterAnchorHit {
    pub sentence_index: usize,
    pub matched_anchor: String,
    pub time_us: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrompterChapterMarker {
    pub title: String,
    pub time_us: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OffScriptInterval {
    pub start_us: i64,
    pub end_us: i64,
}

impl OffScriptInterval {
    pub fn time_range(&self) -> TimeRange {
        TimeRange::new(self.start_us, self.end_us)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrompterTelemetry {
    #[serde(default = "default_schema_version")]
    pub schema_version: i32,
    #[serde(default)]
    pub anchor_hits: Vec<PrompterAnchorHit>,
    #[serde(default)]
    pub off_script_intervals: Vec<OffScriptInterval>,
    #[serde(default)]
    pub chapter_markers: Vec<PrompterChapterMarker>,
}

impl Default for PrompterTelemetry {
    fn default() -> Self {
        Self {
            schema_version: AppConstants::SCHEMA_VERSION,
            anchor_hits: Vec::new(),
            off_script_intervals: Vec::new(),
            chapter_markers: Vec::new(),
        }
    }
}
