//! CR 602.2b, 601.2g-h, 701.9, 701.13, 701.26: choose exact objects
//! after targets and any mana window, then pay all terms in one rule step.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use ChosenCostAction::{Discard, Exile, ReturnToHand, Reveal, Sacrifice, Tap};
use activation_payment::PaymentBinding;
use mtg_contracts::LifeAmount;
use mtg_contracts::kir::{Amount, Atom, CounterKind, Pred};

mod ceiling;
pub(super) mod contribution;
mod mana;
mod payable;
pub(super) use ceiling::{Bound, ManaCeiling, bound_short, mana_ceiling};
pub(super) use mana::{ChosenFunding, FundingVerdict};
pub(super) use payable::SpellPayer;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::engine) struct PaidObject {
    before: ObjectBefore,
    outcome: CostOutcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    attack: Option<PaidAttack>,
    /// CR 400.2, 400.7: each seat's handle issued before the payment.
    #[serde(default, skip_serializing_if = "no_handles")]
    pub(in crate::engine) handles: [Option<publish::StoredObjectHandle>; 4],
    /// CR 701.20a, 708.2: the name the payment made public, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(in crate::engine) name: Option<String>,
    /// Which of the invocation's chosen-object costs it paid, in their order.
    #[serde(default, skip_serializing_if = "first_group")]
    group: u8,
}
fn first_group(group: &u8) -> bool {
    *group == 0
}
fn no_handles(handles: &[Option<publish::StoredObjectHandle>; 4]) -> bool {
    handles.iter().all(Option::is_none)
}
impl PaidObject {
    /// The payment fact alone: the stack entry keeps its display handles and name.
    pub(in crate::engine) fn without_display(self) -> Self {
        Self {
            handles: Default::default(),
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
}

impl RulesTxn {
    #[inline]
    pub(super) fn counter_cost_recipient(
        &self,
        player: PlayerId,
        object: ObjectId,
        filter: Option<&Pred>,
    ) -> bool {
        counter_cost_recipient(self, player, object, filter)
    }

    #[inline]
    pub(super) fn counter_cost_choices(&self, player: PlayerId, filter: &Pred) -> Vec<ObjectId> {
        counter_cost_choices(self, player, filter)
    }

    #[inline]
    pub(super) fn chosen_cost_frame(cast: Casting) -> Frame {
        chosen_cost_frame(cast)
    }

    /// CR 601.2h: the terms `entry` pays with objects its controller picks,
    /// in the order they are picked. An activation has at most one.
    #[inline]
    pub(super) fn choosing_terms(&self, entry: &StackInstance) -> Result<Vec<CostTerm>, String> {
        choosing_terms(self, entry)
    }

    /// CR 601.2h: the term whose objects are being picked now.
    #[inline]
    pub(super) fn asked_term(&self) -> Result<CostTerm, String> {
        asked_term(self)
    }

    #[inline]
    pub(super) fn stack_cost_terms(
        &self,
        entry: &StackInstance,
    ) -> Option<&ActivationCost<Amount>> {
        stack_cost_terms(self, entry)
    }

    /// CR 107.3a, 601.2b, 602.2b: the most objects an X count can take now.
    #[inline]
    pub(super) fn object_x_limit(&self, entry: &StackInstance) -> Result<Option<Quantity>, String> {
        object_x_limit(self, entry)
    }

    #[inline]
    pub(super) fn locked_activation_chosen(
        &self,
        entry: &StackInstance,
    ) -> Result<Option<ChosenObjectCost>, String> {
        locked_activation_chosen(self, entry)
    }

    /// CR 601.2f–h: mandatory printed spell terms apply on top of the
    /// locked mana cost. A zone permission only adds its own route's terms.
    #[inline]
    pub(super) fn spell_cost_terms(&self, entry: &StackInstance) -> Result<Vec<CostTerm>, String> {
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
        source_tap_payable(self, player, source)
    }

    /// `receipt`: the payment keeps a receipt (a cost, not a resolution
    /// payment), which a returned token cannot satisfy.
    #[inline]
    pub(super) fn eligible_cost_objects(
        &self,
        player: PlayerId,
        source: ObjectId,
        cost: &ChosenObjectCost,
        reserve_source_tap: bool,
        receipt: bool,
    ) -> Result<Vec<ObjectId>, String> {
        eligible_cost_objects(self, player, source, cost, reserve_source_tap, receipt)
    }

    #[inline]
    pub(super) fn can_choose_cost<A: LifeAmount>(
        &self,
        player: PlayerId,
        source: ObjectId,
        terms: &ActivationCost<A>,
        cost: &ChosenObjectCost,
        label: Option<ActivationKeyword>,
        mana: Option<&ManaCost>,
    ) -> Result<bool, String> {
        can_choose_cost(self, player, source, terms, cost, label, mana)
    }

    #[inline]
    pub(super) fn chosen_cost_request(
        &self,
        counter_source: Option<ObjectId>,
    ) -> Result<Option<Decision<Rules>>, String> {
        chosen_cost_request(self, counter_source)
    }

    #[inline]
    pub(super) fn chosen_cost_step(
        &mut self,
        cast: Casting,
        counter_source: Option<ObjectId>,
    ) -> Result<(), String> {
        chosen_cost_step(self, cast, counter_source)
    }

    #[inline]
    pub(super) fn chosen_cost_payable(
        &self,
        player: PlayerId,
        source: ObjectId,
        cost: &ChosenObjectCost,
        reserve_source_tap: bool,
        selected: &[ObjectId],
    ) -> Result<bool, String> {
        chosen_cost_payable(self, player, source, cost, reserve_source_tap, selected)
    }

    #[inline]
    pub(super) fn record_chosen_payment(
        &mut self,
        before: &RulesTxn,
        occurrences: Vec<(u8, OccurrenceResult)>,
        tap_facts: Vec<ObjectBefore>,
        attacks: &[(ObjectId, PaidAttack)],
    ) -> Result<(), String> {
        record_chosen_payment(self, before, occurrences, tap_facts, attacks)
    }

    /// CR 506.4: each selected attacking creature's record before payment.
    #[inline]
    pub(super) fn chosen_cost_attacks(&self, selected: &[ObjectId]) -> Vec<(ObjectId, PaidAttack)> {
        chosen_cost_attacks(self, selected)
    }

    /// CR 702.49c, 506.4c, 508.4a: the defender the one paid creature was
    /// attacking, unless its planeswalker had left combat.
    #[inline]
    pub(in crate::engine) fn paid_cost_attack(
        &self,
        entry: &StackInstance,
    ) -> Option<AttackDefender> {
        paid_cost_attack(self, entry)
    }

    /// CR 701.20a: a card revealed to pay a cost stays revealed from
    /// announcement until its spell or ability leaves the stack.
    #[inline]
    pub(in crate::engine) fn cost_revealed(&self, object: ObjectId) -> bool {
        cost_revealed(self, object)
    }

    /// CR 118.8, 707.10: the one object paid for a chosen-object cost,
    /// beside any reserved source tap; a spell copy holds the original's.
    #[inline]
    pub(in crate::engine) fn paid_cost_object<'e>(
        &self,
        entry: &'e StackInstance,
    ) -> Option<&'e ObjectBefore> {
        paid_cost_object(self, entry)
    }

    /// CR 118.8: the amount a resolution reads from its paid cost.
    #[inline]
    pub(in crate::engine) fn paid_cost_amount(
        &self,
        entry: &StackInstance,
    ) -> Result<Quantity, String> {
        paid_cost_amount(self, entry)
    }

    #[inline]
    pub(super) fn mark_chosen_cost_untapped(&mut self, object: ObjectId) {
        mark_chosen_cost_untapped(self, object)
    }

    #[inline]
    pub(super) fn revalidate_chosen_cost_departure(&mut self) -> Result<(), String> {
        revalidate_chosen_cost_departure(self)
    }

    #[inline]
    pub(super) fn validate_chosen_cost_frame(
        &self,
        entry: &StackInstance,
        cast: &Casting,
        counter_source: Option<ObjectId>,
    ) -> Result<(), String> {
        validate_chosen_cost_frame(self, entry, cast, counter_source)
    }

    #[inline]
    pub(super) fn validate_paid_chosen_cost(&self, entry: &StackInstance) -> Result<(), String> {
        validate_paid_chosen_cost(self, entry)
    }

    #[inline]
    pub(super) fn copied_payment(&self, entry: &StackInstance) -> Result<Vec<PaidObject>, String> {
        copied_payment(self, entry)
    }

    #[inline]
    pub(super) fn valid_copied_payment(
        &self,
        definition: &Definition,
        caster: PlayerId,
        paid: &[PaidObject],
    ) -> Result<bool, String> {
        valid_copied_payment(self, definition, caster, paid)
    }

    /// CR 601.2h: `entry`'s chosen-object costs with what paid each; a
    /// reserved source tap is the source's own term.
    #[inline]
    pub(super) fn chosen_paid_objects<'e>(
        &self,
        entry: &'e StackInstance,
    ) -> Result<Vec<(ChosenObjectCost, &'e [PaidObject])>, String> {
        chosen_paid_objects(self, entry)
    }

    /// The first of them, which a scalar read and a spell copy take: the
    /// printed one whenever the spell has one.
    #[inline]
    pub(super) fn paid_object_cost(
        &self,
        entry: &StackInstance,
    ) -> Result<Option<ChosenObjectCost>, String> {
        paid_object_cost(self, entry)
    }

    #[inline]
    pub(super) fn validate_paid_object(
        &self,
        player: PlayerId,
        paid: &PaidObject,
        action: ChosenCostAction,
    ) -> Result<(), String> {
        validate_paid_object(self, player, paid, action)
    }
}

fn chosen_paid_objects<'e>(
    txn: &RulesTxn,
    entry: &'e StackInstance,
) -> Result<Vec<(ChosenObjectCost, &'e [PaidObject])>, String> {
    let costs = paid_object_costs(txn, entry)?;
    if costs.is_empty() {
        return Ok(vec![]);
    }
    let mut rest = chosen_payment(txn, entry)?;
    let mut paid = vec![];
    for (group, cost) in (0..).zip(costs) {
        let (mine, later) = rest.split_at(rest.partition_point(|row| row.group <= group));
        if mine.iter().any(|row| row.group != group) {
            return Err("snapshot chosen-object cost group invariant".into());
        }
        paid.push((cost, mine));
        rest = later;
    }
    if !rest.is_empty() {
        return Err("snapshot unexpected chosen-object cost payment".into());
    }
    Ok(paid)
}

/// What the payer picked, without a reserved source tap.
fn chosen_payment<'e>(
    txn: &RulesTxn,
    entry: &'e StackInstance,
) -> Result<&'e [PaidObject], String> {
    let reserved = entry.copy_of.is_none() && txn.chosen_tap_reservation(entry);
    (entry.declaration.paid.get(usize::from(reserved)..))
        .ok_or_else(|| "missing reserved tap".into())
}

fn counter_cost_recipient(
    txn: &RulesTxn,
    player: PlayerId,
    object: ObjectId,
    filter: Option<&Pred>,
) -> bool {
    txn.current(object).is_ok_and(|row| {
        row.present_on_battlefield()
            && row.controller == player
            && filter.is_none_or(|filter| {
                crate::query::matches_battlefield_pred(&txn.object_facts(row), player, filter)
                    .is_yes()
            })
    })
}

fn counter_cost_choices(txn: &RulesTxn, player: PlayerId, filter: &Pred) -> Vec<ObjectId> {
    txn.state
        .rules
        .objects
        .values()
        .filter(|row| counter_cost_recipient(txn, player, row.id, Some(filter)))
        .map(|row| row.id)
        .collect()
}

/// CR 118.3, 601.2h: an open removal sees all counters before selection.
/// After binding, only the exact kind the payer chose can fund the cost.
pub(super) fn counter_term_recipient<A>(
    txn: &RulesTxn,
    player: PlayerId,
    object: ObjectId,
    term: &CostTerm<ManaCost, A>,
    bound: Option<&CounterKind>,
) -> bool {
    counter_cost_recipient(txn, player, object, term.chosen_counter_subject())
        && match term {
            CostTerm::RemoveChosenCounters {
                counter, amount, ..
            } => txn
                .current(object)
                .is_ok_and(|row| row.counters_of(counter.as_ref().or(bound)) >= *amount),
            _ => true,
        }
}

pub(super) fn counter_term_choices<A>(
    txn: &RulesTxn,
    player: PlayerId,
    term: &CostTerm<ManaCost, A>,
) -> Vec<ObjectId> {
    txn.state
        .rules
        .objects
        .values()
        .filter(|row| counter_term_recipient(txn, player, row.id, term, None))
        .map(|row| row.id)
        .collect()
}

/// A cost that takes chosen objects, with the objects when nobody is asked
/// for them as it is paid: those picked while the spell was announced (CR
/// 601.2b), or none yet for a random cost, drawn after the others are paid.
type ChoosingTerm = (CostTerm, Option<Vec<ObjectId>>);

fn choosing_terms(txn: &RulesTxn, entry: &StackInstance) -> Result<Vec<CostTerm>, String> {
    let terms = choosing(txn, entry)?.into_iter();
    Ok(terms.map(|(term, _)| term).collect())
}

fn random_cost(term: &CostTerm) -> Option<&ChosenObjectCost> {
    term.chosen_object().filter(|cost| cost.random)
}

fn choosing(txn: &RulesTxn, entry: &StackInstance) -> Result<Vec<ChoosingTerm>, String> {
    let settled = |term: CostTerm| {
        let none = random_cost(&term).map(|_| vec![]);
        (term, none)
    };
    if let StackKind::Activated { .. } = entry.kind {
        // The counter term pays no life, so its life map never runs.
        let terms = &txn.entry_activated(entry)?.cost.0;
        let counters = terms
            .iter()
            .find(|term| term.chosen_counter_subject().is_some())
            .map(|term| term.map_life(|_| Quantity::zero()));
        let objects = || Ok::<_, String>(txn.locked_activation_chosen(entry)?.map(chosen_term));
        return Ok(match counters {
            Some(term) => vec![settled(term)],
            None => objects()?.into_iter().map(settled).collect(),
        });
    }
    if !entry.kind.is_spell() || txn.is_spell_copy(entry) {
        return Ok(vec![]);
    }
    Ok((spell_terms(txn, entry)?.into_iter())
        .filter(|(term, _)| {
            term.chosen_object().is_some() || term.chosen_counter_subject().is_some()
        })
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

/// The groups of the costs at the front that nobody is asked for, from
/// `picks.len()` on.
fn add_settled(picks: &mut Vec<Vec<ObjectId>>, terms: &[ChoosingTerm]) {
    let settled = terms[picks.len()..]
        .iter()
        .map_while(|(_, picked)| picked.clone());
    picks.extend(settled.collect::<Vec<_>>());
}

/// CR 601.2h: ask which objects pay the next cost, or pay all of them once
/// each has its own.
pub(super) fn pay_chosen_costs(
    txn: &mut RulesTxn,
    mut cast: Casting,
    counter: Option<CounterKind>,
) -> Result<(), String> {
    let entry = txn.top()?;
    let terms = choosing(txn, entry)?;
    add_settled(&mut cast.picks, &terms);
    if cast.picks.len() == terms.len() {
        let selected = std::mem::take(&mut cast.picks);
        return txn.payment_step_with_objects(cast, &PaymentBinding { selected, counter });
    }
    let asked: Vec<_> = (terms.into_iter().take(cast.picks.len()))
        .map(|(term, _)| term)
        .collect();
    if !picks_payable(txn, entry, &asked, &cast.picks, None)? {
        return reverse_unpayable_choice(txn, cast, "chosen-object cost no longer payable");
    }
    txn.rules_mut().frame = RulesTxn::chosen_cost_frame(cast);
    Ok(())
}

/// The objects known before any is asked for. Without the others, a payment
/// that needs them fails.
pub(super) fn settled_binding(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<PaymentBinding, String> {
    let mut selected = vec![];
    add_settled(&mut selected, &choosing(txn, entry)?);
    Ok(PaymentBinding {
        selected,
        counter: None,
    })
}

/// Every object picked while the spell was announced, and what it does.
pub(super) fn early_picks<'t>(
    txn: &'t RulesTxn,
    entry: &'t StackInstance,
) -> impl Iterator<Item = (ChosenCostAction, ObjectId)> + 't {
    let definition = txn.stack_definition(entry).ok();
    (entry.declaration.chosen().iter()).flat_map(move |row| {
        let option = definition.and_then(|definition| row.option.resolve(definition));
        let action = option
            .and_then(CastOption::chosen_object)
            .map(|cost| cost.action);
        let picked = row.picked.iter().flat_map(|pick| &pick.objects);
        (action.into_iter()).flat_map(move |action| picked.clone().map(move |id| (action, *id)))
    })
}

/// CR 601.2h, 800.4a: whether each object picked while the spell was
/// announced can still pay for it.
pub(super) fn early_picks_payable(txn: &RulesTxn, entry: &StackInstance) -> Result<bool, String> {
    for row in entry.declaration.chosen() {
        let Some(picked) = &row.picked else { continue };
        let option = row.option.resolve(txn.stack_definition(entry)?);
        let cost = (option.and_then(CastOption::chosen_object)).ok_or("missing picked cost")?;
        let source = entry.source_id()?;
        let eligible = txn.eligible_cost_objects(entry.controller, source, cost, false, true)?;
        if !valid_selection(&picked.objects, &eligible) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The question that asks for the objects of a cost.
pub(super) fn pick_reason(action: ChosenCostAction) -> Reason<Rules> {
    match action {
        Sacrifice => Reason::SacrificeCost,
        action => Reason::ChosenObjectCost {
            action: action.into(),
        },
    }
}

fn chosen_term<M, A>(cost: ChosenObjectCost) -> CostTerm<M, A> {
    CostTerm::Object {
        cost: ObjectCost::Chosen(cost),
    }
}

fn asked_term(txn: &RulesTxn) -> Result<CostTerm, String> {
    if let Frame::AdditionalCosts { .. } = &txn.state.rules.frame {
        let (_, option) = optional_costs::open_pick(txn, txn.top()?)?.ok_or("no open pick")?;
        let cost = option.chosen_object().ok_or("missing picked cost")?;
        return Ok(chosen_term(cost.clone()));
    }
    let Frame::ChosenObjectCost { cast, .. } = &txn.state.rules.frame else {
        return Err("no chosen-object cost is being paid".into());
    };
    (txn.choosing_terms(txn.top()?)?.into_iter())
        .nth(cast.picks.len())
        .ok_or_else(|| "missing chosen-object cost".into())
}

fn chosen_cost_frame(cast: Casting) -> Frame {
    Frame::ChosenObjectCost {
        cast,
        counter_source: None,
    }
}
/// CR 601.2f, 602.2b: an activation's chosen-object term with its X locked
/// to the announced X; none once X is 0.
fn locked_activation_chosen(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<Option<ChosenObjectCost>, String> {
    match txn.stack_cost_terms(entry).and_then(ActivationCost::chosen) {
        Some(cost) => cost.locked(entry.declaration.x.as_ref()),
        None => Ok(None),
    }
}
fn stack_cost_terms<'txn>(
    txn: &'txn RulesTxn,
    entry: &StackInstance,
) -> Option<&'txn ActivationCost<Amount>> {
    entry.kind.activated()?;
    Some(&txn.entry_activated(entry).ok()?.cost)
}
fn spell_cost_terms(txn: &RulesTxn, entry: &StackInstance) -> Result<Vec<CostTerm>, String> {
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
        terms.extend(term.locked(entry.declaration.x.as_ref())?.filter(
            |term| !matches!(term, CostTerm::PayLife { amount } if *amount == Quantity::zero()),
        ));
    }
    let mut terms: Vec<_> = terms.into_iter().map(|term| (term, None)).collect();
    let is_copy = txn.is_spell_copy(entry);
    if !is_copy && let Some(selected) = &entry.declaration.options {
        for (key, cost) in txn.optional_cost_declarations(entry)? {
            let Some(row) = selected.iter().find(|row| row.option == key) else {
                continue;
            };
            // CR 601.2f, 702.157a: each announced payment is owed in full.
            for mut term in cost.fixed_terms() {
                if let Some(picked) = &row.picked
                    && let CostTerm::Object {
                        cost: ObjectCost::Chosen(cost),
                    } = &mut term
                {
                    let count = u32::try_from(picked.objects.len()).map_err(|_| "cost picks")?;
                    cost.count = CostQuantity::fixed(count);
                    terms.push((term, Some(picked.objects.clone())));
                    continue;
                }
                let term = term.times(row.times).ok_or("optional cost payments")?;
                terms.push((term, None));
            }
        }
    }
    if let (Some(modal), Some(mask)) = (&definition.modal_spell, entry.declaration.modes) {
        let owed = modal.selected_cost_terms(mask, is_copy)?.into_iter();
        terms.extend(owed.map(|term| (term, None)));
    }
    if matches!(entry.cast_zone(), Some(Zone::Graveyard { .. })) {
        let route = txn.graveyard_route_terms(definition, entry.permission());
        terms.extend(route.iter().map(|term| (term.clone(), None)));
    }
    Ok(terms)
}
fn chosen_tap_reservation(txn: &RulesTxn, entry: &StackInstance) -> bool {
    txn.stack_cost_terms(entry)
        .is_some_and(ActivationCost::taps_source)
}
fn source_tap_payable(txn: &RulesTxn, player: PlayerId, source: ObjectId) -> Result<bool, String> {
    // CR 302.6 applies to the source's {T} symbol only.
    let Ok(o) = txn.current(source) else {
        return Ok(false);
    };
    Ok(o.present_on_battlefield()
        && o.controller == player
        && !o.tapped
        && (o.attack_ready
            || !txn.is_battlefield_creature(source)?
            || txn.has_keyword(source, KeywordAbility::Haste)?))
}
fn eligible_cost_objects(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    cost: &ChosenObjectCost,
    reserve_source_tap: bool,
    receipt: bool,
) -> Result<Vec<ObjectId>, String> {
    if reserve_source_tap && !txn.source_tap_payable(player, source)? {
        return Ok(vec![]);
    }
    // CR 702.78a: it shares a color with the spell being cast.
    let colored;
    let cost = if cost.filter.0.iter().any(Atom::shares_source_color) {
        let colors = txn.color_layer(source)?.colors.clone();
        if colors.is_empty() {
            return Ok(vec![]);
        }
        let of = |color| Pred(vec![Atom::Color { color }]);
        let shares = Atom::AnyOf {
            alternatives: colors.into_iter().map(of).collect(),
        };
        let mut bound = cost.clone();
        (bound.filter.0.iter_mut())
            .filter(|atom| atom.shares_source_color())
            .for_each(|atom| *atom = shares.clone());
        colored = bound;
        &colored
    } else {
        cost
    };
    if cost.action == Sacrifice {
        return Ok(txn.sacrifice_cost_candidates(
            player,
            &cost.filter,
            cost.another.then_some(source),
        ));
    }
    Ok(txn
        .state
        .rules
        .objects
        .values()
        .filter(|object| {
            !((cost.another || cost.action == Tap && reserve_source_tap) && object.id == source)
                && cost_candidate(txn, player, cost, object, receipt)
        })
        .map(|object| object.id)
        .collect())
}
fn object_x_limit(txn: &RulesTxn, entry: &StackInstance) -> Result<Option<Quantity>, String> {
    let count = if entry.kind.activated().is_some() {
        let terms = &txn.entry_activated(entry)?.cost;
        let Some(cost) = terms.chosen().filter(|cost| cost.announces_x()) else {
            return Ok(None);
        };
        let source = entry.source_id()?;
        txn.eligible_cost_objects(entry.controller, source, cost, terms.taps_source(), true)?
            .len()
    } else if entry.kind.is_spell() && !txn.is_spell_copy(entry) {
        let Some(cost) = txn
            .stack_definition(entry)?
            .required_terms()
            .find_map(|term| term.chosen_object().filter(|cost| cost.announces_x()))
        else {
            return Ok(None);
        };
        // The spell on the stack is no candidate for its own cost.
        if cost.action == Sacrifice {
            txn.sacrifice_candidates(entry.controller, &cost.filter)
                .len()
        } else {
            let player = entry.controller;
            txn.state
                .rules
                .objects
                .values()
                .filter(|object| {
                    Some(object.id) != entry.source
                        && cost_candidate(txn, player, cost, object, true)
                })
                .count()
        }
    } else {
        return Ok(None);
    };
    Ok(Some(Quantity::from(
        i64::try_from(count).map_err(|_| "object X limit")?,
    )))
}
/// Whether the announcement under way reserved `object` to tap for its
/// cost (`Casting::tap_payment`).
fn tap_reserved(txn: &RulesTxn, object: ObjectId) -> bool {
    txn.state
        .rules
        .frame
        .announcement()
        .and_then(|cast| cast.tap_payment.as_ref())
        .is_some_and(|picks| picks.iter().any(|(id, _)| *id == object))
}
fn cost_candidate(
    txn: &RulesTxn,
    player: PlayerId,
    cost: &ChosenObjectCost,
    object: &Object,
    receipt: bool,
) -> bool {
    let matches_zone = match cost.action {
        ChosenCostAction::EXILE_FROM_BATTLEFIELD => false,
        Discard | Reveal => object.zone == (Zone::Hand { owner: player }),
        Exile {
            from: CostCardZone::Graveyard,
        } => object.zone == (Zone::Graveyard { owner: player }),
        Exile {
            from: CostCardZone::Hand,
        } => object.zone == (Zone::Hand { owner: player }),
        // CR 601.2h: a permanent reserved to tap for convoke or improvise
        // can't also tap for this cost.
        Tap | Sacrifice | ReturnToHand => {
            object.present_on_battlefield()
                && object.controller == player
                && (cost.action != Tap || !object.tapped && !tap_reserved(txn, object.id))
        }
    };
    // CR 111.7, 704.5d: a token pays as a permanent before the next
    // state-based actions make it cease to exist outside the battlefield.
    matches_zone
        && (!receipt
            || cost.action.takes_permanents()
            || !txn.state.rules.tokens.contains_key(&object.id.card))
        && {
            let facts = txn.object_facts(object);
            if cost.action == Tap {
                crate::query::matches_battlefield_pred(&facts, player, &cost.filter)
            } else {
                crate::query::matches_pred(&facts, player, &cost.filter)
            }
            .is_yes()
        }
}
/// The keyword of the activation being paid for, which decides what a
/// creature contributes to its total-power cost.
fn activation_label(txn: &RulesTxn) -> Result<Option<ActivationKeyword>, String> {
    Ok(txn.entry_activated(txn.top()?)?.keyword)
}
/// CR 601.2h, 702.122a: a member is possible if it can reach the
/// threshold with all other positive contributions.
fn total_power_choices(
    txn: &RulesTxn,
    eligible: &[ObjectId],
    minimum: u32,
    label: Option<ActivationKeyword>,
) -> Result<Vec<(ObjectId, Quantity)>, String> {
    let required = Quantity::from(i64::from(minimum));
    let mut possible = Quantity::zero();
    let mut choices = vec![];
    for &object in eligible {
        let power = contribution::power(txn, object, label)?;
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
fn can_choose_cost<A: LifeAmount>(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    terms: &ActivationCost<A>,
    cost: &ChosenObjectCost,
    label: Option<ActivationKeyword>,
    mana: Option<&ManaCost>,
) -> Result<bool, String> {
    let eligible = txn.eligible_cost_objects(player, source, cost, terms.taps_source(), true)?;
    if let Some(minimum) = cost.minimum_power {
        return Ok(!total_power_choices(txn, &eligible, minimum, label)?.is_empty());
    }
    // CR 107.3a, 601.2b: offered before X is announced, an X term counts
    // at its least legal value 0.
    if eligible.len() < cost.least_count() {
        return Ok(false);
    }
    if let Some(mana) = mana.filter(|_| cost.action != Sacrifice) {
        txn.chosen_cost_funding(
            mana,
            ChosenFunding {
                player,
                use_on: txn.activation_mana_use(source, None)?,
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
/// CR 601.2h, 122.1: after selecting the permanent, only distinct kinds
/// require another decision. Rebuild this same offer for a saved counter source.
fn counter_cost_request(
    txn: &RulesTxn,
    player: PlayerId,
    term: &CostTerm,
    counter_source: Option<ObjectId>,
) -> Result<Option<Decision<Rules>>, String> {
    if let Some(object) = counter_source
        && matches!(term, CostTerm::RemoveChosenCounters { counter: None, .. })
        && counter_term_recipient(txn, player, object, term, None)
    {
        let candidates: Vec<_> = txn
            .current(object)?
            .counter_kinds()
            .map(|counter| Candidate::CounterKind { counter })
            .collect();
        return Ok((candidates.len() > 1).then(|| {
            txn.pick(
                player,
                Reason::ChooseValue {
                    kind: mtg_view::ChooseValueKind::CounterKind,
                },
                candidates,
                1,
                1,
            )
        }));
    }
    if counter_source.is_some() {
        return Ok(None);
    }
    let eligible = counter_term_choices(txn, player, term);
    let action = match term {
        CostTerm::RemoveChosenCounters {
            counter, amount, ..
        } => CostChoiceAction::RemoveCounters {
            counter: counter.clone(),
            amount: amount.clone(),
        },
        _ => {
            let (_, counter, amount) =
                term.chosen_counter_placement().ok_or("counter cost term")?;
            CostChoiceAction::PlaceCounters {
                counter: counter.clone(),
                amount: amount.clone(),
            }
        }
    };
    Ok((!eligible.is_empty())
        .then(|| txn.pick_objects(player, Reason::ChosenObjectCost { action }, eligible, 1)))
}

/// CR 601.2h: whether paying `a` with an object leaves it unable to pay `b`.
/// A permanent tapped or a card revealed first can still be given up.
fn rivals(a: &ChosenObjectCost, b: &ChosenObjectCost) -> bool {
    let gives_up = |action| !matches!(action, Tap | Reveal);
    a.action == Tap && b.action == Tap || gives_up(a.action) && gives_up(b.action)
}

/// CR 601.2h: whether different objects can cover every group, each with the
/// objects it takes and how many it needs. By Hall's theorem, that is when no
/// set of groups needs more than its objects.
pub(super) fn coverable(groups: &[(Vec<ObjectId>, usize)]) -> bool {
    debug_assert!(groups.len() < u8::BITS as usize);
    (1_u32..1 << groups.len()).all(|set| {
        let mut needs = 0;
        let mut takes = BTreeSet::<&ObjectId>::new();
        for (index, (eligible, count)) in groups.iter().enumerate() {
            if set & (1 << index) != 0 {
                needs += count;
                takes.extend(eligible);
            }
        }
        takes.len() >= needs
    })
}

/// CR 601.2h: the objects that may be picked for the choosing term `terms`
/// has at `picks.len()`, after `picks` were made for the ones before it: each
/// can be part of an answer that leaves the later costs payable.
fn open_choices(
    txn: &RulesTxn,
    entry: &StackInstance,
    terms: &[ChoosingTerm],
    picks: &[Vec<ObjectId>],
) -> Result<Vec<ObjectId>, String> {
    let cost = (terms
        .get(picks.len())
        .and_then(|(term, _)| term.chosen_object()))
    .ok_or("missing chosen-object cost")?;
    let reserved = txn.chosen_tap_reservation(entry);
    let source = entry.source_id()?;
    let eligible = |cost: &ChosenObjectCost| {
        let mut eligible =
            txn.eligible_cost_objects(entry.controller, source, cost, reserved, true)?;
        for ((term, _), picked) in terms.iter().zip(picks) {
            if term
                .chosen_object()
                .is_some_and(|prior| rivals(prior, cost))
            {
                eligible.retain(|id| !picked.contains(id));
            }
        }
        Ok::<_, String>(eligible)
    };
    let mut choices = eligible(cost)?;
    let mut later = vec![];
    for (index, (term, settled)) in terms.iter().enumerate() {
        let Some(rival) = term.chosen_object().filter(|later| rivals(cost, later)) else {
            continue;
        };
        match settled {
            _ if index < picks.len() && !rival.random || index == picks.len() => {}
            Some(picked) if !picked.is_empty() => later.push((picked.clone(), picked.len())),
            _ => later.push((eligible(rival)?, rival.least_count())),
        }
    }
    if !later.is_empty() {
        let own = choices.clone();
        choices.retain(|id| {
            let without =
                |group: &[ObjectId]| group.iter().copied().filter(|other| other != id).collect();
            let mut groups = vec![(without(&own), cost.least_count().saturating_sub(1))];
            groups.extend(later.iter().map(|(group, count)| (without(group), *count)));
            coverable(&groups)
        });
    }
    Ok(choices)
}

fn chosen_cost_request(
    txn: &RulesTxn,
    counter_source: Option<ObjectId>,
) -> Result<Option<Decision<Rules>>, String> {
    let Frame::ChosenObjectCost { cast, .. } = &txn.state.rules.frame else {
        return Err("no chosen-object cost is being paid".into());
    };
    let entry = txn.top()?;
    let player = entry.controller;
    let terms = choosing(txn, entry)?;
    let (term, _) = terms
        .get(cast.picks.len())
        .ok_or("missing chosen-object cost")?;
    let Some(cost) = term.chosen_object() else {
        return counter_cost_request(txn, player, term, counter_source);
    };
    let eligible = open_choices(txn, entry, &terms, &cast.picks)?;
    let reason = pick_reason(cost.action);
    if let Some(minimum) = cost.minimum_power {
        let choices = total_power_choices(txn, &eligible, minimum, activation_label(txn)?)?;
        if choices.is_empty() {
            return Ok(None);
        }
        let max = u32::try_from(choices.len()).map_err(|_| "too many choices")?;
        let (candidates, weights) = choices
            .into_iter()
            .map(|(object, weight)| (Candidate::Object { object }, weight))
            .unzip();
        return Ok(Some(txn.decision(
            player,
            reason,
            candidates,
            Shape::Pick {
                slots: vec![Slot {
                    role: SlotRole::Choice,
                    subject: None,
                    allowed: (0..max).collect(),
                    min: 1,
                    max,
                    repeat: false,
                }],
                rules: vec![JointRule::WeightAtLeast {
                    weights,
                    min: Quantity::from(i64::from(minimum)),
                }],
            },
        )));
    }
    let count = cost.locked_count()? as usize;
    Ok((eligible.len() >= count).then(|| txn.pick_objects(player, reason, eligible, count)))
}

fn chosen_cost_step(
    txn: &mut RulesTxn,
    mut cast: Casting,
    counter_source: Option<ObjectId>,
) -> Result<(), String> {
    // With no possible offer the engine advances without an answer.
    let Some(pending) = txn.rules_mut().pending.take() else {
        return reverse_unpayable_choice(txn, cast, "chosen-object cost no longer payable");
    };
    let terms = txn.choosing_terms(txn.top()?)?;
    let term = terms
        .get(cast.picks.len())
        .ok_or("missing chosen-object cost")?;
    let mut counter = None;
    if term.chosen_object().is_some() {
        let mut selected = pending.objects()?;
        selected.sort_unstable();
        cast.picks.push(selected);
    } else {
        let object = match (pending.one()?, term) {
            (
                Candidate::Object { object },
                CostTerm::RemoveChosenCounters { counter: None, .. },
            ) => {
                let kinds: Vec<_> = txn.current(*object)?.counter_kinds().collect();
                match kinds.as_slice() {
                    [] => {
                        return reverse_unpayable_choice(
                            txn,
                            cast,
                            "counter cost no longer payable",
                        );
                    }
                    [only] => counter = Some(only.clone()),
                    _ => {
                        txn.rules_mut().frame = Frame::ChosenObjectCost {
                            cast,
                            counter_source: Some(*object),
                        };
                        return Ok(());
                    }
                }
                *object
            }
            (Candidate::Object { object }, _) => *object,
            (Candidate::CounterKind { counter: kind }, _) => {
                counter = Some(kind.clone());
                counter_source.ok_or("missing counter source")?
            }
            _ => return Err("unexpected counter cost selection".into()),
        };
        cast.picks.push(vec![object]);
    }
    pay_chosen_costs(txn, cast, counter)
}

/// CR 601.2h: whether `selected` pays `terms`, one group for each, with no
/// object given up or tapped twice.
pub(super) fn picks_payable(
    txn: &RulesTxn,
    entry: &StackInstance,
    terms: &[CostTerm],
    selected: &[Vec<ObjectId>],
    counter: Option<&CounterKind>,
) -> Result<bool, String> {
    if selected.len() != terms.len() {
        return Ok(false);
    }
    let (player, source) = (entry.controller, entry.source_id()?);
    let reserved = txn.chosen_tap_reservation(entry);
    for (index, (term, picked)) in terms.iter().zip(selected).enumerate() {
        let payable = match term.chosen_object() {
            // CR 601.2h: a random cost is drawn from what the others leave.
            Some(cost) if cost.random && picked.is_empty() => {
                let pool = random_pool(txn, entry, terms, selected, index)?;
                pool.len() >= cost.locked_count()? as usize
            }
            Some(cost) => {
                txn.chosen_cost_payable(player, source, cost, reserved, picked)?
                    && !(terms.iter().zip(&selected[..index])).any(|(prior, taken)| {
                        (prior.chosen_object()).is_some_and(|prior| rivals(prior, cost))
                            && taken.iter().any(|id| picked.contains(id))
                    })
            }
            None => {
                matches!(picked.as_slice(), [id] if counter_term_recipient(txn, player, *id, term, counter))
            }
        };
        if !payable {
            return Ok(false);
        }
    }
    Ok(true)
}

/// CR 601.2h, 701.9b: what the random cost at `index` is drawn from: every
/// object that can pay it and pays no other cost. Ascending.
pub(super) fn random_pool(
    txn: &RulesTxn,
    entry: &StackInstance,
    terms: &[CostTerm],
    selected: &[Vec<ObjectId>],
    index: usize,
) -> Result<Vec<ObjectId>, String> {
    let cost = (terms.get(index).and_then(random_cost)).ok_or("missing random cost")?;
    let (player, source) = (entry.controller, entry.source_id()?);
    let mut pool = txn.eligible_cost_objects(player, source, cost, false, true)?;
    pool.retain(|id| !selected.iter().any(|picked| picked.contains(id)));
    pool.sort_unstable();
    Ok(pool)
}

pub(super) fn reverse_unpayable_choice(
    txn: &mut RulesTxn,
    cast: Casting,
    reason: &str,
) -> Result<(), String> {
    let undo = cast.undo_mana;
    let resumes = cast.resume.is_some();
    txn.reverse_cast(cast, reason, undo)?;
    if !resumes {
        txn.stabilize()?;
    }
    Ok(())
}
fn chosen_cost_payable(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    cost: &ChosenObjectCost,
    reserve_source_tap: bool,
    selected: &[ObjectId],
) -> Result<bool, String> {
    let eligible = txn.eligible_cost_objects(player, source, cost, reserve_source_tap, true)?;
    if !valid_selection(selected, &eligible) {
        return Ok(false);
    }
    if let Some(minimum) = cost.minimum_power {
        let label = activation_label(txn)?;
        let mut total = Quantity::zero();
        for &object in selected {
            total.add(&contribution::power(txn, object, label)?);
        }
        return Ok(total >= Quantity::from(i64::from(minimum)));
    }
    Ok(u32::try_from(selected.len()) == Ok(cost.locked_count()?))
}
fn chosen_cost_attacks(txn: &RulesTxn, selected: &[ObjectId]) -> Vec<(ObjectId, PaidAttack)> {
    txn.state
        .rules
        .combat
        .iter()
        .filter(|attack| selected.contains(&attack.attacker))
        .map(|attack| {
            let defender = AttackDefender {
                player: attack.defender,
                planeswalker: attack.planeswalker,
            };
            let defender_removed = attack.defender_removed;
            (
                attack.attacker,
                PaidAttack {
                    defender,
                    defender_removed,
                },
            )
        })
        .collect()
}
fn paid_cost_attack(txn: &RulesTxn, entry: &StackInstance) -> Option<AttackDefender> {
    let paid = txn.chosen_paid_objects(entry).ok()?;
    let returned = (paid.iter()).find(|(cost, _)| cost.action == ChosenCostAction::ReturnToHand)?;
    (returned.1.first()?.attack.as_ref())
        .filter(|attack| !attack.defender_removed)
        .map(|attack| attack.defender)
}
fn record_chosen_payment(
    txn: &mut RulesTxn,
    pre: &RulesTxn,
    occurrences: Vec<(u8, OccurrenceResult)>,
    mut tap_facts: Vec<ObjectBefore>,
    attacks: &[(ObjectId, PaidAttack)],
) -> Result<(), String> {
    let mut visible = Vec::new();
    let paid = occurrences
        .into_iter()
        .map(|(group, event)| {
            let (id, outcome) = match event.actual {
                // CR 701.20b: the revealed card stays where it is.
                EventFacts { objects, .. }
                    if matches!(event.proposed, ProposedEvent::RevealFound { .. }) =>
                {
                    let [object] = objects.try_into().map_err(|_| "missing revealed card")?;
                    (object, CostOutcome::Revealed)
                }
                EventFacts {
                    movements,
                    action: Some(ZoneAction::Discard { .. } | ZoneAction::Sacrifice { .. }),
                    ..
                } => {
                    let [movement] = movements.try_into().map_err(|_| "missing paid card")?;
                    (movement.previous, CostOutcome::Moved(movement))
                }
                EventFacts {
                    movement: Some(movement),
                    ..
                } => (movement.previous, CostOutcome::Moved(movement)),
                EventFacts {
                    object: Some(object),
                    tapped: Some(true),
                    contribution,
                    ..
                } => (
                    object,
                    CostOutcome::Tapped {
                        later_untapped: false,
                        contribution,
                    },
                ),
                _ => return Err("unexpected chosen-object payment outcome"),
            };
            let after = match &outcome {
                CostOutcome::Moved(movement) => Some(movement.successor),
                CostOutcome::Revealed => None,
                CostOutcome::Tapped { .. } => Some(id),
            };
            let name = payment_receipt::public_name(pre, txn, id, after)
                .map_err(|_| "unreadable chosen-object payment")?;
            // CR 406.3, 701.20a: reserve aliases before binding reads.
            // A sacrifice or return redirected to exile is still paid
            // with the old permanent, never with its successor.
            match (&event.proposed, &outcome) {
                (_, CostOutcome::Revealed) => visible.push(id),
                (
                    ProposedEvent::Move {
                        destination: Zone::Exile,
                        ..
                    },
                    CostOutcome::Moved(movement),
                ) if movement.destination == Zone::Exile => visible.extend(movement.landed()),
                _ => {}
            }
            let before = tap_facts
                .iter()
                .position(|facts| facts.object == id)
                .map(|index| tap_facts.swap_remove(index))
                .or_else(|| {
                    event
                        .before
                        .objects
                        .iter()
                        .find(|o| o.object == id)
                        .cloned()
                })
                .ok_or("missing chosen-object payment facts")?;
            let attack = attacks
                .iter()
                .find(|(attacker, _)| *attacker == id)
                .map(|(_, attack)| *attack);
            Ok(PaidObject {
                before,
                outcome,
                attack,
                handles: pre.issued_object_handles(id),
                name,
                group,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    txn.rules_mut()
        .stack
        .last_mut()
        .ok_or("missing chosen-cost activation")?
        .declaration
        .paid = paid;
    // The reveal must already be recorded for visible_to. Reserve in
    // public order so an unordered cost cannot disclose selection order.
    for object in actuals::unordered_visibility_order(txn, visible.into_iter())? {
        for seat in 0..4 {
            let viewer = PlayerId(seat);
            if txn
                .current(object)
                .is_ok_and(|o| txn.visible_to(viewer, o) && txn.object_identity_visible(viewer, o))
            {
                txn.reserve_object_handle(viewer, object)?;
            }
        }
    }
    Ok(())
}
fn cost_revealed(txn: &RulesTxn, object: ObjectId) -> bool {
    let rules = &txn.state.rules;
    rules.stack.iter().chain(rules.detached.values()).any(|e| {
        !txn.is_spell_copy(e)
            && e.declaration
                .paid
                .iter()
                .any(|p| p.before.object == object && p.outcome == CostOutcome::Revealed)
    })
}
fn paid_cost_object<'e>(txn: &RulesTxn, entry: &'e StackInstance) -> Option<&'e ObjectBefore> {
    paid_object(txn, entry).map(|paid| &paid.before)
}
/// Scalar reads exclude total-power costs, even if one object paid.
fn paid_object<'e>(txn: &RulesTxn, entry: &'e StackInstance) -> Option<&'e PaidObject> {
    match txn.chosen_paid_objects(entry).ok()?.first()? {
        (cost, [object]) if cost.single_object() => Some(object),
        _ => None,
    }
}
/// CR 707.10. Copy the entire original total-power cohort, never a source tap.
fn copied_payment(txn: &RulesTxn, entry: &StackInstance) -> Result<Vec<PaidObject>, String> {
    let cost = match entry.kind {
        StackKind::Spell => txn.stack_definition(entry)?.printed_cost_object().cloned(),
        StackKind::Activated { .. } => txn.paid_object_cost(entry)?,
        _ => None,
    };
    match cost {
        Some(c) if c.minimum_power.is_some() && entry.kind.activated().is_some() => {
            Ok(chosen_payment(txn, entry)?.to_vec())
        }
        Some(c) if c.single_object() => Ok(paid_object(txn, entry).cloned().into_iter().collect()),
        _ => Ok(vec![]),
    }
}
fn paid_cost_amount(txn: &RulesTxn, entry: &StackInstance) -> Result<Quantity, String> {
    match (
        &entry.declaration.counter_removal,
        txn.paid_cost_object(entry),
    ) {
        (Some(removal), _) if entry.payment.paid.is_some() => Ok(removal.count.clone()),
        (None, Some(_)) => Ok(Quantity::from(1)),
        _ => Err("invocation has no single paid cost amount".into()),
    }
}
fn paid_object_cost(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<Option<ChosenObjectCost>, String> {
    Ok(paid_object_costs(txn, entry)?.into_iter().next())
}
/// The chosen-object costs an invocation's payment pays. CR 707.10: a spell
/// copy holds its original's one printed object.
fn paid_object_costs(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<Vec<ChosenObjectCost>, String> {
    if txn.is_spell_copy(entry) {
        return Ok(txn
            .stack_definition(entry)?
            .printed_cost_object()
            .filter(|cost| cost.single_object())
            .cloned()
            .into_iter()
            .collect());
    }
    Ok((txn.choosing_terms(entry)?.into_iter())
        .filter_map(|term| match term {
            CostTerm::Object {
                cost: ObjectCost::Chosen(cost),
            } => Some(cost),
            _ => None,
        })
        .collect())
}
fn mark_chosen_cost_untapped(txn: &mut RulesTxn, object: ObjectId) {
    let matches = |p: &PaidObject| {
        p.before.object == object
            && matches!(
                p.outcome,
                CostOutcome::Tapped {
                    later_untapped: false,
                    ..
                }
            )
    };
    let rules = &txn.state.rules;
    if rules
        .stack
        .iter()
        .chain(rules.detached.values())
        .any(|e| e.declaration.paid.iter().any(matches))
    {
        let rules = txn.rules_mut();
        for receipt in rules
            .stack
            .iter_mut()
            .chain(rules.cold.detached.values_mut())
            .flat_map(|e| &mut e.declaration.paid)
        {
            if receipt.before.object == object
                && let CostOutcome::Tapped { later_untapped, .. } = &mut receipt.outcome
            {
                *later_untapped = true;
            }
        }
    }
}
fn revalidate_chosen_cost_departure(txn: &mut RulesTxn) -> Result<(), String> {
    let Frame::ChosenObjectCost {
        cast,
        counter_source,
    } = &txn.state.rules.frame
    else {
        return Ok(());
    };
    let entry = txn.top()?;
    // CR 800.4a: an object already picked may have left with its owner.
    let terms = txn.choosing_terms(entry)?;
    let mut settled = vec![];
    add_settled(&mut settled, &choosing(txn, entry)?);
    let picked = picks_payable(txn, entry, &terms[..cast.picks.len()], &cast.picks, None)?;
    if !picked || counter_source.is_some() && txn.chosen_cost_request(*counter_source)?.is_none() {
        let mut cast = cast.clone();
        if !picked {
            cast.picks = settled;
        }
        let rules = txn.rules_mut();
        rules.frame = RulesTxn::chosen_cost_frame(cast);
        rules.pending = None;
    }
    Ok(())
}
fn validate_chosen_cost_frame(
    txn: &RulesTxn,
    entry: &StackInstance,
    cast: &Casting,
    counter_source: Option<ObjectId>,
) -> Result<(), String> {
    let terms = txn.choosing_terms(entry)?;
    let (Some(term), Some(settled)) = (terms.get(cast.picks.len()), terms.get(..cast.picks.len()))
    else {
        return Err("snapshot lacks chosen-object cost".into());
    };
    if !picks_payable(txn, entry, settled, &cast.picks, None)? {
        return Err("snapshot chosen-object picks invariant".into());
    }
    let spending = cast
        .spending
        .as_ref()
        .ok_or("snapshot lacks chosen-cost mana selection")?;
    txn.validate_announced_allocation(
        entry,
        &txn.mana_due(entry, cast)?,
        spending,
        &cast.spending_restricted,
    )?;
    if (counter_source.is_some()
        && (!matches!(term, CostTerm::RemoveChosenCounters { counter: None, .. })
            || txn.chosen_cost_request(counter_source)?.is_none()))
        || (txn
            .stack_cost_terms(entry)
            .is_some_and(|terms| terms.mana().is_none())
            && (!cast.mana_activations.is_empty() || cast.undo_mana))
    {
        return Err("snapshot chosen-object cost progress invariant".into());
    }
    Ok(())
}
fn validate_paid_chosen_cost(txn: &RulesTxn, entry: &StackInstance) -> Result<(), String> {
    let paid = &entry.declaration.paid;
    // CR 707.10. Only an ability copy stores its original controller in
    // copy_of. A spell copy carries the payer in its paid object facts.
    let spell_copy = txn.is_spell_copy(entry);
    let copy = spell_copy || entry.copy_of.is_some();
    // An unpaid entry may not have announced its X yet.
    let groups = if entry.payment.paid.is_some() || copy {
        txn.chosen_paid_objects(entry)?
    } else {
        vec![]
    };
    // CR 707.10: a copy retains a single object or a total-power cohort.
    if groups.is_empty()
        || copy && (groups.iter()).any(|(c, _)| c.minimum_power.is_none() && !c.single_object())
    {
        return if paid.is_empty() {
            Ok(())
        } else {
            Err("snapshot unexpected chosen-object cost payment".into())
        };
    }
    let reserve_source_tap = !copy && txn.chosen_tap_reservation(entry);
    if reserve_source_tap {
        let source = paid.first().ok_or("snapshot missing source tap payment")?;
        // CR 302.6: only a creature source's {T} needs summoning-sickness readiness.
        if source.before.object != entry.source_id()?
            || source.before.characteristics.has_type(CardKind::Creature)
                && !source.before.attack_ready
                && !source.before.keywords.contains(&KeywordAbility::Haste)
        {
            return Err("snapshot chosen-object source tap invariant".into());
        }
        txn.validate_paid_object(entry.controller, source, Tap)?;
    }
    let payer = (!spell_copy).then_some(entry.copy_of.unwrap_or(entry.controller));
    for (cost, chosen) in groups {
        let payable = if let Some(minimum) = cost.minimum_power {
            contribution::validate_receipt(txn, entry, minimum, chosen)?
        } else {
            u32::try_from(chosen.len()) == Ok(cost.locked_count()?)
                && chosen
                    .windows(2)
                    .all(|w| w[0].before.object.card < w[1].before.object.card)
        };
        if !payable {
            return Err("snapshot chosen-object cost count or order invariant".into());
        }
        validate_paid_objects(txn, entry.source, &cost, chosen, payer, reserve_source_tap)?;
    }
    Ok(())
}
/// CR 707.10: a copy announcement carries the original's one printed paid
/// object, paid by the original's caster.
fn valid_copied_payment(
    txn: &RulesTxn,
    definition: &Definition,
    caster: PlayerId,
    paid: &[PaidObject],
) -> Result<bool, String> {
    let cost = definition
        .printed_cost_object()
        .filter(|cost| cost.single_object());
    if paid.len() != usize::from(cost.is_some()) {
        return Ok(false);
    }
    let Some(cost) = cost else {
        return Ok(true);
    };
    if paid.iter().any(|object| paid_by(cost, object) != caster) {
        return Ok(false);
    }
    validate_paid_objects(txn, None, cost, paid, Some(caster), false)?;
    Ok(true)
}
/// CR 701.21a, 701.9a: a permanent's controller pays with it; a card's
/// owner pays with a card from their hand or graveyard.
fn paid_by(cost: &ChosenObjectCost, object: &PaidObject) -> PlayerId {
    match cost.action {
        Sacrifice | Tap | ReturnToHand => object.before.controller,
        Discard | Exile { .. } | Reveal => object.before.owner,
    }
}
/// `payer` is None for a spell copy, which keeps the original's payer.
fn validate_paid_objects(
    txn: &RulesTxn,
    source: Option<ObjectId>,
    cost: &ChosenObjectCost,
    chosen: &[PaidObject],
    payer: Option<PlayerId>,
    reserve_source_tap: bool,
) -> Result<(), String> {
    let is_source = |object: &PaidObject| {
        source
            .map(|source| object.before.object == source)
            .ok_or("this invocation has no object source")
    };
    for object in chosen {
        if matches!(
            object.outcome,
            CostOutcome::Tapped {
                contribution: Some(_),
                ..
            }
        ) != cost.minimum_power.is_some()
        {
            return Err("unexpected contribution evidence".into());
        }
        let payer = payer.unwrap_or_else(|| paid_by(cost, object));
        let filter = paid_filter(&cost.filter, object)?;
        if cost.action == Sacrifice {
            // CR 608.2h: the permanent's characteristics just before payment.
            txn.validate_sacrificed_fact(&object.before, &filter)?;
            if cost.another && is_source(object)? {
                return Err("snapshot chosen-object filter invariant".into());
            }
            txn.validate_paid_object(payer, object, cost.action)?;
            continue;
        }
        let facts = super::triggers::Frozen {
            names: None,
            facts: &object.before,
            token: txn.is_token_card(object.before.components()),
            commander: None,
            live: true,
        };
        if ((cost.another || reserve_source_tap && cost.action == Tap) && is_source(object)?)
            || !crate::query::matches_pred(&facts, payer, &filter).is_yes()
        {
            return Err("snapshot chosen-object filter invariant".into());
        }
        txn.validate_paid_object(payer, object, cost.action)?;
    }
    Ok(())
}
/// CR 506.4: a paid creature's combat atoms are its recorded attack; the
/// rest of the filter is checked against its last facts. The color it shared
/// with the spell (CR 702.78a) was the spell's as it was paid.
fn paid_filter(filter: &Pred, object: &PaidObject) -> Result<Pred, String> {
    let (combat, rest): (Vec<_>, Vec<_>) = filter
        .0
        .iter()
        .filter(|atom| !atom.shares_source_color())
        .cloned()
        .partition(|atom| matches!(atom, Atom::Attacking { defender: None } | Atom::Unblocked));
    if !combat.is_empty() && object.attack.is_none() {
        return Err("snapshot paid attack invariant".into());
    }
    Ok(Pred(rest))
}
fn validate_paid_object(
    txn: &RulesTxn,
    player: PlayerId,
    paid: &PaidObject,
    action: ChosenCostAction,
) -> Result<(), String> {
    let id = paid.before.object;
    let live = txn.state.rules.objects.get(&id.card);
    if txn
        .state
        .rules
        .cards
        .get(&id.card)
        .is_none_or(|c| c.owner != paid.before.owner)
        || live.is_some_and(|o| o.id.incarnation < id.incarnation)
    {
        return Err("snapshot chosen-object payment identity invariant".into());
    }
    if paid.before.phased_out.is_some() {
        return Err("snapshot phased-out chosen-object payment".into());
    }
    txn.validate_fact_identity(&paid.before)?;
    // CR 400.2: every seat knew a public object; a hand card only its lookers.
    if !paid.hidden_origin() && paid.handles.iter().any(Option::is_none) {
        return Err("snapshot chosen-object payment handle invariant".into());
    }
    txn.check_issued_object_handles(id, &paid.handles)?;
    let valid = match (&paid.outcome, action) {
        (CostOutcome::Tapped { later_untapped, .. }, Tap) => {
            paid.before.zone == Zone::Battlefield
                && paid.before.controller == player
                && !paid.before.tapped
                && (live.is_none_or(|o| {
                    o.id != id || (o.zone == Zone::Battlefield && (o.tapped || *later_untapped))
                }))
        }
        // CR 701.20a-b: an owned hand card, still that object or since moved.
        (CostOutcome::Revealed, Reveal) => {
            paid.before.owner == player
                && paid.before.zone == (Zone::Hand { owner: player })
                && match live {
                    Some(o) => {
                        o.id.incarnation > id.incarnation
                            || o.id == id && o.zone == paid.before.zone
                    }
                    None => txn.is_rowless(id),
                }
        }
        (CostOutcome::Moved(movement), Discard | Exile { .. } | ReturnToHand | Sacrifice) => {
            let (from, to) = match action {
                ChosenCostAction::EXILE_FROM_BATTLEFIELD => {
                    return Err("invalid chosen exile origin".into());
                }
                // CR 701.21a: a permanent you control goes to its owner's graveyard.
                Sacrifice => (
                    Zone::Battlefield,
                    Zone::Graveyard {
                        owner: paid.before.owner,
                    },
                ),
                Discard => (
                    Zone::Hand { owner: player },
                    Zone::Graveyard { owner: player },
                ),
                Exile {
                    from: CostCardZone::Hand,
                } => (Zone::Hand { owner: player }, Zone::Exile),
                Exile {
                    from: CostCardZone::Graveyard,
                } => (Zone::Graveyard { owner: player }, Zone::Exile),
                // CR 400.3: a permanent you control goes to its owner's hand.
                _ => (
                    Zone::Battlefield,
                    Zone::Hand {
                        owner: paid.before.owner,
                    },
                ),
            };
            (if matches!(action, ReturnToHand | Sacrifice) {
                paid.before.controller == player
            } else {
                paid.before.owner == player
            }) && paid.before.zone == from
                && movement.previous == id
                && movement.from == from
                && replacement::paid_move_destination(txn, &paid.before, movement, to)?
                && movement.successor.card == id.card
                && id.incarnation.checked_add(1) == Some(movement.successor.incarnation)
                // CR 731.3: a commander among its cards may have gone alone.
                && match live.filter(|_| movement.components.is_empty()) {
                    Some(o) => {
                        o.id.incarnation > movement.successor.incarnation
                            || (o.id == movement.successor && o.zone == movement.destination)
                    }
                    // A resolving ability can retain its receipt after
                    // its controller and all cards they own have left. A
                    // sacrificed or returned token ceases to exist (CR 111.7).
                    None => {
                        !txn.is_live(player)
                            || !movement.components.is_empty()
                            || matches!(action, Sacrifice | ReturnToHand) && txn.is_rowless(id)
                    }
                }
        }
        _ => false,
    };
    if !valid {
        return Err("snapshot chosen-object cost outcome invariant".into());
    }
    Ok(())
}

pub(super) fn valid_selection(selected: &[ObjectId], eligible: &[ObjectId]) -> bool {
    selected.windows(2).all(|w| w[0] < w[1])
        && selected.iter().all(|id| eligible.binary_search(id).is_ok())
}

/// CR 601.2h, 608.2h, 701.20a: disclose a single paid object. A moved or
/// revealed object's stat is the payment-time value resolution reads; a
/// tapped object's stat is not final.
impl PaidObject {
    pub(super) fn bound_reads(
        &self,
        txn: &RulesTxn,
        program: &SpellProgram,
        context: mtg_contracts::kir::Context,
        action: ChosenCostAction,
    ) -> Result<Option<Box<publish::PaymentReads>>, String> {
        use mtg_contracts::kir::{CostRead, cost_reads};
        let (object, stat_final) = match &self.outcome {
            CostOutcome::Moved(movement) => (movement.successor, true),
            CostOutcome::Revealed => (self.before.object, true),
            CostOutcome::Tapped { .. } => (self.before.object, false),
        };
        let reads = if stat_final {
            Some(cost_reads(program, context, false).map_err(|e| e.to_string())?)
        } else {
            None
        };
        let stat = match reads {
            Some(Some(CostRead::Stat(stat))) => Some(txn.stat_of(&self.before, stat)),
            _ => None,
        };
        Ok(publish::PaymentReads::payment(txn, object, action, stat))
    }
}

pub(super) fn payment_reads(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<Option<Box<publish::PaymentReads>>, String> {
    use mtg_contracts::kir::{Context, CostRead, cost_reads};
    use publish::{AmountRead, PaymentReads};
    if entry.declaration.counter_removal.is_some() && entry.payment.paid.is_some() {
        let read = cost_reads(txn.program_for(entry)?, Context::Activated, true)
            .map_err(|e| e.to_string())?;
        if matches!(read, Some(CostRead::Amount)) {
            let value = txn.paid_cost_amount(entry)?;
            return Ok(PaymentReads::new(
                vec![],
                Some(AmountRead {
                    value,
                    objects: vec![],
                }),
            ));
        }
    }
    if entry.declaration.paid.is_empty() {
        return Ok(None);
    }
    let Some(paid) = paid_object(txn, entry) else {
        return Ok(None);
    };
    let action = txn
        .paid_object_cost(entry)?
        .ok_or("missing paid object cost")?
        .action;
    let context = if entry.kind.is_spell() {
        Context::Spell
    } else {
        Context::Activated
    };
    paid.bound_reads(txn, txn.program_for(entry)?, context, action)
}
