//! Why a rules operation stopped.
//!
//! A rule step commits atomically. It can fail or suspend for a replacement
//! choice. Callers that still report failures as text convert with `From`.
use crate::engine::{RuleFault, StackId, replacement::OrderRequest};
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RuleError {
    /// A state or snapshot invariant does not hold. The step faults.
    Invariant(String),
    /// A declared capacity or counter is exhausted. The step faults, with
    /// the typed capacity fault when one names the exhausted resource and the
    /// stack entry that was resolving, if any.
    Resource {
        reason: String,
        fault: Option<RuleFault>,
        entry: Option<StackId>,
    },
    /// A proposed input is not a legal choice in this state. Nothing changes.
    Illegal(String),
    /// Roll back the staged step and ask the affected player (CR 616.1).
    ReplacementOrder(Box<OrderRequest>),
}

impl RuleError {
    pub fn invariant(reason: impl Into<String>) -> Self {
        Self::Invariant(reason.into())
    }
    pub fn resource(reason: impl Into<String>) -> Self {
        Self::Resource {
            reason: reason.into(),
            fault: None,
            entry: None,
        }
    }
    /// This failure with the typed capacity fault its change recorded. A
    /// recorded fault makes the failure a resource failure while `entry` resolved.
    pub fn with_fault(self, fault: Option<RuleFault>, entry: Option<StackId>) -> Self {
        match fault {
            Some(fault) => Self::Resource {
                reason: self.into(),
                fault: Some(fault),
                entry,
            },
            None => self,
        }
    }
    /// The typed capacity fault, when this is one.
    pub fn fault(&self) -> Option<&RuleFault> {
        match self {
            Self::Resource { fault, .. } => fault.as_ref(),
            Self::Invariant(_) | Self::Illegal(_) | Self::ReplacementOrder(_) => None,
        }
    }
    /// The stack entry that was resolving at a capacity fault.
    pub fn entry(&self) -> Option<StackId> {
        match self {
            Self::Resource { entry, .. } => *entry,
            Self::Invariant(_) | Self::Illegal(_) | Self::ReplacementOrder(_) => None,
        }
    }
    pub fn illegal(reason: impl Into<String>) -> Self {
        Self::Illegal(reason.into())
    }
    pub fn reason(&self) -> &str {
        match self {
            Self::Invariant(reason) | Self::Resource { reason, .. } | Self::Illegal(reason) => {
                reason
            }
            Self::ReplacementOrder(_) => "rule step awaits a replacement choice",
        }
    }
}

impl fmt::Display for RuleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.reason())
    }
}
impl std::error::Error for RuleError {}

// Text raised by a rules routine that is not yet typed is an invariant
// failure: illegal input and exhausted capacity are named at their source.
impl From<String> for RuleError {
    fn from(reason: String) -> Self {
        Self::Invariant(reason)
    }
}
impl From<&str> for RuleError {
    fn from(reason: &str) -> Self {
        Self::Invariant(reason.into())
    }
}
impl From<RuleError> for String {
    fn from(error: RuleError) -> Self {
        match error {
            RuleError::Invariant(reason)
            | RuleError::Resource { reason, .. }
            | RuleError::Illegal(reason) => reason,
            RuleError::ReplacementOrder(_) => error.reason().into(),
        }
    }
}
