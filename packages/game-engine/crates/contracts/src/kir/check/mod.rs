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
mod draw;
mod evaluated;
mod keyword_actions;
mod library;
mod life;
mod mana;
mod modify;
mod move_zone;
mod movement;
mod sacrifice;
mod tap;
mod tokens;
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
    /// CR 601.2b/h, 602.2b: the invocation has one checked chosen
    /// counter removal that records the amount paid.
    pub chosen_counter_removal: bool,
    /// CR 107.3: the object has {X} in its cost.
    pub announced_x: bool,
    /// CR 113.10a, 201.5a: the program is an activated ability a static
    /// grants in quotes, so `Ref::Grantor` names the granting object.
    pub granted: bool,
    /// CR 506.1, 500.2: the program runs only inside a combat phase: its
    /// trigger event or activation window says so
    /// ([`crate::kir::EventPattern::only_in_combat`],
    /// [`crate::ActivationWindow::only_in_combat`]).
    pub in_combat: bool,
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

/// `nested` is `Some(capture)` for a delayed or reflexive program's body.
fn check_with_capture(
    node: &Node,
    env: &Env<'_>,
    nested: Option<bool>,
) -> Result<DerivedRequirements, KirError> {
    let mut walk = Walk::new(env);
    walk.capture = nested == Some(true);
    walk.nested_trigger = nested.is_some();
    walk.node(node, false)?;
    if node.uses_continuation() {
        walk.out.capabilities.insert(Capability::KernelControlV1);
        walk.out.tiers = Tiers::EXECUTES;
    }
    Ok(walk.out)
}

pub(super) fn audit_target_predicate(filter: &Pred, graveyard: bool) -> Result<(), KirError> {
    if filter.0.is_empty() {
        return unaudited("empty target predicate");
    }
    if graveyard {
        for atom in &filter.0 {
            if !mana_value_at_most_announced_x(atom) {
                Walk::library_card_filter(&Pred(vec![atom.clone()]))?;
            }
        }
        return Ok(());
    }
    filter
        .0
        .iter()
        .try_for_each(|atom| battlefield_target_atom(atom, true))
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

/// CR 601.2c, 608.2b: a battlefield target's characteristic, status and
/// keyword terms, evaluated on the permanent's current derived facts at
/// announcement and again at resolution (CR 110.5, 506.4, 509.1g,
/// 613.1d-f). Stat bounds are fixed. "Another" (`IsNot` the source) is a
/// top-level conjunct; controller terms use the target domain instead.
fn battlefield_target_atom(atom: &Atom, top: bool) -> Result<(), KirError> {
    match atom {
        Atom::Type { .. }
        | Atom::NotType { .. }
        | Atom::AnyType { .. }
        | Atom::Subtype { .. }
        | Atom::NotSubtype { .. }
        | Atom::Legendary
        | Atom::NotLegendary
        | Atom::Basic
        | Atom::NotBasic
        // CR 201.2, 708.2a: names, read on the permanent's copiable values.
        | Atom::Named { .. }
        | Atom::NotNamed { .. }
        | Atom::Color { .. }
        | Atom::NotColor { .. }
        | Atom::Tapped
        | Atom::Untapped
        | Atom::Attacking
        | Atom::Blocking
        | Atom::Token
        | Atom::NotToken => Ok(()),
        Atom::Keyword { keyword } | Atom::NotKeyword { keyword }
            if target_filter_keyword(*keyword) =>
        {
            Ok(())
        }
        Atom::Power { value, .. }
        | Atom::Toughness { value, .. }
        | Atom::ManaValue { value, .. }
            if value.as_fixed().is_some() =>
        {
            Ok(())
        }
        Atom::IsNot {
            object: Ref::Source,
        } if top => Ok(()),
        Atom::Counters { counter, value, .. }
            if !value.is_negative() && counter.as_ref().is_none_or(CounterKind::admitted) =>
        {
            Ok(())
        }
        Atom::History { query, value, .. }
            if !value.is_negative()
                && matches!(
                    query.event,
                    HistoryEvent::CombatDeclaration {
                        candidate: true,
                        ..
                    }
                ) =>
        {
            query.check_at(super::HistoryReader::Candidate)
        }
        Atom::AnyOf { alternatives }
            if alternatives.len() >= 2 && alternatives.iter().all(|a| !a.0.is_empty()) =>
        {
            alternatives
                .iter()
                .flat_map(|alternative| &alternative.0)
                .try_for_each(|atom| battlefield_target_atom(atom, false))
        }
        _ => unaudited("battlefield target predicate atom"),
    }
}

/// Characteristics available to both live and preserved chosen-cost readers.
/// Battlefield costs can also read token identity; discard and exile take cards.
pub fn cost_characteristic_predicate(filter: &Pred, battlefield: bool) -> bool {
    filter.0.iter().all(|atom| match atom {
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
        // No cost reads a name; a chosen-cost reader would need the hidden
        // card's names, so the card audit's admission does not carry over.
        Atom::Named { .. } | Atom::NotNamed { .. } => false,
        // The card audit already admits exactly the printed characteristic
        // reads, including fixed comparisons, at a hidden-card site.
        _ => Walk::library_card_atom(atom).is_ok(),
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
    Walk::amount(&mut walk, amount).is_ok()
        && walk.reads.iter().eq([&Ref::BoundVar { id: var }])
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
        Amount::Greatest { set, .. } | Amount::Total { set, .. } | Amount::Distinct { set, .. } => {
            hidden(set, false)
        }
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
        granted: false,
        context: Context::Spell,
        source_zone: FunctioningZone::Stack,
        targets: &[],
        event: None,
        announced_x: false,
        single_cost_object: false,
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

/// CR 603.12: a paid reflexive trigger is its own ability, whose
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
    /// CR 603.7c: the enclosing delayed ability supplies a captured result.
    capture: bool,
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
    bound_reads: BTreeSet<u32>,
    /// When scanning, every reference read ([`member_amount`]).
    reads: BTreeSet<Ref>,
    /// When scanning a part amount, the reads that can be absent
    /// ([`Walk::part_reads`]).
    absent_reads: Option<BTreeSet<AbsentRead>>,
    /// Player binder of the current action-wise sequence.
    player_group: Option<u32>,
    /// Variables of enclosing object `Choose` nodes over the battlefield,
    /// with the set each binds from, so a token copy's original is proved a
    /// permanent (CR 111.1, 707.2; [`tokens::copy_original`]).
    permanent_choices: Vec<(u32, SetExpr)>,
    /// CR 608.2d: object choices taken from the controller's graveyard,
    /// whose cards may be put onto the battlefield.
    graveyard_pools: Vec<u32>,
    /// Variables of enclosing object `Choose` nodes with fixed bounds of
    /// one: each names at most one object (CR 608.2d).
    single_choices: Vec<u32>,
    /// Inspected variables whose cards are the controller's own library
    /// cards: an inspection of their library's top, or a choice among one.
    /// The controller is then the owner who orders them (CR 401.4).
    own_library: Vec<u32>,
    player_filter: bool,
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
    signature: &'static VerbSignature,
    result_zone: Option<ResultZone>,
    singleton_move: bool,
    /// The step takes at most one permanent off the battlefield, one
    /// player's sacrifice of one (CR 701.21a), so a later read of it is of
    /// an object that left the zone it was expected in (CR 608.2h).
    single_departure: bool,
    /// Even an empty mandatory discard or sacrifice round settles its
    /// player projection. A guarded leaf can skip the round altogether.
    settled_group_movement: bool,
    /// CR 603.12: whether "When you do" may read this step, and whether
    /// it is then a move ([`signatures::performed_producer`]).
    performed: Result<bool, signatures::PerformedRejection>,
}

impl StepProducer {
    fn of(node: &Node) -> Option<Self> {
        let (verb, _) = signatures::step_producer_verb(node)?;
        let signature = signatures::producer_signature(verb)?;
        let result_zone = match verb {
            Verb::Move {
                to: Destination::Exile,
                ..
            }
            | Verb::ExileLibraryTop { .. } => Some(ResultZone::Exile),
            // CR 707.12: a card copy is made in its card's zone; the checker
            // admits only exiled cards.
            Verb::CopyCard { .. } => Some(ResultZone::Exile),
            // CR 111.1: a token is created on the battlefield.
            Verb::Move {
                to: Destination::Battlefield { .. },
                ..
            }
            | Verb::CreateTokens { .. } => Some(ResultZone::Battlefield),
            _ => None,
        };
        Some(Self {
            signature,
            result_zone,
            singleton_move: matches!(
                verb,
                Verb::Move {
                    what: SetExpr::One { .. },
                    ..
                }
            ),
            single_departure: match verb {
                Verb::Sacrifice { player, count, .. } => {
                    !player.is_group()
                        && count
                            .as_ref()
                            .is_some_and(|count| count.as_fixed() == Some(&Quantity::from(1)))
                }
                _ => false,
            },
            settled_group_movement: node.verb().and_then(group_movement_player).is_some(),
            performed: signatures::performed_producer(node)
                .map(|verb| matches!(verb, Verb::Move { .. })),
        })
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
        Entered | Died | DealtDamage | Damaged | CastSpell | ManaProducer | Attacked
        | CombatCounterpart | Sacrificed | LeftBattlefield | ZoneChangeSuccessor => true,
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
            capture: false,
            nested_trigger: false,
            event_subject: None,
            event_reads: None,
            bound: vec![],
            bound_reads: BTreeSet::new(),
            reads: BTreeSet::new(),
            absent_reads: None,
            player_group: None,
            permanent_choices: vec![],
            graveyard_pools: vec![],
            single_choices: vec![],
            own_library: vec![],
            player_filter: false,
            steps: Vec::new(),
            decisions: Vec::new(),
            direct_sequence_member: false,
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
            capture: false,
            nested_trigger: false,
            event_subject,
            event_reads: None,
            bound: vec![],
            bound_reads: BTreeSet::new(),
            reads: BTreeSet::new(),
            absent_reads: None,
            player_group: None,
            permanent_choices: vec![],
            graveyard_pools: vec![],
            single_choices: vec![],
            own_library: vec![],
            player_filter: false,
            steps: Vec::new(),
            decisions: Vec::new(),
            direct_sequence_member: false,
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

    fn audit_resolved_move(&self, rule: &ReplacementRule, until: &Until) -> Result<u32, KirError> {
        if self.env.context != Context::Spell || *until != Until::EndOfTurn {
            return unaudited("resolving move replacement context or duration");
        }
        let Some(slot) = rule.battlefield_exile_target() else {
            return unaudited("resolving move replacement scope or destination");
        };
        let [target] = self.env.targets else {
            return unaudited("resolving move replacement needs one permanent target");
        };
        if target.slot != slot
            || target.announcement.optional
            || !matches!(
                target.domain,
                TargetDomain::BattlefieldPermanent | TargetDomain::ControlledBattlefieldPermanent
            )
        {
            return unaudited("resolving move replacement needs one required permanent target");
        }
        Ok(slot)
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
            // Read only through `Amount::is_recipient_signed_stat`.
            Ref::Recipient => return scope("recipient outside a P/T change's own delta"),
            Ref::ActivePlayer => RefKind::Player,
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
                let Some(Some(producer)) = self.steps.get(*step as usize) else {
                    return scope(format!("step {step} has no dominating projection"));
                };
                if !self.direct_sequence_member || !producer.signature.projections.contains(role) {
                    return scope(format!("step {step} does not supply {role:?} here"));
                }
                if self.player_group.is_some()
                    && !(*role == StepRole::Amount
                        && producer.signature.verb == EvaluatedVerb::Discard)
                {
                    return scope("a player member reads only its own settled discard amount");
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

    /// CR 201.5, 112.1: the source in a spell's stack operand names
    /// that invocation. Other source references remain ordinary objects.
    fn stack_operand_domain(&self, what: &Ref) -> Result<Option<TargetDomain>, KirError> {
        Ok(match what {
            Ref::Source if self.env.context == Context::Spell => Some(TargetDomain::stack_spells()),
            Ref::Target { slot } => match self.domain(*slot)? {
                domain @ TargetDomain::Stack { .. } => Some(domain.clone()),
                _ => None,
            },
            Ref::EventStackObject if self.cast_stack_event() => Some(TargetDomain::stack_spells()),
            Ref::EventStackObject if self.targeting_event() => Some(TargetDomain::Stack {
                classes: vec![
                    crate::StackTargetClass::Spell,
                    crate::StackTargetClass::ActivatedAbility,
                    crate::StackTargetClass::TriggeredAbility,
                ],
                predicate: None,
                target_count: None,
            }),
            _ => None,
        })
    }

    fn stack_operand(&mut self, what: &Ref) -> Result<(), KirError> {
        if *what == Ref::Source && self.env.context == Context::Spell {
            return Ok(());
        }
        self.expect(what, &[RefKind::StackObject], "stack object")
            .map(drop)
    }

    fn player(&mut self, player: &PlayerExpr) -> Result<(), KirError> {
        match player {
            PlayerExpr::Is { who } => self
                .expect(who, &[RefKind::Player, RefKind::Players], "player")
                .map(drop),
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
                let outer_filter = std::mem::replace(&mut self.player_filter, true);
                let result = self.condition(condition);
                self.player_filter = outer_filter;
                self.bound.pop();
                result
            }
        }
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
                Atom::Type { .. }
                | Atom::NotType { .. }
                | Atom::Legendary
                | Atom::NotLegendary
                | Atom::Basic
                | Atom::NotBasic
                | Atom::Named { .. }
                | Atom::NotNamed { .. }
                | Atom::Color { .. }
                | Atom::NotColor { .. }
                | Atom::Tapped
                | Atom::Untapped
                | Atom::Attacking
                | Atom::Blocking
                | Atom::Token
                | Atom::NotToken
                | Atom::Keyword { .. }
                | Atom::NotKeyword { .. }
                | Atom::Counters { .. } => {}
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
                Atom::CommanderOf { .. } | Atom::SharesCreatureTypeWith { .. } => {
                    return unaudited("commander designation outside a trigger predicate");
                }
                Atom::SourceChosenColor {} | Atom::SourceChosenCreatureType {} => {
                    return unaudited("linked static choice in resolving set");
                }
                // CR 608.2c-d: a value chosen by an enclosing choice.
                Atom::ChosenValue { var } => {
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
            SetExpr::Captured {} if self.capture || self.scan => Ok(()),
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
                Self::library_card_filter(filter)
            }
            SetExpr::Result {
                step,
                filter,
                destination,
            } => {
                self.expect(
                    &Ref::StepResult {
                        step: *step,
                        role: StepRole::Objects,
                    },
                    &[RefKind::Pool],
                    "result",
                )?;
                if !self.scan
                    && !self
                        .steps
                        .get(*step as usize)
                        .and_then(Option::as_ref)
                        .is_some_and(|producer| {
                            producer.signature.object_result_read
                                == ObjectUse::ReadCurrentOrLastKnown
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
                // last-known controller, which the filter may test.
                let battlefield = self
                    .steps
                    .get(*step as usize)
                    .and_then(Option::as_ref)
                    .is_some_and(|producer| {
                        matches!(
                            producer.signature.verb,
                            EvaluatedVerb::Destroy | EvaluatedVerb::Sacrifice
                        )
                    });
                let printed = filter
                    .0
                    .iter()
                    .filter(|atom| {
                        !matches!(atom, Atom::ControlledBy { player }
                            if battlefield && Self::evaluated_singleton(player))
                    })
                    .cloned()
                    .collect();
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
        match amount {
            Amount::Fixed { .. } => Ok(()),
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
            // CR 608.2h, 701.21a: the one permanent an earlier step of the
            // sequence sacrificed is measured from its current information
            // while it is where it was expected, else its last-known
            // information.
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
                        .is_some_and(|producer| producer.single_departure)
                {
                    return scope(format!("step {step} records no single departed object"));
                }
                Ok(())
            }
            Amount::StatOf { object, .. } | Amount::CountersOn { object, .. } => self
                .expect(object, &[RefKind::Object], "measured object")
                .map(drop),
            Amount::Greatest { set, .. } => self.set(set),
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
            // Card and land types, other zones, pools, bound and step
            // objects have no reader here; a pool or a bound object can hold
            // a card no other seat sees.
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
            Amount::Total { .. } => kind("total outside a cost change or trigger predicate"),
            Amount::UpkeepsInControl { .. } => kind("control history outside a trigger predicate"),
        }
    }

    fn damage_to(&mut self, to: &DamageTo) -> Result<(), KirError> {
        match to {
            DamageTo::Ref { who } => self
                .expect(
                    who,
                    &[RefKind::Object, RefKind::Player, RefKind::Entity],
                    "damage recipient",
                )
                .map(drop),
            // CR 120.1: one player is one recipient, written as a reference
            // for damage and prevention alike. A one-member player set would
            // be a second form of it with another capability and tier.
            DamageTo::Players {
                players: PlayerExpr::Is { .. },
            } => kind("one damaged player as a player set"),
            DamageTo::Players { players } => self.player(players),
            DamageTo::Objects { set } => self.set(set),
        }
    }

    /// CR 115.3, 120.2: each hit names at least one recipient part, and at
    /// most one part of each kind; same-kind parts fold into one union.
    fn damage_hits(&mut self, hits: &[DamageHit]) -> Result<(), KirError> {
        if hits.is_empty() {
            return kind("empty damage hits");
        }
        for hit in hits {
            if hit.to.is_empty() {
                return kind("empty damage recipients");
            }
            let count =
                |want: fn(&DamageTo) -> bool| hit.to.iter().filter(|part| want(part)).count();
            if count(|part| matches!(part, DamageTo::Objects { .. })) > 1
                || count(|part| matches!(part, DamageTo::Players { .. })) > 1
                || count(|part| matches!(part, DamageTo::Ref { .. })) > 1
            {
                return kind("same-kind damage recipient parts");
            }
            hit.to.iter().try_for_each(|part| self.damage_to(part))?;
            self.amount(&hit.amount)?;
        }
        self.part_reads(&hits.iter().map(|hit| &hit.amount).collect::<Vec<_>>())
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

    fn destination(&mut self, to: &Destination) -> Result<(), KirError> {
        match to {
            Destination::Battlefield {
                controller,
                counters,
                ..
            } => {
                self.player(controller)?;
                counters
                    .iter()
                    .try_for_each(|entry| self.amount(&entry.amount))
            }
            Destination::Exile
            | Destination::ExileUntilSourceLeaves
            | Destination::ExileLinkedToSource
            | Destination::OwnerHand
            | Destination::OwnerLibraryTop
            | Destination::OwnerLibraryBottom
            | Destination::OwnerLibraryBottomRandom
            | Destination::OwnerLibraryShuffled
            | Destination::OneTappedRestOwnerHand
            | Destination::OwnerGraveyard
            | Destination::BattlefieldWithEffects { .. } => Ok(()),
        }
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
                zone: ZoneExpr::Battlefield,
                filter,
            } => self.bound_filter(
                &ZoneExpr::Battlefield,
                &self.without_source_exclusion(filter)?,
            ),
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
            Amount::Fixed { .. } | Amount::History { .. } => Ok(()),
            Amount::Var {
                of: Ref::AnnouncedX,
            } => Ok(()),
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
            // CR 122.1, 800.4a: a player's counters; one who has left has
            // none, so no last-known read is needed.
            Amount::PlayerCounters { player, .. } if player.is_you() || member(player) => Ok(()),
            // CR 208.1, 608.2h: the source's stat, read from its current
            // information or, once it has left, the last-known facts its
            // stack entry saved; a negative value reads as zero (CR 107.1b).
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
            | HistoryEvent::CreateToken {} => {}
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
                HistoryPlayer::Any | HistoryPlayer::CandidateController => {}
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
            if matches!(
                query.event,
                HistoryEvent::CombatDeclaration {
                    candidate: true,
                    ..
                }
            ) {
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
        match query.window {
            HistoryWindow::EventPrefix
                if !self
                    .env
                    .event
                    .is_some_and(|event| matches!(event.pattern(), EventPattern::Cast { .. })) =>
            {
                scope("history prefix requires a cast event")
            }
            HistoryWindow::CommittedCast if self.env.context != Context::Spell => {
                scope("committed cast history requires a spell invocation")
            }
            HistoryWindow::CastInProgress | HistoryWindow::Game => {
                scope("history window outside resolution")
            }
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
            // CR 725.3: "you" or a domain; [`super::check_cond`] admits the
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

    fn delayed(&mut self, event: &DelayedEvent) -> Result<(), KirError> {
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
            return Ok(());
        }
        if event.this_turn {
            return unaudited("delayed trigger duration");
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
        self.player(active)
    }

    /// Scope and type of every operand of a verb. Total over [`Verb`].
    fn operands(&mut self, verb: &Verb) -> Result<(), KirError> {
        match verb {
            Verb::CopyStackObject {
                what,
                copier,
                count,
                ..
            } => {
                self.stack_operand(what)?;
                self.control_player(copier, true)?;
                self.amount(count)
            }
            Verb::RetargetStackObject { what, .. } => self.stack_operand(what),
            Verb::SetDesignation { holder, .. } => self.player(holder),
            Verb::ReturnFromLinkedExile => Ok(()),
            Verb::Discard {
                player,
                amount,
                random,
                what,
            } => {
                self.player(player)?;
                if let Some(amount) = amount {
                    self.amount(amount)?;
                }
                let Some(what) = what else {
                    return Ok(());
                };
                // CR 701.9a-b: named cards are discarded without a count or
                // a random selection; a choice among them is its own node.
                if *random {
                    return kind("discard of named cards is not random");
                }
                if amount.is_some() {
                    return kind("discard of named cards takes no count");
                }
                self.set(what)
            }
            // CR 701.57a, 702.85a: the found cards are counted.
            Verb::ExileLibraryTop {
                player,
                amount,
                until: Some(until),
            } => {
                self.player(player)?;
                self.amount(amount)?;
                if until.is_empty() || amount.as_fixed() != Some(&Quantity::from(1)) {
                    return unaudited("library exile until");
                }
                self.pred(until)
            }
            Verb::Draw { player, amount }
            | Verb::GainLife { player, amount }
            | Verb::GiveCounters { player, amount, .. }
            | Verb::LoseLife { player, amount }
            | Verb::Mill { player, amount }
            | Verb::ExileLibraryTop {
                player,
                amount,
                until: None,
            }
            | Verb::PartitionLibraryTop { player, amount, .. } => {
                self.player(player)?;
                self.amount(amount)
            }
            // CR 104.2b: a game has one winner, so "wins the game" names one player.
            Verb::GameResult {
                player,
                result: PlayerResult::Wins,
            } => self.single_player(player),
            Verb::GameResult { player, .. } => self.player(player),
            Verb::AddPhases { .. } => Ok(()),
            Verb::Fight { first, second } => {
                self.expect(first, &[RefKind::Object], "first fighter")?;
                self.expect(second, &[RefKind::Object], "second fighter")
                    .map(|_| ())
            }
            Verb::Damage { source, hits } => {
                // CR 120.1: a spell can deal damage as its own source. This
                // attribution does not select the spell as a permanent.
                if *source != Ref::Source {
                    self.expect(source, &[RefKind::Object], "damage source")?;
                }
                self.damage_hits(hits)
            }
            Verb::Destroy { what, .. }
            | Verb::Tap { what }
            | Verb::Untap { what }
            | Verb::PhaseOut { what }
            | Verb::GrantPlay { what, .. }
            | Verb::Play { what, .. } => self.set(what),
            Verb::CopyCard { what, count } => {
                self.set(what)?;
                self.amount(count)
            }
            Verb::InstallReplacement {
                rule: ReplacementRule::Destruction { what },
                ..
            } => self.set(what),
            Verb::InstallReplacement {
                rule: rule @ ReplacementRule::Move { .. },
                until,
            } => {
                let slot = self.audit_resolved_move(rule, until)?;
                self.expect(
                    &Ref::Target { slot },
                    &[RefKind::Object],
                    "move replacement target",
                )
                .map(drop)
            }
            // CR 608.2n, 701.24c: this is the resolving spell itself, rather
            // than a reference to one of the ordinary object domains.
            Verb::Move {
                what: SetExpr::One {
                    object: Ref::Source,
                },
                to: Destination::OwnerLibraryShuffled | Destination::Exile,
            } if self.env.context == Context::Spell => Ok(()),
            Verb::Move {
                what:
                    SetExpr::One {
                        object:
                            object @ Ref::EventObject {
                                role: EventObjectRole::ZoneChangeSuccessor,
                            },
                    },
                to,
            } => {
                if self.scan {
                    self.reference(object)?;
                } else if self.env.context != Context::Triggered
                    || !self.env.event.is_some_and(|event| {
                        event
                            .pattern()
                            .supplies_object(EventObjectRole::ZoneChangeSuccessor)
                    })
                {
                    return scope("move has no zone-change event successor");
                }
                self.destination(to)
            }
            Verb::Move {
                what:
                    SetExpr::One {
                        object: object @ Ref::Target { .. },
                    },
                to: Destination::OwnerHand,
            } => self
                .expect(
                    object,
                    &[
                        RefKind::Object,
                        RefKind::StackObject,
                        RefKind::StackOrBattlefield,
                        RefKind::Entity,
                    ],
                    "owner-hand move target",
                )
                .map(drop),
            Verb::Move { what, to } => {
                self.set(what)?;
                self.destination(to)
            }
            Verb::RemoveCounters { from, amount, .. } => {
                if *amount <= Quantity::zero() {
                    return kind("counter removal amount must be positive");
                }
                self.expect(from, &[RefKind::Object], "counter removal target")
                    .map(|_| ())
            }
            Verb::AddExistingCounters {
                on,
                players,
                amount,
            } => {
                self.set(on)?;
                self.player(players)?;
                self.amount(amount)
            }
            // CR 122.6, 608.2c: each clause is one part; a repeated
            // (recipients, kind) pair is one clause written twice.
            Verb::PutCounters { parts } => {
                if parts.is_empty() {
                    return kind("empty counter parts");
                }
                for (
                    index,
                    CounterPart {
                        on,
                        counter,
                        amount,
                    },
                ) in parts.iter().enumerate()
                {
                    if matches!(counter, CounterKind::Named { name } if name.is_empty()) {
                        return kind("empty counter name");
                    }
                    if parts[..index]
                        .iter()
                        .any(|earlier| earlier.on == *on && earlier.counter == *counter)
                    {
                        return kind("repeated counter part");
                    }
                    self.set(on)?;
                    self.amount(amount)?;
                }
                self.part_reads(&parts.iter().map(|part| &part.amount).collect::<Vec<_>>())
            }
            Verb::CreateTokens {
                controller,
                count,
                token,
                ..
            } => {
                match token {
                    TokenSpec::Creature { spec } => spec.validate().map_err(KirError::Type)?,
                    TokenSpec::Copy { original } => {
                        self.expect(original, &[RefKind::Object, RefKind::Pool], "copy original")?;
                    }
                    TokenSpec::Predefined { .. } => {}
                }
                self.player(controller)?;
                self.amount(count)
            }
            Verb::Sacrifice {
                player,
                count,
                what,
                ..
            } => {
                self.player(player)?;
                if let Some(count) = count {
                    self.amount(count)?;
                }
                // CR 701.21a: "sacrifice it" names one permanent, which a
                // spell's own source never is.
                if let SetExpr::One { object } = what {
                    return self
                        .expect(object, &[RefKind::Object], "sacrificed object")
                        .map(|_| ());
                }
                self.set(what)
            }
            Verb::AdditionalLandPlays { player, amount } => {
                self.player(player)?;
                self.amount(amount)
            }
            Verb::AddMana {
                player, production, ..
            } => {
                self.player(player)?;
                if let crate::ManaProduction::Repeated { count, .. } = production {
                    self.amount(count)?;
                }
                Ok(())
            }
            Verb::Search { player, search } => {
                self.player(player)?;
                self.pred(&search.filter)?;
                self.amount(&search.maximum)?;
                self.destination(&search.to)
            }
            Verb::Counter { what } => self.stack_operand(what),
            Verb::Attach { what, to } => {
                self.expect(what, &[RefKind::Object], "attachment")?;
                self.expect(to, &[RefKind::Object, RefKind::Pool], "attachment host")
                    .map(drop)
            }
            Verb::InstallReplacement {
                rule: ReplacementRule::Damage { prevention },
                ..
            } => {
                if let Some(to) = &prevention.to {
                    self.damage_to(to)?;
                }
                match &prevention.by {
                    Some(PreventionSources::One { object }) => self
                        .expect(object, &[RefKind::Object], "prevented damage source")
                        .map(drop),
                    Some(PreventionSources::Matching { .. }) | None => Ok(()),
                }
            }
            Verb::InstallRule { rule, .. } => match rule {
                InstallableRule::Player(PlayerRestriction { player, action }) => {
                    if !action.admitted() {
                        return unaudited(match action {
                            PlayerAction::Activate { .. } => "player_restriction:activate:sources",
                            _ => "player_restriction:cast:spell_filter",
                        });
                    }
                    self.player(player)
                }
                InstallableRule::DamageCantBePrevented { .. } => Ok(()),
                InstallableRule::Activation(ActivationProhibition { affects, .. }) => self
                    .expect(affects, &[RefKind::Object], "activation-banned permanent")
                    .map(drop),
                InstallableRule::UntapSkip { affects, .. } => self
                    .expect(affects, &[RefKind::Object], "untap-skipped permanent")
                    .map(drop),
                InstallableRule::SpellRule(rule) => self.player(&rule.caster),
            },
            Verb::RestrictCombat { affects, .. } => match affects {
                CombatProhibitionScope::Target {
                    target: SetExpr::One { object },
                } => self
                    .expect(object, &[RefKind::Object], "restricted creature")
                    .map(drop),
                CombatProhibitionScope::Target {
                    target: set @ SetExpr::Targets { .. },
                } => self.set(set),
                CombatProhibitionScope::Target { .. } => unaudited("restricted creature set"),
                // Its filter binds only "you" (`audit_combat_prohibition`).
                CombatProhibitionScope::Matching { .. } => Ok(()),
            },
            Verb::Continuous { what, changes, .. } => {
                // CR 109.2b: a change can name a spell or permanent; the
                // audit admits which changes may reach the stack.
                if let SetExpr::One {
                    object: object @ Ref::Target { .. },
                } = what
                {
                    self.expect(
                        object,
                        &[
                            RefKind::Object,
                            RefKind::StackObject,
                            RefKind::StackOrBattlefield,
                        ],
                        "object",
                    )?;
                } else {
                    self.set(what)?;
                }
                if changes.is_empty() {
                    return kind("empty continuous effect");
                }
                // CR 707.2, 613.2a: a copy effect makes one object a copy of
                // one permanent, and no other change shares its effect.
                if changes.iter().any(|c| matches!(c, Change::Copy { .. })) {
                    let (SetExpr::One { object }, [_]) = (what, changes.as_slice()) else {
                        return kind("copy effect shape");
                    };
                    self.expect(object, &[RefKind::Object], "copy recipient")?;
                }
                for change in changes {
                    self.resolving_change(change)?;
                }
                Ok(())
            }
            Verb::ChangeFace { what, .. } => {
                self.expect(what, &[RefKind::Object], "object").map(drop)
            }
            Verb::Shuffle { player } => self.player(player),
        }
    }

    /// The operands of one change of a resolving continuous effect.
    fn resolving_change(&mut self, change: &Change) -> Result<(), KirError> {
        match change {
            Change::PowerToughness { power, toughness } => {
                for (delta, axis) in [(power, Stat::Power), (toughness, Stat::Toughness)] {
                    if !delta.is_recipient_signed_stat(axis) {
                        self.amount(delta)?;
                    }
                }
                Ok(())
            }
            Change::SetPowerToughness { power, toughness } => {
                if power.is_none() && toughness.is_none() {
                    return kind("empty base power/toughness change");
                }
                for amount in [power, toughness].into_iter().flatten() {
                    self.amount(amount)?;
                }
                Ok(())
            }
            Change::AddKeywords { keywords } | Change::RemoveKeywords { keywords } => {
                if keywords.is_empty() {
                    return kind("empty keyword change");
                }
                Ok(())
            }
            Change::Colors {
                colors: ColorsValue::Listed { .. },
                ..
            }
            | Change::AllCreatureTypes => Ok(()),
            // CR 608.2d: colors an enclosing decided choice named.
            Change::Colors {
                colors: ColorsValue::Chosen { var },
                ..
            } => {
                self.bound_reads.insert(*var);
                if self.bound_kind(*var) != Some(RefKind::ChosenColors) {
                    return scope("chosen colors outside their choice");
                }
                Ok(())
            }
            // CR 607.2d: a source's entry choice is read only by its
            // static (`kir::statics`).
            Change::Colors {
                colors: ColorsValue::SourceChosen {},
                ..
            } => scope("source-chosen colors outside a static"),
            Change::AddTypes { kinds } => {
                if kinds.is_empty() {
                    return kind("empty type change");
                }
                Ok(())
            }
            Change::Subtypes {
                family: SubtypeFamily::Creature,
                ..
            } => Ok(()),
            Change::Controller { player } => self.player(player),
            Change::Copy { of, exceptions } => {
                // CR 608.2b, 707.2: both executors read the original as an
                // announced target or the source, and nothing else.
                if !matches!(of, Ref::Target { .. } | Ref::Source) {
                    return unaudited("copied permanent reference");
                }
                self.expect(of, &[RefKind::Object], "copied permanent")?;
                for exception in exceptions {
                    match exception {
                        // CR 707.9a, 602.1: "this ability" names a printed
                        // activated ability resolving from its source's
                        // values; a granted, triggered, delayed or
                        // reflexive one is refused.
                        CopyException::ThisAbility {} => {
                            if self.env.context != Context::Activated
                                || self.env.granted
                                || self.nested_trigger
                            {
                                return kind(
                                    "copy exception: this ability outside a printed activated ability",
                                );
                            }
                        }
                    }
                }
                Ok(())
            }
            Change::RemoveAllAbilities { .. } => Ok(()),
            // CR 205.1a, 305.7: resolving type replacement is not admitted.
            Change::SetCardTypes { .. }
            | Change::RemoveCardTypes { .. }
            | Change::Subtypes {
                family: SubtypeFamily::Land,
                ..
            } => kind("resolving type replacement"),
            // CR 613.1f: resolving keyword prohibition is not admitted.
            Change::ForbidKeywords { .. } => kind("resolving ability loss"),
            // CR 113.10a, 611.2c: a resolving grant gives the captured
            // recipients the quoted ability, checked as a static's grant is
            // (`kir::statics`). Its recipients are fixed, so no filter
            // re-reads them; it has no saved mana row.
            Change::GrantAbility {
                ability: GrantedAbility::Activated(a),
            } if super::statics::granted_activated_supported(&Scope::Source, a) => Ok(()),
            Change::GrantAbility {
                ability: GrantedAbility::Triggered(a),
            } if super::statics::granted_triggered_supported(None, a) => Ok(()),
            Change::GrantAbility { .. } => kind("resolving ability grant"),
        }
    }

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
        let iterated = self.iterated;
        self.iterated |= iterates;
        let result = self.node(node, in_control);
        self.steps = steps;
        self.decisions = decisions;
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
                );
            self.node(node, !(final_followup || own_effect || reads_own_effect))?;
            self.steps.push(StepProducer::of(node));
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
                self.operands(verb)?;
                if !self.scan {
                    if in_control
                        && matches!(verb, Verb::Move {
                            what: SetExpr::One { object: Ref::Target { slot } },
                            to: Destination::OwnerHand,
                        } if self.domain(*slot)? == &TargetDomain::StackOrBattlefield)
                    {
                        return unaudited("cross-zone target in nested control");
                    }
                    // CR 608.2n: the resolving spell leaves the stack only
                    // as its final top-level instruction.
                    if in_control
                        && self.env.context == Context::Spell
                        && matches!(
                            verb,
                            Verb::Move {
                                what: SetExpr::One {
                                    object: Ref::Source
                                },
                                ..
                            }
                        )
                    {
                        return unaudited("resolving spell movement needs a top-level instruction");
                    }
                    self.out.tiers = self.out.tiers.meet(self.check_verb(verb)?);
                    if in_control {
                        Self::audit_control_verb(
                            verb,
                            self.iterated,
                            self.random_value,
                            self.value_choice,
                        )?;
                    }
                    verb_capabilities(verb, &mut self.out.capabilities);
                }
                Ok(())
            }
            Node::Seq(nodes) => self.sequence(nodes, in_control, None),
            // CR 608.2c: "repeat this process" is a whole instruction, never
            // inside another iteration, choice or control body, and its
            // passes create no trigger (CR 603.7, 603.12 read one
            // performance). Each pass is an iteration of `body`.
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
                    None if !self.scan => Self::repeat_terminates(nodes, again)?,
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
                self.control_body(then, true)?;
                if let Some(otherwise) = otherwise {
                    self.control_body(otherwise, true)?;
                }
                Ok(())
            }
            Node::Optional {
                chooser,
                node: child,
            } => {
                // CR 608.2d, 800.4a/g: a player may choose to draw. If
                // that player has left, the draw cannot be performed.
                let own_draw = matches!(child.verb(), Some(Verb::Draw { player, .. })
                    if player == chooser);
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
                        let previous = self.player_group.replace(*var);
                        let result = self.nested(body, false);
                        self.player_group = previous;
                        result
                    }
                    // The engine validates each member's control effect
                    // against this instruction (CR 608.2c, 611.2c).
                    (Domain::Players { .. }, Node::Do(verb))
                        if !in_control && partitions_control(*var, verb) =>
                    {
                        self.nested(body, false)
                    }
                    (Domain::Players { .. }, _) => {
                        distributable = false;
                        self.nested(body, true)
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
            Node::Inspect {
                var,
                viewer,
                source,
                visibility,
                body,
            } => {
                self.single_player(viewer)?;
                // CR 701.20e: a look shows cards only to the controller,
                // who stays the one viewer while the body is performed.
                if *visibility == InspectVisibility::Private && !viewer.is_you() {
                    return unaudited("private inspection viewer");
                }
                // The inspected player is the controller or an announced
                // target, or the owner of one (CR 115.1, 608.2c).
                let inspected = |player: &PlayerExpr| {
                    player.is_you()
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
                        kind: ValueDomain::Die { sides },
                    } => {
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
                let bound = match value {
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
                    matches!(option, Node::Do(verb) if verb.is_evaluated())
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
                self.control_player(chooser, true)?;
                // CR 608.2c: an earlier step's live result is read as the
                // choice is offered (core `live_result`); a spell's own
                // steps have no source permanent to act for.
                if let SetExpr::LiveResult { zone, .. } = from {
                    self.set(from)?;
                    if !self.scan
                        && (*zone != ResultZone::Battlefield || self.env.context == Context::Spell)
                    {
                        return unaudited("live result choice");
                    }
                } else {
                    self.control_set(from)?;
                }
                self.nonnegative_control_amount(minimum)?;
                self.nonnegative_control_amount(maximum)?;
                let revealed = matches!(from, SetExpr::Revealed { .. });
                if !self.scan {
                    if revealed && !chooser.is_you() {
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
                    self.permanent_choices.push((*var, from.clone()));
                }
                let single = minimum == maximum && minimum.as_fixed() == Some(&Quantity::from(1));
                if single {
                    self.single_choices.push(*var);
                }
                let own = matches!(from, SetExpr::Revealed { var: pool, .. }
                    if self.own_library.contains(pool));
                if own {
                    self.own_library.push(*var);
                }
                let result = self.nested(body, true);
                if own {
                    self.own_library.pop();
                }
                if single {
                    self.single_choices.pop();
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
                    // so only "any number" stays satisfiable.
                    if minimum.as_fixed() != Some(&Quantity::zero())
                        || !matches!(maximum, Amount::CountPlayers { players: counted } if counted == players)
                    {
                        return unaudited("player choice needs any number");
                    }
                }
                self.bind(*var, RefKind::Players)?;
                let result = self.nested(body, true);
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
                            ObjectCost::Chosen(ChosenObjectCost {
                                action,
                                filter,
                                count: 1,
                                minimum_power: None,
                                another,
                            }),
                    } => match action {
                        // CR 701.21a: the payer sacrifices a permanent they
                        // control of any type the cost names, "another"
                        // excluding the source, as an activation cost does.
                        ChosenCostAction::Sacrifice
                            if cost_characteristic_predicate(filter, true) =>
                        {
                            self.decider(payer)?
                        }
                        _ if *another => return unaudited("unsupported resolution object payment"),
                        // A hidden hand's eligible cards are offered privately
                        // only to "you" (CR 402.3).
                        ChosenCostAction::Discard
                            if payer.is_you()
                                && matches!(
                                    filter.0.as_slice(),
                                    [Atom::Type {
                                        kind: CardKind::Artifact
                                    }]
                                ) => {}
                        _ => return unaudited("unsupported resolution object payment"),
                    },
                    _ => return unaudited("unsupported resolution payment"),
                }
                match reflexive {
                    Some(Node::Reflexive { program, .. }) if !self.scan => {
                        let children = resolution_trigger_instructions(program)?;
                        self.resolution_trigger_children(program, &children, false, None)?;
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
                program,
            } => {
                if self.scan {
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
                {
                    return unaudited("delayed trigger has multiple capture producers");
                }
                self.delayed(event)?;
                let child = resolution_trigger_body(program)?;
                let condition = event
                    .this_turn
                    .then(|| TriggerCondition::on(event.pattern.clone()));
                if let Some(role) = capture_event_object {
                    // CR 603.7c/e: the intrinsic creator proves the identity
                    // and zone. The delayed body reads only the captured set.
                    if self.env.context != Context::Triggered
                        || self.env.granted
                        || !self.env.event.is_some_and(|condition| {
                            condition.pattern().supplies_battlefield_object(*role)
                        })
                    {
                        return unaudited(
                            "delayed capture needs an intrinsic trigger's battlefield event object",
                        );
                    }
                    let uses_capture = match child {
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
                    self.resolution_trigger_child(program, child, true)?;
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
                        self.resolution_trigger_child(program, child, true)?;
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
                        self.resolution_trigger_child(program, child, true)?;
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
                        self.resolution_trigger_child(program, child, false)?;
                    }
                    (None, Node::Do(Verb::Draw { player, amount }))
                        if player.is_you()
                            && amount.as_fixed().is_some_and(|n| *n > Quantity::zero()) =>
                    {
                        self.resolution_trigger_children(
                            program,
                            &[child],
                            false,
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
                        self.resolution_trigger_children(program, &[child], false, Some(&step))?;
                    }
                    (None, Node::Do(Verb::Damage { .. })) if condition.is_some() => {
                        self.resolution_trigger_children(
                            program,
                            &[child],
                            false,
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
                    ) => self.resolution_trigger_child(program, child, false)?,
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
                let child = resolution_trigger_body(program)?;
                self.resolution_trigger_child(program, child, false)?;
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
        capture: bool,
    ) -> Result<(), KirError> {
        self.resolution_trigger_children(program, &[child], capture, None)
    }

    fn resolution_trigger_children(
        &mut self,
        program: &SpellProgram,
        children: &[&Node],
        capture: bool,
        event: Option<&TriggerCondition>,
    ) -> Result<(), KirError> {
        super::tiers::validate_resolution_targets(program).map_err(KirError::Unaudited)?;
        let env = Env {
            in_combat: event.is_some_and(TriggerCondition::only_in_combat),
            granted: false,
            context: Context::Triggered,
            source_zone: self.env.source_zone,
            targets: &program.targets,
            event,
            announced_x: false,
            single_cost_object: false,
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
        // CR 608.2d, 800.4a: a choice among inspected cards is exactly or up
        // to a fixed number. Core caps both bounds at the candidates still
        // present and asks nothing of a chooser who has left, so these
        // bounds stay satisfiable after a move or a concession.
        if matches!(from, SetExpr::Revealed { .. })
            && let (Some(min), Some(_)) = (minimum.as_fixed(), maximum.as_fixed())
            && (*min == Quantity::zero() || minimum == maximum)
        {
            return Ok(());
        }
        if !matches!(from, SetExpr::Matching { .. } | SetExpr::LiveResult { .. }) {
            return unaudited("choice needs a current public object set");
        }
        // CR 608.2d: choose one member, or as many as remain if none do.
        if matches!(
            from,
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                ..
            } | SetExpr::LiveResult {
                zone: ResultZone::Battlefield,
                ..
            }
        ) && minimum == maximum
            && minimum.as_fixed() == Some(&Quantity::from(1))
        {
            return Ok(());
        }
        // CR 608.2d, 800.4a: "any number" of the public battlefield set
        // stays satisfiable as members leave; the kernel no longer offers a
        // member that has left.
        if matches!(
            from,
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                ..
            }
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

    fn audit_control_verb(
        verb: &Verb,
        iterated: bool,
        random_value: bool,
        value_choice: Option<u32>,
    ) -> Result<(), KirError> {
        match verb {
            Verb::Move {
                to: Destination::OwnerLibraryShuffled,
                ..
            } => unaudited("library shuffle movement needs a top-level instruction"),
            Verb::Move {
                to: Destination::BattlefieldWithEffects { .. },
                ..
            } => unaudited("entry effects require a direct instruction"),
            Verb::Continuous {
                what:
                    SetExpr::Pool {
                        pool: Ref::BoundVar { .. },
                    },
                ..
            } => Ok(()),
            // CR 111.1, 707.2: a copy of a chosen or announced token; its
            // durable provenance is the `Copy` recipe in the source's program
            // (core `validate_tokens_state`), wherever the step is nested.
            Verb::CreateTokens {
                token: TokenSpec::Copy { .. },
                ..
            } => Ok(()),
            // CR 701.3a: an attachment completes as it is performed.
            Verb::Attach {
                what: Ref::Source,
                to: Ref::BoundVar { .. },
            } => Ok(()),
            // CR 111.1, 611.2: a durable result records the node address
            // that performed it (core `TokenOrigin`, `EffectOrigin`). That
            // names one performance only outside iteration and choice bodies
            // (`Node::performed_once_at`); inside one, its member or choice
            // would be part of the provenance. A flip's or roll's body is
            // performed once and a token recipe reads no binding, so its
            // tokens are admitted there; an effect may read the number.
            Verb::CreateTokens { .. } if iterated => {
                unaudited("durable result inside an iteration or choice body")
            }
            Verb::Continuous { .. }
            | Verb::RestrictCombat { .. }
            | Verb::InstallReplacement { .. }
            | Verb::InstallRule { .. }
            | Verb::AdditionalLandPlays { .. }
                if iterated || random_value =>
            {
                unaudited("durable result inside an iteration or choice body")
            }
            // CR 608.2d, 608.2h: a decided value's body is performed once;
            // a durable result there is admitted only when it saves the
            // chosen colors as it begins, so its origin needs no binding.
            Verb::CreateTokens { .. }
            | Verb::Continuous { .. }
            | Verb::RestrictCombat { .. }
            | Verb::InstallReplacement { .. }
            | Verb::InstallRule { .. }
            | Verb::AdditionalLandPlays { .. }
                if value_choice.is_some_and(|var| !saves_chosen_colors(verb, var)) =>
            {
                unaudited("durable result inside a value choice that does not read it")
            }
            // CR 115.1d: the direct executor retains announced slot order
            // in the effect capture. The nested executor normalizes a set.
            Verb::Continuous {
                what: SetExpr::Targets { slots },
                ..
            } if slots.len() > 1 => {
                unaudited("multiple continuous target slots need a direct instruction")
            }
            // CR 608.2h: core's nested executor reads fixed amounts only
            // (`nested_continuous_kind`); a count or X is read at top level.
            Verb::Continuous { changes, .. } if !changes.iter().all(Change::fixed_amounts) => {
                unaudited("nested continuous effect needs fixed amounts")
            }
            Verb::CreateTokens { .. }
            | Verb::Continuous { .. }
            | Verb::RestrictCombat { .. }
            | Verb::InstallReplacement { .. }
            | Verb::InstallRule { .. }
            | Verb::AdditionalLandPlays { .. } => Ok(()),
            Verb::Fight { .. } | Verb::GiveCounters { .. } => {
                unaudited("keyword action needs a top-level instruction")
            }
            Verb::RemoveCounters { .. } => unaudited("counter removal needs a direct instruction"),
            Verb::CopyStackObject { .. } | Verb::AddPhases { .. } => Ok(()),
            _ if verb.is_evaluated() => Ok(()),
            _ => unaudited("nested verb requires an evaluated signature"),
        }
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
            Amount::Greatest {
                set:
                    SetExpr::Matching {
                        zone: zone @ ZoneExpr::Battlefield,
                        filter,
                    },
                ..
            } => Self::audited_filter(zone, filter),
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
            | Amount::History { .. } => Ok(()),
            // CR 102.3, 608.2h: the controller's live opponents.
            Amount::CountPlayers { players } if players.is_opponents_of_you() => Ok(()),
            _ => unaudited("resolution count"),
        }
    }

    fn audit_verb_count(&self, set: &SetExpr) -> Result<(), KirError> {
        match set {
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } => self.bound_filter(
                &ZoneExpr::Battlefield,
                &self.without_source_exclusion(filter)?,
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
    fn check_verb(&self, verb: &Verb) -> Result<Tiers, KirError> {
        if let Some((signature, operands)) = verb.evaluated() {
            return self.check_signature(signature, operands);
        }
        match verb {
            Verb::CopyStackObject { what, count, .. } => {
                // CR 707.10: a spell or an ability on the stack.
                if !matches!(
                    self.stack_operand_domain(what)?,
                    Some(TargetDomain::Stack { .. })
                ) {
                    return unaudited("stack object copy requires a bound stack object");
                }
                self.audit_copy_count(count)
            }
            // CR 115.7: a spell's or ability's effect changes the targets of
            // a spell or ability on the stack; "with a single target" names
            // ChangeAll.
            Verb::RetargetStackObject { what, mode } => {
                if matches!(what, Ref::Target { .. })
                    && matches!(
                        self.stack_operand_domain(what)?,
                        Some(TargetDomain::Stack { target_count, .. })
                            if target_count == match mode {
                                    RetargetMode::ChooseNew => None,
                                    RetargetMode::ChangeAll => Some(1),
                                }
                    )
                {
                    Ok(())
                } else {
                    unaudited("retarget:operand")
                }
            }
            Verb::ReturnFromLinkedExile
                if self.env.context == Context::Triggered
                    && self.env.event.is_some_and(|event| {
                        matches!(event.pattern(),
                    EventPattern::LeavesBattlefield { object, without_dying: false }
                        if *object == Pred::source())
                    }) =>
            {
                Ok(())
            }
            Verb::ReturnFromLinkedExile => unaudited("linked exile return event"),
            Verb::SetDesignation { holder, .. } if holder.is_you() => Ok(()),
            Verb::SetDesignation { .. } => unaudited("designation holder"),
            // CR 104.2b, 104.3e: any denoted player; the core reads "can't
            // win" and "can't lose" where the result lands.
            Verb::GameResult { .. } => Ok(()),
            // CR 500.8: one or more whole combat or main phases.
            Verb::AddPhases { phases, .. } if !phases.is_empty() => Ok(()),
            Verb::AddPhases { .. } => kind("no phase added"),
            Verb::GainLife { .. }
            | Verb::LoseLife { .. }
            | Verb::Draw { .. }
            | Verb::Damage { .. }
            | Verb::PutCounters { .. }
            | Verb::AddExistingCounters { .. }
            | Verb::Sacrifice { .. }
            | Verb::Mill { .. }
            | Verb::ExileLibraryTop { .. }
            | Verb::GrantPlay { .. }
            | Verb::Play { .. }
            | Verb::CopyCard { .. }
            | Verb::Discard { .. }
            | Verb::CreateTokens { .. }
            | Verb::AdditionalLandPlays { .. }
            | Verb::Destroy { .. }
            | Verb::Counter { .. }
            | Verb::Tap { .. }
            | Verb::Untap { .. }
            | Verb::PhaseOut { .. }
            | Verb::Search { .. }
            | Verb::Shuffle { .. }
            | Verb::PartitionLibraryTop { .. }
            | Verb::ChangeFace { .. } => unreachable!("evaluated verbs have signatures"),
            Verb::GiveCounters { player, amount, .. } => self.audit_player_counters(player, amount),
            Verb::Fight { first, second } => self.audit_fight(first, second),
            Verb::Move { what, to } => return self.audit_move(what, to),
            Verb::RemoveCounters {
                from,
                counter,
                amount,
            } => match from {
                // CR 113.6, 113.7: the source of an activated or triggered
                // ability that functions on the battlefield.
                Ref::Source
                    if self.env.context != Context::Spell
                        && self.env.source_zone == FunctioningZone::Battlefield
                        && counter.admitted()
                        && *amount > Quantity::zero() =>
                {
                    Ok(())
                }
                Ref::Target { slot }
                    if counter.admitted()
                        && *amount > Quantity::zero()
                        && self.domain(*slot)?.is_battlefield_permanent() =>
                {
                    Ok(())
                }
                _ => unaudited("counter removal recipient or amount"),
            },
            Verb::Continuous {
                what,
                changes,
                until,
            } => return self.audit_continuous(what, changes, until),
            Verb::RestrictCombat {
                affects,
                restriction,
                until,
            } => self.audit_combat_prohibition(affects, *restriction, until),
            Verb::InstallRule { rule, until } => self.audit_installed_rule(rule, until),
            Verb::InstallReplacement { rule, until } => match rule {
                ReplacementRule::Damage { prevention } => {
                    self.audit_resolved_prevention(prevention, until)
                }
                ReplacementRule::Destruction { what } if *until == Until::EndOfTurn => {
                    self.audit_regenerate(what)
                }
                ReplacementRule::Destruction { .. } => {
                    unaudited("destruction replacement duration")
                }
                ReplacementRule::Move { .. } => self.audit_resolved_move(rule, until).map(drop),
            },
            Verb::Attach {
                what: Ref::Source,
                to: Ref::Target { slot: 0 },
            } if self.env.context == Context::Activated
                && self.domain(0)? == &TargetDomain::ControlledBattlefieldPermanent
                && self.creature_target(0)? =>
            {
                Ok(())
            }
            // CR 701.3a-b: the source attaches to the one object an
            // enclosing choice named, if it still legally can (core
            // `resolution_attachment_legal`); a spell is not attached.
            Verb::Attach {
                what: Ref::Source,
                to: Ref::BoundVar { id },
            } if self.env.context != Context::Spell && self.single_choices.contains(id) => Ok(()),
            Verb::AddMana {
                player,
                production,
                spend_restriction,
            } => self.stack_mana_output(player, production, spend_restriction.as_ref()),
            Verb::Attach { .. } => unaudited("verb"),
        }?;
        Ok(Tiers::EXECUTES)
    }

    /// Copy counts read numeric values without requiring a running
    /// instruction continuation.
    fn audit_copy_count(&self, amount: &Amount) -> Result<(), KirError> {
        match amount {
            Amount::History { .. } => Ok(()),
            Amount::Difference {
                minuend,
                subtrahend,
            } => {
                self.audit_copy_count(minuend)?;
                self.audit_copy_count(subtrahend)
            }
            Amount::Fixed { .. } => Ok(()),
            _ => unaudited("spell copy count"),
        }
    }

    /// The atoms the core can evaluate for a set in this zone (CR 608.2h).
    fn audited_filter(zone: &ZoneExpr, filter: &Pred) -> Result<(), KirError> {
        Self::audit_set_filter(zone, filter, false, &[])
    }

    /// [`Self::audited_filter`], also reading the variables enclosing
    /// `ForEach` nodes bind.
    pub(super) fn bound_filter(&self, zone: &ZoneExpr, filter: &Pred) -> Result<(), KirError> {
        Self::audit_set_filter(zone, filter, false, &self.bound)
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

    /// Whether `id` is a player variable an enclosing `ForEach` binds.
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

    fn audit_set_filter(
        zone: &ZoneExpr,
        filter: &Pred,
        read_x: bool,
        bound: &[(u32, RefKind)],
    ) -> Result<(), KirError> {
        for atom in &filter.0 {
            match atom {
                // CR 110.5d, 506.3–4, 109.4: graveyard cards have no
                // permanent status, combat participation, or controller.
                Atom::Tapped | Atom::Untapped | Atom::Attacking | Atom::Blocking | Atom::Counters { .. }
                | Atom::ControlledBy { .. } if *zone != ZoneExpr::Battlefield => {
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
                // CR 201.2: names are copiable values, read in any zone.
                | Atom::Named { .. }
                | Atom::NotNamed { .. }
                | Atom::Color { .. }
                | Atom::NotColor { .. }
                // CR 205.2a, 205.3: the chosen type is a characteristic,
                // read in any zone; `pred` proves its choice encloses it.
                | Atom::ChosenValue { .. }
                | Atom::Tapped
                | Atom::Untapped
                | Atom::Attacking
                // CR 111.6: tokenhood is identity. Graveyard card sets
                // already exclude tokens regardless of this predicate.
                | Atom::Token
                | Atom::NotToken
                | Atom::Keyword { .. }
                | Atom::NotKeyword { .. } => {}
                Atom::ControlledBy { player } => {
                    if !player.is_you() && !player.is_opponents_of_you() {
                        return unaudited("set controller");
                    }
                }
                Atom::OwnedBy { player } if player.is_you() => {}
                // CR 608.2c: the player an enclosing per-player step binds.
                Atom::OwnedBy {
                    player: PlayerExpr::Is { who: Ref::BoundVar { id } },
                } if bound_player(bound, *id) => {}
                Atom::Counters { .. } => battlefield_target_atom(atom, true)?,
                atom if read_x && *zone == ZoneExpr::Battlefield && mana_value_compares_to_announced_x(atom) => {}
                Atom::Power { value, .. }
                | Atom::Toughness { value, .. }
                | Atom::ManaValue { value, .. } => {
                    if value.as_fixed().is_none() {
                        return unaudited("computed set comparison");
                    }
                }
                // CR 608.2c: "the rest" excludes what an enclosing object
                // choice took (core `pool_exclusions`), read at top level.
                Atom::IsNot {
                    object: Ref::BoundVar { id },
                } if *zone == ZoneExpr::Battlefield
                    && bound.iter().any(|(var, kind)| var == id && *kind == RefKind::Pool) => {}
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
                        .try_for_each(|alternative| Self::audit_set_filter(zone, alternative, read_x, bound))?;
                }
                Atom::Blocking | Atom::CommanderOf { .. } | Atom::SharesCreatureTypeWith { .. } | Atom::OwnedBy { .. } | Atom::IsNot { .. } | Atom::Is { .. }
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
        if negated && ((!active && !always_present(self, player)) || !always_present(self, players))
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
            _ => self.audit_control_set(set),
        }
    }

    /// CR 400.7, 608.2h, 712.8a: an announced object, read as it is now or,
    /// once an earlier instruction moved it, as it last existed; the core
    /// reader reads exactly this (`engine::condition`).
    fn object(&self, object: &Ref, filter: &Pred) -> Result<(), KirError> {
        match object {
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
fn verb_capabilities(verb: &Verb, out: &mut BTreeSet<Capability>) {
    match verb {
        Verb::ReturnFromLinkedExile => {
            out.insert(Capability::LinkedZoneReturnV1);
        }
        Verb::SetDesignation { .. } => {
            out.insert(Capability::PlayerDesignationV1);
        }
        Verb::GainLife { player, .. } | Verb::LoseLife { player, .. } => {
            life::capabilities(matches!(verb, Verb::GainLife { .. }), player, out)
        }
        Verb::Draw { player, amount } => draw::capabilities(player, amount, out),
        Verb::GiveCounters { .. } => {
            out.insert(Capability::PlayerCountersV1);
        }
        // CR 701.34a.
        Verb::AddExistingCounters { .. } => {
            out.insert(Capability::ProliferateV1);
        }
        Verb::Fight { .. } => {
            out.extend([Capability::FightV1, Capability::NoncombatDamageV1]);
        }
        Verb::Damage { hits, .. } => damage::capabilities(hits, out),
        Verb::Destroy { what, .. } => destroy::capabilities(what, out),
        Verb::Counter { .. } => {
            out.insert(Capability::CounterStackObjectV1);
        }
        Verb::InstallReplacement {
            rule: ReplacementRule::Destruction { .. },
            ..
        } => {
            out.insert(Capability::RegenerationShieldV1);
        }
        Verb::InstallReplacement {
            rule: ReplacementRule::Move { .. },
            ..
        } => {
            out.insert(Capability::ResolvedMoveReplacementV1);
        }
        Verb::Move { what, to } => move_zone::capabilities(what, to, out),
        Verb::Tap { what } => tap::tap_capabilities(what, out),
        Verb::ChangeFace { .. } => {
            out.insert(Capability::TransformSourceV1);
        }
        Verb::Untap { what } => tap::untap_capabilities(what, out),
        // CR 702.26.
        Verb::PhaseOut { .. } => {
            out.insert(Capability::PhaseOutV1);
        }
        Verb::CreateTokens { token, .. } => tokens::capabilities(token, out),
        Verb::PutCounters { parts } => {
            for part in parts {
                counters::capabilities(&part.counter, &part.amount, out);
            }
        }
        Verb::RemoveCounters {
            counter: CounterKind::Lore,
            ..
        } => {
            out.insert(Capability::SagaV1);
        }
        Verb::RemoveCounters { .. } => {}
        Verb::Continuous {
            what,
            changes,
            until,
        } => modify::capabilities(what, changes, until, out),
        Verb::RestrictCombat { .. } => {
            out.insert(Capability::TemporaryCombatProhibitionV1);
        }
        // Each installed rule shares its static form's readers and
        // capability.
        Verb::InstallRule { rule, .. } => {
            out.insert(match rule {
                InstallableRule::Player(_) => Capability::PlayerRestrictionV1,
                InstallableRule::DamageCantBePrevented { .. } => Capability::UnpreventableDamageV1,
                InstallableRule::Activation(_) => Capability::ActivationProhibitionV1,
                InstallableRule::SpellRule(_) | InstallableRule::UntapSkip { .. } => {
                    Capability::RuleStaticsV1
                }
            });
        }
        Verb::InstallReplacement {
            rule: ReplacementRule::Damage { prevention },
            ..
        } => modify::prevention_capabilities(prevention, out),
        Verb::ExileLibraryTop { until, .. } => {
            out.insert(Capability::ExilePlayPermissionV1);
            if until.is_some() {
                out.insert(Capability::LibraryExileUntilV1);
            }
        }
        Verb::Play { .. } => {
            out.insert(Capability::ResolutionCastV1);
        }
        Verb::GrantPlay { what, .. } => {
            out.insert(if matches!(what, SetExpr::LiveResult { .. }) {
                Capability::ExilePlayPermissionV1
            } else {
                Capability::GraveyardPlayPermissionV1
            });
        }
        Verb::Mill { amount, .. } => {
            out.insert(if amount.is_announced_x() {
                Capability::AnnouncedXEffectsV1
            } else {
                Capability::FixedMillProgramV1
            });
        }
        // CR 701.9b: discarding the cards a choice named asks nothing more.
        Verb::Discard { what: Some(_), .. } => {
            out.insert(Capability::KernelControlV1);
        }
        Verb::Discard {
            player,
            amount,
            random,
            what: None,
        } => {
            if *random {
                out.insert(Capability::RandomPlayerDiscardV1);
            }
            match player {
                player if player.is_group() => {}
                PlayerExpr::Is {
                    who: Ref::Target { .. },
                } if !random => {
                    out.insert(Capability::TargetPlayerDiscardV1);
                }
                PlayerExpr::Is {
                    who: Ref::EventPlayer { .. },
                } if !random => {
                    out.insert(Capability::EventPlayerDiscardV1);
                }
                // Only the existing controller's fixed choice earned review.
                _ if !random
                    && (!player.is_you()
                        || !amount.as_ref().is_some_and(|a| a.as_fixed().is_some())) =>
                {
                    out.insert(Capability::KernelControlV1);
                }
                _ => {}
            }
        }
        Verb::Sacrifice { player, what, .. } => sacrifice::capabilities(player, what, out),
        Verb::Search { search, .. } if search.from != SelectionZone::Library => {
            out.insert(Capability::ResolutionCardChoiceV1);
        }
        Verb::Search { search, .. } if search.to == Destination::OwnerLibraryTop => {
            out.insert(Capability::SearchLibraryTopV1);
        }
        Verb::Search { search, .. } if search.to == Destination::OneTappedRestOwnerHand => {
            out.insert(Capability::SearchSplitBasicLandsV1);
        }
        // CR 701.3a: attaching can use a target or a host chosen during resolution.
        Verb::Attach { .. } => {
            out.insert(Capability::AttachmentsV1);
        }
        Verb::RetargetStackObject { .. } => {
            out.insert(Capability::RetargetStackObjectV1);
        }
        Verb::PartitionLibraryTop { .. }
        | Verb::AddMana { .. }
        | Verb::AdditionalLandPlays { .. }
        | Verb::Search { .. }
        | Verb::CopyStackObject { .. }
        | Verb::CopyCard { .. }
        | Verb::GameResult { .. }
        | Verb::AddPhases { .. }
        | Verb::Shuffle { .. } => {}
    }
}

/// The capabilities a node derives, independent of where it resolves.
pub fn node_capabilities(node: &Node) -> BTreeSet<Capability> {
    let mut out = BTreeSet::new();
    visit_verbs(node, &mut |verb| verb_capabilities(verb, &mut out));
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
        Node::ForEach { body, .. }
        | Node::Choose { body, .. }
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
        Change::Colors { colors: ColorsValue::Chosen { var: read }, .. } if *read == var
    )))
}

/// Whether `id` is a player variable in `bound`, innermost binding first.
fn bound_player(bound: &[(u32, RefKind)], id: u32) -> bool {
    bound
        .iter()
        .rev()
        .find(|(var, _)| *var == id)
        .is_some_and(|(_, kind)| *kind == RefKind::Player)
}

/// CR 108.3, 608.2c: "each player gains control of all [permanents] they
/// own": a top-level `ForEach` over players whose body gives the bound
/// player control of the board set that player owns. Each permanent has one
/// owner, so the members' sets are disjoint and each member's effect is
/// validated against this instruction.
fn partitions_control(var: u32, verb: &Verb) -> bool {
    let bound = PlayerExpr::Is {
        who: Ref::BoundVar { id: var },
    };
    matches!(verb,
        Verb::Continuous {
            what:
                SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    filter,
                },
            changes,
            ..
        } if matches!(changes.as_slice(), [Change::Controller { player }] if *player == bound)
    && filter.0.contains(&Atom::OwnedBy {
        player: bound.clone(),
    }))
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
