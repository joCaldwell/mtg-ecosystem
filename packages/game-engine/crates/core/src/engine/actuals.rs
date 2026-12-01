//! Canonical actuals (E1): one typed record per member of each rules
//! occurrence, written once at publication and read by history, trigger
//! matching, delayed watchers and mana reversal. It records creation,
//! battlefield entry, movement, counters, discard (including cycling),
//! sacrifice, mill, life changes, tap status, draw instructions and draw
//! attempts and damage. Damage facts freeze the source, combat kind, amount
//! and replacement prefix. Only a positive, settled hit is damage dealt.
//! The runtime invariants in `docs/game-engine-architecture.md#runtime-invariants` own the
//! contract. CR 111.1-2, 111.13, 119.2–10, 120.4b, 120.8, 121.2, 121.6, 400.7, 508.1f, 603.2c, 603.6a,
//! 603.10a, 700.4, 701.9, 701.17, 701.21, 701.26, 702.29, 733.1:
//! <https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt>
use super::*;
use mtg_contracts::kir::CounterKind;
use tokens::TokenTemplate;
use triggers::TurnCastHistory;

/// One semantic member of an occurrence. Member indices carry no public
/// order; they only distinguish simultaneous members of one occurrence.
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
    ZoneAction,
    Mill,
    DrawInstruction,
    Draw,
    Damage,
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

/// One applied replacement instance (CR 614.5, 616.1): a static ability of
/// one permanent, so two copies of a static ability are distinct instances.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReplacementKey {
    pub source: ObjectId,
    pub ability: u32,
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "holder", rename_all = "snake_case", deny_unknown_fields)]
pub enum CounterHolder {
    Permanent {
        object: ObjectId,
        controller: PlayerId,
    },
    Player {
        player: PlayerId,
    },
}

/// The settled change of one kind on one holder. The prior is zero on
/// entry (CR 122.6, 400.7); the entry link names the new incarnation's event.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CounterChange {
    pub holder: CounterHolder,
    pub counter: CounterKind,
    pub previous: Quantity,
    pub current: Quantity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub placed_by: Option<PlayerId>,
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
    },
    ZoneAction(ZoneAction),
    Mill {
        player: PlayerId,
        count: usize,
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
        assigned: Quantity,
        replacements: Vec<EffectKey>,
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
            Self::ZoneAction(_) => FacetKind::ZoneAction,
            Self::Mill { .. } => FacetKind::Mill,
            Self::DrawInstruction { .. } => FacetKind::DrawInstruction,
            Self::Draw { .. } => FacetKind::Draw,
            Self::Damage { .. } => FacetKind::Damage,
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

/// One seat's change to the per-turn ledger: counts added, and flags this
/// change first set relative to the ledger before it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeatDelta {
    pub seat: PlayerId,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub permanent_left: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub creature_died: bool,
    #[serde(default, skip_serializing_if = "state::is_zero_count")]
    pub artifacts_entered: u32,
    #[serde(default, skip_serializing_if = "state::is_zero_count")]
    pub creatures_entered: u32,
    #[serde(default, skip_serializing_if = "state::is_zero_count")]
    pub nonlands_entered: u32,
    #[serde(default, skip_serializing_if = "state::is_zero_count")]
    pub tokens_created: u32,
    #[serde(default, skip_serializing_if = "state::is_zero_count")]
    pub life_gains: u32,
    #[serde(default, skip_serializing_if = "tokens::quantity_is_zero")]
    pub life_gained: Quantity,
    #[serde(default, skip_serializing_if = "tokens::quantity_is_zero")]
    pub life_lost: Quantity,
    #[serde(default, skip_serializing_if = "state::is_zero_count")]
    pub cycles: u32,
    #[serde(default, skip_serializing_if = "state::is_zero_count")]
    pub draws: u32,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub combat_damage_sources: BTreeSet<ObjectId>,
}
impl SeatDelta {
    fn new(seat: PlayerId) -> Self {
        Self {
            seat,
            permanent_left: false,
            creature_died: false,
            artifacts_entered: 0,
            creatures_entered: 0,
            nonlands_entered: 0,
            tokens_created: 0,
            life_gains: 0,
            life_gained: Quantity::zero(),
            life_lost: Quantity::zero(),
            cycles: 0,
            draws: 0,
            combat_damage_sources: BTreeSet::new(),
        }
    }
    fn is_empty(&self) -> bool {
        *self == Self::new(self.seat)
    }
}

fn q(n: u32) -> Quantity {
    Quantity::from(i64::from(n))
}

/// The history reducer's result for one publication, or the fold of
/// several. Its exact inverse undoes it (CR 733.1).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LedgerDelta {
    /// One row per changed seat, in seat order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub seats: Vec<SeatDelta>,
}
impl LedgerDelta {
    pub fn is_empty(&self) -> bool {
        self.seats.is_empty()
    }
    fn seat(&mut self, seat: PlayerId) -> &mut SeatDelta {
        let at = match self.seats.binary_search_by_key(&seat, |row| row.seat) {
            Ok(at) => at,
            Err(at) => {
                self.seats.insert(at, SeatDelta::new(seat));
                at
            }
        };
        &mut self.seats[at]
    }
    fn count(n: &mut u32) -> Result<(), String> {
        *n = n.checked_add(1).ok_or("turn history count limit")?;
        Ok(())
    }
    /// Fold a later delta into this one.
    pub(super) fn merge(&mut self, later: &LedgerDelta) -> Result<(), String> {
        for row in &later.seats {
            let into = self.seat(row.seat);
            into.permanent_left |= row.permanent_left;
            into.creature_died |= row.creature_died;
            for (a, b) in [
                (&mut into.artifacts_entered, row.artifacts_entered),
                (&mut into.creatures_entered, row.creatures_entered),
                (&mut into.nonlands_entered, row.nonlands_entered),
                (&mut into.tokens_created, row.tokens_created),
                (&mut into.life_gains, row.life_gains),
                (&mut into.cycles, row.cycles),
                (&mut into.draws, row.draws),
            ] {
                *a = a.checked_add(b).ok_or("turn history count limit")?;
            }
            into.life_gained.add(&row.life_gained);
            into.life_lost.add(&row.life_lost);
            into.combat_damage_sources
                .extend(row.combat_damage_sources.iter().copied());
        }
        Ok(())
    }
    pub(super) fn apply(&self, history: &mut [TurnCastHistory; 4]) -> Result<(), String> {
        for row in &self.seats {
            let h = history
                .get_mut(row.seat.0 as usize)
                .ok_or("invalid turn history seat")?;
            h.permanent_left |= row.permanent_left;
            h.creature_died |= row.creature_died;
            h.artifacts_entered.add(&q(row.artifacts_entered));
            h.creatures_entered.add(&q(row.creatures_entered));
            h.nonlands_entered.add(&q(row.nonlands_entered));
            h.tokens_created = h
                .tokens_created
                .checked_add(row.tokens_created)
                .ok_or("token history count limit")?;
            h.life_gains = h
                .life_gains
                .checked_add(row.life_gains)
                .ok_or("turn history count limit")?;
            h.life_gained.add(&row.life_gained);
            h.life_lost.add(&row.life_lost);
            h.cycles = h
                .cycles
                .checked_add(row.cycles)
                .ok_or("turn history count limit")?;
            h.draws = h
                .draws
                .checked_add(row.draws)
                .ok_or("turn history count limit")?;
            h.combat_damage_sources
                .extend(row.combat_damage_sources.iter().copied());
        }
        Ok(())
    }
    /// CR 733.1: the exact inverse. Every fact this delta recorded must
    /// still hold.
    pub(super) fn revert(&self, history: &mut [TurnCastHistory; 4]) -> Result<(), String> {
        self.check_holds(history)?;
        for row in &self.seats {
            let h = &mut history[row.seat.0 as usize];
            h.permanent_left &= !row.permanent_left;
            h.creature_died &= !row.creature_died;
            h.artifacts_entered.subtract(&q(row.artifacts_entered));
            h.creatures_entered.subtract(&q(row.creatures_entered));
            h.nonlands_entered.subtract(&q(row.nonlands_entered));
            h.tokens_created -= row.tokens_created;
            h.life_gains -= row.life_gains;
            h.life_gained.subtract(&row.life_gained);
            h.life_lost.subtract(&row.life_lost);
            h.cycles -= row.cycles;
            h.draws -= row.draws;
            h.combat_damage_sources
                .retain(|source| !row.combat_damage_sources.contains(source));
        }
        Ok(())
    }
    /// Seats are distinct, rows non-empty and every recorded fact holds.
    pub(super) fn check_holds(&self, history: &[TurnCastHistory; 4]) -> Result<(), String> {
        let le = |n: u32, have: &Quantity| q(n) <= *have;
        if !self.seats.windows(2).all(|w| w[0].seat < w[1].seat) {
            return Err("invalid ledger delta seats".into());
        }
        for row in &self.seats {
            let h = history
                .get(row.seat.0 as usize)
                .ok_or("invalid ledger delta seat")?;
            if row.is_empty()
                || row.permanent_left && !h.permanent_left
                || row.creature_died && !h.creature_died
                || !le(row.artifacts_entered, &h.artifacts_entered)
                || !le(row.creatures_entered, &h.creatures_entered)
                || !le(row.nonlands_entered, &h.nonlands_entered)
                || row.tokens_created > h.tokens_created
                || row.life_gains > h.life_gains
                || row.life_gained > h.life_gained
                || row.life_lost.is_negative()
                || row.life_lost > h.life_lost
                || row.life_gained < q(row.life_gains)
                || (row.life_gains == 0) != (row.life_gained == Quantity::zero())
                || row.cycles > h.cycles
                || row.draws > h.draws
                || !row
                    .combat_damage_sources
                    .is_subset(&h.combat_damage_sources)
            {
                return Err("invalid ledger delta".into());
            }
        }
        Ok(())
    }
}

/// A recorder for the actuals one bounded procedure publishes (a mana
/// ability's costs), never state: the receipt keeps what it needs.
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
            C::Setup | C::Departure { .. } | C::ControlReconciliation | C::Fixture => {
                (Root::Rule, None)
            }
            C::LinkedReturn => (Root::Effect, None),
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
    /// Read the settled balances exactly once, at the leaf's commit boundary.
    /// A zone change forgets old counters (CR 122.2), so only the entrant's
    /// initial counters count as changes. Reversal restores rows directly.
    pub(super) fn committed_counter_changes(
        &self,
        prior: &Self,
        id: &OccurrenceId,
        cause: &BatchCause,
        proposed: &ProposedEvent,
        outcome: &EventFacts,
    ) -> Result<Vec<CounterChange>, String> {
        let putter = match cause {
            BatchCause::Instruction { player, .. }
            | BatchCause::AbilityActivation { player, .. }
            | BatchCause::SpecialAction { player, .. } => Some(*player),
            BatchCause::PrecombatMainLore => prior.state.rules.active,
            _ => None,
        };
        let mut changes = vec![];
        let mut permanent = |object, with_entry: Option<EventId>| -> Result<(), String> {
            let next = self.current(object)?;
            let previous = if with_entry.is_some() {
                None
            } else {
                Some(prior.current(object)?)
            };
            let holder = CounterHolder::Permanent {
                object,
                controller: previous.unwrap_or(next).controller,
            };
            let kinds: BTreeSet<_> = next
                .counter_kinds()
                .chain(previous.into_iter().flat_map(Object::counter_kinds))
                .collect();
            for counter in kinds {
                let before = previous.map_or_else(Quantity::zero, |o| o.counter_count(&counter));
                let current = next.counter_count(&counter);
                if before != current {
                    let row = if current > before {
                        next
                    } else {
                        previous.unwrap_or(next)
                    };
                    let timestamp = row
                        .counters
                        .iter()
                        .find(|stack| stack.kind == counter)
                        .map(|stack| stack.timestamp);
                    let placed_by = if current <= before {
                        None
                    } else if with_entry.is_some() {
                        // CR 122.6a: intrinsic entry counters are put on by
                        // the entering permanent's controller.
                        Some(next.controller)
                    } else {
                        putter
                    };
                    changes.push(CounterChange {
                        holder,
                        counter,
                        previous: before,
                        current,
                        placed_by,
                        timestamp,
                        with_entry: with_entry.clone(),
                    });
                }
            }
            Ok(())
        };
        match proposed {
            ProposedEvent::PutCounters { object, .. }
            | ProposedEvent::PayCounterCost { object, .. }
            | ProposedEvent::RemoveCounters { object, .. }
            | ProposedEvent::ChangeFace {
                object,
                change: mtg_contracts::kir::FaceChange::RevealFront,
            }
            | ProposedEvent::Untap { object } => permanent(*object, None)?,
            _ => {}
        }
        if let EventFacts {
            damage: Some(DamageSettlement { hits: actual, .. }),
            ..
        } = outcome
        {
            let recipients: BTreeSet<_> = actual
                .iter()
                .filter_map(|damage| match damage.recipient {
                    DamageRecipient::Permanent { object } => Some(object),
                    DamageRecipient::Player { .. } => None,
                })
                .collect();
            for object in recipients {
                permanent(object, None)?;
            }
        }

        let entry = &mut |member: usize, object| {
            permanent(
                object,
                Some(EventId {
                    occurrence: id.clone(),
                    member: u32::try_from(member).map_err(|_| "event member limit")?,
                }),
            )
        };
        if let Some(creation) = &outcome.creation {
            for (member, object) in creation.objects.iter().enumerate() {
                entry(member, *object)?;
            }
        } else {
            for (member, movement) in outcome.moves().enumerate() {
                if movement.from != Zone::Battlefield && movement.destination == Zone::Battlefield {
                    entry(member, movement.successor)?;
                }
            }
        }

        if let ProposedEvent::GivePlayerCounters { player, .. } = proposed {
            let previous = &prior.state.rules.players[player.0 as usize];
            let current = &self.state.rules.players[player.0 as usize];
            for (kind, before, after) in [
                (
                    "poison",
                    &previous.poison_counters,
                    &current.poison_counters,
                ),
                (
                    "energy",
                    &previous.energy_counters,
                    &current.energy_counters,
                ),
            ] {
                if before != after {
                    changes.push(CounterChange {
                        holder: CounterHolder::Player { player: *player },
                        counter: CounterKind::Named { name: kind.into() },
                        previous: before.clone(),
                        current: after.clone(),
                        placed_by: (after > before).then_some(putter).flatten(),
                        timestamp: None,
                        with_entry: None,
                    });
                }
            }
        }
        Ok(changes)
    }

    fn entered_facet(&self, object: ObjectId) -> Result<Facet, String> {
        let current = self.current(object)?;
        Ok(Facet::Entered {
            object,
            controller: current.controller,
            tapped: current.tapped,
            token: self.state.rules.tokens.contains_key(&object.card),
            attached_to: current.attached_to,
            face: current.face(),
        })
    }

    /// The single writer of creation, entry, movement and counter facts: the actual
    /// members of one committed occurrence, read against its prior.
    pub(crate) fn occurrence_actuals(
        &self,
        before: &RulesTxn,
        cause: &BatchCause,
        group: Option<&GroupId>,
        occurrence: &OccurrenceResult,
    ) -> Result<Vec<Actual>, String> {
        let mut origin = Origin::of(cause, before);
        if matches!(
            occurrence.proposed,
            ProposedEvent::PayCounterCost {
                cost: CounterCost::Loyalty { .. },
                ..
            }
        ) {
            origin.root = Root::Cost(CostOf::Loyalty);
        }
        let mut members: Vec<Vec<Facet>> = vec![];
        let created = |object: &ObjectId, creator: PlayerId| -> Result<Vec<Facet>, String> {
            let recipe = self
                .state
                .rules
                .tokens
                .get(&object.card)
                .ok_or("created token has no recipe")?
                .spec
                .clone();
            Ok(vec![
                Facet::Created {
                    creator,
                    recipe: Box::new(recipe),
                    invocation: origin.invocation,
                },
                self.entered_facet(*object)?,
            ])
        };
        if let Some(creation) = &occurrence.actual.creation {
            for object in &creation.objects {
                members.push(created(object, creation.controller)?);
            }
        } else if let ProposedEvent::LeaveGame {
            object,
            departing_owner,
        } = &occurrence.proposed
        {
            let current = before.current(*object)?;
            members.push(vec![Facet::LeftGame {
                object: *object,
                prior: current
                    .present_on_battlefield()
                    .then(|| before.object_before(*object).map(Box::new))
                    .transpose()?,
                from: current.zone,
                owner: *departing_owner,
            }]);
        } else {
            for m in occurrence.actual.moves() {
                let prior = before
                    .current(m.previous)
                    .is_ok_and(|o| o.present_on_battlefield())
                    .then(|| before.object_before(m.previous).map(Box::new))
                    .transpose()?;
                let how = match cause {
                    BatchCause::SpellCompletion {
                        stack_id, source, ..
                    } if m.from == Zone::Stack && *source == m.previous => MoveKind::Resolved {
                        stack_id: *stack_id,
                    },
                    _ => MoveKind::Put,
                };
                let mut facets = vec![Facet::Moved {
                    change: m.clone(),
                    prior,
                    how,
                }];
                // CR 603.6a: a move onto the battlefield is an entry and
                // never a creation, so a resolving permanent-spell copy
                // enters as a token without a creation facet (CR 111.13).
                if m.from != Zone::Battlefield && m.destination == Zone::Battlefield {
                    facets.push(self.entered_facet(m.successor)?);
                }
                members.push(facets);
            }
        }
        let counter_group = !occurrence.counter_changes.is_empty()
            && members.len() + occurrence.counter_changes.len() > 1;
        members.extend(
            occurrence
                .counter_changes
                .iter()
                .cloned()
                .map(|change| vec![Facet::Counters(change)]),
        );
        let existing_members = members.len();
        match &occurrence.actual {
            EventFacts {
                action: Some(action),
                ..
            } => match action {
                ZoneAction::Discard { .. } | ZoneAction::Sacrifice { .. } => {
                    let [member] = members.as_mut_slice() else {
                        return Err("single-card zone action must move one card".into());
                    };
                    member.push(Facet::ZoneAction(*action));
                }
                ZoneAction::Mill { player } => {
                    members.push(vec![Facet::Mill {
                        player: *player,
                        count: members.len(),
                    }]);
                }
            },
            EventFacts {
                object: Some(object),
                tapped: Some(tapped),
                ..
            } => {
                members.push(vec![Facet::TapStatus {
                    object: *object,
                    tapped: *tapped,
                }]);
            }
            EventFacts {
                object: Some(object),
                replacement: Some(_),
                prevented: true,
                ..
            } if !before.current(*object)?.tapped && self.current(*object)?.tapped => {
                members.push(vec![Facet::TapStatus {
                    object: *object,
                    tapped: true,
                }]);
            }
            EventFacts { attacks, .. } if !attacks.is_empty() => {
                for (object, _, _) in attacks {
                    if !before.current(*object)?.tapped && self.current(*object)?.tapped {
                        members.push(vec![Facet::TapStatus {
                            object: *object,
                            tapped: true,
                        }]);
                    }
                }
            }
            EventFacts {
                life: Some(change), ..
            } => {
                members.push(vec![Facet::Life(change.clone())]);
            }
            EventFacts {
                damage:
                    Some(DamageSettlement {
                        transaction,
                        hits: actual,
                        results,
                        life_gains,
                        ..
                    }),
                ..
            } => {
                let ProposedEvent::Damage { group: tx } = &occurrence.proposed else {
                    return Err("damage result without damage proposal".into());
                };
                if tx.id != *transaction {
                    return Err("damage transaction identity changed".into());
                }
                let mut seen = BTreeSet::new();
                for hit in actual {
                    let entry = tx
                        .entries
                        .get(hit.id.0 as usize)
                        .filter(|entry| entry.id == hit.id)
                        .ok_or("missing prior damage member")?;
                    if !seen.insert(hit.id)
                        || hit.amount <= Quantity::zero()
                        || entry.source != hit.source
                        || entry.controller != hit.controller
                        || entry.recipient != hit.recipient
                        || entry.amount != hit.amount
                    {
                        return Err("invalid settled damage member".into());
                    }
                    members.push(vec![Facet::Damage {
                        transaction: *transaction,
                        kind: tx.kind,
                        hit: Box::new(hit.clone()),
                        assigned: entry.original_amount.clone(),
                        replacements: entry.applied.clone(),
                    }]);
                }
                for result in results {
                    if let DamageRecipient::Player { player } = result.recipient
                        && result.previous != result.current
                    {
                        members.push(vec![Facet::Life(LifeChange {
                            player,
                            previous: result.previous.clone(),
                            current: result.current.clone(),
                            source: None,
                        })]);
                    }
                }
                for gain in life_gains {
                    members.push(vec![Facet::Life(LifeChange {
                        player: gain.player,
                        previous: gain.previous.clone(),
                        current: gain.current.clone(),
                        source: Some(gain.source),
                    })]);
                }
            }
            _ => {}
        }
        if let ProposedEvent::DrawInstruction { player, amount } = &occurrence.proposed {
            let count = match occurrence.quantities.as_slice() {
                [] => amount.clone(),
                [application]
                    if application.player == Some(*player) && application.original == *amount =>
                {
                    application.amount.clone()
                }
                _ => return Err("draw count differs from its replaced quantity".into()),
            };
            members.push(vec![Facet::DrawInstruction {
                player: *player,
                count,
            }]);
        }
        if let ProposedEvent::DrawAttempt { player, .. } = occurrence.proposed {
            match (&occurrence.actual, members.as_mut_slice()) {
                (
                    EventFacts {
                        movement: Some(movement),
                        ..
                    },
                    [member],
                ) => {
                    let status = if movement.destination == (Zone::Hand { owner: player }) {
                        DrawStatus::Completed
                    } else {
                        DrawStatus::Replaced
                    };
                    member.push(Facet::Draw { player, status });
                }
                (EventFacts { movement: None, .. }, []) => {
                    let status = match occurrence.quantities.as_slice() {
                        [] => DrawStatus::Failed,
                        [application]
                            if application.player == Some(player)
                                && application.original == Quantity::from(1)
                                && application.amount == Quantity::zero() =>
                        {
                            DrawStatus::Replaced
                        }
                        _ => return Err("draw attempt differs from its replacement".into()),
                    };
                    members.push(vec![Facet::Draw { player, status }]);
                }
                _ => return Err("draw actual settlement mismatch".into()),
            }
        }
        let group = group.cloned().or_else(|| {
            (counter_group || (existing_members != members.len() && members.len() > 1)).then(|| {
                GroupId {
                    batch: occurrence.id.batch,
                    path: occurrence.id.path.clone(),
                }
            })
        });
        members
            .into_iter()
            .enumerate()
            .map(|(member, facets)| {
                let lineage = Self::member_lineage(occurrence, &facets)?;
                Ok(Actual {
                    id: EventId {
                        occurrence: occurrence.id.clone(),
                        member: u32::try_from(member).map_err(|_| "event member limit")?,
                    },
                    group: group.clone(),
                    cause: cause.clone(),
                    origin,
                    lineage,
                    facets,
                })
            })
            .collect()
    }

    /// CR 614.5, 614.16: the replacements applied to a created token or a
    /// counter member, checked against the committed count.
    fn member_lineage(
        occurrence: &OccurrenceResult,
        facets: &[Facet],
    ) -> Result<Option<Lineage>, String> {
        if let Some(Facet::Moved { change, .. }) =
            facets.iter().find(|f| f.kind() == FacetKind::Moved)
            && let Some(redirect) = &change.redirect
        {
            if change.destination != redirect.destination
                || redirect.proposed_destination == redirect.destination
            {
                return Err("zone-change replacement disagrees with the settled move".into());
            }
            return Ok(Some(Lineage {
                proposal: occurrence.id.clone(),
                original: Box::new(occurrence.proposed.clone()),
                applied: vec![],
                resolved_effect: redirect.effect,
            }));
        }
        if let EventFacts {
            replacement: Some(effect),
            prevented: true,
            ..
        } = &occurrence.actual
        {
            return Ok(Some(Lineage {
                proposal: occurrence.id.clone(),
                original: Box::new(occurrence.proposed.clone()),
                applied: vec![],
                resolved_effect: Some(*effect),
            }));
        }
        let application = facets.iter().find_map(|facet| match facet {
            Facet::Created { .. } => occurrence
                .quantities
                .iter()
                .find(|q| q.holder.is_none() && q.player.is_none()),
            Facet::DrawInstruction { player, .. } => occurrence
                .quantities
                .iter()
                .find(|q| q.player == Some(*player)),
            Facet::Draw {
                player,
                status: DrawStatus::Replaced,
            } => occurrence
                .quantities
                .iter()
                .find(|q| q.player == Some(*player)),
            Facet::Life(change) if change.current > change.previous => occurrence
                .quantities
                .iter()
                .find(|q| q.player == Some(change.player) && q.holder == change.source),
            Facet::Counters(change) => {
                let CounterHolder::Permanent { object, .. } = change.holder else {
                    return None;
                };
                let found = occurrence.quantities.iter().find(|q| {
                    q.holder == Some(object) && q.counter.as_ref() == Some(&change.counter)
                })?;
                Some(found)
            }
            _ => None,
        });
        let Some(application) = application else {
            return Ok(None);
        };
        if let Some(Facet::Counters(change)) =
            facets.iter().find(|f| f.kind() == FacetKind::Counters)
            && change.delta() != application.amount
        {
            return Err("counter change differs from its replaced quantity".into());
        }
        if let Some(Facet::Life(change)) = facets.iter().find(|f| f.kind() == FacetKind::Life)
            && change.amount() != application.amount
        {
            return Err("life gain differs from its replaced quantity".into());
        }
        Ok(Some(Lineage {
            proposal: occurrence.id.clone(),
            original: Box::new(occurrence.proposed.clone()),
            applied: application.applied.clone(),
            resolved_effect: None,
        }))
    }

    /// The single history reducer: the ledger change these actuals make,
    /// against the ledger before them. Entries count by the resulting
    /// controller and types (CR 603.6a), departures by the prior row (CR
    /// 603.10a, 700.4) and creations by the creating player (CR 111.2).
    pub(crate) fn reduce_history<'a>(
        &self,
        actuals: impl IntoIterator<Item = &'a Actual>,
    ) -> Result<LedgerDelta, String> {
        let mut delta = LedgerDelta::default();
        let history = &self.state.rules.cast_history;
        for actual in actuals {
            if let Some(entrant) = actual.entrant() {
                let controller = self.current(entrant)?.controller;
                let types = self.characteristics(entrant)?;
                let row = delta.seat(controller);
                if types.has_type(CardKind::Artifact) {
                    LedgerDelta::count(&mut row.artifacts_entered)?;
                }
                if types.has_type(CardKind::Creature) {
                    LedgerDelta::count(&mut row.creatures_entered)?;
                }
                if !types.has_type(CardKind::Land) {
                    LedgerDelta::count(&mut row.nonlands_entered)?;
                }
            }
            if let Some((prior, to_graveyard)) = actual.departure() {
                let was = history
                    .get(prior.controller.0 as usize)
                    .ok_or("invalid turn history seat")?;
                let row = delta.seat(prior.controller);
                row.permanent_left |= !was.permanent_left;
                row.creature_died |= to_graveyard
                    && !was.creature_died
                    && prior.characteristics.has_type(CardKind::Creature);
            }
            if let Some(Facet::Created { creator, .. }) = actual.facet(FacetKind::Created) {
                LedgerDelta::count(&mut delta.seat(*creator).tokens_created)?;
            }
            if let Some(Facet::Life(change)) = actual.facet(FacetKind::Life) {
                let row = delta.seat(change.player);
                if change.current > change.previous {
                    LedgerDelta::count(&mut row.life_gains)?;
                    row.life_gained.add(&change.amount());
                } else if change.current < change.previous {
                    row.life_lost.add(&change.amount());
                }
            }
            if let Some(Facet::ZoneAction(ZoneAction::Discard {
                player,
                cycled: true,
            })) = actual.facet(FacetKind::ZoneAction)
            {
                LedgerDelta::count(&mut delta.seat(*player).cycles)?;
            }
            if let Some(Facet::Draw {
                player,
                status: DrawStatus::Completed,
            }) = actual.facet(FacetKind::Draw)
            {
                LedgerDelta::count(&mut delta.seat(*player).draws)?;
            }
            if let Some(Facet::Damage {
                kind: DamageKind::Combat,
                hit,
                ..
            }) = actual.facet(FacetKind::Damage)
                && let DamageRecipient::Player { player } = hit.recipient
            {
                // CR 400.7, 701.27: a new incarnation is a new source.
                // Turning the same permanent over is not.
                let source = ObjectId {
                    face: CardFace::Front,
                    ..hit.source.object
                };
                if !history[player.0 as usize]
                    .combat_damage_sources
                    .contains(&source)
                {
                    delta.seat(player).combat_damage_sources.insert(source);
                }
            }
        }
        delta.seats.retain(|row| !row.is_empty());
        Ok(delta)
    }

    /// The one publication of committed occurrences, in fixed order:
    /// last-known facts, history, control, triggers and watchers, then the
    /// step results. Every step runs whether or not anything matches, and
    /// none reads the trace.
    pub(super) fn publish_actuals(
        &mut self,
        before: &RulesTxn,
        cause: &BatchCause,
        group: Option<GroupId>,
        occurrences: &[OccurrenceResult],
        reconcile: bool,
    ) -> Result<(), String> {
        let actuals = occurrences
            .iter()
            .map(|o| self.occurrence_actuals(before, cause, group.as_ref(), o))
            .collect::<Result<Vec<_>, _>>()?;
        // 1. CR 603.10a, 702.15c/702.2e: simultaneous departures keep the
        // common prior layer-6 view, even if a granting source happened to
        // be applied first by deterministic event order.
        if group.is_some() {
            for o in before
                .state
                .rules
                .objects
                .values()
                .filter(|o| o.zone == Zone::Battlefield)
            {
                if self.current(o.id).is_err() {
                    self.retain_source_facts(&before.object_before(o.id)?);
                }
            }
        }
        // 2. One reducer over every member against the pre-group ledger.
        let delta = self.reduce_history(actuals.iter().flatten())?;
        if !delta.is_empty() {
            delta.apply(&mut self.rules_mut().cast_history)?;
        }
        for member in actuals.iter().flatten() {
            if let Some(Facet::Damage {
                kind: DamageKind::Combat,
                hit,
                ..
            }) = member.facet(FacetKind::Damage)
                && let DamageRecipient::Player { player } = hit.recipient
                && self
                    .state
                    .rules
                    .commanders
                    .history(hit.source.object.card)
                    .is_some()
            {
                // CR 903.10a tracks the physical commander through zone,
                // face and controller changes.
                self.rules_mut().commanders.record_damage(
                    hit.source.object.card,
                    player,
                    true,
                    &hit.amount,
                )?;
            }
            if let Some(Facet::Mill { player, count }) = member.facet(FacetKind::Mill) {
                self.remember_library_action(
                    *player,
                    OwnKnowledgeAction::Milled { count: *count },
                )?;
            }
        }
        // 3. CR 110.2, 800.4a: control follows the committed group.
        if reconcile {
            self.reconcile_controllers()?;
        }
        // 4. Trigger matching and delayed watchers read the facets.
        self.collect_triggers(before, occurrences, &actuals)?;
        self.collect_linked_returns();
        // 5. Bounded procedures and the resolving counter step bind the
        // members from this publication.
        if let Some(journal) = self.actual_journal.as_deref_mut() {
            for (occurrence, members) in occurrences.iter().zip(&actuals) {
                if members.is_empty() {
                    journal.events.push(EventId {
                        occurrence: occurrence.id.clone(),
                        member: 0,
                    });
                }
                journal.events.extend(members.iter().map(|a| a.id.clone()));
                journal.actuals.extend(members.iter().cloned());
            }
            journal.ledger.merge(&delta)?;
        }
        if matches!(&self.state.rules.frame, Frame::CounterPlacement { transaction }
            if &transaction.cause == cause)
        {
            self.finish_counter_batch(actuals.iter().flatten())?;
        }
        Ok(())
    }
}

impl RulesTxn {
    /// Run `f` with a journal open, returning what it published. An
    /// enclosing journal also receives everything.
    pub(super) fn with_actual_journal<T>(
        &mut self,
        f: impl FnOnce(&mut Self) -> Result<T, String>,
    ) -> Result<(T, ActualJournal), String> {
        let outer = self.actual_journal.replace(Box::default());
        let result = f(self);
        let inner = std::mem::replace(&mut self.actual_journal, outer).unwrap_or_default();
        let result = result?;
        if let Some(outer) = self.actual_journal.as_deref_mut() {
            outer.events.extend(inner.events.iter().cloned());
            outer.actuals.extend(inner.actuals.iter().cloned());
            outer.ledger.merge(&inner.ledger)?;
        }
        Ok((result, *inner))
    }
}
