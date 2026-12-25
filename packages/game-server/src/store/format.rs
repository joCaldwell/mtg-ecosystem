//! Canonical durable-record formatting, execution-status JSON, and deferred record staging.
use super::{DurableRecord, ExecutionUpdate, Head};
use crate::protocol::{CommandExecutionStatus, RejectionReason, SubmissionResult};
use mtg_contracts::canonical;

pub(crate) struct PreparedCommandCommit {
    pub seat: u8,
    pub command_id: String,
    pub request_json: String,
    pub result_json: String,
    pub initial_status_json: &'static str,
    pub accepted: bool,
}
pub(crate) struct WorkerTransition {
    pub expected: Head,
    pub next_boundary: u64,
    pub state_sha256: Option<String>,
    pub record_json: String,
    pub command: Option<PreparedCommandCommit>,
    pub publications: mtg_core::Seats<Vec<crate::views::Encoded>>,
    pub execution_updates: Vec<ExecutionUpdate>,
}
pub(crate) fn execution_status_json(status: &CommandExecutionStatus) -> &'static str {
    let json = match status {
        CommandExecutionStatus::Pending => r#"{"status":"pending"}"#,
        CommandExecutionStatus::ConsumedByRules => r#"{"status":"consumed_by_rules"}"#,
        CommandExecutionStatus::DiscardedByDeparture => r#"{"status":"discarded_by_departure"}"#,
        CommandExecutionStatus::Cancelled => r#"{"status":"cancelled"}"#,
        CommandExecutionStatus::Rejected {
            reason: RejectionReason::StaleRevision,
        } => r#"{"reason":"stale_revision","status":"rejected"}"#,
        CommandExecutionStatus::Rejected {
            reason: RejectionReason::InvalidResponse,
        } => r#"{"reason":"invalid_response","status":"rejected"}"#,
        CommandExecutionStatus::Rejected {
            reason: RejectionReason::AlreadyFinished,
        } => r#"{"reason":"already_finished","status":"rejected"}"#,
        CommandExecutionStatus::Rejected {
            reason: RejectionReason::ResourcePaused,
        } => r#"{"reason":"resource_paused","status":"rejected"}"#,
        CommandExecutionStatus::Rejected {
            reason: RejectionReason::Cancelled,
        } => r#"{"reason":"cancelled","status":"rejected"}"#,
    };
    #[cfg(debug_assertions)]
    debug_assert_eq!(json, canonical(status).unwrap());
    json
}
pub(crate) fn initial_execution_status_json(result: &SubmissionResult) -> &'static str {
    match result {
        SubmissionResult::Accepted { .. } => r#"{"status":"pending"}"#,
        SubmissionResult::Rejected {
            reason: RejectionReason::Cancelled,
            ..
        } => r#"{"status":"cancelled"}"#,
        SubmissionResult::Rejected { reason, .. } => {
            execution_status_json(&CommandExecutionStatus::Rejected { reason: *reason })
        }
    }
}
pub(crate) fn format_durable_record(
    head: &Head,
    before_boundary: u64,
    before_state_sha256: Option<&str>,
    record_json: &str,
) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(record_json.len() + 256);
    out.push_str(r#"{"before_boundary":"#);
    let _ = write!(out, "{before_boundary}");
    out.push_str(r#","before_state_sha256":"#);
    match before_state_sha256 {
        Some(sha) => {
            out.push('"');
            out.push_str(sha);
            out.push('"');
        }
        None => out.push_str("null"),
    }
    out.push_str(r#","head":{"boundary":"#);
    let _ = write!(
        out,
        "{},\"sequence\":{},\"state_sha256\":",
        head.boundary, head.sequence
    );
    match head.state_sha256.as_deref() {
        Some(sha) => {
            out.push('"');
            out.push_str(sha);
            out.push('"');
        }
        None => out.push_str("null"),
    }
    out.push_str(r#"},"record":"#);
    out.push_str(record_json);
    out.push('}');
    #[cfg(debug_assertions)]
    {
        let expected = canonical(&DurableRecord {
            head: head.clone(),
            before_boundary,
            before_state_sha256: before_state_sha256.map(str::to_owned),
            record: serde_json::from_str(record_json).expect("valid worker record json"),
        })
        .expect("canonical durable record");
        debug_assert_eq!(out, expected);
    }
    out
}
pub(crate) fn durable_record_bound_len(
    sequence: u64,
    boundary: u64,
    before_boundary: u64,
    before_state_sha256: Option<&str>,
    record_json_len: usize,
) -> usize {
    fn digits(mut n: u64) -> usize {
        let mut count = 1;
        while n >= 10 {
            n /= 10;
            count += 1;
        }
        count
    }
    // `{"before_boundary":` (19) + digits(before_boundary)
    // `,"before_state_sha256":` (23) + (4 or 2 + len)
    // `,"head":{"boundary":` (20) + digits(boundary)
    // `,"sequence":` (12) + digits(sequence)
    // `,"state_sha256":"` + 64 + `"` (82)
    // `},"record":` (11) + record_json_len + `}` (1)
    let before_sha_len = match before_state_sha256 {
        Some(sha) => sha.len() + 2,
        None => 4,
    };
    19 + digits(before_boundary)
        + 23
        + before_sha_len
        + 20
        + digits(boundary)
        + 12
        + digits(sequence)
        + 82
        + 11
        + record_json_len
        + 1
}
pub(super) enum DeferredRecord {
    Value(DurableRecord),
    Preformatted {
        head: Head,
        before_boundary: u64,
        before_state_sha256: Option<String>,
        record_json: String,
    },
}
impl DeferredRecord {
    pub(super) fn head(&self) -> &Head {
        match self {
            Self::Value(record) => &record.head,
            Self::Preformatted { head, .. } => head,
        }
    }
    pub(super) fn head_mut(&mut self) -> &mut Head {
        match self {
            Self::Value(record) => &mut record.head,
            Self::Preformatted { head, .. } => head,
        }
    }
    pub(super) fn into_head(self) -> Head {
        match self {
            Self::Value(record) => record.head,
            Self::Preformatted { head, .. } => head,
        }
    }
    pub(super) fn format_body(&self) -> Result<String, String> {
        match self {
            Self::Value(record) => canonical(record),
            Self::Preformatted {
                head,
                before_boundary,
                before_state_sha256,
                record_json,
            } => Ok(format_durable_record(
                head,
                *before_boundary,
                before_state_sha256.as_deref(),
                record_json,
            )),
        }
    }
}
