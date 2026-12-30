use crate::agent::context::ProjectContextExporter;
use crate::constants::AppConstants;
use crate::edl::EdlValidator;
use crate::model::{Layout, RedactionRegion, Timeline, Zoom};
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
            let base_tl = project_load_timeline(pkg, project.source_duration_us)?;
            match crate::agent::proposal_apply::build_proposal_candidate(
                proposal,
                &base_tl,
                transcript.as_ref(),
                &reviews,
                project.source_duration_us,
                false,
                Layout::MacWithPip,
            ) {
                Ok((tl, _)) => Some(tl.timeline_duration_us()),
                Err(e) => {
                    errors.push(e.to_string());
                    None
                }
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

        let review_count = report.reviews.iter().filter(|r| r.requires_review).count();
        let mut applied = false;
        let mut tl_duration = None;

        // Build and validate the full candidate BEFORE writing anything to disk.
        let prepared = if auto_apply {
            let project = pkg.load_project()?;
            let base_tl = project_load_timeline(pkg, project.source_duration_us)?;
            let tr = if pkg.transcript_json().exists() {
                Some(pkg.load_transcript()?)
            } else {
                None
            };
            let (next_tl, next_tr) = crate::agent::proposal_apply::build_proposal_candidate(
                proposal,
                &base_tl,
                tr.as_ref(),
                &report.reviews,
                project.source_duration_us,
                apply_unchecked,
                Layout::MacWithPip,
            )?;
            let edl_check = EdlValidator::validate_timeline(&next_tl, project.source_duration_us);
            if !edl_check.is_valid {
                return Err(EditProposalError::ValidationFailed(
                    edl_check.errors.into_iter().map(|e| e.to_string()).collect(),
                ));
            }
            Some((project.source_duration_us, next_tl, next_tr))
        } else {
            None
        };

        pkg.write_json(proposal, &stored_path)?;

        if let Some((source_duration_us, next_tl, next_tr)) = prepared {
            let store = TimelineSnapshotStore::new(pkg.clone());
            store.commit_with_transcript(&next_tl, next_tr.as_ref(), source_duration_us)?;
            if let Some(redactions) = &proposal.redactions {
                pkg.save_redactions(redactions.clone())?;
            }
            tl_duration = Some(next_tl.timeline_duration_us());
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

fn project_load_timeline(
    pkg: &ProjectPackage,
    source_duration_us: i64,
) -> Result<Timeline, crate::package::ProjectPackageError> {
    pkg.load_timeline_or_default(source_duration_us)
}
