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
use super::*;
use history_query::{
    CompletedSpell, ExilingInstruction, HistoryFact, HistoryId, HistoryLedger, HistoryRecord,
};
use mtg_contracts::kir::CounterKind;
use tokens::TokenTemplate;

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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CounterPlacementRoute {
    Instruction,
    MainPhaseLore,
    Entry,
    Megamorph,
    Cost,
    Damage,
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
    /// Read the settled balances exactly once, at the leaf's commit boundary.
    /// A zone change forgets old counters (CR 122.2), so only the entrant's
    /// initial counters count as changes. Reversal restores rows directly.
    #[inline]
    pub(super) fn committed_counter_changes(
        &self,
        prior: &Self,
        cause: &BatchCause,
        occurrence: &OccurrenceResult,
    ) -> Result<Vec<CounterChange>, String> {
        committed_counter_changes(self, prior, cause, occurrence)
    }

    #[inline]
    fn entered_facet(&self, object: ObjectId) -> Result<Facet, String> {
        entered_facet(self, object)
    }

    /// The single writer of creation, entry, movement and counter facts: the actual
    /// members of one committed occurrence, read against its prior.
    #[inline]
    pub(crate) fn occurrence_actuals(
        &self,
        before: &RulesTxn,
        cause: &BatchCause,
        group: Option<&GroupId>,
        occurrence: &OccurrenceResult,
    ) -> Result<Vec<Actual>, String> {
        occurrence_actuals(self, before, cause, group, occurrence)
    }

    /// CR 614.5, 614.16: the replacements applied to a created token or a
    /// counter member, checked against the committed count.
    #[inline]
    fn member_lineage(
        occurrence: &OccurrenceResult,
        facets: &[Facet],
    ) -> Result<Option<Lineage>, String> {
        member_lineage(occurrence, facets)
    }

    /// CR 119.9, 603.6a, 603.10a, 700.4: keep the actual action and its
    /// appropriate pre- or post-event appearance exactly once.
    #[inline]
    pub(crate) fn reduce_history<'a>(
        &self,
        actuals: impl IntoIterator<Item = &'a Actual>,
    ) -> Result<LedgerDelta, String> {
        reduce_history(self, actuals)
    }

    /// The one publication of committed occurrences, in fixed order:
    /// last-known facts, history, control, triggers and watchers, then the
    /// step results. Every step runs whether or not anything matches, and
    /// none reads the trace.
    #[inline]
    pub fn publish_actuals(
        &mut self,
        before: &RulesTxn,
        cause: &BatchCause,
        group: Option<GroupId>,
        occurrences: &[OccurrenceResult],
        reconcile: bool,
    ) -> Result<(), String> {
        publish_actuals(self, before, cause, group, occurrences, reconcile)
    }
}

#[derive(Default)]
struct DamageCounterTotal {
    amount: Quantity,
    placers: BTreeSet<PlayerId>,
}

/// CR 120.3a–e, 120.4c: join each placement to the damage-time source and
/// its final positive hits, including applications that settled at zero.
/// The accepted-input replay also re-derives these facts when trace is off.
fn committed_damage_placements(
    prior: &RulesTxn,
    occurrence: &OccurrenceResult,
    damage: &DamageSettlement,
) -> Result<BTreeMap<DamageRecipient, DamageCounterTotal>, String> {
    let hits: BTreeMap<_, _> = damage.hits.iter().map(|hit| (hit.id, hit)).collect();
    let mut applications = occurrence.counter_applications();
    let mut placed_hits = BTreeSet::new();
    let mut sources = BTreeSet::new();
    let mut placements = BTreeMap::<_, DamageCounterTotal>::new();
    for placement in &damage.placements {
        let first = placement
            .hits
            .first()
            .and_then(|id| hits.get(id))
            .ok_or("damage placement has no hit")?;
        let recipient = first.recipient;
        let source = first.source.object;
        if !sources.insert((recipient, source)) {
            return Err("duplicate damage placement group".into());
        }
        let mut original = Quantity::zero();
        for id in &placement.hits {
            let hit = hits.get(id).ok_or("damage placement names an absent hit")?;
            let appearance = occurrence
                .before
                .damage_sources
                .get(id.0 as usize)
                .ok_or("missing source for damage placement")?;
            if !placed_hits.insert(*id)
                || hit.amount <= Quantity::zero()
                || hit.recipient != recipient
                || hit.source.object != source
                || appearance.object != source
                || appearance.controller != placement.placer
            {
                return Err("invalid damage placement hit".into());
            }
            original.add(&hit.amount);
        }
        let application = applications
            .next()
            .ok_or("missing damage placement application")?;
        let exact_holder = match recipient {
            DamageRecipient::Permanent { object } => {
                application.holder == Some(object)
                    && application.player.is_none()
                    && prior.is_battlefield_creature(object)?
            }
            DamageRecipient::Player { player } => {
                application.holder.is_none() && application.player == Some(player)
            }
        };
        if !exact_holder
            || application.counter != Some(recipient.damage_counter())
            || application.original != original
            || application.amount.is_negative()
        {
            return Err("invalid damage placement application".into());
        }
        if application.amount > Quantity::zero() {
            let total = placements.entry(recipient).or_default();
            total.placers.insert(placement.placer);
            total.amount.add(&application.amount);
        }
    }
    if applications.next().is_some() {
        return Err("unclaimed damage placement application".into());
    }

    let mut remaining: BTreeMap<_, Quantity> = BTreeMap::new();
    for hit in &damage.hits {
        let amount = remaining.entry(hit.recipient).or_default();
        if !placed_hits.contains(&hit.id) {
            amount.add(&hit.amount);
        }
    }
    let results: BTreeMap<_, _> = damage
        .results
        .iter()
        .map(|row| (row.recipient, row))
        .collect();
    if results.len() != damage.results.len()
        || results.keys().any(|key| !remaining.contains_key(key))
    {
        return Err("unexpected damage balance".into());
    }
    for (recipient, amount) in remaining {
        let result = results.get(&recipient);
        let Some((previous, expected)) = (match recipient {
            DamageRecipient::Permanent { object } if prior.is_battlefield_creature(object)? => {
                let previous = &prior.current(object)?.marked_damage;
                let mut expected = previous.clone();
                expected.add(&amount);
                Some((previous, expected))
            }
            DamageRecipient::Player { player } => {
                let previous = &prior.state.rules.players[player.0 as usize].life;
                let mut expected = previous.clone();
                // CR 120.3a: a replaced loss keeps its row.
                let replaced = (occurrence.quantities.iter()).find(|row| {
                    row.player == Some(player) && row.holder.is_none() && row.counter.is_none()
                });
                if let Some(row) = replaced {
                    if row.original != amount {
                        return Err("replaced life loss differs from the damage".into());
                    }
                    expected.subtract(&row.amount);
                } else if !prior
                    .player_restricted(player, mtg_contracts::kir::PlayerAction::LoseLife)?
                {
                    expected.subtract(&amount);
                }
                Some((previous, expected))
            }
            DamageRecipient::Permanent { .. } => None,
        }) else {
            if result.is_some() {
                return Err("marked damage balance on a noncreature".into());
            }
            continue;
        };
        if !result.is_some_and(|row| row.previous == *previous && row.current == expected) {
            return Err("unplaced damage differs from the settled balance".into());
        }
    }
    Ok(placements)
}

fn committed_counter_changes(
    txn: &RulesTxn,
    prior: &RulesTxn,
    cause: &BatchCause,
    occurrence: &OccurrenceResult,
) -> Result<Vec<CounterChange>, String> {
    let OccurrenceResult {
        id,
        proposed,
        actual: outcome,
        quantities,
        ..
    } = occurrence;
    let damage_placements = outcome
        .damage
        .as_ref()
        .map(|damage| committed_damage_placements(prior, occurrence, damage))
        .transpose()?
        .unwrap_or_default();
    let putter = counter_placement::placer(prior, cause, proposed)?;
    let mut changes = vec![];
    let mut on_object = |object, with_entry: Option<EventId>| -> Result<(), String> {
        let next = txn.current(object)?;
        let previous = if with_entry.is_some() {
            None
        } else {
            Some(prior.current(object)?)
        };
        let holder = CounterHolder::Object {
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
            let mut added = Quantity::zero();
            for row in quantities
                .iter()
                .filter(|row| row.holder == Some(object) && row.counter.as_ref() == Some(&counter))
            {
                if row.amount.is_negative() {
                    return Err("negative counter addition receipt".into());
                }
                added.add(&row.amount);
            }
            if current > before || added > Quantity::zero() {
                let mut delta = current.clone();
                delta.subtract(&before);
                // All operations in one admitted (holder, kind) add.
                // A decrement in the same occurrence would break this join.
                if delta != added {
                    return Err("counter addition differs from committed operation".into());
                }
            }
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
                    vec![]
                } else if with_entry.is_some() && next.zone == Zone::Battlefield {
                    // CR 122.6a: intrinsic entry counters are put on by
                    // the entering permanent's controller.
                    vec![next.controller]
                } else if outcome.damage.is_some() {
                    damage_placements
                        .get(&DamageRecipient::Permanent { object })
                        .ok_or("counter addition has no damage placement")?
                        .placers
                        .iter()
                        .copied()
                        .collect()
                } else {
                    putter.into_iter().collect()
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
    let mut objects = BTreeSet::new();
    match proposed {
        ProposedEvent::PutCounters { object, .. }
        | ProposedEvent::PayCounterCost { object, .. }
        | ProposedEvent::RemoveCounters { object, .. }
        | ProposedEvent::ChangeFace {
            object,
            change: FaceChange::RevealFront,
        }
        | ProposedEvent::Untap { object } => {
            objects.insert(*object);
        }
        // CR 122.1c: a shield counter can prevent all of a hit, so every
        // permanent a settled hit named is read, not only damaged ones.
        ProposedEvent::Damage { group } => {
            let cancelled = outcome.damage.as_ref().map(|d| &d.cancelled);
            for entry in &group.entries {
                if cancelled.is_some_and(|c| c.contains(&entry.id)) {
                    continue;
                }
                for recipient in [entry.original_recipient, entry.recipient] {
                    if let DamageRecipient::Permanent { object } = recipient
                        && txn.current(object).is_ok()
                    {
                        objects.insert(object);
                    }
                }
            }
        }
        _ => {}
    }
    // CR 122.1c: a replacement may remove a counter instead of the event.
    if outcome.prevented
        && let Some(object) = outcome.object
        && txn.current(object).is_ok()
    {
        objects.insert(object);
    }
    for object in objects {
        on_object(object, None)?;
    }

    let entry = &mut |member: usize, object| {
        on_object(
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
            for part in movement.arrivals() {
                if (movement.from != Zone::Battlefield && part.destination == Zone::Battlefield)
                    || part.destination == Zone::Exile
                {
                    entry(member, part.successor)?;
                }
            }
        }
    }

    let mut counter_players = BTreeSet::new();
    if let ProposedEvent::GivePlayerCounters { player, .. }
    | ProposedEvent::RemovePlayerCounters { player, .. } = proposed
    {
        counter_players.insert(*player);
    }
    if let Some(damage) = &outcome.damage {
        counter_players.extend(damage.hits.iter().filter_map(|hit| match hit.recipient {
            DamageRecipient::Player { player } => Some(player),
            DamageRecipient::Permanent { .. } => None,
        }));
    }
    for player in counter_players {
        let previous = &prior.state.rules.players[player.0 as usize];
        let current = &txn.state.rules.players[player.0 as usize];
        for kind in mtg_contracts::kir::PlayerCounterKind::ALL {
            let (before, after) = (previous.counter_count(kind), current.counter_count(kind));
            let counter = kind.counter();
            let mut added = Quantity::zero();
            for row in quantities.iter().filter(|row| {
                row.holder.is_none()
                    && row.player == Some(player)
                    && row.counter.as_ref() == Some(&counter)
            }) {
                added.add(&row.amount);
            }
            if after > before || added > Quantity::zero() {
                let mut delta = after.clone();
                delta.subtract(&before);
                if delta != added {
                    return Err("player counter addition differs from committed operation".into());
                }
            }
            if before != after {
                let placed_by = if after <= before {
                    vec![]
                } else if outcome.damage.is_some() {
                    damage_placements
                        .get(&DamageRecipient::Player { player })
                        .ok_or("player counter addition has no damage placement")?
                        .placers
                        .iter()
                        .copied()
                        .collect()
                } else {
                    putter.into_iter().collect()
                };
                changes.push(CounterChange {
                    holder: CounterHolder::Player { player },
                    counter,
                    previous: before,
                    current: after,
                    placed_by,
                    timestamp: None,
                    with_entry: None,
                });
            }
        }
    }
    if quantities.iter().any(|row| {
        row.holder
            .zip(row.counter.as_ref())
            .is_some_and(|(holder, kind)| {
                row.amount > Quantity::zero() && !changes.iter().any(|change| {
                matches!(change.holder, CounterHolder::Object { object, .. } if object == holder)
                    && change.counter == *kind && change.current > change.previous
            })
            })
    }) {
        return Err("committed counter operation has no addition".into());
    }
    for (recipient, total) in damage_placements {
        let counter = recipient.damage_counter();
        let change = changes.iter().find(|change| {
            let holder = match change.holder {
                CounterHolder::Object { object, .. } => DamageRecipient::Permanent { object },
                CounterHolder::Player { player } => DamageRecipient::Player { player },
            };
            recipient == holder && change.counter == counter
        });
        if !change.is_some_and(|change| change.delta() == total.amount) {
            return Err("damage placement differs from the committed counter delta".into());
        }
    }
    Ok(changes)
}
fn entered_facet(txn: &RulesTxn, object: ObjectId) -> Result<Facet, String> {
    let current = txn.current(object)?;
    Ok(Facet::Entered {
        object,
        controller: current.controller,
        tapped: current.tapped,
        token: txn.state.rules.tokens.contains_key(&object.card),
        attached_to: current.attached_to,
        face: current.face(),
    })
}
fn occurrence_actuals(
    txn: &RulesTxn,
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
        let recipe = txn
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
            txn.entered_facet(*object)?,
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
                facets.push(txn.entered_facet(m.successor)?);
            }
            // CR 603.11, 607.2a: the moved object's own static replaced
            // the move (CR 702.35a); the event names its new object.
            if let Some(PrintedStatic { ability, .. }) = m
                .redirect
                .as_ref()
                .filter(|redirect| {
                    redirect
                        .applied
                        .iter()
                        .filter_map(ReplacementKey::as_static)
                        .any(|(source, _)| source == m.previous)
                })
                .and_then(|redirect| redirect.printed)
            {
                facets.push(Facet::StaticApplied {
                    object: m.successor,
                    ability,
                });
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
                // CR 122.6, 701.9c: a card put onto the battlefield instead of
                // being discarded may have entered with counters.
                let placed = occurrence.counter_changes.len();
                let [member, rest @ ..] = members.as_mut_slice() else {
                    return Err("a zone action moved no card".into());
                };
                if rest.len() != placed {
                    return Err("single-card zone action must move one card".into());
                }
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
                before: Box::new(before.object_before(*object)?),
            }]);
        }
        EventFacts { attacks, .. } if !attacks.is_empty() => {
            for (object, _, _) in attacks {
                // CR 508.1f: the declaration may have tapped this
                // object before its mana window. A distinct mana tap
                // of a vigilant attacker is already its own occurrence.
                if before.declaration_tap_recorded(*object) {
                    members.push(vec![Facet::TapStatus {
                        object: *object,
                        tapped: true,
                        before: Box::new(before.object_before(*object)?),
                    }]);
                }
            }
        }
        EventFacts {
            player: Some(recipient),
            mana:
                Some(ManaChange {
                    production: Some(production),
                    ..
                }),
            ..
        } => {
            members.push(vec![Facet::ManaProduced {
                recipient: *recipient,
                production: Box::new(production.clone()),
            }]);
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
                    placements,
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
                let resolving_source = if tx.kind == DamageKind::Noncombat
                    && matches!(cause, BatchCause::Instruction { .. })
                    && hit.source.zone == Zone::Battlefield
                {
                    let facts = occurrence
                        .before
                        .damage_sources
                        .get(hit.id.0 as usize)
                        .filter(|facts| {
                            facts.object == hit.source.object && facts.zone == Zone::Battlefield
                        })
                        .ok_or("missing settled battlefield damage source appearance")?;
                    Some(Box::new(facts.clone()))
                } else {
                    None
                };
                members.push(vec![Facet::Damage {
                    transaction: *transaction,
                    kind: tx.kind,
                    hit: Box::new(hit.clone()),
                    resolving_source,
                    assigned: entry.original_amount.clone(),
                    replacements: entry.applied.clone(),
                    counters: placements.iter().any(|p| p.hits.contains(&hit.id)),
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
    // CR 701.25c-d: the completed keyword action, after any moves it made.
    if let EventFacts {
        keyword_action: Some(action),
        player: Some(player),
        ..
    } = &occurrence.actual
    {
        let completion = occurrence.actual.completion.clone();
        // CR 607.2h: the static ability whose offered cost this paid.
        let applied = match completion.as_deref() {
            Some(CompletedAction::Paid {
                object,
                ability: Some(ability),
                ..
            }) => Some(Facet::StaticApplied {
                object: object.object,
                ability: *ability,
            }),
            _ => None,
        };
        let action = Facet::KeywordAction {
            player: *player,
            action: *action,
            completion,
        };
        members.push([action].into_iter().chain(applied).collect());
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
                            && application.amount != Quantity::from(1)
                            && !application.amount.is_negative()
                            && application.applied.len() == 1 =>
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
    // CR 702.94a, 603.11: the reveal the card's own static allowed.
    if let (
        BatchCause::RevealAsDrawn {
            object, ability, ..
        },
        ProposedEvent::RevealFound { .. },
    ) = (cause, &occurrence.proposed)
    {
        members.push(vec![Facet::StaticApplied {
            object: *object,
            ability: *ability,
        }]);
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
            let lineage = RulesTxn::member_lineage(occurrence, &facets)?;
            let placement_route = match facets.iter().find_map(|facet| match facet {
                Facet::Counters(change) if change.current > change.previous => Some(change),
                _ => None,
            }) {
                Some(change) => Some(counter_placement_route(before, cause, occurrence, change)?),
                None => None,
            };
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
                placement_route,
            })
        })
        .collect()
}

fn counter_placement_route(
    before: &RulesTxn,
    cause: &BatchCause,
    occurrence: &OccurrenceResult,
    change: &CounterChange,
) -> Result<CounterPlacementRoute, String> {
    use CounterPlacementRoute as Route;
    use mtg_contracts::kir::CounterKind;

    if let Some(entry) = &change.with_entry
        && let CounterHolder::Object { object, controller } = change.holder
        && entry.occurrence == occurrence.id
    {
        // CR 702.62a, 108.4a: the action or instruction puts the
        // counters on the new exiled object, which has no controller.
        if let Some(movement) = occurrence.actual.moves().nth(entry.member as usize)
            && movement
                .arrivals()
                .any(|part| part.destination == Zone::Exile && part.successor == object)
            && let BatchCause::Instruction { player, .. } | BatchCause::SpecialAction { player, .. } =
                cause
            && change.placed_by == [*player]
        {
            return Ok(Route::Entry);
        }
        // CR 122.6a, 306.5b, 715.3a: the admitted entry effects
        // have no printed placer. The entering controller puts them on.
        let member = entry.member as usize;
        let entrant = if let Some(creation) = &occurrence.actual.creation {
            creation.objects.get(member).copied()
        } else {
            occurrence
                .actual
                .moves()
                .nth(member)
                .filter(|m| m.from != Zone::Battlefield && m.destination == Zone::Battlefield)
                .map(|m| m.successor)
        };
        if entrant == Some(object) && change.placed_by == [controller] {
            return Ok(Route::Entry);
        }
    }
    if matches!(occurrence.proposed, ProposedEvent::Damage { .. })
        && occurrence.actual.damage.is_some()
        && !change.placed_by.is_empty()
        && change.with_entry.is_none()
    {
        // The occurrence's authenticated applications fixed these placers.
        return Ok(Route::Damage);
    }
    let (route, placer) = match (cause, &occurrence.proposed, change.holder) {
        (
            BatchCause::Instruction { player, .. },
            ProposedEvent::PutCounters { object, counters },
            CounterHolder::Object { object: holder, .. },
        ) if *object == holder && counters.iter().any(|row| row.counter == change.counter) => {
            if let Some(binding) = &occurrence.actual.placement_action {
                if binding.participant.object != holder {
                    return Err("keyword action placed on another object".into());
                }
                (Route::Instruction, binding.participant.controller)
            } else {
                let chooser = counter_placement::chosen_placer(before, &occurrence.proposed)?;
                (Route::Instruction, chooser.unwrap_or(*player))
            }
        }
        (
            BatchCause::Instruction { player, .. },
            ProposedEvent::GivePlayerCounters {
                player: recipient,
                counters,
            },
            CounterHolder::Player { player: holder },
        ) if *recipient == holder
            && matches!(&change.counter, CounterKind::Named { name }
            if counters.keys().any(|kind| name == kind.name())) =>
        {
            (Route::Instruction, *player)
        }
        (
            BatchCause::PrecombatMainLore,
            ProposedEvent::PutCounters { object, .. },
            CounterHolder::Object {
                object: holder,
                controller,
            },
        ) if *object == holder
            && change.counter == CounterKind::Lore
            && before.state.rules.active == Some(controller) =>
        {
            // CR 505.4, 703.4f, 715.3c.
            (Route::MainPhaseLore, controller)
        }
        (
            BatchCause::SpecialAction {
                player,
                object,
                kind:
                    face_down::SpecialActionKind::TurnFaceUp {
                        route: FaceUpRoute::Morph,
                    },
            },
            ProposedEvent::ChangeFace {
                object: subject,
                change: FaceChange::RevealFront,
            },
            CounterHolder::Object { object: holder, .. },
        ) if object == subject
            && *subject == holder
            && change.counter == CounterKind::PlusOnePlusOne =>
        {
            // CR 702.37b: the player taking the special action pays megamorph.
            (Route::Megamorph, *player)
        }
        (
            BatchCause::AbilityActivation { player, source, .. },
            ProposedEvent::PayCounterCost {
                object,
                cost: CounterCost::Loyalty { change: cost },
            },
            CounterHolder::Object { object: holder, .. },
        ) if source == object
            && *object == holder
            && *cost > Quantity::zero()
            && change.counter == CounterKind::Loyalty =>
        {
            // CR 606.4: the activating player puts the loyalty counters on it.
            (Route::Cost, *player)
        }
        (
            BatchCause::AbilityActivation { player, .. } | BatchCause::Payment { player, .. },
            ProposedEvent::PayCounterCost {
                object,
                cost: CounterCost::Place { counters },
            },
            CounterHolder::Object { object: holder, .. },
        ) if *object == holder && counters.counter == change.counter => (Route::Cost, *player),
        _ => return Err("unclassified committed counter addition".into()),
    };
    if change.placed_by != [placer] || change.with_entry.is_some() {
        return Err("committed counter placer differs from its operation".into());
    }
    Ok(route)
}
fn member_lineage(
    occurrence: &OccurrenceResult,
    facets: &[Facet],
) -> Result<Option<Lineage>, String> {
    if let Some(Facet::Moved { change, .. }) = facets.iter().find(|f| f.kind() == FacetKind::Moved)
        && let Some(redirect) = &change.redirect
    {
        if change.destination != redirect.destination
            || redirect.proposed_destination == redirect.destination
            || redirect.applied.is_empty()
        {
            return Err("zone-change replacement disagrees with the settled move".into());
        }
        return Ok(Some(Lineage {
            proposal: occurrence.id.clone(),
            original: Box::new(occurrence.proposed.clone()),
            applied: redirect.applied.clone(),
            resolved_effect: None,
        }));
    }
    // Only a resolved effect is named. A static regeneration or an Aura's
    // static rule replaces the destruction with no lineage: the receipt says
    // what happened to the permanent, and nothing reads which static did it.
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
        Facet::Life(change) => occurrence.quantities.iter().find(|q| {
            q.player == Some(change.player) && q.holder == change.source && q.counter.is_none()
        }),
        Facet::Mill { player, .. } => occurrence
            .quantities
            .iter()
            .find(|q| q.player == Some(*player)),
        // All buckets share one replacement sequence. The facet and the
        // original proposal retain the per-bucket amounts (CR 614.5, 616.1f).
        Facet::ManaProduced {
            recipient,
            production,
        } => occurrence
            .quantities
            .iter()
            .find(|q| q.player == Some(*recipient) && q.holder == Some(production.source)),
        // A damage balance can join multiple replacement paths. Those
        // paths are kept on the occurrence alongside the placement groups.
        Facet::Counters(change) if occurrence.actual.damage.is_none() => {
            let (holder, player) = match change.holder {
                CounterHolder::Object { object, .. } => (Some(object), None),
                CounterHolder::Player { player } => (None, Some(player)),
            };
            occurrence.quantities.iter().find(|q| {
                q.holder == holder
                    && q.player == player
                    && q.counter.as_ref() == Some(&change.counter)
            })
        }
        _ => None,
    });
    let Some(application) = application else {
        return Ok(None);
    };
    if let Some(Facet::Counters(change)) = facets.iter().find(|f| f.kind() == FacetKind::Counters)
        && change.delta() != application.amount
    {
        return Err("counter change differs from its replaced quantity".into());
    }
    if let Some(Facet::Life(change)) = facets.iter().find(|f| f.kind() == FacetKind::Life)
        && change.amount() != application.amount
    {
        return Err("life change differs from its replaced quantity".into());
    }
    Ok(Some(Lineage {
        proposal: occurrence.id.clone(),
        original: Box::new(occurrence.proposed.clone()),
        applied: application.applied.clone(),
        resolved_effect: None,
    }))
}
fn reduce_history<'a>(
    txn: &RulesTxn,
    actuals: impl IntoIterator<Item = &'a Actual>,
) -> Result<LedgerDelta, String> {
    let mut delta = LedgerDelta::default();
    for actual in actuals {
        let mut push = |player, fact| {
            delta.records.push(txn.history_record(
                HistoryId::Actual(actual.id.clone()),
                player,
                fact,
            ));
        };
        if let Some(entrant) = actual.entrant() {
            let appearance = txn.object_before(entrant)?;
            let resolved = match (actual.facet(FacetKind::Moved), &actual.cause) {
                (
                    Some(Facet::Moved {
                        change,
                        how: MoveKind::Resolved { stack_id },
                        ..
                    }),
                    BatchCause::SpellCompletion { player, .. },
                ) => Some((change, *stack_id, *player)),
                _ => None,
            };
            let completed_cast = resolved.and_then(|(change, stack_id, player)| {
                txn.state.rules.history.cast(stack_id).and_then(|cast| {
                    (cast.spell.object == Some(change.previous) && cast.spell.controller == player)
                        .then_some(stack_id)
                })
            });
            // CR 107.3m, 400.7d, 608.3f, 707.10: the resolving spell, cast or
            // copied, is still owned by its detached entry until the
            // rule step commits.
            let completing_spell = resolved
                .map(|(_, stack_id, _)| CompletedSpell::from_entry(txn, txn.entry(stack_id)?))
                .transpose()?;
            push(
                appearance.controller,
                HistoryFact::Moved {
                    from: actual.zone_change().map(|change| change.from),
                    to: Some(Zone::Battlefield),
                    appearance: Box::new((&appearance).into()),
                    completed_cast,
                    completing_spell,
                    exiling_instruction: None,
                    state_based: false,
                },
            );
        }
        if let Some((prior, _)) = actual.departure() {
            push(
                prior.controller,
                HistoryFact::Moved {
                    from: Some(Zone::Battlefield),
                    to: actual.zone_change().map(|change| change.destination),
                    appearance: Box::new(prior.into()),
                    completed_cast: None,
                    completing_spell: None,
                    exiling_instruction: exiling_instruction(txn, actual),
                    state_based: actual.origin.root == Root::StateBased,
                },
            );
        }
        // CR 701.21a: the sacrifice and its departure share one member, as
        // trigger collection pairs them. The actor is the sacrificing player.
        if let Some(Facet::ZoneAction(ZoneAction::Sacrifice { player })) =
            actual.facet(FacetKind::ZoneAction)
        {
            let (prior, _) = actual.departure().ok_or("missing sacrifice prior")?;
            push(
                *player,
                HistoryFact::Sacrificed {
                    appearance: Box::new(prior.into()),
                },
            );
        }
        if let Some(Facet::Created { creator, .. }) = actual.facet(FacetKind::Created) {
            push(*creator, HistoryFact::CreatedToken {});
        }
        if let Some(Facet::Life(change)) = actual.facet(FacetKind::Life)
            && change.current != change.previous
        {
            push(
                change.player,
                HistoryFact::Life {
                    gain: change.current > change.previous,
                    amount: change.amount(),
                },
            );
        }
        if let Some(Facet::ZoneAction(ZoneAction::Discard { player, cycled })) =
            actual.facet(FacetKind::ZoneAction)
        {
            let card = match actual.facet(FacetKind::Moved) {
                Some(Facet::Moved { change, .. })
                    if matches!(change.destination, Zone::Graveyard { .. }) =>
                {
                    Some(change.successor)
                }
                _ => None,
            };
            let cycled = *cycled;
            push(*player, HistoryFact::Discarded { cycled, card });
        }
        if let Some(Facet::Draw {
            player,
            status: DrawStatus::Completed,
        }) = actual.facet(FacetKind::Draw)
        {
            push(*player, HistoryFact::Drew {});
        }
        if let Some(Facet::KeywordAction {
            player,
            action,
            completion,
        }) = actual.facet(FacetKind::KeywordAction)
        {
            push(
                *player,
                HistoryFact::KeywordAction {
                    action: *action,
                    completion: completion.clone(),
                },
            );
        }
        if let Some(Facet::Damage {
            kind,
            hit,
            resolving_source,
            ..
        }) = actual.facet(FacetKind::Damage)
            && let DamageRecipient::Player { player } = hit.recipient
        {
            let source = txn.settled_damage_source(hit, resolving_source.as_deref())?;
            push(
                player,
                HistoryFact::Damaged {
                    source: Box::new(source.as_deref().unwrap_or(&hit.source).into()),
                    combat: *kind == DamageKind::Combat,
                    amount: hit.amount.clone(),
                },
            );
        }
    }
    Ok(delta)
}

/// CR 400.7j, 603.7c: the receipt joins the committing instruction's
/// cause to this actual departure, independent of the configured trace.
fn exiling_instruction(txn: &RulesTxn, actual: &Actual) -> Option<ExilingInstruction> {
    let movement = actual.zone_change()?;
    if movement.from != Zone::Battlefield || movement.destination != Zone::Exile {
        return None;
    }
    let BatchCause::Instruction {
        stack_id,
        cursor,
        source_block,
        source: Some(source),
        ..
    } = actual.cause
    else {
        return None;
    };
    let program = txn.program_for(txn.entry(stack_id).ok()?).ok()?;
    let name = program.instructions.get(cursor as usize)?.kept()?;
    let mut later = program.instructions.iter().skip(cursor as usize + 1);
    let taken = later.any(|instruction| {
        let Instruction::Kernel { node, .. } = instruction;
        (node.resolution_followup()).is_some_and(|(trigger, _)| {
            let mut takes = trigger.takes().iter();
            takes.any(|take| take.kept().is_some_and(|(_, of)| of == name))
        })
    });
    if !taken {
        return None;
    }
    Some(ExilingInstruction {
        stack_id,
        cursor,
        source_block,
        source,
        successors: movement.landed().collect(),
    })
}
// CR 401.2, 402.3, 404.2, 406.3: the identities that become public in
// one unordered wave do not disclose their earlier hidden positions or IDs.
// Equal keys occupy interchangeable slots under the incarnation reset
// in CR 400.7. Public links such as a commander designation survive.
pub(super) fn unordered_visibility_order(
    txn: &RulesTxn,
    objects: impl Iterator<Item = ObjectId>,
) -> Result<Vec<ObjectId>, String> {
    unordered_visibility_order_with(txn, objects.map(|id| (id, ())))
}

fn unordered_visibility_order_with<K: Copy + Ord>(
    txn: &RulesTxn,
    objects: impl Iterator<Item = (ObjectId, K)>,
) -> Result<Vec<ObjectId>, String> {
    let mut rows = objects
        .map(|(id, continuing_position)| {
            // A departed searcher can retain its found set in the saved
            // turn. Its members all left the game and still have card IDs.
            let object = txn.current(id).ok();
            let zone = object.map(|object| match object.zone {
                Zone::Battlefield => 0,
                Zone::Graveyard { .. } => 1,
                Zone::Exile => 2,
                Zone::Command { .. } => 3,
                Zone::Stack => 4,
                Zone::Hand { .. } => 5,
                Zone::Library { .. } => 6,
            });
            let card = &txn.state.rules.cards[&id.card];
            let commander = txn
                .state
                .rules
                .commanders
                .records
                .keys()
                .position(|card| *card == id.card);
            let selection = match object.and_then(|row| row.entry_selection.as_ref()) {
                Some(EntrySelection::Color { color }) => (Some(*color), None, None, None),
                Some(EntrySelection::CreatureType { kind }) => (None, Some(*kind), None, None),
                Some(EntrySelection::Player { player }) => (None, None, Some(*player), None),
                Some(EntrySelection::Anchor { word }) => (None, None, None, Some(word.clone())),
                None => (None, None, None, None),
            };
            // A generated definition's Oracle ID embeds an engine ID. Its
            // visible template has a name and public printed characteristics.
            let token = txn
                .state
                .rules
                .tokens
                .get(&id.card)
                .map(|_| txn.physical_definition(id.card))
                .transpose()?
                .map(|definition| {
                    let chars = &definition.characteristics;
                    (
                        definition.name.as_str(),
                        chars.kind,
                        &chars.additional_types,
                        &chars.subtypes,
                        &chars.colors,
                        chars.all_creature_types,
                        &chars.power,
                        &chars.toughness,
                        &definition.keywords,
                        &definition.protection_qualities,
                    )
                });
            let key = (
                card.owner,
                zone,
                token.is_none().then_some(card.oracle_id.as_str()),
                token,
                id.face,
                commander,
                object.map(|row| row.controller),
                selection,
                object.is_some_and(|row| row.tapped),
                object
                    .and_then(|row| row.attached_to)
                    .and_then(AttachmentHost::player),
                continuing_position,
            );
            Ok((key, id))
        })
        .collect::<Result<Vec<_>, String>>()?;
    rows.sort_by(|(a, _), (b, _)| a.cmp(b));
    Ok(rows.into_iter().map(|(_, successor)| successor).collect())
}

fn graveyard_arrivals<'a>(
    txn: &RulesTxn,
    before: &RulesTxn,
    movements: impl Iterator<Item = &'a MoveOutcome>,
) -> Result<Vec<ObjectId>, String> {
    // CR 731.3b: a merged permanent's cards keep the order their owner chose,
    // so they take one place among the others. A pile's top is last.
    let mut piles: BTreeMap<ObjectId, Vec<ObjectId>> = BTreeMap::new();
    let mut slots = Vec::new();
    for movement in movements {
        let mut pile: Vec<_> = movement
            .arrivals()
            .filter(|part| matches!(part.destination, Zone::Graveyard { .. }))
            .map(|part| part.successor)
            .collect();
        pile.reverse();
        let Some(first) = pile.first().copied() else {
            continue;
        };
        // The ordered public zones can distinguish otherwise identical
        // predecessors. Cards in a hidden zone have no shared position.
        let position = match movement.from {
            Zone::Stack => before
                .state
                .rules
                .stack
                .iter()
                .position(|entry| entry.source == Some(movement.previous))
                .map(|slot| (0, slot)),
            Zone::Graveyard { owner } => before
                .graveyard(owner)
                .iter()
                .position(|id| *id == movement.previous)
                .map(|slot| (1, slot)),
            _ => None,
        };
        piles.insert(first, pile);
        slots.push((first, position));
    }
    Ok(unordered_visibility_order_with(txn, slots.into_iter())?
        .into_iter()
        .flat_map(|first| piles.remove(&first).unwrap_or_default())
        .collect())
}

fn publish_actuals(
    txn: &mut RulesTxn,
    before: &RulesTxn,
    cause: &BatchCause,
    group: Option<GroupId>,
    occurrences: &[OccurrenceResult],
    reconcile: bool,
) -> Result<(), String> {
    let movements = || occurrences.iter().flat_map(|row| row.actual.moves());
    let hidden_departures = movements()
        .filter(|movement| matches!(movement.from, Zone::Hand { .. } | Zone::Library { .. }))
        .filter_map(|movement| txn.current(movement.successor).ok())
        .filter(|object| {
            matches!(
                object.zone,
                Zone::Battlefield | Zone::Graveyard { .. } | Zone::Exile | Zone::Command { .. }
            ) && object.face_down.is_none()
                && object.exiled_face_down.is_none()
        });
    // Reserve at the settlement boundary, before a trigger can capture a
    // successor and before general visibility walks the physical table.
    let public_order = unordered_visibility_order(txn, hidden_departures.map(|object| object.id))?;
    let battlefield = public_order
        .iter()
        .copied()
        .filter(|id| txn.zone(*id) == Some(Zone::Battlefield))
        .collect::<Vec<_>>();
    let reserve_per_seat = battlefield.len() > 1;
    for &object in &public_order {
        if !reserve_per_seat || txn.zone(object) != Some(Zone::Battlefield) {
            txn.capture_trigger_source_handles(object)?;
        }
    }
    // CR 404.1–3: append once per settled wave. Only actual graveyard
    // arrivals enter the pile, and simultaneous arrivals use public facts.
    for object in graveyard_arrivals(txn, before, movements())? {
        let Zone::Graveyard { owner } = txn.current(object)?.zone else {
            return Err("graveyard arrival changed zone before publication".into());
        };
        txn.capture_trigger_source_handles(object)?;
        txn.rules_mut().graveyards[usize::from(owner.0)].push(object);
    }
    // CR 402.3, 701.23: a simultaneous search result put into a hand
    // gives its owner those cards, without revealing their library order.
    // Draw attempts are separate proposals and keep their sequence.
    if group.is_some() {
        let found = occurrences
            .iter()
            .filter(|row| matches!(row.proposed, ProposedEvent::Move { .. }))
            .flat_map(|row| row.actual.moves())
            .filter(|movement| matches!(movement.from, Zone::Library { .. }))
            .filter_map(|movement| txn.current(movement.successor).ok())
            .filter(|object| matches!(object.zone, Zone::Hand { .. }));
        let hand_order = unordered_visibility_order(txn, found.map(|object| object.id))?;
        if hand_order.len() > 1 {
            for object in hand_order {
                if let Zone::Hand { owner } = txn.current(object)?.zone {
                    txn.reserve_object_handle(owner, object)?;
                }
            }
        }
    }
    let actuals = occurrences
        .iter()
        .map(|o| txn.occurrence_actuals(before, cause, group.as_ref(), o))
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
            if txn.current(o.id).is_err() {
                txn.retain_source_facts(&before.object_before(o.id)?, true);
            }
        }
    }
    // 2. Declaration facts share the settlement identity. Each attack
    // and distinct blocker is one member of its declaration (CR 508–509).
    let mut delta = LedgerDelta::default();
    for (occurrence, members) in occurrences.iter().zip(&actuals) {
        if let Some(change) = &occurrence.actual.turn {
            txn.rules_mut().history.draw_step =
                (change.current.step == TurnStep::Draw).then_some(occurrence.id.batch);
        }
        if occurrence.actual.turn.as_ref().is_some_and(|change| {
            change.current.step == TurnStep::BeginningCombat
                && change.previous.step != TurnStep::BeginningCombat
        }) || (txn.state.rules.history.combat.is_none()
            && (!occurrence.actual.attacks.is_empty() || !occurrence.declared_blocks().is_empty()))
        {
            txn.rules_mut().history.combat = Some(occurrence.id.batch);
        }
        delta.merge(&txn.reduce_history(members)?);
        let mut declaration =
            |role, participant: ObjectBefore, defender, counterparts| -> Result<(), String> {
                let member = u32::try_from(delta.records.len())
                    .map_err(|_| "history declaration member limit")?;
                delta.records.push(txn.history_record(
                    HistoryId::Declaration(EventId {
                        occurrence: occurrence.id.clone(),
                        member,
                    }),
                    participant.controller,
                    HistoryFact::Declared {
                        role,
                        participant: Box::new((&participant).into()),
                        defender,
                        counterparts,
                    },
                ));
                Ok(())
            };
        use mtg_contracts::kir::HistoryCombatRole::{Attacker, Blocker};
        for (attacker, defender, planeswalker) in &occurrence.actual.attacks {
            declaration(
                Attacker,
                before.object_before(*attacker)?,
                planeswalker.is_none().then_some(*defender),
                vec![],
            )?;
        }
        let mut attackers_by_blocker = BTreeMap::<_, BTreeSet<_>>::new();
        for (blocker, attacker) in occurrence.declared_blocks() {
            attackers_by_blocker
                .entry(*blocker)
                .or_default()
                .insert(*attacker);
        }
        // Keep the existing first-seen row order and declaration IDs.
        for (blocker, _) in occurrence.declared_blocks() {
            if let Some(attackers) = attackers_by_blocker.remove(blocker) {
                let counterparts = attackers
                    .into_iter()
                    .map(|attacker| Ok((&before.object_before(attacker)?).into()))
                    .collect::<Result<_, String>>()?;
                declaration(Blocker, before.object_before(*blocker)?, None, counterparts)?;
            }
        }
    }
    if !delta.is_empty() {
        delta.apply(&mut txn.rules_mut().history);
    }
    for member in actuals.iter().flatten() {
        if let Some(Facet::Damage {
            kind: DamageKind::Combat,
            hit,
            ..
        }) = member.facet(FacetKind::Damage)
            && let DamageRecipient::Player { player } = hit.recipient
        {
            // CR 903.10a tracks the physical commander through zone,
            // face and controller changes; CR 903.3c: a merged permanent is
            // each of its commanders.
            for card in txn.commander_cards(hit.source.components()) {
                txn.rules_mut()
                    .commanders
                    .record_damage(card, player, true, &hit.amount)?;
            }
        }
        if let Some(Facet::Mill { player, count }) = member.facet(FacetKind::Mill) {
            txn.remember_library_action(*player, OwnKnowledgeAction::Milled { count: *count })?;
        }
    }
    // 3. CR 611.2b: "as long as" durations end or start, read from the
    // committed group. CR 110.2, 800.4a: control follows both.
    let durations = txn.end_durations()?;
    if reconcile || durations {
        txn.reconcile_controllers()?;
    }
    txn.grant_ascend()?;
    if reserve_per_seat {
        publish::visibility::reserve_battlefield_arrivals(txn, &battlefield)?;
    }
    // 4. Trigger matching and delayed watchers read the facets.
    for actual in actuals.iter().flatten() {
        if let Some(route) = actual.placement_route {
            let change = actual.counters().ok_or("placement has no counter change")?;
            let holder = match change.holder {
                CounterHolder::Object { object, .. } => Some(Box::new(txn.object_before(object)?)),
                CounterHolder::Player { .. } => None,
            };
            for placer in &change.placed_by {
                let record = txn.history_record(
                    HistoryId::Actual(actual.id.clone()),
                    *placer,
                    HistoryFact::CountersPlaced {
                        change: Box::new(change.clone()),
                        holder: holder.clone(),
                        action: match &before.state.rules.frame {
                            Frame::CounterPlacement { transaction } => transaction.action.clone(),
                            _ => None,
                        },
                        route,
                    },
                );
                txn.rules_mut().history.push(record);
            }
        }
    }
    let trigger_order = if public_order.len() > 1 {
        public_order.as_slice()
    } else {
        &[]
    };
    if let Some(events) = &mut txn.table_events {
        events.settled(before, cause, occurrences, &actuals);
    }
    txn.collect_triggers(before, occurrences, &actuals, trigger_order)?;
    // CR 603.8: a state trigger checks after every settled batch, even one
    // in the middle of a resolution.
    txn.collect_state_triggers()?;
    txn.collect_linked_returns();
    // 5. Bounded procedures and the resolving counter step bind the
    // members from this publication.
    if let Some(journal) = txn.actual_journal.as_deref_mut() {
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
        journal.ledger.merge(&delta);
    }
    if matches!(&txn.state.rules.frame, Frame::CounterPlacement { transaction }
            if &transaction.cause == cause)
    {
        txn.finish_counter_batch(occurrences, actuals.iter().flatten())?;
    }
    Ok(())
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
