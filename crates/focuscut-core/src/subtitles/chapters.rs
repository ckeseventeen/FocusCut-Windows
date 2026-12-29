use crate::constants::AppConstants;
use crate::model::{PrompterTelemetry, ScriptDocument, SegmentStatus, Timeline, Transcript};
use crate::subtitles::SubtitleGenerator;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoChapter {
    pub id: String,
    pub title: String,
    pub source_start_us: i64,
    pub output_start_us: i64,
    pub source: String,
}

pub struct ChapterGenerator;

impl ChapterGenerator {
    pub fn generate(
        timeline: &Timeline,
        transcript: Option<&Transcript>,
        script: Option<&ScriptDocument>,
        telemetry: Option<&PrompterTelemetry>,
        min_gap_us: i64,
    ) -> Vec<VideoChapter> {
        let mut keeps: Vec<_> = timeline
            .segments
            .iter()
            .filter(|s| s.status == SegmentStatus::Keep && s.range().is_ordered())
            .collect();
        keeps.sort_by_key(|s| s.source_start_us);
        let Some(first_keep) = keeps.first() else {
            return Vec::new();
        };

        let mut chapters = Vec::new();
        if let Some(tel) = telemetry {
            if !tel.chapter_markers.is_empty() {
                let mut markers = tel.chapter_markers.clone();
                markers.sort_by_key(|m| m.time_us);
                for m in markers {
                    let Some(out_us) = SubtitleGenerator::map_source_to_output_us(m.time_us, timeline) else {
                        continue;
                    };
                    let title = m.title.trim();
                    if title.is_empty() {
                        continue;
                    }
                    if chapters
                        .last()
                        .is_some_and(|last: &VideoChapter| out_us - last.output_start_us < 1_000_000)
                    {
                        continue;
                    }
                    chapters.push(VideoChapter {
                        id: format!("ch_{:04}", chapters.len() + 1),
                        title: title.into(),
                        source_start_us: m.time_us,
                        output_start_us: out_us,
                        source: "prompter_telemetry".into(),
                    });
                }
                if !chapters.is_empty() && chapters[0].output_start_us > 500_000 {
                    let opening = script
                        .and_then(|s| s.chapters.first().cloned().or_else(|| Some(s.title.clone())))
                        .unwrap_or_else(|| "开场".into());
                    chapters.insert(
                        0,
                        VideoChapter {
                            id: "ch_0000".into(),
                            title: opening,
                            source_start_us: first_keep.source_start_us,
                            output_start_us: 0,
                            source: "prompter_telemetry".into(),
                        },
                    );
                }
                if !chapters.is_empty() {
                    return reindex(chapters);
                }
            }
        }

        let fallback = script
            .and_then(|s| s.chapters.first().cloned())
            .or_else(|| first_keep.reason.clone())
            .unwrap_or_else(|| "开场".into());
        chapters.push(VideoChapter {
            id: "ch_0001".into(),
            title: snippet_title(first_keep.source_start_us, transcript, &fallback),
            source_start_us: first_keep.source_start_us,
            output_start_us: 0,
            source: "silence_boundary".into(),
        });

        if let Some(tr) = transcript {
            let mut silences = tr.silences.clone();
            silences.sort_by_key(|s| s.start_us);
            for s in silences {
                if s.end_us - s.start_us < min_gap_us {
                    continue;
                }
                let Some(out_us) = SubtitleGenerator::map_source_to_output_us(s.end_us, timeline) else {
                    continue;
                };
                if out_us - chapters.last().unwrap().output_start_us < 5_000_000 {
                    continue;
                }
                let fb = format!("第 {} 部分", chapters.len() + 1);
                chapters.push(VideoChapter {
                    id: format!("ch_{:04}", chapters.len() + 1),
                    title: snippet_title(s.end_us, Some(tr), &fb),
                    source_start_us: s.end_us,
                    output_start_us: out_us,
                    source: "silence_boundary".into(),
                });
            }
        }

        if chapters.len() == 1 && keeps.len() > 1 {
            let mut cursor = first_keep.range().duration_us();
            for seg in &keeps[1..] {
                if let Some(reason) = seg.reason.as_deref().map(str::trim) {
                    if !reason.is_empty()
                        && reason != "保留片段"
                        && reason != "保留内容"
                        && cursor - chapters.last().unwrap().output_start_us >= 5_000_000
                    {
                        chapters.push(VideoChapter {
                            id: format!("ch_{:04}", chapters.len() + 1),
                            title: reason.into(),
                            source_start_us: seg.source_start_us,
                            output_start_us: cursor,
                            source: "segment_reason".into(),
                        });
                    }
                }
                cursor += seg.range().duration_us();
            }
        }

        reindex(chapters)
    }

    pub fn generate_default(
        timeline: &Timeline,
        transcript: Option<&Transcript>,
        script: Option<&ScriptDocument>,
        telemetry: Option<&PrompterTelemetry>,
    ) -> Vec<VideoChapter> {
        Self::generate(
            timeline,
            transcript,
            script,
            telemetry,
            AppConstants::CHAPTER_DEFAULT_GAP_US,
        )
    }

    pub fn format_youtube_timestamps(chapters: &[VideoChapter]) -> String {
        chapters
            .iter()
            .map(|c| format!("{} {}", format_ts(c.output_start_us), c.title))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

fn format_ts(us: i64) -> String {
    let total_sec = us.max(0) / 1_000_000;
    let sec = total_sec % 60;
    let total_min = total_sec / 60;
    let min = total_min % 60;
    let hours = total_min / 60;
    if hours > 0 {
        format!("{hours}:{min:02}:{sec:02}")
    } else {
        format!("{min:02}:{sec:02}")
    }
}

fn snippet_title(after_us: i64, transcript: Option<&Transcript>, fallback: &str) -> String {
    let Some(tr) = transcript else {
        return fallback.into();
    };
    let following: Vec<&str> = tr
        .words
        .iter()
        .filter(|w| w.start_us >= after_us && w.start_us <= after_us + 6_000_000)
        .take(6)
        .map(|w| w.text.as_str())
        .collect();
    if following.is_empty() {
        return fallback.into();
    }
    let combined = following.join("");
    let trimmed = combined.trim();
    if trimmed.is_empty() {
        return fallback.into();
    }
    trimmed.chars().take(14).collect()
}

fn reindex(list: Vec<VideoChapter>) -> Vec<VideoChapter> {
    list.into_iter()
        .enumerate()
        .map(|(i, mut c)| {
            c.id = format!("ch_{:04}", i + 1);
            c
        })
        .collect()
}
