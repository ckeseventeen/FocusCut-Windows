use crate::audio::PcmWaveFile;
use crate::constants::AppConstants;
use crate::model::{
    Canvas, Easing, Layout, MouseEvent, MouseEventType, Project, ProjectState, Segment, Silence,
    Style, TargetPoint, Timeline, Track, TrackType, Transcript, Word, Zoom,
};
use crate::package::{ProjectPackage, ProjectPackageError};
use crate::time::TimeRange;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::f64::consts::TAU;
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SampleExpectation {
    pub source_duration_us: i64,
    pub track_count: usize,
    pub start_offsets_us: BTreeMap<String, i64>,
    pub silences_us: Vec<Silence>,
    pub cut_points_us: Vec<i64>,
    pub sample_rate: u32,
    pub bits_per_sample: u16,
}

#[derive(Debug, Clone)]
pub struct SyntheticAudioSpec {
    pub sample_rate: u32,
    pub bits_per_sample: u16,
    pub duration_us: i64,
    pub start_offset_us: i64,
    pub silences: Vec<TimeRange>,
}

pub struct SyntheticAudio;

impl SyntheticAudio {
    pub fn render(spec: &SyntheticAudioSpec) -> PcmWaveFile {
        let total_frames = ((spec.duration_us as i128 * spec.sample_rate as i128) / 1_000_000) as usize;
        let full_scale = if spec.bits_per_sample == 16 {
            32_767.0
        } else {
            8_388_607.0
        };
        let amp = full_scale * 0.25;
        let mut samples = Vec::with_capacity(total_frames);
        let freq_hz = 220.0;

        for frame in 0..total_frames {
            let t_us = (frame as i128 * 1_000_000 / spec.sample_rate as i128) as i64;
            let in_offset = t_us < spec.start_offset_us;
            let in_silence = spec.silences.iter().any(|s| s.contains_us(t_us));
            if in_offset || in_silence {
                samples.push(0);
            } else {
                let t_sec = frame as f64 / spec.sample_rate as f64;
                let s = (TAU * freq_hz * t_sec).sin() * amp;
                samples.push(s.round() as i32);
            }
        }

        PcmWaveFile {
            sample_rate: spec.sample_rate,
            channels: 1,
            bits_per_sample: spec.bits_per_sample,
            samples,
        }
    }
}

pub struct SampleSpec;

impl SampleSpec {
    pub const SOURCE_DURATION_US: i64 = 20_000_000;
    pub const SAMPLE_RATE: u32 = 48_000;
    pub const BITS_PER_SAMPLE: u16 = 24;

    pub fn silences() -> Vec<TimeRange> {
        vec![
            TimeRange::new(3_000_000, 3_500_000),
            TimeRange::new(8_000_000, 8_600_000),
        ]
    }

    pub fn cut_points_us() -> Vec<i64> {
        vec![3_250_000, 8_300_000]
    }

    pub fn start_offsets() -> BTreeMap<String, i64> {
        BTreeMap::from([
            ("t_mac".into(), 0),
            ("t_ios".into(), 42_000),
            ("t_cam".into(), 18_000),
            ("t_mic".into(), 0),
        ])
    }

    pub fn tracks() -> Vec<Track> {
        vec![
            Track {
                id: "t_mac".into(),
                track_type: TrackType::MacScreen,
                device: None,
                file: "media/mac_screen.wav".into(),
                start_offset_us: 0,
            },
            Track {
                id: "t_ios".into(),
                track_type: TrackType::IosScreen,
                device: Some("iPad Pro".into()),
                file: "media/ios_screen.wav".into(),
                start_offset_us: 42_000,
            },
            Track {
                id: "t_cam".into(),
                track_type: TrackType::Camera,
                device: Some("USB Camera".into()),
                file: "media/camera.wav".into(),
                start_offset_us: 18_000,
            },
            Track {
                id: "t_mic".into(),
                track_type: TrackType::Microphone,
                device: Some("Shure MV7".into()),
                file: "media/mic.wav".into(),
                start_offset_us: 0,
            },
        ]
    }

    pub fn project() -> Project {
        Project {
            schema_version: AppConstants::SCHEMA_VERSION,
            created_at: "2026-12-11T10:00:00Z".into(),
            state: ProjectState::Ready,
            canvas: Canvas {
                width: 3840,
                height: 2160,
                fps: AppConstants::DEFAULT_FRAME_RATE,
            },
            style: Style::new("gradient_midnight", 64, 20, "blur_background", true),
            tracks: Self::tracks(),
            source_duration_us: Self::SOURCE_DURATION_US,
        }
    }

    pub fn timeline() -> Timeline {
        Timeline {
            schema_version: AppConstants::SCHEMA_VERSION,
            segments: vec![
                Segment::keep("seg_0001", 0, 3_250_000, Layout::MacWithPip, Some("开场讲解".into())),
                Segment::cut("seg_0002", 3_250_000, 8_300_000, Some("口误重说 + 静音气口".into())),
                Segment::keep(
                    "seg_0003",
                    8_300_000,
                    Self::SOURCE_DURATION_US,
                    Layout::IosShowcase,
                    Some("核心演示".into()),
                ),
            ],
            zooms: vec![
                Zoom {
                    id: "zoom_0001".into(),
                    source_start_us: 1_000_000,
                    source_end_us: 2_400_000,
                    target_point: TargetPoint { x: 0.65, y: 0.32 },
                    scale: 1.8,
                    easing: Easing::Spring,
                },
                Zoom {
                    id: "zoom_0002".into(),
                    source_start_us: 12_000_000,
                    source_end_us: 13_500_000,
                    target_point: TargetPoint { x: 0.4, y: 0.6 },
                    scale: 2.0,
                    easing: Easing::Spring,
                },
            ],
        }
    }

    pub fn transcript() -> Transcript {
        Transcript {
            schema_version: AppConstants::SCHEMA_VERSION,
            language: "zh".into(),
            model: "openai_whisper-large-v3".into(),
            words: vec![
                Word { text: "今天".into(), start_us: 200_000, end_us: 500_000, confidence: 0.94 },
                Word { text: "演示".into(), start_us: 500_000, end_us: 900_000, confidence: 0.91 },
                Word { text: "这个".into(), start_us: 1_200_000, end_us: 1_500_000, confidence: 0.89 },
                Word { text: "功能".into(), start_us: 1_500_000, end_us: 1_900_000, confidence: 0.93 },
                Word { text: "然后".into(), start_us: 9_000_000, end_us: 9_300_000, confidence: 0.87 },
                Word { text: "点击".into(), start_us: 12_100_000, end_us: 12_400_000, confidence: 0.92 },
                Word { text: "这里".into(), start_us: 12_400_000, end_us: 12_800_000, confidence: 0.90 },
            ],
            silences: Self::silences()
                .into_iter()
                .map(|r| Silence { start_us: r.start_us, end_us: r.end_us })
                .collect(),
        }
    }

    pub fn mouse_events() -> Vec<MouseEvent> {
        vec![
            MouseEvent { t_us: 1_000_000, event_type: MouseEventType::Move, x: 0.60, y: 0.35, delta_y: None, key_combo: None },
            MouseEvent { t_us: 1_200_000, event_type: MouseEventType::LeftDown, x: 0.65, y: 0.32, delta_y: None, key_combo: None },
            MouseEvent { t_us: 1_250_000, event_type: MouseEventType::LeftUp, x: 0.65, y: 0.32, delta_y: None, key_combo: None },
            MouseEvent { t_us: 1_800_000, event_type: MouseEventType::Move, x: 0.63, y: 0.33, delta_y: None, key_combo: None },
            MouseEvent { t_us: 12_000_000, event_type: MouseEventType::Move, x: 0.38, y: 0.58, delta_y: None, key_combo: None },
            MouseEvent { t_us: 12_100_000, event_type: MouseEventType::LeftDown, x: 0.40, y: 0.60, delta_y: None, key_combo: None },
            MouseEvent { t_us: 12_150_000, event_type: MouseEventType::LeftUp, x: 0.40, y: 0.60, delta_y: None, key_combo: None },
            MouseEvent { t_us: 12_600_000, event_type: MouseEventType::Scroll, x: 0.40, y: 0.60, delta_y: Some(-3.0), key_combo: None },
        ]
    }

    pub fn expectation() -> SampleExpectation {
        SampleExpectation {
            source_duration_us: Self::SOURCE_DURATION_US,
            track_count: Self::tracks().len(),
            start_offsets_us: Self::start_offsets(),
            silences_us: Self::silences()
                .into_iter()
                .map(|r| Silence { start_us: r.start_us, end_us: r.end_us })
                .collect(),
            cut_points_us: Self::cut_points_us(),
            sample_rate: Self::SAMPLE_RATE,
            bits_per_sample: Self::BITS_PER_SAMPLE,
        }
    }
}

pub struct SampleGenerator;

impl SampleGenerator {
    pub fn generate(root: &Path) -> Result<SampleExpectation, ProjectPackageError> {
        let pkg = ProjectPackage::new(root);
        if root.exists() {
            let _ = fs::remove_dir_all(root);
        }
        for dir in [pkg.media_dir(), pkg.data_dir(), pkg.history_dir(), pkg.derived_dir()] {
            fs::create_dir_all(&dir).map_err(|source| ProjectPackageError::Io {
                path: dir.display().to_string(),
                source,
            })?;
        }
        pkg.write_json(&SampleSpec::project(), &pkg.project_json())?;
        pkg.write_json(&SampleSpec::timeline(), &pkg.timeline_json())?;
        pkg.write_json(&SampleSpec::transcript(), &pkg.transcript_json())?;
        let jsonl = crate::model::MouseEventJsonl::encode(&SampleSpec::mouse_events())?;
        pkg.write_atomically(jsonl.as_bytes(), &pkg.mouse_events_jsonl())?;
        let exp = SampleSpec::expectation();
        pkg.write_json(&exp, &pkg.expected_json())?;

        for track in SampleSpec::tracks() {
            let spec = SyntheticAudioSpec {
                sample_rate: SampleSpec::SAMPLE_RATE,
                bits_per_sample: SampleSpec::BITS_PER_SAMPLE,
                duration_us: SampleSpec::SOURCE_DURATION_US,
                start_offset_us: track.start_offset_us,
                silences: SampleSpec::silences(),
            };
            let wave = SyntheticAudio::render(&spec);
            pkg.write_atomically(&wave.encode(), &pkg.track_path(&track))?;
        }
        Ok(exp)
    }
}
