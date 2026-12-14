//! [`check`] proves that a node’s operands meet its executor’s contract.
//! It derives the capabilities and execution tiers of each checked node.
use super::*;
use crate::{
    BeginningStep, ChosenCostAction, ChosenObjectCost, FunctioningZone, Instruction, ObjectCost,
    PermanentFilter, SpellProgram, SpellResolution, SpellTiming,
};

mod counter;
mod counters;
mod damage;
mod destroy;
mod evaluated;
mod library;
mod mana;
mod modify;
mod move_zone;
mod movement;
mod play;
mod player;
mod tap;
mod tokens;
pub(crate) use counters::counter_capabilities;
pub(crate) use mana::{
    check_printed_mana, immediate_mana_program, immediate_trigger_mana_output,
    mana_production_supported,
};
pub use mana::{immediate_mana_payment_supported, mana_ability_tiers, mana_rider};
pub(crate) use tokens::copy_capabilities;

// ---------------------------------------------------------------------------
// Checking
// ---------------------------------------------------------------------------

/// Everything outside a node that its references may read.
#[derive(Clone, Copy, Debug)]
pub struct Env<'a> {
    /// CR 607.2i: optional costs declared on the same printed face.
    pub linked_costs: &'a [crate::OptionalCostDeclaration],
    pub context: Context,
    /// Where the source's ability functions, distinct from its stack entry (CR 113.6).
    pub source_zone: FunctioningZone,
    /// The program's announced target occurrences (CR 601.2c).
    pub targets: &'a [TargetSpec],
    /// The event of a triggered ability (CR 603.2).
    pub event: Option<&'a TriggerCondition>,
    /// CR 601.2h, 602.2b, 118.8: the invocation's cost records exactly one
    /// object, which `Ref::CostResult` reads.
    pub single_cost_object: bool,
    /// CR 113.7a, 608.2h: this activation exiles its own graveyard card as a cost.
    pub exiles_graveyard_source: bool,
    /// CR 601.2b/h, 602.2b: the invocation has one checked chosen
    /// counter removal that records the amount paid.
    pub chosen_counter_removal: bool,
    /// CR 107.3: the object has {X} in its cost.
    pub announced_x: bool,
    /// CR 601.2d: the program divides an amount among its targets, so a
    /// damage hit to, or a counter part on, slot `k` may read
    /// [`Ref::DividedShare`] `k`.
    pub divided: bool,
    /// CR 113.10a, 201.5a: the program is an activated ability a static
    /// grants in quotes, so `Ref::Grantor` names the granting object.
    pub granted: bool,
    /// CR 506.1, 500.2: the program runs only inside a combat phase: its
    /// trigger event or activation window says so
    /// ([`crate::kir::EventPattern::only_in_combat`],
    /// [`crate::ActivationWindow::only_in_combat`]).
    pub in_combat: bool,
    /// CR 607.2d: the source's "as this enters, choose a creature type"
    /// answer is linked to this program, so a hidden-card filter may read it.
    pub linked_type: bool,
    /// CR 303.4: the source face is an Aura, so its host-departure trigger
    /// may read [`Ref::SourceSuccessor`].
    pub aura: bool,
}

/// What a reference denotes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefKind {
    Object,
    Player,
    /// CR 115.4: "any target" - a creature, player or planeswalker.
    Entity,
    StackObject,
    StackOrBattlefield,
    Number,
    /// CR 608.2d: a value (not an object) a resolution choice named.
    ChosenValue,
    CounterKind,
    /// CR 105.4, 608.2d: the colors a resolution choice named, read only
    /// through [`ColorsValue::Chosen`].
    ChosenColors,
    /// CR 701.20a, 701.20e: the cards an inspection shows.
    Inspected,
    Pool,
    /// CR 608.2d: the players a player choice chose together; it denotes
    /// a group, never one player.
    Players,
    /// CR 701.38a-b: a vote's ballots, read only through `Amount::Votes`.
    Votes,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KirError {
    /// A reference names something this context, event or scope lacks.
    Scope(String),
    /// A reference or literal is of the wrong kind for its operand.
    Type(String),
    /// CR 400.2: counting matching cards of a hidden zone would reveal them.
    HiddenCount,
    /// Well formed, but outside the executor’s checked operand or context contract.
    Unaudited(String),
}

impl fmt::Display for KirError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Scope(detail) => write!(f, "kernel reference out of scope: {detail}"),
            Self::Type(detail) => write!(f, "kernel operand type: {detail}"),
            Self::HiddenCount => f.write_str("kernel count over a filtered hidden zone"),
            Self::Unaudited(detail) => write!(f, "unsupported kernel operation: {detail}"),
        }
    }
}

impl From<KirError> for String {
    fn from(error: KirError) -> Self {
        error.to_string()
    }
}

impl KirError {
    /// Locate a failed check in its owning face's printed blocks.
    pub fn at_source_block(&self, source_block: u32) -> String {
        format!("{self} at source block {source_block}")
    }
}

/// What a checked node needs from its surroundings, derived by the walk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DerivedRequirements {
    pub capabilities: BTreeSet<Capability>,
    /// Target occurrences the node reads (CR 601.2c).
    pub target_slots: BTreeSet<u32>,
    pub event_player: bool,
    pub announced_x: bool,
    /// The reviews earned by the executor and operands of the checked node.
    pub tiers: Tiers,
}

impl Default for DerivedRequirements {
    fn default() -> Self {
        Self {
            capabilities: BTreeSet::new(),
            target_slots: BTreeSet::new(),
            event_player: false,
            announced_x: false,
            tiers: Tiers::ALL,
        }
    }
}

/// The single scope-and-type checker for kernel nodes.
pub fn check(node: &Node, env: &Env<'_>) -> Result<DerivedRequirements, KirError> {
    check_with_capture(node, env, None)
}

/// CR 603.7c: what a delayed or reflexive body may read of its creator's
/// capture.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Captured {
    Nothing,
    /// [`SetExpr::Captured`]: the captured incarnations.
    Objects,
    /// [`Ref::Captured`]: a departed target's facts, which name its
    /// controller when its domain records one (CR 608.2h).
    Facts {
        records_controller: bool,
    },
}

/// `nested` is `Some(capture)` for a delayed or reflexive program's body.
fn check_with_capture(
    node: &Node,
    env: &Env<'_>,
    nested: Option<Captured>,
) -> Result<DerivedRequirements, KirError> {
    let mut walk = Walk::new(env);
    walk.capture = nested == Some(Captured::Objects);
    walk.captured_facts = match nested {
        Some(Captured::Facts { records_controller }) => Some(records_controller),
        _ => None,
    };
    walk.nested_trigger = nested.is_some();
    walk.node(node, false)?;
    if node.uses_continuation() {
        walk.out.capabilities.insert(Capability::KernelControlV1);
        walk.out.tiers = Tiers::EXECUTES;
    }
    Ok(walk.out)
}

/// CR 107.3, 608.2h: a number `measured_filter` reads as a set is
/// measured: fixed, X, a count ("where X is the number of ..."; `pred`
/// audits its set), or a stat of the source, a target or the event's
/// object, combined by sums and differences.
fn measured_value(value: &Amount) -> bool {
    match value {
        Amount::Fixed { .. } => true,
        value if value.is_announced_x() => true,
        Amount::Count { .. } => true,
        Amount::StatOf { object, .. } => matches!(
            object,
            Ref::Source | Ref::Target { .. } | Ref::EventObject { .. }
        ),
        Amount::Sum { terms } => terms.iter().all(measured_value),
        Amount::Difference {
            minuend,
            subtrahend,
        } => measured_value(minuend) && measured_value(subtrahend),
        _ => false,
    }
}

/// CR 107.3a, 601.2c, 608.2b, 701.23a: a comparison may use X and
/// fixed offsets. A battlefield target may also read the source's stat
/// (current or last known, CR 113.7a).
fn target_bound(value: &Amount, source: bool) -> bool {
    match value {
        Amount::Fixed { .. } => true,
        Amount::StatOf {
            object: Ref::Source,
            ..
        } => source,
        Amount::Sum { terms } => terms.iter().all(|term| target_bound(term, source)),
        Amount::Difference {
            minuend,
            subtrahend,
        } => target_bound(minuend, source) && target_bound(subtrahend, source),
        _ => value.is_announced_x(),
    }
}

fn target_stat_bound(atom: &Atom) -> bool {
    matches!(
        atom,
        Atom::Power { value, .. } | Atom::Toughness { value, .. } | Atom::ManaValue { value, .. }
            if target_bound(value, true)
    )
}

pub(super) fn audit_target_predicate(
    filter: &Pred,
    graveyard: bool,
    event: Option<&TriggerCondition>,
    per_player: bool,
) -> Result<(), KirError> {
    if filter.0.is_empty() {
        return unaudited("empty target predicate");
    }
    if graveyard {
        for atom in &filter.0 {
            // CR 400.7e, 603.3d: only a death supplies the graveyard
            // incarnation to exclude when announcing a target.
            if let Atom::IsNot {
                object:
                    Ref::EventObject {
                        role: EventObjectRole::ZoneChangeSuccessor,
                    },
            } = atom
                && event.is_some_and(|e| e.pattern().supplies_object(EventObjectRole::Died))
            {
                continue;
            }
            if !matches!(atom, Atom::ManaValue { cmp: Cmp::AtMost, value } if value.is_announced_x())
            {
                Walk::library_card_filter(&Pred(vec![atom.clone()]))?;
            }
        }
        return Ok(());
    }
    filter.0.iter().try_for_each(|atom| match atom {
        // CR 601.2c: a per-player pick's slot names the player it is for;
        // the program's per-player count binds it.
        Atom::ControlledBy {
            player: PlayerExpr::Is {
                who: Ref::PickPlayer,
            },
        } if per_player => Ok(()),
        _ => battlefield_target_atom(atom, true, event),
    })
}

/// The evergreen keywords a battlefield target filter may test.
const TARGET_FILTER_KEYWORDS: [KeywordAbility; 17] = [
    KeywordAbility::Defender,
    KeywordAbility::Flying,
    KeywordAbility::Reach,
    KeywordAbility::Vigilance,
    KeywordAbility::Haste,
    KeywordAbility::Lifelink,
    KeywordAbility::Deathtouch,
    KeywordAbility::Indestructible,
    KeywordAbility::Trample,
    KeywordAbility::FirstStrike,
    KeywordAbility::DoubleStrike,
    KeywordAbility::Menace,
    KeywordAbility::Plainswalk,
    KeywordAbility::Islandwalk,
    KeywordAbility::Swampwalk,
    KeywordAbility::Mountainwalk,
    KeywordAbility::Forestwalk,
];

/// Whether a live permanent target may test this keyword.
pub fn target_filter_keyword(keyword: KeywordAbility) -> bool {
    TARGET_FILTER_KEYWORDS.contains(&keyword)
}

/// CR 400.7: a member's own move this turn on `route`. Entries are read in
/// battlefield sets; departures only where a graveyard move hands each
/// member to the reader as the candidate (`graveyard_card_filter`), since
/// a graveyard count or permission reads History as Unknown.
fn candidate_move(atom: &Atom, route: CandidateRoute) -> bool {
    matches!(atom, Atom::History { query, value, .. }
        if !value.is_negative() && query.event.candidate_route() == Some(route))
}

fn candidate_move_check(atom: &Atom) -> Result<(), KirError> {
    match atom {
        Atom::History { query, .. } => query.check_at(super::HistoryReader::Candidate),
        _ => Ok(()),
    }
}

/// CR 601.2c, 608.2b: a battlefield target's characteristic, status and
/// keyword terms, evaluated on the permanent's current derived facts at
/// announcement and again at resolution (CR 110.5, 506.4, 509.1g,
/// 613.1d-f). Stat bounds are [`target_bound`]s. "Another" (`IsNot` the source) is a
/// top-level conjunct. Controller terms use the target domain, except a
/// player the trigger's `event` supplies.
fn battlefield_target_atom(
    atom: &Atom,
    top: bool,
    event: Option<&TriggerCondition>,
) -> Result<(), KirError> {
    match atom {
        atom if atom.unreadable_attack() => kind("unreadable attack defender test"),
        Atom::Type { .. }
        | Atom::NotType { .. }
        | Atom::AnyType { .. }
        | Atom::Subtype { .. }
        | Atom::NotSubtype { .. }
        | Atom::Legendary
        | Atom::NotLegendary
        | Atom::Basic
        | Atom::NotBasic
        | Atom::ManaCostX {}
        // CR 201.2, 708.2a: names, read on the permanent's copiable values.
        | Atom::Named { .. }
        | Atom::NotNamed { .. }
        | Atom::Color { .. }
        | Atom::NotColor { .. }
        | Atom::Designated {..} | Atom::Tapped
        | Atom::Untapped
        | Atom::Attacking { .. } | Atom::Unblocked
        | Atom::Blocking
        | Atom::Token
        | Atom::NotToken
        // CR 700.9: counters and attachments, read as the permanent is now.
        | Atom::Modified => Ok(()),
        Atom::Keyword { keyword } | Atom::NotKeyword { keyword }
            if target_filter_keyword(*keyword) =>
        {
            Ok(())
        }
        atom if target_stat_bound(atom) => Ok(()),
        // CR 601.2c: another object's stat (a target, a step's result or
        // an event's object) is not read when targets are chosen.
        Atom::Power { .. } | Atom::Toughness { .. } | Atom::ManaValue { .. } => {
            unaudited("target compared object")
        }
        Atom::IsNot {
            object: Ref::Source,
        } if top => Ok(()),
        // CR 603.3d, 608.2b: the trigger's binding freezes the player, so
        // announcement and the resolution recheck read the same one.
        Atom::ControlledBy {
            player:
                PlayerExpr::Is {
                    who: Ref::EventPlayer { role },
                },
        } if top && event.is_some_and(|event| event_supplies(event, *role)) => Ok(()),
        Atom::Counters { counter, value, .. }
            if counter_test_valid(counter.as_ref(), value) =>
        {
            Ok(())
        }
        Atom::History { query, value, .. } if !value.is_negative() && query.event.binds_candidate() => {
            query.check_at(super::HistoryReader::Candidate)
        }
        Atom::AnyOf { alternatives }
            if alternatives.len() >= 2 && alternatives.iter().all(|a| !a.0.is_empty()) =>
        {
            alternatives
                .iter()
                .flat_map(|alternative| &alternative.0)
                .try_for_each(|atom| battlefield_target_atom(atom, false, None))
        }
        _ => unaudited("battlefield target predicate atom"),
    }
}

/// Characteristics available to both live and preserved chosen-cost readers.
/// Battlefield costs can also read token identity; discard and exile take cards.
pub fn cost_characteristic_predicate(filter: &Pred, battlefield: bool) -> bool {
    filter.0.iter().all(|atom| match atom {
        atom if atom.unreadable_attack() => false,
        Atom::AnyType { kinds } => !kinds.is_empty(),
        Atom::Subtype { subtype } | Atom::NotSubtype { subtype } => !subtype.is_empty(),
        Atom::AnyOf { alternatives } => {
            alternatives.len() >= 2
                && alternatives.iter().all(|alternative| {
                    !alternative.is_empty()
                        && cost_characteristic_predicate(alternative, battlefield)
                })
        }
        Atom::Token | Atom::NotToken => battlefield,
        // CR 110.5: a permanent's tapped status, read live as the cost is
        // paid and kept in its last known information.
        Atom::Tapped | Atom::Untapped => battlefield,
        // CR 506.4, 509.1h: a permanent's combat status, read live as the
        // cost is paid (CR 702.49a). The paid record reads no defender test.
        Atom::Attacking { defender: None } | Atom::Unblocked => battlefield,
        Atom::Attacking { defender: Some(_) } => false,
        // No cost reads a name; a chosen-cost reader would need the hidden
        // card's names, so the card audit's admission does not carry over.
        Atom::Named { .. } | Atom::NotNamed { .. } => false,
        // The card audit already admits exactly the printed characteristic
        // reads, including fixed comparisons, at a hidden-card site.
        _ => Walk::library_card_atom(atom, false).is_ok(),
    })
}

/// True when a target predicate excludes the targeting source ("another").
pub fn excludes_source(filter: &Pred) -> bool {
    filter.0.contains(&Atom::IsNot {
        object: Ref::Source,
    })
}

/// CR 205, 208, 202.3: a hidden card's printed characteristics, as the
/// core evaluates them for a card in a library or hand.
pub(in crate::kir) fn hidden_card_filter(filter: &Pred) -> bool {
    Walk::library_card_filter(filter).is_ok()
}

/// The target occurrences a node names, without judging the node. Program
/// validation uses this to prove every announced target is read (CR 601.2c);
/// [`check`] remains the admission decision.
pub fn target_slots(node: &Node) -> BTreeSet<u32> {
    let env = scan_env();
    let mut walk = Walk::scan(&env, None);
    // A scan reports no scope or audit error; a malformed literal can only
    // end it early, and `check` reports that literal.
    let _ = walk.node(node, false);
    walk.out.target_slots
}

/// CR 603.7c: whether a delayed body reads its creator's capture.
pub fn reads_capture(node: &Node) -> bool {
    let env = scan_env();
    let mut walk = Walk::scan(&env, None);
    let _ = walk.node(node, false);
    walk.reads_capture
}

/// CR 608.2b: a missing object may suppress a whole instruction only if
/// every action in it needs that object. Several operands can be jointly
/// necessary (both fighters), even when only one of them is optional.
pub(crate) fn requires_target(node: &Node, slot: u32) -> bool {
    match node {
        Node::Do(_) => {
            let env = scan_env();
            let mut walk = Walk::scan(&env, None);
            walk.required_target = Some(slot);
            walk.node(node, false).is_ok() && walk.out.target_slots.contains(&slot)
        }
        Node::Seq(steps) => steps.iter().all(|step| requires_target(step, slot)),
        Node::If {
            then,
            otherwise: None,
            ..
        } => requires_target(then, slot),
        Node::Optional { node, .. } => requires_target(node, slot),
        // A payment, choice, alternative or iteration can have work of
        // its own even if a contained action requires the missing target.
        _ => false,
    }
}

/// CR 608.2b: a batch condition must not depend on an absent target.
pub(crate) fn target_free_condition(condition: &Cond) -> bool {
    let env = scan_env();
    let mut walk = Walk::scan(&env, None);
    walk.condition(condition).is_ok() && walk.out.target_slots.is_empty()
}

/// The steps a node reads by index (CR 608.2c, 118.12): step results, live,
/// counted and moved results, and decisions, nested ones included. `None`
/// when the scan could not inspect an operand, so a guard has no proof of
/// what the node reads.
pub fn step_reads(node: &Node) -> Option<BTreeSet<u32>> {
    let env = scan_env();
    let mut walk = Walk::scan(&env, None);
    walk.node(node, false).ok()?;
    Some(walk.step_reads)
}

/// The bound variables a node reads, nested ones included, whether or not
/// the node binds them. `None` when the scan could not inspect an operand.
pub fn bound_reads(node: &Node) -> Option<BTreeSet<u32>> {
    let env = scan_env();
    let mut walk = Walk::scan(&env, None);
    walk.node(node, false).ok()?;
    Some(walk.bound_reads)
}

/// CR 608.2c, 608.2h: whether `amount`, read once for each member of the
/// player loop bound as `var`, reads only that member. The loop's variable
/// is its one reference: no other bound variable, no step result (a count
/// taken after an earlier member acted), and no fixed player beside the
/// member ("you", the source or its controller), a history count's actor
/// included. It counts no hidden zone by characteristics (CR 400.2, 402.3:
/// of a hand only its size is public), so no seat learns more than it can
/// see.
pub fn member_amount(var: u32, amount: &Amount) -> bool {
    let env = scan_env();
    let mut walk = Walk::scan(&env, None);
    // CR 608.2c: an earlier step's settled result set reads the same for
    // every member.
    let settled = |reference: &&Ref| {
        matches!(
            reference,
            Ref::StepResult {
                role: StepRole::Objects,
                ..
            }
        )
    };
    Walk::amount(&mut walk, amount).is_ok()
        && walk
            .reads
            .iter()
            .filter(|reference| !settled(reference))
            .eq([&Ref::BoundVar { id: var }])
        && !counts_hidden_characteristics(amount)
}

/// CR 400.2: whether `amount` reads cards of a hidden zone beyond their
/// number.
fn counts_hidden_characteristics(amount: &Amount) -> bool {
    let hidden = |set: &SetExpr, counted: bool| match set {
        SetExpr::Matching { zone, filter } => {
            *zone == ZoneExpr::Anywhere || zone.hidden() && !(counted && filter.0.is_empty())
        }
        _ => false,
    };
    match amount {
        Amount::Count { set } => hidden(set, true),
        Amount::Greatest {
            over: Domain::Objects { set },
            ..
        }
        | Amount::Least {
            over: Domain::Objects { set },
            ..
        }
        | Amount::Total { set, .. }
        | Amount::Distinct { set, .. } => hidden(set, false),
        Amount::Greatest { of, .. } | Amount::Least { of, .. } => counts_hidden_characteristics(of),
        Amount::Times { of, .. } | Amount::Half { of, .. } => counts_hidden_characteristics(of),
        Amount::Sum { terms } => terms.iter().any(counts_hidden_characteristics),
        Amount::Difference {
            minuend,
            subtrahend,
        } => counts_hidden_characteristics(minuend) || counts_hidden_characteristics(subtrahend),
        _ => false,
    }
}

/// Whether `amount` counts distinct values of a characteristic anywhere.
fn counts_distinct(amount: &Amount) -> bool {
    match amount {
        Amount::Distinct { .. } => true,
        Amount::Times { of, .. } | Amount::Half { of, .. } => counts_distinct(of),
        Amount::Sum { terms } => terms.iter().any(counts_distinct),
        Amount::Difference {
            minuend,
            subtrahend,
        } => counts_distinct(minuend) || counts_distinct(subtrahend),
        _ => false,
    }
}

/// Whether a filter reads its source object: names it, or reads the
/// choice it made on entry. Emblems and resolved rules without a card
/// source cannot evaluate these atoms, even inside alternatives.
pub(super) fn names_object(filter: &Pred) -> bool {
    filter.0.iter().any(|atom| match atom {
        Atom::Is { .. }
        | Atom::IsNot { .. }
        | Atom::SourceChosenColor {}
        | Atom::SourceChosenCreatureType {} => true,
        Atom::AnyOf { alternatives } => alternatives.iter().any(names_object),
        _ => false,
    })
}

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

/// Whether a zone-changing verb explicitly names this reference (CR 400.7).
/// Delayed and reflexive bodies also count for compiler antecedent admission.
pub fn references_moved_object(instructions: &[Instruction], named: Ref) -> bool {
    instructions.iter().any(|Instruction::Kernel { node, .. }| {
        let mut found = false;
        visit_verbs_in(node, true, &mut |verb| {
            found = found || movement::names(verb, named)
        });
        found
    })
}

fn scan_env() -> Env<'static> {
    Env {
        in_combat: false,
        // A reads scan admits nothing; definition admission decides it.
        linked_costs: &[],
        linked_type: true,
        aura: true,
        granted: false,
        context: Context::Spell,
        source_zone: FunctioningZone::Stack,
        targets: &[],
        event: None,
        announced_x: false,
        divided: false,
        single_cost_object: false,
        exiles_graveyard_source: false,
        chosen_counter_removal: false,
    }
}

fn resolution_trigger_body(program: &SpellProgram) -> Result<&Node, KirError> {
    let [Instruction::Kernel { node, .. }] = program.instructions.as_slice() else {
        return unaudited("resolution trigger instruction count");
    };
    resolution_trigger_shell(program)?;
    Ok(node)
}

/// CR 603.12: a reflexive trigger is its own ability, whose
/// instructions each pass the ordinary audit.
fn resolution_trigger_instructions(program: &SpellProgram) -> Result<Vec<&Node>, KirError> {
    if program.instructions.is_empty() {
        return unaudited("resolution trigger instruction count");
    }
    resolution_trigger_shell(program)?;
    Ok(program
        .instructions
        .iter()
        .map(|Instruction::Kernel { node, .. }| node)
        .collect())
}

fn resolution_trigger_shell(program: &SpellProgram) -> Result<(), KirError> {
    if program.resolution != SpellResolution::Instructions
        || program.timing != SpellTiming::Instant
        || program.functioning_zone != FunctioningZone::Stack
        || !program.optional_additional_costs.is_empty()
        // A variable occurrence's optional slot is its minimum (CR 115.6).
        || (program.has_optional_targets() && program.variable_target_count().is_none())
        || !program.additional_costs.is_empty()
    {
        return unaudited("resolution trigger program shell");
    }
    Ok(())
}

/// A read whose value can be absent when a step resolves (CR 608.2b, 608.2h).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum AbsentRead {
    Ref(Ref),
    EventMembers(EventObjectRole),
    Players(PlayerExpr),
}

struct Walk<'a, 'e> {
    env: &'a Env<'e>,
    /// Collect references only: no scope, kind or audit judgement.
    scan: bool,
    /// While proving a whole action, reject partial reads of this slot.
    required_target: Option<u32>,
    /// CR 603.7c: the enclosing delayed ability supplies a captured result.
    capture: bool,
    /// CR 603.7c: it supplies a departed target's facts; whether they
    /// record its controller.
    captured_facts: Option<bool>,
    /// Scan only: a body read [`SetExpr::Captured`] or [`Ref::Captured`].
    reads_capture: bool,
    /// CR 603.7, 603.12: a delayed or reflexive program, whose stack entry
    /// may keep no source facts.
    nested_trigger: bool,
    /// When scanning event subjects, whether any reference was found.
    event_subject: Option<bool>,
    event_reads: Option<EventReads>,
    /// When scanning, every step index read ([`step_reads`]).
    step_reads: BTreeSet<u32>,
    /// Variables bound by enclosing `ForEach`/`Choose` nodes, with their kind.
    bound: Vec<(u32, RefKind)>,
    /// CR 601.2d: the slot whose damage hit amount is being checked.
    divided_hit: Option<u32>,
    bound_reads: BTreeSet<u32>,
    action: Option<(u32, Ref)>,
    /// CR 701.54c: the node is one half of an adjacent named command-zone
    /// grant and the tempting action that follows it ([`Walk::sequence`]).
    tempting: bool,
    /// When scanning, every reference read ([`member_amount`]).
    reads: BTreeSet<Ref>,
    /// When scanning a part amount, the reads that can be absent
    /// ([`Walk::part_reads`]).
    absent_reads: Option<BTreeSet<AbsentRead>>,
    /// Player binder of the current action-wise sequence.
    player_group: Option<u32>,
    /// CR 608.2d, 707.2: the chosen set is on the battlefield. Only a
    /// mandatory singleton can also serve as a copy original.
    permanent_choices: Vec<(u32, SetExpr, bool)>,
    /// CR 608.2d: object choices taken from the controller's graveyard,
    /// whose cards may be put onto the battlefield.
    graveyard_pools: Vec<u32>,
    /// The enclosing public count, scoped to its body.
    counted_pool: Option<u32>,
    /// Singleton choices binding one side of this attachment (CR 608.2d).
    attachment_choices: Vec<u32>,
    /// Inspected variables whose cards are the controller's own library
    /// cards: an inspection of their library's top, or a choice among one.
    /// The controller is then the owner who orders them (CR 401.4).
    own_library: Vec<u32>,
    /// CR 701.40a, 701.40e: the member variables of an unshown library
    /// prefix being manifested one at a time, with the manifesting player.
    manifested: Vec<(u32, PlayerExpr)>,
    /// CR 701.62a: the actor of the enclosing manifest dread, who alone
    /// looks at and chooses among its cards.
    dread: Option<u32>,
    player_filter: bool,
    /// Members bound by enclosing `PlayerExpr::Where` filters, the only
    /// binders a [`HistoryPlayer::BoundVar`] reads.
    filter_members: Vec<u32>,
    /// Completed steps of the innermost enclosing `Seq`.
    steps: Vec<Option<StepProducer>>,
    /// For each completed step of that `Seq` that records a decision
    /// (CR 118.12) a later `Cond::Decision` may read, whether an `If`
    /// guards it ([`super::decided_step`]'s path is not empty).
    decisions: Vec<Option<bool>>,
    /// Whether the node being checked is a member of that `Seq`, or inside
    /// one through single-child control bodies only, and so may read its
    /// earlier steps' results (core `enclosing_seq`).
    direct_sequence_member: bool,
    /// Whether `steps` are the enclosing `Seq`'s as a per-player `ForEach`
    /// body member sees them: only as settled result sets (CR 608.2c).
    member_steps: bool,
    /// Whether the node being checked is inside an iteration or choice body
    /// (`ForEach`, `Choose`, `Inspect`), which may perform it once per
    /// member or choice. A durable result's origin records only its node
    /// address (`Node::performed_once_at`), so it is admitted outside such
    /// bodies only.
    iterated: bool,
    /// Whether the node is inside a coin flip's or die roll's body, which
    /// is performed once (`Node::performed_once_at`) but may read the bound
    /// number; a token recipe there is fixed, an effect may not be.
    random_value: bool,
    /// The variable of the innermost decided value choice whose body is
    /// being checked. That body is performed once (CR 608.2d,
    /// `Node::performed_once_at`); a durable result there is admitted only
    /// when it saves the chosen colors ([`ColorsValue::Chosen`]).
    value_choice: Option<u32>,
    out: DerivedRequirements,
}

struct StepProducer {
    battlefield_producer: bool,
    /// CR 608.2f, 611.2c: a mass return a continuous effect may read
    /// ([`signatures::mass_return`]).
    mass_return: bool,
    /// Numeric control results have no verb or object projection.
    signature: Option<&'static VerbSignature>,
    result_zone: Option<ResultZone>,
    /// CR 701.17c: the player a mill step's cards belong to, the only one
    /// who may pick among them.
    miller: Option<PlayerExpr>,
    singleton_move: bool,
    /// A later read of the step finds at most one object, in a public zone
    /// (CR 400.7j, [`signatures::object_result`]).
    single_object: bool,
    /// Even an empty mandatory discard or sacrifice round settles its
    /// player projection. A guarded leaf can skip the round altogether.
    settled_group_movement: bool,
    /// CR 603.12: whether "When you do" may read this step, and whether
    /// it is then a move ([`signatures::performed_producer`]).
    performed: Result<bool, signatures::PerformedRejection>,
}

impl StepProducer {
    fn of(node: &Node, earlier: &[Node]) -> Option<Self> {
        if node.projects_number() {
            return Some(Self {
                battlefield_producer: false,
                mass_return: false,
                signature: None,
                result_zone: None,
                miller: None,
                singleton_move: false,
                single_object: false,
                settled_group_movement: false,
                performed: Err(signatures::PerformedRejection::Producer),
            });
        }
        let (verb, _) = signatures::step_producer_verb(node)?;
        let signature = signatures::producer_signature(verb)?;
        let StepFacts {
            result_zone,
            singleton_move,
        } = verb_desc(verb).step(verb);
        Some(Self {
            battlefield_producer: battlefield_producer(verb, earlier),
            mass_return: signatures::mass_return(verb),
            signature: Some(signature),
            result_zone,
            miller: match verb {
                Verb::Mill { player, .. } => Some(player.clone()),
                _ => None,
            },
            singleton_move,
            single_object: signatures::object_result(verb) == Some(signatures::ObjectResult::One),
            settled_group_movement: node.verb().and_then(group_movement_player).is_some(),
            performed: signatures::performed_producer(node)
                .map(|verb| matches!(verb, Verb::Move { .. })),
        })
    }
}

/// What a later step reads of a producing verb's step ([`StepProducer`]).
#[derive(Default)]
struct StepFacts {
    result_zone: Option<ResultZone>,
    singleton_move: bool,
}

/// One verb family's checker descriptor: everything the walk asks of a verb
/// of that family. [`Verb::family`] names each verb's family; a family's
/// module describes all of its verbs, so a new or extended verb is
/// described in that one module.
trait VerbDesc: Sync {
    /// The facts a later step reads of this verb's step.
    fn step(&self, _verb: &Verb) -> StepFacts {
        StepFacts::default()
    }

    /// Binds and scopes each operand (CR 608.2b, 608.2h).
    fn operands(&self, walk: &mut Walk<'_, '_>, verb: &Verb) -> Result<(), KirError>;

    /// The verb's tiers. `evaluated` is its signature and operands, whose
    /// slots and quantity are already checked, when it has one.
    fn audit(
        &self,
        walk: &Walk<'_, '_>,
        verb: &Verb,
        evaluated: Option<(&'static VerbSignature, Evaluated<'_>)>,
    ) -> Result<Tiers, KirError>;

    /// Inside a control body, before the audit.
    fn nested_entry(&self, _walk: &Walk<'_, '_>, _verb: &Verb) -> Result<(), KirError> {
        Ok(())
    }

    /// Inside a control body, after the audit.
    fn nested(&self, _walk: &Walk<'_, '_>, verb: &Verb) -> Result<(), KirError> {
        nested_default(verb)
    }

    fn capabilities(&self, verb: &Verb, out: &mut BTreeSet<Capability>);
}

fn verb_desc(verb: &Verb) -> &'static dyn VerbDesc {
    match verb.family() {
        VerbFamily::Player => &player::Player,
        VerbFamily::Play => &play::Play,
        VerbFamily::Stack => &counter::Stack,
        VerbFamily::Damage => &damage::Damage,
        VerbFamily::Destroy => &destroy::Destroy,
        VerbFamily::MoveZone => &move_zone::MoveZone,
        VerbFamily::Status => &tap::Status,
        VerbFamily::Counters => &counters::Counters,
        VerbFamily::Tokens => &tokens::Tokens,
        VerbFamily::Library => &library::Library,
        VerbFamily::Mana => &mana::Mana,
        VerbFamily::Modify => &modify::Modify,
    }
}

/// A verb that [`Verb::family`] gives another family's descriptor.
fn foreign(verb: &Verb) -> ! {
    unreachable!("{:?} is described by its own family", verb.family())
}

/// A nested verb with no limit of its own runs where an evaluated
/// signature does.
fn nested_default(verb: &Verb) -> Result<(), KirError> {
    if verb.is_evaluated() {
        Ok(())
    } else {
        unaudited("nested verb requires an evaluated signature")
    }
}

/// CR 400.2, 608.2h: whether every seat sees the appearance an effect reads
/// for this event object: a permanent, a spell, or the object as it last
/// existed in one of those public zones. Exhaustive, so a role that can name
/// a hidden card (a drawn card) is classified here before it reaches a
/// characteristic read.
fn public_event_object(role: EventObjectRole) -> bool {
    use EventObjectRole::*;
    match role {
        Entered | Died | DealtDamage | Damaged | CastSpell | ManaProducer | AbilitySource
        | Attacked | CombatCounterpart | Chosen | Sacrificed | LeftBattlefield
        | ZoneChangeSuccessor => true,
    }
}

fn scope<T>(detail: impl Into<String>) -> Result<T, KirError> {
    Err(KirError::Scope(detail.into()))
}
fn kind<T>(detail: impl Into<String>) -> Result<T, KirError> {
    Err(KirError::Type(detail.into()))
}
/// CR 701.38b: an admitted vote is between exactly two named words, so
/// "gets more votes" is one comparison of two tallies.
pub const VOTE_WORDS: u32 = 2;

fn unaudited<T>(detail: impl Into<String>) -> Result<T, KirError> {
    Err(KirError::Unaudited(detail.into()))
}

/// CR 608.2c, 700.1: a union holds two or more distinct, non-union parts
/// that no simpler set denotes: announced parts are one `Targets` part and
/// filters of one zone are one `Matching` part with `AnyOf`.
fn union_shape(parts: &[SetExpr]) -> Result<(), KirError> {
    if parts.len() < 2
        || parts
            .iter()
            .any(|part| matches!(part, SetExpr::Union { .. }))
        || parts
            .iter()
            .enumerate()
            .any(|(i, part)| parts[..i].contains(part))
    {
        return kind("union parts");
    }
    let announced = parts.iter().filter(|part| {
        matches!(
            part,
            SetExpr::Targets { .. }
                | SetExpr::One {
                    object: Ref::Target { .. }
                }
        )
    });
    if announced.count() > 1 {
        return kind("announced union parts are one target set");
    }
    let zones: Vec<_> = parts
        .iter()
        .filter_map(|part| match part {
            SetExpr::Matching { zone, .. } => Some(zone),
            _ => None,
        })
        .collect();
    if zones
        .iter()
        .enumerate()
        .any(|(i, zone)| zones[..i].contains(zone))
    {
        return kind("one zone's union filters are one matching set");
    }
    Ok(())
}
impl<'a, 'e> Walk<'a, 'e> {
    fn new(env: &'a Env<'e>) -> Self {
        Self {
            env,
            scan: false,
            required_target: None,
            capture: false,
            reads_capture: false,
            captured_facts: None,
            nested_trigger: false,
            event_subject: None,
            event_reads: None,
            bound: vec![],
            divided_hit: None,
            bound_reads: BTreeSet::new(),
            action: None,
            tempting: false,
            reads: BTreeSet::new(),
            absent_reads: None,
            player_group: None,
            permanent_choices: vec![],
            graveyard_pools: vec![],
            counted_pool: None,
            attachment_choices: vec![],
            own_library: vec![],
            manifested: vec![],
            dread: None,
            player_filter: false,
            filter_members: Vec::new(),
            steps: Vec::new(),
            decisions: Vec::new(),
            direct_sequence_member: false,
            member_steps: false,
            iterated: false,
            random_value: false,
            value_choice: None,
            step_reads: BTreeSet::new(),
            out: DerivedRequirements::default(),
        }
    }

    fn scan(env: &'a Env<'e>, event_subject: Option<bool>) -> Self {
        Self {
            env,
            scan: true,
            required_target: None,
            capture: false,
            reads_capture: false,
            captured_facts: None,
            nested_trigger: false,
            event_subject,
            event_reads: None,
            bound: vec![],
            divided_hit: None,
            bound_reads: BTreeSet::new(),
            action: None,
            tempting: false,
            reads: BTreeSet::new(),
            absent_reads: None,
            player_group: None,
            permanent_choices: vec![],
            graveyard_pools: vec![],
            counted_pool: None,
            attachment_choices: vec![],
            own_library: vec![],
            manifested: vec![],
            dread: None,
            player_filter: false,
            filter_members: Vec::new(),
            steps: Vec::new(),
            decisions: Vec::new(),
            direct_sequence_member: false,
            member_steps: false,
            iterated: false,
            random_value: false,
            value_choice: None,
            step_reads: BTreeSet::new(),
            out: DerivedRequirements::default(),
        }
    }

    fn program(&mut self, program: &SpellProgram) -> Result<(), KirError> {
        program.instructions.iter().try_for_each(|instruction| {
            let Instruction::Kernel { node, .. } = instruction;
            self.node(node, false)
        })
    }

    fn domain(&self, slot: u32) -> Result<&'e TargetDomain, KirError> {
        match self.env.targets.get(slot as usize) {
            Some(target) if target.slot == slot => Ok(&target.domain),
            _ => scope(format!("target slot {slot} is not announced")),
        }
    }

    // The permanent filter is checked at both target boundaries (CR 601.2c,
    // 608.2b). A disjunction that includes another type cannot prove creature.
    fn creature_target(&self, slot: u32) -> Result<bool, KirError> {
        Ok(matches!(
            self.domain(slot)?,
            TargetDomain::BattlefieldPermanent | TargetDomain::ControlledBattlefieldPermanent
        ) && self.env.targets[slot as usize]
            .filter
            .as_ref()
            .is_some_and(PermanentFilter::requires_creature))
    }

    // CR 109.2, 608.2b: one announced battlefield permanent, its filter
    // checked at both target boundaries.
    fn permanent_target(&self, slot: u32) -> Result<bool, KirError> {
        Ok(matches!(
            self.domain(slot)?,
            TargetDomain::BattlefieldPermanent | TargetDomain::ControlledBattlefieldPermanent
        ))
    }

    fn unqualified_creature_target(&self, slot: u32) -> Result<bool, KirError> {
        Ok(self.domain(slot)? == &TargetDomain::BattlefieldPermanent
            && self.env.targets[slot as usize]
                .filter
                .as_ref()
                .is_some_and(PermanentFilter::is_unqualified_creature))
    }

    fn step_projection(&self, step: u32, role: StepRole) -> Result<&StepProducer, KirError> {
        let Some(Some(producer)) = self.steps.get(step as usize) else {
            return scope(format!("step {step} has no dominating projection"));
        };
        if self.member_steps {
            return scope("a player member reads an earlier step only as its result set");
        }
        if !self.direct_sequence_member
            || !producer
                .signature
                .map_or(role == StepRole::Amount, |s| s.projections.contains(&role))
        {
            return scope(format!("step {step} does not supply {role:?} here"));
        }
        if self.player_group.is_some()
            && !(role == StepRole::Objects
                && producer
                    .signature
                    .is_some_and(|s| s.verb == EvaluatedVerb::CreateTokens))
            && !(role == StepRole::Amount
                && producer
                    .signature
                    .is_some_and(|s| s.verb == EvaluatedVerb::Discard))
        {
            return scope("unproved player member result");
        }
        Ok(producer)
    }

    /// CR 400.7j, 608.2c: only this direct operand may read a search
    /// successor. Recursion into other sets and amounts uses the ordinary
    /// reference walk. Creation grants must capture the whole fresh batch.
    fn battlefield_recipient(&mut self, what: &SetExpr) -> Result<(), KirError> {
        self.live_recipient(what, false)
    }

    /// A continuous effect's recipients, which may also be a mass
    /// return's successors, fixed when the effect begins (CR 611.2c).
    fn continuous_recipient(&mut self, what: &SetExpr) -> Result<(), KirError> {
        self.live_recipient(what, true)
    }

    fn live_recipient(&mut self, what: &SetExpr, continuous: bool) -> Result<(), KirError> {
        let SetExpr::LiveResult {
            step,
            zone: ResultZone::Battlefield,
            filter,
        } = what
        else {
            return self.set(what);
        };
        if self.scan {
            return self.set(what);
        }
        let producer = self.step_projection(*step, StepRole::Objects)?;
        if !filter.0.is_empty()
            || producer.result_zone != Some(ResultZone::Battlefield)
            || !(producer.battlefield_producer || continuous && producer.mass_return)
            || (producer
                .signature
                .is_some_and(|s| s.verb == EvaluatedVerb::CreateTokens)
                && *step as usize + 1 != self.steps.len())
        {
            return unaudited("live battlefield recipient");
        }
        Ok(())
    }

    fn reference(&mut self, reference: &Ref) -> Result<RefKind, KirError> {
        if self.scan {
            self.reads.insert(*reference);
            match reference {
                Ref::Target { slot } => {
                    self.out.target_slots.insert(*slot);
                }
                Ref::StepResult { step, .. } => {
                    self.step_reads.insert(*step);
                }
                Ref::EventObject { .. } | Ref::EventPlayer { .. } => {
                    if let Some(found) = &mut self.event_subject {
                        *found = true;
                    }
                }
                Ref::BoundVar { id } => {
                    self.bound_reads.insert(*id);
                }
                Ref::Captured => self.reads_capture = true,
                _ => {}
            }
            if let Some(reads) = &mut self.absent_reads {
                // Present for as long as the program resolves.
                if !matches!(
                    reference,
                    Ref::Source
                        | Ref::Grantor
                        | Ref::Controller { .. }
                        | Ref::ActivePlayer
                        | Ref::AnnouncedX
                        | Ref::DividedShare { .. }
                ) {
                    reads.insert(AbsentRead::Ref(*reference));
                }
            }
            if let Some(reads) = &mut self.event_reads {
                match reference {
                    Ref::EventObject { role } => {
                        reads.objects.insert(*role);
                    }
                    Ref::EventPlayer { role } => {
                        reads.players.insert(*role);
                    }
                    Ref::EventAmount => reads.amount = true,
                    Ref::EventStackObject => reads.stack = true,
                    _ => {}
                }
            }
            return Ok(RefKind::Object);
        }
        let found = match reference {
            Ref::Source if self.env.context == Context::Spell => {
                return unaudited("spell source as an object operand");
            }
            Ref::Source => RefKind::Object,
            Ref::Grantor if self.env.granted => RefKind::Object,
            Ref::Grantor => return scope("grantor outside a granted ability"),
            // Read only by its enclosing per-recipient change.
            Ref::Recipient => return scope("recipient outside a per-recipient amount"),
            // Read only through a per-player slot's filter (`audit_target_predicate`).
            Ref::PickPlayer => return scope("pick player outside a per-player target filter"),
            Ref::ActivePlayer => RefKind::Player,
            // CR 601.2d, 608.2d: a slot's announced share, read only as the
            // amount of the damage hit dealt to, or the counters put on,
            // that slot's target.
            Ref::DividedShare { slot } => {
                self.domain(*slot)?;
                if !self.env.divided || self.divided_hit != Some(*slot) {
                    return scope("divided share outside its slot's damage hit or counter part");
                }
                RefKind::Number
            }
            Ref::Controller { role } => {
                if *role != self.env.context.controller_role() {
                    return scope(format!(
                        "controller role {role:?} in a {:?} context",
                        self.env.context
                    ));
                }
                RefKind::Player
            }
            Ref::Target { slot } => {
                let domain = self.domain(*slot)?;
                self.out.target_slots.insert(*slot);
                match domain {
                    TargetDomain::BattlefieldPermanent
                    | TargetDomain::ControlledBattlefieldPermanent
                    | TargetDomain::OwnGraveyardCreatureCard
                    | TargetDomain::GraveyardCard { .. }
                    | TargetDomain::OwnGraveyardCard => RefKind::Object,
                    TargetDomain::AnyDamageTarget | TargetDomain::PlayerOrPlaneswalker => {
                        RefKind::Entity
                    }
                    TargetDomain::AnyPlayer | TargetDomain::OpponentPlayer => RefKind::Player,
                    TargetDomain::Stack { .. } => RefKind::StackObject,
                    TargetDomain::StackOrBattlefield => RefKind::StackOrBattlefield,
                    TargetDomain::PlayerGraveyardCards { .. } => RefKind::Pool,
                }
            }
            Ref::EventPlayer { role } => {
                let Some(event) = self
                    .env
                    .event
                    .filter(|_| self.env.context == Context::Triggered)
                else {
                    return scope("event player outside a triggered ability");
                };
                if !event_supplies(event, *role) {
                    return scope(format!("event has no {role:?}"));
                }
                self.out.event_player = true;
                RefKind::Player
            }
            Ref::EventStackObject => {
                if !self.targeting_event() && !self.cast_stack_event() {
                    return scope("event does not bind a stack object");
                }
                RefKind::StackObject
            }
            Ref::EventAmount => {
                let Some(event) = self
                    .env
                    .event
                    .filter(|_| self.env.context == Context::Triggered)
                else {
                    return scope("event amount outside a triggered ability");
                };
                if !event.pattern().supplies_amount(EventAmountRole::Occurrence) {
                    return scope("event carries no amount");
                }
                RefKind::Number
            }
            Ref::AnnouncedX => {
                if !self.env.announced_x {
                    return scope("X is not announced for this object");
                }
                self.out.announced_x = true;
                RefKind::Number
            }
            Ref::BoundVar { id } => {
                self.bound_reads.insert(*id);
                match self.bound.iter().rev().find(|(bound, _)| bound == id) {
                    Some((_, kind)) => *kind,
                    None => return scope(format!("variable {id} is not bound")),
                }
            }
            // CR 601.2h, 602.2b: a spell's or an activated ability's total
            // cost is paid before it resolves. When the cost records exactly
            // one object, the resolving invocation reads it, from last known
            // information once it has left (CR 608.2h). A trigger pays no
            // cost.
            Ref::CostResult { role } => {
                let removal_amount = *role == StepRole::Amount
                    && self.env.context == Context::Activated
                    && !self.env.granted
                    && self.env.chosen_counter_removal
                    && !self.env.single_cost_object;
                if !removal_amount
                    && (self.env.context == Context::Triggered
                        || !self.env.single_cost_object
                        || self.env.chosen_counter_removal)
                {
                    return scope("invocation cost records no single object");
                }
                match role {
                    StepRole::Objects => RefKind::Object,
                    StepRole::Player => RefKind::Player,
                    StepRole::Amount => RefKind::Number,
                }
            }
            Ref::StepResult { step, role } => {
                let producer = self.step_projection(*step, *role)?;
                // CR 401.2: a generic pool reads the prior objects, never
                // the public successors a library search supplies.
                if producer
                    .signature
                    .is_some_and(|s| s.verb == EvaluatedVerb::Search)
                {
                    return unaudited("search result outside a live battlefield recipient");
                }
                match role {
                    StepRole::Objects => RefKind::Pool,
                    StepRole::Player => RefKind::Player,
                    StepRole::Amount => RefKind::Number,
                }
            }
            // CR 301.5f, 303.4m: a permanent's ability names the object its
            // source is attached to; a spell has no host.
            Ref::AttachedTo if self.env.context == Context::Spell => {
                return unaudited("spell host as an object operand");
            }
            Ref::AttachedTo => RefKind::Object,
            // CR 603.7c: a departed target is read only as its controller.
            Ref::Captured => return scope("captured target outside its controller"),
            // CR 400.7f, 603.6e, 704.5m: an Aura's host-departure trigger
            // finds the card the Aura became in its owner's graveyard.
            Ref::SourceSuccessor
                if self.env.aura
                    && self.env.context == Context::Triggered
                    && self
                        .env
                        .event
                        .is_some_and(|event| event.pattern().host_departs()) =>
            {
                RefKind::Object
            }
            Ref::SourceSuccessor => {
                return scope("source successor outside an Aura's host-departure trigger");
            }
            Ref::EventObject { role } => {
                if self.env.event.is_none() || self.env.context != Context::Triggered {
                    return scope("event object outside a triggered ability");
                }
                let event = self.env.event.unwrap().pattern();
                if !event.supplies_object(*role) {
                    return scope(format!("event does not bind object {role:?}"));
                }
                if matches!(event, EventPattern::Grouped { .. })
                    && !event.supplies_battlefield_object(*role)
                {
                    RefKind::StackOrBattlefield
                } else {
                    RefKind::Object
                }
            }
        };
        Ok(found)
    }

    fn expect(
        &mut self,
        reference: &Ref,
        wanted: &[RefKind],
        operand: &str,
    ) -> Result<RefKind, KirError> {
        let found = self.reference(reference)?;
        if self.scan || wanted.contains(&found) {
            Ok(found)
        } else {
            kind(format!("{operand} is a {found:?}"))
        }
    }

    /// CR 115.1, 603.2: a triggered ability whose event is a stack object
    /// targeting a permanent supplies that stack object.
    fn targeting_event(&self) -> bool {
        self.env.context == Context::Triggered
            && self.env.event.is_some_and(|event| {
                event
                    .pattern()
                    .alternatives()
                    .all(|branch| matches!(branch, EventPattern::BecomesTarget { .. }))
            })
    }

    fn cast_stack_event(&self) -> bool {
        self.env.context == Context::Triggered
            && self.env.event.is_some_and(|event| {
                event
                    .pattern()
                    .alternatives()
                    .all(|branch| matches!(branch, EventPattern::Cast { .. }))
            })
    }

    /// CR 608.2b: a compound operand can retain a value or recipients
    /// without one of its inputs. Scan it in isolation with the same walk
    /// as target_slots so a read elsewhere cannot mask a partial read.
    fn partial_operand(
        &self,
        read: impl FnOnce(&mut Self) -> Result<(), KirError>,
    ) -> Result<(), KirError> {
        if let Some(slot) = self.required_target {
            let mut part = Self::scan(self.env, None);
            read(&mut part)?;
            if part.out.target_slots.contains(&slot) {
                return unaudited("optional target inside a compound operand");
            }
        }
        Ok(())
    }

    fn player(&mut self, player: &PlayerExpr) -> Result<(), KirError> {
        if matches!(player, PlayerExpr::Union { .. } | PlayerExpr::Where { .. }) {
            self.partial_operand(|part| part.player(player))?;
        }
        match player {
            PlayerExpr::Is { who } => self
                .expect(who, &[RefKind::Player, RefKind::Players], "player")
                .map(drop),
            PlayerExpr::ControllerOf {
                object: Ref::Captured,
            } if self.captured_facts == Some(true) => Ok(()),
            PlayerExpr::ControllerOf { object } => self
                .expect(
                    object,
                    &[
                        RefKind::Object,
                        RefKind::StackObject,
                        RefKind::StackOrBattlefield,
                    ],
                    "controlled object",
                )
                .map(drop),
            PlayerExpr::OwnerOf { object } => self
                .expect(object, &[RefKind::Object], "owned object")
                .map(drop),
            PlayerExpr::EachPlayer => Ok(()),
            PlayerExpr::OpponentsOf { player } => self.single_player(player),
            PlayerExpr::Union { members } => {
                if members.is_empty() {
                    return kind("empty union of players");
                }
                members.iter().try_for_each(|player| self.player(player))
            }
            PlayerExpr::Where {
                players,
                var,
                condition,
            } => {
                // A filtered measure can match no player.
                if let Some(reads) = &mut self.absent_reads {
                    reads.insert(AbsentRead::Players(player.clone()));
                }
                self.player(players)?;
                self.bind(*var, RefKind::Player)?;
                self.filter_members.push(*var);
                let outer_filter = std::mem::replace(&mut self.player_filter, true);
                let result = self.condition(condition);
                self.player_filter = outer_filter;
                self.filter_members.pop();
                self.bound.pop();
                result
            }
        }
    }

    /// CR 701.40a, 701.40e: a player manifests the top cards of their own
    /// library one at a time. The prefix is bound without being shown, and
    /// its only reader is the face-down move of each member under that
    /// player's control. The player is the controller, or the current or
    /// last known controller of the sole announced target (CR 608.2h).
    fn manifest_prefix(
        &mut self,
        var: u32,
        viewer: &PlayerExpr,
        source: &InspectSource,
        body: &Node,
    ) -> Result<(), KirError> {
        let InspectSource::LibraryTop {
            player,
            count,
            until: None,
        } = source
        else {
            return unaudited("unshown inspection source");
        };
        let actor = player.is_you()
            || matches!(player, PlayerExpr::ControllerOf { object: Ref::Target { slot } }
                if self.env.targets.len() == 1 && *slot == 0);
        if !actor || viewer != player || *count == 0 {
            return unaudited("unshown inspection subject");
        }
        let Node::ForEach {
            var: member,
            over:
                Domain::Objects {
                    set:
                        SetExpr::Revealed {
                            var: pool,
                            filter,
                            except: None,
                        },
                },
            body: step,
        } = body
        else {
            return unaudited("unshown inspection body");
        };
        let Node::Do(Verb::Move {
            what: SetExpr::One {
                object: Ref::BoundVar { id },
            },
            to:
                Destination::Battlefield {
                    controller,
                    tapped: false,
                    counters,
                    face_down: true,
                    attacking: None,
                },
        }) = step.as_ref()
        else {
            return unaudited("unshown inspection body");
        };
        if *pool != var
            || !filter.is_empty()
            || id != member
            || controller != player
            || !counters.is_empty()
        {
            return unaudited("unshown inspection body");
        }
        self.single_player(player)?;
        self.bind(var, RefKind::Inspected)?;
        self.manifested.push((*member, player.clone()));
        let result = self.nested(body, true);
        self.manifested.pop();
        self.bound.pop();
        result
    }

    /// CR 701.62a: the bound actor of the enclosing manifest dread.
    fn dread_actor(&self, player: &PlayerExpr) -> bool {
        matches!((player, self.dread), (PlayerExpr::Is { who: Ref::BoundVar { id } }, Some(actor)) if *id == actor)
    }

    /// CR 701.62a-b: the acting player privately looks at the top two cards
    /// of their library, chooses exactly one when any can be, puts it onto
    /// the battlefield face down, then puts the rest of those cards still
    /// there into their graveyard. The actor is the controller, or the
    /// controller of the one announced target.
    fn manifest_dread(
        &mut self,
        actor: u32,
        participant: &Ref,
        body: &Node,
    ) -> Result<(), KirError> {
        let kind = match participant {
            Ref::Controller { .. } => RefKind::Player,
            Ref::Target { slot: 0 } if self.env.targets.len() == 1 => RefKind::Object,
            _ => return unaudited("manifest dread participant"),
        };
        if self.action.is_some() {
            return unaudited("nested keyword action");
        }
        let player = PlayerExpr::Is {
            who: Ref::BoundVar { id: actor },
        };
        let Node::Inspect {
            var: pool,
            viewer,
            source:
                InspectSource::LibraryTop {
                    player: library,
                    count: 2,
                    until: None,
                },
            visibility: InspectVisibility::Private,
            body: steps,
        } = body
        else {
            return unaudited("manifest dread inspection");
        };
        let revealed = |var: u32| SetExpr::Revealed {
            var,
            filter: Pred(vec![]),
            except: None,
        };
        let shape = match steps.as_ref() {
            Node::Seq(nodes) => match nodes.as_slice() {
                [
                    Node::Choose {
                        var: chosen,
                        chooser: ChoiceBy::Decision { player: chooser },
                        domain:
                            ChoiceDomain::Objects {
                                set,
                                minimum,
                                maximum,
                            },
                        body: entry,
                    },
                    Node::Do(Verb::Move {
                        what: rest,
                        to: Destination::OwnerGraveyard,
                    }),
                ] if chooser == &player
                    && *set == revealed(*pool)
                    && *minimum == Amount::fixed(1)
                    && *maximum == Amount::fixed(1)
                    && *rest == revealed(*pool) =>
                {
                    match entry.as_ref() {
                        Node::ForEach {
                            var: member,
                            over: Domain::Objects { set },
                            body: step,
                        } if *set == revealed(*chosen)
                            && matches!(step.as_ref(), Node::Do(Verb::Move {
                                what: SetExpr::One { object: Ref::BoundVar { id } },
                                to: Destination::Battlefield { controller, tapped: false, counters, face_down: true, attacking: None },
                            }) if id == member && *controller == player && counters.is_empty()) =>
                        {
                            Some(*member)
                        }
                        _ => None,
                    }
                }
                _ => None,
            },
            _ => None,
        };
        let Some(member) = shape.filter(|_| *viewer == player && *library == player) else {
            return unaudited("manifest dread body");
        };
        self.expect(participant, &[kind], "keyword action participant")?;
        self.bind(actor, RefKind::Player)?;
        self.action = Some((actor, *participant));
        self.dread = Some(actor);
        self.manifested.push((member, player));
        let result = self.nested(body, false);
        self.manifested.pop();
        self.dread = None;
        self.action = None;
        self.bound.pop();
        result
    }

    fn single_player(&mut self, player: &PlayerExpr) -> Result<(), KirError> {
        if player.is_group() {
            return kind("one player required");
        }
        self.player(player)
    }

    fn supplies_event_player(&self, player: &PlayerExpr) -> bool {
        matches!(player, PlayerExpr::Is { who: Ref::EventPlayer { role } }
            if self.env.event.is_some_and(|event| event_supplies(event, *role)))
    }

    fn pred(&mut self, pred: &Pred) -> Result<(), KirError> {
        for atom in &pred.0 {
            match atom {
                atom if atom.unreadable_attack() => {
                    return kind("unreadable attack defender test");
                }
                Atom::Type { .. }
                | Atom::NotType { .. }
                | Atom::Legendary
                | Atom::NotLegendary
                | Atom::Basic
                | Atom::NotBasic
                | Atom::ManaCostX {}
                | Atom::Named { .. }
                | Atom::NotNamed { .. }
                | Atom::Color { .. }
                | Atom::NotColor { .. }
                | Atom::Designated { .. }
                | Atom::Tapped
                | Atom::Untapped
                | Atom::Attacking { .. }
                | Atom::Unblocked
                | Atom::Blocking
                | Atom::Token
                | Atom::NotToken
                | Atom::Keyword { .. }
                | Atom::NotKeyword { .. }
                | Atom::Counters { .. }
                | Atom::Equipped
                | Atom::Modified => {}
                Atom::History { query, .. } => self.history_reads(query),
                Atom::AnyType { kinds } => {
                    if kinds.is_empty() {
                        return kind("empty type alternatives");
                    }
                }
                Atom::Subtype { subtype } | Atom::NotSubtype { subtype } => {
                    if subtype.is_empty() {
                        return kind("empty subtype");
                    }
                }
                Atom::ControlledBy { player } | Atom::OwnedBy { player } => self.player(player)?,
                // CR 105.2, 608.2h: a filter compares each candidate with
                // its value; no candidate reader counts colours, so a colour
                // count there is refused rather than read as zero.
                Atom::Power { value, .. }
                | Atom::Toughness { value, .. }
                | Atom::ManaValue { value, .. } => {
                    if counts_distinct(value) {
                        return kind("distinct count inside a filter comparison");
                    }
                    self.amount(value)?
                }
                // CR 608.2c: "the rest" excludes an enclosing pick's pool;
                // the set audit admits that pool only where core reads it.
                Atom::IsNot { object } => {
                    self.expect(object, &[RefKind::Object, RefKind::Pool], "excluded object")?;
                }
                // CR 201.5: identity with a reference is an event pattern's
                // comparison; a resolving set never names one object this way.
                Atom::Is { .. } => return unaudited("identity atom outside an event pattern"),
                // CR 611.2b: a host is read only by an "as long as" bound.
                Atom::AttachedTo { .. } => return unaudited("attachment host in resolving set"),
                Atom::SharesValue {
                    set: SetExpr::One { object },
                    ..
                } => {
                    self.expect(object, &[RefKind::Object], "shared characteristic")?;
                }
                Atom::SharesValue { .. } => return unaudited("characteristic comparison set"),
                Atom::CommanderOf { .. } => {
                    return unaudited("commander designation outside a trigger predicate");
                }
                Atom::SourceChosenColor {} | Atom::SourceChosenCreatureType {} => {
                    return unaudited("linked static choice in resolving set");
                }
                // CR 608.2c-d: a value chosen by an enclosing choice.
                Atom::ChosenValue { var, .. } => {
                    if !self
                        .bound
                        .iter()
                        .rev()
                        .find(|(id, _)| id == var)
                        .is_some_and(|(_, kind)| *kind == RefKind::ChosenValue)
                    {
                        return scope("chosen value outside its choice");
                    }
                }
                Atom::AnyOf { alternatives } => {
                    if alternatives.is_empty() {
                        return kind("empty predicate alternatives");
                    }
                    for alternative in alternatives {
                        self.pred(alternative)?;
                    }
                }
            }
        }
        Ok(())
    }

    fn zone(&mut self, zone: &ZoneExpr) -> Result<(), KirError> {
        match zone {
            ZoneExpr::Graveyard { of } | ZoneExpr::Hand { of } | ZoneExpr::Library { of } => {
                self.player(of)
            }
            ZoneExpr::Anywhere
            | ZoneExpr::Battlefield
            | ZoneExpr::Graveyards
            | ZoneExpr::Exile
            | ZoneExpr::Stack => Ok(()),
            // CR 109.2a: only a static continuous scope names it (`Scope::zone`).
            ZoneExpr::NotBattlefield => unaudited("a set outside the battlefield"),
        }
    }

    fn set(&mut self, set: &SetExpr) -> Result<(), KirError> {
        if matches!(set, SetExpr::Union { .. } | SetExpr::Matching { .. })
            || matches!(set, SetExpr::Targets { slots } if slots.len() > 1)
        {
            self.partial_operand(|part| part.set(set))?;
        }
        match set {
            SetExpr::EventMembers { role } if !self.scan => self.event_members(*role),
            SetExpr::EventMembers { role } => {
                if let Some(reads) = &mut self.absent_reads {
                    reads.insert(AbsentRead::EventMembers(*role));
                }
                if let Some(found) = &mut self.event_subject {
                    *found = true;
                }
                if let Some(reads) = &mut self.event_reads {
                    reads.members.insert(*role);
                }
                Ok(())
            }
            SetExpr::Captured {} if self.scan => {
                self.reads_capture = true;
                Ok(())
            }
            SetExpr::Captured {} if self.capture => Ok(()),
            SetExpr::Captured {} => scope("captured objects outside a delayed ability"),
            // CR 607.2a: only an ability of the linked object reads its
            // exiled cards; a delayed or reflexive ability it creates later
            // is not one of the pair.
            SetExpr::LinkedExile {} if self.nested_trigger => {
                scope("linked exile read inside a delayed or reflexive ability")
            }
            SetExpr::LinkedExile {}
                if self.scan
                    || matches!(self.env.context, Context::Activated | Context::Triggered) =>
            {
                Ok(())
            }
            SetExpr::LinkedExile {} => scope("linked exile read outside an ability of its object"),
            SetExpr::One { object } => self
                .expect(
                    object,
                    &[RefKind::Object, RefKind::StackObject, RefKind::Entity],
                    "object",
                )
                .map(drop),
            SetExpr::Matching { zone, filter } => {
                self.zone(zone)?;
                for atom in &filter.0 {
                    if let Atom::AttachedTo { host } = atom {
                        if *zone != ZoneExpr::Battlefield {
                            return unaudited("attachment host outside the battlefield");
                        }
                        self.expect(host, &[RefKind::Object], "attachment host")?;
                    }
                }
                self.pred(&without_attachment_host(filter))
            }
            SetExpr::Pool { pool } => self.expect(pool, &[RefKind::Pool], "pool").map(drop),
            // CR 115.3: distinct announced slots. The program may bind one
            // slot to a variable number of members.
            SetExpr::Targets { slots } => {
                if slots.is_empty() || slots.windows(2).any(|w| w[0] >= w[1]) {
                    return unaudited("target set slots");
                }
                slots.iter().try_for_each(|slot| {
                    self.expect(&Ref::Target { slot: *slot }, &[RefKind::Object], "object")
                        .map(drop)
                })
            }
            // CR 608.2c, 700.1: one canonical set per printed "A and B". Only
            // the set verbs' audits admit a union.
            SetExpr::Union { parts } => {
                union_shape(parts)?;
                parts.iter().try_for_each(|part| self.set(part))
            }
            SetExpr::LiveResult { step, zone, filter } => {
                self.pred(filter)?;
                self.expect(
                    &Ref::StepResult {
                        step: *step,
                        role: StepRole::Objects,
                    },
                    &[RefKind::Pool],
                    "result",
                )?;
                if !self.scan
                    && self.steps[*step as usize]
                        .as_ref()
                        .and_then(|producer| producer.result_zone)
                        != Some(*zone)
                {
                    return unaudited("live result destination");
                }
                Ok(())
            }
            SetExpr::Revealed {
                var,
                filter,
                except,
            } => {
                self.expect(
                    &Ref::BoundVar { id: *var },
                    &[RefKind::Inspected],
                    "revealed pool",
                )?;
                if let Some(id) = except {
                    self.expect(
                        &Ref::BoundVar { id: *id },
                        &[RefKind::Inspected],
                        "excluded pool",
                    )?;
                }
                // CR 607.2d: the linked answer reads as one subtype atom (or
                // none) before the core reads the hidden card.
                if self.env.linked_type {
                    Self::library_card_filter(&filter.with_source_choice(None))
                } else {
                    Self::library_card_filter(filter)
                }
            }
            SetExpr::Result {
                step,
                filter,
                destination,
            } => {
                let member = std::mem::take(&mut self.member_steps);
                // A direct sequence member reads the shared result.
                // A sequence inside a player group has per-player steps.
                let group = self.player_group;
                if member {
                    self.player_group = None;
                }
                let read = self.expect(
                    &Ref::StepResult {
                        step: *step,
                        role: StepRole::Objects,
                    },
                    &[RefKind::Pool],
                    "result",
                );
                self.member_steps = member;
                self.player_group = group;
                read?;
                if !self.scan
                    && !self
                        .steps
                        .get(*step as usize)
                        .and_then(Option::as_ref)
                        .is_some_and(|producer| {
                            producer.signature.is_some_and(|s| {
                                s.object_result_read == ObjectUse::ReadCurrentOrLastKnown
                            })
                        })
                {
                    return unaudited("result without public card characteristics");
                }
                match destination {
                    None => {}
                    Some(ZoneExpr::Graveyard { of }) => {
                        self.player(of)?;
                        if !of.is_you() && self.player_target(of)?.is_none() {
                            return unaudited("result destination owner");
                        }
                    }
                    Some(ZoneExpr::Graveyards)
                        if self.scan
                            || self
                                .steps
                                .get(*step as usize)
                                .and_then(Option::as_ref)
                                .and_then(|p| p.signature)
                                .is_some_and(|s| s.verb == EvaluatedVerb::Destroy) => {}
                    // CR 608.2h: the members a face-up exile put into exile,
                    // only after a step whose result zone is exile (the
                    // test `LiveResult` uses). A member a replacement put
                    // elsewhere instead is not one (CR 614.6).
                    Some(ZoneExpr::Exile) => {
                        if !self.scan
                            && self
                                .steps
                                .get(*step as usize)
                                .and_then(Option::as_ref)
                                .and_then(|producer| producer.result_zone)
                                != Some(ResultZone::Exile)
                        {
                            return unaudited("result destination");
                        }
                    }
                    Some(_) => return unaudited("result destination"),
                }
                // CR 608.2h: a destroyed or sacrificed permanent keeps its
                // last-known controller, which the filter may test; a
                // discarded card's is its owner, who discarded it (CR 108.4a).
                // A scan, which knows no producers, admits nothing.
                let controlled = self.scan
                    || self
                        .steps
                        .get(*step as usize)
                        .and_then(Option::as_ref)
                        .is_some_and(|producer| {
                            producer.signature.is_some_and(|s| {
                                matches!(
                                    s.verb,
                                    EvaluatedVerb::Destroy
                                        | EvaluatedVerb::Sacrifice
                                        | EvaluatedVerb::Discard
                                )
                            })
                        });
                let mut printed = vec![];
                for atom in &filter.0 {
                    match atom {
                        Atom::ControlledBy { player }
                            if controlled && Self::evaluated_singleton(player) =>
                        {
                            self.player(player)?;
                        }
                        atom => printed.push(atom.clone()),
                    }
                }
                Self::library_card_filter(&Pred(printed))
            }
        }
    }

    fn event_members(&self, role: EventObjectRole) -> Result<(), KirError> {
        if self
            .env
            .event
            .is_some_and(|event| event.pattern().supplies_battlefield_members(role))
        {
            Ok(())
        } else {
            scope("event has no grouped battlefield members in this role")
        }
    }

    fn amount(&mut self, amount: &Amount) -> Result<(), KirError> {
        if matches!(
            amount,
            Amount::Sum { .. }
                | Amount::Difference { .. }
                | Amount::Times { .. }
                | Amount::Half { .. }
                | Amount::Greatest { .. }
                | Amount::Least { .. }
                | Amount::Total { .. }
        ) {
            self.partial_operand(|part| part.amount(amount))?;
        }
        match amount {
            Amount::Fixed { .. } => Ok(()),
            Amount::CostPayments { identity } => {
                if self.scan
                    || (!self.env.granted
                        && self.env.context != Context::Spell
                        && self.env.source_zone == FunctioningZone::Battlefield
                        && self
                            .env
                            .linked_costs
                            .iter()
                            .any(|cost| cost.repeatable && cost.identity == *identity))
                {
                    Ok(())
                } else {
                    kind("unlinked payment count")
                }
            }
            // CR 601.2f: read only as a spell cost change's multiplier.
            Amount::SpellTargets { .. } => scope("a spell's target count is read only by its cost"),
            // CR 107.1b: admitted only by `resolving_change`.
            Amount::SignedStatOf { .. } => scope("a signed stat outside a P/T change's own delta"),
            Amount::Var { of } => self.expect(of, &[RefKind::Number], "amount").map(drop),
            // CR 701.38b: the tally of one of the vote's two words.
            Amount::Votes { var, word } => {
                self.expect(&Ref::BoundVar { id: *var }, &[RefKind::Votes], "votes")?;
                if *word >= VOTE_WORDS {
                    return kind("a vote's tally names one of its two words");
                }
                Ok(())
            }
            Amount::Count { set } => {
                // CR 400.2, 402.3, 401.2: the size of a hand or library is
                // public, which cards it holds is not. A filtered count of a
                // hidden zone would publish the answer of a private question.
                if let SetExpr::Matching { zone, filter } = set
                    && zone.hidden()
                    && !filter.0.is_empty()
                {
                    return Err(KirError::HiddenCount);
                }
                self.set(set)
            }
            // CR 400.7j, 608.2h: the one object an earlier step of the
            // sequence acted on and left in a public zone.
            Amount::StatOf {
                object:
                    pool @ Ref::StepResult {
                        step,
                        role: StepRole::Objects,
                    },
                ..
            } => {
                self.expect(pool, &[RefKind::Pool], "measured step object")?;
                if !self.scan
                    && !self
                        .steps
                        .get(*step as usize)
                        .and_then(Option::as_ref)
                        .is_some_and(|producer| producer.single_object)
                {
                    return scope(format!("step {step} records no single public object"));
                }
                Ok(())
            }
            Amount::StatOf { object, .. } | Amount::CountersOn { object, .. } => self
                .expect(object, &[RefKind::Object], "measured object")
                .map(drop),
            // CR 608.2h: `of` is read once per member, each bound as `var`.
            Amount::Greatest { var, over, of } | Amount::Least { var, over, of } => {
                let kind = match over {
                    Domain::Objects { set } => {
                        self.set(set)?;
                        RefKind::Object
                    }
                    Domain::Players { players } => {
                        self.player(players)?;
                        RefKind::Player
                    }
                };
                self.bind(*var, kind)?;
                let result = self.amount(of);
                self.bound.pop();
                self.bound_reads.remove(var);
                result
            }
            Amount::BlockersOf { object, .. } => self
                .expect(object, &[RefKind::Object], "blocked object")
                .map(drop),
            Amount::History { query } => {
                if let Some(reads) = &mut self.event_reads {
                    reads.stack |= query.window == HistoryWindow::EventPrefix;
                    if query.player == HistoryPlayer::EventPlayer {
                        reads.players.insert(EventPlayerRole::Caster);
                    }
                }
                self.history_reads(query);
                self.history_query(query, false)
            }
            Amount::Times { of, .. } | Amount::Half { of, .. } => self.amount(of),
            Amount::Sum { terms } => terms.iter().try_for_each(|term| self.amount(term)),
            Amount::Difference {
                minuend,
                subtrahend,
            } => {
                self.amount(minuend)?;
                self.amount(subtrahend)
            }
            Amount::Devotion { player, .. } | Amount::LifeOf { player } => self.player(player),
            // CR 122.1: a player's counters are read at runtime.
            Amount::PlayerCounters { player, .. } => {
                if !self.scan {
                    self.out.capabilities.insert(Capability::PlayerCountersV1);
                }
                self.player(player)
            }
            // CR 102.2-102.3, 608.2h: the live players of a relative set as
            // the verb reads it.
            Amount::CountPlayers { players } => self.player(players),
            // CR 105.2, 608.2h: an effect reads the colours of one public
            // event object, or of the permanents a battlefield set matches,
            // as it is applied; every object it reads is public (CR 400.2).
            // CR 404.2: card types are read only across all graveyards.
            Amount::Distinct { set, .. } if amount.counts_graveyard_types() => self.set(set),
            Amount::Distinct {
                set,
                characteristic,
            } => {
                if *characteristic != DistinctCharacteristic::Color {
                    return kind("distinct card or land types outside a static or condition");
                }
                match set {
                    SetExpr::One {
                        object: Ref::EventObject { role },
                    } if public_event_object(*role) => self.set(set),
                    SetExpr::One { .. } => {
                        scope("distinct colours of an object not every seat sees")
                    }
                    SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        ..
                    } => self.set(set),
                    SetExpr::Matching { zone, .. }
                        if zone.hidden() || *zone == ZoneExpr::Anywhere =>
                    {
                        scope("distinct colours among cards no other seat sees")
                    }
                    SetExpr::Matching { .. } => {
                        kind("distinct colours of a set outside the battlefield")
                    }
                    _ => scope("distinct colours of a set that can hold a hidden card"),
                }
            }
            // CR 208.1, 208.3, 608.2h: the total power or toughness of the
            // permanents a battlefield set matches, read once as it is
            // applied; a member with none (a noncreature) adds 0. Every
            // object it reads is public (CR 400.2).
            Amount::Total {
                set:
                    set @ SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        ..
                    },
                stat: Stat::Power | Stat::Toughness,
            } => self.set(set),
            Amount::Total { .. } => kind("total outside the battlefield or of another stat"),
            Amount::UpkeepsInControl { .. } => kind("control history outside a trigger predicate"),
        }
    }

    /// CR 608.2b, 608.2h: in a step of several parts (damage hits, counter
    /// clauses) the kernel reads an absent amount as the whole step not
    /// performed. That is right only for a read every part's amount shares:
    /// then no part has its information. A read only some parts make would
    /// have to drop those parts alone, so it is refused, except the program's
    /// only target, mandatory and a single choice, whose being illegal stops
    /// the whole program. Every reason an amount can be absent comes from one
    /// of these reads (core `evaluated_amount`).
    fn part_reads(&self, amounts: &[&Amount]) -> Result<(), KirError> {
        if self.scan || amounts.len() < 2 {
            return Ok(());
        }
        let reads = amounts
            .iter()
            .map(|amount| {
                let mut walk = Walk::scan(self.env, None);
                walk.absent_reads = Some(BTreeSet::new());
                Walk::amount(&mut walk, amount)
                    .map_err(|_| KirError::Unaudited("part amount reads".into()))?;
                Ok(walk.absent_reads.unwrap_or_default())
            })
            .collect::<Result<Vec<_>, KirError>>()?;
        let only_target = match self.env.targets {
            [only] if !only.announcement.optional => Some(only.slot),
            _ => None,
        };
        for read in reads.iter().flatten() {
            let shared = reads.iter().all(|part| part.contains(read));
            let only =
                matches!(read, AbsentRead::Ref(Ref::Target { slot }) if Some(*slot) == only_target);
            if !shared && !only {
                return kind("part amounts that differ in a read that can be absent (CR 608.2b)");
            }
        }
        Ok(())
    }

    /// CR 608.2d, 118.12: the one named player who decides an optional
    /// action or a payment, already admitted by [`Self::control_player`].
    /// CR 608.2b: a target player decides only as the program's one
    /// required target, so an illegal one leaves nothing to resolve; core
    /// records a departed decider as unable (CR 800.4a).
    fn decider(&self, player: &PlayerExpr) -> Result<(), KirError> {
        match player {
            PlayerExpr::Is {
                who: Ref::Target { .. },
            } if !matches!(self.env.targets, [only] if !only.announcement.optional) => {
                unaudited("target decider beside other targets")
            }
            PlayerExpr::Is { .. } => Ok(()),
            _ => unaudited("optional choice on behalf of another player"),
        }
    }

    fn control_player(&mut self, player: &PlayerExpr, single: bool) -> Result<(), KirError> {
        self.player(player)?;
        if self.scan {
            return Ok(());
        }
        match player {
            PlayerExpr::Is {
                who: Ref::BoundVar { id },
            } if single && self.bound_kind(*id) == Some(RefKind::Players) => {
                unaudited("a chosen set of players names no single player")
            }
            PlayerExpr::Is {
                who: Ref::Controller { .. } | Ref::BoundVar { .. },
            } => Ok(()),
            player if self.supplies_event_player(player) => Ok(()),
            PlayerExpr::Is {
                who: Ref::Target { slot },
            } if self.env.targets[..=*slot as usize].iter().all(|target| {
                matches!(
                    target.domain,
                    TargetDomain::AnyPlayer | TargetDomain::OpponentPlayer
                )
            }) =>
            {
                Ok(())
            }
            // CR 108.3: ownership is recorded on the physical card and
            // survives an incarnation's departure. These references always
            // supply one identity, including a singleton iteration binding.
            PlayerExpr::OwnerOf {
                object: Ref::Source | Ref::BoundVar { .. },
            } => Ok(()),
            player
                if !single
                    && (player.is_opponents_of_you() || *player == PlayerExpr::EachPlayer) =>
            {
                Ok(())
            }
            // CR 608.2c: the members of an audited group that satisfy a
            // condition `player` has already checked.
            PlayerExpr::Where { players, .. } if !single => self.control_player(players, false),
            // Object-derived players can need an absent object's last
            // known information (CR 608.2h). The continuation has no such
            // lookup, and a target may already be illegal at resolution.
            _ => unaudited("control player expression"),
        }
    }

    fn control_set(&mut self, set: &SetExpr) -> Result<(), KirError> {
        self.set(set)?;
        self.audit_control_set(set)
    }

    fn audit_control_set(&self, set: &SetExpr) -> Result<(), KirError> {
        if self.scan {
            return Ok(());
        }
        match set {
            SetExpr::Matching {
                zone: ZoneExpr::Graveyard { of },
                ..
            } if of.is_you() => self.audit_verb_count(set),
            // CR 608.2b: the core resolves an announced player's or the
            // event player's permanents before the ordinary predicate.
            // Its computed comparisons are measured before the set is read
            // (core `measured_filter`, CR 608.2h).
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } => self.resolving_board_filter(filter, true, &self.bound),
            SetExpr::Matching {
                zone: zone @ ZoneExpr::Graveyards,
                filter,
            } => Self::audited_filter(zone, filter),
            SetExpr::One {
                object: Ref::Source | Ref::BoundVar { .. },
            }
            | SetExpr::Pool {
                pool: Ref::BoundVar { .. },
            } => Ok(()),
            SetExpr::Captured {} if self.capture => Ok(()),
            SetExpr::Revealed { .. } => Ok(()),
            SetExpr::One {
                object: Ref::Target { slot },
            } if !matches!(
                self.domain(*slot)?,
                TargetDomain::AnyDamageTarget
                    | TargetDomain::Stack { .. }
                    | TargetDomain::StackOrBattlefield
            ) =>
            {
                Ok(())
            }
            _ => unaudited("control object set"),
        }
    }

    fn control_amount(&mut self, amount: &Amount) -> Result<(), KirError> {
        self.amount(amount)?;
        if self.scan {
            return Ok(());
        }
        self.audit_control_amount(amount, &[])
    }

    fn audit_control_amount(&self, amount: &Amount, members: &[u32]) -> Result<(), KirError> {
        let member = |player: &PlayerExpr| {
            matches!(player, PlayerExpr::Is { who: Ref::BoundVar { id } }
                if self.bound_player(*id) || members.contains(id))
        };
        let scoped = self.player_filter || !members.is_empty();
        match amount {
            Amount::LifeOf { player } if player.is_you() => Ok(()),
            Amount::Fixed { .. } | Amount::CostPayments { .. } | Amount::History { .. } => Ok(()),
            Amount::Var {
                of: Ref::AnnouncedX,
            } => Ok(()),
            // A control step's numeric projection is local to this sequence.
            Amount::Var {
                of:
                    Ref::StepResult {
                        step,
                        role: StepRole::Amount,
                    },
            } if self
                .steps
                .get(*step as usize)
                .and_then(Option::as_ref)
                .is_some_and(|producer| producer.signature.is_none()) =>
            {
                Ok(())
            }
            // CR 705.2: the result a resolving coin flip bound (1 won or
            // heads, else 0), settled before its body runs.
            Amount::Var {
                of: Ref::BoundVar { id },
            } if self.bound_kind(*id) == Some(RefKind::Number) => Ok(()),
            Amount::Count {
                set: SetExpr::Result { .. },
            } => Ok(()),
            Amount::Count {
                set:
                    SetExpr::Matching {
                        zone: ZoneExpr::Hand { of },
                        filter,
                    },
            } if scoped && filter.is_empty() && (of.is_you() || member(of)) => Ok(()),
            Amount::Count {
                set:
                    SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        filter,
                    },
            } if scoped
                && filter.0.iter().any(
                    |atom| matches!(atom, Atom::ControlledBy { player } if member(player)),
                ) =>
            {
                for atom in &filter.0 {
                    if let Atom::ControlledBy { player } = atom
                        && !player.is_you()
                        && !member(player)
                    {
                        return unaudited("control count controller");
                    }
                }
                self.audited_relative_filter(filter)
            }
            Amount::Count { set } => self.audit_control_set(set),
            // CR 208.3, 608.2h: total power or toughness of the matching
            // permanents, read as the condition is checked.
            Amount::Total {
                set:
                    set @ SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        ..
                    },
                stat: Stat::Power | Stat::Toughness,
            } => self.audit_control_set(set),
            // CR 122.1, 800.4a: a player's counters; one who has left has
            // none, so no last-known read is needed.
            Amount::PlayerCounters { player, .. } if player.is_you() || member(player) => Ok(()),
            // CR 208.1, 608.2h: the source's stat, read from its current
            // information or, once it has left, the last-known facts its
            // stack entry saved; the consumer clamps a negative (CR 107.1b).
            Amount::StatOf {
                object: Ref::Source,
                ..
            } => Ok(()),
            // CR 701.38b: a word's tally of the enclosing vote, a positive
            // multiple of it, or it plus a fixed margin ("gets more votes").
            Amount::Votes { .. } => Ok(()),
            Amount::Times { factor, of }
                if *factor >= Quantity::from(1) && matches!(**of, Amount::Votes { .. }) =>
            {
                Ok(())
            }
            // This arm serves every unscoped control amount, so it admits
            // only a sum that reads a tally; an all-fixed sum is admitted
            // only where the scoped arm below audits its terms.
            Amount::Sum { terms }
                if terms.len() >= 2
                    && terms
                        .iter()
                        .any(|term| matches!(term, Amount::Votes { .. }))
                    && terms.iter().all(|term| {
                        matches!(term, Amount::Votes { .. } | Amount::Fixed { .. })
                    }) =>
            {
                Ok(())
            }
            Amount::Sum { terms } if scoped && terms.len() >= 2 => terms
                .iter()
                .try_for_each(|term| self.audit_control_amount(term, members)),
            Amount::Difference {
                minuend,
                subtrahend,
            } if scoped => {
                self.audit_control_amount(minuend, members)?;
                self.audit_control_amount(subtrahend, members)
            }
            // A life subject may be absent or have departed (CR 800.4i).
            // Cast-history amounts require a paid spell, including when a
            // program can also be run by a spell copy (CR 707.10).
            _ => unaudited("control amount"),
        }
    }

    fn nonnegative_control_amount(&mut self, amount: &Amount) -> Result<(), KirError> {
        self.control_amount(amount)?;
        if !self.scan && amount.as_fixed().is_some_and(Quantity::is_negative) {
            return kind("negative control amount");
        }
        Ok(())
    }

    /// CR 608.2h: when scanning, the references a history query reads
    /// ([`member_amount`]): "you" for an actor or defender that is the
    /// controller or their opponents and for "during your turn", the event's
    /// caster for the event player, and an object an appearance names
    /// ("other than this spell"). Any player and the counted candidate's
    /// controller are no fixed reference.
    fn history_reads(&mut self, query: &HistoryQuery) {
        fn named(pred: &Pred, out: &mut BTreeSet<Ref>) {
            for atom in &pred.0 {
                match atom {
                    Atom::Is { object } | Atom::IsNot { object } => {
                        out.insert(*object);
                    }
                    Atom::AnyOf { alternatives } => {
                        alternatives.iter().for_each(|pred| named(pred, out))
                    }
                    _ => {}
                }
            }
        }
        if !self.scan {
            return;
        }
        let you = Ref::Controller {
            role: self.env.context.controller_role(),
        };
        let mut players = vec![query.player];
        let mut preds = Vec::new();
        match &query.event {
            HistoryEvent::Cast { filter } => {
                if filter.own_turn {
                    self.reads.insert(you);
                }
                if filter.exclude_invocation {
                    self.reads.insert(Ref::Source);
                }
                preds.push(&filter.spell);
            }
            HistoryEvent::Move { object, .. } => preds.push(object),
            HistoryEvent::CombatDeclaration {
                participant,
                defender,
                counterpart,
                ..
            } => {
                players.extend(*defender);
                preds.push(participant);
                preds.extend(counterpart);
            }
            HistoryEvent::Damage { source, .. } => preds.push(source),
            HistoryEvent::CountersPlaced { holder } => preds.push(holder),
            HistoryEvent::Sacrifice { object } => preds.push(object),
            HistoryEvent::Activate { .. }
            | HistoryEvent::Life { .. }
            | HistoryEvent::Draw {}
            | HistoryEvent::Discard { .. }
            | HistoryEvent::CreateToken {}
            | HistoryEvent::KeywordAction { .. } => {}
        }
        for player in players {
            match player {
                HistoryPlayer::Controller | HistoryPlayer::Opponents => {
                    self.reads.insert(you);
                }
                HistoryPlayer::EventPlayer => {
                    self.reads.insert(Ref::EventPlayer {
                        role: EventPlayerRole::Caster,
                    });
                }
                HistoryPlayer::Any
                | HistoryPlayer::CandidateController
                | HistoryPlayer::BoundVar { .. } => {}
            }
        }
        for pred in preds {
            named(pred, &mut self.reads);
        }
    }

    /// CR 608.2c, 608.2h: a battlefield set reads each history atom per
    /// member as the instruction is performed, given the member's
    /// controller or, for a declaration, the member itself (CR 400.7).
    /// Returns the rest of the filter for the verb's ordinary audit.
    fn battlefield_set_history(&self, filter: &Pred) -> Result<Pred, KirError> {
        let mut ordinary = Pred::default();
        for atom in &filter.0 {
            let Atom::History { query, value, .. } = atom else {
                ordinary.0.push(atom.clone());
                continue;
            };
            if value.is_negative() {
                return unaudited("history requires a nonnegative threshold");
            }
            if query.event.binds_candidate() {
                query.check_at(super::HistoryReader::Candidate)?;
            } else if query.player == HistoryPlayer::CandidateController {
                self.history_query(query, true)?;
            } else {
                return unaudited("history requires a candidate or its controller");
            }
        }
        Ok(ordinary)
    }

    fn history_query(&self, query: &HistoryQuery, candidate: bool) -> Result<(), KirError> {
        // CR 608.2h, 903.8: this limits game history to the controller's
        // retained command-zone cast total, available at resolution.
        query.check()?;
        if self.scan {
            return Ok(());
        }
        if query.player == HistoryPlayer::CandidateController && !candidate
            || query.player == HistoryPlayer::EventPlayer
                && !(query.window == HistoryWindow::EventPrefix
                    && self
                        .env
                        .event
                        .is_some_and(|event| matches!(event.pattern(), EventPattern::Cast { .. })))
        {
            return scope("history player role outside its context");
        }
        // CR 608.2h: only a player filter's member, a player, is bound.
        if let HistoryPlayer::BoundVar { id } = query.player
            && !(self.filter_members.contains(&id) && self.bound_kind(id) == Some(RefKind::Player))
        {
            return scope(format!("history player {id} is no player filter's member"));
        }
        match query.window {
            HistoryWindow::EventPrefix
                if !self
                    .env
                    .event
                    .is_some_and(|event| matches!(event.pattern(), EventPattern::Cast { .. })) =>
            {
                scope("history prefix requires a cast event")
            }
            HistoryWindow::CommittedCast
                if self.env.context != Context::Spell
                    && !(query.paid_identity().is_some()
                        && self.env.event.is_some_and(|event| {
                            *event.pattern() == EventPattern::self_enters()
                        })) =>
            {
                scope("committed cast history requires a spell invocation")
            }
            HistoryWindow::CastInProgress => scope("history window outside resolution"),
            _ => Ok(()),
        }
    }

    /// CR 608.2c: a resolving "if". This pass walks the operands for their
    /// references, scope and result steps; [`super::check_cond`] at
    /// [`CondSite::Resolution`] decides admission through this walk's
    /// [`ResolutionScope`].
    fn condition(&mut self, condition: &Cond) -> Result<(), KirError> {
        self.condition_operands(condition)?;
        if self.scan {
            return Ok(());
        }
        super::check_cond(CondSite::Resolution { scope: &*self }, condition)
    }

    fn condition_operands(&mut self, condition: &Cond) -> Result<(), KirError> {
        match condition {
            // CR 400.7d: the mana-symbol comparison reads the cast that
            // became this exact source, even in the trigger's resolving body.
            Cond::Compare { .. }
                if self.env.context == Context::Triggered
                    && self
                        .env
                        .event
                        .is_some_and(|event| *event.pattern() == EventPattern::self_enters())
                    && HistoryQuery::compared(condition)
                        .is_some_and(|(query, cmp, value)| query.entry_mana_test(cmp, value)) =>
            {
                Ok(())
            }
            // CR 601.2h, 608.2h: the payment of a cast trigger's event spell,
            // read at resolution even after that spell left the stack.
            Cond::Compare { .. }
                if self.env.context == Context::Triggered
                    && self.env.event.is_some_and(|event| {
                        matches!(event.pattern(), EventPattern::Cast { .. })
                            && !event.pattern().casts_source()
                    })
                    && HistoryQuery::compared(condition)
                        .is_some_and(|(query, _, _)| query.event_mana_test()) =>
            {
                Ok(())
            }
            Cond::Compare { left, right, .. } => {
                self.amount(left)?;
                self.amount(right)
            }
            Cond::Exists { set } => self.set(set),
            // CR 726.3: "you" or a domain; [`super::check_cond`] admits the
            // players, and the holder is read from the game state.
            Cond::Designated { .. } => Ok(()),
            // CR 118.12: [`super::check_cond`] asks the scope for the step.
            Cond::Decision { step, .. } => {
                if self.scan {
                    self.step_reads.insert(*step);
                }
                Ok(())
            }
            Cond::Not { condition } => self.condition_operands(condition),
            Cond::All { conditions } => conditions
                .iter()
                .try_for_each(|c| self.condition_operands(c)),
            Cond::Satisfies { object, .. } => {
                self.expect(object, &[RefKind::Object], "condition object")?;
                if !self.scan {
                    self.out.tiers = Tiers::EXECUTES;
                }
                Ok(())
            }
            Cond::Among { player, players } => {
                self.single_player(player)?;
                self.player(players)
            }
            Cond::AnyPlayer {
                var,
                players,
                condition,
            } => {
                self.player(players)?;
                self.bind(*var, RefKind::Player)?;
                let checked = self.condition_operands(condition);
                self.bound.pop();
                checked
            }
            // No resolving reader: a scan stops here, as the check rejects.
            Cond::Measured { .. } => {
                if self.scan {
                    unaudited("condition leaf without a resolution reader")
                } else {
                    Ok(())
                }
            }
        }
    }

    /// CR 603.7: check registration in the creator's scope and supply
    /// the turn watch's event to the triggered body.
    fn delayed(&mut self, event: &DelayedEvent) -> Result<Option<TriggerCondition>, KirError> {
        if let Some(slot) = event.watched_target() {
            // CR 601.2c, 603.7c: the enclosing program supplies the
            // announced permanent; the event tests its identity only.
            self.reference(&Ref::Target { slot })?;
            if !self.scan
                && !matches!(
                    self.domain(slot)?,
                    TargetDomain::BattlefieldPermanent
                        | TargetDomain::ControlledBattlefieldPermanent
                )
            {
                return unaudited("delayed watch needs a permanent target");
            }
            return Ok(Some(TriggerCondition::on(event.pattern.clone())));
        }
        if event.this_turn {
            let mut pattern = event.pattern.clone();
            let EventPattern::Cast {
                caster,
                targets_source: false,
                target,
                ..
            } = &mut pattern
            else {
                return unaudited("delayed trigger duration");
            };
            if event.next_turn_only
                || !target.is_empty()
                || (!self.scan && *caster != PlayerExpr::you(self.env.context))
            {
                return unaudited("delayed cast trigger");
            }
            // CR 603.7d–e: "you" is the creator's controller at
            // registration and the delayed ability's controller thereafter.
            self.player(caster)?;
            *caster = PlayerExpr::you(Context::Triggered);
            if pattern.casts_source() {
                return unaudited("delayed cast source");
            }
            check_event(&pattern, false, false)?;
            return Ok(Some(TriggerCondition::on(pattern)));
        }
        let EventPattern::StepBegins { step, active } = &event.pattern else {
            return unaudited("delayed trigger pattern");
        };
        let controller = *active == PlayerExpr::you(self.env.context);
        let everyone = *active == PlayerExpr::EachPlayer;
        let admitted = match step {
            // CR 505.1: the precombat main phase begins each turn once.
            BeginningStep::Upkeep | BeginningStep::End | BeginningStep::PrecombatMain => {
                everyone || controller
            }
            BeginningStep::EndOfCombat => everyone,
            _ => false,
        };
        if !admitted || event.next_turn_only && (!everyone || *step != BeginningStep::Upkeep) {
            return unaudited("delayed trigger step or player");
        }
        self.player(active)?;
        Ok(None)
    }

    /// Scope and type of every operand of a verb. Total over [`Verb`].
    /// The body of a single-child control node (`If`, `Optional`, `IfPays`,
    /// `UnlessPays`): it reads the steps and decisions of its enclosing
    /// sequence before its own position (CR 608.2c). A multi-node body is a
    /// `Seq`, which starts its own numbering.
    fn control_body(&mut self, node: &Node, in_control: bool) -> Result<(), KirError> {
        self.node(node, in_control)
    }

    /// A child node with its own step numbering.
    ///
    /// Every such body is a `ForEach`, `Choose` or `Inspect` body. One
    /// walked as direct (`in_control` false) is the top-level
    /// player-distributing `ForEach`, performed once across its members
    /// (CR 608.2e), or a per-player control change whose one step core
    /// checks member by member; any other performs its nodes per member or
    /// choice.
    fn nested(&mut self, node: &Node, in_control: bool) -> Result<(), KirError> {
        self.nested_with(node, in_control, in_control)
    }

    /// [`Self::nested`]; `iterates` when the body may be performed more than
    /// once per performance of its parent.
    fn nested_with(
        &mut self,
        node: &Node,
        in_control: bool,
        iterates: bool,
    ) -> Result<(), KirError> {
        let steps = std::mem::take(&mut self.steps);
        let decisions = std::mem::take(&mut self.decisions);
        let member = std::mem::take(&mut self.member_steps);
        let iterated = self.iterated;
        self.iterated |= iterates;
        let result = self.node(node, in_control);
        self.steps = steps;
        self.decisions = decisions;
        self.member_steps = member;
        self.iterated = iterated;
        result
    }

    /// CR 608.2c, 608.2h: a per-player body of a direct sequence member
    /// reads its sequence's earlier steps as the result sets they settled
    /// when each ended, the same for every member; any other read of them is
    /// refused (core `result_seq`).
    fn player_member_body(&mut self, body: &Node, distributed: bool) -> Result<(), KirError> {
        let decisions = std::mem::take(&mut self.decisions);
        let member = std::mem::replace(&mut self.member_steps, true);
        // A distributed action performs once, with one durable address.
        let iterated = self.iterated;
        self.iterated |= !distributed;
        let result = self.node(body, true);
        self.decisions = decisions;
        self.member_steps = member;
        self.iterated = iterated;
        result
    }

    /// A `Seq`'s members, each reading the steps and decisions completed
    /// before it; `again`, a repeat's condition, reads them all.
    fn sequence(
        &mut self,
        nodes: &[Node],
        in_control: bool,
        again: Option<&Cond>,
    ) -> Result<(), KirError> {
        let steps = std::mem::take(&mut self.steps);
        let decisions = std::mem::take(&mut self.decisions);
        let member = std::mem::take(&mut self.member_steps);
        let direct = self.direct_sequence_member;
        let mut own_until: Option<&Until> = None;
        let result = nodes.iter().enumerate().try_for_each(|(index, node)| {
            let final_followup = !in_control
                && index + 1 == nodes.len()
                && (matches!(
                    node,
                    Node::Reflexive {
                        when: ReflexiveWhen::Performed { .. },
                        ..
                    }
                ) || matches!(node, Node::IfPays { .. }) && node.reflexive_payment().is_some());
            // CR 608.2c, 611.2c: a direct sequence's first member
            // may be a continuous instruction over a battlefield
            // query; later members read the set it captured.
            let own_effect = !in_control
                && index == 0
                && matches!(
                    node,
                    Node::Do(Verb::Continuous {
                        what: SetExpr::Matching {
                            zone: ZoneExpr::Battlefield,
                            ..
                        },
                        ..
                    })
                );
            if own_effect && let Node::Do(Verb::Continuous { until, .. }) = node {
                own_until = Some(until);
            }
            // CR 608.2c, 611.2c: a later member may be a continuous
            // instruction over the set that first member captured
            // ("... Untap them. They gain haste ..."), lasting as
            // long. Core proves it at restore by that sibling effect.
            let reads_own_effect = !in_control
                && index > 0
                && matches!(
                    node,
                    Node::Do(Verb::Continuous {
                        what: SetExpr::Pool {
                            pool: Ref::StepResult {
                                step: 0,
                                role: StepRole::Objects,
                            },
                        },
                        until,
                        ..
                    }) if own_until == Some(until)
                );
            // CR 608.2c: a member reads earlier steps directly or
            // through single-child control bodies (`control_body`);
            // an object choice reads them in its domain only (its
            // body is walked `nested`, without them).
            self.direct_sequence_member = final_followup
                || matches!(
                    node,
                    Node::Do(_)
                        | Node::If { .. }
                        | Node::Optional { .. }
                        | Node::IfPays { .. }
                        | Node::UnlessPays { .. }
                        | Node::Choose {
                            domain: ChoiceDomain::Objects { .. },
                            ..
                        }
                        | Node::ForEach {
                            over: Domain::Players { .. },
                            ..
                        }
                );
            // CR 608.2c: a repeat can also be the producer in a top-level sequence.
            let repeat = !in_control && node.repeated_flipper().is_some();
            // A single token distribution still performs once and may
            // read earlier results when it follows a direct action.
            let tokens = !in_control && node.distributes_tokens();
            // CR 701.54c-d: the player gets the named emblem just before
            // the action that tempts them, so a counted completion always
            // follows its grant and a grant never outlasts an unfinished one.
            let grant = |node: &Node| {
                matches!(node, Node::Do(Verb::CreateEmblem { player, printed: Some(_), .. })
                    if player.is_you())
            };
            let tempt = |node: &Node| {
                matches!(
                    node,
                    Node::Perform {
                        action: KeywordAction::Tempt,
                        ..
                    }
                )
            };
            self.tempting = grant(node) && nodes.get(index + 1).is_some_and(tempt)
                || tempt(node) && index > 0 && grant(&nodes[index - 1]);
            let checked = self.node(
                node,
                !(final_followup || own_effect || reads_own_effect || repeat || tokens),
            );
            self.tempting = false;
            checked?;
            self.steps.push(StepProducer::of(node, &nodes[..index]));
            self.decisions
                .push(super::decided_step(node).map(|(_, path)| !path.is_empty()));
            Ok(())
        });
        // CR 608.2c: a repeat's `again` is read after the body's
        // last step, over this pass's steps and decisions.
        let result = result.and_then(|()| match again {
            Some(again) => {
                self.direct_sequence_member = true;
                self.condition(again)
            }
            None => Ok(()),
        });
        self.steps = steps;
        self.decisions = decisions;
        self.member_steps = member;
        self.direct_sequence_member = direct;
        result
    }

    /// CR 104.4b, 608.2c: an uncapped repeat must end. It continues only
    /// on its body's accepted decision whose action acts on what the
    /// body's first step moved off the top of a library, and no step of
    /// the body puts a card into a library, so every continuing pass
    /// leaves one library a card smaller.
    /// Any other uncapped repeat rejects as `repeat:unbounded`.
    fn repeat_terminates(nodes: &[Node], again: &Cond) -> Result<(), KirError> {
        let library = |to: &Destination| {
            matches!(
                to,
                Destination::OwnerLibraryTop
                    | Destination::OwnerLibraryBottom
                    | Destination::OwnerLibraryBottomRandom
                    | Destination::OwnerLibraryShuffled
            )
        };
        let takes_top = matches!(
            nodes.first(),
            Some(Node::Do(
                Verb::ExileLibraryTop { until: None, .. } | Verb::Mill { .. }
            ))
        );
        // CR 400.7: the accepted action moves the very cards the first step
        // took, so it was performed only if that step moved one.
        let acts_on_taken = |node: &Node| match node {
            Node::Optional { node, .. } => matches!(node.as_ref(), Node::Do(Verb::Move {
                what: SetExpr::LiveResult { step: 0, .. },
                to,
            }) if !library(to)),
            _ => false,
        };
        let continues_on_taken = matches!(again, Cond::Decision { step, is: StepDecision::Accepted }
            if nodes.get(*step as usize).and_then(super::decided_step)
                .is_some_and(|(decided, _)| acts_on_taken(decided)));
        // Only these steps run in the body, and none of them puts a card
        // into a library.
        let keeps_libraries = |node: &Node| match node {
            Node::Seq(_) | Node::If { .. } | Node::Optional { .. } => true,
            Node::Do(Verb::Move { to, .. }) => !library(to),
            Node::Do(
                Verb::ExileLibraryTop { .. }
                | Verb::Mill { .. }
                | Verb::Draw { .. }
                | Verb::GainLife { .. }
                | Verb::LoseLife { .. },
            ) => true,
            _ => false,
        };
        let fills = nodes
            .iter()
            .any(|node| node.any_node(&mut |node| !keeps_libraries(node)));
        if takes_top && continues_on_taken && !fills {
            Ok(())
        } else {
            unaudited("repeat:unbounded")
        }
    }

    fn node(&mut self, node: &Node, in_control: bool) -> Result<(), KirError> {
        match node {
            Node::Do(verb) => {
                let desc = verb_desc(verb);
                desc.operands(self, verb)?;
                if !self.scan {
                    if in_control {
                        desc.nested_entry(self, verb)?;
                    }
                    self.out.tiers = self.out.tiers.meet(self.check_verb(desc, verb)?);
                    if in_control {
                        desc.nested(self, verb)?;
                    }
                    desc.capabilities(verb, &mut self.out.capabilities);
                }
                Ok(())
            }
            Node::BindObjects { var, set, body } => {
                let graveyard = matches!(set, SetExpr::Matching { zone: ZoneExpr::Graveyard { of }, .. } if of.is_you());
                if self.counted_pool.is_some()
                    || !(graveyard
                        || matches!(
                            set,
                            SetExpr::Matching {
                                zone: ZoneExpr::Battlefield,
                                ..
                            }
                        ))
                    || body.any_node(&mut |n| {
                        matches!(n, Node::Delayed { .. } | Node::Reflexive { .. })
                    })
                {
                    return unaudited("public counted set scope");
                }
                let first = match body.as_ref() {
                    Node::Seq(nodes) => nodes.first(),
                    node => Some(node),
                };
                let pool = SetExpr::Pool {
                    pool: Ref::BoundVar { id: *var },
                };
                let count = match first {
                    // CR 608.2c: the step acts on exactly the snapshot that
                    // later steps of the resolution call "those".
                    Some(Node::Do(verb)) if !graveyard && verb.acted_set() == Some(&pool) => None,
                    Some(Node::Do(Verb::Draw { amount, .. })) => Some(amount),
                    Some(Node::Choose {
                        domain:
                            ChoiceDomain::Value {
                                kind:
                                    ValueDomain::Die {
                                        modifier: Some(amount),
                                        ..
                                    },
                            },
                        ..
                    }) => Some(amount),
                    _ => return unaudited("counted set producer"),
                };
                if count
                    .is_some_and(|count| !matches!(count, Amount::Count { set } if *set == pool))
                {
                    return unaudited("producer must count its binding");
                }
                self.set(set)?;
                if !self.scan {
                    if let SetExpr::Matching {
                        zone: ZoneExpr::Graveyard { .. },
                        filter,
                    } = set
                    {
                        Self::graveyard_card_filter(filter)?;
                    } else {
                        self.audit_verb_count(set)?;
                    }
                }
                self.bind(*var, RefKind::Pool)?;
                self.counted_pool = Some(*var);
                if graveyard {
                    self.graveyard_pools.push(*var);
                }
                let result = self.nested_with(body, true, false);
                if graveyard {
                    self.graveyard_pools.pop();
                }
                self.counted_pool = None;
                self.bound.pop();
                result
            }
            Node::Seq(nodes) => self.sequence(nodes, in_control, None),
            // CR 608.2c: each pass is an iteration of `body`. A repeat cannot
            // nest or create delayed or reflexive abilities (CR 603.7, 603.12).
            Node::Repeat { body, again, more } => {
                if in_control || self.iterated || self.random_value {
                    return unaudited("repeat inside another body");
                }
                let Node::Seq(nodes) = body.as_ref() else {
                    return unaudited("repeat body is not a sequence");
                };
                if body.any_node(&mut |node| {
                    matches!(
                        node,
                        Node::Delayed { .. } | Node::Reflexive { .. } | Node::Repeat { .. }
                    )
                }) {
                    return unaudited("repeat body creates a trigger or repeats");
                }
                match more {
                    // CR 608.2c, 107.1b: "repeat this process N times" caps
                    // the passes at a printed count of at least one; a
                    // computed, zero or negative count is unaudited.
                    Some(more) => {
                        if !more.as_fixed().is_some_and(|n| *n >= Quantity::from(1)) {
                            return unaudited("repeat count is not a fixed count of at least one");
                        }
                    }
                    // CR 705.2: an independent called flip has a reachable loss on every pass.
                    None if !self.scan && node.repeated_flipper().is_none() => {
                        Self::repeat_terminates(nodes, again)?
                    }
                    None => {}
                }
                let iterated = std::mem::replace(&mut self.iterated, true);
                let result = self.sequence(nodes, true, Some(again));
                self.iterated = iterated;
                result
            }
            Node::If {
                condition,
                then,
                otherwise,
            } => {
                self.condition(condition)?;
                if then.reads_outer_capture() {
                    // Every action reads the dominating Continuous result.
                    let Node::Seq(actions) = then.as_ref() else {
                        unreachable!()
                    };
                    if !self.direct_sequence_member
                        || self.steps.len() != 1
                        || !self.steps[0]
                            .as_ref()
                            .and_then(|p| p.signature)
                            .is_some_and(|s| s.verb == EvaluatedVerb::Continuous)
                    {
                        return scope("conditional capture needs the first continuous result");
                    }
                    for action in actions {
                        self.node(action, true)?;
                    }
                } else {
                    self.control_body(then, true)?;
                }
                if let Some(otherwise) = otherwise {
                    self.control_body(otherwise, true)?;
                }
                Ok(())
            }
            Node::Optional {
                chooser,
                up_to,
                node: child,
            } => {
                // CR 608.2d, 800.4a/g: a player may choose to draw. If
                // that player has left, the draw cannot be performed.
                let own_draw = matches!(child.verb(), Some(Verb::Draw { player, .. })
                    if player == chooser);
                // CR 107.1c: "up to N" counts only the chooser's own fixed draw.
                if *up_to
                    && !matches!(child.as_ref(), Node::Do(Verb::Draw { player, amount })
                        if player == chooser && amount.as_fixed().is_some_and(|n| *n > Quantity::zero()))
                {
                    return unaudited("up to N needs the chooser's fixed draw");
                }
                let own_copy = matches!(child.verb(), Some(Verb::CopyStackObject { copier, .. })
                    if copier == chooser);
                if self.target_controller_chooser(chooser) {
                    // CR 608.2h, 800.4a, 800.4g: the last-known controller
                    // of a filtered target may only search or shuffle their
                    // own library. Once they leave, that library left with
                    // them, so skipping the choice deprives no live player.
                    self.player(chooser)?;
                    if !self.scan && !own_draw && !own_copy && !Self::own_library(child, chooser) {
                        return unaudited("target controller choice outside their library");
                    }
                } else {
                    self.control_player(chooser, !own_draw)?;
                    if !self.scan && !own_draw && !own_copy {
                        self.decider(chooser)?;
                    }
                }
                // CR 118.3, 608.2d: the continuation decides before asking
                // whether the action can be started.
                if !self.scan && !super::optional_feasible(child) {
                    return unaudited("optional action feasibility");
                }
                self.control_body(child, true)
            }
            Node::ForEach { var, over, body } => {
                let bound = match over {
                    Domain::Players { players } => {
                        self.control_player(players, false)?;
                        RefKind::Player
                    }
                    Domain::Objects { set } => {
                        self.control_set(set)?;
                        RefKind::Object
                    }
                };
                self.bind(*var, bound)?;
                let mut distributable = true;
                let result = match (over, body.as_ref()) {
                    (Domain::Players { players }, body)
                        if !in_control && signatures::distributes_player_actions(*var, body) =>
                    {
                        if matches!(body, Node::Seq(_))
                            && !matches!(players, PlayerExpr::EachPlayer)
                            && !players.is_opponents_of_you()
                        {
                            return unaudited("a player sequence needs a stable domain");
                        }
                        // CR 508.1d: a directed attack can name only an opponent.
                        if !players.is_opponents_of_you()
                            && body.any_verb(&mut |verb| {
                                matches!(
                                    verb,
                                    Verb::RestrictCombat {
                                        restriction: CombatRequirement::AttackPlayer { .. },
                                        ..
                                    }
                                )
                            })
                        {
                            return unaudited("required defender needs an opponent domain");
                        }
                        let previous = self.player_group.replace(*var);
                        let result = if self.direct_sequence_member && node.distributes_tokens() {
                            self.player_member_body(body, true)
                        } else {
                            self.nested(body, false)
                        };
                        self.player_group = previous;
                        result
                    }
                    // CR 608.2c, 608.2h: one action per member, after the
                    // sequence's earlier steps settled; performed member by
                    // member, it reads what it would read distributed.
                    (Domain::Players { .. }, Node::Do(_))
                        if self.direct_sequence_member
                            && signatures::distributes_player_actions(*var, body) =>
                    {
                        self.player_member_body(body, false)
                    }
                    (Domain::Players { .. }, _) => {
                        distributable = false;
                        self.nested(body, true)
                    }
                    // CR 120.3, 608.2f, 608.2h: every member deals its damage,
                    // or is copied, in the one simultaneous event; a copied
                    // member is one battlefield permanent (CR 707.2).
                    (Domain::Objects { set }, body)
                        if !in_control && signatures::distributes_object_actions(*var, body) =>
                    {
                        let board = matches!(
                            set,
                            SetExpr::Matching {
                                zone: ZoneExpr::Battlefield,
                                ..
                            }
                        );
                        if board {
                            self.permanent_choices.push((*var, set.clone(), true));
                        }
                        let result = self.nested(body, false);
                        if board {
                            self.permanent_choices.pop();
                        }
                        result
                    }
                    (Domain::Objects { .. }, _) => self.nested(body, true),
                };
                self.bound.pop();
                if result.is_ok()
                    && !self.scan
                    && bound == RefKind::Player
                    && !self.bound_reads.remove(var)
                {
                    return unaudited("unused player member binder");
                }
                result?;
                if !self.scan && !distributable {
                    return unaudited("player body needs distributable actions");
                }
                Ok(())
            }
            Node::Perform {
                actor,
                participant: object,
                action: KeywordAction::Tempt,
                body,
            } => {
                if self.action.is_some() || !matches!(object, Ref::Controller { .. }) {
                    return unaudited("player action participant");
                }
                if !std::mem::take(&mut self.tempting) && !self.scan {
                    return kind("tempting action without its command-zone grant");
                }
                // CR 701.54a: one mandatory selection, exactly the controlled
                // creatures. Only the selected incarnation can be designated.
                let Node::Choose {
                    var,
                    chooser: ChoiceBy::Decision { player },
                    domain:
                        ChoiceDomain::Objects {
                            set,
                            minimum,
                            maximum,
                        },
                    body: assign,
                } = &**body
                else {
                    return kind("mandatory creature choice");
                };
                let eligible = |filter: &Pred| {
                    let creature = Atom::Type {
                        kind: CardKind::Creature,
                    };
                    let controlled = Atom::ControlledBy {
                        player: player.clone(),
                    };
                    filter.0.len() == 2
                        && filter.0.contains(&creature)
                        && filter.0.contains(&controlled)
                };
                if !player.is_you()
                    || !matches!(set, SetExpr::Matching { zone: ZoneExpr::Battlefield, filter } if eligible(filter))
                    || *minimum != Amount::fixed(1)
                    || *maximum != Amount::fixed(1)
                    || !matches!(&**assign, Node::Do(Verb::DesignateObjects {
                        on:SetExpr::Pool {pool:Ref::BoundVar {id}}, designation:ObjectDesignation::RingBearer
                    }) if id == var)
                {
                    return kind("invalid designation choice");
                }
                self.expect(object, &[RefKind::Player], "keyword action player")?;
                self.bind(*actor, RefKind::Player)?;
                self.action = Some((*actor, *object));
                let result = self.nested(body, false);
                self.action = None;
                self.bound.pop();
                result
            }
            Node::Perform {
                actor,
                participant,
                action: KeywordAction::ManifestDread,
                body,
            } => self.manifest_dread(*actor, participant, body),
            Node::Perform {
                actor,
                participant: object,
                action,
                body,
            } => {
                if *action == KeywordAction::Surveil
                    || !matches!(
                        object,
                        Ref::Source
                            | Ref::EventObject {
                                role: EventObjectRole::Entered
                            }
                    )
                {
                    return unaudited("keyword action participant");
                }
                self.expect(object, &[RefKind::Object], "keyword action object")?;
                if self.action.is_some() {
                    return unaudited("nested keyword action");
                }
                self.bind(*actor, RefKind::Player)?;
                self.action = Some((*actor, *object));
                let result = self.nested(body, false);
                self.action = None;
                self.bound.pop();
                result
            }
            Node::Inspect {
                var,
                viewer,
                source,
                visibility,
                body,
            } => {
                self.single_player(viewer)?;
                if *visibility == InspectVisibility::Unshown {
                    return self.manifest_prefix(*var, viewer, source, body);
                }
                // CR 701.20e: a look shows cards only to the controller,
                // who stays the one viewer while the body is performed.
                if *visibility == InspectVisibility::Private
                    && !viewer.is_you()
                    && !self.dread_actor(viewer)
                {
                    return unaudited("private inspection viewer");
                }
                // The inspected player is the controller or an announced
                // target, or the owner of one (CR 115.1, 608.2c).
                let actor = self.action.as_ref().map(|(id, _)| *id);
                let inspected = |player: &PlayerExpr| {
                    player.is_you()
                        || matches!(player, PlayerExpr::Is { who: Ref::BoundVar { id } } if Some(*id) == actor)
                        || player.target_slot().is_some()
                        || matches!(
                            player,
                            PlayerExpr::OwnerOf {
                                object: Ref::Target { .. }
                            }
                        )
                };
                let until = match source {
                    InspectSource::LibraryTop {
                        player,
                        count,
                        until,
                    } => {
                        self.single_player(player)?;
                        if *count == 0 || !inspected(player) {
                            return unaudited("inspected library subject or count");
                        }
                        // CR 701.20a: only a reveal runs "until" a match.
                        if until.is_some() && *visibility != InspectVisibility::Public {
                            return unaudited("private inspection until");
                        }
                        until.as_ref()
                    }
                    InspectSource::Hand { player } => {
                        self.single_player(player)?;
                        if !inspected(player) {
                            return unaudited("inspected hand subject");
                        }
                        None
                    }
                    // CR 701.20a: revealing cards an enclosing inspection
                    // already bound.
                    InspectSource::Objects { set } => {
                        if *visibility != InspectVisibility::Public
                            || !matches!(set, SetExpr::Revealed { .. })
                        {
                            return unaudited("inspected objects");
                        }
                        self.control_set(set)?;
                        None
                    }
                };
                self.bind(*var, RefKind::Inspected)?;
                // CR 701.20a: the found cards are revealed library cards
                // matching a filter that reads no hidden or private state.
                if let Some(until) = until {
                    let found = Self::library_card_filter(&until.filter)
                        .and_then(|()| self.bind(until.found, RefKind::Inspected));
                    if let Err(error) = found {
                        self.bound.pop();
                        return Err(error);
                    }
                }
                let own =
                    matches!(source, InspectSource::LibraryTop { player, .. } if player.is_you());
                if own {
                    self.own_library.push(*var);
                    self.own_library.extend(until.map(|until| until.found));
                }
                let result = self.nested(body, true);
                if own {
                    self.own_library
                        .truncate(self.own_library.len() - 1 - usize::from(until.is_some()));
                }
                if until.is_some() {
                    self.bound.pop();
                }
                self.bound.pop();
                result
            }
            // CR 705.1-705.2, 706.1a, 608.2d: a random outcome asks nobody.
            // The controller flips a coin, rolls a die (CAP-10 slices
            // 5.5-5.6), or picks objects at random from a public set. A
            // flip or roll reads as a number, never as a value an object
            // has; a pick binds the objects it took.
            Node::Choose {
                var,
                chooser: ChoiceBy::Random { player },
                domain,
                body,
            } => {
                self.control_player(player, true)?;
                let bound = match domain {
                    ChoiceDomain::Value {
                        kind: ValueDomain::Coin { .. },
                    } => RefKind::Number,
                    ChoiceDomain::Value {
                        kind: ValueDomain::Die { sides, modifier },
                    } => {
                        if let Some(amount) = modifier {
                            if !matches!(amount, Amount::Count {set: SetExpr::Pool {pool: Ref::BoundVar { id }}} if Some(*id) == self.counted_pool)
                            {
                                return unaudited("die modifier must count its bound set");
                            }
                            self.amount(amount)?;
                        }
                        if *sides < 2 {
                            return kind("a die has two or more sides");
                        }
                        RefKind::Number
                    }
                    ChoiceDomain::Objects {
                        set,
                        minimum,
                        maximum,
                    } => {
                        self.set(set)?;
                        self.nonnegative_control_amount(minimum)?;
                        self.nonnegative_control_amount(maximum)?;
                        if !self.scan {
                            self.audit_random_pick(set, minimum, maximum)?;
                        }
                        RefKind::Pool
                    }
                    _ => return unaudited("random choice domain"),
                };
                if !player.is_you() {
                    return unaudited("random outcome needs its controller");
                }
                let graveyard = matches!(
                    domain,
                    ChoiceDomain::Objects {
                        set: SetExpr::Matching {
                            zone: ZoneExpr::Graveyard { .. },
                            ..
                        },
                        ..
                    }
                );
                self.bind(*var, bound)?;
                if graveyard {
                    self.graveyard_pools.push(*var);
                }
                // CR 705.1, 706.1: one flip or roll performs its body once.
                let result = if matches!(domain, ChoiceDomain::Value { .. }) {
                    let outer = std::mem::replace(&mut self.random_value, true);
                    let result = self.nested_with(body, true, false);
                    self.random_value = outer;
                    result
                } else {
                    self.nested(body, true)
                };
                if graveyard {
                    self.graveyard_pools.pop();
                }
                self.bound.pop();
                result
            }
            // CR 701.38a-b: each player still in the game votes for one of
            // two named words, in turn order from the controller (every
            // admitted "starting with" text says "you"). The tally is bound
            // for the body, which is performed once and reads it only
            // through `Amount::Votes`.
            Node::Choose {
                var,
                chooser: ChoiceBy::Vote { starting },
                domain: ChoiceDomain::Words { words },
                body,
            } => {
                self.control_player(starting, true)?;
                if !self.scan {
                    if !starting.is_you() {
                        return unaudited("a vote starts with its controller");
                    }
                    let distinct: BTreeSet<_> = words.iter().collect();
                    if words.len() != VOTE_WORDS as usize
                        || distinct.len() != words.len()
                        || words.iter().any(String::is_empty)
                    {
                        return kind("a vote is between two distinct named words");
                    }
                }
                self.bind(*var, RefKind::Votes)?;
                let outer = std::mem::replace(&mut self.random_value, true);
                let result = self.nested_with(body, true, false);
                self.random_value = outer;
                self.bound.pop();
                result
            }
            // CR 101.4, 101.4b: one public choice of battlefield objects
            // for each player, in APNAP order, bound together for a body
            // performed once. A member's choice reads that member as
            // `member`; the body never does.
            Node::Choose {
                var,
                chooser:
                    ChoiceBy::Each {
                        member,
                        players,
                        decider,
                    },
                domain,
                body,
            } => {
                self.control_player(players, false)?;
                if let Some(decider) = decider {
                    self.control_player(decider, true)?;
                }
                if !self.scan && decider.as_ref().is_some_and(|decider| !decider.is_you()) {
                    return unaudited("one chooser for each player needs its controller");
                }
                self.bind(*member, RefKind::Player)?;
                let set = match domain {
                    ChoiceDomain::Objects {
                        set,
                        minimum,
                        maximum,
                    } => {
                        let result = self
                            .nonnegative_control_amount(minimum)
                            .and_then(|()| self.nonnegative_control_amount(maximum));
                        if let Err(error) = result {
                            self.bound.pop();
                            return Err(error);
                        }
                        set
                    }
                    // CR 110.4: each listed type once, each a permanent type.
                    ChoiceDomain::PerType { set, types } => {
                        if types.is_empty()
                            || types.iter().collect::<BTreeSet<_>>().len() != types.len()
                            || types.iter().any(|t| !CardTypeName::PERMANENT.contains(t))
                        {
                            self.bound.pop();
                            return kind("a per-type choice needs distinct permanent types");
                        }
                        set
                    }
                    _ => {
                        self.bound.pop();
                        return unaudited("choice for each player domain");
                    }
                };
                let result = match set {
                    SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        filter,
                    } if filter.0.iter().any(|atom| matches!(atom, Atom::ControlledBy { player: PlayerExpr::Is { who: Ref::BoundVar { id } } } if id == member)) => {
                        // CR 608.2d: each member's choice is among the
                        // permanents that member controls, read as it is made.
                        self.set(set).and_then(|()| {
                            if self.scan {
                                Ok(())
                            } else {
                                self.resolving_board_filter(filter, false, &self.bound)
                            }
                        })
                    }
                    _ => Err(KirError::Unaudited("a choice for each player is among that player's permanents".into())),
                };
                self.bound.pop();
                result?;
                if !self.scan {
                    self.out
                        .capabilities
                        .insert(Capability::ResolutionObjectChoiceV1);
                }
                self.bind(*var, RefKind::Pool)?;
                let result = self.nested(body, true);
                self.bound.pop();
                result
            }
            Node::Choose {
                domain: ChoiceDomain::PerType { .. },
                ..
            } => kind("a per-type choice is made for each player"),
            Node::Choose {
                chooser: ChoiceBy::Vote { .. },
                ..
            }
            | Node::Choose {
                domain: ChoiceDomain::Words { .. },
                ..
            } => kind("only a vote casts ballots over named words"),
            Node::Choose {
                domain:
                    ChoiceDomain::Value {
                        kind: ValueDomain::Coin { .. } | ValueDomain::Die { .. },
                    },
                ..
            } => kind("a coin is flipped and a die rolled, not chosen"),
            Node::Choose {
                var,
                chooser: ChoiceBy::Decision { player: chooser },
                domain: ChoiceDomain::Value { kind: value },
                body,
            } => {
                self.control_player(chooser, true)?;
                // CR 608.2d: the controller names the value; another
                // chooser waits for its consumer (CAP-10 slice 5).
                if !chooser.is_you() {
                    return unaudited("value choice needs its controller");
                }
                if let ValueDomain::CardType { among } = value
                    && (among.is_empty()
                        || among
                            .iter()
                            .collect::<std::collections::BTreeSet<_>>()
                            .len()
                            != among.len())
                {
                    return kind("card type choice needs distinct types");
                }
                // CR 105.4: one to five distinct colors.
                if let &ValueDomain::Colors { minimum, maximum } = value
                    && !(1 <= minimum && minimum <= maximum && maximum <= 5)
                {
                    return kind("color choice needs one to five colors");
                }
                if matches!(value, ValueDomain::CounterKind)
                    && !matches!(body.as_ref(),Node::Do(Verb::TransferCounters {counter:CounterSelection::Chosen{var:read},..}) if read==var)
                {
                    return unaudited("counter kind needs one transfer");
                }
                let bound = match value {
                    ValueDomain::CounterKind => RefKind::CounterKind,
                    ValueDomain::Colors { .. } => RefKind::ChosenColors,
                    _ => RefKind::ChosenValue,
                };
                self.bind(*var, bound)?;
                // CR 608.2d: one decision performs its body once.
                let outer = self.value_choice.replace(*var);
                let result = self.nested_with(body, true, false);
                self.value_choice = outer;
                self.bound.pop();
                result
            }
            Node::Choose {
                chooser: ChoiceBy::Decision { player: chooser },
                domain: ChoiceDomain::Instructions { options },
                body,
                ..
            } => {
                self.control_player(chooser, true)?;
                // Every option is walked, so a scan sees each option's
                // targets and step reads.
                for option in options {
                    self.nested(option, true)?;
                }
                if self.scan {
                    return Ok(());
                }
                // CR 608.2d: the controller chooses; another chooser waits
                // for its consumer (CAP-10 slice 5).
                if !chooser.is_you() {
                    return unaudited("instruction choice needs its controller");
                }
                if options.len() < 2 || options.len() > usize::from(u8::MAX) {
                    return kind("instruction choice needs two to 255 options");
                }
                // The choice binds nothing a body could read.
                if !matches!(&**body, Node::Seq(nodes) if nodes.is_empty()) {
                    return kind("instruction choice has no body");
                }
                // CR 608.2d: an option that is impossible now cannot be
                // chosen, so each option is a verb whose possibility the
                // resolving evaluator reads (`optional_feasible`).
                if !options.iter().all(|option| {
                    matches!(option, Node::Do(verb) if verb.is_evaluated()
                        || matches!(verb, Verb::RemoveCounters { from: SetExpr::One { .. }, counter: Some(_), amount: Some(_) }))
                        && super::optional_feasible(option)
                }) {
                    return unaudited("instruction choice option without evaluated feasibility");
                }
                Ok(())
            }
            Node::Choose {
                var,
                chooser: ChoiceBy::Decision { player: chooser },
                domain:
                    ChoiceDomain::Objects {
                        set: from,
                        minimum,
                        maximum,
                    },
                body,
            } => {
                let attachment = node.attachment_operands();
                if let Some((what, to)) = attachment {
                    self.attachment_choice(*var, chooser, from, what, to)?;
                } else {
                    self.control_player(chooser, true)?;
                }
                // CR 608.2c: an earlier step's live result is read as the
                // choice is offered (core `live_result`); a spell's own
                // steps have no source permanent to act for. CR 701.17c: a
                // mill's public cards need none, in a spell too.
                if let SetExpr::LiveResult { step, zone, .. } = from {
                    self.set(from)?;
                    // CR 701.17c: only the milling player picks among the
                    // cards their mill moved.
                    if !self.scan
                        && *zone == ResultZone::MillDestination
                        && self.steps[*step as usize]
                            .as_ref()
                            .and_then(|producer| producer.miller.as_ref())
                            != Some(chooser)
                    {
                        return unaudited("mill result chooser");
                    }
                    if !self.scan
                        && *zone != ResultZone::MillDestination
                        && (*zone != ResultZone::Battlefield || self.env.context == Context::Spell)
                    {
                        return unaudited("live result choice");
                    }
                } else if let SetExpr::Union { parts } = from {
                    // CR 701.56a, 406.3: one selection across different
                    // public zones. Only its own size supplies the bound.
                    self.set(from)?;
                    if !self.scan {
                        for part in parts {
                            match part {
                                SetExpr::Matching {
                                    zone: ZoneExpr::Battlefield,
                                    ..
                                } => self.audit_control_set(part)?,
                                SetExpr::Matching {
                                    zone: zone @ ZoneExpr::Exile,
                                    filter,
                                } => Self::audited_filter(zone, filter)?,
                                _ => return unaudited("choice union needs public object sets"),
                            }
                        }
                    }
                } else if let SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    filter,
                } = from
                    && (chooser.is_target() || self.supplies_event_player(chooser))
                    && filter.0.iter().any(
                        |atom| matches!(atom, Atom::ControlledBy { player } if player == chooser),
                    )
                {
                    // CR 608.2d: the named player chooses among permanents
                    // they control, read in the same frame as the choice.
                    self.set(from)?;
                    if !self.scan {
                        self.resolving_board_filter(filter, false, &self.bound)?;
                    }
                } else {
                    self.control_set(from)?;
                }
                self.nonnegative_control_amount(minimum)?;
                if matches!(from, SetExpr::Union { .. })
                    && matches!(maximum, Amount::Count { set } if set == from)
                {
                    self.amount(maximum)?;
                } else {
                    self.nonnegative_control_amount(maximum)?;
                }
                let revealed = matches!(from, SetExpr::Revealed { .. });
                if !self.scan {
                    if revealed && !chooser.is_you() && !self.dread_actor(chooser) {
                        return unaudited("revealed library choice needs its controller");
                    }
                    Self::audit_choice(from, minimum, maximum)?;
                    if !revealed {
                        self.out
                            .capabilities
                            .insert(Capability::ResolutionObjectChoiceV1);
                    }
                }
                self.bind(
                    *var,
                    if revealed {
                        RefKind::Inspected
                    } else {
                        RefKind::Pool
                    },
                )?;
                let permanents = matches!(
                    from,
                    SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        ..
                    }
                );
                if permanents {
                    let single =
                        minimum == maximum && minimum.as_fixed() == Some(&Quantity::from(1));
                    self.permanent_choices.push((*var, from.clone(), single));
                }
                let binding_attachment = attachment.is_some();
                if binding_attachment {
                    self.attachment_choices.push(*var);
                }
                let own = matches!(from, SetExpr::Revealed { var: pool, .. }
                    if self.own_library.contains(pool));
                if own {
                    self.own_library.push(*var);
                }
                // A single attachment choice only binds an operand of
                // this action. Its host can read the enclosing token step.
                let result = if binding_attachment {
                    self.control_body(body, true)
                } else {
                    self.nested(body, true)
                };
                if own {
                    self.own_library.pop();
                }
                if binding_attachment {
                    self.attachment_choices.pop();
                }
                if permanents {
                    self.permanent_choices.pop();
                }
                self.bound.pop();
                result
            }
            // CR 608.2d: players chosen together as the instruction
            // resolves, bound as one set the body reads by `var`.
            Node::Choose {
                var,
                chooser: ChoiceBy::Decision { player: chooser },
                domain:
                    ChoiceDomain::Players {
                        players,
                        minimum,
                        maximum,
                    },
                body,
            } => {
                self.control_player(chooser, true)?;
                self.control_player(players, false)?;
                self.nonnegative_control_amount(minimum)?;
                // The maximum is the audited domain's count (below).
                self.amount(maximum)?;
                if !self.scan {
                    // CR 608.2d: the controller chooses; another chooser
                    // waits for its consumer.
                    if !chooser.is_you() {
                        return unaudited("player choice needs its controller");
                    }
                    // CR 800.4a: a player who leaves is no longer offered,
                    // so only "any number" stays satisfiable, or exactly one
                    // opponent, since one remains while the game continues (CR 104.2a).
                    let one_opponent = players.is_opponents_of_you()
                        && minimum.as_fixed() == Some(&Quantity::from(1))
                        && maximum.as_fixed() == Some(&Quantity::from(1));
                    if !one_opponent
                        && (minimum.as_fixed() != Some(&Quantity::zero())
                            || !matches!(maximum, Amount::CountPlayers { players: counted } if counted == players))
                    {
                        return unaudited("player choice needs any number");
                    }
                }
                self.bind(*var, RefKind::Players)?;
                let result = if !in_control && node.distributes_selection() {
                    self.node(body, false)
                } else {
                    self.nested(body, true)
                };
                self.bound.pop();
                result
            }
            Node::UnlessPays {
                payer,
                payment,
                node,
            } if self.counter_payment(payer, payment, node)? => {
                self.player(payer)?;
                self.node(node, false)
            }
            Node::UnlessPays {
                payer,
                payment,
                node: body,
            }
            | Node::IfPays {
                payer,
                payment,
                node: body,
                ..
            } => {
                self.control_player(payer, true)?;
                // CR 603.12: "When you do" after this payment is its
                // reflexive trigger, created by the decision to pay.
                let reflexive = match node {
                    Node::IfPays {
                        node: child,
                        required,
                        ..
                    } if node.reflexive_payment().is_some() => {
                        if in_control {
                            return unaudited("reflexive trigger control scope");
                        }
                        // CR 603.7d: a spell's reflexive trigger has the
                        // spell as its source; core does not yet prove one.
                        if !matches!(self.env.context, Context::Triggered | Context::Activated) {
                            return unaudited("reflexive:spell_source");
                        }
                        if *required || !payer.is_you() {
                            return unaudited("reflexive trigger payer");
                        }
                        // CR 118.3a: a payment of nothing is no event.
                        let nonzero = match payment {
                            ResolutionCost::Mana { cost } => {
                                cost.hybrid_mana.is_empty()
                                    && cost.generic.as_fixed().is_some_and(|generic| {
                                        !cost.colored.is_empty() || *generic > Quantity::zero()
                                    })
                            }
                            ResolutionCost::PayLife { amount } => amount
                                .as_fixed()
                                .is_some_and(|amount| *amount > Quantity::zero()),
                            ResolutionCost::Object { .. } => true,
                            _ => false,
                        };
                        if !nonzero {
                            return unaudited("reflexive trigger payment");
                        }
                        Some(child.as_ref())
                    }
                    _ => None,
                };
                // CR 107.3f: an X nothing else defines is chosen by the
                // controller as they start an optional mana payment. The
                // price is a fixed amount plus that X, and only the payment
                // and its body read it.
                if let Node::IfPays { x: Some(var), .. } = node {
                    let reads_x = |amount: &Amount| matches!(amount, Amount::Var { of: Ref::BoundVar { id } } if id == var);
                    let priced = match payment {
                        ResolutionCost::Mana { cost } if cost.hybrid_mana.is_empty() => {
                            match &cost.generic {
                                Amount::Sum { terms } => matches!(terms.as_slice(),
                                    [Amount::Fixed { .. }, x] if reads_x(x)),
                                generic => reads_x(generic),
                            }
                        }
                        _ => false,
                    };
                    if !priced
                        || !payer.is_you()
                        || reflexive.is_some()
                        || matches!(node, Node::IfPays { required: true, .. })
                    {
                        return unaudited("resolution payment X");
                    }
                    let ResolutionCost::Mana { cost } = payment else {
                        unreachable!("priced above");
                    };
                    self.bind(*var, RefKind::Number)?;
                    let result = self
                        .nonnegative_control_amount(&cost.generic)
                        .and_then(|()| self.control_body(body, true));
                    self.bound.pop();
                    return result;
                }
                if matches!(node, Node::IfPays { required: true, .. })
                    && !matches!(
                        payment,
                        ResolutionCost::Object {
                            cost: ObjectCost::Chosen(ChosenObjectCost {
                                action: ChosenCostAction::Sacrifice,
                                ..
                            }),
                        }
                    )
                {
                    return unaudited("unsupported required resolution payment");
                }
                match payment {
                    ResolutionCost::RemovePlayerCounters {
                        counter: crate::kir::PlayerCounterKind::Energy,
                        amount,
                    } if *amount > Quantity::zero()
                        && payer.is_you()
                        && reflexive.is_none()
                        && matches!(
                            node,
                            Node::IfPays {
                                required: false,
                                x: None,
                                ..
                            }
                        ) => {}
                    ResolutionCost::PayLife { amount } => {
                        self.nonnegative_control_amount(amount)?
                    }
                    ResolutionCost::Mana { cost } if cost.hybrid_mana.is_empty() => {
                        if !cost.colored.is_empty() && cost.generic.as_fixed().is_none() {
                            return unaudited("invalid fixed mana payment");
                        }
                        self.nonnegative_control_amount(&cost.generic)?;
                    }
                    ResolutionCost::Mana { cost }
                        if cost.hybrid_choices().is_some()
                            && cost.colored.is_empty()
                            && cost
                                .generic
                                .as_fixed()
                                .is_some_and(|value| *value == Quantity::zero())
                            && payer.is_you() => {}
                    ResolutionCost::Mana { .. } => {
                        return unaudited("invalid hybrid resolution payment");
                    }
                    ResolutionCost::Object {
                        cost:
                            ObjectCost::Chosen(
                                cost @ ChosenObjectCost {
                                    action,
                                    filter,
                                    minimum_power: None,
                                    another,
                                    ..
                                },
                            ),
                    } if cost.fixed_count() == Some(1) => {
                        // CR 118.12a: the payer pays with one object the
                        // activation cost names. "Another" excludes the
                        // source of a permanent action only.
                        let permanents = action.takes_permanents();
                        if !cost_characteristic_predicate(filter, permanents)
                            || *another && !permanents
                            || *action == ChosenCostAction::EXILE_FROM_BATTLEFIELD
                        {
                            return unaudited("unsupported resolution object payment");
                        }
                        // A hand payment by another player is not yet
                        // witnessed; the payer's own hand is offered only
                        // to them.
                        if action.takes_hand_cards() {
                            if !payer.is_you() {
                                return unaudited("unsupported resolution object payment");
                            }
                        } else {
                            self.decider(payer)?
                        }
                    }
                    _ => return unaudited("unsupported resolution payment"),
                }
                match reflexive {
                    Some(Node::Reflexive { program, .. }) if !self.scan => {
                        let children = resolution_trigger_instructions(program)?;
                        // CR 603.12, 608.2h: a sacrifice payment is the
                        // body's event; its sacrificed permanent is that
                        // event's object, read from last known information.
                        let event = match payment {
                            ResolutionCost::Object {
                                cost:
                                    ObjectCost::Chosen(ChosenObjectCost {
                                        action: ChosenCostAction::Sacrifice,
                                        filter,
                                        ..
                                    }),
                            } => Some(TriggerCondition::on(EventPattern::Sacrifices {
                                player: payer.clone(),
                                object: filter.clone(),
                            })),
                            _ => None,
                        };
                        self.resolution_trigger_children(
                            program,
                            &children,
                            Captured::Nothing,
                            event.as_ref(),
                        )?;
                        self.resolution_trigger();
                        Ok(())
                    }
                    _ => self.control_body(body, true),
                }
            }
            Node::Delayed {
                event,
                capture_from,
                capture_event_object,
                capture_target,
                program,
            } => {
                if self.scan {
                    if let Some(slot) = capture_target {
                        self.reference(&Ref::Target { slot: *slot })?;
                    }
                    if event.watched_target().is_some() {
                        self.delayed(event)?;
                    } else if self.event_subject.is_some() {
                        self.delayed(event)?;
                        self.program(program)?;
                    }
                    return Ok(());
                }
                if in_control {
                    return unaudited("nested delayed trigger");
                }
                if !program.targets.is_empty() {
                    return unaudited("delayed trigger targets");
                }
                if capture_event_object.is_some()
                    && (capture_from.is_some() || event.watched_target().is_some())
                    || capture_target.is_some()
                        && (capture_from.is_some() || capture_event_object.is_some())
                {
                    return unaudited("delayed trigger has multiple capture producers");
                }
                // CR 603.7c: a death watch captures the target it watches.
                if event.watched_target().is_some() && event.watched_target() != *capture_target {
                    return unaudited("delayed watch must capture its watched target");
                }
                let condition = self.delayed(event)?;
                let child = resolution_trigger_body(program)?;
                if matches!(event.pattern, EventPattern::Cast { .. }) {
                    if capture_from.is_some()
                        || capture_target.is_some()
                        || capture_event_object.is_some()
                        || !matches!(
                            child,
                            Node::Do(Verb::CopyStackObject {
                                what: Ref::EventStackObject,
                                ..
                            })
                        )
                    {
                        return unaudited("delayed cast copy body");
                    }
                    self.resolution_trigger_children(
                        program,
                        &[child],
                        Captured::Nothing,
                        condition.as_ref(),
                    )?;
                    self.resolution_trigger();
                    return Ok(());
                }
                if let Some(slot) = capture_target.filter(|_| event.watched_target().is_none()) {
                    self.reference(&Ref::Target { slot })?;
                    let domain = self.domain(slot)?;
                    // CR 603.7c, 608.2h: any other target is captured as the
                    // facts the creator's frame recorded; the body reads them
                    // only as [`Ref::Captured`].
                    if !domain.is_battlefield_permanent() {
                        let records_controller = domain.records_controller();
                        self.resolution_trigger_child(
                            program,
                            child,
                            Captured::Facts { records_controller },
                        )?;
                        self.resolution_trigger();
                        return Ok(());
                    }
                    // CR 603.7c, 400.7: only the captured permanent, while it
                    // is still the incarnation the creator targeted.
                    if !matches!(
                        child,
                        Node::Do(Verb::Destroy {
                            what: SetExpr::Captured {},
                            ..
                        })
                    ) {
                        return unaudited("delayed target capture body");
                    }
                    self.resolution_trigger_child(program, child, Captured::Objects)?;
                    self.resolution_trigger();
                    return Ok(());
                }
                if let Some(role) = capture_event_object {
                    // CR 603.7c/e: the intrinsic creator proves the identity
                    // and zone. The delayed body reads only the captured set.
                    let supplies = |battlefield: bool| {
                        self.env.event.is_some_and(|condition| {
                            let pattern = condition.pattern();
                            if battlefield {
                                pattern.supplies_battlefield_object(*role)
                            } else {
                                pattern.supplies_object(*role)
                            }
                        })
                    };
                    // CR 400.7e: a death's successor card, in the public
                    // zone the trigger saw it go to.
                    let public_successor = *role == EventObjectRole::ZoneChangeSuccessor
                        && !supplies(true)
                        && supplies(false);
                    if self.env.context != Context::Triggered
                        || (self.env.granted
                            && !(self.env.source_zone == FunctioningZone::Command
                                && *role == EventObjectRole::CombatCounterpart))
                        || !(supplies(true) || public_successor)
                    {
                        return unaudited(
                            "delayed capture needs an intrinsic trigger's battlefield event object",
                        );
                    }
                    let uses_capture = match child {
                        // CR 400.3: the captured card goes to its owner's hand.
                        Node::Do(Verb::Move {
                            what: SetExpr::Captured {},
                            to: Destination::OwnerHand,
                        }) => public_successor,
                        // CR 110.2a, 400.7e: the captured card enters
                        // under the trigger's controller or its owner.
                        Node::Do(Verb::Move {
                            what: SetExpr::Captured {},
                            to:
                                Destination::Battlefield {
                                    face_down: false,
                                    controller,
                                    tapped: false,
                                    counters,
                                    attacking: None,
                                },
                        }) if counters.is_empty() && controller.is_you() => public_successor,
                        _ if public_successor => child.returns_captured_members(),
                        Node::Do(Verb::Sacrifice {
                            player: PlayerExpr::EachPlayer,
                            count: None,
                            what: SetExpr::Captured {},
                        }) => true,
                        Node::Do(Verb::Destroy {
                            what: SetExpr::Captured {},
                            ..
                        }) => true,
                        Node::Do(Verb::Continuous {
                            what: what @ SetExpr::Captured {},
                            changes,
                            ..
                        }) => ContinuousKind::of(what, changes) == ContinuousKind::Control,
                        // CR 120.1, 603.7c: the single bound incarnation is
                        // the recipient of the directed damage instruction.
                        Node::ForEach {
                            var,
                            over:
                                Domain::Objects {
                                    set: SetExpr::Captured {},
                                },
                            body,
                        } => matches!(
                            body.as_ref(),
                            Node::Do(Verb::Damage { hits, .. })
                                if matches!(hits.as_slice(), [hit]
                                    if hit.to == [DamageTo::Ref { who: Ref::BoundVar { id: *var } }])
                        ),
                        _ => false,
                    };
                    if !uses_capture {
                        return unaudited("delayed event capture body");
                    }
                    self.resolution_trigger_child(program, child, Captured::Objects)?;
                    self.resolution_trigger();
                    return Ok(());
                }
                if condition.is_some() && capture_from.is_some() {
                    return unaudited("delayed watch with a prior result capture");
                }
                match (capture_from, child) {
                    (Some(_), child) if child.returns_captured_members() => {
                        // CR 603.7c: restore proves the exiled identities
                        // from recent movement history. The next global end
                        // step keeps that producer within the retained turns.
                        if *event
                            != DelayedEvent::step(BeginningStep::End, PlayerExpr::EachPlayer, false)
                        {
                            return unaudited("exiled capture needs the next end step");
                        }
                        self.resolution_trigger_child(program, child, Captured::Objects)?;
                    }
                    // CR 603.7c: the enclosing program proves the capture's
                    // producer. The child checks its verb and capture read normally.
                    (
                        Some(_),
                        Node::Do(
                            Verb::Move {
                                what: SetExpr::Captured {},
                                ..
                            }
                            | Verb::Sacrifice {
                                what: SetExpr::Captured {},
                                ..
                            },
                        ),
                    ) => {
                        self.resolution_trigger_child(program, child, Captured::Objects)?;
                    }
                    (
                        None,
                        Node::Do(Verb::Discard {
                            player,
                            amount: Some(amount),
                            random: true,
                            what: None,
                        }),
                    ) if *player == PlayerExpr::you(Context::Triggered)
                        && amount.as_fixed().is_some_and(|n| *n > Quantity::zero()) =>
                    {
                        self.resolution_trigger_child(program, child, Captured::Nothing)?;
                    }
                    (None, Node::Do(Verb::Draw { player, amount }))
                        if player.is_you()
                            && amount.as_fixed().is_some_and(|n| *n > Quantity::zero()) =>
                    {
                        self.resolution_trigger_children(
                            program,
                            &[child],
                            Captured::Nothing,
                            condition.as_ref(),
                        )?;
                    }
                    // CR 106.4, 701.22a: the controller's own mana or scry.
                    // The step event is the mana's origin (CR 605.1b).
                    (
                        None,
                        Node::Do(
                            Verb::AddMana { player, .. } | Verb::PartitionLibraryTop { player, .. },
                        ),
                    ) if *player == PlayerExpr::you(Context::Triggered) && !event.this_turn => {
                        let step = TriggerCondition::on(event.pattern.clone());
                        self.resolution_trigger_children(
                            program,
                            &[child],
                            Captured::Nothing,
                            Some(&step),
                        )?;
                    }
                    (None, Node::Do(Verb::Damage { .. })) if condition.is_some() => {
                        self.resolution_trigger_children(
                            program,
                            &[child],
                            Captured::Nothing,
                            condition.as_ref(),
                        )?;
                    }
                    (
                        None,
                        Node::Do(
                            Verb::CreateTokens { .. }
                            | Verb::Destroy {
                                what:
                                    SetExpr::One {
                                        object: Ref::Source,
                                    },
                                ..
                            }
                            | Verb::Sacrifice {
                                what:
                                    SetExpr::One {
                                        object: Ref::Source,
                                    },
                                ..
                            },
                        ),
                    ) => self.resolution_trigger_child(program, child, Captured::Nothing)?,
                    _ => return unaudited("delayed trigger body"),
                }
                self.resolution_trigger();
                Ok(())
            }
            Node::Reflexive { when, program } => {
                if self.scan {
                    if let ReflexiveWhen::Performed { step } = when {
                        self.step_reads.insert(*step);
                    }
                    if self.event_subject.is_some() {
                        self.program(program)?;
                    }
                    return Ok(());
                }
                if in_control || self.env.context != Context::Triggered {
                    return unaudited("reflexive trigger control scope");
                }
                match when {
                    // Admitted only as its payment's body (`IfPays`).
                    ReflexiveWhen::Paid => {
                        return unaudited("reflexive trigger outside its payment");
                    }
                    // CR 603.12: "When you do" names the action immediately
                    // before it, the controller's own action whose result
                    // amount counts it (`performed_producer`).
                    ReflexiveWhen::Performed { step } => {
                        if *step as usize + 1 != self.steps.len() {
                            return unaudited("reflexive trigger producer adjacency");
                        }
                        let Some(producer) =
                            self.steps.get(*step as usize).and_then(Option::as_ref)
                        else {
                            return unaudited(signatures::PerformedRejection::Producer.detail());
                        };
                        let (moves, singleton_move, zone) = match producer.performed {
                            Ok(moves) => (moves, producer.singleton_move, producer.result_zone),
                            Err(rejection) => return unaudited(rejection.detail()),
                        };
                        // The witness carries the one movement, which must
                        // arrive in its verb's own zone (CR 400.7, 608.2c).
                        if moves {
                            let Some(zone) = zone.filter(|_| singleton_move) else {
                                return unaudited("reflexive movement requires one moved object");
                            };
                            self.set(&SetExpr::LiveResult {
                                step: *step,
                                zone,
                                filter: Pred::default(),
                            })?;
                        }
                    }
                }
                // CR 603.12: like a paid body, each instruction passes the
                // ordinary audit.
                let children = resolution_trigger_instructions(program)?;
                self.resolution_trigger_children(program, &children, Captured::Nothing, None)?;
                self.resolution_trigger();
                Ok(())
            }
        }
    }

    fn resolution_trigger(&mut self) {
        self.out
            .capabilities
            .insert(Capability::ResolutionTriggerV1);
        self.out.tiers = Tiers::EXECUTES;
    }

    fn resolution_trigger_child(
        &mut self,
        program: &SpellProgram,
        child: &Node,
        capture: Captured,
    ) -> Result<(), KirError> {
        self.resolution_trigger_children(program, &[child], capture, None)
    }

    fn resolution_trigger_children(
        &mut self,
        program: &SpellProgram,
        children: &[&Node],
        capture: Captured,
        event: Option<&TriggerCondition>,
    ) -> Result<(), KirError> {
        super::tiers::validate_resolution_targets(program).map_err(KirError::Unaudited)?;
        let env = Env {
            in_combat: event.is_some_and(TriggerCondition::only_in_combat),
            linked_costs: self.env.linked_costs,
            linked_type: false,
            aura: false,
            granted: false,
            context: Context::Triggered,
            source_zone: self.env.source_zone,
            targets: &program.targets,
            event,
            announced_x: false,
            divided: program.division.is_some(),
            single_cost_object: false,
            exiles_graveyard_source: false,
            chosen_counter_removal: false,
        };
        let mut used = BTreeSet::new();
        for child in children {
            let admitted = check_with_capture(child, &env, Some(capture))?;
            used.extend(admitted.target_slots);
            self.out.tiers = self.out.tiers.meet(admitted.tiers);
            self.out.capabilities.extend(admitted.capabilities);
        }
        if used.into_iter().ne(0..program.targets.len() as u32) {
            return unaudited("resolution trigger target use");
        }
        Ok(())
    }

    fn audit_choice(from: &SetExpr, minimum: &Amount, maximum: &Amount) -> Result<(), KirError> {
        if let (Some(min), Some(max)) = (minimum.as_fixed(), maximum.as_fixed())
            && min > max
        {
            return kind("reversed choice bounds");
        }
        // CR 608.2d, 609.3, 800.4a: one pick of exactly or up to N.
        // Core caps both bounds at the available candidates.
        if matches!(
            from,
            SetExpr::Revealed { .. }
                | SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    ..
                }
                | SetExpr::LiveResult {
                    zone: ResultZone::MillDestination,
                    ..
                }
        ) && let (Some(min), Some(_)) = (minimum.as_fixed(), maximum.as_fixed())
            && (*min == Quantity::zero() || minimum == maximum)
        {
            return Ok(());
        }
        if !matches!(
            from,
            SetExpr::Matching { .. } | SetExpr::LiveResult { .. } | SetExpr::Union { .. }
        ) {
            return unaudited("choice needs a current public object set");
        }
        // CR 608.2d: choose one member, or as many as remain if none do.
        if matches!(
            from,
            SetExpr::LiveResult {
                zone: ResultZone::Battlefield,
                ..
            }
        ) && minimum == maximum
            && minimum.as_fixed() == Some(&Quantity::from(1))
        {
            return Ok(());
        }
        // CR 608.2d, 701.56a, 800.4a: "any number" stays satisfiable as members leave.
        if matches!(
            from,
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                ..
            } | SetExpr::Union { .. }
        ) && minimum.as_fixed() == Some(&Quantity::zero())
            && matches!(maximum, Amount::Count { set } if set == from)
        {
            return Ok(());
        }
        // CR 800.4a/g: an interactive choice stores candidates and a chooser
        // across concessions. Core cannot replace a departed chooser or
        // refresh candidates. These bounds force the empty or entire set.
        if minimum == maximum
            && (minimum.as_fixed() == Some(&Quantity::zero())
                || matches!(minimum, Amount::Count { set } if set == from))
        {
            return Ok(());
        }
        unaudited("choice can suspend with stale candidates")
    }

    /// A fixed amount of at least `minimum`.
    fn fixed_at_least(amount: &Amount, minimum: i64, what: &str) -> Result<(), KirError> {
        match amount.as_fixed() {
            Some(value) if *value >= Quantity::from(minimum) => Ok(()),
            Some(_) => kind(format!("{what} below {minimum}")),
            None => unaudited(format!("computed {what}")),
        }
    }

    /// The target domain of a player expression that names one target.
    fn player_target(&self, player: &PlayerExpr) -> Result<Option<&'e TargetDomain>, KirError> {
        player
            .target_slot()
            .map(|slot| self.domain(slot))
            .transpose()
    }

    /// CR 608.2h: the resolving frame records this target's current or
    /// last-known controller.
    fn target_records_controller(&self, slot: u32) -> bool {
        self.env
            .targets
            .get(slot as usize)
            .is_some_and(|target| target.domain.records_controller())
    }

    /// Filtered battlefield targets save current or last-known facts.
    fn target_has_facts(&self, slot: u32) -> bool {
        self.env.targets.get(slot as usize).is_some_and(|target| {
            target.domain == TargetDomain::BattlefieldPermanent && target.filter.is_some()
        })
    }

    /// CR 608.2h: counts evaluated by the flat verb executor.
    /// CR 608.2h: a number the game state supplies as the verb reads it: a
    /// count of an audited set, the greatest power, toughness or mana value
    /// among an audited battlefield set, or the controller's devotion
    /// (CR 700.5).
    pub(super) fn audit_verb_amount(&self, amount: &Amount) -> Result<(), KirError> {
        match amount {
            Amount::Count { set } => self.audit_verb_count(set),
            greatest @ Amount::Greatest { .. }
                if let Some((
                    SetExpr::Matching {
                        zone: zone @ ZoneExpr::Battlefield,
                        filter,
                    },
                    _,
                )) = greatest.greatest_stat() =>
            {
                Self::audited_filter(zone, filter)
            }
            Amount::Devotion { player, colors }
                if player.is_you() && !colors.is_empty() && !colors.contains(&Color::C) =>
            {
                Ok(())
            }
            Amount::Times { factor, of }
                if *factor > Quantity::from(1) && !matches!(**of, Amount::Times { .. }) =>
            {
                self.audit_verb_amount(of)
            }
            // CR 122.1, 608.2h: the source's own admitted counter kinds.
            Amount::CountersOn {
                object: Ref::Source,
                counter,
            } if counter.as_ref().is_none_or(CounterKind::admitted) => Ok(()),
            // CR 702.23a: creatures blocking the ability's own source.
            // CR 702.121a: the combat's declared defenders.
            Amount::BlockersOf {
                object: Ref::Source,
                ..
            }
            | Amount::CostPayments { .. }
            | Amount::History { .. } => Ok(()),
            // CR 102.3, 608.2h: the controller's live opponents.
            Amount::CountPlayers { players } if players.is_opponents_of_you() => Ok(()),
            // CR 208.3, 113.7a: the source's own stat, last known once gone.
            Amount::StatOf {
                object: Ref::Source,
                ..
            } => Ok(()),
            // CR 608.2h: the stat of the paid cost object or the event object,
            // current or last known; the reference audit proves each is
            // recorded. An earlier step's object needs a resolving task, so
            // only the evaluated amount audit admits it.
            Amount::StatOf {
                object:
                    Ref::EventObject { .. }
                    | Ref::CostResult {
                        role: StepRole::Objects,
                    },
                ..
            } => Ok(()),
            // CR 107.3a, 602.2b: the number the activation cost paid, which
            // the reference audit admits only where the cost records it.
            Amount::Var {
                of: Ref::CostResult {
                    role: StepRole::Amount,
                },
            } => Ok(()),
            _ => unaudited("resolution count"),
        }
    }

    /// CR 301.5a, 608.2h: only a count of current battlefield members can
    /// test equipped. Check every other term under its usual reader.
    fn battlefield_count_terms(filter: &Pred) -> std::borrow::Cow<'_, Pred> {
        let mut terms = std::borrow::Cow::Borrowed(filter);
        if filter.0.contains(&Atom::Equipped) {
            terms.to_mut().0.retain(|atom| *atom != Atom::Equipped);
        }
        terms
    }

    fn audit_verb_count(&self, set: &SetExpr) -> Result<(), KirError> {
        match set {
            SetExpr::Pool {
                pool: Ref::BoundVar { id },
            } if self.counted_pool == Some(*id) => Ok(()),
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } => self.resolving_board_filter(
                self.comparison_terms(&Self::battlefield_count_terms(filter), true)?
                    .as_ref(),
                false,
                &self.bound,
            ),
            SetExpr::Matching {
                zone: zone @ ZoneExpr::Graveyards,
                filter,
            } => Self::audited_filter(zone, filter),
            SetExpr::Matching {
                zone: ZoneExpr::Graveyard { of },
                filter,
            } if of.is_you() => Self::audited_filter(&ZoneExpr::Graveyards, filter),
            SetExpr::Matching {
                zone: ZoneExpr::Hand { of },
                filter,
            } if of.is_you() && filter.0.is_empty() => Ok(()),
            _ => unaudited("count set"),
        }
    }

    /// Check a scoped verb against its evaluator signature or a native
    /// procedure’s operand and context requirements. Qualifying tiers are
    /// attached only after those requirements are proved.
    /// An evaluated verb's slots and quantity, then its family's audit.
    fn check_verb(&self, desc: &dyn VerbDesc, verb: &Verb) -> Result<Tiers, KirError> {
        let evaluated = verb.evaluated();
        if let Some((signature, operands)) = evaluated {
            self.check_signature(signature, operands)?;
        }
        desc.audit(self, verb, evaluated)
    }

    /// CR 111.1, 611.2: a durable result records the node address that
    /// performed it (core `TokenOrigin`, `EffectOrigin`). That names one
    /// performance only outside iteration and choice bodies
    /// (`Node::performed_once_at`); inside one, its member or choice would
    /// be part of the provenance. A flip's or roll's body is performed once
    /// and a token recipe reads no binding, so its tokens are admitted there
    /// (`reads_random` false); an effect may read the number.
    fn nested_durable(&self, verb: &Verb, reads_random: bool) -> Result<(), KirError> {
        if self.iterated || (reads_random && self.random_value) {
            return unaudited("durable result inside an iteration or choice body");
        }
        // CR 608.2d, 608.2h, 611.2c: a decided value's body is performed
        // once; a durable result there is admitted only when everything it
        // reads of the choice is saved as it begins (the chosen colors, or
        // the affected set it locks), so its origin needs no binding.
        if self
            .value_choice
            .is_some_and(|var| !saves_chosen_colors(verb, var) && !locks_its_reads(verb))
        {
            return unaudited("durable result inside a value choice that does not read it");
        }
        Ok(())
    }

    /// CR 608.2b,h: resolving board sets can read an announced player or
    /// the event's player before applying the ordinary battlefield predicate.
    fn resolving_board_filter(
        &self,
        filter: &Pred,
        measured: bool,
        bound: &[(u32, RefKind)],
    ) -> Result<(), KirError> {
        let rest = self.without_source_exclusion(filter)?;
        Self::audit_set_filter(
            &ZoneExpr::Battlefield,
            &rest,
            measured,
            bound,
            Controllers::Resolving(self),
        )
    }

    /// The atoms the core can evaluate for a set in this zone (CR 608.2h).
    fn audited_filter(zone: &ZoneExpr, filter: &Pred) -> Result<(), KirError> {
        Self::audit_set_filter(zone, filter, false, &[], Controllers::Plain)
    }

    /// [`Self::audited_filter`], also reading the variables enclosing
    /// `ForEach` nodes bind.
    pub(super) fn bound_filter(&self, zone: &ZoneExpr, filter: &Pred) -> Result<(), KirError> {
        Self::audit_set_filter(zone, filter, false, &self.bound, Controllers::Plain)
    }

    /// Bind `var` over a body. The one scope rule for every binder: an id
    /// already bound by an enclosing node is rejected, so no variable
    /// shadows another, while siblings may reuse an id once its scope has
    /// been popped.
    fn bind(&mut self, var: u32, kind: RefKind) -> Result<(), KirError> {
        if self.bound.iter().any(|(bound, _)| *bound == var) {
            return scope(format!("variable {var} is already bound"));
        }
        self.bound.push((var, kind));
        Ok(())
    }

    /// CR 608.2d: only a battlefield selection proves that every
    /// member of a bound pool is a permanent.
    fn chosen_permanents(&self, what: &SetExpr) -> bool {
        matches!(what, SetExpr::Pool { pool: Ref::BoundVar { id } }
            if self.permanent_choices.iter().any(|(var, ..)| var == id))
    }

    /// The variable kind supplied by the enclosing binder.
    fn bound_kind(&self, id: u32) -> Option<RefKind> {
        self.bound
            .iter()
            .rev()
            .find(|(var, _)| *var == id)
            .map(|(_, kind)| *kind)
    }

    pub(super) fn bound_player(&self, id: u32) -> bool {
        bound_player(&self.bound, id)
    }

    /// CR 109.1, 201.5: a permanent's own ability may exclude its exact
    /// source from a resolving board set ("all other creatures") as one
    /// top-level conjunct. The kernel set evaluator removes that object
    /// before reading the rest, which is audited as an ordinary set filter.
    /// A spell's source is never on the battlefield and its "other" names
    /// an antecedent, so a spell never carries the exclusion.
    /// CR 301.5, 303.4, 608.2c: a battlefield set's "attached to it",
    /// read against the one object the host names as the set is read
    /// (core `evaluated_set`). Only destruction and movement admit it;
    /// every other audit still rejects the atom.
    pub(super) fn without_attachment_host(&self, filter: &Pred) -> Pred {
        without_attachment_host(filter)
    }

    /// CR 608.2d, 400.2: a random pick takes a fixed number of objects,
    /// as many as possible, from a public set: the battlefield or the
    /// controller's graveyard. Nothing publishes which objects a pick
    /// took, so a pick from a hidden zone is rejected rather than left
    /// unpublished.
    fn audit_random_pick(
        &self,
        set: &SetExpr,
        minimum: &Amount,
        maximum: &Amount,
    ) -> Result<(), KirError> {
        match set {
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } => self.bound_filter(
                &ZoneExpr::Battlefield,
                &self.without_source_exclusion(filter)?,
            )?,
            SetExpr::Matching {
                zone: zone @ ZoneExpr::Graveyard { of },
                filter,
            } if of.is_you() => self.bound_filter(zone, filter)?,
            SetExpr::Matching {
                zone: ZoneExpr::Hand { .. } | ZoneExpr::Library { .. } | ZoneExpr::Exile,
                ..
            } => return unaudited("random pick from a hidden zone"),
            _ => return unaudited("random pick set"),
        }
        if minimum != maximum
            || !minimum
                .as_fixed()
                .is_some_and(|count| *count >= Quantity::from(1))
        {
            return unaudited("random pick needs a fixed count");
        }
        Ok(())
    }

    pub(super) fn without_source_exclusion(&self, filter: &Pred) -> Result<Pred, KirError> {
        let other = Atom::IsNot {
            object: Ref::Source,
        };
        let rest = Pred(filter.0.iter().filter(|a| **a != other).cloned().collect());
        if rest.0.len() + 1 < filter.0.len()
            || (rest.0.len() < filter.0.len() && self.env.context == Context::Spell)
        {
            return unaudited("set source exclusion");
        }
        Ok(rest)
    }

    /// `controllers` reaches only the filter's own top-level atoms: a nested
    /// extremum set or `AnyOf` alternative is audited with
    /// [`Controllers::Plain`], because the resolving frame and the evaluator
    /// supply their players only to the set they read.
    fn audit_set_filter(
        zone: &ZoneExpr,
        filter: &Pred,
        measured: bool,
        bound: &[(u32, RefKind)],
        controllers: Controllers<'_, '_, '_>,
    ) -> Result<(), KirError> {
        for atom in &filter.0 {
            match atom {
                atom if atom.unreadable_attack() => {
                    return kind("unreadable attack defender test");
                }
                // CR 110.5d, 506.3–4, 109.4: graveyard cards have no
                // permanent status, combat participation, or controller.
                Atom::Counters { .. } if *zone == ZoneExpr::Exile => battlefield_target_atom(atom, true, None)?,
                Atom::Designated {..} | Atom::Tapped | Atom::Untapped | Atom::Attacking { .. } | Atom::Unblocked | Atom::Blocking | Atom::Counters { .. }
                | Atom::Modified | Atom::ControlledBy { .. } if *zone != ZoneExpr::Battlefield => {
                    return unaudited("battlefield predicate outside the battlefield");
                }
                Atom::Type { .. }
                | Atom::NotType { .. }
                | Atom::AnyType { .. }
                | Atom::Subtype { .. }
                | Atom::NotSubtype { .. }
                | Atom::Legendary
                | Atom::NotLegendary
                | Atom::Basic
                | Atom::NotBasic
                | Atom::ManaCostX {}
                // CR 201.2: names are copiable values, read in any zone.
                | Atom::Named { .. }
                | Atom::NotNamed { .. }
                | Atom::Color { .. }
                | Atom::NotColor { .. }
                // CR 205.2a, 205.3: the chosen type is a characteristic,
                // read in any zone; `pred` proves its choice encloses it.
                | Atom::ChosenValue { .. }
                | Atom::Designated {..} | Atom::Tapped
                | Atom::Untapped
                | Atom::Attacking { .. } | Atom::Unblocked
                // CR 111.6: tokenhood is identity. Graveyard card sets
                // already exclude tokens regardless of this predicate.
                | Atom::Token
                | Atom::NotToken
                | Atom::Keyword { .. }
                | Atom::NotKeyword { .. } => {}
                Atom::ControlledBy { player } => set_controller(player, bound, controllers)?,
                Atom::OwnedBy { player } if player.is_you() => {}
                // CR 608.2c: the player an enclosing per-player step binds.
                Atom::OwnedBy {
                    player: PlayerExpr::Is { who: Ref::BoundVar { id } },
                } if bound_player(bound, *id) => {}
                Atom::Counters { .. } | Atom::Modified => battlefield_target_atom(atom, true, None)?,
                Atom::History { .. }
                    if *zone == ZoneExpr::Battlefield
                        && candidate_move(atom, CandidateRoute::Entry) =>
                {
                    candidate_move_check(atom)?;
                }
                // CR 608.2h: a battlefield set the step reads as it is
                // performed measures X or an object the site names first.
                Atom::Power { value, .. }
                | Atom::Toughness { value, .. }
                | Atom::ManaValue { value, .. } => {
                    let measured = measured && *zone == ZoneExpr::Battlefield;
                    // CR 608.2h, 701.39a: the greatest or least stat among a
                    // battlefield set, measured once before this set is read;
                    // its own set is an unmeasured battlefield read.
                    if let Some((
                        _,
                        SetExpr::Matching {
                            zone: inner @ ZoneExpr::Battlefield,
                            filter: extreme,
                        },
                        _,
                    )) = value.extremum_stat()
                        && measured
                    {
                        Self::audit_set_filter(inner, extreme, false, bound, Controllers::Plain)?;
                    } else if value.as_fixed().is_none() && !(measured && measured_value(value)) {
                        return unaudited("computed set comparison");
                    }
                }
                // CR 608.2c: "the rest" excludes what an enclosing object
                // choice took (core `pool_exclusions`), read at top level.
                Atom::IsNot {
                    object: Ref::BoundVar { id },
                } if *zone == ZoneExpr::Battlefield
                    && bound.iter().any(|(var, kind)| var == id && *kind == RefKind::Pool) => {}
                // CR 608.2c: "all other" excludes the antecedent a spell
                // names: an announced target or the trigger event's object
                // (core `kernel_set`) or an earlier step's recorded objects
                // (core `pool_exclusions`).
                Atom::IsNot {
                    object:
                        Ref::Target { .. }
                        | Ref::EventObject { .. }
                        | Ref::StepResult { role: StepRole::Objects, .. },
                } if *zone == ZoneExpr::Battlefield => {}
                Atom::AnyOf { alternatives } => {
                    if alternatives.iter().any(|alternative| {
                        alternative
                            .0
                            .iter()
                            .any(|atom| matches!(atom, Atom::IsNot { object: Ref::BoundVar { .. } }))
                    }) {
                        return unaudited("set filter atom");
                    }
                    alternatives
                        .iter()
                        .try_for_each(|alternative| {
                            Self::audit_set_filter(zone, alternative, measured, bound, Controllers::Plain)
                        })?;
                }
                Atom::Equipped | Atom::Blocking | Atom::CommanderOf { .. } | Atom::SharesValue { .. } | Atom::OwnedBy { .. } | Atom::IsNot { .. } | Atom::Is { .. }
                | Atom::AttachedTo { .. }
                | Atom::History { .. }
                | Atom::SourceChosenColor {} | Atom::SourceChosenCreatureType {} => {
                    return unaudited("set filter atom");
                }
            }
        }
        Ok(())
    }
}

impl Walk<'_, '_> {
    /// CR 122.1, 608.2c, 608.2h: a resolving "if" reads its own triggered
    /// source's counters of one admitted kind. The executor reads the live
    /// source, or the facts kept when it left or phased out from the
    /// battlefield (`retain_source_lki`), so the read is never absent.
    /// Only a top-level triggered ability functioning from the battlefield
    /// keeps those facts; a delayed or reflexive program's are optional.
    /// Unlike the trigger site ([`super::CondSite::Trigger`]), "any counter"
    /// is refused: no admitted sum over kinds exists. This arm is the
    /// resolving site's alone; choice bounds and costs still refuse it.
    fn source_counters(&self, object: &Ref, counter: Option<&CounterKind>) -> Result<(), KirError> {
        if !counter.is_some_and(CounterKind::admitted) {
            return unaudited("condition:counter_kind");
        }
        if *object != Ref::Source {
            return unaudited("condition:counter_object");
        }
        if self.env.context != Context::Triggered
            || self.env.source_zone != FunctioningZone::Battlefield
            || self.nested_trigger
        {
            return unaudited("condition:source_zone");
        }
        Ok(())
    }
}

/// CR 608.2c, 608.2h: the resolving frame's operand audits for
/// [`super::check_cond`].
impl ResolutionScope for Walk<'_, '_> {
    fn amount(&self, amount: &Amount, members: &[u32]) -> Result<(), KirError> {
        match amount {
            Amount::CountersOn { object, counter } => {
                self.source_counters(object, counter.as_ref())
            }
            _ => self.audit_control_amount(amount, members),
        }
    }

    fn membership(
        &self,
        player: &PlayerExpr,
        players: &PlayerExpr,
        negated: bool,
    ) -> Result<(), KirError> {
        fn always_present(walk: &Walk<'_, '_>, player: &PlayerExpr) -> bool {
            match player {
                PlayerExpr::Is {
                    who: Ref::Controller { .. } | Ref::BoundVar { .. },
                }
                | PlayerExpr::EachPlayer => true,
                PlayerExpr::Is {
                    who:
                        Ref::StepResult {
                            step,
                            role: StepRole::Player,
                        },
                } => {
                    walk.direct_sequence_member
                        && walk.player_group.is_none()
                        && walk
                            .steps
                            .get(*step as usize)
                            .and_then(Option::as_ref)
                            .is_some_and(|step| step.settled_group_movement)
                }
                PlayerExpr::OpponentsOf { player } => always_present(walk, player),
                // A filter can exclude its member when a read is absent.
                // Its input alone cannot prove the filtered membership.
                PlayerExpr::Where { .. } => false,
                PlayerExpr::Union { members } => members.iter().all(|p| always_present(walk, p)),
                _ => false,
            }
        }
        // CR 800.4j: a turn can continue without an active player. The
        // active-player set is then known and empty, so "not your turn"
        // is decidable. An absent target is a different read (CR 608.2b).
        let active = *player == PlayerExpr::active();
        // CR 608.2b: resolving required the sole mandatory target to be
        // legal. CR 603.2: a damage event retains the exact recipient.
        // Only a member testing its own exclusion needs these proofs.
        let member = matches!(player, PlayerExpr::Is { who: Ref::BoundVar { id } }
            if self.filter_members.last() == Some(id));
        let known_exclusion = member
            && match players {
                PlayerExpr::Is {
                    who: Ref::Target { slot: 0 },
                } => matches!(self.env.targets, [target] if !target.announcement.optional
                    && matches!(target.domain, TargetDomain::AnyPlayer | TargetDomain::OpponentPlayer)),
                PlayerExpr::Is {
                    who:
                        Ref::EventPlayer {
                            role: EventPlayerRole::DamagedPlayer | EventPlayerRole::DefendingPlayer,
                        },
                } => self.supplies_event_player(players),
                _ => false,
            };
        if negated
            && !known_exclusion
            && ((!active && !always_present(self, player)) || !always_present(self, players))
        {
            return unaudited("condition:negated_absent");
        }
        if !active {
            self.audit_evaluated_player(player)?;
        }
        self.audit_evaluated_player(players)
    }

    fn set(&self, set: &SetExpr) -> Result<(), KirError> {
        match set {
            // Audited with its producing step by the operand pass.
            SetExpr::Result { .. } => Ok(()),
            // CR 608.2c: a condition is read once, not per member, so no
            // member binds the candidate a move in its history names.
            SetExpr::Matching { filter, .. }
                if super::events::any_atom(filter, &|atom| {
                    matches!(atom, Atom::History { query, .. }
                        if matches!(query.event, HistoryEvent::Move { candidate: true, .. }))
                }) =>
            {
                scope("condition set reads no candidate history")
            }
            _ => self.audit_control_set(set),
        }
    }

    /// CR 400.7, 608.2h, 712.6a: an announced object, read as it is now or,
    /// once an earlier instruction moved it, as it last existed; the core
    /// reader reads exactly this (`engine::condition`).
    fn object(&self, object: &Ref, filter: &Pred) -> Result<(), KirError> {
        match object {
            // CR 108.4, 701.54e: the core reads the source permanent's
            // current facts, exact only for atoms that hold solely while it
            // remains on the battlefield (a designation, your control), in
            // any order. Anything else needs last-known facts (CR 608.2h).
            Ref::Source
                if self.env.source_zone == FunctioningZone::Battlefield
                    && !filter.0.is_empty()
                    && filter.0.iter().all(|atom| match atom {
                        Atom::Designated { .. } => true,
                        Atom::ControlledBy { player } => player.is_you(),
                        _ => false,
                    }) =>
            {
                Ok(())
            }
            // CR 603.12, 608.2h: condition_operands has proved the event
            // binds this object, read as it is now or as it last existed;
            // the core gives no answer for face-down or hidden facts
            // (CR 406.3a, 708.2a).
            Ref::EventObject { role }
                if public_event_object(*role) && super::condition::object_facts_pred(filter) =>
            {
                Ok(())
            }
            // CR 301.5, 303.4, 608.2h: the source permanent's host as it is now.
            Ref::AttachedTo
                if self.env.source_zone == FunctioningZone::Battlefield
                    && super::condition::object_facts_pred(filter) =>
            {
                Ok(())
            }
            Ref::Target { slot }
                if matches!(
                    self.domain(*slot)?,
                    TargetDomain::BattlefieldPermanent
                        | TargetDomain::ControlledBattlefieldPermanent
                        | TargetDomain::GraveyardCard { .. }
                        | TargetDomain::OwnGraveyardCard
                        | TargetDomain::OwnGraveyardCreatureCard
                ) && super::condition::object_facts_pred(filter) =>
            {
                Ok(())
            }
            _ => unaudited("resolving condition object"),
        }
    }

    /// CR 118.12: an earlier sibling of the innermost sequence that records
    /// its decision (`core` `kir::control`, `decide`).
    fn decision(&self, step: u32) -> Result<bool, KirError> {
        match self.decisions.get(step as usize) {
            Some(Some(guarded)) => Ok(*guarded),
            _ => scope("decision step does not precede its reader"),
        }
    }
}

/// A verb names the reviewed runtime surface it uses; each verb's module
/// names its own. The program adds any requirements that also depend on its
/// targets (`Definition::requirements`).
/// The capabilities a node derives, independent of where it resolves.
pub fn node_capabilities(node: &Node) -> BTreeSet<Capability> {
    let mut out = BTreeSet::new();
    visit_verbs(node, &mut |verb| {
        verb_desc(verb).capabilities(verb, &mut out)
    });
    if node.resolution_followup().is_some() {
        out.insert(Capability::ResolutionTriggerV1);
    }
    // CR 608.2d: a choice among public objects a player makes as the
    // instruction resolves; CR 705.1, 706.1, 608.2d: a coin flip, a die roll
    // or a random pick the match's seeded sampler settles.
    node.any_node(&mut |node| {
        if let Node::Choose {
            chooser, domain, ..
        } = node
        {
            match (chooser, domain) {
                (ChoiceBy::Decision { .. }, ChoiceDomain::Objects { set, .. })
                    if !matches!(set, SetExpr::Revealed { .. }) =>
                {
                    out.insert(Capability::ResolutionObjectChoiceV1);
                }
                (ChoiceBy::Each { .. }, _) => {
                    out.insert(Capability::ResolutionObjectChoiceV1);
                }
                (
                    ChoiceBy::Random { .. },
                    ChoiceDomain::Value {
                        kind: ValueDomain::Coin { .. },
                    },
                ) => {
                    out.insert(Capability::CoinFlipV1);
                }
                (
                    ChoiceBy::Random { .. },
                    ChoiceDomain::Value {
                        kind: ValueDomain::Die { .. },
                    },
                ) => {
                    out.insert(Capability::DiceRollV1);
                }
                (ChoiceBy::Random { .. }, ChoiceDomain::Objects { .. }) => {
                    out.insert(Capability::RandomChoiceV1);
                }
                (ChoiceBy::Vote { .. }, ChoiceDomain::Words { .. }) => {
                    out.insert(Capability::VoteV1);
                }
                _ => {}
            }
        }
        false
    });
    if node.uses_continuation() {
        out.insert(Capability::KernelControlV1);
    }
    out
}

/// Calls `visit` for every verb of a node, in written order.
pub fn visit_verbs<'a>(node: &'a Node, visit: &mut impl FnMut(&'a Verb)) {
    visit_verbs_in(node, false, visit);
}

fn visit_verbs_in<'a>(node: &'a Node, enter_triggers: bool, visit: &mut impl FnMut(&'a Verb)) {
    match node {
        Node::Do(verb) => visit(verb),
        Node::Seq(nodes) => nodes
            .iter()
            .for_each(|node| visit_verbs_in(node, enter_triggers, visit)),
        Node::If {
            then, otherwise, ..
        } => {
            visit_verbs_in(then, enter_triggers, visit);
            if let Some(otherwise) = otherwise {
                visit_verbs_in(otherwise, enter_triggers, visit);
            }
        }
        Node::Optional { node, .. } | Node::UnlessPays { node, .. } | Node::IfPays { node, .. } => {
            visit_verbs_in(node, enter_triggers, visit)
        }
        Node::Choose {
            domain: ChoiceDomain::Instructions { options },
            body,
            ..
        } => {
            for option in options {
                visit_verbs_in(option, enter_triggers, visit);
            }
            visit_verbs_in(body, enter_triggers, visit)
        }
        Node::BindObjects { body, .. }
        | Node::ForEach { body, .. }
        | Node::Choose { body, .. }
        | Node::Perform { body, .. }
        | Node::Inspect { body, .. }
        | Node::Repeat { body, .. } => visit_verbs_in(body, enter_triggers, visit),
        Node::Delayed { program, .. } | Node::Reflexive { program, .. } if enter_triggers => {
            for Instruction::Kernel { node, .. } in &program.instructions {
                visit_verbs_in(node, enter_triggers, visit);
            }
        }
        Node::Delayed { .. } | Node::Reflexive { .. } => {}
    }
}

fn event_supplies(event: &TriggerCondition, role: EventPlayerRole) -> bool {
    event.pattern().supplies_player(role)
}

/// Whether `verb` is a continuous effect one of whose changes sets the
/// colors bound to `var`.
fn saves_chosen_colors(verb: &Verb, var: u32) -> bool {
    matches!(verb, Verb::Continuous { changes, .. } if changes.iter().any(|change| matches!(
        change,
        Change::Colors { colors: ColorsValue::Chosen { var: read }, .. }
        | Change::ColorProtection { colors: ColorsValue::Chosen { var: read } } if *read == var
    )))
}

/// CR 611.2c: whether `verb` is a continuous effect that locks its affected
/// set as it begins (core `nested_continuous_kind`) and whose every change
/// is fixed, so nothing it reads later depends on an enclosing choice.
fn locks_its_reads(verb: &Verb) -> bool {
    let fixed = |amount: &Amount| amount.as_fixed().is_some();
    matches!(verb, Verb::Continuous { what: SetExpr::Matching { .. } | SetExpr::Targets { .. } | SetExpr::Pool { .. }, changes, .. }
    if changes.iter().all(|change| match change {
        Change::PowerToughness { power, toughness } => fixed(power) && fixed(toughness),
        Change::SetPowerToughness { power, toughness } => {
            power.iter().chain(toughness).all(fixed)
        }
        Change::Colors { colors, .. } | Change::ColorProtection { colors } => {
            matches!(colors, ColorsValue::Listed { .. })
        }
        Change::AddKeywords { .. }
        | Change::RemoveKeywords { .. }
        | Change::ForbidKeywords { .. }
        | Change::RemoveAllAbilities { .. }
        | Change::AddSupertype { .. } | Change::AddTypes { .. }
        | Change::Subtypes { .. }
        | Change::SetCardTypes { .. }
        | Change::RemoveCardTypes { .. }
        | Change::AllCreatureTypes => true,
        _ => false,
    }))
}

/// Which players a set filter's `ControlledBy` may name beyond you, your
/// opponents and a bound player.
#[derive(Clone, Copy)]
enum Controllers<'w, 'a, 'e> {
    Plain,
    /// A resolving board set (CR 608.2b,h).
    Resolving(&'w Walk<'a, 'e>),
    /// A set the evaluator reads (`evaluated_singleton`).
    Evaluated,
}

/// The one rule for a set filter's `ControlledBy` (CR 109.5): you or your
/// opponents; a player an enclosing choice for each player binds
/// (CR 101.4); on a resolving board set, the event's player or an
/// announced player target (CR 608.2b,h); on an evaluated set, any player
/// expression that denotes one player when read.
fn set_controller(
    player: &PlayerExpr,
    bound: &[(u32, RefKind)],
    controllers: Controllers<'_, '_, '_>,
) -> Result<(), KirError> {
    let admitted = player.is_you()
        || player.is_opponents_of_you()
        || matches!(player, PlayerExpr::Is { who: Ref::BoundVar { id } } if bound_player(bound, *id))
        || match controllers {
            Controllers::Plain => false,
            Controllers::Resolving(walk) => {
                walk.supplies_event_player(player)
                    || matches!(
                        walk.player_target(player),
                        Ok(Some(TargetDomain::AnyPlayer | TargetDomain::OpponentPlayer))
                    )
            }
            Controllers::Evaluated => Walk::evaluated_singleton(player),
        };
    if admitted {
        Ok(())
    } else {
        unaudited("set controller")
    }
}

/// Whether `id` is a player variable in `bound`, innermost binding first.
fn bound_player(bound: &[(u32, RefKind)], id: u32) -> bool {
    bound
        .iter()
        .rev()
        .find(|(var, _)| *var == id)
        .is_some_and(|(_, kind)| *kind == RefKind::Player)
}

/// A predicate without its top-level attachment hosts, which
/// [`Walk::set`] checks name one object.
fn without_attachment_host(filter: &Pred) -> Pred {
    Pred(
        filter
            .0
            .iter()
            .filter(|atom| !matches!(atom, Atom::AttachedTo { .. }))
            .cloned()
            .collect(),
    )
}
