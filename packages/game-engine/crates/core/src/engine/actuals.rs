//! Canonical actuals (E1): one typed record per member of each rules
//! occurrence, written once at publication and read by history, trigger
//! matching, delayed watchers and mana reversal. It records creation,
//! battlefield entry, movement, counters, discard (including cycling),
//! sacrifice, mill, life changes, tap status, draw instructions and draw
//! attempts and damage. Damage facts freeze the source, combat kind, amount
//! and replacement prefix. Only a positive, settled hit is damage dealt.
//! The runtime invariants in `docs/game-engine-architecture.md#runtime-invariants` own the
//! contract. CR 111.1-2, 111.13, 119.2–10, 120.4b, 120.8, 121.2, 121.6, 400.7, 508.1f, 603.2c, 603.6a,
//! 603.10a, 700.4, 701.9, 701.17, 701.21, 701.26, 702.29, 734.1:
//! <https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt>
//!
//! - `counters`: committed counter-change accounting, damage-placement checks, and placement routes.
//! - `occurrence`: occurrence-to-actuals construction (`occurrence_actuals`) and replacement lineage.
//! - `history`: history reduction from committed actuals (`reduce_history`, `exiling_instruction`).
//! - `publish`: settlement publication (`publish_actuals`), visibility ordering, and graveyard arrivals.
use super::*;
use history_query::{HistoryLedger, HistoryRecord};
use mtg_contracts::kir::CounterKind;
use tokens::TokenTemplate;

mod counters;
mod history;
mod occurrence;
mod publish;

pub(super) use publish::unordered_visibility_order;

/// One semantic member of an occurrence. Member indices carry no public
/// order; they only distinguish simultaneous members of one occurrence.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventId {
    pub occurrence: OccurrenceId,
    pub member: u32,
}

/// The `Simultaneous` group node whose members share one common prior.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct GroupId {
    pub batch: u64,
    pub path: Vec<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum FacetKind {
    Moved,
    Created,
    Entered,
    Counters,
    Life,
    TapStatus,
    ManaProduced,
    ZoneAction,
    Mill,
    KeywordAction,
    DrawInstruction,
    Draw,
    Damage,
    StaticApplied,
}

/// One facet of one event; it resolves against the published actuals, with
/// or without tracing.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ActualRef {
    pub event: EventId,
    pub facet: FacetKind,
}

/// What a cost paid for (CR 118.11, 606.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CostOf {
    Spell,
    Activation,
    ManaAbility,
    Loyalty,
    Resolution,
    Entry,
}

/// The root that answers cost accounting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Root {
    Cost(CostOf),
    Effect,
    TurnBased,
    StateBased,
    SpecialAction,
    Rule,
}

/// The resolving instruction an effect-rooted actual came from. Stage 1's
/// resolving-frame `StepInstance` replaces it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StepRef {
    pub invocation: StackId,
    pub cursor: u32,
    pub block: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Origin {
    pub root: Root,
    pub invocation: Option<StackId>,
    pub step: Option<StepRef>,
    /// The payment term within an ordered cost (E2).
    pub term: Option<u32>,
}

/// One replacement instance (CR 614.5, 616.1). Two copies of a static ability
/// are distinct instances.
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "by", rename_all = "snake_case", deny_unknown_fields)]
pub enum ReplacementKey {
    /// A printed static ability or an effect an instruction installed.
    Effect { effect: EffectKey },
    /// A game rule about a zone change.
    Rule { rule: MoveRule },
}

impl ReplacementKey {
    pub fn static_ability(source: ObjectId, ability: u32) -> Self {
        Self::Effect {
            effect: EffectKey::StaticAbility { source, ability },
        }
    }

    /// The permanent or card whose static ability this is, and its index
    /// among that object's current static abilities.
    pub fn as_static(&self) -> Option<(ObjectId, u32)> {
        match self {
            Self::Effect {
                effect: EffectKey::StaticAbility { source, ability },
            } => Some((*source, *ability)),
            _ => None,
        }
    }
}

/// The proposal, its original fact and the replacements applied in order;
/// the last application is the immediate producer (CR 614.16). E2's
/// pre-commit protocol records it; E1 actuals carry none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lineage {
    pub proposal: OccurrenceId,
    pub original: Box<ProposedEvent>,
    pub applied: Vec<ReplacementKey>,
    /// A resolved replacement effect, such as a consumed regeneration shield.
    pub resolved_effect: Option<EffectId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveKind {
    /// Put into the destination by an effect, cost, action or rule.
    Put,
    /// CR 608.3: a resolving permanent spell, or its copy, became a permanent.
    Resolved { stack_id: StackId },
}

/// CR 122.1: a counter belongs to a particular incarnation or player.
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "holder", rename_all = "snake_case", deny_unknown_fields)]
pub enum CounterHolder {
    /// CR 108.4a: an exiled card answers with its owner. The placer
    /// is established separately by the counter operation.
    Object {
        object: ObjectId,
        controller: PlayerId,
    },
    Player {
        player: PlayerId,
    },
}

/// The operation that proved the placer of a committed counter addition.
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CounterPlacementRoute {
    Instruction,
    MainPhaseLore,
    Entry,
    /// CR 614.1e, 702.37b: put as the permanent turned face up.
    TurnUp,
    Cost,
    Damage,
}

/// The settled change of one kind on one holder. The prior is zero on
/// entry (CR 122.6, 400.7); the entry link names the new incarnation's event.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CounterChange {
    pub holder: CounterHolder,
    pub counter: CounterKind,
    pub previous: Quantity,
    pub current: Quantity,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub placed_by: Vec<PlayerId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub with_entry: Option<EventId>,
}

impl CounterChange {
    pub fn delta(&self) -> Quantity {
        let mut delta = self.current.clone();
        delta.subtract(&self.previous);
        delta
    }

    /// CR 122.7: compare the balances of the actual change.
    pub(super) fn crosses(&self, threshold: u32, increasing: bool) -> bool {
        let threshold = Quantity::from(i64::from(threshold));
        if increasing {
            self.previous < threshold && self.current >= threshold
        } else {
            self.current < threshold && self.previous >= threshold
        }
    }
}

/// A settled life change. Damage and lifelink retain their cause on the
/// containing member, and each lifelink source produces its own gain.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LifeChange {
    pub player: PlayerId,
    pub previous: Quantity,
    pub current: Quantity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<ObjectId>,
}

/// The action that caused a movement (CR 701.9, 701.17, 701.21, 702.29).
/// A cycle is one discard with an additional predicate on that same member.
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum ZoneAction {
    Discard { player: PlayerId, cycled: bool },
    Sacrifice { player: PlayerId },
    Mill { player: PlayerId },
}

impl LifeChange {
    pub fn amount(&self) -> Quantity {
        let (mut greater, lesser) = if self.current > self.previous {
            (self.current.clone(), &self.previous)
        } else {
            (self.previous.clone(), &self.current)
        };
        greater.subtract(lesser);
        greater
    }
}

/// Settlement of one CR 121.2 attempt. Only a completed draw counts for
/// draw triggers. A replaced draw may still have a movement facet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawStatus {
    Completed,
    Replaced,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Facet {
    /// A committed change of zone. Retain the same receipt as the
    /// transaction, with pre-move facts for CR 603.10a lookback.
    Moved {
        change: MoveOutcome,
        prior: Option<Box<ObjectBefore>>,
        how: MoveKind,
    },
    /// CR 800.4a: an object owned by a departing player leaves the game.
    LeftGame {
        object: ObjectId,
        prior: Option<Box<ObjectBefore>>,
        from: Zone,
        owner: PlayerId,
    },
    /// CR 111.1-2: a token the creating player created. A resolving
    /// permanent-spell copy becomes a token without being created (CR 111.13).
    Created {
        creator: PlayerId,
        recipe: Box<TokenTemplate>,
        invocation: Option<StackId>,
    },
    /// CR 603.6a: the resulting battlefield incarnation.
    Entered {
        object: ObjectId,
        controller: PlayerId,
        tapped: bool,
        token: bool,
        attached_to: Option<AttachmentHost>,
        face: CardFace,
    },
    Counters(CounterChange),
    Life(LifeChange),
    TapStatus {
        object: ObjectId,
        tapped: bool,
        before: Box<ObjectBefore>,
    },
    /// CR 106.3, 106.12: the entire positive bundle is one member.
    ManaProduced {
        recipient: PlayerId,
        production: Box<ManaProductionFacts>,
    },
    ZoneAction(ZoneAction),
    Mill {
        player: PlayerId,
        count: usize,
    },
    /// CR 701.25c-d: one completed keyword action.
    KeywordAction {
        player: PlayerId,
        action: mtg_contracts::kir::KeywordAction,
        completion: Option<Box<CompletedAction>>,
    },
    DrawInstruction {
        player: PlayerId,
        count: Quantity,
    },
    Draw {
        player: PlayerId,
        status: DrawStatus,
    },
    /// CR 120.4b, 120.8: a positive hit after replacement and prevention.
    /// The frozen assignment and the ordered applications identify what
    /// changed without treating a fully prevented attempt as dealt damage.
    Damage {
        transaction: DamageTransactionId,
        kind: DamageKind,
        hit: Box<ActualDamage>,
        // Projection of the occurrence's existing damage-time receipt.
        resolving_source: Option<Box<ObjectBefore>>,
        assigned: Quantity,
        replacements: Vec<EffectKey>,
        /// CR 120.3b,d: dealt as poison or -1/-1 counters.
        counters: bool,
    },
    /// CR 603.11, 607.2a: `object`'s own static ability `ability` applied
    /// to it: madness exiled it (CR 702.35a).
    StaticApplied {
        object: ObjectId,
        ability: u32,
    },
}

impl Facet {
    pub fn kind(&self) -> FacetKind {
        match self {
            Self::Moved { .. } | Self::LeftGame { .. } => FacetKind::Moved,
            Self::Created { .. } => FacetKind::Created,
            Self::Entered { .. } => FacetKind::Entered,
            Self::Counters(_) => FacetKind::Counters,
            Self::Life(_) => FacetKind::Life,
            Self::TapStatus { .. } => FacetKind::TapStatus,
            Self::ManaProduced { .. } => FacetKind::ManaProduced,
            Self::ZoneAction(_) => FacetKind::ZoneAction,
            Self::Mill { .. } => FacetKind::Mill,
            Self::KeywordAction { .. } => FacetKind::KeywordAction,
            Self::DrawInstruction { .. } => FacetKind::DrawInstruction,
            Self::Draw { .. } => FacetKind::Draw,
            Self::Damage { .. } => FacetKind::Damage,
            Self::StaticApplied { .. } => FacetKind::StaticApplied,
        }
    }
}

/// One member of a rules occurrence, with at most one facet per kind, so an
/// entry counts once whether it arrived by move or by creation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Actual {
    pub id: EventId,
    pub group: Option<GroupId>,
    pub cause: BatchCause,
    pub origin: Origin,
    pub lineage: Option<Lineage>,
    pub facets: Vec<Facet>,
    placement_route: Option<CounterPlacementRoute>,
}

impl Actual {
    pub fn counters(&self) -> Option<&CounterChange> {
        match self.facet(FacetKind::Counters) {
            Some(Facet::Counters(change)) => Some(change),
            _ => None,
        }
    }

    pub fn facet(&self, kind: FacetKind) -> Option<&Facet> {
        self.facets.iter().find(|facet| facet.kind() == kind)
    }

    pub fn reference(&self, kind: FacetKind) -> Option<ActualRef> {
        self.facet(kind).map(|_| ActualRef {
            event: self.id.clone(),
            facet: kind,
        })
    }

    /// CR 614.16: an effect root, or any applied replacement.
    pub fn produced_by_effect(&self) -> bool {
        self.origin.root == Root::Effect
            || self.lineage.as_ref().is_some_and(|lineage| {
                !lineage.applied.is_empty() || lineage.resolved_effect.is_some()
            })
            || matches!(
                self.facet(FacetKind::Moved),
                Some(Facet::Moved { change, .. }) if change.redirect.is_some()
            )
    }

    /// The entered incarnation, when this member entered the battlefield.
    pub fn entrant(&self) -> Option<ObjectId> {
        match self.facet(FacetKind::Entered)? {
            Facet::Entered { object, .. } => Some(*object),
            _ => None,
        }
    }

    /// The prior row of a permanent that left the battlefield, and whether
    /// it was put into a graveyard (CR 700.4).
    pub fn departure(&self) -> Option<(&ObjectBefore, bool)> {
        match self.facet(FacetKind::Moved)? {
            Facet::Moved {
                change,
                prior: Some(prior),
                ..
            } if change.from == Zone::Battlefield && change.destination != Zone::Battlefield => {
                Some((prior, matches!(change.destination, Zone::Graveyard { .. })))
            }
            Facet::LeftGame {
                prior: Some(prior), ..
            } => Some((prior, false)),
            _ => None,
        }
    }

    /// Borrow the committed zone-change receipt of this member.
    pub fn zone_change(&self) -> Option<&MoveOutcome> {
        match self.facet(FacetKind::Moved)? {
            Facet::Moved { change, .. } => Some(change),
            _ => None,
        }
    }
}

impl ActualRef {
    /// Resolve against published actuals, with or without tracing.
    pub fn resolve<'a>(&self, actuals: &'a [Actual]) -> Option<&'a Facet> {
        actuals
            .iter()
            .find(|actual| actual.id == self.event)?
            .facet(self.facet)
    }
}

/// Exact history rows produced by committed actuals, also used by CR 734.1
/// to remove only the history made by a reversed payment.
#[mtg_de::via_value]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LedgerDelta {
    pub records: Vec<HistoryRecord>,
}

impl LedgerDelta {
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    fn merge(&mut self, later: &Self) {
        self.records.extend_from_slice(&later.records);
    }

    pub(super) fn apply(&self, history: &mut HistoryLedger) {
        for record in &self.records {
            history.push(record.clone());
        }
    }

    pub(super) fn check_holds(&self, history: &HistoryLedger) -> Result<(), String> {
        let mut after = 0;
        for expected in &self.records {
            let offset = history.records[after..]
                .iter()
                .position(|actual| &**actual == expected)
                .ok_or("history delta names an absent row")?;
            after += offset + 1;
        }
        Ok(())
    }

    pub(super) fn revert(&self, history: &mut HistoryLedger) -> Result<(), String> {
        self.check_holds(history)?;
        history.records.retain(|row| !self.records.contains(&**row));
        Ok(())
    }
}

#[derive(Clone, Debug, Default)]
pub struct ActualJournal {
    /// Every published member, and one member-0 identity for each occurrence
    /// of a family still on its `EventFacts` boundary.
    pub events: Vec<EventId>,
    pub actuals: Vec<Actual>,
    pub ledger: LedgerDelta,
}

impl Origin {
    fn of(cause: &BatchCause, state: &RulesTxn) -> Self {
        use BatchCause as C;
        let (root, invocation) = match cause {
            C::AbilityActivation { stack_id, .. } => {
                (Root::Cost(CostOf::Activation), Some(*stack_id))
            }
            C::ManaActivation { .. } => (Root::Cost(CostOf::ManaAbility), None),
            C::Payment { stack_id, .. } => (
                Root::Cost(
                    if state
                        .state
                        .rules
                        .stack
                        .iter()
                        .any(|s| s.id == *stack_id && s.kind.is_spell())
                    {
                        CostOf::Spell
                    } else {
                        CostOf::Activation
                    },
                ),
                Some(*stack_id),
            ),
            C::Instruction { stack_id, .. } | C::InstructionDraw { stack_id, .. } => {
                (Root::Effect, Some(*stack_id))
            }
            C::Combat | C::Cleanup | C::TurnProgression | C::UntapStep | C::PrecombatMainLore => {
                (Root::TurnBased, None)
            }
            C::DrawStep { .. } => (Root::TurnBased, None),
            C::StateBased | C::DeathtouchCheck | C::CommanderReturn => (Root::StateBased, None),
            C::LandPlay { .. } | C::SpecialAction { .. } => (Root::SpecialAction, None),
            C::Casting { stack_id, .. }
            | C::CastReversal { stack_id, .. }
            | C::SpellCompletion { stack_id, .. } => (Root::Rule, Some(*stack_id)),
            C::Setup
            | C::DayNight
            | C::Departure { .. }
            | C::ControlReconciliation
            | C::RevealAsDrawn { .. }
            | C::Fixture => (Root::Rule, None),
            C::LinkedReturn | C::TriggeredMana { .. } => (Root::Effect, None),
        };
        let step = match cause {
            C::Instruction {
                stack_id,
                cursor,
                source_block,
                ..
            }
            | C::InstructionDraw {
                stack_id,
                cursor,
                source_block,
                ..
            } => Some(StepRef {
                invocation: *stack_id,
                cursor: *cursor,
                block: *source_block,
            }),
            _ => None,
        };
        Self {
            root,
            invocation,
            step,
            term: None,
        }
    }
}

impl RulesTxn {
    /// Run `f` with a journal open, returning what it published. An
    /// enclosing journal also receives everything.
    #[inline]
    pub(super) fn with_actual_journal<T>(
        &mut self,
        f: impl FnOnce(&mut Self) -> Result<T, String>,
    ) -> Result<(T, ActualJournal), String> {
        with_actual_journal(self, f)
    }
}

fn with_actual_journal<T>(
    txn: &mut RulesTxn,
    f: impl FnOnce(&mut RulesTxn) -> Result<T, String>,
) -> Result<(T, ActualJournal), String> {
    let outer = txn.actual_journal.replace(Box::default());
    let result = f(txn);
    let inner = std::mem::replace(&mut txn.actual_journal, outer).unwrap_or_default();
    let result = result?;
    if let Some(outer) = txn.actual_journal.as_deref_mut() {
        outer.events.extend(inner.events.iter().cloned());
        outer.actuals.extend(inner.actuals.iter().cloned());
        outer.ledger.merge(&inner.ledger);
    }
    Ok((result, *inner))
}
