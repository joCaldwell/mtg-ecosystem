use super::*;

/// Whether a program can distinguish the subjects of a grouped trigger
/// (CR 603.2c). If an operand could not be inspected, the fold has no proof.
pub fn reads_event_subject(program: &SpellProgram) -> bool {
    let env = scan_env();
    let mut walk = Walk::scan(&env, Some(false));
    walk.program(program).is_err() || walk.event_subject == Some(true)
}

/// Event operands the resolution program reads (CR 608.2c).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct EventReads {
    pub objects: BTreeSet<EventObjectRole>,
    pub members: BTreeSet<EventObjectRole>,
    pub players: BTreeSet<EventPlayerRole>,
    pub amount: bool,
    pub stack: bool,
}

/// Delayed and reflexive children get their own invocation's operands. Reads
/// in those bodies do not distinguish options for the enclosing trigger.
pub fn event_reads(program: &SpellProgram) -> Result<EventReads, KirError> {
    let env = Env {
        context: Context::Triggered,
        ..scan_env()
    };
    let mut walk = Walk::scan(&env, None);
    walk.event_reads = Some(EventReads::default());
    walk.program(program)?;
    Ok(walk.event_reads.expect("event read scan initialized"))
}
