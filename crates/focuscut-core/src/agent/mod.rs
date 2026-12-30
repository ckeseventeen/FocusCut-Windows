pub mod auditor;
pub mod context;
pub mod proposal;
mod proposal_apply;

pub use auditor::{AuditFinding, AuditSeverity, ProjectAuditReport, ProjectAuditor};
pub use context::{
    ActivitySummary, ProjectContextExporter, ProjectContextSnapshot, ProjectFingerprints,
    UtteranceSummary,
};
pub use proposal::{
    EditProposal, EditProposalEngine, EditProposalError, ProposalItemReview,
    ProposalSubmitReceipt, ProposalValidationReport, ProposedCut, ProposedTextReplacement,
};
