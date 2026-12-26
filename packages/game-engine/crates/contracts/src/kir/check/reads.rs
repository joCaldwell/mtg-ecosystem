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
    let env = trigger_env();
    let mut walk = Walk::scan(&env, None);
    walk.event_reads = Some(EventReads::default());
    walk.program(program)?;
    Ok(walk.event_reads.expect("event read scan initialized"))
}

/// The event players an intervening "if" names (CR 603.4). Each condition
/// in it, and each side of a comparison, is scanned on its own: an operand
/// only a trigger's condition may read, such as a control history, stops
/// its own scan and hides no other's players.
pub fn event_players(condition: &Cond) -> BTreeSet<EventPlayerRole> {
    let env = trigger_env();
    let mut players = BTreeSet::new();
    let mut scan = |read: &dyn Fn(&mut Walk) -> Result<(), KirError>| {
        let mut walk = Walk::scan(&env, None);
        walk.event_reads = Some(EventReads::default());
        let _ = read(&mut walk);
        players.extend(walk.event_reads.unwrap_or_default().players);
    };
    condition.any_cond(&mut |part| {
        if let Cond::Compare { left, right, .. } = part {
            scan(&|walk| walk.amount(left));
            scan(&|walk| walk.amount(right));
        } else {
            scan(&|walk| walk.condition(part));
        }
        false
    });
    players
}

/// CR 603.3b, 113.7: whether nothing `ability` does depends on which object
/// its source is, so equal ones of several sources act alike. That is proved
/// only for what players, tokens and counters are told directly: damage and
/// lasting effects keep their source, a target is chosen by its source's
/// qualities, a kept choice is its source's (CR 607.2d), a chapter's end can
/// sacrifice its source (CR 715.4), and a delayed or reflexive ability isn't
/// inspected here.
pub fn acts_without_source(ability: &TriggeredAbility) -> bool {
    let plain = |Instruction::Kernel { node, .. }: &Instruction| {
        let mut plain = !node.any_node(&mut |n| {
            matches!(
                n,
                Node::Delayed { .. } | Node::Reflexive { .. } | Node::Choose { keep: Some(_), .. }
            )
        });
        super::visit_verbs(node, &mut |verb| {
            plain &= matches!(
                verb.family(),
                VerbFamily::Player | VerbFamily::Tokens | VerbFamily::Counters
            );
        });
        plain
    };
    let env = trigger_env();
    let mut walk = Walk::scan(&env, None);
    ability.modal.is_none()
        && ability.chapter.is_none()
        && ability.program.targets.is_empty()
        && !ability.condition.action_once_each_turn()
        && (ability.condition.intervening_if()).is_none_or(source_free_condition)
        && ability.program.instructions.iter().all(plain)
        && walk.program(&ability.program).is_ok()
        && walk.source_free()
}

fn trigger_env() -> Env<'static> {
    Env {
        context: Context::Triggered,
        ..scan_env()
    }
}

/// CR 601.2h, 608.2h: a scalar operand supplied by the paid cost.
#[derive(Clone, Copy)]
pub enum CostRead {
    Stat { term: Option<u8>, stat: Stat },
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
