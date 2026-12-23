//! [`check`] proves that a node’s operands meet its executor’s contract.
//! It derives the capabilities and execution tiers of each checked node.
use super::*;
use crate::{
    BeginningStep, ChosenCostAction, ChosenObjectCost, FunctioningZone, Instruction, ObjectCost,
    PermanentFilter, SpellProgram, SpellResolution, SpellTiming,
};

mod amount;
mod choose;
mod condition;
mod control;
mod control_amount;
mod counter;
mod counters;
mod damage;
mod destroy;
mod evaluated;
mod filter;
mod inspect;
mod keyword_action;
mod library;
mod mana;
mod modify;
mod move_zone;
mod movement;
mod payment;
mod play;
mod player;
mod queries;
mod reads;
mod scope;
mod sets;
mod tap;
mod target;
mod tokens;
mod triggers;
mod union;

use amount::{counts_distinct, counts_hidden_characteristics, public_event_object};
pub(crate) use counters::counter_capabilities;
use filter::{Controllers, candidate_move, candidate_move_check, without_attachment_host};
pub use filter::{cost_characteristic_predicate, excludes_source};
pub(in crate::kir) use filter::{hidden_card_filter, names_object};
pub(crate) use mana::{
    check_printed_mana, immediate_mana_program, immediate_trigger_mana_output,
    mana_production_supported,
};
pub use mana::{immediate_mana_payment_supported, mana_ability_tiers, mana_rider};
use queries::scan_env;
pub use queries::{
    bound_reads, member_amount, needs_target, node_capabilities, reads_capture,
    references_moved_object, step_reads, target_slots, uses_links, visit_verbs,
};
pub(crate) use queries::{
    reads_linked_cards, requires_target, source_free_condition, target_free_condition,
};
pub use reads::{
    CostRead, EventReads, cost_reads, event_players, event_reads, reads_event_subject,
};
use scope::{AbsentRead, bound_player, event_supplies};
pub use target::target_filter_keyword;
use target::{BoundReads, battlefield_target_atom, target_bound};
pub(super) use target::{TargetSite, audit_target_predicate};
#[doc(hidden)]
pub use tokens::copy_capabilities;
use triggers::{Captured, resolution_trigger_instructions};
use union::union_shape;

// ---------------------------------------------------------------------------
// Checking
// ---------------------------------------------------------------------------

/// Everything outside a node that its references may read.
#[derive(Clone, Copy, Debug)]
pub struct Env<'a> {
    /// CR 607.2i: the cast options of the same printed face.
    pub cast_options: &'a [crate::CastOption],
    /// The option given with the granted trigger that runs the program
    /// ([`crate::CastOptionKey::Given`]).
    pub given: Option<&'a crate::CastOption>,
    pub context: Context,
    /// Where the source's ability functions, distinct from its stack entry (CR 113.6).
    pub source_zone: FunctioningZone,
    /// The program's announced target occurrences (CR 601.2c).
    pub targets: &'a [TargetSpec],
    /// The event of a triggered ability (CR 603.2).
    pub event: Option<&'a EventPattern>,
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
    /// [`crate::PlayWindow::only_in_combat`]).
    pub in_combat: bool,
    /// CR 607.2d: the source's "as this enters, choose a creature type"
    /// answer is linked to this program, so a hidden-card or target filter
    /// may read it.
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
    /// Scan only: a body read a card linked to its source, or a value its
    /// source's other abilities chose or recorded ([`uses_links`]).
    reads_links: bool,
    /// Scan only: a body read [`SetExpr::LinkedExile`] ([`reads_linked_cards`]).
    linked_cards: bool,
    /// Scan only: a body read [`Cond::DeclaredAttackers`].
    reads_declaration: bool,
    /// CR 110.2a: the member variable of the enclosing owner return.
    returned_member: Option<u32>,
    /// CR 603.7, 603.12: a delayed or reflexive program, whose stack entry
    /// may keep no source facts.
    nested_trigger: bool,
    /// When scanning event subjects, whether any reference was found.
    event_subject: Option<bool>,
    event_reads: Option<EventReads>,
    cost_reads: Option<&'a mut Vec<CostRead>>,
    /// When scanning, every step index read ([`step_reads`]).
    step_reads: BTreeSet<u32>,
    /// Variables bound by enclosing `ForEach`/`Choose` nodes, with their kind.
    bound: Vec<(u32, RefKind)>,
    /// CR 601.2d: the slot whose damage hit amount is being checked.
    divided_hit: Option<u32>,
    bound_reads: BTreeSet<u32>,
    action: Option<(u32, Ref)>,
    /// CR 701.44d, 701.50c: the member whose own action the next node is.
    acting_member: Option<u32>,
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
    /// The enclosing binding of the source's linked exiled cards, whose
    /// owners ([`PlayerExpr::OwnerOf`]) its one creation names.
    linked_pool: Option<u32>,
    /// Singleton choices binding one side of this attachment (CR 608.2d).
    attachment_choices: Vec<u32>,
    /// Inspected variables whose cards are the controller's own library
    /// cards: an inspection of their library's top, or a choice among one.
    /// The controller is then the owner who orders them (CR 401.4).
    own_library: Vec<u32>,
    /// CR 406.3: inspected variables whose library cards only the
    /// controller looked at, and choices among them. The controller may go on
    /// looking at one exiled face down.
    looked: Vec<u32>,
    /// CR 700.3: public prefix and the partition in scope (pool, subset).
    public_prefix: Option<(u32, u32)>,
    partition: Option<(u32, u32)>,
    /// CR 608.2d: set and member bound by a choice of one opponent.
    chosen_opponent: Option<(u32, u32)>,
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
    /// Inside a repeat's body (CR 608.2c): every pass performs the same
    /// nodes, so only a fixed token recipe there has one durable address.
    repeated: bool,
    /// Whether the node is inside the body of a coin flip, die roll, vote or
    /// choice for each player, which is performed once
    /// (`Node::performed_once_at`) but may read what it bound; a token
    /// recipe there is fixed, an effect may not be.
    random_value: bool,
    /// The variable of the innermost decided value choice whose body is
    /// being checked. That body is performed once (CR 608.2d,
    /// `Node::performed_once_at`); a durable result there is admitted only
    /// when it saves the chosen colors ([`ColorsValue::Chosen`]).
    value_choice: Option<(u32, Option<ValueKind>)>,
    /// CR 608.2d: the variable of the innermost resolution division whose
    /// body places (or moves) each chosen member's share.
    division: Option<u32>,
    out: DerivedRequirements,
}

struct StepProducer {
    battlefield_producer: bool,
    /// CR 608.2f, 611.2c: a mass return a continuous effect may read
    /// ([`signatures::mass_return`]).
    mass_return: bool,
    /// Control results (a number, or the players who said yes) have no
    /// verb or object projection.
    signature: Option<&'static VerbSignature>,
    /// What a control result supplies when `signature` is `None`.
    control_role: StepRole,
    result_zone: Option<ResultZone>,
    /// CR 701.17c: the player a mill step's cards belong to, the only one
    /// who may pick among them.
    miller: Option<PlayerExpr>,
    /// CR 122.6: what a step that puts counters puts them on.
    placed_on: Option<SetExpr>,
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
        if node.projects_number() || node.projects_players() {
            return Some(Self {
                battlefield_producer: false,
                mass_return: false,
                signature: None,
                control_role: if node.projects_players() {
                    StepRole::Player
                } else {
                    StepRole::Amount
                },
                result_zone: None,
                miller: None,
                placed_on: None,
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
            control_role: StepRole::Amount,
            result_zone,
            miller: match verb {
                Verb::Mill { player, .. } => Some(player.clone()),
                _ => None,
            },
            placed_on: verb.sole_counter_part().map(|part| part.on.clone()),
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

impl<'a, 'e> Walk<'a, 'e> {
    fn new(env: &'a Env<'e>) -> Self {
        Self {
            env,
            scan: false,
            required_target: None,
            capture: false,
            reads_capture: false,
            reads_links: false,
            linked_cards: false,
            reads_declaration: false,
            returned_member: None,
            captured_facts: None,
            nested_trigger: false,
            event_subject: None,
            event_reads: None,
            cost_reads: None,
            bound: vec![],
            divided_hit: None,
            bound_reads: BTreeSet::new(),
            action: None,
            acting_member: None,
            reads: BTreeSet::new(),
            absent_reads: None,
            player_group: None,
            permanent_choices: vec![],
            graveyard_pools: vec![],
            counted_pool: None,
            linked_pool: None,
            attachment_choices: vec![],
            own_library: vec![],
            looked: vec![],
            public_prefix: None,
            partition: None,
            chosen_opponent: None,
            manifested: vec![],
            dread: None,
            player_filter: false,
            filter_members: Vec::new(),
            steps: Vec::new(),
            decisions: Vec::new(),
            direct_sequence_member: false,
            member_steps: false,
            iterated: false,
            repeated: false,
            random_value: false,
            value_choice: None,
            division: None,
            step_reads: BTreeSet::new(),
            out: DerivedRequirements::default(),
        }
    }

    fn scan(env: &'a Env<'e>, event_subject: Option<bool>) -> Self {
        Self {
            scan: true,
            event_subject,
            ..Self::new(env)
        }
    }

    fn program(&mut self, program: &SpellProgram) -> Result<(), KirError> {
        program.instructions.iter().try_for_each(|instruction| {
            let Instruction::Kernel { node, .. } = instruction;
            self.node(node, false)
        })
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
            Node::BindObjects { var, set, body } => self.bind_objects(*var, set, body),
            Node::Seq(nodes) => self.sequence(nodes, in_control, None),
            Node::Repeat { body, again, more } => {
                self.repeat(node, body, again, more.as_ref(), in_control)
            }
            Node::If {
                condition,
                then,
                otherwise,
            } => self.if_node(condition, then, otherwise.as_deref()),
            Node::Optional {
                chooser,
                up_to,
                node: child,
            } => self.optional(chooser, *up_to, child),
            Node::ForEach {
                var,
                over:
                    Domain::Objects {
                        set: SetExpr::TappedFor { .. },
                    },
                body,
            } => self.one_at_a_time(*var, body),
            Node::ForEach { var, body, .. }
                if !in_control && let Some((_, set)) = node.returned_to_owners() =>
            {
                self.owner_return(*var, set, body)
            }
            Node::ForEach { var, over, body } => self.for_each(node, *var, over, body, in_control),
            Node::Perform {
                actor,
                participant,
                action,
                body,
            } => self.perform(*actor, participant, *action, body),
            Node::Inspect {
                var,
                viewer,
                source,
                visibility,
                body,
            } => self.inspect(*var, viewer, source, *visibility, body),
            Node::Choose { .. } => self.choose(node, in_control),
            Node::UnlessPays {
                payer,
                payment,
                node,
            } if !self.scan && self.counter_payment(payer, payment, node)? => {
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
            } => self.payment(node, payer, payment, body, in_control),
            Node::Delayed {
                event,
                capture_from,
                capture_event_object,
                capture_target,
                program,
            } => self.delayed_node(
                event,
                *capture_from,
                *capture_event_object,
                *capture_target,
                program,
                in_control,
            ),
            Node::Reflexive { when, program } => self.reflexive_node(when, program, in_control),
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
}
