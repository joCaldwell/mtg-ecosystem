//! A record of the reference selections Rust made while lowering one card.
//!
//! The Rust antecedent rule and the proved account are the only source of
//! meaning; witnesses read this record to name what they chose. Recording is
//! off unless [`traced`] enables it on the current thread, and never changes
//! lowering.
use serde::Serialize;
use std::cell::RefCell;

/// One pronoun the lowerer bound, keyed by its printed block.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Bound {
    pub block: u32,
    /// The printed pronoun: `it` or `that`.
    pub word: &'static str,
    pub resolved: Resolved,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "ref", rename_all = "kebab-case")]
pub enum Resolved {
    Source,
    Target {
        selection: String,
    },
    EventObject {
        role: String,
        /// The trigger's event object is the source itself (CR 201.5).
        is_source: bool,
    },
    StepResult {
        step: String,
        role: &'static str,
    },
    Other {
        reference: String,
    },
}

#[derive(Default)]
pub(crate) struct Trace {
    pub bound: Vec<Bound>,
    /// The account Rust proved from the printed card, for witnesses that
    /// pin it.
    pub proved_account: Option<serde_json::Value>,
}

thread_local! {
    static TRACE: RefCell<Option<Trace>> = const { RefCell::new(None) };
}

pub(crate) fn record(bound: impl FnOnce() -> Bound) {
    TRACE.with(|trace| {
        if let Some(trace) = trace.borrow_mut().as_mut() {
            trace.bound.push(bound());
        }
    });
}

pub(crate) fn record_proved_account(account: impl FnOnce() -> serde_json::Value) {
    TRACE.with(|trace| {
        if let Some(trace) = trace.borrow_mut().as_mut() {
            trace.proved_account = Some(account());
        }
    });
}

/// Run `work` with recording enabled and return what it recorded.
pub fn traced<T>(work: impl FnOnce() -> T) -> (T, Vec<Bound>) {
    let (result, recorded) = traced_record(work);
    (result, recorded.bound)
}

pub(crate) fn traced_record<T>(work: impl FnOnce() -> T) -> (T, Trace) {
    let previous = TRACE.with(|trace| trace.replace(Some(Trace::default())));
    let result = work();
    let recorded = TRACE
        .with(|trace| trace.replace(previous))
        .unwrap_or_default();
    (result, recorded)
}
