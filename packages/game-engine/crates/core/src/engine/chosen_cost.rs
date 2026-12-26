//! CR 602.2b, 601.2g-h, 701.9, 701.13, 701.26: choose exact objects
//! after targets and any mana window, then pay all terms in one rule step.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//!
//! Child modules:
//! - `ceiling`: upper bound on mana a player could produce for viewer hints.
//! - `choose`: interactive chosen-object and counter-cost selection frames and stepping.
//! - `contribution`: total-power tap cost contribution calculation and validation.
//! - `mana`: joint preflight of mana and chosen-object tap costs.
//! - `payable`: whether a spell's chosen-object costs can all be paid together.
//! - `record`: recording paid chosen objects, attack facts, disclosure reads, and untapped tracking.
//! - `validate`: snapshot validation of chosen-cost frames, paid objects, and copied payments.
use super::*;
use Act::{Return, Sacrifice, Tap, Untap};
use mtg_contracts::kir::CostNumber;
use mtg_contracts::kir::{Amount, Atom, CounterKind, Part, Pred, Stat, split_source};
use payment::PaymentBinding;

mod ceiling;
mod choose;
pub(super) mod contribution;
mod mana;
mod payable;
mod reach;
mod record;
mod validate;

pub(super) use ceiling::{
    Bound, ManaCeiling, Supply, bound_short, life_ceiling, life_in_reach, mana_ceiling,
    power_may_rise, uses_staying,
};
pub(super) use choose::{
    Choices, coverable, open_choices, pay_chosen_costs, pick_reason, reverse_unpayable_choice,
    total_pick,
};
pub(super) use mana::{ChosenFunding, FundingVerdict};
pub(super) use payable::{SpellPayer, apart};
pub(super) use reach::count_in_reach;
pub(super) use record::{payment_reads, read_term};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::engine) struct PaidObject {
    before: ObjectBefore,
    outcome: CostOutcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    attack: Option<PaidAttack>,
    /// CR 400.2, 400.7: each seat's handle issued before the payment.
    /// None when no seat had one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::engine) handles: Option<Seats<Option<publish::StoredObjectHandle>>>,
    /// CR 701.20a, 708.2: the name the payment made public, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::engine) name: Option<String>,
    /// Which of the invocation's chosen-object costs it paid, in their order.
    #[serde(default, skip_serializing_if = "first_group")]
    pub(super) group: u8,
}
fn first_group(group: &u8) -> bool {
    *group == 0
}

/// CR 400.7, 601.2h: a public payment can outlive the object it names.
/// A choice referring to that incarnation must reuse its recorded handles.
pub(super) fn payment_handles(
    txn: &RulesTxn,
    id: ObjectId,
) -> Option<&Seats<Option<publish::StoredObjectHandle>>> {
    let rules = &txn.state.rules;
    for declaration in last_known::declarations(rules) {
        if let Some(handles) = declaration
            .paid
            .iter()
            .find(|row| row.before.object == id && !row.hidden_origin())
            .and_then(|row| row.handles.as_ref())
        {
            return Some(handles);
        }
        if let Some(row) = declaration.convoked_by.iter().find(|row| row.object == id) {
            return Some(&row.handles);
        }
    }
    rules
        .stack
        .iter()
        .chain(rules.detached.values())
        .filter_map(|entry| entry.payment.receipt.as_deref())
        .flat_map(|costs| {
            costs
                .improvised
                .iter()
                .chain(&costs.waterbent)
                .chain(costs.counters.iter().filter_map(|row| row.on.as_ref()))
        })
        .find(|row| row.object == id)
        .map(|row| &row.handles)
}

impl PaidObject {
    /// CR 608.2h: a permanent the payment left in place still has a live identity.
    pub(in crate::engine) fn stayed(&self) -> Option<ObjectId> {
        matches!(
            self.outcome,
            CostOutcome::Tapped { .. } | CostOutcome::Stayed
        )
        .then_some(self.before.object)
    }

    /// The payment fact alone: the stack entry keeps its display handles and name.
    pub(in crate::engine) fn without_display(self) -> Self {
        Self {
            handles: None,
            name: None,
            ..self
        }
    }
    #[inline]
    pub(in crate::engine) fn is_revealed(&self) -> bool {
        self.outcome == CostOutcome::Revealed
    }
    /// CR 400.2: paid from a hand, where only some seats knew the card.
    #[inline]
    pub(in crate::engine) fn hidden_origin(&self) -> bool {
        matches!(self.before.zone, Zone::Hand { .. })
    }
}

/// CR 506.4, 702.49c: the combat record of an attacking creature just
/// before a cost removed it from combat, read by "attacking the same".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::engine) struct PaidAttack {
    pub(in crate::engine) defender: AttackDefender,
    pub(in crate::engine) defender_removed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum CostOutcome {
    Moved(MoveOutcome),
    Tapped {
        later_untapped: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        contribution: Option<Box<contribution::Contribution>>,
    },
    /// CR 701.20a-b: shown to every player; the card stays in its zone.
    Revealed,
    /// Untapped, exerted or beheld; the permanent stays.
    Stayed,
}

impl RulesTxn {
    #[inline]
    pub(super) fn counter_cost_recipient(
        &self,
        player: PlayerId,
        object: ObjectId,
        filter: Option<&Pred>,
        source: Option<ObjectId>,
    ) -> bool {
        counter_cost_recipient(self, player, object, filter, source)
    }

    #[inline]
    pub(super) fn counter_cost_choices(&self, player: PlayerId, filter: &Pred) -> Vec<ObjectId> {
        counter_cost_choices(self, player, filter)
    }

    /// CR 601.2h: the terms `entry` pays with objects its controller picks,
    /// in the order they are picked. An activation has at most one.
    #[inline]
    pub(super) fn choosing_terms(&self, entry: &StackInstance) -> Result<Vec<LockedTerm>, String> {
        choosing_terms(self, entry)
    }

    #[inline]
    pub(super) fn stack_cost_terms(&self, entry: &StackInstance) -> Option<&Terms<Amount>> {
        stack_cost_terms(self, entry)
    }

    /// CR 107.3a, 601.2b, 602.2b: the most objects an X count can take now.
    #[inline]
    pub(super) fn object_x_limit(&self, entry: &StackInstance) -> Result<Option<Quantity>, String> {
        object_x_limit(self, entry)
    }

    /// CR 601.2f–h: mandatory printed spell terms apply on top of the
    /// locked mana cost. A zone permission only adds its own route's terms.
    #[inline]
    pub(super) fn spell_cost_terms(
        &self,
        entry: &StackInstance,
    ) -> Result<Vec<LockedTerm>, String> {
        spell_cost_terms(self, entry)
    }

    #[inline]
    fn chosen_tap_reservation(&self, entry: &StackInstance) -> bool {
        chosen_tap_reservation(self, entry)
    }

    #[inline]
    pub(super) fn source_tap_payable(
        &self,
        player: PlayerId,
        source: ObjectId,
    ) -> Result<bool, String> {
        source_symbol_payable(self, player, source, false)
    }

    #[inline]
    pub(super) fn source_symbol_payable(
        &self,
        player: PlayerId,
        source: ObjectId,
        untap: bool,
    ) -> Result<bool, String> {
        source_symbol_payable(self, player, source, untap)
    }

    #[inline]
    pub(super) fn eligible_cost_objects(
        &self,
        player: PlayerId,
        source: impl Into<Option<ObjectId>>,
        cost: &Things,
        reserve_source_tap: bool,
    ) -> Result<Vec<ObjectId>, String> {
        eligible_cost_objects(self, player, source.into(), cost, reserve_source_tap)
    }

    #[inline]
    pub(super) fn can_choose_cost<A: CostNumber>(
        &self,
        player: PlayerId,
        source: ObjectId,
        terms: &Terms<A>,
        cost: &Things,
        label: Option<KeywordAbility>,
        mana: Option<&ManaCost>,
    ) -> Result<bool, String> {
        can_choose_cost(self, player, source, terms, cost, label, mana)
    }

    #[inline]
    pub(super) fn chosen_cost_payable(
        &self,
        player: PlayerId,
        source: impl Into<Option<ObjectId>>,
        cost: &Things,
        reserve_source_tap: bool,
        selected: &[ObjectId],
    ) -> Result<bool, String> {
        chosen_cost_payable(
            self,
            player,
            source.into(),
            cost,
            reserve_source_tap,
            selected,
        )
    }
}

fn counter_cost_recipient(
    txn: &RulesTxn,
    player: PlayerId,
    object: ObjectId,
    filter: Option<&Pred>,
    source: Option<ObjectId>,
) -> bool {
    txn.current(object).is_ok_and(|row| {
        row.present_on_battlefield()
            && row.controller == player
            && filter.is_none_or(|filter| {
                let (own, rest) = split_source(filter);
                own.is_none_or(|own| own == (source == Some(object)))
                    && crate::query::matches_battlefield_pred(&txn.object_facts(row), player, &rest)
                        .is_yes()
            })
    })
}

fn counter_cost_choices(txn: &RulesTxn, player: PlayerId, filter: &Pred) -> Vec<ObjectId> {
    txn.state
        .rules
        .objects
        .values()
        .filter(|row| counter_cost_recipient(txn, player, row.id, Some(filter), None))
        .map(|row| row.id)
        .collect()
}

/// CR 118.3, 601.2h: an open removal sees all counters before selection.
/// After binding, only the exact kind the payer chose can fund the cost.
pub(super) fn counter_term_recipient<A: CostNumber>(
    txn: &RulesTxn,
    player: PlayerId,
    object: ObjectId,
    term: &CostTerm<A>,
    bound: Option<&CounterKind>,
    source: Option<ObjectId>,
) -> bool {
    counter_cost_recipient(txn, player, object, term.counters_on_one(), source)
        && match term {
            CostTerm::Counters {
                put: false,
                kind,
                n,
                ..
            } => txn
                .current(object)
                .is_ok_and(|row| row.counters_of(kind.named().or(bound)) >= n.least()),
            _ => true,
        }
}

pub(super) fn counter_term_choices<A: CostNumber>(
    txn: &RulesTxn,
    player: PlayerId,
    term: &CostTerm<A>,
    source: Option<ObjectId>,
) -> Vec<ObjectId> {
    txn.state
        .rules
        .objects
        .values()
        .filter(|row| counter_term_recipient(txn, player, row.id, term, None, source))
        .map(|row| row.id)
        .collect()
}

/// A cost that takes chosen objects, with the objects when nobody is asked
/// for them as it is paid: those picked while the spell was announced (CR
/// 601.2b), or none yet for a random cost, drawn after the others are paid,
/// and for one that takes all (`take_all`).
type ChoosingTerm = (LockedTerm, Option<Vec<ObjectId>>);

fn choosing_terms(txn: &RulesTxn, entry: &StackInstance) -> Result<Vec<LockedTerm>, String> {
    let terms = choosing(txn, entry)?.into_iter();
    Ok(terms.map(|(term, _)| term).collect())
}

fn choosing(txn: &RulesTxn, entry: &StackInstance) -> Result<Vec<ChoosingTerm>, String> {
    let settled = |term: LockedTerm| {
        let unasked = (term.things()).is_some_and(|cost| cost.random || cost.takes_all());
        (term, unasked.then(Vec::new))
    };
    if let StackKind::Activated { .. } = entry.kind {
        let mut chosen = vec![];
        for term in txn.entry_activated(entry)?.cost().terms.iter() {
            if term.things().is_some() || term.counters_on_one().is_some() {
                chosen.extend(term.locked(entry.declaration.x.as_ref())?.map(settled));
            }
        }
        return Ok(chosen);
    }
    if !entry.kind.is_spell() || txn.is_spell_copy(entry) {
        return Ok(vec![]);
    }
    Ok((spell_terms(txn, entry)?.into_iter())
        .filter(|(term, _)| term.things().is_some() || term.counters_on_one().is_some())
        .map(|(term, picked)| {
            if picked.is_some() {
                (term, picked)
            } else {
                settled(term)
            }
        })
        .collect())
}

/// Whether paying for `entry` still asks which objects pay.
pub(super) fn asks_objects(txn: &RulesTxn, entry: &StackInstance) -> Result<bool, String> {
    Ok(choosing(txn, entry)?
        .iter()
        .any(|(_, picked)| picked.is_none()))
}

/// The terms of `entry` whose objects are still to be chosen, drawn or taken.
pub(super) fn terms_to_come(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<Vec<LockedTerm>, String> {
    let terms = choosing(txn, entry)?.into_iter();
    Ok(terms
        .filter(|(_, picked)| picked.as_ref().is_none_or(Vec::is_empty))
        .map(|(term, _)| term)
        .collect())
}

/// The groups of the costs at the front that nobody is asked for, from
/// `picks.len()` on.
fn add_settled(picks: &mut Vec<Vec<ObjectId>>, terms: &[ChoosingTerm]) {
    let settled = terms[picks.len()..]
        .iter()
        .map_while(|(_, picked)| picked.clone());
    picks.extend(settled.collect::<Vec<_>>());
}

/// The objects known before any is asked for. Without the others, a payment
/// that needs them fails.
pub(super) fn settled_binding(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<PaymentBinding, String> {
    let mut selected = vec![];
    add_settled(&mut selected, &choosing(txn, entry)?);
    take_all(txn, entry, &mut selected)?;
    Ok(PaymentBinding {
        selected,
        counter: None,
    })
}

/// CR 601.2h: give each cost that takes all of something what the other
/// groups leave, once all of them are known.
pub(super) fn take_all(
    txn: &RulesTxn,
    entry: &StackInstance,
    selected: &mut [Vec<ObjectId>],
) -> Result<(), String> {
    let terms = txn.choosing_terms(entry)?;
    let payer = (entry.controller, entry.source_id()?);
    for (index, term) in terms.iter().enumerate().take(selected.len()) {
        if term.things().is_some_and(|cost| cost.takes_all()) {
            selected[index] = left_for(txn, payer, &terms, selected, index)?;
        }
    }
    Ok(())
}

/// Every object picked while the spell was announced, and what it does.
pub(super) fn early_picks(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<Vec<(Act, ObjectId)>, String> {
    let slots = optional_costs::pick_slots(txn, entry)?;
    let picked = slots.iter().flat_map(|slot| {
        let objects = slot.picked.map_or(&[][..], |pick| &pick.objects);
        objects.iter().map(|id| (slot.cost.act, *id))
    });
    Ok(picked.collect())
}

fn stack_cost_terms<'txn>(
    txn: &'txn RulesTxn,
    entry: &StackInstance,
) -> Option<&'txn Terms<Amount>> {
    entry.kind.activated()?;
    Some(&txn.entry_activated(entry).ok()?.cost().terms)
}
fn spell_cost_terms(txn: &RulesTxn, entry: &StackInstance) -> Result<Vec<LockedTerm>, String> {
    let terms = spell_terms(txn, entry)?.into_iter();
    Ok(terms.map(|(term, _)| term).collect())
}

/// Each term a spell owes, with the objects already picked for it.
fn spell_terms(txn: &RulesTxn, entry: &StackInstance) -> Result<Vec<ChoosingTerm>, String> {
    // CR 601.2f, 118.5: a required term's X locks to the announced X; paying
    // 0 life is no action.
    let mut terms = vec![];
    let definition = txn.stack_definition(entry)?;
    for term in definition.required_terms() {
        terms.extend(
            term.locked(entry.declaration.x.as_ref())?
                .filter(|term| !matches!(term, CostTerm::Life(CostN::Is(life)) if life.is_zero())),
        );
    }
    let mut terms: Vec<_> = terms.into_iter().map(|term| (term, None)).collect();
    let is_copy = txn.is_spell_copy(entry);
    if !is_copy && let Some(selected) = &entry.declaration.options {
        for (key, cost) in txn.optional_cost_declarations(entry)? {
            let Some(row) = selected.iter().find(|row| row.option == key) else {
                continue;
            };
            // CR 601.2f, 702.157a: each announced payment is owed in full.
            for term in cost.fixed_terms().iter() {
                if let (Some(picked), Some(cost)) = (&row.picked, term.things()) {
                    terms.extend(picked_term(cost, picked)?);
                    continue;
                }
                let term = term.times(row.times).ok_or("optional cost payments")?;
                terms.push((term, None));
            }
        }
    }
    if let (Some(modal), Some(mask)) = (&definition.modal_spell, entry.declaration.modes) {
        let owed = modal.selected_cost(mask, is_copy)?.terms.0.into_iter();
        terms.extend(owed.map(|term| (term, None)));
    }
    if let Some(from) = entry.cast_zone() {
        let route = txn.route_terms(definition, from, entry.permission(), entry.effect_price());
        let picked = entry.cast.as_ref().and_then(|cast| cast.picked.as_ref());
        for term in &*route {
            match (picked, term.things()) {
                (Some(picked), Some(cost)) => terms.extend(picked_term(cost, picked)?),
                _ => terms.push((term.clone(), None)),
            }
        }
    }
    Ok(terms)
}

/// The term `picked` pays; none when the caster picked no object.
fn picked_term(cost: &Things, picked: &cast::EarlyPick) -> Result<Option<ChoosingTerm>, String> {
    let count = u32::try_from(picked.objects.len()).map_err(|_| "cost picks")?;
    let cost = cost.clone().number(CostN::of(i64::from(count)));
    Ok((count > 0).then(|| (CostTerm::Things(cost), Some(picked.objects.clone()))))
}
fn chosen_tap_reservation(txn: &RulesTxn, entry: &StackInstance) -> bool {
    txn.stack_cost_terms(entry).is_some_and(Terms::taps_source)
}
/// CR 107.5-6: whether `source` can pay its own {T}, or {Q} to `untap`.
fn source_symbol_payable(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    untap: bool,
) -> Result<bool, String> {
    // CR 302.6 applies to the source's own symbol only.
    let Ok(o) = txn.current(source) else {
        return Ok(false);
    };
    Ok(o.present_on_battlefield()
        && o.controller == player
        && o.tapped == untap
        && (o.attack_ready
            || !txn.is_battlefield_creature(source)?
            || txn.has_keyword(source, KeywordAbility::Haste)?))
}
fn eligible_cost_objects(
    txn: &RulesTxn,
    player: PlayerId,
    source: Option<ObjectId>,
    cost: &Things,
    reserve_source_tap: bool,
) -> Result<Vec<ObjectId>, String> {
    if reserve_source_tap
        && !match source {
            Some(source) => txn.source_tap_payable(player, source)?,
            None => false,
        }
    {
        return Ok(vec![]);
    }
    // CR 607.2d: "a creature of the chosen type".
    let told;
    let cost = if cost.filters().any(Pred::reads_kept_answer) {
        let kept = txn.kept(txn.current(source.ok_or("a choice kept by no object")?)?);
        let mut bound = cost.clone();
        for part in &mut bound.any_of {
            part.filter = (part.filter).with_kept(&|link| kept.value(link).cloned());
        }
        told = bound;
        &told
    } else {
        cost
    };
    // CR 702.78a: it shares a color with the spell being cast.
    let colored;
    let cost = if (cost.filters()).any(|filter| filter.0.iter().any(Atom::shares_source_color)) {
        let colors = txn
            .color_layer(source.ok_or("a color shared with no object")?)?
            .colors
            .clone();
        if colors.is_empty() {
            return Ok(vec![]);
        }
        let of = |color| Pred(vec![Atom::Color { color }]);
        let shares = Atom::AnyOf {
            alternatives: colors.into_iter().map(of).collect(),
        };
        let mut bound = cost.clone();
        (bound.any_of.iter_mut().flat_map(|part| &mut part.filter.0))
            .filter(|atom| atom.shares_source_color())
            .for_each(|atom| *atom = shares.clone());
        colored = bound;
        &colored
    } else {
        cost
    };
    if cost.act == Sacrifice {
        let of = |part: &Part| {
            txn.sacrifice_cost_candidates(player, &part.filter, source.filter(|_| part.another))
        };
        let mut found: Vec<_> = cost.any_of.iter().flat_map(of).collect();
        if cost.any_of.len() > 1 {
            found.sort_unstable();
            found.dedup();
        }
        return Ok(found);
    }
    Ok(txn
        .state
        .rules
        .objects
        .values()
        .filter(|object| {
            let own = Some(object.id) == source;
            !(own && cost.act == Tap && reserve_source_tap)
                && cost_candidate(txn, player, cost, object, own)
        })
        .map(|object| object.id)
        .collect())
}
fn object_x_limit(txn: &RulesTxn, entry: &StackInstance) -> Result<Option<Quantity>, String> {
    let count = if entry.kind.activated().is_some() {
        let terms = &txn.entry_activated(entry)?.cost().terms;
        // CR 118.3, 606.6: no more counters than there are.
        match terms.iter().find(|term| term.announces_counter_x()) {
            Some(CostTerm::Player { kind, .. }) => {
                return Ok(Some(
                    txn.player_counter_total(entry.controller, Some(*kind)),
                ));
            }
            Some(CostTerm::Counters { .. }) => {
                let (kind, _) = terms.picked_removal().ok_or("counters of no kind")?;
                return txn
                    .counter_removal_balance(entry.source_id()?, kind)
                    .map(Some);
            }
            Some(_) => {
                let source = txn.current(entry.source_id()?)?;
                return Ok(Some(source.counters_of(Some(&CounterKind::Loyalty))));
            }
            None => {}
        }
        let Some(cost) = terms.things().filter(|cost| cost.announces_x()) else {
            return Ok(None);
        };
        let source = entry.source_id()?;
        txn.eligible_cost_objects(entry.controller, source, cost, terms.taps_source())?
            .len()
    } else if entry.kind.is_spell() && !txn.is_spell_copy(entry) {
        let Some(cost) = txn
            .stack_definition(entry)?
            .required_terms()
            .find_map(|term| term.things().filter(|cost| cost.announces_x()))
        else {
            return Ok(None);
        };
        // The spell on the stack is no candidate for its own cost.
        let found = txn.eligible_cost_objects(entry.controller, entry.source, cost, false)?;
        found.iter().filter(|id| Some(**id) != entry.source).count()
    } else {
        return Ok(None);
    };
    Ok(Some(Quantity::from(
        i64::try_from(count).map_err(|_| "object X limit")?,
    )))
}
/// Whether the announcement under way reserved `object` to tap, or to exile
/// for delve, for its cost (`Casting::tap_payment`).
fn tap_reserved(txn: &RulesTxn, object: ObjectId) -> bool {
    txn.state
        .rules
        .frame
        .announcement()
        .and_then(|cast| cast.tap_payment.as_ref())
        .is_some_and(|picks| picks.iter().any(|(id, _)| *id == object))
}
/// CR 118.3: whether `cost` can take `object`; `own` if that is the source.
fn cost_candidate(
    txn: &RulesTxn,
    player: PlayerId,
    cost: &Things,
    object: &Object,
    own: bool,
) -> bool {
    let controlled = object.present_on_battlefield() && object.controller == player;
    let in_zone = |part: &&Part| {
        !(own && part.another)
            && match part.zone {
                CostCardZone::Hand => object.zone == (Zone::Hand { owner: player }),
                CostCardZone::Graveyard => object.zone == (Zone::Graveyard { owner: player }),
                CostCardZone::Battlefield => controlled,
                CostCardZone::BattlefieldOrGraveyard => {
                    controlled || object.zone == (Zone::Graveyard { owner: player })
                }
            }
    };
    // CR 601.2h: a permanent reserved to tap for convoke or improvise can't
    // also tap for this cost, nor can a card reserved for delve pay it.
    if cost.act == Tap && object.tapped
        || (cost.act == Tap || object.zone != Zone::Battlefield) && tap_reserved(txn, object.id)
        || cost.act == Untap && !object.tapped
    {
        return false;
    }
    let mut parts = cost.any_of.iter().filter(in_zone).peekable();
    // CR 111.7, 704.5d: a token pays as a permanent before the next
    // state-based actions make it cease to exist outside the battlefield.
    if parts.peek().is_none()
        || object.zone != Zone::Battlefield && txn.state.rules.tokens.contains_key(&object.id.card)
    {
        return false;
    }
    let facts = txn.object_facts(object);
    parts.any(|part| {
        if matches!(cost.act, Tap | Untap) {
            crate::query::matches_battlefield_pred(&facts, player, &part.filter)
        } else {
            crate::query::matches_pred(&facts, player, &part.filter)
        }
        .is_yes()
    })
}
/// The keyword of the activation being paid for, which decides what a
/// creature contributes to its total-power cost.
fn activation_label(txn: &RulesTxn) -> Result<Option<KeywordAbility>, String> {
    match txn.top()? {
        entry if entry.kind.activated().is_some() => Ok(txn.entry_activated(entry)?.keyword),
        _ => Ok(None),
    }
}
/// What `object` adds to a total its payer has to reach.
fn weight(
    txn: &RulesTxn,
    object: ObjectId,
    stat: Stat,
    label: Option<KeywordAbility>,
) -> Result<Quantity, String> {
    match stat {
        Stat::Power => contribution::power(txn, object, label),
        stat => Ok(txn.stat_of(&txn.object_before(object)?, stat)),
    }
}

/// CR 601.2h, 701.59b, 702.122a: a member is possible if it can reach the
/// threshold with all other positive contributions.
pub(super) fn total_choices(
    txn: &RulesTxn,
    eligible: &[ObjectId],
    (stat, minimum): (Stat, u32),
    label: Option<KeywordAbility>,
) -> Result<Vec<(ObjectId, Quantity)>, String> {
    let required = Quantity::from(i64::from(minimum));
    let mut possible = Quantity::zero();
    let mut choices = vec![];
    for &object in eligible {
        let power = weight(txn, object, stat, label)?;
        if !power.is_negative() {
            possible.add(&power);
        }
        choices.push((object, power));
    }
    choices.retain(|(_, power)| {
        if !power.is_negative() {
            return possible >= required;
        }
        let mut total = possible.clone();
        total.add(power);
        total >= required
    });
    Ok(choices)
}
fn can_choose_cost<A: CostNumber>(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    terms: &Terms<A>,
    cost: &Things,
    label: Option<KeywordAbility>,
    mana: Option<&ManaCost>,
) -> Result<bool, String> {
    let eligible = txn.eligible_cost_objects(player, source, cost, terms.taps_source())?;
    if let Some(total) = cost.total() {
        return Ok(!total_choices(txn, &eligible, total, label)?.is_empty());
    }
    // CR 107.3a, 601.2b: offered before X is announced, an X term counts
    // at its least legal value 0.
    if eligible.len() < cost.least_count() {
        return Ok(false);
    }
    if let Some(mana) = mana.filter(|_| cost.act != Sacrifice) {
        txn.chosen_cost_funding(
            mana,
            ChosenFunding {
                player,
                use_on: txn.activation_mana_use(player, source)?,
                cost,
                eligible: &eligible,
                reserved_tap: terms.taps_source().then_some(source),
            },
        )
        .map(FundingVerdict::allows_offer)
    } else {
        Ok(true)
    }
}

/// CR 601.2h: whether paying `a` with an object leaves it unable to pay `b`.
/// A permanent tapped or a card revealed first can still be given up.
pub(super) fn rivals(a: &Things, b: &Things) -> bool {
    a.act == b.act && matches!(a.act, Tap | Untap) || a.act.gives_up() && b.act.gives_up()
}

/// CR 601.2h: whether `selected` pays `terms`, one group for each, with no
/// object given up or tapped twice.
pub(super) fn picks_payable(
    txn: &RulesTxn,
    entry: &StackInstance,
    terms: &[LockedTerm],
    selected: &[Vec<ObjectId>],
    counter: Option<&CounterKind>,
) -> Result<bool, String> {
    if selected.len() != terms.len() {
        return Ok(false);
    }
    let (player, source) = (entry.controller, entry.source_id()?);
    let reserved = txn.chosen_tap_reservation(entry);
    for (index, (term, picked)) in terms.iter().zip(selected).enumerate() {
        let payable = match term.things() {
            // CR 601.2h: a random cost is drawn from what the others leave.
            Some(cost) if cost.random && picked.is_empty() => {
                let pool = left_for(txn, (player, source), terms, selected, index)?;
                pool.len() >= cost.locked_count()? as usize
            }
            // CR 601.2h: it is filled once every other group is picked.
            Some(cost) if cost.takes_all() => {
                *picked == left_for(txn, (player, source), terms, selected, index)?
                    || picked.is_empty() && terms.len() < txn.choosing_terms(entry)?.len()
            }
            Some(cost) => {
                txn.chosen_cost_payable(player, source, cost, reserved, picked)?
                    && !(terms.iter().zip(&selected[..index])).any(|(prior, taken)| {
                        (prior.things()).is_some_and(|prior| rivals(prior, cost))
                            && taken.iter().any(|id| picked.contains(id))
                    })
            }
            None => {
                matches!(picked.as_slice(), [id] if counter_term_recipient(txn, player, *id, term, counter, Some(source)))
            }
        };
        if !payable {
            return Ok(false);
        }
    }
    Ok(true)
}

/// CR 601.2h, 701.9b: what a random cost at `index` is drawn from, and what
/// one that takes all takes: every object that can pay it and that no other
/// cost gives up. Ascending.
pub(super) fn left_for(
    txn: &RulesTxn,
    (player, source): (PlayerId, impl Into<Option<ObjectId>>),
    terms: &[LockedTerm],
    selected: &[Vec<ObjectId>],
    index: usize,
) -> Result<Vec<ObjectId>, String> {
    let cost = (terms.get(index).and_then(CostTerm::things)).ok_or("missing unasked cost")?;
    let mut pool = txn.eligible_cost_objects(player, source, cost, false)?;
    for (other, (term, picked)) in terms.iter().zip(selected).enumerate() {
        let gone = |other: &Things| rivals(other, cost);
        if other != index && term.things().is_some_and(gone) {
            pool.retain(|id| !picked.contains(id));
        }
    }
    pool.sort_unstable();
    Ok(pool)
}

fn chosen_cost_payable(
    txn: &RulesTxn,
    player: PlayerId,
    source: Option<ObjectId>,
    cost: &Things,
    reserve_source_tap: bool,
    selected: &[ObjectId],
) -> Result<bool, String> {
    let eligible = txn.eligible_cost_objects(player, source, cost, reserve_source_tap)?;
    if !valid_selection(selected, &eligible) {
        return Ok(false);
    }
    if let Some(least) = cost.total() {
        return reaches(txn, selected, least, activation_label(txn)?);
    }
    if cost.takes_all() {
        return Ok(selected.len() == eligible.len());
    }
    Ok(u32::try_from(selected.len()) == Ok(cost.locked_count()?))
}

/// CR 701.59a, 702.122a: whether `selected` together come to the least total.
pub(super) fn reaches(
    txn: &RulesTxn,
    selected: &[ObjectId],
    (stat, least): (Stat, u32),
    label: Option<KeywordAbility>,
) -> Result<bool, String> {
    let mut total = Quantity::zero();
    for &object in selected {
        total.add(&weight(txn, object, stat, label)?);
    }
    Ok(total >= Quantity::from(i64::from(least)))
}

pub(super) fn valid_selection(selected: &[ObjectId], eligible: &[ObjectId]) -> bool {
    selected.windows(2).all(|w| w[0] < w[1])
        && selected.iter().all(|id| eligible.binary_search(id).is_ok())
}
