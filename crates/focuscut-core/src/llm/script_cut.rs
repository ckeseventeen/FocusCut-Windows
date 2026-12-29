use crate::llm::{RoughCutAction, RoughCutSuggestion};
use crate::model::{PrompterTelemetry, ScriptDocument, Transcript, Word};
use crate::teleprompter::alignment::levenshtein;
use crate::time::TimeRange;

pub struct ScriptAlignedRoughCut;

impl ScriptAlignedRoughCut {
    pub fn analyze(
        transcript: &Transcript,
        script: &ScriptDocument,
        telemetry: Option<&PrompterTelemetry>,
    ) -> RoughCutSuggestion {
        if transcript.words.is_empty() {
            return RoughCutSuggestion {
                actions: Vec::new(),
                summary: "逐字稿为空，无脚本对齐建议。".into(),
            };
        }

        let off_script: Vec<TimeRange> = telemetry
            .map(|t| t.off_script_intervals.iter().map(|i| i.time_range()).collect())
            .unwrap_or_default();
        let mut actions = Vec::new();
        let mut retake_count = 0usize;
        let mut term_fix_count = 0usize;

        let vocab = script.technical_vocabulary();
        if !vocab.is_empty() {
            for (i, w) in transcript.words.iter().enumerate() {
                let raw = w.text.trim();
                if raw.chars().count() < 2 {
                    continue;
                }
                let lower = raw.to_lowercase();
                if let Some(matched) = best_term_match(&lower, &vocab) {
                    if matched != raw {
                        actions.push(RoughCutAction::ReplaceText {
                            word_index: i,
                            corrected: matched,
                        });
                        term_fix_count += 1;
                    }
                }
            }
        }

        let words = &transcript.words;
        let mut i = 0usize;
        while i < words.len() {
            if normalize_word(&words[i].text).is_empty() || is_protected(&words[i], &off_script) {
                i += 1;
                continue;
            }
            if let Some(end_idx) = detect_false_start_end(i, words, &off_script) {
                actions.push(RoughCutAction::CutWordRange {
                    start_index: i,
                    end_index: end_idx,
                    reason: "脚本对齐：NG 重录前奏".into(),
                });
                retake_count += 1;
                i = end_idx + 1;
            } else {
                i += 1;
            }
        }

        RoughCutSuggestion {
            actions,
            summary: format!(
                "脚本对齐完成：检测到 {retake_count} 处 NG 重录、{term_fix_count} 处术语纠错（已保护 {} 段自由发挥区间）。",
                off_script.len()
            ),
        }
    }

    pub fn build_augmented_instructions(
        script: &ScriptDocument,
        telemetry: Option<&PrompterTelemetry>,
        base: &str,
    ) -> String {
        let mut lines = vec![base.to_string()];
        let vocab = script.technical_vocabulary();
        if !vocab.is_empty() {
            let terms: Vec<&str> = vocab.iter().take(30).map(String::as_str).collect();
            lines.push(format!(
                "【专业术语词表（请按此准确拼写修正逐字稿）】：{}",
                terms.join(", ")
            ));
        }
        if let Some(t) = telemetry {
            if !t.off_script_intervals.is_empty() {
                let fmt: Vec<String> = t
                    .off_script_intervals
                    .iter()
                    .map(|iv| format!("{}...{}us", iv.start_us, iv.end_us))
                    .collect();
                lines.push(format!(
                    "【自由发挥保护区间（禁止当成偏离原稿的废片整段删除）】：{}",
                    fmt.join("; ")
                ));
            }
        }
        let preview: Vec<&str> = script.sentences.iter().take(40).map(|s| s.text.as_str()).collect();
        if !preview.is_empty() {
            lines.push(format!("【录制原稿参考】：\n{}", preview.join("\n")));
        }
        lines.join("\n\n")
    }
}

fn best_term_match(norm_word: &str, vocab: &[String]) -> Option<String> {
    let mut best: Option<(&str, usize)> = None;
    for term in vocab {
        let nt = term.to_lowercase();
        if nt == norm_word {
            return Some(term.clone());
        }
        let nt_len = nt.chars().count();
        let w_len = norm_word.chars().count();
        if nt_len < 6 || w_len < 6 {
            continue;
        }
        let max_dist = if nt_len >= 8 { 2 } else { 1 };
        if nt_len.abs_diff(w_len) > max_dist {
            continue;
        }
        let d = levenshtein(norm_word, &nt);
        if d <= max_dist && best.is_none_or(|(_, bd)| d < bd) {
            best = Some((term, d));
        }
    }
    best.map(|(t, _)| t.to_string())
}

fn is_protected(word: &Word, ranges: &[TimeRange]) -> bool {
    let mid = word.start_us + (word.end_us - word.start_us) / 2;
    ranges.iter().any(|r| r.contains_us(mid))
}

fn detect_false_start_end(start: usize, words: &[Word], off_script: &[TimeRange]) -> Option<usize> {
    if start + 1 >= words.len() {
        return None;
    }
    let (prefix, last_w) = build_prefix(start, words, 4, 3)?;
    let prefix_len = prefix.chars().count();
    let first_cand = last_w + 1;
    let limit = (words.len() - 1).min(start + 14);
    if first_cand > limit {
        return None;
    }
    for next_start in first_cand..=limit {
        if words[next_start].start_us - words[start].start_us > 8_000_000 {
            break;
        }
        let Some((cand_raw, _)) = build_prefix(next_start, words, prefix_len, 4) else {
            continue;
        };
        let cand_prefix: String = cand_raw.chars().take(prefix_len).collect();
        let max_d = if prefix_len >= 6 { 1 } else { 0 };
        let matched = cand_prefix == prefix || (max_d > 0 && levenshtein(&prefix, &cand_prefix) <= max_d);
        if matched {
            let cand_end = next_start - 1;
            let touches = (start..=cand_end).any(|i| is_protected(&words[i], off_script));
            if !touches {
                return Some(cand_end);
            }
        }
    }
    None
}

fn build_prefix(start: usize, words: &[Word], min_chars: usize, max_words: usize) -> Option<(String, usize)> {
    let mut buf = String::new();
    let upper = (words.len() - 1).min(start + max_words - 1);
    for (idx, w) in words.iter().enumerate().take(upper + 1).skip(start) {
        let tok = normalize_word(&w.text);
        if tok.is_empty() {
            continue;
        }
        buf.push_str(&tok);
        if buf.chars().count() >= min_chars {
            return Some((buf, idx));
        }
    }
    None
}

fn normalize_word(text: &str) -> String {
    text.to_lowercase()
        .trim_matches(|c: char| c.is_whitespace() || c.is_ascii_punctuation() || "。，！？；：、".contains(c))
        .to_string()
}
