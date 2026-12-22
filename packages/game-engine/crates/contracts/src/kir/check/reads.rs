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
    scan_event(|walk| walk.program(program))
}

/// The event players an intervening "if" names (CR 603.4).
pub fn event_players(condition: &Cond) -> Result<BTreeSet<EventPlayerRole>, KirError> {
    Ok(scan_event(|walk| walk.condition(condition))?.players)
}

fn scan_event(
    read: impl FnOnce(&mut Walk) -> Result<(), KirError>,
) -> Result<EventReads, KirError> {
    let env = Env {
        context: Context::Triggered,
        ..scan_env()
    };
    let mut walk = Walk::scan(&env, None);
    walk.event_reads = Some(EventReads::default());
    read(&mut walk)?;
    Ok(walk.event_reads.expect("event read scan initialized"))
}

/// CR 601.2h, 608.2h: a scalar operand supplied by the paid cost.
#[derive(Clone, Copy)]
pub enum CostRead {
    Stat(Stat),
    Amount,
}

/// Find a single cost amount read by this invocation, never a child trigger.
/// Only counter removal fixes a variable count at payment.
pub fn cost_reads(
    program: &SpellProgram,
    context: Context,
    counter_removal: bool,
) -> Result<Option<CostRead>, KirError> {
    let env = Env {
        context,
        ..scan_env()
    };
    let mut walk = Walk::scan(&env, None);
    let mut reads = Vec::new();
    walk.cost_reads = Some(&mut reads);
    walk.program(program)?;
    Ok(match reads.as_slice() {
        [CostRead::Amount] if !counter_removal => None,
        [read] => Some(*read),
        _ => None,
    })
}
