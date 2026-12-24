//! Wave W5 control: printed choices and conditions over complete steps.
//!
//! A printed sentence may wrap ordinary steps in control: "you may"
//! (an `optional` step or an `optional-group`), "unless [a player] pays"
//! and an "if"/"unless" condition. The typed core sentences lower through the
//! shared verb lowerers. Each control wraps the range of instructions its
//! steps produced, with chooser and condition paths in the printed AST:
//!
//! * CR 603.5, 608.2d: "may" is [`Node::Optional`]. Its chooser must be the
//!   ability's controller: a departed non-controlling chooser would need the
//!   CR 800.4g reassignment, which the continuation performs only for one
//!   chosen opponent's choice among options that remain. A target's
//!   controller may choose to search and shuffle their own library: that
//!   library leaves with them (CR 800.4a), so no reassigned choice acts.
//!   Its body is made of verbs whose feasibility the continuation decides
//!   before offering the choice ([`kir::optional_feasible`]; CR 701.26a:
//!   tapping a tapped permanent is impossible). Hidden hand and graveyard selection expresses the choice
//!   in the selection's own bounds, as do private looks and public reveals.
//! * CR 118.12a: a typed "unless [player] pays" sentence is
//!   [`Node::UnlessPays`] for mana, life or a single artifact discard.
//! * CR 118.12, 608.2c: the typed "[player] may pay [cost]. If they
//!   do/don't, ..." pair is [`Node::IfPays`] / [`Node::UnlessPays`] over
//!   the next sentence.
//!   A controller's optional sacrifice of one creature uses the same route.
//! * CR 614.15: a typed "instead" alternative to one step, announcing and
//!   binding nothing the step does not by the block account's answer for
//!   each reference, is one [`Node::If`] with both branches; no later step
//!   reads either (`self_replacement_read`). Its condition may read the
//!   instruction's own announced target now when no earlier step may have
//!   moved any object and neither branch acts beyond that target.
//! * CR 608.2c: typed "if"/"unless" is [`Node::If`] over a condition the
//!   continuation evaluates on resolution: counts of permanents a player
//!   controls (CR 109.5), exact turn history for graveyard casts and
//!   activations (CR 601.2i, 602.2b), and Boolean combinations.
//!
//! A wrapped step whose instruction range is empty, partially overlapping
//! ranges, a chooser or payer the resolution does not bind to a kernel
//! player, and any condition outside these rows reject under
//! `compose.control:<detail>`. "If you do / don't" reads the decision of
//! the immediately preceding optional step or resolution payment
//! ([`Cond::Past`], CR 118.12); any other dependent clause rejects under
//! `compose.control:you_do`. A destroy step uses its checked optional-target
//! procedure.
//!
//! Pinned Comprehensive Rules 2026-11-06:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use ast::PlayerFilterPrecedingAction as Outcome;
use kir::{Cmp, Cond, Node, Ref, ResolutionCost};
use resolution::vocabulary::{RefEntry, ResolvedRef};

/// The typed actions whose generic may reaches the shared resolution-control
/// check, as `(optional, decided_by)` field accesses.
macro_rules! may_fields {
    ($step:expr, $effect:ident => $fields:expr, $other:expr) => {{
        use ast::Effect as E;
        match $step {
            E::AddMana($effect) => $fields,
            E::Attach($effect) => $fields,
            E::Blight($effect) => $fields,
            E::CardType($effect) => $fields,
            E::Clash($effect) => $fields,
            E::Choice($effect) => $fields,
            E::Connive($effect) => $fields,
            E::CopyCard($effect) => $fields,
            E::Counter($effect) => $fields,
            E::CreateToken($effect) => $fields,
            E::CreatureType($effect) => $fields,
            E::Damage($effect) => $fields,
            E::DeclareTarget($effect) => $fields,
            E::Discard($effect) => $fields,
            E::DistributeCounters($effect) => $fields,
            E::Exile($effect) => $fields,
            E::GainAbilities($effect) => $fields,
            E::GainControl($effect) => $fields,
            E::GetCounters($effect) => $fields,
            E::Goad($effect) => $fields,
            E::LookAt($effect) => $fields,
            E::LoseAbilities($effect) => $fields,
            E::MoveCounters($effect) => $fields,
            E::MoveZone($effect) => $fields,
            E::Pump($effect) => $fields,
            E::PutCounters($effect) => $fields,
            E::RemoveCounters($effect) => $fields,
            E::ReturnToHand($effect) => $fields,
            E::Reveal($effect) => $fields,
            E::Sacrifice($effect) => $fields,
            E::Search($effect) => $fields,
            E::Shuffle($effect) => $fields,
            E::ShuffleIntoLibrary($effect) => $fields,
            E::SwitchPt($effect) => $fields,
            E::Variant25($effect) => $fields,  // transform
            E::Variant52($effect) => $fields,  // keyword action
            E::Variant105($effect) => $fields, // tap / untap
            E::Variant111($effect) => $fields, // scry / surveil
            _ => $other,
        }
    }};
}

mod accept;
mod apply;
mod condition;
mod group_may;
mod instead;
mod optional;
mod payments;
mod peel;
mod wrapping;

use crate::references::PaymentX;
use apply::give;
pub(super) use apply::{admitted, apply, bind_counted, capture_scope, counted_operand};
pub(super) use condition::compare_fixed;
use condition::{OwnRead, Siblings, acts_only_on, negates_target};
pub(crate) use condition::{decision_read, decision_sentence, required_action};
pub(super) use instead::by_cost;
pub(crate) use instead::doubled_damage;
use instead::{Instead, instead, names_only_the_originals, names_result_of, referent, sides};
pub(super) use optional::keeps_objects;
use optional::{may_move, on_decline};
pub(crate) use optional::{optional, optional_or, with_decider};
pub(super) use payments::{capped_payment, sentence_payment, sole_payment_x};
use payments::{payment_x, reads_x};
use peel::Repeat;
use peel::pays_x;
pub(crate) use peel::{announced_decider, may_decider, reflexive_sacrifice};
pub(super) use peel::{
    exile_payment, pays_defined_x, peel, peel_at, peel_branch, peel_triggered, tests_chosen,
};

fn reject<T>(detail: &str) -> Result<T, Failure> {
    Err(unsupported("compose.control", detail))
}

/// One printed control construct from core step `start` of core sentence
/// `sentence` to before step `end` of sentence `last`. `depth` orders wraps over the same range: a
/// sentence condition encloses a group, which encloses a step choice.
#[derive(Clone, Debug)]
struct Wrap<'e> {
    sentence: usize,
    start: usize,
    last: usize,
    end: usize,
    depth: u8,
    kind: Kind<'e>,
}

/// The printed nodes a wrap reads are the block's own (installed) nodes.
#[derive(Clone, Debug)]
enum Kind<'e> {
    /// The chooser's printed player path, or the imperative "you".
    Optional { who: Option<String> },
    /// CR 118.12: a required action at `path` whose outcome is read.
    Attempt { path: String },
    /// `path` points to the condition in the printed reference account.
    Condition {
        path: String,
        condition: &'e ast::Condition,
        unless: bool,
        otherwise: Option<ast::SentenceOtherwiseOn>,
    },
    /// The exact preceding typed payment and its printed reference paths.
    Pays {
        path: String,
        step: PaymentStep<'e>,
        outcome: Outcome,
        /// The reader's condition path and printed decider (implicit for "you").
        reader: String,
        who: Option<&'e ast::PlayerRef>,
        otherwise: Option<ast::SentenceOtherwiseOn>,
    },
    UnlessPays {
        path: String,
        condition: &'e ast::ConditionPays,
    },
    /// CR 608.2d: "unless [a player] has [it] deal N damage to them", or "if a
    /// player does".
    Accepts {
        path: String,
        condition: &'e ast::ConditionHasDamageDealt,
        unless: bool,
    },
    /// The step's original instructions precede its replacement's.
    Instead {
        path: String,
        condition: &'e ast::Condition,
        /// CR 608.2c-d: the controller may choose the alternative.
        choice: bool,
    },
    /// Keep one printed branch together, including its own control.
    Branch,
}

#[derive(Clone, Copy, Debug)]
enum PaymentStep<'e> {
    Pay(&'e ast::EffectPayCost),
    Sacrifice(&'e ast::EffectSacrifice),
    Exile,
}

impl PaymentStep<'_> {
    /// CR 118.12: a mandatory payment must start if possible.
    fn required(self) -> bool {
        match self {
            Self::Pay(_) => false,
            Self::Sacrifice(sacrifice) => sacrifice.optional.is_none(),
            Self::Exile => true,
        }
    }
}

/// A block's sentences with their control peeled off.
pub(super) struct Peeled<'e> {
    /// The core sentences: printed steps, groups flattened, without
    /// control. Each step is a registered copy of its printed step.
    pub sentences: crate::references::Copied<Vec<ast::Sentence>>,
    wraps: Vec<Wrap<'e>>,
    repeat: Option<Repeat<'e>>,
}

impl Peeled<'_> {
    pub(super) fn is_plain(&self) -> bool {
        self.wraps.is_empty() && self.repeat.is_none()
    }

    /// CR 608.2d, 118.12: no repeat, and only choices, payments and what
    /// reads them ("you may", "unless [a player] pays", "if you do"): what a
    /// spell's mode admits.
    pub(super) fn choices_only(&self) -> bool {
        self.repeat.is_none()
            && self.wraps.iter().all(|wrap| match wrap.kind {
                Kind::Optional { .. }
                | Kind::Attempt { .. }
                | Kind::Pays { .. }
                | Kind::UnlessPays { .. }
                | Kind::Accepts { .. } => true,
                Kind::Condition { condition, .. } => decision_read(condition).is_some(),
                Kind::Instead { .. } | Kind::Branch => false,
            })
    }
}

/// What lowering a block's peeled control needs from its block.
pub(super) struct Site<'a> {
    pub resolution: &'a resolution::Resolution,
    pub index: usize,
    /// The printed (pre-canonical) typed block: operands and instruction paths.
    pub typed: &'a ast::Ability,
    pub context: Context,
    /// The spell's only optional cost is one an earlier sentence prints.
    pub optional_sentence: bool,
    /// The block's bound-variable ids.
    pub vars: &'a VarIds,
    /// A non-modal triggered block's lowered event and functioning zone,
    /// which let a resolving "if" read the ability's own source.
    pub trigger: Option<Trigger>,
}

/// CR 113.6, 603.2: what a triggered block's lowered event proves about its
/// source.
#[derive(Clone, Copy)]
pub(super) struct Trigger {
    pub roles: crate::operands::EventRoles,
    pub zone: mtg_contracts::FunctioningZone,
}
