//! Advice for a committed payment offer, using only the seat's view and public definitions.
//! CR 601.2f–h, 605.3, 106.12.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::{
    AbilityRows, Flow, Makes, ObjectRows, PlannedMana, Planner, PossibleAbilityLoss, Saved, Source,
    Work, add_mana, chosen_color, definition_faces, departure_stable, granted_ability,
    granted_mana, kept_for, no_mana_text, object_rows, possible_ability_loss, split_pool,
};
use crate::query::mana_made::MAX_LISTED_MANA;
use crate::query::mana_steps::step_effects;
use crate::query::production::{
    BoardReads, Holder, damage_moves_counters, given_to_spells, mana_reads_pt, may_change_itself,
    offer_reads_pt, on_cast, spent_mana_matters, static_interference, tap_stable, taps_keep,
    triggers_on_mana_tap,
};
use crate::query::{self, GrantedRef, ObjectFacts, PlayerView, Tri};
use mtg_contracts::kir::{
    Atom, EventChange, EventPattern, Lasting, Open, PlayerCounterKind, Pred, ProducedType, Ref,
    ReplacedEvent, Replacement, Scope, StaticEffect, StaticRule, Verb, ZoneExpr,
};
use mtg_contracts::mana_spend::{Kept, pay_parts, spend};
use mtg_contracts::{
    Act, CardKind, CastZone, Catalog, Color, CostCardZone, FunctioningZone, ManaAbility,
    ManaColors, ManaCost, ManaSplit, Quantity, QuantityModification, SourceMarks, SpentRead,
    SpentReader, Things, TriggerCondition, TriggeredAbility, spent_reads,
};
use mtg_contracts::{CostTerm, On};
use mtg_view::{
    Action, Answer, AskedMana, Candidate, CostPart, CreaturePayer, Debt, Decision, MadeMana,
    ManaEffect, ManaOption, ManaSource, ManaSteps, ManaText, ObjectHandle, Observation, PayAnswer,
    PayStep, PaymentAnchor, PermittedView, PlayerId, Reason, Shape, SpentWish, Staging, SureMana,
    TapPay, TapPayKind, TapPick, Viewer, VisibleAbility, VisibleDuration, VisibleEffectKind,
    VisibleObject, VisibleStackEntry, Zone, wanted_colors,
};
use std::cell::OnceCell;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

const MAX_STEPS: usize = 10_000;
const MAX_ACTIVATIONS: usize = 32;
/// Most ways to name the mana that one tap asks for that are planned with.
const MAX_NAMED: usize = 36;
/// Most mana counted of one trigger that asks for the color of each.
const MAX_ASKED: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaymentAdvice {
    Answer {
        anchor: PaymentAnchor,
        answer: Answer,
    },
    Plan {
        anchor: PaymentAnchor,
        activations: Vec<ActivationAdvice>,
        taps: Vec<TapPick>,
        /// A cost still due taps permanents the seat chooses, so what the
        /// seat stages beside this plan may leave too few.
        seat_taps: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActivationAdvice {
    pub source: ObjectHandle,
    /// Indices into the source's offered `ManaSource.options` and that
    /// option's `outputs`, for `PayAnswer::Activate`.
    pub option: u32,
    pub output: Option<u32>,
    pub color: Option<Color>,
    /// CR 107.4e: the announced half of each of the option's hybrid symbols.
    pub hybrid: Vec<mtg_contracts::HybridPayment>,
}

impl From<ActivationAdvice> for mtg_view::PlannedMana {
    fn from(advice: ActivationAdvice) -> Self {
        Self {
            source: advice.source,
            option: advice.option,
            output: advice.output,
            hybrid: advice.hybrid,
            pays: None,
            takes: vec![],
        }
    }
}

/// A preview for the viewer's current mana payment: a spell or ability being
/// put on the stack, a payment while the top entry resolves, a special
/// action, or a cost to attack or block.
pub fn payment_advice(catalog: &Catalog, observation: &Observation) -> Option<PaymentAdvice> {
    let decision = observation.decision.as_ref()?;
    advice_or_delve(catalog, &observation.view, decision, None, MAX_STEPS)
}

/// A preview of the rest of a payment whose first activations, and some of
/// what their mana and the reserve pay, the viewer picked.
pub fn advice_around(
    catalog: &Catalog,
    observation: &Observation,
    staging: &Staging<'_>,
) -> Option<PaymentAdvice> {
    (staging.around()?.iter()).find_map(|around| {
        let picked = Picked {
            staging,
            debts: &around.debts,
        };
        let view = &observation.view;
        advice_or_delve(catalog, view, &around.decision, Some(picked), MAX_STEPS)
    })
}

#[cfg(feature = "testkit")]
pub fn payment_advice_with_limit(
    catalog: &Catalog,
    observation: &Observation,
    limit: usize,
) -> Option<PaymentAdvice> {
    let decision = observation.decision.as_ref()?;
    advice(catalog, &observation.view, decision, None, limit)
}

/// What the viewer already picked for a payment.
#[derive(Clone, Copy)]
struct Picked<'a> {
    staging: &'a Staging<'a>,
    /// Picked sources whose own cost is still due, the newest first.
    debts: &'a [Debt],
}

/// CR 702.66a: advice that exiles nothing where mana alone pays, else a plan
/// that exiles the fewest cards.
fn advice_or_delve(
    catalog: &Catalog,
    view: &PermittedView,
    decision: &Decision<Viewer>,
    picked: Option<Picked<'_>>,
    steps: usize,
) -> Option<PaymentAdvice> {
    if let Some(advice) = advice(catalog, view, decision, picked, steps) {
        return Some(advice);
    }
    let cards = delve_cards(catalog, view, decision)?;
    let plan = |count: usize| {
        let decision = delved(decision, &cards[..count])?;
        advice(catalog, view, &decision, picked, steps)
    };
    let mut best = plan(cards.len())?;
    // More cards never leave more to pay.
    let (mut fails, mut pays) = (0, cards.len());
    while pays - fails > 1 {
        let count = usize::midpoint(fails, pays);
        match plan(count) {
            Some(plan) => (best, pays) = (plan, count),
            None => fails = count,
        }
    }
    let PaymentAdvice::Answer { anchor, .. } = best else {
        return Some(best);
    };
    // The floating mana pays the rest once the cards are picked.
    let decision = delved(decision, &cards[..pays])?;
    let Shape::Pay {
        step: PayStep::Produce { tapped, .. },
        ..
    } = decision.shape
    else {
        return None;
    };
    Some(PaymentAdvice::Plan {
        anchor,
        activations: vec![],
        taps: tapped,
        seat_taps: false,
    })
}

/// The cards delve can still exile for `decision`, no more than it has generic
/// mana, those of no use in a graveyard first; none when there are none.
fn delve_cards(
    catalog: &Catalog,
    view: &PermittedView,
    decision: &Decision<Viewer>,
) -> Option<Vec<TapPick>> {
    let Shape::Pay {
        cost,
        any_mana,
        step: PayStep::Produce {
            tap_payers, tapped, ..
        },
        ..
    } = &decision.shape
    else {
        return None;
    };
    let owed = any_mana.as_ref().map_or(cost, |any| &any.owed);
    let mut cards = vec![];
    for payer in tap_payers {
        let delve = payer.pays.iter().find(|pay| pay.via == TapPayKind::Delve);
        let Some(pay) = delve else { continue };
        if tapped.iter().any(|pick| pick.candidate == payer.candidate) {
            continue;
        }
        let Some(Candidate::Object { object }) = decision.candidates.get(payer.candidate as usize)
        else {
            return None;
        };
        let card = view.objects.iter().find(|row| row.handle == *object)?;
        let useful =
            (catalog.definition_by_oracle_id(&card.oracle_id)).is_none_or(of_use_in_graveyard);
        let pick = TapPick {
            candidate: payer.candidate,
            pay: Some(*pay),
        };
        cards.push((useful, pick));
    }
    cards.sort_by_key(|(useful, _)| *useful);
    let most = owed.generic.clone().min(cost.generic.clone());
    cards.truncate(most.to_usize().unwrap_or(usize::MAX));
    let cards: Vec<_> = cards.into_iter().map(|(_, pick)| pick).collect();
    (!cards.is_empty()).then_some(cards)
}

/// Whether the card can be cast from its owner's graveyard or has an ability
/// that works there.
fn of_use_in_graveyard(definition: &mtg_contracts::Definition) -> bool {
    use FunctioningZone::Graveyard;
    definition_faces(std::slice::from_ref(definition)).any(|face| {
        face.opening(CastZone::Graveyard).is_some()
            || (face.activated.iter()).any(|a| a.functioning_zone == Graveyard)
            || (face.triggered.iter()).any(|a| a.functioning_zone == Graveyard)
            || (face.static_abilities.iter()).any(|a| a.functioning_zone == Graveyard)
    })
}

/// `decision` once `cards` are picked for delve.
fn delved(decision: &Decision<Viewer>, cards: &[TapPick]) -> Option<Decision<Viewer>> {
    let mut decision = decision.clone();
    let Shape::Pay {
        cost,
        any_mana,
        step: PayStep::Produce { tapped, .. },
        ..
    } = &mut decision.shape
    else {
        return None;
    };
    let count = Quantity::from(i64::try_from(cards.len()).ok()?);
    cost.generic.subtract(&count);
    if let Some(any) = any_mana {
        any.owed.generic.subtract(&count);
    }
    tapped.extend(cards.iter().copied());
    Some(decision)
}

fn advice(
    catalog: &Catalog,
    view: &PermittedView,
    decision: &Decision<Viewer>,
    picked: Option<Picked<'_>>,
    steps: usize,
) -> Option<PaymentAdvice> {
    let mut work = Work {
        remaining: Some(steps),
    };
    let Shape::Pay {
        anchor,
        cost,
        life,
        any_mana: _,
        damage_due: _,
        pool,
        step,
    } = &decision.shape
    else {
        return None;
    };
    let anchor = anchor.as_ref()?;
    if decision.player != view.viewer
        || !matches!(
            (&decision.reason, step),
            (Reason::Mana { source: None }, PayStep::Produce { .. })
                | (Reason::SpendMana { source: None }, PayStep::Spend { .. })
        )
    {
        return None;
    }
    work.charge(view.stack.len() + view.objects.len())?;
    let objects = objects_by_handle(view)?;
    let entry = match anchor {
        // The spell or ability being put on the stack (CR 601.2g-h, 602.2b)
        // or, mid-resolution, the resolving entry (CR 608.2d, 118.12).
        PaymentAnchor::Stack { stack } => {
            let entry = view.stack.last()?;
            if entry.handle.as_ref() != Some(stack) {
                return None;
            }
            Some(entry)
        }
        // CR 116.2b, 709.5e, 508.1h-j, 509.1d-f: a special action or a cost
        // to attack or block uses no stack. Life due with it is the seat's.
        PaymentAnchor::Object { object } if objects.contains_key(&object.0) && life.is_none() => {
            None
        }
        PaymentAnchor::Declaration if life.is_none() => None,
        PaymentAnchor::Object { .. } | PaymentAnchor::Declaration => return None,
    };
    let limit = |counters: bool, taps: &mut Vec<_>, work: &mut Work| match entry {
        Some(entry) => entry_limit(catalog, view, &objects, entry, counters, taps, work),
        None => Some(Limit::Free),
    };

    let mut taps = vec![];
    let first = limit(false, &mut taps, &mut work)?;
    // CR 118.3, 107.14: a cost still due may need the energy that a step spends.
    let spent = picked
        .is_some_and(|picked| picked.staging.others() > 0 || picked.staging.energy().is_positive());
    if first == Limit::Refuse || first != Limit::Free && spent {
        return None;
    }
    let taps = due_taps(entry, &taps)?;
    let payment = Payment {
        catalog,
        view,
        decision,
        objects: &objects,
        own: entry.and_then(ability_source),
        taps: &taps,
        picked,
    };
    // CR 601.2h: once mana is spent, no source is left to choose.
    if !taps.is_empty()
        && matches!(step, PayStep::Produce { .. })
        && !payment.taps_left(&mut work)?
    {
        return None;
    }
    work.charge(1 + cost.colored.len() + pool.0.len())?;
    if picked.is_none_or(|picked| picked.debts.is_empty())
        && let Some(spend) = pool.spend(cost)
    {
        let pay = match step {
            PayStep::Produce { .. } => PayAnswer::Finish {
                undo_on_failure: true,
            },
            PayStep::Spend { .. } => {
                let reads = spent_wishes(catalog, view, decision, &mut work).unwrap_or_default();
                pool.spend_for(cost, &reads).unwrap_or(spend)
            }
        };
        return Some(PaymentAdvice::Answer {
            anchor: anchor.clone(),
            answer: Answer::Pay { pay },
        });
    }
    let made = OnceCell::new();
    let made = || made.get_or_init(|| made_for(catalog, view, decision, steps));
    let planned = |plan: Planned| PaymentAdvice::Plan {
        anchor: anchor.clone(),
        activations: plan.activations,
        taps: plan.taps,
        seat_taps: !taps.is_empty(),
    };
    if let Some(plan) = best_plan(&payment, first, false, &made, steps, &mut work)? {
        return Some(planned(serve_reads(
            &payment,
            plan,
            first,
            false,
            made(),
            steps,
        )));
    }
    // CR 118.3, 122.1: a counter is spent only when nothing else pays.
    let last = limit(true, &mut vec![], &mut work)?;
    if last == Limit::Refuse {
        return None;
    }
    let plan = best_plan(&payment, last, true, &made, steps, &mut work)??;
    Some(planned(serve_reads(
        &payment,
        plan,
        last,
        true,
        made(),
        steps,
    )))
}

/// Most stricter costs that one payment is planned for.
const MAX_STRICTER: usize = 24;

/// CR 601.2h: `plan`, or one of the same pass that gives more to those who
/// read the mana spent. Only to save the spell does it give up more than
/// `plan` does: counters, permanents, life, creatures without mana of their
/// own, or floating mana.
fn serve_reads(
    payment: &Payment<'_>,
    plan: Planned,
    limit: Limit,
    counters: bool,
    made: &MadeMana,
    steps: usize,
) -> Planned {
    if made.reads.is_empty() {
        return plan;
    }
    let decision = payment.decision;
    let own;
    let staging = match payment.picked {
        Some(picked) => picked.staging,
        None => match Staging::new(decision, &[], &[], None, made) {
            Some(staging) => {
                own = staging;
                &own
            }
            None => return plan,
        },
    };
    let judged = |plan: &Planned| {
        let fill: Vec<_> = (plan.activations.iter().cloned()).map(Into::into).collect();
        staging.serves(&fill, &plan.taps)
    };
    // CR 106.4: floating mana that stays unspent is lost.
    let lost = judged(&plan).map(|(_, left)| left);
    let taps = plan.taps.clone();
    let mut best = plan;
    let mut left = MAX_STRICTER;
    staging.try_stricter(&taps, |cost, reached, new| {
        if left == 0 {
            return false;
        }
        left -= 1;
        let mut decision = decision.clone();
        if let Shape::Pay { cost: due, .. } = &mut decision.shape {
            *due = cost.clone();
        }
        let payment = Payment {
            decision: &decision,
            ..*payment
        };
        let mut work = Work {
            remaining: Some(steps),
        };
        let made = || made;
        let Some(found) = best_plan(&payment, limit, counters, &made, steps, &mut work).flatten()
        else {
            return false;
        };
        let (gives, gave) = (found.score(), best.score());
        let saves = made().reads[new].read.saves;
        if !saves && (0..4).any(|at| gives[at] > gave[at]) {
            return false;
        }
        // What taps pay is no mana spent, so the plan is judged as a whole.
        let serves = judged(&found).is_some_and(|(served, unspent)| {
            (saves || lost.as_ref().is_none_or(|lost| unspent <= *lost))
                && served.iter().zip(reached).all(|(has, wants)| has >= wants)
        });
        if serves {
            best = found;
        }
        serves
    });
    best
}

/// The better of the plan without the mana that triggers ask a color for and
/// the one with it, each less what it doesn't need. The latter is searched
/// for, with `steps` of its own, only when the former is missing or gives up
/// more than lands' taps.
fn best_plan<'m>(
    payment: &Payment<'_>,
    limit: Limit,
    counters: bool,
    made: &impl Fn() -> &'m MadeMana,
    steps: usize,
    work: &mut Work,
) -> Option<Option<Planned>> {
    let Shape::Pay {
        cost,
        step: PayStep::Produce { sources, .. },
        ..
    } = &payment.decision.shape
    else {
        return None;
    };
    // Around the seat's picks, what is judged is trimmed there.
    let trim = |plan: Planned| match payment.picked {
        Some(_) => Some(plan),
        None => plan.trimmed(payment.decision, made()),
    };
    let sure = Spends {
        counters,
        asked: None,
    };
    let sure = plan(payment, limit, sure, work)?.map(|plan| trim(plan.clone()).unwrap_or(plan));
    if (sure.as_ref()).is_some_and(|plan| plan.score() == Score::default()) {
        return Some(sure);
    }
    let wanted = wanted_colors(cost, sources);
    let asked = Spends {
        counters,
        asked: Some(&wanted),
    };
    let mut work = Work {
        remaining: Some(steps),
    };
    let asked = plan(payment, limit, asked, &mut work)
        .flatten()
        .and_then(trim);
    Some(sure.into_iter().chain(asked).min_by_key(Planned::score))
}

/// CR 107.3a: `taps` with the announced X; one of 0 taps nothing.
fn due_taps(entry: Option<&VisibleStackEntry>, taps: &[Things]) -> Option<Vec<Things>> {
    let x = entry.and_then(|entry| entry.x.as_ref());
    let due = taps
        .iter()
        .filter_map(|cost| cost.clone().locked(x).transpose());
    due.collect::<Result<_, _>>().ok()
}

fn ability_source(entry: &VisibleStackEntry) -> Option<&ObjectHandle> {
    entry.ability.as_ref()?.source.current.as_ref()
}

type Objects<'a> = BTreeMap<&'a String, (usize, &'a VisibleObject)>;

/// `None` when two objects share a handle.
fn objects_by_handle(view: &PermittedView) -> Option<Objects<'_>> {
    let mut objects = BTreeMap::new();
    for (index, object) in view.objects.iter().enumerate() {
        if objects.insert(&object.handle.0, (index, object)).is_some() {
            return None;
        }
    }
    Some(objects)
}

/// An offered source with its object and that object's index in the view.
type Offer<'a> = (usize, &'a VisibleObject, &'a ManaSource);

/// `None` when an offered source isn't in the view.
fn offered_sources<'a>(
    decision: &'a Decision<Viewer>,
    sources: &'a [ManaSource],
    objects: &Objects<'a>,
) -> Option<Vec<Offer<'a>>> {
    (sources.iter())
        .map(
            |offer| match decision.candidates.get(offer.candidate as usize)? {
                Candidate::Action {
                    action: Action::ActivateMana { object },
                } => {
                    let (index, object) = *objects.get(&object.0)?;
                    Some((index, object, offer))
                }
                _ => None,
            },
        )
        .collect()
}

/// The mana each activation offered to the viewer surely makes, multipliers
/// and tap triggers included, wherever that isn't just its listed output, and
/// the sources whose outputs nothing visible tells apart. Counted as the
/// advice counts it, whether or not there is advice; empty when the board
/// can't be read or can change what a later tap makes. When only power can
/// change, just the options that read it aren't counted.
pub fn surely_made(catalog: &Catalog, observation: &Observation) -> MadeMana {
    (observation.decision.as_ref())
        .map(|decision| made_for(catalog, &observation.view, decision, MAX_STEPS))
        .unwrap_or_default()
}

fn made_for(
    catalog: &Catalog,
    view: &PermittedView,
    decision: &Decision<Viewer>,
    steps: usize,
) -> MadeMana {
    let work = || Work {
        remaining: Some(steps),
    };
    MadeMana {
        reads: spent_wishes(catalog, view, decision, &mut work()).unwrap_or_default(),
        ..count_made(catalog, view, decision, &mut work()).unwrap_or_default()
    }
}

/// CR 601.2h, 603.2, 614.12: who reads the mana spent on the spell that the
/// viewer pays for: the spell's own text, and each permanent that triggers on
/// this cast or gives the entering permanent counters for it.
fn spent_wishes(
    catalog: &Catalog,
    view: &PermittedView,
    decision: &Decision<Viewer>,
    work: &mut Work,
) -> Option<Vec<SpentWish>> {
    let Shape::Pay {
        anchor: Some(PaymentAnchor::Stack { .. }),
        cost,
        ..
    } = &decision.shape
    else {
        return None;
    };
    let entry = (view.stack.last())
        .filter(|entry| !entry.cast_complete && entry.controller == view.viewer)?;
    let handle = entry.spell.as_ref()?;
    work.charge(view.objects.len())?;
    let spell = view
        .objects
        .iter()
        .find(|object| object.handle == *handle)?;
    // CR 119.4, 704.5a: no number read here is more than the cost.
    let life = &view.players.iter().find(|p| p.player == view.viewer)?.life;
    let frail = *life <= cost.total();
    let mut wishes = vec![];
    let mut add = |by: &VisibleObject, (reads, costs_life): (Vec<SpentRead>, bool)| {
        let reads = reads.into_iter().filter(|_| !(costs_life && frail));
        wishes.extend(reads.map(|read| SpentWish {
            by: by.handle.clone(),
            read,
        }));
    };
    let own_cast = |ability: &TriggeredAbility| {
        (ability.condition.event()).is_some_and(|event| {
            (event.alternatives()).any(|event| {
                matches!(event, EventPattern::Cast { spell, .. } if *spell == Pred::source())
            })
        })
    };
    let others = |effect: &StaticEffect| {
        matches!(effect, StaticEffect::EntersWithCounters { affects, .. }
            if *affects != Scope::Source)
    };
    let faces = if spell.face_down {
        vec![]
    } else {
        match object_rows(catalog, spell) {
            Some(ObjectRows::Active(face)) => vec![face],
            Some(ObjectRows::Several(faces)) => faces,
            _ => vec![],
        }
    };
    for face in faces {
        work.charge(1 + face.triggered.len() + face.static_abilities.len())?;
        let own = SpentReader::Spell;
        add(spell, spent_reads(&(&face.spell, &face.modal_spell), own));
        add(
            spell,
            spent_reads(&(&face.activated, &face.mana_abilities), own),
        );
        for ability in &face.triggered {
            if !on_cast(ability) || own_cast(ability) {
                add(spell, spent_reads(ability, own));
            }
        }
        for ability in &face.static_abilities {
            if !others(&ability.effect) {
                add(spell, spent_reads(ability, own));
            }
        }
    }
    let facts = query::in_view(view, spell);
    for holder in &view.objects {
        work.charge(1 + holder.granted_abilities.len())?;
        if holder.zone != Zone::Battlefield
            || holder.phased_out
            || !view.live_turn_order.contains(&holder.controller)
        {
            continue;
        }
        let you = holder.controller;
        let reader = if you == view.viewer {
            SpentReader::Payers
        } else {
            SpentReader::Others
        };
        let sees = |ability: &TriggeredAbility| {
            (ability.condition.event()).is_some_and(|event| {
                (event.alternatives()).any(|event| {
                    matches!(event, EventPattern::Cast { caster, spell, .. }
                        if query::player_in(caster, Some(view.viewer), PlayerView::shown(holder))
                            && query::matches_pred(&facts, you, spell) != Tri::No)
                })
            })
        };
        let rows = object_rows(catalog, holder).filter(|_| !no_mana_text(holder));
        for rows in rows.iter().flat_map(ObjectRows::possible) {
            work.charge(rows.statics.len() + rows.triggered.len())?;
            for ability in cast_triggers(&rows, Some(holder)).filter(|ability| sees(ability)) {
                add(holder, spent_reads(ability, reader));
            }
            for ability in rows
                .statics
                .iter()
                .filter(|ability| others(&ability.effect))
            {
                if let StaticEffect::EntersWithCounters {
                    affects: Scope::Matching { filter, .. },
                    ..
                } = &ability.effect
                    && query::matches_pred(&facts, you, filter) != Tri::No
                {
                    add(holder, spent_reads(ability, reader));
                }
            }
        }
        for grant in &holder.granted_abilities {
            if grant.kind == mtg_view::GrantedAbilityKind::Triggered
                && let Some(GrantedRef::Triggered(ability)) = granted_ability(catalog, grant)
                && sees(ability)
            {
                add(holder, spent_reads(ability, reader));
            }
        }
    }
    Some(wishes)
}

fn count_made(
    catalog: &Catalog,
    view: &PermittedView,
    decision: &Decision<Viewer>,
    work: &mut Work,
) -> Option<MadeMana> {
    if decision.player != view.viewer {
        return None;
    }
    let Shape::Pay {
        step: PayStep::Produce { sources, .. },
        ..
    } = &decision.shape
    else {
        return None;
    };
    work.charge(view.objects.len() + sources.len())?;
    let offers = offered_sources(decision, sources, &objects_by_handle(view)?)?;
    let taps_for_mana = ManaTaps::read(catalog, view, &offers, work)?;
    let mut counted = BTreeMap::new();
    let mut tapping = vec![];
    for (_, object, offer) in &offers {
        if offer.options.iter().all(|option| option.taps) {
            tapping.push((*object, *offer));
        }
        for (option, offered) in (0u32..).zip(&offer.options) {
            work.charge(1 + offered.outputs.len() + offered.effects.len())?;
            if !certain(offered) {
                continue;
            }
            for (output, symbols) in (0u32..).zip(&offered.outputs) {
                if symbols.is_empty() {
                    continue;
                }
                let made = taps_for_mana.made(object, symbols, true, work)?.sure;
                if made.symbols != *symbols || !made.asked.is_empty() {
                    counted.insert((offer.candidate, option, output), made);
                }
            }
        }
    }
    if !counted.is_empty() {
        let unsteady = unsteady_sources(&taps_for_mana, &offers, false, false, work)?;
        for (_, object, offer) in &offers {
            counted.retain(|(candidate, option, _), _| {
                *candidate != offer.candidate || !unsteady.contains(&(&object.handle.0, *option))
            });
        }
    }
    let alike = (taps_for_mana.alike(&tapping, work)).unwrap_or_default();
    let asks = counted.values().any(|made| !made.asked.is_empty());
    let colors_matter = asks && taps_for_mana.spent_colors_matter(work).unwrap_or(true);
    Some(MadeMana {
        counted,
        alike,
        colors_matter,
        reads: vec![],
    })
}

/// A payment offer that the pool alone doesn't pay.
struct Payment<'a> {
    catalog: &'a Catalog,
    view: &'a PermittedView,
    decision: &'a Decision<Viewer>,
    objects: &'a Objects<'a>,
    /// The source of the ability being activated.
    own: Option<&'a ObjectHandle>,
    /// The costs still due that tap permanents the seat chooses.
    taps: &'a [Things],
    picked: Option<Picked<'a>>,
}

impl Payment<'_> {
    /// CR 118.3, 601.2h: whether each of `taps` surely has enough untapped
    /// permanents left. The seat may have tapped or reserved one already.
    fn taps_left(&self, work: &mut Work) -> Option<bool> {
        let steps = self.picked.iter().flat_map(|p| p.staging.steps());
        let gone = steps.map(|step| &step.source).collect();
        let fits = |cost: &_, o: &VisibleObject| {
            o.controller == self.view.viewer && self.fits(cost, o).is_yes()
        };
        let mut left = self.left(gone, fits, work)?.into_iter();
        Some(left.all(|(left, due)| due.is_some_and(|due| left >= due as usize)))
    }

    /// For each of `taps`, how many untapped permanents that `fits` accepts
    /// neither are `gone` nor reserved, and how many it takes.
    fn left<'v>(
        &'v self,
        mut gone: BTreeSet<&'v ObjectHandle>,
        fits: impl Fn(&Things, &VisibleObject) -> bool,
        work: &mut Work,
    ) -> Option<Vec<(usize, Option<u32>)>> {
        let reserved = match &self.decision.shape {
            Shape::Pay {
                step: PayStep::Produce { tapped, .. },
                ..
            } => &tapped[..],
            // Only a spell reserves permanents, and this step doesn't name them.
            _ => self.own.map(|_| &[][..])?,
        };
        for pick in reserved {
            let candidate = self.decision.candidates.get(pick.candidate as usize)?;
            if let Candidate::Object { object } = candidate {
                gone.insert(object);
            }
        }
        work.charge(gone.len() + self.taps.len() * self.view.objects.len())?;
        let left = |cost: &Things| {
            let left = self.view.objects.iter().filter(|o| {
                !o.tapped
                    && !gone.contains(&o.handle)
                    && !(cost.excludes_source() && Some(&o.handle) == self.own)
                    && fits(cost, o)
            });
            (left.count(), cost.count())
        };
        Some(self.taps.iter().map(left).collect())
    }

    fn fits(&self, cost: &Things, object: &VisibleObject) -> Tri {
        let you = self.view.viewer;
        let fits = |filter: &Pred| {
            let object = query::in_view(self.view, object);
            query::matches_zone_pred(&object, you, &ZoneExpr::Battlefield, filter)
        };
        let Some(filter) = cost.filter() else {
            return Tri::Unknown;
        };
        if !filter.0.iter().any(Atom::shares_source_color) {
            return fits(filter);
        }
        // CR 702.78a: "that shares a color with it", of the spell being cast.
        let mut rest = filter.clone();
        rest.0.retain(|atom| !atom.shares_source_color());
        let spell = self.view.stack.last().and_then(|top| top.spell.as_ref());
        let colors = |object: &VisibleObject| Some(object.characteristics.as_ref()?.colors.clone());
        let shares = spell
            .and_then(|spell| colors(self.objects.get(&spell.0)?.1))
            .zip(colors(object))
            .map(|(spell, own)| spell.iter().any(|color| own.contains(color)));
        match (fits(&rest), shares) {
            (Tri::No, _) | (_, Some(false)) => Tri::No,
            (Tri::Yes, Some(true)) => Tri::Yes,
            _ => Tri::Unknown,
        }
    }
}

/// CR 118.3, 601.2h: whether activating `steps` surely leaves too few untapped
/// permanents for a cost still due that taps ones the seat chooses. `None`
/// when the view can't tell.
pub fn starves_taps(
    catalog: &Catalog,
    observation: &Observation,
    steps: &[mtg_view::PlannedMana],
) -> Option<bool> {
    let work = &mut Work {
        remaining: Some(MAX_STEPS),
    };
    let (view, decision) = (&observation.view, observation.decision.as_ref()?);
    let Shape::Pay {
        step: PayStep::Produce { sources, .. },
        ..
    } = &decision.shape
    else {
        return None;
    };
    work.charge(view.objects.len() + sources.len() * (1 + steps.len()))?;
    let (entry, objects) = (view.stack.last()?, objects_by_handle(view)?);
    let offers = offered_sources(decision, sources, &objects)?;
    let picked = (steps.iter())
        .map(|step| {
            let (_, object, offer) = offers.iter().find(|(_, o, _)| o.handle == step.source)?;
            Some((*object, offer.options.get(step.option as usize)?))
        })
        .collect::<Option<Vec<_>>>()?;
    let any = |effect| (picked.iter()).any(|(_, option)| option.effects.contains(&effect));
    let (counters, mut taps) = (any(ManaEffect::RemoveCounters), vec![]);
    let unplanned = [
        ManaEffect::Other,
        ManaEffect::Exile { source: true },
        ManaEffect::ReturnToHand { source: true },
    ];
    let unplanned = unplanned.into_iter().any(any);
    let limit = entry_limit(catalog, view, &objects, entry, counters, &mut taps, work)?;
    if limit == Limit::Refuse || taps.is_empty() || picked.is_empty() || unplanned {
        return None;
    }
    let taps_for_mana = ManaTaps::read(catalog, view, &offers, work)?;
    // Beyond this screen, only a permanent's own static may change what it is.
    unsteady_sources(
        &taps_for_mana,
        &offers,
        counters,
        limit == Limit::Sized,
        work,
    )?;
    let (mut gone, mut may_fit) = (BTreeSet::new(), BTreeSet::new());
    for (object, option) in picked {
        if gives_itself_up(option) || option.taps {
            gone.insert(&object.handle);
        }
    }
    for object in view.objects.iter().filter(|o| o.zone == Zone::Battlefield) {
        if taps_for_mana.held_by_departing(object, work)? || changes_itself(catalog, object) {
            may_fit.insert(&object.handle);
        }
    }
    let payment = Payment {
        catalog,
        view,
        decision,
        objects: &objects,
        own: ability_source(entry),
        taps: &due_taps(Some(entry), &taps)?,
        picked: None,
    };
    let may_fit = |cost: &_, o: &VisibleObject| {
        let own = o.controller == view.viewer;
        may_fit.contains(&o.handle) || own && payment.fits(cost, o) != Tri::No
    };
    let mut left = payment.left(gone, may_fit, work)?.into_iter();
    Some(left.any(|(left, due)| due.is_some_and(|due| left < due as usize)))
}

/// Whether a static of the permanent's own may start or stop changing it.
fn changes_itself(catalog: &Catalog, object: &VisibleObject) -> bool {
    // CR 731.2a: a proof about a merged permanent's text, or its copy's,
    // allows such a static.
    let recipe = object.token.is_some() && object.copied_oracle_id.is_none();
    let skips = object.face_down || object.merged.is_empty() && recipe && no_mana_text(object);
    !skips
        && object_rows(catalog, object).is_none_or(|rows| {
            let mut statics = rows.possible().flat_map(|rows| rows.statics);
            statics.any(|row| may_change_itself(&row.effect))
        })
}

/// The objects a spell or ability being put on the stack targets.
fn own_targets(entry: &VisibleStackEntry) -> impl Iterator<Item = &ObjectHandle> {
    entry.targets.iter().filter_map(|target| match target {
        mtg_view::VisibleStackTarget::Object { object } => object.current.as_ref(),
        _ => None,
    })
}

/// What one pass counts that the first doesn't.
#[derive(Clone, Copy)]
struct Spends<'a> {
    /// The options that remove counters from their source.
    counters: bool,
    /// The mana whose color a trigger asks for, by the colors that some cost
    /// wants.
    asked: Option<&'a BTreeSet<Color>>,
}

/// One pass over the offered sources, with what `spends` allows. None ends
/// the advice: the offer isn't proved or the work budget is spent.
/// `Some(None)` when this pass finds no plan.
fn plan(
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

    let Spends { counters, asked } = spends;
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
    for step in picked.iter().flat_map(|picked| picked.staging.steps()) {
        let (index, _) = *objects.get(&step.source.0)?;
        let offer = offered.sources.get(&step.source.0)?;
        let option = offer.options.get(step.option as usize)?;
        let effects = &option.effects;
        work.charge(1 + effects.len())?;
        // CR 118.3: more than its own tap may take what a cost still due taps.
        if !taps.is_empty() && (step.pays.is_none() || !effects.is_empty()) {
            return None;
        }
        if option.converts() {
            *converted.entry((index, Some(step.option))).or_default() += 1;
        } else {
            used[index] = true;
        }
        if effects.iter().any(ManaEffect::takes_source) {
            departed.insert(index);
        }
        counters_removed |= effects.contains(&ManaEffect::RemoveCounters);
        offered.picked.push((&step.source, step.option));
    }
    let taps_for_mana = ManaTaps::read(catalog, view, &offers, work)?;
    let mut proved = Vec::new();
    for &(index, object, offer) in &offers {
        proved.extend(source(&taps_for_mana, index, object, offer, spends, work)?);
    }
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
            !source.sacrifices && !harms && Some(source.handle) != own
        });
    }
    // CR 118.3, 107.14: another cost still due may need the same energy.
    if limit != Limit::Free {
        proved.retain(|source| source.energy.is_zero());
    }
    // CR 118.3: a source that a cost still due may tap is the seat's to use.
    work.charge(proved.len() * taps.len())?;
    let kept = |source: &Source<'_>, cost| payment.fits(cost, &view.objects[source.object_index]);
    proved.retain(|source| taps.iter().all(|cost| kept(source, cost) == Tri::No));
    // What a picked sacrifice takes is gone before a later source counts it.
    proved.retain(|source| departed.is_empty() || !source.counts_departing);
    if proved.is_empty()
        || counters && !proved.iter().any(|source| source.removes_counters)
        || asked.is_some() && !proved.iter().any(|source| source.last)
    {
        return Some(None);
    }
    // Production that taps can change is no steadier once counters move.
    let counters_move = counters || counters_removed || proved.iter().any(|source| source.steps);
    let unsteady = unsteady_sources(
        &taps_for_mana,
        &offers,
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
        tapped: used.clone(),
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
        .map(|(index, spent)| (view.objects[index].handle.clone(), spent))
        .collect();
    Some(Some(Planned {
        uses,
        activations,
        taps,
    }))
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
struct Planned {
    /// Each permanent it uses, and what that counts in the [`Score`].
    uses: Vec<(ObjectHandle, Score)>,
    activations: Vec<ActivationAdvice>,
    taps: Vec<TapPick>,
}

impl Planned {
    fn score(&self) -> Score {
        total(self.uses.iter().map(|(_, spent)| spent))
    }

    /// Only what the payment needs of it, as the preview counts that; `None`
    /// when by that count it doesn't pay.
    fn trimmed(mut self, decision: &Decision<Viewer>, made: &MadeMana) -> Option<Self> {
        let staging = Staging::new(decision, &[], &[], None, made)?;
        let steps: Vec<_> = (self.activations.iter().cloned()).map(Into::into).collect();
        let (steps, taps) = staging.least(&steps, &self.taps)?;
        let taken: BTreeSet<_> = (taps.iter())
            .filter_map(
                |tap| match decision.candidates.get(tap.candidate as usize)? {
                    Candidate::Object { object } => Some(object),
                    _ => None,
                },
            )
            .chain(steps.iter().map(|step| &step.source))
            .collect();
        let mut left = steps.clone();
        self.activations.retain(|row| {
            let step = mtg_view::PlannedMana::from(row.clone());
            let at = left.iter().position(|kept| *kept == step);
            at.map(|at| left.remove(at)).is_some()
        });
        self.uses.retain(|(object, _)| taken.contains(object));
        self.taps = taps;
        Some(self)
    }
}

/// What the payment offers.
#[derive(Default)]
struct Offers<'a> {
    sources: BTreeMap<&'a String, &'a ManaSource>,
    /// The creatures among the sources and tap payers, by view index.
    creatures: BTreeMap<usize, CreaturePayer>,
    /// The activations the seat picked.
    picked: Vec<(&'a ObjectHandle, u32)>,
}

impl Offers<'_> {
    fn activation(&self, row: PlannedMana) -> Option<ActivationAdvice> {
        let (option, output) = row.offer?;
        let offer = self.sources.get(&row.source.0)?;
        let symbols = offer
            .options
            .get(option as usize)?
            .outputs
            .get(output as usize)?;
        Some(ActivationAdvice {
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

/// How many of a plan's sources lose a counter, are sacrificed, do harm, are
/// creatures without mana of their own, are creatures with it, and are
/// neither creature nor land. The lower plan is the better one.
type Score = [usize; 6];

fn total<'a>(spent: impl Iterator<Item = &'a Score>) -> Score {
    spent.fold(Score::default(), |sum, spent| {
        std::array::from_fn(|at| sum[at] + spent[at])
    })
}

/// A plan that passed every check.
struct Found {
    score: Score,
    /// The view index of each permanent it uses, with its part of the score.
    uses: Vec<(usize, Score)>,
    plan: Vec<PlannedMana>,
    taps: Vec<TapPick>,
}

/// One plan for the whole payment from `planner`'s present state. `None`
/// inside when it finds none that pays.
fn attempt(
    planner: &mut Planner<'_>,
    payment: &Payment<'_>,
    offers: &Offers<'_>,
    work: &mut Work,
) -> Option<Option<Found>> {
    let shape = &payment.decision.shape;
    let Shape::Pay { cost, .. } = shape else {
        return None;
    };
    let debts = payment.picked.map_or(&[][..], |picked| picked.debts);
    let start = planner.save();
    let mut paid = false;
    // The mana that pays a picked source's own cost is found first; else last,
    // from what the payment leaves.
    let orders: &[bool] = if debts.is_empty() {
        &[true]
    } else {
        &[true, false]
    };
    for debts_first in orders {
        planner.restore(start.clone());
        paid = if *debts_first {
            planner.pay_debts(debts, Some(cost), work)? && planner.plan_after(cost, work)?
        } else {
            planner.plan_before(debts, cost, work)?
        } && planner.plan.len() + offers.picked.len() <= MAX_ACTIVATIONS
            && !planner.chosen.is_empty()
            && follows_picks(planner, payment, offers, work)?;
        if paid {
            break;
        }
    }
    if !paid {
        return Some(None);
    }
    work.charge(planner.plan.len() + planner.taps.len())?;
    if !planner.taps.is_empty() && shape.assign_taps(&planner.taps).is_err() {
        return Some(None);
    }
    let mut uses = vec![];
    for &chosen in &planner.chosen {
        let source = &planner.sources[chosen];
        let index = source.object_index;
        let creature = (offers.creatures.get(&index)).filter(|_| source.converts.is_none());
        let land = (planner.view.objects[index].characteristics.as_ref())
            .is_some_and(|c| c.has_type(CardKind::Land));
        let spent = [
            source.removes_counters,
            source.sacrifices,
            source.harm,
            creature == Some(&CreaturePayer::Other),
            creature == Some(&CreaturePayer::Own),
            creature.is_none() && !land,
        ];
        uses.push((index, spent.map(usize::from)));
    }
    Some(Some(Found {
        score: total(uses.iter().map(|(_, spent)| spent)),
        uses,
        plan: planner.plan.clone(),
        taps: planner.taps.clone(),
    }))
}

/// Whether the planner's activations and taps pay after what the seat picked.
fn follows_picks(
    planner: &Planner<'_>,
    payment: &Payment<'_>,
    offers: &Offers<'_>,
    work: &mut Work,
) -> Option<bool> {
    let Some(Picked { staging, .. }) = payment.picked else {
        return Some(true);
    };
    let count = planner.plan.len() + offers.picked.len();
    work.charge(count * count)?;
    let steps = (planner.plan.iter())
        .map(|row| Some(offers.activation(row.clone())?.into()))
        .collect::<Option<Vec<_>>>()?;
    staging.covers(&steps, &planner.taps)
}

impl Planner<'_> {
    /// Plans `cost` after the activations already planned, which stay first.
    fn plan_after(&mut self, cost: &ManaCost, work: &mut Work) -> Option<bool> {
        let mut plan = std::mem::take(&mut self.plan);
        let mut flows = std::mem::take(&mut self.flows);
        let rest = self.plan_parts(cost, work)?;
        plan.append(&mut self.plan);
        flows.append(&mut self.flows);
        let pool = self.pool.clone();
        let paid = match &rest {
            Some(cost) => {
                self.plan_cost(cost, work)? && self.count_before_departures(&pool, cost, work)?
            }
            None => false,
        };
        let keeps_counts = !flows.iter().any(|flow| flow.sacrifices)
            || !(flows.iter().chain(&self.flows)).any(|flow| flow.counts_departing);
        plan.append(&mut self.plan);
        flows.append(&mut self.flows);
        (self.plan, self.flows) = (plan, flows);
        Some(paid && keeps_counts)
    }

    /// CR 107.4h: pays the parts of `cost` that only some mana pays, from what
    /// floats and then from sources, those whose mana the rest needs least
    /// first; one with a cost of its own comes last (first with
    /// `filters_first`), and only in the careful passes. What is left to plan;
    /// none when a part stays unpaid.
    fn plan_parts(&mut self, cost: &ManaCost, work: &mut Work) -> Option<Option<ManaCost>> {
        let mut rest = cost.clone();
        if rest.parts.is_empty() {
            return Some(Some(rest));
        }
        let mut funds: Vec<_> = self.floating.iter().map(|(_, fund)| fund.clone()).collect();
        for (_, at, amount) in pay_parts(&mut rest, &mut funds) {
            let (scoped, fund) = &self.floating[at];
            let pool = if *scoped {
                &mut self.scoped_mana
            } else {
                &mut self.pool
            };
            let left = pool.get_mut(&fund.color).filter(|left| **left >= amount);
            let Some(left) = left else {
                // A picked source's own cost took it.
                return Some(None);
            };
            left.subtract(&amount);
        }
        let mut skipped = vec![false; self.sources.len()];
        while let Some(part) = rest.parts.first() {
            work.charge(self.sources.len())?;
            let test = CostPart::Only(part.by);
            let most = &part.amount;
            // What a source gives this part and, of the rest, a colored symbol.
            let gives = |source: &Source<'_>| {
                let (mut open, mut symbols) = (most.clone(), rest.colored.clone());
                let mut given = Quantity::zero();
                for mut fund in source.funds() {
                    if test.admits(fund.color, fund.from) {
                        let taken = fund.amount.clone().min(open.clone());
                        open.subtract(&taken);
                        fund.amount.subtract(&taken);
                        given.add(&taken);
                    }
                    while !fund.amount.is_zero()
                        && let Some(at) = symbols.iter().position(|c| *c == fund.color)
                    {
                        symbols.swap_remove(at);
                        fund.amount.subtract(&Quantity::from_u64(1));
                        given.add(&Quantity::from_u64(1));
                    }
                }
                given
            };
            let chosen = (self.sources.iter().enumerate())
                .filter(|(index, source)| {
                    self.open(source)
                        && self.can_use(source)
                        && !skipped[*index]
                        && source.converts.is_none()
                        && source.payer.is_none()
                        && (source.cost.is_none() || self.careful)
                        && source.tap_other.is_none()
                        && source.energy <= self.energy
                        && source
                            .funds()
                            .iter()
                            .any(|fund| test.admits(fund.color, fund.from))
                })
                .min_by_key(|(index, source)| {
                    let needed = source.colors.iter().any(|c| rest.colored.contains(c));
                    (
                        (source.removes_counters, source.sacrifices, source.harm),
                        (
                            source.creature.is_some(),
                            source.creature == Some(CreaturePayer::Other),
                        ),
                        source.cost.is_some() != self.filters_first,
                        source.cost.as_ref().map(|_| Reverse(gives(source))),
                        (needed, source.flex),
                        *index,
                    )
                })
                .map(|(index, _)| index);
            let Some(chosen) = chosen else {
                return Some(None);
            };
            work.charge(self.used.len() + self.sources[chosen].own.len())?;
            let mut paid = None;
            if let Some(own) = self.sources[chosen].cost.clone() {
                work.charge(self.tapped.len() + self.departed.len())?;
                let saved = self.save();
                self.used[self.sources[chosen].object_index] = true;
                let spent = self.pay_nested(&own, &Kept::default(), work)?;
                let Some(spent) = spent.filter(|_| self.can_use(&self.sources[chosen])) else {
                    self.restore(saved);
                    skipped[chosen] = true;
                    continue;
                };
                paid = Some((own, spent));
            }
            let source = &self.sources[chosen];
            let mut funds = source.funds();
            pay_parts(&mut rest, &mut funds);
            let mut left = BTreeMap::<Color, Quantity>::new();
            for fund in funds.into_iter().filter(|fund| !fund.amount.is_zero()) {
                left.entry(fund.color).or_default().add(&fund.amount);
            }
            self.energy.subtract(&source.energy);
            self.used[source.object_index] = true;
            self.tapped[source.object_index] |= source.taps;
            if source.sacrifices {
                self.departed.insert(source.object_index);
            }
            self.counters_removed |= source.removes_counters;
            let pool = if source.scoped {
                &mut self.scoped_mana
            } else {
                &mut self.pool
            };
            add_mana(pool, &left);
            self.chosen.push(chosen);
            self.flows.push(Flow {
                paid,
                made: if source.scoped { BTreeMap::new() } else { left },
                colors: source.colors.clone(),
                movable: false,
                sacrifices: source.sacrifices,
                counts_departing: source.counts_departing,
            });
            self.plan.push(PlannedMana {
                source: source.handle.clone(),
                ability: source.ability.clone(),
                offer: source.offer,
                tap_other: None,
                color: None,
                bundle: None,
                hybrid: source.hybrid.clone(),
            });
        }
        Some(Some(rest))
    }

    /// Pays the own costs of picked sources, the newest first, each with what
    /// is made for it. When the `outer` cost is still to pay, also with what
    /// the ones before it make, less what the rest needs.
    fn pay_debts(
        &mut self,
        debts: &[Debt],
        outer: Option<&ManaCost>,
        work: &mut Work,
    ) -> Option<bool> {
        self.holds = false;
        let mut kept = vec![Kept::default(); debts.len()];
        if let Some(cost) = outer.filter(|_| !debts.is_empty()) {
            work.charge(debts.len())?;
            let none = BTreeMap::new();
            // Restricted mana pays only the outer cost.
            let steps = debts.iter().map(|debt| {
                let made = if debt.restricted { &none } else { &debt.made };
                (Some(&debt.cost), made)
            });
            let restricted = debts.iter().filter(|debt| debt.restricted);
            let scoped = [&self.scoped_mana].into_iter();
            kept = kept_for(steps, cost, scoped.chain(restricted.map(|debt| &debt.made)));
        }
        for (debt, kept) in debts.iter().zip(&kept) {
            if self.pay_nested(&debt.cost, kept, work)?.is_none() {
                return Some(false);
            }
            if outer.is_some() {
                self.credit(debt);
            }
        }
        Some(true)
    }

    fn credit(&mut self, debt: &Debt) {
        let pool = if debt.restricted {
            &mut self.scoped_mana
        } else {
            &mut self.pool
        };
        add_mana(pool, &debt.made);
    }

    /// Plans `cost` with the mana that `debts` will make, then pays their own
    /// costs with other mana, whose activations come first.
    fn plan_before(&mut self, debts: &[Debt], cost: &ManaCost, work: &mut Work) -> Option<bool> {
        debts.iter().for_each(|debt| self.credit(debt));
        if !self.plan_after(cost, work)? {
            return Some(false);
        }
        let mut whole = self.pool.clone();
        add_mana(&mut whole, &self.scoped_mana);
        let Some(mut spent) = spend(cost, &whole) else {
            return Some(false);
        };
        for (color, scoped) in &self.scoped_mana {
            if let Some(spent) = spent.get_mut(color) {
                spent.subtract(&scoped.clone().min(spent.clone()));
            }
        }
        let unmade = (debts.iter()).filter(|debt| !debt.restricted);
        for taken in [&spent].into_iter().chain(unmade.map(|debt| &debt.made)) {
            for (color, amount) in taken {
                if let Some(mana) = self.pool.get_mut(color) {
                    let amount = amount.clone().min(mana.clone());
                    mana.subtract(&amount);
                }
            }
        }
        let outer = self.plan.len();
        if !self.pay_debts(debts, None, work)? {
            return Some(false);
        }
        let mut flows = self.flows.iter();
        let counts = flows.any(|flow| flow.counts_departing);
        let leaves = self.flows[outer..].iter().any(|flow| flow.sacrifices);
        self.plan.rotate_left(outer);
        self.flows.rotate_left(outer);
        Some(!(counts && leaves))
    }
}

/// The best plan among `first` and others that leave creatures out. One pass
/// of the planner never drops a source it picked, so whole plans are compared.
/// With no plan that the viewer's life covers, the source that costs the most
/// life is left out until one is. The others are then tried again without the
/// options that cost life, and there may be no plan.
/// Every other plan shares one more allowance of work; when that runs out,
/// the best so far stands. A wide board uses it all up, so each pass first
/// makes one plan that takes sources by creature class. That plan has its own
/// allowance and is only compared at the end: the search goes on from its best
/// plan, and from this one it can end at a worse plan.
fn spare(
    planner: &mut Planner<'_>,
    payment: &Payment<'_>,
    offers: &Offers<'_>,
    start: &Saved,
    first: Option<Found>,
) -> Option<Found> {
    let mut best = first;
    let mut by_class = None::<Found>;
    // A source that gives more than one mana may stand for two others.
    let several = planner.sources.iter().any(Source::makes_several);
    let size = |found: &Found| if several { found.plan.len() } else { 0 };
    let rank = |found: &Found| (found.score, size(found));
    if (best.as_ref()).is_some_and(|best| best.score == Score::default() && size(best) < 2) {
        return best;
    }
    let mut work = Work {
        remaining: Some(MAX_STEPS),
    };
    planner.careful = true;
    let mut class_work = Work {
        remaining: Some(MAX_STEPS),
    };
    let without = |planner: &mut Planner<'_>, out: &BTreeSet<usize>, work: &mut Work| {
        work.charge(planner.used.len() + out.len())?;
        planner.restore(start.clone());
        for &index in out {
            planner.used[index] = true;
        }
        let Some(found) = attempt(planner, payment, offers, work)? else {
            planner.chosen.clear();
            return Some(None);
        };
        Some(life_covers(payment, offers, &found.plan)?.then_some(found))
    };
    // The source that costs the most life in the plan just made, if any does.
    // An amount that isn't fixed is the most.
    let dearest = |planner: &Planner<'_>| {
        let costs = planner.chosen.iter().filter_map(|&chosen| {
            let source = &planner.sources[chosen];
            let cost = life_cost(offers, source.handle, source.offer?.0);
            (cost != Some(Quantity::zero())).then_some((source.object_index, cost))
        });
        costs
            .min_by_key(|(index, cost)| (cost.is_some(), Reverse(cost.clone()), *index))
            .map(|(index, _)| index)
    };
    let creatures = &offers.creatures;
    let other = |index: &usize| creatures[index] == CreaturePayer::Other;
    let mut outs = vec![
        creatures.keys().copied().collect::<BTreeSet<_>>(),
        creatures.keys().copied().filter(other).collect(),
        BTreeSet::new(),
    ];
    outs.dedup();
    let mut left_out = BTreeSet::new();
    let passes: &[bool] = if best.is_some() {
        &[true]
    } else {
        &[true, false]
    };
    'search: for &life in passes {
        if !life {
            let free = |source: &Source<'_>| {
                (source.offer).is_none_or(|(option, _)| {
                    life_cost(offers, source.handle, option).is_some_and(|cost| cost.is_zero())
                })
            };
            // This moves the indexes in `chosen`, so `start` must hold none.
            planner.sources.retain(free);
        }
        if !creatures.is_empty() {
            planner.by_class = true;
            let found = without(planner, &BTreeSet::new(), &mut class_work);
            planner.by_class = false;
            by_class = (by_class.into_iter().chain(found.flatten())).min_by_key(rank);
        }
        for out in &outs {
            let Some(found) = without(planner, out, &mut work) else {
                break 'search;
            };
            let better = |found: &Found| best.as_ref().is_none_or(|best| rank(found) < rank(best));
            if let Some(found) = found.filter(better) {
                (best, left_out) = (Some(found), out.clone());
            }
        }
        let mut out = BTreeSet::new();
        while life
            && best.is_none()
            && let Some(index) = dearest(planner)
        {
            out.insert(index);
            let Some(found) = without(planner, &out, &mut work) else {
                break;
            };
            (best, left_out) = (found, out.clone());
        }
        let mut tried = BTreeSet::new();
        while let Some((least, next)) = best.as_ref().and_then(|best| {
            let next = (best.uses.iter().map(|(index, _)| *index))
                .filter(|index| creatures.contains_key(index) && !tried.contains(index))
                .min_by_key(|index| (!other(index), *index))?;
            Some((rank(best), next))
        }) {
            tried.insert(next);
            let mut out = left_out.clone();
            out.insert(next);
            let Some(found) = without(planner, &out, &mut work) else {
                break 'search;
            };
            if let Some(found) = found.filter(|found| rank(found) <= least) {
                (best, left_out) = (Some(found), out);
            }
        }
    }
    let mut best = (best.into_iter().chain(by_class)).min_by_key(rank);
    // The planner takes one source at a time, so it can come to one that costs
    // more than mana, or to none, though others pay together.
    let costly = |found: &Found| found.score[..3].iter().any(|count| *count > 0);
    if best.as_ref().is_none_or(costly) {
        let shunned: [fn(&Source<'_>) -> bool; 2] =
            [|s| s.costly(), |s| s.sacrifices || s.removes_counters];
        // What a filter land needs may be what pays a part by itself.
        let shape = &payment.decision.shape;
        let in_parts = matches!(shape, Shape::Pay { cost, .. } if !cost.parts.is_empty());
        let orders: &[bool] = if in_parts { &[false, true] } else { &[false] };
        let passes = shunned
            .into_iter()
            .flat_map(|shuns| orders.iter().map(move |first| (shuns, *first)));
        for (shuns, filters_first) in passes {
            (planner.shuns, planner.filters_first) = (shuns, filters_first);
            // One that runs out of work says nothing about the next.
            let mut work = Work {
                remaining: Some(MAX_STEPS),
            };
            let found = without(planner, &BTreeSet::new(), &mut work);
            best = (best.into_iter().chain(found.flatten())).min_by_key(rank);
        }
    }
    best
}

/// CR 605.3a: `found`, or a plan that pays through sources with a cost of
/// their own, when `found` leaves such a source nothing to pay it with and the
/// other leaves more mana. It gives up nothing else that `found` keeps.
fn feed_filters(
    planner: &mut Planner<'_>,
    payment: &Payment<'_>,
    offers: &Offers<'_>,
    start: &Saved,
    found: Found,
) -> Found {
    // The mana that what `found` leaves can still make, and whether a source
    // stays that it can't pay for.
    let left = |planner: &Planner<'_>, found: &Found| {
        let mut used = start.used.clone();
        for (index, _) in &found.uses {
            used[*index] = true;
        }
        let mut made = BTreeMap::<usize, (Quantity, Quantity)>::new();
        for source in &planner.sources {
            let Makes::Fixed { symbols } = &source.makes else {
                continue;
            };
            if used[source.object_index]
                || source.scoped
                || source.sacrifices
                || source.removes_counters
                || source.converts.is_some()
            {
                continue;
            }
            let own = (source.cost.as_ref()).map_or_else(Quantity::zero, ManaCost::total);
            let row = (own, Quantity::from(symbols.len() as i64));
            let best = made.entry(source.object_index).or_insert(row.clone());
            if (&row.0, Reverse(&row.1)) < (&best.0, Reverse(&best.1)) {
                *best = row;
            }
        }
        let mut made: Vec<_> = made.into_values().collect();
        made.sort_unstable();
        let mut sum = Quantity::zero();
        for (own, output) in made {
            if own > sum {
                return (sum, true);
            }
            sum.subtract(&own);
            sum.add(&output);
        }
        (sum, false)
    };
    let (kept, stranded) = left(planner, &found);
    if !stranded {
        return found;
    }
    planner.shuns = |_| false;
    planner.filters_first = false;
    (planner.careful, planner.by_class, planner.feeds) = (true, true, true);
    planner.restore(start.clone());
    let mut work = Work {
        remaining: Some(MAX_STEPS),
    };
    let fed = attempt(planner, payment, offers, &mut work).flatten();
    let better = |fed: &Found| {
        fed.score[..5] <= found.score[..5]
            && left(planner, fed).0 > kept
            && life_covers(payment, offers, &fed.plan) == Some(true)
    };
    fed.filter(better).unwrap_or(found)
}

/// The life and damage that one offered option of `source` costs. `None`
/// when that amount isn't fixed.
fn life_cost(offers: &Offers<'_>, source: &ObjectHandle, option: u32) -> Option<Quantity> {
    let mut cost = Quantity::zero();
    for effect in &offers
        .sources
        .get(&source.0)?
        .options
        .get(option as usize)?
        .effects
    {
        if let ManaEffect::Damage { amount } | ManaEffect::Life { amount } = effect {
            cost.add(amount.as_ref()?);
        }
    }
    Some(cost)
}

/// Whether the viewer's life covers all the life and damage that `plan` and
/// the payment itself cost, so that no order of them stops short (CR 119.4).
/// The seat chose the payment's own life, so that may be all of it; a source
/// that costs any must leave some (CR 704.5a), also after the damage that
/// earlier taps have coming.
fn life_covers(payment: &Payment<'_>, offers: &Offers<'_>, plan: &[PlannedMana]) -> Option<bool> {
    let Shape::Pay {
        life, damage_due, ..
    } = &payment.decision.shape
    else {
        return None;
    };
    let mut due = life.clone().unwrap_or_default();
    // What the seat's own picks cost is its choice, as the payment's life is.
    let mut known = true;
    for (source, option) in &offers.picked {
        match life_cost(offers, source, *option) {
            Some(cost) => due.add(&cost),
            None => known = false,
        }
    }
    let mut sources = Quantity::zero();
    for row in plan {
        let Some(cost) = life_cost(offers, &row.source, row.offer?.0) else {
            return Some(false);
        };
        sources.add(&cost);
    }
    due.add(&sources);
    let view = payment.view;
    let you = (view.players.iter()).find(|player| player.player == view.viewer)?;
    if sources.is_zero() {
        return Some(due.is_zero() || you.life >= due);
    }
    match damage_due {
        None => {}
        Some(ManaEffect::Damage {
            amount: Some(amount),
        }) => due.add(amount),
        Some(_) => known = false,
    }
    Some(known && you.life > due)
}

/// Which sources a plan may use while other terms of the same cost are
/// still to pay. CR 601.2g-h: the mana window comes before them, so a plan
/// must leave each one payable. The strictest answer wins.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Limit {
    /// No mana source can spend what the other terms need.
    Free,
    /// As `Free`; a picked source may have spent the player's counters.
    Counters,
    /// Only sources that keep every permanent, and never the source of the
    /// ability being activated: no life total or counter changes what is owed.
    Permanents,
    /// As `Permanents`, and only sources that keep every life total. The last pass may still take
    /// counters from one: `cost_limit` then refuses every other term that
    /// could need them.
    Plain,
    /// As `Permanents`, and what is owed is chosen by its power or toughness,
    /// which nothing that reads what is tapped, or a life total, may change.
    Sized,
    /// No plan: the seat pays by hand.
    Refuse,
}

/// The strictest limit among cost terms still to pay, for a pass that may
/// remove `counters` from its sources. Those that tap chosen permanents join
/// `taps`; beside a {T}, each means another permanent than the source.
fn cost_limit<'t, A: 't>(
    terms: impl IntoIterator<Item = &'t CostTerm<A>>,
    counters: bool,
    taps: &mut Vec<Things>,
    work: &mut Work,
) -> Option<Limit> {
    let chosen = |filter: &Pred| match taps_keep(filter) {
        _ if tap_stable(filter, true) => Limit::Permanents,
        _ if tap_stable(filter, counters) => Limit::Plain,
        Some(reads_pt) if !counters => {
            if reads_pt {
                Limit::Sized
            } else {
                Limit::Plain
            }
        }
        _ => Limit::Refuse,
    };
    let mut limit = Limit::Free;
    let (before, mut taps_source) = (taps.len(), false);
    for term in terms {
        work.charge(1)?;
        taps_source |= matches!(term, CostTerm::Tap);
        limit = limit.max(match term {
            CostTerm::Player { .. } => Limit::Counters,
            CostTerm::Tap => Limit::Permanents,
            CostTerm::Life(_)
            | CostTerm::Counters { on: On::The(_), .. }
            | CostTerm::Top { .. }
            | CostTerm::Loyalty { .. }
            | CostTerm::RevealChoice { .. } => Limit::Plain,
            // The one counter that pays it might be the one a source removes.
            CostTerm::Counters { put: false, .. } if counters => Limit::Refuse,
            CostTerm::Counters {
                on: On::One(filter),
                ..
            } => chosen(filter),
            CostTerm::The { act, .. } => match act {
                Act::Discard | Act::Reveal => Limit::Free,
                Act::Sacrifice => Limit::Permanents,
                // A source that is tapped for mana can then pay its {Q}.
                _ => Limit::Plain,
            },
            // CR 601.2h: "all" takes what is left, so no source is needed.
            CostTerm::Things(cost) if cost.takes_all() => Limit::Free,
            CostTerm::Things(cost) => {
                if cost.act == Act::Tap {
                    // CR 702.122a: total power may move as sources tap.
                    if cost.together.is_some() {
                        return Some(Limit::Refuse);
                    }
                    taps.push(cost.clone());
                }
                let from = |part: &mtg_contracts::kir::Part| match part.zone {
                    CostCardZone::Graveyard | CostCardZone::Hand => Limit::Free,
                    CostCardZone::Battlefield | CostCardZone::BattlefieldOrGraveyard => {
                        chosen(&part.filter)
                    }
                };
                cost.any_of.iter().map(from).max().unwrap_or(Limit::Refuse)
            }
        });
    }
    for cost in &mut taps[before..] {
        cost.any_of
            .iter_mut()
            .for_each(|part| part.another |= taps_source);
    }
    Some(limit)
}

/// What the stack entry a payment belongs to still has to pay.
fn entry_limit(
    catalog: &Catalog,
    view: &PermittedView,
    objects: &BTreeMap<&String, (usize, &VisibleObject)>,
    entry: &VisibleStackEntry,
    counters: bool,
    taps: &mut Vec<Things>,
    work: &mut Work,
) -> Option<Limit> {
    let incomplete = |spell: bool| {
        view.stack
            .iter()
            .filter(|row| !row.cast_complete && (!spell || row.spell.is_some()))
            .count()
    };
    if entry.cast_complete {
        return (incomplete(false) == 0).then_some(Limit::Free);
    }
    if entry.controller != view.viewer || entry.triggered.is_some() {
        return None;
    }
    if let Some(ability) = &entry.ability {
        return (incomplete(false) == 1)
            .then(|| activation_limit(catalog, objects, ability, counters, taps, work))?;
    }
    if incomplete(true) != 1 {
        return None;
    }
    let (_, spell) = *objects.get(&entry.spell.as_ref()?.0)?;
    if spell.zone != Zone::Stack || spell.controller != view.viewer || spell.token.is_some() {
        return None;
    }
    // CR 107.4e-f: the payment's cost and life already hold what each
    // announced hybrid symbol asks for.
    cost_limit(entry.terms.as_deref()?, counters, taps, work)
}

/// CR 602.2b: a printed ability with no mode left to read; any
/// other activation needs manual control.
fn activation_limit(
    catalog: &Catalog,
    objects: &BTreeMap<&String, (usize, &VisibleObject)>,
    ability: &VisibleAbility,
    counters: bool,
    taps: &mut Vec<Things>,
    work: &mut Work,
) -> Option<Limit> {
    let index = ability.ability.printed_index()?;
    let (_, source) = *objects.get(&ability.source.current.as_ref()?.0)?;
    // CR 607.2a, 707.9a: a borrowed or copy-gained ability is printed on the
    // card the item names; one with two faces leaves the face unsaid.
    // CR 111.10: a predefined token's own ability is its row's.
    let abilities = if ability.oracle_id == source.values_oracle_id() {
        object_rows(catalog, source)?.activated()?
    } else {
        &catalog
            .definition_by_oracle_id(&ability.oracle_id)
            .filter(|card| card.back_face.is_none())?
            .activated
    };
    let activated = abilities.get(index as usize)?;
    work.charge(1)?;
    if activated.modal.is_some() {
        return None;
    }
    cost_limit(&activated.cost().terms, counters, taps, work)
}

/// CR 605.3a: each output of the source's offered options that the plan
/// may name: a fixed production whose cost is mana at most. None when the
/// source itself is unproved. Only eligible restricted mana can fund this
/// purchase. Chosen objects and unknown effects need the seat. An option
/// that removes counters from the source is named only where `spends` allows.
fn source<'a>(
    taps_for_mana: &ManaTaps<'a>,
    object_index: usize,
    object: &'a VisibleObject,
    offer: &ManaSource,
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
                        | CostTerm::Counters { on: On::One(_), .. }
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
    'options: for (option, offered) in (0u32..).zip(&offer.options) {
        work.charge(1 + offered.outputs.len() + offered.effects.len())?;
        // CR 106.6: a rider need not forbid spending on this purchase.
        if offered.restricted && !offered.eligible {
            continue;
        }
        let stable_after_departure = !departure.contains(&option);
        let stable_after_counters = stable_after_departure && !counters_moved.contains(&option);
        let counts_departing = counts_departing && stable_after_departure || held;
        let mut sacrifices = false;
        let mut removes_counters = false;
        if offered.then == ManaSteps::Unknown || offered.left == Some(0) {
            continue;
        }
        let converts = offered.converts();
        // CR 605.3a: what else gives up neither its source nor its untapped
        // state is the player's to repeat.
        if !offered.taps && !converts && offered.effects.iter().all(costs_no_object) {
            continue;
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
                ManaEffect::RemoveCounters if spends.counters => removes_counters = true,
                ManaEffect::Sacrifice { source: false }
                | ManaEffect::Exile { .. }
                | ManaEffect::ReturnToHand { .. }
                | ManaEffect::Discard
                | ManaEffect::TapOther
                | ManaEffect::RemoveCounters
                | ManaEffect::Other => continue 'options,
            }
        }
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
            let Made { sure, waits, asks } = if offered.taps {
                taps_for_mana.made(object, symbols, certain, work)?
            } else {
                Made::plain(symbols)
            };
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
                    creature: offer.creature,
                    taps: offered.taps,
                    sacrifices,
                    scoped: offered.restricted,
                    payer: None,
                    stable_after_departure,
                    counts_departing,
                    removes_counters,
                    stable_after_counters,
                    tap_other: None,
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

/// CR 106.12a-b, 605.4a: what the battlefield does when the viewer taps a
/// permanent for mana, besides that permanent's own ability.
struct ManaTaps<'a> {
    catalog: &'a Catalog,
    view: &'a PermittedView,
    /// The objects some offered option sacrifices.
    departing: Vec<&'a VisibleObject>,
    triggers: Vec<TapTrigger<'a>>,
    /// The viewer's multipliers that surely last the payment.
    factors: Vec<usize>,
    /// Some permanent's text replaces the mana that a tap makes.
    replaced: bool,
    /// What the text of permanents does as a spell is cast.
    casts: Vec<&'a TriggeredAbility>,
    loss: OnceCell<PossibleAbilityLoss<'a>>,
}

/// Offered options, each by its source's handle and its index there.
type Options<'a> = BTreeSet<(&'a String, u32)>;

/// Whether `option`, which doesn't say which ability it is, may be `ability`
/// by the mana it lists.
fn may_be(option: &ManaOption, ability: &ManaAbility) -> bool {
    let outputs = &option.outputs;
    outputs.is_empty()
        || match ability.production.symbols() {
            Some(symbols) => outputs.iter().all(|output| output == symbols),
            None => {
                let mut listed = BTreeSet::<Color>::new();
                for output in ability.production.outputs() {
                    let Some(colors) = output.colors.listed() else {
                        return true;
                    };
                    listed.extend(colors);
                }
                outputs.iter().flatten().all(|color| listed.contains(color))
            }
        }
}

fn gives_itself_up(option: &ManaOption) -> bool {
    option.effects.iter().any(ManaEffect::takes_source)
}

/// Whether this effect is neither the source's departure nor counters or energy
/// that run out.
fn costs_no_object(effect: &ManaEffect) -> bool {
    !effect.takes_source()
        && !matches!(
            effect,
            ManaEffect::RemoveCounters | ManaEffect::Energy { .. }
        )
}

/// Whether `option` surely taps its source, which stays, for mana anything
/// may spend.
fn certain(option: &ManaOption) -> bool {
    option.taps && !option.restricted && !gives_itself_up(option)
}

struct TapTrigger<'a> {
    holder: &'a VisibleObject,
    ability: &'a TriggeredAbility,
    /// The holder has one active face.
    one_text: bool,
}

impl<'a> ManaTaps<'a> {
    /// `None` when a permanent's text can't be read.
    fn read(
        catalog: &'a Catalog,
        view: &'a PermittedView,
        offers: &[Offer<'a>],
        work: &mut Work,
    ) -> Option<Self> {
        let departing = (offers.iter())
            .filter(|(_, _, offer)| offer.options.iter().any(gives_itself_up))
            .map(|(_, object, _)| *object)
            .collect();
        let mut taps = Self {
            catalog,
            view,
            departing,
            triggers: vec![],
            factors: vec![],
            replaced: false,
            casts: vec![],
            loss: OnceCell::new(),
        };
        for holder in &view.objects {
            work.charge(1)?;
            if holder.zone != Zone::Battlefield
                || holder.phased_out
                || !view.live_turn_order.contains(&holder.controller)
            {
                continue;
            }
            let rows = if no_mana_text(holder) {
                None
            } else {
                Some(object_rows(catalog, holder)?)
            };
            let one_text = rows.as_ref().is_some_and(|rows| rows.mana().is_some());
            for rows in rows.iter().flat_map(|rows| rows.possible()) {
                taps.casts.extend(cast_triggers(&rows, Some(holder)));
                for ability in rows.statics {
                    work.charge(1)?;
                    taps.replaced |= replaces_mana(&ability.effect)
                        && functions_in(ability.functioning_zone, &holder.zone);
                    if let Some(factor) = mana_factor(&ability.effect)
                        && functions_in(ability.functioning_zone, &holder.zone)
                        && holder.controller == view.viewer
                        && one_text
                        && taps.lasts(holder, work)?
                    {
                        taps.factors.extend(factor.to_usize());
                    }
                }
                for ability in rows.triggered {
                    work.charge(1)?;
                    if functions_in(ability.functioning_zone, &holder.zone)
                        && triggers_on_mana_tap(ability, |steps| work.charge(steps))?
                    {
                        taps.triggers.push(TapTrigger {
                            holder,
                            ability,
                            one_text,
                        });
                    }
                }
            }
            for grant in &holder.granted_abilities {
                work.charge(1)?;
                if grant.mana_tap_trigger {
                    let GrantedRef::Triggered(ability) = granted_ability(catalog, grant)? else {
                        return None;
                    };
                    taps.triggers.push(TapTrigger {
                        holder,
                        ability,
                        one_text,
                    });
                }
            }
        }
        Some(taps)
    }

    /// Which of these offers, whose sources always tap, have outputs that
    /// nothing visible tells apart but by the symbols they can pay.
    fn alike(
        &self,
        offers: &[(&VisibleObject, &ManaSource)],
        work: &mut Work,
    ) -> Option<BTreeSet<u32>> {
        let mut alike = BTreeSet::new();
        if self.replaced {
            return Some(alike);
        }
        'offers: for (object, offer) in offers {
            let outputs = || offer.options.iter().flat_map(|option| &option.outputs);
            let count = outputs().count();
            work.charge(1 + count)?;
            if count < 2 {
                continue;
            }
            let types = outputs().flatten().copied().collect();
            for trigger in &self.triggers {
                if trigger.matches(self.view, object, &types, work)? != Tri::No {
                    continue 'offers;
                }
            }
            alike.insert(offer.candidate);
        }
        if !alike.is_empty() && self.spent_colors_matter(work)? {
            alike.clear();
        }
        Some(alike)
    }

    /// CR 601.2h, 702.44a: whether the colors spent may matter to the spell
    /// being cast, by its own text, that of a card it enters as a copy of, or
    /// an ability that triggers as it is cast. `None` when a text can't be
    /// read.
    fn spent_colors_matter(&self, work: &mut Work) -> Option<bool> {
        let Self { catalog, view, .. } = self;
        let top = view.stack.last().filter(|entry| !entry.cast_complete);
        let Some(spell) = top.and_then(|entry| entry.spell.as_ref()) else {
            return Some(false);
        };
        work.charge(view.objects.len())?;
        let spell = view.objects.iter().find(|object| object.handle == *spell)?;
        if spell.face_down {
            return None;
        }
        let card = catalog.definition_by_oracle_id(spell.values_oracle_id())?;
        let copies = |effect: &StaticEffect| matches!(effect, StaticEffect::EnterAsCopy { .. });
        if definition_faces(std::slice::from_ref(card))
            .any(|face| face.static_abilities.iter().any(|row| copies(&row.effect)))
            || spent_mana_matters(card)
        {
            return Some(true);
        }
        let mut casts = self.casts.clone();
        for rows in emblem_rows(catalog, view, work)? {
            casts.extend(cast_triggers(&rows, None));
        }
        for object in &view.objects {
            work.charge(1 + object.granted_abilities.len())?;
            if !relevant_zone(&object.zone)
                || object.phased_out
                || !view.live_turn_order.contains(&object.controller)
            {
                continue;
            }
            // The text of permanents is read already.
            if object.zone != Zone::Battlefield && !no_mana_text(object) {
                for rows in object_rows(catalog, object)?.possible() {
                    work.charge(rows.statics.len() + rows.triggered.len())?;
                    casts.extend(cast_triggers(&rows, Some(object)));
                }
            }
            for grant in &object.granted_abilities {
                if grant.kind == mtg_view::GrantedAbilityKind::Triggered {
                    let GrantedRef::Triggered(ability) = granted_ability(catalog, grant)? else {
                        return None;
                    };
                    casts.extend(on_cast(ability).then_some(ability));
                }
            }
        }
        work.charge(casts.len())?;
        Some(casts.into_iter().any(spent_mana_matters))
    }

    /// Each offered source and whether an option sacrifices it.
    fn leaving(&self, offers: &[Offer<'a>]) -> BTreeMap<&'a String, bool> {
        (offers.iter())
            .map(|(_, object, _)| {
                let leaves = (self.departing.iter()).any(|o| o.handle == object.handle);
                (&object.handle.0, leaves)
            })
            .collect()
    }

    /// The offered options whose mana, or index among the source's options, may
    /// follow power or toughness. CR 106.7: one that adds what lands could
    /// produce does once some land's ability does.
    fn power_readers(&self, offers: &[Offer<'a>], work: &mut Work) -> Option<Options<'a>> {
        let Self { catalog, view, .. } = self;
        let mut readers = BTreeSet::new();
        for (_, object, offer) in offers {
            work.charge(1 + object.granted_abilities.len())?;
            let rows = object_rows(catalog, object);
            let printed = (rows.iter().flat_map(ObjectRows::possible)).flat_map(|rows| rows.mana);
            let mut abilities = printed.chain(granted_mana(catalog, object).map(|(_, a)| a));
            let as_lands = |a: &ManaAbility| a.production.reads_lands();
            let mut lands_read = false;
            if abilities.any(as_lands) {
                work.charge(view.objects.len())?;
                lands_read = (view.objects.iter().filter(|o| o.zone == Zone::Battlefield))
                    .filter(|o| {
                        (o.characteristics.as_ref()).is_none_or(|c| c.has_type(CardKind::Land))
                    })
                    .any(|land| reads_power(catalog, land));
            }
            if lands_read || reads_power(catalog, object) {
                let reads = |a: &ManaAbility, _| mana_reads_pt(a) || lands_read && as_lands(a);
                let moved = self.moved_options(object, offer, reads, offer_reads_pt, work)?;
                readers.extend(moved.into_iter().map(|option| (&object.handle.0, option)));
            }
        }
        Some(readers)
    }

    /// The options of `offer` that may be an ability `moves` accepts, told if
    /// it is granted, or whose index may change as one that `gates` accepts
    /// starts or stops being offered. All of them when a text can't be read.
    fn moved_options(
        &self,
        object: &VisibleObject,
        offer: &ManaSource,
        moves: impl Fn(&ManaAbility, bool) -> bool,
        gates: impl Fn(&ManaAbility) -> bool,
        work: &mut Work,
    ) -> Option<BTreeSet<u32>> {
        let grants = (object.granted_abilities.iter())
            .filter(|grant| grant.kind == mtg_view::GrantedAbilityKind::Mana);
        let granted: Vec<_> = granted_mana(self.catalog, object).map(|(_, a)| a).collect();
        let printed = object_rows(self.catalog, object).and_then(|rows| rows.mana());
        let count = granted.len() + printed.map_or(0, <[_]>::len);
        work.charge(object.granted_abilities.len() + count * offer.options.len())?;
        let options = || (0u32..).zip(&offer.options);
        let Some(printed) = printed.filter(|_| grants.count() == granted.len()) else {
            return Some(options().map(|(at, _)| at).collect());
        };
        // Options keep the abilities' order, printed ones first; the view
        // doesn't tell the order of the granted ones.
        let shifts_granted = granted.iter().any(|ability| gates(ability));
        let mut shifts = false;
        let mut moved = BTreeSet::new();
        for (ability, is_granted) in (printed.iter().map(|ability| (ability, false)))
            .chain(granted.iter().map(|ability| (*ability, true)))
        {
            shifts |= gates(ability) || is_granted && shifts_granted;
            if shifts || moves(ability, is_granted) {
                let same = options().filter(|(_, option)| may_be(option, ability));
                moved.extend(same.map(|(at, _)| at));
            }
        }
        Some(moved)
    }

    /// Whether a departing object other than `except` may match `filter` on
    /// the battlefield, read for `you`; for `None`, may count for devotion.
    fn may_leave(
        &self,
        filter: Option<&Pred>,
        you: PlayerId,
        except: Option<&VisibleObject>,
    ) -> bool {
        (self.departing.iter())
            .filter(|departing| except.is_none_or(|object| departing.handle != object.handle))
            .any(|departing| match filter {
                Some(filter) => {
                    query::matches_zone_pred(
                        &query::in_view(self.view, departing),
                        you,
                        &ZoneExpr::Battlefield,
                        filter,
                    ) != query::Tri::No
                }
                None => (departing.characteristics.as_ref()).is_none_or(|c| {
                    c.devotion_symbols(&[Color::W, Color::U, Color::B, Color::R, Color::G]) > 0
                }),
            })
    }

    /// CR 611.2b: whether an effect on `object` may end as another permanent
    /// departs, as control of what it stole does. The view tells what a "for
    /// as long as" reads only in words, so each one counts.
    fn held_by_departing(&self, object: &VisibleObject, work: &mut Work) -> Option<bool> {
        if self.departing.is_empty() {
            return Some(false);
        }
        work.charge(self.view.effects.len())?;
        Some(self.view.effects.iter().any(|effect| {
            let source = (effect.origin.source.as_ref()).and_then(|source| source.current.as_ref());
            matches!(effect.duration, VisibleDuration::AsLongAs { .. })
                && effect.cards.contains(&object.handle)
                && source != Some(&object.handle)
                && (self.departing.iter()).any(|o| Some(&o.handle) == source)
        }))
    }

    /// Whether the viewer's `holder` surely stays, with its printed text, for
    /// the whole payment.
    fn lasts(&self, holder: &VisibleObject, work: &mut Work) -> Option<bool> {
        Some(
            !(self.departing.iter()).any(|object| object.handle == holder.handle)
                && !self.held_by_departing(holder, work)?
                && (self.loss)
                    .get_or_init(|| possible_ability_loss(self.catalog, self.view))
                    .printed_is_proved(holder),
        )
    }

    /// What is made as `object` is tapped for `symbols`. `certain`: the option
    /// passes [`certain`].
    fn made(
        &self,
        object: &VisibleObject,
        symbols: &[Color],
        certain: bool,
        work: &mut Work,
    ) -> Option<Made> {
        let types: BTreeSet<_> = symbols.iter().copied().collect();
        let mut made = symbols.to_vec();
        // CR 106.12b: a multiplier replaces only the tapped permanent's mana.
        for factor in self.factors.iter().filter(|_| certain) {
            if made.len().saturating_mul(*factor) <= MAX_LISTED_MANA {
                made = made.repeat(*factor);
            }
        }
        let (mut waits, mut asks, mut asked) = (false, false, vec![]);
        for trigger in &self.triggers {
            let matched = trigger.matches(self.view, object, &types, work)?;
            if matched == Tri::No {
                continue;
            }
            let Some((player, production)) = trigger.ability.immediate_mana_output() else {
                waits = true;
                continue;
            };
            waits |= step_effects(trigger.ability.immediate_steps()).0 > ManaSteps::Harmless;
            let production = production.bind_color(|link| chosen_color(trigger.holder, link));
            let output = production.outputs().next();
            let colors: Vec<Color> = match output.map(|output| &output.colors) {
                Some(ManaColors::Listed { colors }) => colors.clone(),
                Some(ManaColors::Produced {}) => types.iter().copied().collect(),
                _ => vec![],
            };
            let count = output.and_then(|output| output.amount.as_fixed()?.to_usize());
            let each = output.is_some_and(|output| output.split == ManaSplit::Each);
            let extra = match count {
                Some(count) if (each || colors.len() == 1) && count <= MAX_LISTED_MANA => {
                    Some(colors.repeat(count))
                }
                _ => None,
            };
            asks |= !each && colors.len() != 1;
            // CR 106.1a: how many mana are each named a color of their own.
            let named = match (count, output.map(|output| output.split)) {
                (Some(count), Some(ManaSplit::Combination)) => count.min(MAX_ASKED),
                (Some(1), Some(ManaSplit::One | ManaSplit::Different)) => 1,
                _ => 0,
            };
            // Every other recipient is the player who tapped `object`.
            if certain
                && matched.is_yes()
                && (!player.is_you() || trigger.holder.controller == self.view.viewer)
                && trigger.always_triggers()
                && self.lasts(trigger.holder, work)?
            {
                match extra {
                    Some(extra) => made.extend(extra),
                    None if colors.is_empty() => {}
                    None => asked.extend((0..named).map(|_| AskedMana {
                        by: trigger.holder.handle.clone(),
                        colors: colors.clone(),
                    })),
                }
            }
        }
        work.charge(made.len() + asked.len())?;
        Some(Made {
            sure: SureMana {
                symbols: made,
                asked,
            },
            waits,
            asks,
        })
    }
}

/// What tapping a permanent for mana makes.
struct Made {
    sure: SureMana,
    /// Whether a trigger waits for the payment to end (CR 603.3).
    waits: bool,
    /// Whether a trigger may ask for a color (CR 605.4a).
    asks: bool,
}

impl Made {
    /// CR 106.12: mana that nothing was tapped for.
    fn plain(symbols: &[Color]) -> Self {
        Self {
            sure: SureMana {
                symbols: symbols.to_vec(),
                asked: vec![],
            },
            waits: false,
            asks: false,
        }
    }
}

impl TapTrigger<'_> {
    /// Whether it triggers each time its event matches, and the event keeps
    /// matching the same permanents through the payment.
    fn always_triggers(&self) -> bool {
        // CR 603.4: a holder already tapped stays so; no mana ability planned
        // here untaps it.
        let tapped = |cond: &mtg_contracts::kir::Cond| {
            self.holder.tapped
                && matches!(cond, mtg_contracts::kir::Cond::Satisfies { object: Ref::Source, filter }
                    if filter.0 == [Atom::Tapped])
        };
        self.one_text
            && (self.ability.condition.intervening_if()).is_none_or(tapped)
            && matches!(&self.ability.condition, TriggerCondition::Event {
                pattern: EventPattern::BecomesTapped { object, .. },
                intervening_if: _,
                match_if: None,
                once_each_turn: false,
                action_once_each_turn: false,
                turn: None,
            } if tap_stable(object, true))
    }

    /// CR 106.12a: whether it triggers as the viewer taps `object` for mana
    /// of these types. The event is matched after the tap.
    fn matches(
        &self,
        view: &PermittedView,
        object: &VisibleObject,
        types: &BTreeSet<Color>,
        work: &mut Work,
    ) -> Option<Tri> {
        let holder = self.holder;
        let players = PlayerView::shown(holder);
        let facts = query::in_view(view, object).after_tap();
        let mut patterns: Vec<_> = self.ability.condition.event().into_iter().collect();
        while let Some(pattern) = patterns.pop() {
            work.charge(1)?;
            let (filter, activator, produced) = match pattern {
                EventPattern::AnyOf { first, second } => {
                    patterns.extend([&**first, &**second]);
                    continue;
                }
                EventPattern::Grouped { pattern, .. } => {
                    patterns.push(pattern);
                    continue;
                }
                EventPattern::BecomesTapped {
                    object,
                    activator: Some(activator),
                    produced,
                    ..
                } => (object, activator, produced),
                _ => continue,
            };
            let named = match produced {
                None => true,
                Some(ProducedType::Is { color }) => types.contains(color),
                Some(ProducedType::Chosen { of }) => (of.answer_link())
                    .and_then(|link| chosen_color(holder, link)?.color())
                    .is_some_and(|color| types.contains(&color)),
            };
            if !named || !query::player_in(activator, Some(view.viewer), players) {
                continue;
            }
            work.charge(filter.0.len())?;
            let known = match facts.copiable() {
                Some(_) => Tri::Yes,
                None => Tri::Unknown,
            };
            let matched = (filter.0.iter())
                .map(|atom| match atom {
                    Atom::Is {
                        object: Ref::AttachedTo,
                    } => (holder.attached_to.as_ref() == Some(&object.handle)).into(),
                    Atom::Is {
                        object: Ref::Source,
                    } => (holder.handle == object.handle).into(),
                    atom => query::matches_atom(&facts, players, atom),
                })
                .fold(known, Tri::and);
            if matched != Tri::No {
                return Some(matched);
            }
        }
        Some(Tri::No)
    }
}

/// The abilities in `rows` that trigger as a spell is cast, those a rule there
/// gives to spells included (CR 702.85c). An emblem is no `holder`.
fn cast_triggers<'a>(
    rows: &AbilityRows<'a>,
    holder: Option<&VisibleObject>,
) -> impl Iterator<Item = &'a TriggeredAbility> {
    let functions = move |zone| holder.is_none_or(|holder| functions_in(zone, &holder.zone));
    let own = (rows.triggered.iter())
        .filter(move |ability| functions(ability.functioning_zone) && on_cast(ability));
    let rules = (rows.statics.iter()).filter(move |row| functions(row.functioning_zone));
    own.chain(rules.filter_map(|row| given_to_spells(&row.effect)))
}

/// CR 106.12b: whether it replaces the mana that some player's taps make.
fn replaces_mana(effect: &StaticEffect) -> bool {
    matches!(
        effect,
        StaticEffect::Rule {
            rule: StaticRule::Replacement {
                replacement: Replacement {
                    event: ReplacedEvent::ProduceMana,
                    ..
                },
            },
            ..
        }
    )
}

/// CR 106.12b: how many times as much mana its controller's taps make.
fn mana_factor(effect: &StaticEffect) -> Option<&Quantity> {
    match effect {
        StaticEffect::Rule {
            rule:
                StaticRule::Replacement {
                    replacement:
                        Replacement {
                            event: ReplacedEvent::ProduceMana,
                            change:
                                EventChange::Amount {
                                    change: QuantityModification::Multiply { factor },
                                },
                            ..
                        },
                },
            condition: None,
        } => Some(factor),
        _ => None,
    }
}

/// CR 114.3-114.4: the abilities each emblem may have: those of every emblem
/// its creator's faces make. The Ring's never touch mana. `None` when the
/// creator is unknown.
fn emblem_rows<'a>(
    catalog: &'a Catalog,
    view: &PermittedView,
    work: &mut Work,
) -> Option<Vec<AbilityRows<'a>>> {
    let mut rows = vec![];
    for creator in view.emblems.iter().filter_map(|e| e.creator.as_deref()) {
        let root = catalog.definition_by_oracle_id(creator)?;
        let known = rows.len();
        for face in definition_faces(std::slice::from_ref(root)) {
            for (_, step) in face.grant_steps() {
                work.charge(1)?;
                if let Verb::CreateEmblem {
                    triggered, statics, ..
                } = step
                {
                    rows.push(AbilityRows {
                        mana: &[],
                        statics,
                        triggered,
                    });
                }
            }
        }
        if rows.len() == known {
            return None;
        }
    }
    Some(rows)
}

/// The offered options whose mana may change before the payment ends because
/// power may, those that read it, or because haste may, all of a source that
/// needs it. `None` when any other source's may, or a power may that a cost
/// still due (`owes_size`) reads.
/// CR 605.3b, 608.2h, 611.3a: each mana ability reads the board as it resolves.
fn unsteady_sources<'a>(
    taps_for_mana: &ManaTaps<'a>,
    offers: &[Offer<'a>],
    counters: bool,
    owes_size: bool,
    work: &mut Work,
) -> Option<Options<'a>> {
    let ManaTaps { catalog, view, .. } = *taps_for_mana;
    let emblems = emblem_rows(catalog, view, work)?;
    let offered = taps_for_mana.leaving(offers);
    let mut readers = taps_for_mana.power_readers(offers, work)?;
    let mut board = board_reads(catalog, view, &emblems, work)?;
    // CR 122.1: a counter may be a source's cost.
    board.counters_move |= counters;
    // CR 302.6: a creature that isn't offered can only become a source.
    let hasty = |object: &VisibleObject| {
        !object.attack_ready
            && (object.characteristics.as_ref()).is_none_or(|c| c.has_type(CardKind::Creature))
    };
    board.haste_matters = offers.iter().any(|(_, object, _)| hasty(object));
    let mut haste_moves = false;
    let mut power_moves = view
        .objects
        .iter()
        .any(|object| object.mana_text == Some(ManaText::PowerOnly) && !object.phased_out);
    let mut judge = |rows: &AbilityRows<'_>, object: Option<&_>, holder, work: &mut Work| {
        let steady = BoardReads {
            haste_matters: false,
            ..board
        };
        if rows_interfere(taps_for_mana, rows, object, holder, board, work)? {
            if !board.haste_matters
                || rows_interfere(taps_for_mana, rows, object, holder, steady, work)?
            {
                return None;
            }
            haste_moves = true;
        }
        if (owes_size || !readers.is_empty()) && !power_moves {
            let board = BoardReads {
                reads_pt: true,
                ..steady
            };
            // CR 611.3a: a permanent's own power may move though no plan uses
            // it. Defined power functions in every zone (CR 604.3), where it
            // moves no permanent's.
            let holder = match object {
                Some(VisibleObject {
                    zone: Zone::Battlefield,
                    ..
                }) if holder == Holder::Stays => Holder::Source { leaves: false },
                _ => holder,
            };
            power_moves = rows_interfere(taps_for_mana, rows, object, holder, board, work)?;
        }
        Some(())
    };
    for rows in &emblems {
        judge(rows, None, Holder::Stays, work)?;
    }
    for object in &view.objects {
        work.charge(1)?;
        if !relevant_zone(&object.zone)
            || object.phased_out
            || !view.live_turn_order.contains(&object.controller)
        {
            continue;
        }
        if !no_mana_text(object) {
            let holder = match offered.get(&object.handle.0) {
                Some(&leaves) => Holder::Source { leaves },
                None => Holder::Stays,
            };
            for rows in object_rows(catalog, object)?.possible() {
                judge(&rows, Some(object), holder, work)?;
            }
        }
        for grant in &object.granted_abilities {
            work.charge(1)?;
            if grant.mana_tap_trigger && object.zone != Zone::Battlefield {
                return None;
            }
        }
    }
    for effect in &view.effects {
        work.charge(1)?;
        if effect.tap_unstable_ban {
            return None;
        }
    }
    if !power_moves {
        readers.clear();
    } else if owes_size {
        return None;
    }
    if haste_moves {
        let hasty = offers.iter().filter(|(_, object, _)| hasty(object));
        for (_, object, offer) in hasty {
            readers.extend((0..offer.options.len() as u32).map(|at| (&object.handle.0, at)));
        }
    }
    Some(readers)
}

/// Whether an ability of one holder can change production mid-payment. An
/// emblem, whose every ability functions (CR 114.4), is no `object`, and any
/// permanent its condition reads may leave. What a permanent does as another
/// is tapped for mana is [`ManaTaps`]' to judge.
fn rows_interfere(
    taps_for_mana: &ManaTaps<'_>,
    rows: &AbilityRows<'_>,
    object: Option<&VisibleObject>,
    holder: Holder,
    board: BoardReads,
    work: &mut Work,
) -> Option<bool> {
    let zone = object.map(|object| &object.zone);
    let functions = |functioning| zone.is_none_or(|zone| functions_in(functioning, zone));
    let permanent = zone == Some(&Zone::Battlefield);
    let may_leave = |filter: &Pred| {
        object.is_none_or(|o| taps_for_mana.may_leave(Some(filter), o.controller, None))
    };
    for ability in rows.statics {
        work.charge(1)?;
        if let StaticEffect::Continuous(Lasting {
            hold: Open { condition, .. },
            ..
        })
        | StaticEffect::Rule { condition, .. } = &ability.effect
            && condition.is_some()
        {
            work.charge(taps_for_mana.departing.len())?;
        }
        if functions(ability.functioning_zone)
            && !(permanent && mana_factor(&ability.effect).is_some())
            && static_interference(&ability.effect, holder, board, may_leave, |steps| {
                work.charge(steps)
            })?
        {
            return Some(true);
        }
    }
    for ability in rows.triggered {
        work.charge(1)?;
        if !permanent
            && functions(ability.functioning_zone)
            && triggers_on_mana_tap(ability, |steps| work.charge(steps))?
        {
            return Some(true);
        }
    }
    Some(false)
}

/// Whether a mana ability of the object, printed or granted, may read power
/// or toughness. Text that can't be read may. No ability a copy gains is a
/// mana ability.
fn reads_power(catalog: &Catalog, object: &VisibleObject) -> bool {
    (object.granted_abilities.iter()).any(|grant| grant.mana_reads_pt)
        || !no_mana_text(object)
            && object_rows(catalog, object).is_none_or(|rows| {
                (rows.possible()).any(|rows| rows.mana.iter().any(mana_reads_pt))
            })
}

/// What the seat's view lets a payment change: whether anything can put
/// counters. Which sources read power is [`ManaTaps::power_readers`]' to say.
fn board_reads(
    catalog: &Catalog,
    view: &PermittedView,
    emblems: &[AbilityRows<'_>],
    work: &mut Work,
) -> Option<BoardReads> {
    let mut board = BoardReads::default();
    for rows in emblems {
        rows_read(rows, &mut board, work)?;
    }
    let present = |o: &&VisibleObject| relevant_zone(&o.zone) && !o.phased_out;
    for object in view.objects.iter().filter(present) {
        work.charge(1)?;
        if !no_mana_text(object) {
            for rows in object_rows(catalog, object)?.possible() {
                rows_read(&rows, &mut board, work)?;
            }
        }
    }
    // CR 615.5: the view doesn't say whether a shield's follow-up puts
    // counters, so any shield may.
    board.counters_move |= view
        .effects
        .iter()
        .any(|effect| effect.kind == VisibleEffectKind::PreventDamage);
    Some(board)
}

/// Adds whether one holder's abilities can put counters.
fn rows_read(rows: &AbilityRows<'_>, board: &mut BoardReads, work: &mut Work) -> Option<()> {
    for ability in rows.statics {
        work.charge(1)?;
        board.counters_move |= damage_moves_counters(&ability.effect);
    }
    Some(())
}

fn relevant_zone(zone: &Zone) -> bool {
    match zone {
        Zone::Battlefield | Zone::Graveyard { .. } | Zone::Stack | Zone::Command { .. } => true,
        Zone::Hand { .. } | Zone::Library { .. } | Zone::Exile => false,
    }
}

fn functions_in(functioning: FunctioningZone, zone: &Zone) -> bool {
    match functioning {
        FunctioningZone::Battlefield => *zone == Zone::Battlefield,
        FunctioningZone::Graveyard => matches!(zone, Zone::Graveyard { .. }),
        FunctioningZone::Stack => *zone == Zone::Stack,
        FunctioningZone::Hand => matches!(zone, Zone::Hand { .. }),
        FunctioningZone::Exile => *zone == Zone::Exile,
        FunctioningZone::Any => true,
        // CR 114.4: only an emblem's abilities, never an object's.
        FunctioningZone::Command => false,
    }
}
