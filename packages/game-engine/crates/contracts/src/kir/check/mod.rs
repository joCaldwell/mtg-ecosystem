//! [`check`] proves that a node’s operands meet its executor’s contract.
//! It derives the capabilities and execution tiers of each checked node.
use super::*;
use crate::{
    BeginningStep, FunctioningZone, Instruction, SpellProgram, SpellResolution, SpellTiming,
    TriggerCondition, TriggeredAbility,
};

mod amount;
mod choose;
mod condition;
mod control;
mod counter;
mod counters;
mod damage;
mod destroy;
mod evaluated;
mod filter;
mod inspect;
mod kept;
mod keyword_action;
mod library;
mod mana;
mod modify;
mod move_zone;
mod movement;
mod numbers;
mod payment;
mod permit;
pub(in crate::kir) use permit::{Stands, permit};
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

use amount::public_event_object;
pub(crate) use counters::counter_capabilities;
pub use filter::excludes_source;
pub(in crate::kir) use filter::names_object;
use kept::StepProducer;
pub use kept::{Names, check_next};
pub(crate) use mana::{check_printed_mana, immediate_trigger_mana_output, mana_steps};
pub use mana::{immediate_mana_payment_supported, immediate_mana_program, mana_ability_tiers};
use numbers::Read;
use queries::scan_env;
pub use queries::{
    Need, amount_past, amount_reads_past, bound_reads, counts_its_uses, group_action,
    member_amount, moves_object, node_capabilities, past_reads, reads_past,
    references_moved_object, requires_target, target_need, target_slots, target_uses, uses_links,
    visit_verbs,
};
pub(crate) use queries::{
    announced, reads_linked_cards, reads_recipient, reads_source, source_free_condition,
};
pub use reads::{
    CostRead, EventReads, acts_without_source, cost_reads, event_players, event_reads,
    reads_event_subject,
};
use scope::{AbsentRead, event_supplies};
use sets::Recipient;
pub(super) use target::TargetSite;
#[doc(hidden)]
pub use tokens::copy_capabilities;
pub(super) use union::union_shape;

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
    /// CR 601.2h, 602.2b, 118.8: what the invocation's cost records, which
    /// `Past::Cost { .. }` reads.
    pub paid: PaidObjects,
    /// CR 113.7a, 608.2h: this activation exiles its own source as a cost.
    pub exiles_source: bool,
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
    /// CR 707.12. The granting static is printed on an instant or sorcery in exile.
    pub spell_grantor: bool,
    /// CR 506.1, 500.2: the program runs only inside a combat phase: its
    /// trigger event or activation window says so
    /// ([`crate::kir::EventPattern::only_in_combat`],
    /// [`crate::PlayWindow::only_in_combat`]).
    pub in_combat: bool,
    /// CR 607.2d: what the choosing abilities of this program's card answer
    /// with.
    pub links: Links,
    /// CR 303.4: the source face is an Aura, so its host-departure trigger
    /// may read [`Ref::NEXT_OF_SOURCE`]. So may an activated ability whose
    /// cost exiled its permanent (CR 400.7j).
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
    /// CR 607.2d, 608.2d: a value of this kind an earlier choice named.
    Value(ValueKind),
    /// CR 614.12c: a printed word an earlier choice named.
    Word,
    /// CR 701.20a, 701.20e: the cards an inspection shows.
    Inspected,
    Pool,
    /// CR 608.2d: the players a player choice chose together; it denotes
    /// a group, never one player.
    Players,
    /// CR 701.38a-b: the ballots of a vote between `words` words, read only
    /// through `Amount::Votes`.
    Votes {
        words: usize,
    },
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
    /// Each pick or whole group a scan found named.
    pub(crate) target_uses: BTreeSet<TargetUse>,
    pub(crate) as_cast: BTreeSet<u8>,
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
            target_uses: BTreeSet::new(),
            as_cast: BTreeSet::new(),
            event_player: false,
            announced_x: false,
            tiers: Tiers::ALL,
        }
    }
}

/// The single scope-and-type checker for kernel nodes: `node` as a whole
/// program ([`check_next`]).
pub fn check(node: &Node, env: &Env<'_>) -> Result<DerivedRequirements, KirError> {
    check_next(node, env, &mut Names::default(), true)
}

/// `nested` for a delayed or reflexive program's body.
fn check_step(
    node: &Node,
    env: &Env<'_>,
    nested: bool,
    names: &mut Names,
    last: bool,
) -> Result<DerivedRequirements, KirError> {
    let mut walk = Walk::new(env);
    walk.names = std::mem::take(names);
    walk.nested_trigger = nested;
    walk.instruction(node, last)?;
    *names = std::mem::take(&mut walk.names);
    if node.uses_continuation() {
        walk.out.capabilities.insert(Capability::KernelControlV1);
        walk.out.tiers = Tiers::EXECUTES;
    }
    Ok(walk.out)
}

/// The objects a cost records as paid, by the terms that take chosen ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaidObjects {
    Terms {
        count: u8,
        /// A bit for each term that takes exactly one.
        single: u32,
        /// CR 400.7j: a bit for each term that puts what it takes into a
        /// public zone, where the invocation finds it.
        found: u32,
    },
    /// Admission of the whole definition decides it.
    Undecided,
}

impl PaidObjects {
    #[allow(non_upper_case_globals)]
    pub const None: Self = Self::Terms {
        count: 0,
        single: 0,
        found: 0,
    };

    pub(crate) fn of<'c>(costs: impl Iterator<Item = &'c crate::kir::Things>) -> Self {
        use crate::kir::Act;
        let (mut count, mut single, mut found) = (0, 0, 0);
        for cost in costs {
            single |= u32::from(cost.single()) << count;
            let public = matches!(cost.act, Act::Sacrifice | Act::Discard | Act::Exile);
            found |= u32::from(public) << count;
            count += 1;
        }
        Self::Terms {
            count,
            single,
            found,
        }
    }

    /// CR 601.2h: whether it records what `term` took, and whether that is
    /// one object. A cost of one term has no need to say which.
    fn took(self, term: Option<u8>) -> Option<bool> {
        match (self, term) {
            (Self::Undecided, _) => Some(true),
            (
                Self::Terms {
                    count: 1, single, ..
                },
                None,
            ) => Some(single == 1),
            (Self::Terms { count, single, .. }, Some(term)) if count > 1 && term < count => {
                Some(single >> term & 1 == 1)
            }
            _ => None,
        }
    }

    fn one(self, term: Option<u8>) -> bool {
        self.took(term) == Some(true)
    }

    /// CR 400.7j: whether the invocation finds what `term` took.
    fn finds(self, term: Option<u8>) -> bool {
        self.took(term).is_some()
            && match self {
                Self::Undecided => true,
                Self::Terms { found, .. } => found >> term.unwrap_or(0) & 1 == 1,
            }
    }
}

/// CR 608.2d: cards taken from a hand, a graveyard, the command zone or what
/// an earlier step moved, so not permanents.
struct CardPool {
    var: u32,
    /// They are in their owners' hands.
    hand: bool,
    /// CR 408.3: they are in the command zone.
    command: bool,
    /// An earlier step exiled them.
    exiled: bool,
    /// CR 110.2a: the one player who took them.
    taker: Option<PlayerExpr>,
    /// The one player whose zone they came from.
    owner: Option<PlayerExpr>,
    /// Only creature cards.
    creature: bool,
}

/// CR 401.4, 701.20e: whose cards an inspected variable shows, and to whom.
#[derive(Clone)]
struct InspectedZone {
    var: u32,
    player: PlayerExpr,
    /// CR 400.11: the private supply and its selected card.
    outside: bool,
    /// Their hand, not their library.
    hand: bool,
    /// CR 701.23a: every card of the zones, in no order.
    searched: bool,
    /// The one player who sees them; `None` when every player does.
    viewer: Option<PlayerExpr>,
}

struct Walk<'a, 'e> {
    env: &'a Env<'e>,
    /// Collect references only: no scope, kind or audit judgement.
    scan: bool,
    /// While proving a whole action, reject partial reads of this pick.
    required_target: Option<TargetUse>,
    /// Scan only: a body read a card linked to its source, or a value its
    /// source's other abilities chose or recorded ([`uses_links`]).
    reads_links: bool,
    /// Scan only: a body read [`Past::Linked`] ([`reads_linked_cards`]).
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
    /// When scanning, everything earlier that is read ([`past_reads`]).
    past_reads: BTreeSet<Past>,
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
    /// CR 608.2d: the cards enclosing choices and counts took.
    card_pools: Vec<CardPool>,
    /// Variables that hold at most one object, however they are chosen.
    single_vars: BTreeSet<u32>,
    /// CR 701.20a: inspected variables whose cards every player saw.
    shown_vars: BTreeSet<u32>,
    /// The enclosing public count, scoped to its body.
    counted_pool: Option<u32>,
    /// The enclosing binding of the source's linked exiled cards, whose
    /// owners ([`PlayerExpr::OwnerOf`]) its one creation names.
    linked_pool: Option<u32>,
    /// Singleton choices binding one side of this attachment (CR 608.2d).
    attachment_choices: Vec<u32>,
    /// CR 401.4: the one player's library or hand each inspected variable
    /// shows cards of, or a choice among them. That player owns the cards.
    inspected_zones: Vec<InspectedZone>,
    /// CR 406.3: inspected variables whose library cards only the
    /// controller looked at, and choices among them. The controller may go on
    /// looking at one exiled face down.
    looked: Vec<u32>,
    /// CR 701.40a, 701.40e: the member variables of an unshown library
    /// prefix being manifested one at a time, with the manifesting player.
    manifested: Vec<(u32, PlayerExpr)>,
    /// CR 701.62a: the actor of the enclosing manifest dread, who alone
    /// looks at and chooses among its cards.
    dread: Option<u32>,
    /// CR 608.2n: the instruction is the program's last and moves the
    /// resolving spell itself.
    departs: bool,
    player_filter: bool,
    /// Members bound by enclosing `PlayerExpr::Where` filters, the only
    /// binders a [`HistoryPlayer::BoundVar`] reads.
    filter_members: Vec<u32>,
    /// The entries saved before the node being checked.
    names: Names,
    /// Whether the node being checked is a member of a sequence, or inside
    /// one through single-child control bodies only, and so may read the
    /// entries saved before it.
    direct_sequence_member: bool,
    /// Whether the names are seen from a per-player `ForEach` body of a
    /// sequence member: only as settled result sets (CR 608.2c).
    member_steps: bool,
    /// Whether the node being checked is inside an iteration or choice body
    /// (`ForEach`, `Choose`, `Inspect`), which may perform it once per
    /// member or choice. A durable result's origin records only its node
    /// address (`Node::performed_once_at`), so it is admitted outside such
    /// bodies only.
    iterated: bool,
    /// The number being walked is read once for each thing its instruction
    /// acts on.
    recipient: bool,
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
    value_choice: Option<(u32, ValueKind)>,
    /// The enclosing choices that got one value from each player.
    each_values: Vec<u32>,
    /// CR 608.2d: the variable of the innermost resolution division whose
    /// body places (or moves) each chosen member's share.
    division: Option<u32>,
    out: DerivedRequirements,
}

/// One verb family's checker descriptor: everything the walk asks of a verb
/// of that family. [`Verb::family`] names each verb's family; a family's
/// module describes all of its verbs, so a new or extended verb is
/// described in that one module.
trait VerbDesc: Sync {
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

    fn capabilities(&self, verb: &Verb, out: &mut BTreeSet<Capability>);
}

fn verb_desc(verb: &Verb) -> &'static dyn VerbDesc {
    match verb.family() {
        VerbFamily::Player => &player::Player,
        VerbFamily::Play => &permit::Play,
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

fn scope<T>(detail: impl Into<String>) -> Result<T, KirError> {
    Err(KirError::Scope(detail.into()))
}
fn kind<T>(detail: impl Into<String>) -> Result<T, KirError> {
    Err(KirError::Type(detail.into()))
}

fn unaudited<T>(detail: impl Into<String>) -> Result<T, KirError> {
    Err(KirError::Unaudited(detail.into()))
}

impl<'a, 'e> Walk<'a, 'e> {
    fn new(env: &'a Env<'e>) -> Self {
        Self {
            env,
            scan: false,
            required_target: None,
            reads_links: false,
            linked_cards: false,
            reads_declaration: false,
            returned_member: None,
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
            single_vars: BTreeSet::new(),
            shown_vars: BTreeSet::new(),
            card_pools: vec![],
            counted_pool: None,
            linked_pool: None,
            attachment_choices: vec![],
            inspected_zones: vec![],
            looked: vec![],
            manifested: vec![],
            dread: None,
            departs: false,
            player_filter: false,
            filter_members: Vec::new(),
            names: Names::default(),
            direct_sequence_member: false,
            member_steps: false,
            iterated: false,
            recipient: false,
            repeated: false,
            random_value: false,
            value_choice: None,
            each_values: vec![],
            division: None,
            past_reads: BTreeSet::new(),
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

    /// Walks a number an instruction may read for each thing it acts on.
    fn per_recipient<R>(&mut self, walk: impl FnOnce(&mut Self) -> R) -> R {
        let outer = std::mem::replace(&mut self.recipient, true);
        let result = walk(self);
        self.recipient = outer;
        result
    }

    fn program(&mut self, program: &SpellProgram) -> Result<(), KirError> {
        let outer = self.names.kept();
        let count = program.instructions.len();
        let result = program.instructions.iter().enumerate().try_for_each(
            |(index, Instruction::Kernel { node, .. })| self.instruction(node, index + 1 == count),
        );
        self.names.leave(outer);
        result
    }

    /// One instruction of a program; `last` when none follows it.
    fn instruction(&mut self, node: &Node, last: bool) -> Result<(), KirError> {
        if !self.scan
            && let Some(crate::kir::LinkWrite::Join { kind, .. }) = node.write()
        {
            let valid = match kind {
                crate::kir::LinkKind::Paired => {
                    self.env.context == Context::Triggered
                        && [false, true].into_iter().any(|another| {
                            let (event, _, expected) = Node::pair_entry(another);
                            self.env.event == Some(&event) && *node == expected
                        })
                }
                crate::kir::LinkKind::Encoded => {
                    last && self.env.context == Context::Spell && *node == Node::encode_choice()
                }
            };
            if !valid {
                return unaudited("invalid relation producer");
            }
        }
        if let Some(link) = node.link() {
            let valid = match link {
                0 => {
                    matches!(self.env.context, Context::Activated | Context::Triggered)
                        && node.any_along(
                            crate::kir::Edges::RESOLUTION,
                            &mut |n| matches!(n, Node::Do(v) if v.exiles_cards()),
                        )
                }
                1 => {
                    self.env.context == Context::Triggered
                        && node.affects_target_player()
                        && (self.env.event).is_some_and(crate::kir::EventPattern::enters_itself)
                }
                _ => false,
            };
            if !self.scan && (!valid || self.env.granted) {
                return unaudited("unbound ability link");
            }
            self.out
                .capabilities
                .insert(crate::Capability::LinkedZoneReturnV1);
        }
        self.departs = last && node.spell_departure().is_some();
        let node = if node.write().is_some() && node.kept().is_none() {
            node.unnamed()
        } else {
            node
        };
        if self.gathers(node) {
            self.gathering(node)?;
        } else if node.kept().is_some() || self.joins(node) {
            self.member(node, false, last)?;
        } else {
            self.node(node, false)?;
        }
        self.names.begin();
        Ok(())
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
                        self.may_nest(verb)?;
                    }
                    desc.capabilities(verb, &mut self.out.capabilities);
                }
                Ok(())
            }
            Node::BindObjects { var, set, body } => self.bind_objects(*var, set, body),
            Node::Seq(nodes) => self.sequence(nodes, in_control, None),
            // CR 608.2c: only a sequence or a program names its members
            // ([`Walk::member`]).
            Node::Keep {
                id: Some(id), node, ..
            } if self.scan => {
                self.names.given.insert(*id);
                self.node(node, in_control)
            }
            Node::Keep {
                id: None,
                link: Some(_),
                node,
            } if self.scan => self.node(node, in_control),
            Node::Keep { .. } => scope("a name outside a sequence"),
            Node::Repeat { body, again, more } => {
                self.repeat(node, body, again, more.as_ref(), in_control)
            }
            Node::If {
                condition,
                then,
                otherwise,
            } => {
                let delay = !in_control && node.guarded_delay().is_some();
                // CR 608.2c, 608.2e: a half that is one action of several
                // players is performed across them, as it would be alone.
                let whole = |half: &Node| {
                    !in_control
                        && matches!(half, Node::ForEach { var, over: Domain::Players { .. }, body }
                            if signatures::distributes_player_actions(*var, body))
                };
                let nested = [
                    !delay && !whole(then),
                    !otherwise.as_deref().is_some_and(whole),
                ];
                self.if_node(condition, then, otherwise.as_deref(), nested)
            }
            Node::Optional {
                chooser,
                up_to,
                node: child,
            } => self.optional(chooser, *up_to, child),
            Node::Attempt { actor, node: child } => self.attempt(actor, child),
            Node::ForEach {
                var,
                over:
                    Domain::Objects {
                        set: SetExpr::TappedFor { .. },
                    },
                body,
            } => self.one_at_a_time(*var, body),
            Node::ForEach { var, body, .. } if let Some((_, set)) = node.returned_to_owners() => {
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
            Node::Pay(pay) => self.pay(pay),
            Node::Read { amount } => {
                self.amount(amount)?;
                self.counts(Read::SIGNED, amount)
            }
            Node::Delayed {
                ability,
                waits,
                take,
            } => self.delayed_node(ability, waits, take, in_control),
            Node::Reflexive { when, take, .. } => self.reflexive_node(node, when, take, in_control),
        }
    }

    /// Check a scoped verb against its evaluator signature or a native
    /// procedure’s operand and context requirements. Qualifying tiers are
    /// attached only after those requirements are proved.
    /// An evaluated verb's slots and quantity, then its family's audit.
    fn check_verb(&self, desc: &dyn VerbDesc, verb: &Verb) -> Result<Tiers, KirError> {
        let evaluated = verb.row().evaluated;
        if let Some((signature, operands)) = evaluated {
            self.check_signature(signature, operands)?;
        }
        desc.audit(self, verb, evaluated)
    }
}
