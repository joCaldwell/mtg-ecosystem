//! One planning pass: building offered sources, tap payers, and planner state.
use super::limits::Limit;
use super::search::{Found, Score, Use, attempt, feed_filters, life_covers, spare, total};
use super::steady::{board_reads, emblem_rows, unsteady_sources};
use super::taps::{Made, ManaTaps, certain, costs_no_object};
use super::{ActivationAdvice, Offer, Payment, offered_sources, own_targets};
use crate::mana_advice::{
    Makes, PlannedMana, Planner, Source, Work, definition_faces, departure_stable, object_rows,
    split_pool,
};
use crate::query::Tri;
use mtg_contracts::kir::{PlayerCounterKind, Pred};
use mtg_contracts::{
    CardKind, CastZone, Catalog, Color, CostTerm, FunctioningZone, ManaAbility, ManaCost, On,
    Quantity, SourceMarks,
};
use mtg_view::{
    Candidate, CostPart, CreaturePayer, Decision, MadeMana, ManaEffect, ManaOption, ManaSource,
    ManaSteps, ObjectHandle, PayStep, PermittedView, Shape, Staging, SureMana, TakeLimit, TapPay,
    TapPayKind, TapPick, Viewer, VisibleObject, Zone,
};
use std::collections::{BTreeMap, BTreeSet};

/// Most ways to name the mana that one tap asks for that are planned with.
const MAX_NAMED: usize = 36;

/// What one pass counts that the first doesn't.
#[derive(Clone, Copy)]
pub(super) struct Spends<'a> {
    /// The options that remove counters from their source.
    pub(super) counters: bool,
    /// The mana whose color a trigger asks for, by the colors that some cost
    /// wants.
    pub(super) asked: Option<&'a BTreeSet<Color>>,
}

/// One pass over the offered sources, with what `spends` allows. None ends
/// the advice: the offer isn't proved or the work budget is spent.
/// `Some(None)` when this pass finds no plan.
pub(super) fn plan(
    payment: &Payment<'_>,
    limit: Limit,
    spends: Spends<'_>,
    work: &mut Work,
) -> Option<Option<Planned>> {
    let Payment {
        catalog,
        view,
        decision,
        objects,
        own,
        taps,
        picked,
    } = *payment;
    let Shape::Pay {
        cost,
        pool,
        step:
            PayStep::Produce {
                sources,
                tap_payers,
                tapped,
                waterbend,
                ..
            },
        ..
    } = &decision.shape
    else {
        return None;
    };

    work.charge(sources.len())?;
    let mut offered = Offers::default();
    let offers = offered_sources(decision, sources, objects)?;
    for &(index, object, offer) in &offers {
        if (offered.sources).insert(&object.handle.0, offer).is_some() {
            return None;
        }
        (offered.creatures).extend(offer.creature.map(|creature| (index, creature)));
    }
    let mut used = vec![false; view.objects.len()];
    let mut converted = BTreeMap::new();
    let mut departed = BTreeSet::new();
    let mut counters_removed = false;
    let mut gone = vec![];
    // What is tapped.
    let mut tapped_for = vec![false; view.objects.len()];
    for step in picked.iter().flat_map(|picked| picked.staging.steps()) {
        let (index, _) = *objects.get(&step.source.0)?;
        let offer = *offered.sources.get(&step.source.0)?;
        let option = offer.options.get(step.option as usize)?;
        let effects = &option.effects;
        work.charge(1 + effects.len())?;
        // CR 118.3: more than its own tap may take what a cost still due taps.
        let known = |effect: &_| *effect == ManaEffect::TapOther && !step.takes.is_empty();
        let unnamed = step.pays.is_none() && step.takes.is_empty();
        if !taps.is_empty() && (unnamed || !effects.iter().all(known)) {
            return None;
        }
        tapped_for[index] |= option.taps;
        if option.converts() {
            *converted.entry((index, Some(step.option))).or_default() += 1;
        } else {
            used[index] = true;
        }
        if effects.iter().any(ManaEffect::takes_source) {
            departed.insert(index);
        }
        counters_removed |= effects.contains(&ManaEffect::RemoveCounters);
        // CR 118.3, 601.2h: what its cost takes pays nothing else.
        work.charge(step.takes.len())?;
        for taken in &step.takes {
            let (index, object) = *objects.get(&taken.0)?;
            if effects.iter().any(ManaEffect::takes_another) {
                used[index] = true;
                departed.insert(index);
                gone.push(object);
            } else {
                tapped_for[index] = true;
            }
        }
        offered.picked.push((&step.source, step.option));
    }
    let taps_for_mana = ManaTaps::read(catalog, view, &offers, &gone, work)?;
    let mut proved = Vec::new();
    for &(index, object, offer) in &offers {
        let helpers = (offer.options.iter())
            .map(|option| sole_helpers(payment, tapped, option, &departed, &tapped_for, work))
            .collect::<Option<Vec<_>>>()?;
        for &helper in helpers.iter().flatten().flatten() {
            let object = &view.objects[helper];
            let creature =
                (object.characteristics.as_ref()).is_some_and(|c| c.has_type(CardKind::Creature));
            if creature {
                (offered.creatures.entry(helper)).or_insert(CreaturePayer::Other);
            }
        }
        for (option, helpers) in (0u32..).zip(&helpers) {
            let handles = helpers.iter().flatten();
            let handles = handles.map(|at| view.objects[*at].handle.clone());
            (offered.takes).insert((&object.handle.0, option), handles.collect());
        }
        proved.extend(source(
            &taps_for_mana,
            index,
            object,
            offer,
            &helpers,
            &offered.creatures,
            !gone.is_empty(),
            spends,
            work,
        )?);
    }
    let held_picks = tap_payer_sources(
        payment,
        &taps_for_mana,
        &used,
        tap_payers,
        tapped,
        *waterbend,
        cost,
        &mut offered,
        &mut proved,
        work,
    )?;
    if !filter_sources(
        payment,
        &taps_for_mana,
        &offers,
        &offered,
        &departed,
        held_picks,
        limit,
        spends,
        counters_removed,
        &mut proved,
        work,
    )? {
        return Some(None);
    }
    proved.retain(|source| !(source.taps && tapped_for[source.object_index]));
    let [floating, scoped_mana] = split_pool(&pool.0);
    // CR 118.3, 107.14: the seat has the energy that its staged steps don't spend.
    let mut energy = (view.players.iter())
        .find(|player| player.player == view.viewer)
        .and_then(|player| player.counters.get(&PlayerCounterKind::Energy).cloned())
        .unwrap_or_default();
    if let Some(picked) = picked {
        let staged = picked.staging.energy();
        if energy < staged {
            return None;
        }
        energy.subtract(&staged);
    }
    let mut planner = Planner {
        energy,
        catalog,
        view,
        reserved: &[],
        exclude: None,
        sources: proved,
        tapped: (used.iter().zip(&tapped_for))
            .map(|(used, tapped)| *used || *tapped)
            .collect(),
        used,
        converted,
        departed,
        counters_removed,
        pool: floating,
        scoped_mana,
        floating: if cost.parts.is_empty() {
            vec![]
        } else {
            (pool.0.iter())
                .map(|mana| (mana.rule.is_some(), mana.fund()))
                .collect()
        },
        held: BTreeMap::new(),
        holds: false,
        held_back: false,
        keeps: true,
        plan: vec![],
        flows: vec![],
        taps: tapped.clone(),
        chosen: vec![],
        careful: false,
        by_class: false,
        shuns: |_| false,
        filters_first: false,
        feeds: false,
        targets: (view.stack.last().into_iter())
            .filter(|top| !top.cast_complete)
            .flat_map(own_targets)
            .filter_map(|target| Some(objects.get(&target.0)?.0))
            .collect(),
        colorless_first: !cost.colored.contains(&Color::C),
        later: BTreeMap::new(),
    };
    for object in &view.objects {
        for cost in later_costs(catalog, view, own, object, work)? {
            work.charge(1 + cost.colored.len())?;
            planner.colorless_first &= !cost.colored.contains(&Color::C);
            for color in &cost.colored {
                let count = cost.colored.iter().filter(|c| *c == color);
                let most = planner.later.entry(*color).or_default();
                *most = count.count().max(*most);
            }
        }
    }
    let start = planner.save();
    let first = match attempt(&mut planner, payment, &offered, work)? {
        Some(first) => life_covers(payment, &offered, &first.plan)?.then_some(first),
        // The careful passes know which source gives more than one mana, and
        // pay a part of the cost with one that has its own.
        None if planner.sources.iter().any(Source::makes_several)
            || !cost.parts.is_empty() && planner.sources.iter().any(|s| s.cost.is_some()) =>
        {
            planner.chosen.clear();
            None
        }
        None => return Some(None),
    };
    let Some(found) = spare(&mut planner, payment, &offered, &start, first) else {
        return Some(None);
    };
    let found = feed_filters(&mut planner, payment, &offered, &start, found);
    let Found {
        uses, plan, taps, ..
    } = found;
    let activations = (plan.into_iter())
        .map(|row| offered.activation(row))
        .collect::<Option<_>>()?;
    let uses = (uses.into_iter())
        .map(|used| (view.objects[used.index].handle.clone(), used))
        .collect();
    Some(Some(Planned {
        uses,
        activations,
        taps,
    }))
}

/// CR 605.3b, 608.2h: whether each step that the seat picked still makes its
/// mana once those before it have taken what they take.
pub(super) fn picks_hold(payment: &Payment<'_>, work: &mut Work) -> Option<bool> {
    let Payment {
        catalog,
        view,
        decision,
        objects,
        picked,
        ..
    } = *payment;
    let Shape::Pay {
        step: PayStep::Produce { sources, .. },
        ..
    } = &decision.shape
    else {
        return Some(true);
    };
    let offers = offered_sources(decision, sources, objects)?;
    let (mut leaves, mut steps) = (vec![], vec![]);
    for step in picked.iter().flat_map(|picked| picked.staging.steps()) {
        work.charge(offers.len() + step.takes.len())?;
        let (_, source, offer) = *(offers.iter()).find(|(_, o, _)| o.handle == step.source)?;
        let option = offer.options.get(step.option as usize)?;
        if option.effects.iter().any(ManaEffect::takes_source) {
            leaves.push(source);
        }
        if option.effects.iter().any(ManaEffect::takes_another) {
            for taken in &step.takes {
                leaves.push(objects.get(&taken.0)?.1);
            }
        }
        // A cost of its own may be paid after every other step.
        let waits = option.cost.is_some() || !option.hybrid.is_empty();
        let before = if waits { usize::MAX } else { leaves.len() };
        steps.push((source, offer, step, before));
    }
    if leaves.is_empty() {
        return Some(true);
    }
    let taps_for_mana = ManaTaps::read(catalog, view, &offers, &leaves, work)?;
    for (object, offer, step, before) in steps {
        let gone = &leaves[..before.min(leaves.len())];
        if taps_for_mana.changes_without(object, offer, step.option, gone, work)? {
            return Some(false);
        }
        // CR 611.2b: what it takes must still be the seat's.
        for taken in &step.takes {
            if taps_for_mana.held_by(gone, objects.get(&taken.0)?.1, work)? {
                return Some(false);
            }
        }
    }
    Some(true)
}

/// Adds convoke, improvise, and waterbend tap payers as `Source` rows.
/// Returns whether a picked source or reserved tap payer may leave with a departing source.
fn tap_payer_sources<'a>(
    payment: &Payment<'a>,
    taps_for_mana: &ManaTaps<'a>,
    used: &[bool],
    tap_payers: &[mtg_view::TapPayer],
    tapped: &[TapPick],
    waterbend: Option<u32>,
    cost: &ManaCost,
    offered: &mut Offers<'a>,
    proved: &mut Vec<Source<'a>>,
    work: &mut Work,
) -> Option<bool> {
    let Payment {
        decision,
        objects,
        picked,
        ..
    } = *payment;
    // CR 701.67a, 702.51a-b, 702.126a: the offer already deducts reservations.
    // An open payer can cover just one offered symbol. C stands for a
    // generic credit only when there is no actual colourless requirement.
    work.charge(tapped.len() + tap_payers.len())?;
    let reserved: BTreeSet<_> = tapped.iter().map(|pick| pick.candidate).collect();
    let allow_generic = !cost.colored.contains(&Color::C) && cost.generic > Quantity::zero();
    // CR 609.4b: under `any_mana` every tap is a generic credit, so offer
    // only taps that fit the owed symbols together.
    let joint = decision.shape.joint_taps();
    // CR 701.67b: only as many taps as the waterbend cost has mana for: first
    // what makes no mana itself, and of that what is no creature.
    let mut bending = vec![];
    if waterbend.is_some() && joint.is_none() {
        for payer in tap_payers {
            let only = |pay: &TapPay| pay.via == TapPayKind::Waterbend;
            let Candidate::Object { object } = decision.candidates.get(payer.candidate as usize)?
            else {
                return None;
            };
            let (index, object) = *objects.get(&object.0)?;
            if payer.pays.iter().all(only)
                && !reserved.contains(&payer.candidate)
                && !used[index]
                && !taps_for_mana.held_by_departing(object, work)?
            {
                let spared = match payer.creature {
                    None => 0,
                    Some(CreaturePayer::Own) => 1,
                    Some(CreaturePayer::Other) => 2,
                };
                let makes_mana = offered.sources.contains_key(&object.handle.0);
                bending.push((makes_mana, spared, payer.candidate));
            }
        }
        bending.sort_unstable();
        bending.truncate(waterbend.unwrap_or(0) as usize);
    }
    // CR 611.2b: what the payment still needs of the seat's own picks must stay.
    let mut held_picks = false;
    if picked.is_some_and(|picked| !picked.debts.is_empty()) {
        for (source, _) in &offered.picked {
            held_picks |= taps_for_mana.held_by_departing(objects.get(&source.0)?.1, work)?;
        }
    }
    for payer in tap_payers {
        // CR 702.66a: exiling cards is weighed by `advice_or_delve`.
        if (payer.pays.iter()).any(|pay| pay.via == TapPayKind::Delve) {
            continue;
        }
        let Candidate::Object { object } = decision.candidates.get(payer.candidate as usize)?
        else {
            return None;
        };
        let (object_index, object) = *objects.get(&object.0)?;
        // CR 601.2h: a payer is tapped only after the mana window.
        let held = taps_for_mana.held_by_departing(object, work)?;
        if reserved.contains(&payer.candidate) {
            held_picks |= held;
            continue;
        }
        if held {
            continue;
        }
        (offered.creatures).extend(payer.creature.map(|creature| (object_index, creature)));
        work.charge(payer.pays.len())?;
        // One source per symbol: the first offered way pays it (an artifact
        // creature under both keywords convokes for generic).
        let mut seen = vec![];
        for pay in &payer.pays {
            let tap = TapPick {
                candidate: payer.candidate,
                pay: Some(*pay),
            };
            if seen.contains(&pay.symbol)
                || joint.as_ref().is_some_and(|taps| !taps.contains(&tap))
                || pay.via == TapPayKind::Waterbend
                    && joint.is_none()
                    && !bending.iter().any(|(.., bends)| *bends == payer.candidate)
            {
                continue;
            }
            seen.push(pay.symbol);
            let color = match &pay.symbol {
                CostPart::Generic if allow_generic => Color::C,
                _ if joint.is_some() && allow_generic => Color::C,
                _ if joint.is_some() => continue,
                CostPart::Generic | CostPart::Color(Color::C) | CostPart::Only(_) => continue,
                CostPart::Color(c) => *c,
            };
            proved.push(Source {
                energy: Quantity::zero(),
                from: SourceMarks::NONE,
                own: vec![],
                object_index,
                ability: None,
                offer: None,
                handle: &object.handle,
                land: false,
                creature: payer.creature,
                taps: true,
                sacrifices: false,
                scoped: true,
                payer: Some(tap),
                stable_after_departure: true,
                counts_departing: false,
                removes_counters: false,
                stable_after_counters: true,
                tap_other: None,
                helpers: vec![],
                amount: 1.into(),
                makes: Makes::Fixed {
                    symbols: vec![color],
                },
                choose_bundle: false,
                colors: vec![color],
                flex: payer.pays.len(),
                cost: None,
                hybrid: vec![],
                harm: false,
                last: false,
                steps: false,
                converts: None,
            });
        }
    }
    Some(held_picks)
}

/// Drops sources barred by `limit`, `taps`, `departed`, or board instability.
/// Returns `None` if unproved or out of work, `Some(false)` if this pass has no sources left.
fn filter_sources<'a>(
    payment: &Payment<'a>,
    taps_for_mana: &ManaTaps<'a>,
    offers: &[Offer<'a>],
    offered: &Offers<'a>,
    departed: &BTreeSet<usize>,
    held_picks: bool,
    limit: Limit,
    spends: Spends<'_>,
    counters_removed: bool,
    proved: &mut Vec<Source<'a>>,
    work: &mut Work,
) -> Option<bool> {
    let Payment {
        catalog,
        view,
        own,
        taps,
        ..
    } = *payment;
    let Spends { counters, asked } = spends;
    if held_picks {
        if !departed.is_empty() {
            return None;
        }
        proved.retain(|source| !source.sacrifices);
    }
    if limit >= Limit::Permanents {
        // A size that life may move is one [`unsteady_sources`] refuses, so
        // damage matters to `Sized` only where it may put counters instead.
        let hurts = limit == Limit::Plain
            || limit == Limit::Sized && {
                let emblems = emblem_rows(catalog, view, work)?;
                board_reads(catalog, view, &emblems, work)?.counters_move
            };
        proved.retain(|source| {
            // A step that only its words tell may be more than damage or life.
            let told = |option: u32| {
                let offer = offered.sources.get(&source.handle.0)?;
                Some(&offer.options.get(option as usize)?.effects)
            };
            let step = |effects: &Vec<_>| {
                (effects.iter()).any(|effect| matches!(effect, ManaEffect::Step { .. }))
            };
            let more = (source.offer).is_some_and(|(option, _)| told(option).is_none_or(step));
            let harms = source.harm && (hurts || more);
            let helps_own = |helper: &usize| Some(&view.objects[*helper].handle) == own;
            !source.sacrifices
                && !harms
                && Some(source.handle) != own
                && !source.helpers.iter().any(helps_own)
        });
    }
    // CR 118.3, 107.14: another cost still due may need the same energy.
    if limit != Limit::Free {
        proved.retain(|source| source.energy.is_zero());
    }
    // CR 118.3: a source that a cost still due may tap is the seat's to use.
    work.charge(proved.len() * taps.len())?;
    let kept = |index: &usize| {
        let object = &view.objects[*index];
        (taps.iter()).all(|cost| payment.fits(cost, object) == Tri::No)
    };
    proved.retain(|source| kept(&source.object_index) && source.helpers.iter().all(kept));
    // What a picked sacrifice takes is gone before a later source counts it.
    proved.retain(|source| departed.is_empty() || !source.counts_departing);
    if proved.is_empty()
        || counters && !proved.iter().any(|source| source.removes_counters)
        || asked.is_some() && !proved.iter().any(|source| source.last)
    {
        return Some(false);
    }
    // Production that taps can change is no steadier once counters move.
    let counters_move = counters || counters_removed || proved.iter().any(|source| source.steps);
    let unsteady = unsteady_sources(
        taps_for_mana,
        offers,
        counters_move,
        limit == Limit::Sized,
        work,
    )?;
    if (offered.picked.iter()).any(|(source, option)| unsteady.contains(&(&source.0, *option))) {
        return None;
    }
    // A creature tapped to pay (CR 702.51a) uses no mana ability.
    proved.retain(|source| {
        (source.offer).is_none_or(|(option, _)| !unsteady.contains(&(&source.handle.0, option)))
    });
    Some(true)
}

/// What the seat may still want to pay for `object`: a card in its hand, or
/// what one in its graveyard, other than the source of this payment, can be
/// cast or activated for there (CR 113.6, 601.3b).
fn later_costs<'a>(
    catalog: &'a Catalog,
    view: &PermittedView,
    own: Option<&ObjectHandle>,
    object: &'a VisibleObject,
    work: &mut Work,
) -> Option<Vec<&'a ManaCost>> {
    let owner = view.viewer;
    if object.zone == (Zone::Hand { owner }) {
        let card = object.characteristics.as_ref();
        return Some(card.map(|card| &card.mana_cost).into_iter().collect());
    }
    if object.zone != (Zone::Graveyard { owner }) || own == Some(&object.handle) {
        return Some(vec![]);
    }
    work.charge(1)?;
    let mut costs = vec![];
    let card = catalog.definition_by_oracle_id(object.values_oracle_id());
    for face in definition_faces(card.map(std::slice::from_ref).unwrap_or_default()) {
        work.charge(face.activated.len() + face.cast_options.len())?;
        let usable = (face.activated.iter())
            .filter(|ability| ability.functioning_zone == FunctioningZone::Graveyard);
        costs.extend(usable.filter_map(|ability| ability.cost().base()));
        let opening =
            (face.cast_options.iter()).filter(|option| option.opens.contains(&CastZone::Graveyard));
        costs.extend(opening.map(|option| {
            option
                .cost()
                .base()
                .unwrap_or(&face.characteristics.mana_cost)
        }));
        if face.only_from_graveyard {
            costs.push(&face.characteristics.mana_cost);
        }
    }
    Some(costs)
}

/// A plan as the seat is shown it.
#[derive(Clone)]
pub(super) struct Planned {
    /// Each activation and tap, with its permanent.
    uses: Vec<(ObjectHandle, Use)>,
    pub(super) activations: Vec<ActivationAdvice>,
    pub(super) taps: Vec<TapPick>,
}

impl Planned {
    pub(super) fn score(&self) -> Score {
        total(self.uses.iter().map(|(_, used)| &used.spent))
    }

    /// Only what the payment needs of it, as the preview counts that; `None`
    /// when by that count it doesn't pay.
    pub(super) fn trimmed(mut self, decision: &Decision<Viewer>, made: &MadeMana) -> Option<Self> {
        let staging = Staging::new(decision, &[], &[], None, made)?;
        let steps: Vec<_> = (self.activations.iter().cloned()).map(Into::into).collect();
        let (steps, taps) = staging.least(&steps, &self.taps)?;
        let tapped: BTreeSet<_> = (taps.iter())
            .filter_map(
                |tap| match decision.candidates.get(tap.candidate as usize)? {
                    Candidate::Object { object } => Some(object),
                    _ => None,
                },
            )
            .collect();
        let mut left = steps.clone();
        self.activations.retain(|row| {
            let step = mtg_view::PlannedMana::from(row.clone());
            let at = left.iter().position(|kept| *kept == step);
            at.map(|at| left.remove(at)).is_some()
        });
        // A permanent that converts mana may be activated more than once.
        let mut left: Vec<_> = steps.iter().collect();
        self.uses.retain(|(object, used)| {
            let Some((option, output)) = used.offer else {
                return tapped.contains(object);
            };
            let at = left.iter().position(|step| {
                (&step.source, step.option, step.output) == (object, option, Some(output))
            });
            at.map(|at| left.swap_remove(at)).is_some()
        });
        self.taps = taps;
        Some(self)
    }
}

/// What the payment offers.
#[derive(Default)]
pub(super) struct Offers<'a> {
    pub(super) sources: BTreeMap<&'a String, &'a ManaSource>,
    /// The creatures among the sources and tap payers, by view index.
    pub(super) creatures: BTreeMap<usize, CreaturePayer>,
    /// The activations the seat picked.
    pub(super) picked: Vec<(&'a ObjectHandle, u32)>,
    /// By source and option, what [`sole_helpers`] finds that it taps.
    takes: BTreeMap<(&'a String, u32), Vec<ObjectHandle>>,
}

impl Offers<'_> {
    pub(super) fn activation(&self, row: PlannedMana) -> Option<ActivationAdvice> {
        let (option, output) = row.offer?;
        let offer = self.sources.get(&row.source.0)?;
        let symbols = offer
            .options
            .get(option as usize)?
            .outputs
            .get(output as usize)?;
        let takes = self.takes.get(&(&row.source.0, option));
        Some(ActivationAdvice {
            takes: takes.cloned().unwrap_or_default(),
            color: symbols
                .first()
                .filter(|first| symbols.iter().all(|c| c == *first))
                .copied(),
            source: row.source,
            option,
            output: Some(output),
            hybrid: row.hybrid,
        })
    }
}

/// CR 605.3a: each output of the source's offered options that the plan
/// may name: a fixed production whose cost is mana at most. None when the
/// source itself is unproved. Only eligible restricted mana can fund this
/// purchase. Chosen objects and unknown effects need the seat. An option
/// that removes counters from the source is named only where `spends` allows.
/// `helpers`: by option, what [`sole_helpers`] finds. `gives_up`: a picked
/// source's cost takes a permanent.
fn source<'a>(
    taps_for_mana: &ManaTaps<'a>,
    object_index: usize,
    object: &'a VisibleObject,
    offer: &ManaSource,
    helpers: &[Option<Vec<usize>>],
    creatures: &BTreeMap<usize, CreaturePayer>,
    gives_up: bool,
    spends: Spends<'_>,
    work: &mut Work,
) -> Option<Vec<Source<'a>>> {
    let ManaTaps {
        catalog,
        view,
        departing,
        ..
    } = taps_for_mana;
    if object.zone != Zone::Battlefield || object.controller != view.viewer || object.phased_out {
        return None;
    }
    let land = object.characteristics.as_ref()?.has_type(CardKind::Land);
    let flex = (offer.options.iter())
        .flat_map(|option| option.outputs.iter().flatten())
        .collect::<BTreeSet<_>>()
        .len();
    // A departed object can change a count, condition or event an ability
    // reads, take what its cost needs, or end its grant.
    let printed = object_rows(catalog, object).and_then(|rows| rows.mana());
    let gates = |ability: &ManaAbility| {
        ability.condition.is_some()
            || ability.cost().terms.iter().any(|term| {
                matches!(
                    term,
                    CostTerm::Things(_)
                        | CostTerm::Counters { put: true, .. }
                        | CostTerm::Counters {
                            on: On::One(_) | On::Among(_),
                            ..
                        }
                )
            })
    };
    let mut changed_after = |counters| {
        let moves = |ability: &ManaAbility, granted| {
            granted || !departure_stable(ability, counters, &|_| false)
        };
        taps_for_mana.moved_options(object, offer, moves, gates, work)
    };
    let (departure, counters_moved) = (changed_after(false)?, changed_after(true)?);
    // CR 605.3b, 608.2h: an offer names the mana counted now.
    work.charge(departing.len() * printed.map_or(0, <[_]>::len))?;
    let may_leave =
        |filter: Option<&Pred>| taps_for_mana.may_leave(filter, view.viewer, Some(object));
    let counts_departing = printed.is_some_and(|abilities| {
        !(abilities.iter()).all(|ability| {
            ability.condition.is_some() || departure_stable(ability, false, &may_leave)
        })
    });
    let held = taps_for_mana.held_by_departing(object, work)?;
    let mut rows = Vec::new();
    for ((option, offered), helpers) in (0u32..).zip(&offer.options).zip(helpers) {
        work.charge(1 + offered.outputs.len() + offered.effects.len())?;
        // CR 106.6: a rider need not forbid spending on this purchase.
        if offered.restricted && !offered.eligible {
            continue;
        }
        let stable_after_departure = !departure.contains(&option);
        let stable_after_counters = stable_after_departure && !counters_moved.contains(&option);
        // CR 611.2b: a helper must still be the seat's.
        let mut held = held;
        for helper in helpers.iter().flatten() {
            held |= taps_for_mana.held_by_departing(&view.objects[*helper], work)?;
        }
        let counts_departing = counts_departing && stable_after_departure || held;
        let Some(OptionEffects {
            converts,
            sacrifices,
            removes_counters,
            harm,
            energy,
        }) = option_effects(offered, helpers.is_some(), spends)
        else {
            continue;
        };
        let helpers = helpers.clone().unwrap_or_default();
        let helper = helpers.iter().find_map(|helper| creatures.get(helper));
        let creature = helper.copied().or(offer.creature);
        // CR 107.4e, 602.2b: each announcement fixes one cost; the object
        // is still used at most once.
        let announcements =
            mtg_contracts::mana_announcements(offered.cost.as_ref(), &offered.hybrid);
        work.charge(announcements.len() * offered.outputs.len())?;
        let certain = certain(offered);
        for (output, symbols) in (0u32..).zip(&offered.outputs) {
            if symbols.is_empty() {
                continue;
            }
            let Made {
                mut sure,
                waits,
                asks,
            } = if offered.taps {
                taps_for_mana.made(object, symbols, certain, work)?
            } else {
                Made::plain(symbols)
            };
            // The preview counts no extra mana once a cost takes a permanent.
            if gives_up {
                sure = Made::plain(symbols).sure;
            }
            let every = match spends.asked {
                Some(wanted) => every_naming(sure, wanted),
                None => vec![sure.symbols],
            };
            work.charge((every.len() - 1) * announcements.len())?;
            let rows_of = every.iter().flat_map(|symbols| {
                (announcements.iter()).map(move |(cost, hybrid)| (symbols, cost, hybrid))
            });
            rows.extend(rows_of.map(|(symbols, cost, hybrid)| {
                Source {
                    energy: energy.clone(),
                    from: offered.marks.iter().copied().collect(),
                    own: offered.outputs[output as usize].clone(),
                    object_index,
                    ability: None,
                    offer: Some((option, output)),
                    handle: &object.handle,
                    land,
                    creature,
                    taps: offered.taps,
                    sacrifices,
                    scoped: offered.restricted,
                    payer: None,
                    stable_after_departure,
                    counts_departing,
                    removes_counters,
                    stable_after_counters,
                    tap_other: None,
                    helpers: helpers.clone(),
                    amount: 1.into(),
                    makes: Makes::Fixed {
                        symbols: symbols.clone(),
                    },
                    choose_bundle: false,
                    colors: (symbols.iter().copied())
                        .collect::<BTreeSet<_>>()
                        .into_iter()
                        .collect(),
                    flex,
                    cost: (cost.clone()).filter(|cost| !cost.is_zero()),
                    hybrid: hybrid.clone(),
                    harm: harm || waits,
                    last: asks || energy.is_positive(),
                    steps: offered.then != ManaSteps::None,
                    converts: converts.then(|| offered.left.unwrap_or(u32::MAX)),
                }
            }));
        }
    }
    Some(rows)
}

struct OptionEffects {
    converts: bool,
    sacrifices: bool,
    removes_counters: bool,
    harm: bool,
    energy: Quantity,
}

/// CR 118.3, 601.2h: the view indices of the other permanents that `option`
/// taps for its cost, where just as many as it needs can still be tapped.
/// `None` inside when the seat has a choice, or a cost still due needs them.
fn sole_helpers(
    payment: &Payment<'_>,
    reserved: &[TapPick],
    option: &ManaOption,
    departed: &BTreeSet<usize>,
    tapped: &[bool],
    work: &mut Work,
) -> Option<Option<Vec<usize>>> {
    let Some(takes) = (option.takes.as_ref())
        .filter(|_| option.effects.contains(&ManaEffect::TapOther))
        .filter(|takes| takes.from.len() >= takes.count as usize)
    else {
        return Some(None);
    };
    work.charge(takes.from.len() * (1 + reserved.len()))?;
    let mut helpers = vec![];
    for at in &takes.from {
        let Candidate::Object { object } = payment.decision.candidates.get(*at as usize)? else {
            return None;
        };
        let (index, _) = *payment.objects.get(&object.0)?;
        if departed.contains(&index)
            || tapped[index]
            || reserved.iter().any(|pick| pick.candidate == *at)
        {
            continue;
        }
        let due = |limit: &TakeLimit| limit.tapped && limit.among.contains(at);
        if helpers.len() == takes.count as usize || takes.limit.as_ref().is_some_and(due) {
            return Some(None);
        }
        helpers.push(index);
    }
    Some((helpers.len() == takes.count as usize).then_some(helpers))
}

/// `helped`: it taps no other permanents than [`sole_helpers`] finds.
fn option_effects(offered: &ManaOption, helped: bool, spends: Spends<'_>) -> Option<OptionEffects> {
    let mut sacrifices = false;
    let mut removes_counters = false;
    if offered.then == ManaSteps::Unknown || offered.left == Some(0) {
        return None;
    }
    let converts = offered.converts();
    // CR 605.3a: what else gives up neither its source nor its untapped
    // state is the player's to repeat.
    if !offered.taps && !converts && !helped && offered.effects.iter().all(costs_no_object) {
        return None;
    }
    let mut harm = offered.then == ManaSteps::Costly;
    let mut energy = Quantity::zero();
    for effect in &offered.effects {
        match effect {
            ManaEffect::Damage { .. } | ManaEffect::Life { .. } | ManaEffect::LastUse => {
                harm = true;
            }
            ManaEffect::Energy { amount } => {
                harm = true;
                energy.add(amount);
            }
            ManaEffect::Sacrifice { source: true } => sacrifices = true,
            ManaEffect::Step { .. } => {}
            ManaEffect::TapOther if helped => {}
            ManaEffect::RemoveCounters if spends.counters => removes_counters = true,
            ManaEffect::Sacrifice { source: false }
            | ManaEffect::Exile { .. }
            | ManaEffect::ReturnToHand { .. }
            | ManaEffect::Discard
            | ManaEffect::TapOther
            | ManaEffect::RemoveCounters
            | ManaEffect::Other => return None,
        }
    }
    Some(OptionEffects {
        converts,
        sacrifices,
        removes_counters,
        harm,
        energy,
    })
}

/// The symbols that a tap makes for each way to name what it asks for that
/// can pay differently, plain ones first.
fn every_naming(sure: SureMana, wanted: &BTreeSet<Color>) -> Vec<Vec<Color>> {
    let mut every = vec![vec![]];
    for asked in &sure.asked {
        let mut choices = asked.choices(wanted);
        if every.len() * choices.len() > MAX_NAMED {
            choices.truncate(1);
        }
        let mut next = vec![];
        for named in &every {
            for color in &choices {
                let mut named: Vec<Color> = named.clone();
                named.push(*color);
                named.sort_unstable();
                if !next.contains(&named) {
                    next.push(named);
                }
            }
        }
        every = next;
    }
    (every.into_iter())
        .map(|named| [&sure.symbols[..], &named].concat())
        .collect()
}
