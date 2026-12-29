use crate::model::{Silence, Word};
use crate::time::TimeRange;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapFailureReason {
    NoSilenceDetected,
    NoSilenceInWindow,
    BlockedByProtectedWord,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapOutcome {
    Snapped { cut_us: i64, silence: Silence },
    Unsnappable { reason: SnapFailureReason },
}

pub struct CutSnapper;

impl CutSnapper {
    pub fn snap(
        candidate_us: i64,
        silences: &[Silence],
        protected_words: &[Word],
        search_radius_us: i64,
    ) -> SnapOutcome {
        if silences.is_empty() {
            return SnapOutcome::Unsnappable {
                reason: SnapFailureReason::NoSilenceDetected,
            };
        }
        let win_start = candidate_us - search_radius_us;
        let win_end = candidate_us + search_radius_us;
        let mut nearby: Vec<Silence> = silences
            .iter()
            .copied()
            .filter(|s| s.end_us >= win_start && s.start_us <= win_end)
            .collect();
        if nearby.is_empty() {
            return SnapOutcome::Unsnappable {
                reason: SnapFailureReason::NoSilenceInWindow,
            };
        }
        nearby.sort_by_key(|s| {
            (
                distance_to_silence(candidate_us, *s),
                (s.midpoint_us() - candidate_us).abs(),
            )
        });

        for silence in nearby {
            if let Some(cut_us) = safe_cut_point(silence, protected_words) {
                return SnapOutcome::Snapped { cut_us, silence };
            }
        }
        SnapOutcome::Unsnappable {
            reason: SnapFailureReason::BlockedByProtectedWord,
        }
    }
}

fn distance_to_silence(pt: i64, s: Silence) -> i64 {
    if pt < s.start_us {
        s.start_us - pt
    } else if pt > s.end_us {
        pt - s.end_us
    } else {
        0
    }
}

fn safe_cut_point(silence: Silence, protected_words: &[Word]) -> Option<i64> {
    if silence.start_us >= silence.end_us {
        return None;
    }
    let mut intervals = vec![TimeRange::new(silence.start_us, silence.end_us)];
    for word in protected_words {
        if word.end_us <= silence.start_us || word.start_us >= silence.end_us {
            continue;
        }
        let mut next = Vec::new();
        for iv in intervals {
            if word.end_us <= iv.start_us || word.start_us >= iv.end_us {
                next.push(iv);
            } else {
                if word.start_us > iv.start_us {
                    next.push(TimeRange::new(iv.start_us, word.start_us));
                }
                if word.end_us < iv.end_us {
                    next.push(TimeRange::new(word.end_us, iv.end_us));
                }
            }
        }
        intervals = next;
        if intervals.is_empty() {
            return None;
        }
    }

    let preferred = silence.midpoint_us();
    if intervals.iter().any(|r| r.contains_us(preferred)) {
        return Some(preferred);
    }
    let chosen = intervals.into_iter().min_by_key(|r| {
        let d = if preferred < r.start_us {
            r.start_us - preferred
        } else if preferred >= r.end_us {
            preferred - r.end_us + 1
        } else {
            0
        };
        (d, std::cmp::Reverse(r.duration_us()))
    })?;
    Some(chosen.start_us + chosen.duration_us() / 2)
}
