use crate::constants::AppConstants;
use crate::model::{SegmentStatus, Timeline, Transcript, Word};
use crate::subtitles::FillerWordDetector;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubtitleCleanupOptions {
    pub strip_certain_fillers: bool,
    pub dedupe_stutter_repeats: bool,
    pub max_cjk_chars: usize,
    pub max_latin_chars: usize,
    pub pause_break_us: i64,
    pub max_cue_duration_us: i64,
}

impl Default for SubtitleCleanupOptions {
    fn default() -> Self {
        Self {
            strip_certain_fillers: true,
            dedupe_stutter_repeats: true,
            max_cjk_chars: AppConstants::SUBTITLE_MAX_CJK_CHARS_PER_CUE,
            max_latin_chars: AppConstants::SUBTITLE_MAX_LATIN_CHARS_PER_CUE,
            pause_break_us: AppConstants::SUBTITLE_PAUSE_BREAK_US,
            max_cue_duration_us: AppConstants::SUBTITLE_MAX_CUE_DURATION_US,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubtitleCue {
    pub id: String,
    pub index: usize,
    pub source_start_us: i64,
    pub source_end_us: i64,
    pub output_start_us: i64,
    pub output_end_us: i64,
    pub text: String,
    pub word_indices: Vec<usize>,
    pub average_confidence: f64,
    #[serde(default)]
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubtitleDiagnosticSummary {
    pub cue_count: usize,
    pub stripped_filler_count: usize,
    pub deduped_repeat_count: usize,
    pub long_cue_count: usize,
    pub low_confidence_cue_count: usize,
}

pub struct SubtitleGenerator;

impl SubtitleGenerator {
    pub fn map_source_to_output_us(source_us: i64, timeline: &Timeline) -> Option<i64> {
        let mut cursor = 0i64;
        for seg in &timeline.segments {
            if seg.status == SegmentStatus::Keep && seg.range().is_ordered() {
                if seg.range().contains_us(source_us) {
                    return Some(cursor + (source_us - seg.source_start_us));
                }
                cursor += seg.range().duration_us();
            }
        }
        None
    }

    pub fn generate(
        transcript: &Transcript,
        timeline: &Timeline,
        options: &SubtitleCleanupOptions,
    ) -> (Vec<SubtitleCue>, SubtitleDiagnosticSummary) {
        let mut keeps: Vec<_> = timeline
            .segments
            .iter()
            .filter(|s| s.status == SegmentStatus::Keep && s.range().is_ordered())
            .collect();
        keeps.sort_by_key(|s| s.source_start_us);

        struct MappedWord<'a> {
            word_index: usize,
            word: &'a Word,
            output_start_us: i64,
            output_end_us: i64,
        }

        let mut cues: Vec<SubtitleCue> = Vec::new();
        let mut stripped = 0usize;
        let mut deduped = 0usize;
        let mut long_cues = 0usize;
        let mut low_conf_cues = 0usize;
        let mut cursor = 0i64;

        let mut flush = |bucket: &[MappedWord<'_>]| {
            let (Some(first), Some(last)) = (bucket.first(), bucket.last()) else {
                return;
            };
            let texts: Vec<&str> = bucket.iter().map(|m| m.word.text.as_str()).collect();
            let joined = join_words(&texts);
            if joined.is_empty() {
                return;
            }
            let avg_conf =
                bucket.iter().map(|m| m.word.confidence).sum::<f64>() / bucket.len() as f64;
            let limit = if contains_cjk(&joined) {
                options.max_cjk_chars
            } else {
                options.max_latin_chars
            };
            let mut warnings = Vec::new();
            if joined.chars().count() > limit {
                warnings.push("too_long".into());
                long_cues += 1;
            }
            if avg_conf < 0.65 {
                warnings.push("low_confidence".into());
                low_conf_cues += 1;
            }
            let idx = cues.len() + 1;
            cues.push(SubtitleCue {
                id: format!("cue_{idx:04}"),
                index: idx,
                source_start_us: first.word.start_us,
                source_end_us: last.word.end_us.max(first.word.start_us + 1),
                output_start_us: first.output_start_us,
                output_end_us: last.output_end_us.max(first.output_start_us + 1),
                text: joined,
                word_indices: bucket.iter().map(|m| m.word_index).collect(),
                average_confidence: avg_conf,
                warnings,
            });
        };

        let mut sorted_words: Vec<(usize, &Word)> = transcript.words.iter().enumerate().collect();
        sorted_words.sort_by_key(|(_, w)| (w.start_us, w.end_us));
        let mut word_cursor = 0usize;

        for seg in keeps {
            let mut bucket: Vec<MappedWord<'_>> = Vec::new();
            let mut prev_kept: Option<&Word> = None;

            while word_cursor < sorted_words.len() {
                let (_, w) = sorted_words[word_cursor];
                let mid = w.start_us + (w.end_us - w.start_us) / 2;
                if mid < seg.source_start_us {
                    word_cursor += 1;
                } else {
                    break;
                }
            }

            let mut scan = word_cursor;
            while scan < sorted_words.len() {
                let (word_index, word) = sorted_words[scan];
                let mid = word.start_us + (word.end_us - word.start_us) / 2;
                if mid >= seg.source_end_us {
                    if word.start_us >= seg.source_end_us {
                        break;
                    }
                    scan += 1;
                    continue;
                }
                scan += 1;
                if options.strip_certain_fillers && FillerWordDetector::is_certain_filler(&word.text) {
                    stripped += 1;
                    continue;
                }
                if options.dedupe_stutter_repeats {
                    if let Some(prev) = prev_kept {
                        if FillerWordDetector::is_stutter_repeat(prev, word) {
                            deduped += 1;
                            continue;
                        }
                    }
                }

                let cs = word.start_us.clamp(seg.source_start_us, seg.source_end_us - 1);
                let ce = word.end_us.clamp(cs + 1, seg.source_end_us);
                let mapped = MappedWord {
                    word_index,
                    word,
                    output_start_us: cursor + (cs - seg.source_start_us),
                    output_end_us: cursor + (ce - seg.source_start_us),
                };

                if let Some(last) = bucket.last() {
                    let gap = mapped.output_start_us - last.output_end_us;
                    let mut cand_texts: Vec<&str> = bucket.iter().map(|m| m.word.text.as_str()).collect();
                    cand_texts.push(&word.text);
                    let cand = join_words(&cand_texts);
                    let limit = if contains_cjk(&cand) {
                        options.max_cjk_chars
                    } else {
                        options.max_latin_chars
                    };
                    let dur = mapped.output_end_us - bucket[0].output_start_us;
                    if gap >= options.pause_break_us
                        || cand.chars().count() > limit
                        || dur > options.max_cue_duration_us
                    {
                        flush(&bucket);
                        bucket.clear();
                    }
                }
                bucket.push(mapped);
                prev_kept = Some(word);

                if word
                    .text
                    .trim()
                    .chars()
                    .last()
                    .is_some_and(|c| matches!(c, '。' | '！' | '？' | '!' | '?' | '；' | ';'))
                {
                    flush(&bucket);
                    bucket.clear();
                }
            }
            flush(&bucket);
            cursor += seg.range().duration_us();
        }

        for i in 1..cues.len() {
            let start = cues[i].output_start_us;
            if start < cues[i - 1].output_end_us {
                cues[i - 1].output_end_us = start.max(cues[i - 1].output_start_us + 1);
                if !cues[i - 1].warnings.iter().any(|w| w == "overlap_adjusted") {
                    cues[i - 1].warnings.push("overlap_adjusted".into());
                }
            }
        }

        let diagnostics = SubtitleDiagnosticSummary {
            cue_count: cues.len(),
            stripped_filler_count: stripped,
            deduped_repeat_count: deduped,
            long_cue_count: long_cues,
            low_confidence_cue_count: low_conf_cues,
        };
        (cues, diagnostics)
    }

    pub fn format_srt(cues: &[SubtitleCue]) -> String {
        if cues.is_empty() {
            return String::new();
        }
        cues.iter()
            .enumerate()
            .map(|(i, cue)| {
                let start = Self::format_srt_timestamp(cue.output_start_us);
                let end = Self::format_srt_timestamp(cue.output_end_us.max(cue.output_start_us + 1_000));
                format!("{}\n{} --> {}\n{}\n", i + 1, start, end, cue.text)
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn format_srt_timestamp(us: i64) -> String {
        let total_ms = us.max(0) / 1_000;
        let ms = total_ms % 1_000;
        let total_sec = total_ms / 1_000;
        let sec = total_sec % 60;
        let total_min = total_sec / 60;
        let min = total_min % 60;
        let hours = total_min / 60;
        format!("{hours:02}:{min:02}:{sec:02},{ms:03}")
    }

    pub fn active_cue(source_us: i64, cues: &[SubtitleCue]) -> Option<&SubtitleCue> {
        cues.iter()
            .find(|c| source_us >= c.source_start_us && source_us < c.source_end_us)
    }
}

fn contains_cjk(text: &str) -> bool {
    text.chars().any(|c| {
        let v = c as u32;
        (0x4E00..=0x9FFF).contains(&v)
            || (0x3400..=0x4DBF).contains(&v)
            || (0x3040..=0x30FF).contains(&v)
    })
}

fn join_words(tokens: &[&str]) -> String {
    let mut out = String::new();
    for raw in tokens {
        let t = raw.trim();
        if t.is_empty() {
            continue;
        }
        if out.is_empty() {
            out.push_str(t);
            continue;
        }
        let prev_cjk = out.chars().last().is_some_and(contains_cjk_char);
        let curr_cjk = t.chars().next().is_some_and(contains_cjk_char);
        let curr_punct = t
            .chars()
            .next()
            .is_some_and(|c| "。，！？；：,.!?;:".contains(c));
        if prev_cjk || curr_cjk || curr_punct {
            out.push_str(t);
        } else {
            out.push(' ');
            out.push_str(t);
        }
    }
    out
}

fn contains_cjk_char(c: char) -> bool {
    let v = c as u32;
    (0x4E00..=0x9FFF).contains(&v)
}
