use crate::agent::context::ProjectContextExporter;
use crate::constants::AppConstants;
use crate::edl::EdlValidator;
use crate::llm::{RoughCutAction, RoughCutApplier, RoughCutSuggestion};
use crate::model::{Layout, RedactionRegion, Segment, Timeline, Transcript, Zoom};
use crate::package::{ProjectPackage, TimelineSnapshotStore};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

fn default_schema() -> i32 {
    AppConstants::SCHEMA_VERSION
}
fn default_cat() -> String {
    "abandoned_take".into()
}
fn default_conf() -> String {
    "high".into()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProposedCut {
    pub source_start_us: Option<i64>,
    pub source_end_us: Option<i64>,
    pub from_word_index: Option<usize>,
    pub to_word_index: Option<usize>,
    #[serde(default = "default_cat")]
    pub category: String,
    pub reason: String,
    #[serde(default = "default_conf")]
    pub confidence: String,
    pub screen_action_redundant: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProposedTextReplacement {
    pub word_index: usize,
    pub expected_text: String,
    pub replacement_text: String,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditProposal {
    #[serde(default = "default_schema")]
    pub schema_version: i32,
    pub proposal_id: Option<String>,
    pub project_fingerprint: String,
    pub context_fingerprint: String,
    pub summary: String,
    #[serde(default)]
    pub cuts: Vec<ProposedCut>,
    #[serde(default)]
    pub replacements: Vec<ProposedTextReplacement>,
    pub zooms: Option<Vec<Zoom>>,
    pub redactions: Option<Vec<RedactionRegion>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProposalItemReview {
    pub index: usize,
    pub kind: String,
    pub default_checked: bool,
    pub requires_review: bool,
    pub flags: Vec<String>,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProposalValidationReport {
    pub ok: bool,
    pub fingerprint_matched: bool,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    pub reviews: Vec<ProposalItemReview>,
    pub projected_duration_us: Option<i64>,
    pub projected_cut_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProposalSubmitReceipt {
    pub proposal_id: String,
    pub stored_path: String,
    pub applied: bool,
    pub requires_user_review_count: usize,
    pub timeline_duration_us: Option<i64>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Error)]
pub enum EditProposalError {
    #[error("dual fingerprint mismatch: project changed since context snapshot")]
    FingerprintMismatch,
    #[error("proposal validation failed: {0:?}")]
    ValidationFailed(Vec<String>),
    #[error("package error: {0}")]
    Package(#[from] crate::package::ProjectPackageError),
    #[error("snapshot error: {0}")]
    Snapshot(#[from] crate::package::SnapshotError),
    #[error("llm apply error: {0}")]
    Llm(#[from] crate::llm::LlmError),
}

pub struct EditProposalEngine;

impl EditProposalEngine {
    pub fn validate(proposal: &EditProposal, pkg: &ProjectPackage) -> Result<ProposalValidationReport, EditProposalError> {
        let project = pkg.load_project()?;
        let fps = ProjectContextExporter::compute_fingerprints(pkg)?;
        let fp_matched = proposal.project_fingerprint == fps.project_fingerprint
            && proposal.context_fingerprint == fps.context_fingerprint;

        let mut errors = Vec::new();
        let mut warnings = Vec::new();
        let mut reviews = Vec::new();

        if !fp_matched {
            errors.push("dual fingerprint mismatch (stale context)".into());
        }
        if proposal.schema_version != AppConstants::SCHEMA_VERSION {
            errors.push(format!("unsupported schemaVersion {}", proposal.schema_version));
        }

        let transcript = if pkg.transcript_json().exists() {
            Some(pkg.load_transcript()?)
        } else {
            None
        };

        for (i, cut) in proposal.cuts.iter().enumerate() {
            let mut flags = Vec::new();
            let dur_us = match (cut.source_start_us, cut.source_end_us, cut.from_word_index, cut.to_word_index) {
                (Some(s), Some(e), _, _) => {
                    if s < 0 || e > project.source_duration_us || s >= e {
                        errors.push(format!("cut[{i}] invalid range [{s}, {e})"));
                    }
                    e - s
                }
                (_, _, Some(fw), Some(tw)) => {
                    if let Some(tr) = &transcript {
                        if fw > tw || tw >= tr.words.len() {
                            errors.push(format!("cut[{i}] word range [{fw}..={tw}] out of bounds"));
                            0
                        } else {
                            tr.words[tw].end_us - tr.words[fw].start_us
                        }
                    } else {
                        errors.push(format!("cut[{i}] references word indices but transcript.json is missing"));
                        0
                    }
                }
                _ => {
                    errors.push(format!("cut[{i}] must provide sourceStartUs/EndUs or fromWordIndex/toWordIndex"));
                    0
                }
            };

            let mut needs_review = false;
            if dur_us > AppConstants::PROPOSAL_MAX_AUTO_CUT_US {
                flags.push("long_cut".into());
                needs_review = true;
                warnings.push(format!("cut[{i}] exceeds 30s auto-cut threshold"));
            }
            if cut.confidence != "high" {
                flags.push("non_high_confidence".into());
                needs_review = true;
            }
            if cut.screen_action_redundant == Some(false) {
                flags.push("active_screen_action".into());
                needs_review = true;
            }
            reviews.push(ProposalItemReview {
                index: i,
                kind: "cut".into(),
                default_checked: !needs_review,
                requires_review: needs_review,
                flags,
                reason: cut.reason.clone(),
            });
        }

        for (i, rep) in proposal.replacements.iter().enumerate() {
            if let Some(tr) = &transcript {
                match tr.words.get(rep.word_index) {
                    Some(w) if w.text == rep.expected_text => {}
                    Some(w) => errors.push(format!(
                        "replacement[{i}] expectedText '{}' != actual '{}'",
                        rep.expected_text, w.text
                    )),
                    None => errors.push(format!("replacement[{i}] wordIndex {} out of bounds", rep.word_index)),
                }
            } else {
                errors.push(format!("replacement[{i}] requires transcript.json"));
            }
        }

        if let Some(redactions) = &proposal.redactions {
            for r in redactions {
                if !r.is_valid() || r.source_end_us > project.source_duration_us {
                    errors.push(format!("redaction '{}' has invalid bounds or range", r.id));
                }
            }
        }

        let projected = if errors.is_empty() {
            if let Some(tr) = &transcript {
                let base_tl = load_or_default_timeline(pkg, project.source_duration_us)?;
                let suggestion = to_suggestion(proposal, tr, false);
                match RoughCutApplier::apply(&suggestion, tr, &base_tl, project.source_duration_us, Layout::MacWithPip) {
                    Ok((tl, _)) => Some(tl.timeline_duration_us()),
                    Err(e) => {
                        errors.push(e.to_string());
                        None
                    }
                }
            } else {
                None
            }
        } else {
            None
        };

        Ok(ProposalValidationReport {
            ok: errors.is_empty(),
            fingerprint_matched: fp_matched,
            errors,
            warnings,
            projected_duration_us: projected,
            projected_cut_count: proposal.cuts.len(),
            reviews,
        })
    }

    pub fn submit(
        proposal: &EditProposal,
        pkg: &ProjectPackage,
        auto_apply: bool,
        apply_unchecked: bool,
    ) -> Result<ProposalSubmitReceipt, EditProposalError> {
        let report = Self::validate(proposal, pkg)?;
        if !report.fingerprint_matched {
            return Err(EditProposalError::FingerprintMismatch);
        }
        if !report.ok {
            return Err(EditProposalError::ValidationFailed(report.errors));
        }

        let proposal_id = proposal
            .proposal_id
            .clone()
            .unwrap_or_else(|| format!("prop_{}", Uuid::new_v4().simple()));
        let stored_path = pkg.proposals_dir().join(format!("{proposal_id}.json"));
        pkg.write_json(proposal, &stored_path)?;

        let review_count = report.reviews.iter().filter(|r| r.requires_review).count();
        let mut applied = false;
        let mut tl_duration = None;

        if auto_apply {
            let project = pkg.load_project()?;
            let mut timeline = load_or_default_timeline(pkg, project.source_duration_us)?;
            if let Some(tr) = if pkg.transcript_json().exists() {
                Some(pkg.load_transcript()?)
            } else {
                None
            } {
                let mut suggestion = RoughCutSuggestion {
                    actions: Vec::new(),
                    summary: proposal.summary.clone(),
                };
                for rep in &proposal.replacements {
                    suggestion.actions.push(RoughCutAction::ReplaceText {
                        word_index: rep.word_index,
                        corrected: rep.replacement_text.clone(),
                    });
                }
                for (idx, cut) in proposal.cuts.iter().enumerate() {
                    let allow = apply_unchecked
                        || report.reviews.get(idx).is_some_and(|r| r.default_checked);
                    if !allow {
                        continue;
                    }
                    if let (Some(fw), Some(tw)) = (cut.from_word_index, cut.to_word_index) {
                        suggestion.actions.push(RoughCutAction::CutWordRange {
                            start_index: fw,
                            end_index: tw,
                            reason: cut.reason.clone(),
                        });
                    }
                }
                let (next_tl, next_tr) = RoughCutApplier::apply(
                    &suggestion,
                    &tr,
                    &timeline,
                    project.source_duration_us,
                    Layout::MacWithPip,
                )?;
                timeline = next_tl;
                if !proposal.replacements.is_empty() {
                    pkg.write_json(&next_tr, &pkg.transcript_json())?;
                }
            }
            if let Some(zooms) = &proposal.zooms {
                timeline.zooms = zooms.clone();
            }
            let edl_check = EdlValidator::validate_timeline(&timeline, project.source_duration_us);
            if !edl_check.is_valid {
                return Err(EditProposalError::ValidationFailed(
                    edl_check.errors.into_iter().map(|e| e.to_string()).collect(),
                ));
            }
            let store = TimelineSnapshotStore::new(pkg.clone());
            store.commit(&timeline, project.source_duration_us)?;
            if let Some(redactions) = &proposal.redactions {
                pkg.save_redactions(redactions.clone())?;
            }
            tl_duration = Some(timeline.timeline_duration_us());
            applied = true;
        }

        Ok(ProposalSubmitReceipt {
            proposal_id,
            stored_path: stored_path.display().to_string(),
            applied,
            requires_user_review_count: review_count,
            timeline_duration_us: tl_duration,
            warnings: report.warnings,
        })
    }
}

fn load_or_default_timeline(
    pkg: &ProjectPackage,
    source_duration_us: i64,
) -> Result<Timeline, crate::package::ProjectPackageError> {
    if pkg.timeline_json().exists() {
        Ok(serde_json::from_slice(&pkg.load_timeline_data()?)?)
    } else {
        Ok(Timeline {
            schema_version: AppConstants::SCHEMA_VERSION,
            segments: vec![Segment::keep(
                "seg_0001",
                0,
                source_duration_us,
                Layout::MacWithPip,
                None,
            )],
            zooms: Vec::new(),
        })
    }
}

fn to_suggestion(p: &EditProposal, _tr: &Transcript, include_all: bool) -> RoughCutSuggestion {
    let mut actions = Vec::new();
    for rep in &p.replacements {
        actions.push(RoughCutAction::ReplaceText {
            word_index: rep.word_index,
            corrected: rep.replacement_text.clone(),
        });
    }
    for c in &p.cuts {
        if include_all || c.confidence == "high" {
            if let (Some(fw), Some(tw)) = (c.from_word_index, c.to_word_index) {
                actions.push(RoughCutAction::CutWordRange {
                    start_index: fw,
                    end_index: tw,
                    reason: c.reason.clone(),
                });
            }
        }
    }
    RoughCutSuggestion {
        actions,
        summary: p.summary.clone(),
    }
}
