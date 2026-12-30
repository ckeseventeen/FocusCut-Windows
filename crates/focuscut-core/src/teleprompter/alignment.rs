use crate::constants::AppConstants;
use crate::model::{
    OffScriptInterval, PrompterAnchorHit, PrompterChapterMarker, PrompterTelemetry,
    ScriptDocument, ScriptSentence,
};
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrompterTrackerState {
    Tracking { sentence_index: usize },
    HoldingOffScript { sentence_index: usize, since_us: i64 },
    ManualPaused { sentence_index: usize },
}

impl PrompterTrackerState {
    pub fn current_sentence_index(&self) -> usize {
        match *self {
            Self::Tracking { sentence_index }
            | Self::HoldingOffScript { sentence_index, .. }
            | Self::ManualPaused { sentence_index } => sentence_index,
        }
    }

    pub fn is_holding_off_script(&self) -> bool {
        matches!(self, Self::HoldingOffScript { .. })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrompterAlignmentUpdate {
    pub state: PrompterTrackerState,
    pub did_advance: bool,
    pub did_reenter_from_off_script: bool,
    pub matched_anchor: Option<String>,
}

pub struct PrompterAlignmentEngine {
    pub document: ScriptDocument,
    pub state: PrompterTrackerState,
    pub last_match_time_us: i64,
    pub telemetry: PrompterTelemetry,
    recorded_chapters: HashSet<String>,
    consumed_len: usize,
    last_cumulative_len: usize,
    best_current_score: f64,
}

impl PrompterAlignmentEngine {
    pub fn new(document: ScriptDocument, start_time_us: i64) -> Self {
        let mut recorded_chapters = HashSet::new();
        let mut telemetry = PrompterTelemetry::default();
        if let Some(ch) = document.sentences.first().and_then(|s| s.chapter_title.clone()) {
            recorded_chapters.insert(ch.clone());
            telemetry.chapter_markers.push(PrompterChapterMarker {
                title: ch,
                time_us: start_time_us,
            });
        }
        Self {
            document,
            state: PrompterTrackerState::Tracking { sentence_index: 0 },
            last_match_time_us: start_time_us,
            telemetry,
            recorded_chapters,
            consumed_len: 0,
            last_cumulative_len: 0,
            best_current_score: 0.0,
        }
    }

    pub fn reset_speech_stream(&mut self) {
        self.consumed_len = 0;
        self.last_cumulative_len = 0;
        self.best_current_score = 0.0;
    }

    pub fn jump(&mut self, index: usize, time_us: i64) -> PrompterTrackerState {
        if self.document.sentences.is_empty() {
            return self.state;
        }
        let clamped = index.min(self.document.sentences.len() - 1);
        self.close_off_script_if_needed(time_us);
        self.last_match_time_us = time_us;
        self.best_current_score = 0.0;
        self.state = PrompterTrackerState::Tracking {
            sentence_index: clamped,
        };
        self.record_chapter_if_new(clamped, time_us);
        self.state
    }

    pub fn set_manual_paused(&mut self, paused: bool, time_us: i64) -> PrompterTrackerState {
        let idx = self.state.current_sentence_index();
        self.best_current_score = 0.0;
        if paused {
            self.close_off_script_if_needed(time_us);
            self.state = PrompterTrackerState::ManualPaused { sentence_index: idx };
        } else {
            self.last_match_time_us = time_us;
            self.state = PrompterTrackerState::Tracking { sentence_index: idx };
        }
        self.state
    }

    pub fn finish(&mut self, end_us: i64) -> PrompterTelemetry {
        self.close_off_script_if_needed(end_us);
        self.telemetry.clone()
    }

    pub fn process_cumulative_transcript(&mut self, full_text: &str, time_us: i64) -> PrompterAlignmentUpdate {
        if self.document.sentences.is_empty()
            || matches!(self.state, PrompterTrackerState::ManualPaused { .. })
        {
            return PrompterAlignmentUpdate {
                state: self.state,
                did_advance: false,
                did_reenter_from_off_script: false,
                matched_anchor: None,
            };
        }
        let char_count = full_text.chars().count();
        if char_count < self.last_cumulative_len {
            self.consumed_len = 0;
            self.best_current_score = 0.0;
        }
        if char_count == self.last_cumulative_len {
            return PrompterAlignmentUpdate {
                state: self.state,
                did_advance: false,
                did_reenter_from_off_script: false,
                matched_anchor: None,
            };
        }
        self.last_cumulative_len = char_count;

        let chars: Vec<char> = full_text.chars().collect();
        let drop_n = self.consumed_len.min(chars.len());
        let unconsumed = &chars[drop_n..];
        let win_start = unconsumed.len().saturating_sub(48);
        let window: String = unconsumed[win_start..].iter().collect();
        if window.is_empty() {
            return PrompterAlignmentUpdate {
                state: self.state,
                did_advance: false,
                did_reenter_from_off_script: false,
                matched_anchor: None,
            };
        }

        let current_idx = self.state.current_sentence_index();
        if let Some(best) = self.find_best_match(&window, current_idx) {
            let was_holding = self.state.is_holding_off_script();
            let should_advance_curr = best.0 == current_idx
                && best.1 >= 0.72
                && current_idx + 1 < self.document.sentences.len();
            if best.0 > current_idx || should_advance_curr || was_holding {
                self.consumed_len = char_count;
                self.best_current_score = 0.0;
                return self.apply_match(best, current_idx, time_us);
            }
            if best.1 > self.best_current_score + 0.02 {
                self.best_current_score = best.1;
                self.last_match_time_us = time_us;
                self.telemetry.anchor_hits.push(PrompterAnchorHit {
                    sentence_index: best.0,
                    matched_anchor: best.2.clone(),
                    time_us,
                });
                return PrompterAlignmentUpdate {
                    state: self.state,
                    did_advance: false,
                    did_reenter_from_off_script: false,
                    matched_anchor: Some(best.2),
                };
            }
        }
        self.eval_hold_transition(time_us)
    }

    pub fn process_spoken_segment(&mut self, spoken: &str, time_us: i64) -> PrompterAlignmentUpdate {
        if self.document.sentences.is_empty()
            || matches!(self.state, PrompterTrackerState::ManualPaused { .. })
        {
            return PrompterAlignmentUpdate {
                state: self.state,
                did_advance: false,
                did_reenter_from_off_script: false,
                matched_anchor: None,
            };
        }
        let current_idx = self.state.current_sentence_index();
        if let Some(best) = self.find_best_match(spoken, current_idx) {
            return self.apply_match(best, current_idx, time_us);
        }
        self.eval_hold_transition(time_us)
    }

    fn find_best_match(&self, spoken: &str, current_idx: usize) -> Option<(usize, f64, String)> {
        let win_end = (self.document.sentences.len() - 1)
            .min(current_idx + AppConstants::PROMPTER_REENTRY_WINDOW_SENTENCES);
        let norm_spoken = spoken.to_lowercase();
        let spoken_tokens = tokenize(spoken);
        let mut best: Option<(usize, f64, String)> = None;

        for (idx, sentence) in self
            .document
            .sentences
            .iter()
            .enumerate()
            .take(win_end + 1)
            .skip(current_idx)
        {
            let (ratio, anchor) = match_score(sentence, &norm_spoken, &spoken_tokens);
            let threshold = if idx == current_idx {
                AppConstants::PROMPTER_MIN_ANCHOR_MATCH_RATIO
            } else {
                AppConstants::PROMPTER_MIN_ANCHOR_MATCH_RATIO.max(0.5)
            };
            let Some(anchor_text) = anchor else {
                continue;
            };
            if ratio < threshold {
                continue;
            }
            match &best {
                Some((bi, bs, _)) if !(idx > *bi || ratio > *bs) => {}
                _ => best = Some((idx, ratio, anchor_text)),
            }
        }
        best
    }

    fn apply_match(
        &mut self,
        best: (usize, f64, String),
        current_idx: usize,
        time_us: i64,
    ) -> PrompterAlignmentUpdate {
        let was_holding = self.state.is_holding_off_script();
        if was_holding {
            self.close_off_script_if_needed(time_us);
        }
        self.last_match_time_us = time_us;
        let next_idx = if best.0 == current_idx
            && best.1 >= 0.72
            && current_idx + 1 < self.document.sentences.len()
        {
            self.best_current_score = 0.0;
            current_idx + 1
        } else if best.0 != current_idx {
            self.best_current_score = 0.0;
            best.0
        } else {
            best.0
        };
        self.state = PrompterTrackerState::Tracking {
            sentence_index: next_idx,
        };
        self.telemetry.anchor_hits.push(PrompterAnchorHit {
            sentence_index: best.0,
            matched_anchor: best.2.clone(),
            time_us,
        });
        self.record_chapter_if_new(next_idx, time_us);
        PrompterAlignmentUpdate {
            state: self.state,
            did_advance: next_idx != current_idx,
            did_reenter_from_off_script: was_holding,
            matched_anchor: Some(best.2),
        }
    }

    fn eval_hold_transition(&mut self, time_us: i64) -> PrompterAlignmentUpdate {
        if let PrompterTrackerState::Tracking { sentence_index } = self.state {
            if time_us - self.last_match_time_us >= AppConstants::PROMPTER_HOLD_THRESHOLD_US {
                self.state = PrompterTrackerState::HoldingOffScript {
                    sentence_index,
                    since_us: self.last_match_time_us,
                };
            }
        }
        PrompterAlignmentUpdate {
            state: self.state,
            did_advance: false,
            did_reenter_from_off_script: false,
            matched_anchor: None,
        }
    }

    fn close_off_script_if_needed(&mut self, end_us: i64) {
        if let PrompterTrackerState::HoldingOffScript { since_us, .. } = self.state {
            if end_us > since_us {
                self.telemetry
                    .off_script_intervals
                    .push(OffScriptInterval {
                        start_us: since_us,
                        end_us,
                    });
            }
        }
    }

    fn record_chapter_if_new(&mut self, idx: usize, time_us: i64) {
        if let Some(ch) = self
            .document
            .sentences
            .get(idx)
            .and_then(|s| s.chapter_title.clone())
        {
            if self.recorded_chapters.insert(ch.clone()) {
                self.telemetry
                    .chapter_markers
                    .push(PrompterChapterMarker { title: ch, time_us });
            }
        }
    }
}

fn match_score(
    sentence: &ScriptSentence,
    norm_spoken: &str,
    spoken_tokens: &[String],
) -> (f64, Option<String>) {
    if sentence.anchors.is_empty() {
        return (0.0, None);
    }
    let mut total_w = 0.0;
    let mut matched_w = 0.0;
    let mut best_anchor: Option<(&str, f64)> = None;
    for a in &sentence.anchors {
        total_w += a.weight;
        let hit = if norm_spoken.contains(&a.normalized) {
            true
        } else if a.normalized.chars().count() >= 4 {
            let max_d = if a.normalized.chars().count() >= 8 { 2 } else { 1 };
            spoken_tokens.iter().any(|tok| {
                tok.chars().count().abs_diff(a.normalized.chars().count()) <= max_d
                    && levenshtein(tok, &a.normalized) <= max_d
            })
        } else {
            false
        };
        if hit {
            matched_w += a.weight;
            if best_anchor.is_none_or(|(_, bw)| a.weight > bw) {
                best_anchor = Some((&a.text, a.weight));
            }
        }
    }
    if total_w <= 0.0 {
        (0.0, None)
    } else {
        (matched_w / total_w, best_anchor.map(|(t, _)| t.to_string()))
    }
}

fn tokenize(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| s.chars().count() >= 2)
        .map(ToString::to_string)
        .collect()
}

pub fn levenshtein(lhs: &str, rhs: &str) -> usize {
    let a: Vec<char> = lhs.chars().collect();
    let b: Vec<char> = rhs.chars().collect();
    if a.is_empty() {
        return b.len();
    }
    if b.is_empty() {
        return a.len();
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut curr = vec![0usize; b.len() + 1];
    for (i, &ac) in a.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &bc) in b.iter().enumerate() {
            let cost = usize::from(ac != bc);
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[b.len()]
}
