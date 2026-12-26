//! Advice for a committed payment offer, using only the seat's view and public definitions.
//! CR 601.2f–h, 605.3, 106.12.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//!
//! Children: `limits` (other cost terms still due), `plan` (one planning pass and source
//! rows), `search` (plan search, scoring and sparing), `taps` (mana tap production and spent-mana
//! readers), `steady` (board-wide interference and steady production checks).
mod limits;
mod plan;
mod search;
mod steady;
mod taps;

use self::limits::{Limit, entry_limit};
use self::plan::{Planned, Spends, picks_hold, plan};
use self::search::Score;
use self::steady::{changes_itself, unsteady_sources};
use self::taps::{ManaTaps, gives_itself_up, made_for, spent_wishes};
use super::{Work, definition_faces};
use crate::query::{self, Tri};
use mtg_contracts::kir::{Atom, Ref, SetExpr, SharedCharacteristic, ZoneExpr};
use mtg_contracts::{CastZone, Catalog, Color, FunctioningZone, Quantity, Things};
use mtg_view::{
    Action, Answer, Candidate, Debt, Decision, MadeMana, ManaEffect, ManaSource, ObjectHandle,
    Observation, PayAnswer, PayStep, PaymentAnchor, PermittedView, Reason, Shape, Staging,
    TapPayKind, TapPick, Viewer, VisibleObject, VisibleStackEntry, Zone, wanted_colors,
};
use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};

const MAX_STEPS: usize = 10_000;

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
    /// The other permanents its cost taps, where the seat has no choice.
    pub takes: Vec<ObjectHandle>,
}

impl From<ActivationAdvice> for mtg_view::PlannedMana {
    fn from(advice: ActivationAdvice) -> Self {
        Self {
            source: advice.source,
            option: advice.option,
            output: advice.output,
            hybrid: advice.hybrid,
            pays: None,
            takes: advice.takes,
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
    if !picks_hold(&payment, &mut work)? {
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
        let gone = steps.flat_map(|step| [&step.source].into_iter().chain(&step.takes));
        let gone = gone.collect();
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
            let left = self
                .view
                .objects
                .iter()
                .filter(|o| !o.tapped && !gone.contains(&o.handle) && fits(cost, o));
            (left.count(), cost.count())
        };
        Some(self.taps.iter().map(left).collect())
    }

    fn fits(&self, cost: &Things, object: &VisibleObject) -> Tri {
        let you = self.view.viewer;
        let own = Some(&object.handle) == self.own;
        // CR 702.78a: "that shares a color with it", of the spell being cast.
        let shares = || {
            let spell = self.view.stack.last().and_then(|top| top.spell.as_ref());
            let colors =
                |object: &VisibleObject| Some(object.characteristics.as_ref()?.colors.clone());
            spell
                .and_then(|spell| colors(self.objects.get(&spell.0)?.1))
                .zip(colors(object))
                .map_or(Tri::Unknown, |(spell, own)| {
                    spell.iter().any(|color| own.contains(color)).into()
                })
        };
        let Some(filter) = cost.filter() else {
            return Tri::Unknown;
        };
        let facts = query::in_view(self.view, object);
        let bound = |atom: &Atom| {
            Ok::<_, std::convert::Infallible>(match atom {
                Atom::SharesValue {
                    characteristic: SharedCharacteristic::Color,
                    set:
                        SetExpr::One {
                            object: Ref::Source,
                        },
                } => Some(shares()),
                atom => query::own_answer(own, atom),
            })
        };
        query::matches_zone_pred_with(&facts, you.into(), &ZoneExpr::Battlefield, filter, &bound)
            .unwrap_or_else(|never| match never {})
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
    let taps_for_mana = ManaTaps::read(catalog, view, &offers, &[], work)?;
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

/// The objects a spell or ability being put on the stack targets.
fn own_targets(entry: &VisibleStackEntry) -> impl Iterator<Item = &ObjectHandle> {
    entry.targets.iter().filter_map(|target| match target {
        mtg_view::VisibleStackTarget::Object { object } => object.current.as_ref(),
        _ => None,
    })
}
