use crate::agent::context::ProjectContextExporter;
use crate::audio::{AudioMeasurement, IdleGapDetector};
use crate::constants::AppConstants;
use crate::edl::EdlValidator;
use crate::model::{SegmentStatus, Timeline, TrackType};
use crate::package::{ProjectPackage, ProjectPackageError};
use crate::subtitles::{FillerCategory, FillerWordDetector};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AuditSeverity {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditFinding {
    pub code: String,
    pub severity: AuditSeverity,
    pub message: String,
    pub time_us: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectAuditReport {
    pub status: String,
    pub project_fingerprint: String,
    pub source_duration_us: i64,
    pub timeline_duration_us: i64,
    pub error_count: usize,
    pub warning_count: usize,
    pub findings: Vec<AuditFinding>,
}

pub struct ProjectAuditor;

impl ProjectAuditor {
    pub fn audit(pkg: &ProjectPackage) -> Result<ProjectAuditReport, ProjectPackageError> {
        let project = pkg.load_project()?;
        let fps = ProjectContextExporter::compute_fingerprints(pkg)?;
        let mut findings = Vec::new();

        for track in &project.tracks {
            if !pkg.track_path(track).exists() {
                findings.push(AuditFinding {
                    code: "missing_media".into(),
                    severity: AuditSeverity::Error,
                    message: format!("缺少声明的轨道文件：{}", track.file),
                    time_us: None,
                });
            }
        }

        let timeline: Timeline = if pkg.timeline_json().exists() {
            let bytes = pkg.load_timeline_data()?;
            let res = EdlValidator::validate_bytes(&bytes, project.source_duration_us);
            if !res.is_valid {
                for err in res.errors {
                    findings.push(AuditFinding {
                        code: "edl_invalid".into(),
                        severity: AuditSeverity::Error,
                        message: err.to_string(),
                        time_us: None,
                    });
                }
            }
            serde_json::from_slice(&bytes).unwrap_or_default()
        } else {
            findings.push(AuditFinding {
                code: "missing_timeline".into(),
                severity: AuditSeverity::Warning,
                message: "缺少 data/timeline.json".into(),
                time_us: None,
            });
            Timeline::default()
        };

        if let Some(mic) = project.tracks.iter().find(|t| t.track_type == TrackType::Microphone) {
            if mic.file.to_ascii_lowercase().ends_with(".wav") && pkg.track_path(mic).exists() {
                if let Ok(wave) = pkg.load_wave(mic) {
                    let report = AudioMeasurement::measure_splices_with_offset(
                        &timeline,
                        &wave,
                        mic.start_offset_us,
                    );
                    for c in report.cuts {
                        if !c.within_limit {
                            findings.push(AuditFinding {
                                code: "splice_audio_jump".into(),
                                severity: AuditSeverity::Warning,
                                message: format!(
                                    "切点跳变 {:.1} dB 超过 {:.1} dB 上限",
                                    c.jump_db, report.limit_db
                                ),
                                time_us: Some(c.cut_us),
                            });
                        }
                    }
                }
            }
        }

        let mut zooms = timeline.zooms.clone();
        zooms.sort_by_key(|z| z.source_start_us);
        for (i, z) in zooms.iter().enumerate() {
            let dur = z.range().duration_us();
            if dur < AppConstants::ZOOM_MIN_EFFECTIVE_DURATION_US {
                findings.push(AuditFinding {
                    code: "zoom_too_short".into(),
                    severity: AuditSeverity::Warning,
                    message: format!("缩放 {} 仅持续 {}ms，可能引起闪放", z.id, dur / 1_000),
                    time_us: Some(z.source_start_us),
                });
            }
            if z.scale > AppConstants::ZOOM_AUDIT_MAX_RECOMMENDED_SCALE {
                findings.push(AuditFinding {
                    code: "zoom_scale_high".into(),
                    severity: AuditSeverity::Warning,
                    message: format!(
                        "缩放 {} 倍率 {:.2}× 偏高（建议 ≤ {:.1}×）",
                        z.id,
                        z.scale,
                        AppConstants::ZOOM_AUDIT_MAX_RECOMMENDED_SCALE
                    ),
                    time_us: Some(z.source_start_us),
                });
            }
            if i > 0 {
                let prev = &zooms[i - 1];
                let gap = z.source_start_us - prev.source_end_us;
                let dist = (z.target_point.x - prev.target_point.x)
                    .hypot(z.target_point.y - prev.target_point.y);
                if gap < 1_000_000 && dist > 0.45 {
                    findings.push(AuditFinding {
                        code: "zoom_rapid_whiplash".into(),
                        severity: AuditSeverity::Warning,
                        message: format!(
                            "缩放 {} → {} 跨屏跳跃过快（间隔 {}ms）",
                            prev.id,
                            z.id,
                            gap / 1_000
                        ),
                        time_us: Some(z.source_start_us),
                    });
                }
            }
        }

        if let Ok(redactions) = pkg.load_redactions() {
            for r in redactions {
                if !r.is_valid() || r.source_end_us > project.source_duration_us {
                    findings.push(AuditFinding {
                        code: "invalid_redaction".into(),
                        severity: AuditSeverity::Error,
                        message: format!("打码区域 {} 坐标或时间范围非法", r.id),
                        time_us: Some(r.source_start_us),
                    });
                }
            }
        }

        let events = if pkg.mouse_events_jsonl().exists() {
            pkg.load_mouse_events().unwrap_or_default()
        } else {
            Vec::new()
        };
        if pkg.transcript_json().exists() {
            if let Ok(tr) = pkg.load_transcript() {
                let cuts: Vec<_> = timeline
                    .segments
                    .iter()
                    .filter(|s| s.status == SegmentStatus::Cut)
                    .map(|s| s.range())
                    .collect();
                let fillers = FillerWordDetector::detect(&tr, &events)
                    .into_iter()
                    .filter(|f| {
                        matches!(f.category, FillerCategory::Certain | FillerCategory::StutterRepeat)
                            && !cuts.iter().any(|r| r.contains_us(f.start_us))
                    })
                    .count();
                if fillers > 0 {
                    findings.push(AuditFinding {
                        code: "residual_fillers".into(),
                        severity: AuditSeverity::Info,
                        message: format!("保留段内仍有 {fillers} 处可清理的明确口头禅/口吃重复"),
                        time_us: None,
                    });
                }
                let idle = IdleGapDetector::detect(
                    project.source_duration_us,
                    &events,
                    &tr.words,
                    AppConstants::IDLE_GAP_MIN_DURATION_US,
                    AppConstants::IDLE_GAP_KEEP_PADDING_US,
                )
                .into_iter()
                .filter(|g| !cuts.iter().any(|r| r.contains_us(g.cut_start_us)))
                .count();
                if idle > 0 {
                    findings.push(AuditFinding {
                        code: "residual_idle_gaps".into(),
                        severity: AuditSeverity::Info,
                        message: format!("检测到 {idle} 处无操作长空档可进一步收紧"),
                        time_us: None,
                    });
                }
            }
        }

        let error_count = findings.iter().filter(|f| f.severity == AuditSeverity::Error).count();
        let warning_count = findings.iter().filter(|f| f.severity == AuditSeverity::Warning).count();
        let status = if error_count > 0 {
            "fail"
        } else if warning_count > 0 {
            "warn"
        } else {
            "pass"
        };

        Ok(ProjectAuditReport {
            status: status.into(),
            project_fingerprint: fps.project_fingerprint,
            source_duration_us: project.source_duration_us,
            timeline_duration_us: timeline.timeline_duration_us(),
            error_count,
            warning_count,
            findings,
        })
    }
}
