//! Advice for a committed payment offer, using only the seat's view and public definitions.
//! CR 601.2f–h, 605.3, 106.12.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::{Planner, Source, Work, active_face, departure_stable, object_rows};
use crate::query::production::{
    BoardReads, damage_moves_counters, mana_reads_pt, static_interference, tap_stable,
    triggers_on_mana_tap,
};
use mtg_contracts::kir::{Change, GrantedAbility, PlayerAction, StaticEffect};
use mtg_contracts::{
    CardKind, Catalog, Color, CostTerm, Definition, FunctioningZone, ManaProduction, Quantity,
};
use mtg_view::{
    Action, Answer, Candidate, ManaEffect, ManaSource, ObjectHandle, Observation, PayAnswer,
    PayStep, PaymentAnchor, PermittedView, Reason, Shape, TapPick, TapSymbol, VisibleAbility,
    VisibleEffect, VisibleObject, VisibleStackEntry, Zone,
};
use std::collections::{BTreeMap, BTreeSet};

const MAX_STEPS: usize = 10_000;
const MAX_ACTIVATIONS: usize = 32;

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

/// A preview for the viewer's current mana payment: a spell or ability being
/// put on the stack, a payment while the top entry resolves, a special
/// action, or a cost to attack or block.
pub fn payment_advice(catalog: &Catalog, observation: &Observation) -> Option<PaymentAdvice> {
    advice(catalog, observation, MAX_STEPS)
}

#[cfg(feature = "testkit")]
pub fn payment_advice_with_limit(
    catalog: &Catalog,
    observation: &Observation,
    limit: usize,
) -> Option<PaymentAdvice> {
    advice(catalog, observation, limit)
}

fn advice(catalog: &Catalog, observation: &Observation, limit: usize) -> Option<PaymentAdvice> {
    let mut work = Work {
        remaining: Some(limit),
    };
    let view = &observation.view;
    let decision = observation.decision.as_ref()?;
    let Shape::Pay {
        anchor,
        cost,
        life,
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
    let mut objects = BTreeMap::new();
    for (index, object) in view.objects.iter().enumerate() {
        if objects.insert(&object.handle.0, (index, object)).is_some() {
            return None;
        }
    }
    match anchor {
        // The spell or ability being put on the stack (CR 601.2g-h, 602.2b)
        // or, mid-resolution, the resolving entry (CR 608.2d, 118.12).
        PaymentAnchor::Stack { stack } => {
            let entry = view.stack.last()?;
            if entry.handle.as_ref() != Some(stack)
                || !mana_only_entry(catalog, view, &objects, entry, &mut work)?
            {
                return None;
            }
        }
        // CR 116.2b, 709.5e, 508.1h-j, 509.1d-f: a special action or a cost
        // to attack or block uses no stack. Life due with it is the seat's.
        PaymentAnchor::Object { object } if objects.contains_key(&object.0) && life.is_none() => {}
        PaymentAnchor::Declaration if life.is_none() => {}
        PaymentAnchor::Object { .. } | PaymentAnchor::Declaration => return None,
    }

    work.charge(1 + cost.colored.len() + pool.restricted.len())?;
    if let Some(spend) = pool.spend(cost) {
        let pay = match step {
            PayStep::Produce { .. } => PayAnswer::Finish {
                undo_on_failure: true,
            },
            PayStep::Spend { .. } => spend,
        };
        return Some(PaymentAdvice::Answer {
            anchor: anchor.clone(),
            answer: Answer::Pay { pay },
        });
    }
    let PayStep::Produce {
        sources,
        tap_payers,
        tapped,
        ..
    } = step
    else {
        return None;
    };

    work.charge(sources.len())?;
    let mut offered_sources = BTreeMap::new();
    let mut proved = Vec::new();
    for offer in sources {
        let Candidate::Action {
            action: Action::ActivateMana { object },
        } = decision.candidates.get(offer.candidate as usize)?
        else {
            return None;
        };
        let (index, object) = *objects.get(&object.0)?;
        if offered_sources.insert(&object.handle.0, offer).is_some() {
            return None;
        }
        proved.extend(source(catalog, view, index, object, offer, &mut work)?);
    }
    // CR 702.51a-b, 702.126a: the offer already deducts reservations.
    // An open payer can cover just one offered symbol. C stands for a
    // generic credit only when there is no actual colourless requirement.
    work.charge(tapped.len() + tap_payers.len())?;
    let reserved: BTreeSet<_> = tapped.iter().map(|pick| pick.candidate).collect();
    let allow_generic = !cost.colored.contains(&Color::C) && cost.generic > Quantity::zero();
    for payer in tap_payers {
        if reserved.contains(&payer.candidate) {
            continue;
        }
        let Candidate::Object { object } = decision.candidates.get(payer.candidate as usize)?
        else {
            return None;
        };
        let (object_index, object) = *objects.get(&object.0)?;
        work.charge(payer.pays.len())?;
        // One source per symbol: the first offered way pays it (an artifact
        // creature under both keywords convokes for generic).
        let mut seen = vec![];
        for pay in &payer.pays {
            if seen.contains(&pay.symbol) {
                continue;
            }
            seen.push(pay.symbol);
            let color = match &pay.symbol {
                TapSymbol::Generic if allow_generic => Color::C,
                TapSymbol::Generic | TapSymbol::Color(Color::C) => continue,
                TapSymbol::Color(c) => *c,
            };
            proved.push(Source {
                energy: Quantity::zero(),
                object_index,
                ability: None,
                offer: None,
                handle: &object.handle,
                land: false,
                taps: true,
                sacrifices: false,
                scoped: true,
                payer: Some((payer.candidate, pay.via)),
                stable_after_departure: true,
                tap_other: None,
                amount: 1.into(),
                production: ManaProduction::Fixed {
                    symbols: vec![color],
                },
                choose_bundle: false,
                colors: vec![color],
                flex: payer.pays.len(),
                cost: None,
                hybrid: vec![],
                harm: false,
            });
        }
    }
    let offered = offered_sources.keys().copied().collect();
    if proved.is_empty() || !stable_production(catalog, view, &offered, &mut work)? {
        return None;
    }
    let mut scoped_mana = BTreeMap::<Color, Quantity>::new();
    for bucket in &pool.restricted {
        scoped_mana
            .entry(bucket.color)
            .or_default()
            .add(&bucket.amount);
    }
    let mut planner = Planner {
        energy: Quantity::zero(),
        catalog,
        view,
        reserved: &[],
        exclude: None,
        sources: proved,
        used: vec![false; view.objects.len()],
        tapped: vec![false; view.objects.len()],
        departed: Default::default(),
        pool: pool.unrestricted.clone(),
        scoped_mana,
        plan: vec![],
        taps: tapped.clone(),
    };
    if !planner.fund(cost, false, &mut work)? || planner.plan.len() > MAX_ACTIVATIONS {
        return None;
    }
    let taps = planner.taps;
    if planner.plan.is_empty() && taps.len() == tapped.len() {
        return None;
    }
    work.charge(planner.plan.len() + taps.len())?;
    if !taps.is_empty() {
        decision.shape.assign_taps(&taps).ok()?;
    }
    let activations = planner
        .plan
        .into_iter()
        .map(|row| {
            let (option, output) = row.offer?;
            let offer = offered_sources.get(&row.source.0)?;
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
        })
        .collect::<Option<_>>()?;
    Some(PaymentAdvice::Plan {
        anchor: anchor.clone(),
        activations,
        taps,
    })
}

/// The stack entry a payment belongs to has no part but mana left to pay.
fn mana_only_entry(
    catalog: &Catalog,
    view: &PermittedView,
    objects: &BTreeMap<&String, (usize, &VisibleObject)>,
    entry: &VisibleStackEntry,
    work: &mut Work,
) -> Option<bool> {
    let incomplete = |spell: bool| {
        view.stack
            .iter()
            .filter(|row| !row.cast_complete && (!spell || row.spell.is_some()))
            .count()
    };
    if entry.cast_complete {
        return Some(incomplete(false) == 0);
    }
    if entry.controller != view.viewer || entry.triggered.is_some() {
        return Some(false);
    }
    if let Some(ability) = &entry.ability {
        return Some(
            incomplete(false) == 1 && mana_only_activation(catalog, objects, ability, entry, work)?,
        );
    }
    if incomplete(true) != 1 {
        return Some(false);
    }
    let (_, spell) = *objects.get(&entry.spell.as_ref()?.0)?;
    if spell.zone != Zone::Stack || spell.controller != view.viewer || spell.token.is_some() {
        return Some(false);
    }
    mana_only_cast(active_face(catalog, spell)?, entry, work)
}

/// CR 602.2b: a printed ability whose whole cost is mana, with no hybrid
/// or mode left to read; any other activation needs manual control.
fn mana_only_activation(
    catalog: &Catalog,
    objects: &BTreeMap<&String, (usize, &VisibleObject)>,
    ability: &VisibleAbility,
    entry: &VisibleStackEntry,
    work: &mut Work,
) -> Option<bool> {
    let index = ability.ability.printed_index()?;
    let (_, source) = *objects.get(&ability.source.current.as_ref()?.0)?;
    // CR 607.2a, 707.9a: a borrowed or copy-gained ability is printed on the
    // card the item names; one with two faces leaves the face unsaid.
    let definition = if ability.oracle_id == source.values_oracle_id() {
        active_face(catalog, source)?
    } else {
        catalog
            .definition_by_oracle_id(&ability.oracle_id)
            .filter(|card| card.back_face.is_none())?
    };
    let activated = definition.activated.get(index as usize)?;
    work.charge(1 + activated.cost.0.len())?;
    Some(
        activated.modal.is_none()
            && activated.hybrid_mana.is_empty()
            && entry.hybrid_colors.is_empty()
            && (activated.cost.0.iter()).all(|term| matches!(term, CostTerm::Mana { .. })),
    )
}

fn mana_only_cast(
    definition: &Definition,
    entry: &VisibleStackEntry,
    work: &mut Work,
) -> Option<bool> {
    // CR 601.2g–h: the offer already excludes reserved tap payers and
    // quotes the remainder. Delve still chooses after the mana window.
    if definition.delve
        || definition.retrace
        || definition.escape.is_some()
        || !definition.graveyard_costs.is_empty()
    {
        return Some(false);
    }
    let hybrid = &definition.characteristics.hybrid_mana;
    work.charge(hybrid.len() + entry.hybrid_colors.len())?;
    if entry.hybrid_colors.len() != hybrid.len()
        || entry
            .hybrid_colors
            .iter()
            .zip(hybrid)
            .any(|(choice, symbol)| choice.color().is_none() || !symbol.colors.contains(choice))
    {
        return Some(false);
    }
    // The quote already includes announced X and the mana component.
    if let Some(modal) = &definition.modal_spell {
        let mask = entry.mode_mask?;
        let terms = modal.selected_cost_terms(mask, entry.copy).ok()?;
        work.charge(1 + terms.len())?;
        if terms
            .iter()
            .any(|term| !matches!(term, CostTerm::Mana { .. }))
        {
            return Some(false);
        }
    }
    // Prove that every possible selected program has no other term left.
    for program in definition
        .spell
        .iter()
        .chain(&definition.alternative_spell)
        .chain(
            definition
                .modal_spell
                .iter()
                .flat_map(|modal| modal.selections.values()),
        )
    {
        work.charge(1 + program.additional_costs.len())?;
        if let Some(selected) = &entry.selected_additional_costs {
            work.charge(selected.len() * program.optional_additional_costs.len())?;
            let chosen = |id: &str| selected.iter().any(|row| row.id == id);
            if program
                .optional_additional_costs
                .iter()
                .any(|cost| chosen(&cost.identity) && cost.mana_only().is_none())
                // CR 118.9: an announced alternative's life or objects.
                || definition.alternative_cost.as_ref().is_some_and(|cost| {
                    chosen(&cost.identity)
                        && cost
                            .terms
                            .iter()
                            .any(|term| !matches!(term, CostTerm::Mana { .. }))
                })
            {
                return Some(false);
            }
        }
        if program.additional_costs.iter().any(|term| match term {
            CostTerm::Mana { .. } => false,
            CostTerm::TapSource
            | CostTerm::Object { .. }
            | CostTerm::PayLife { .. }
            | CostTerm::RemovePlayerCounters { .. }
            | CostTerm::RemoveSourceCounters { .. }
            | CostTerm::PlaceCounters { .. }
            | CostTerm::RemoveChosenCounters { .. }
            | CostTerm::Loyalty { .. } => true,
        }) {
            return Some(false);
        }
    }
    Some(true)
}

/// CR 605.3a: each output of the source's offered options that the plan
/// may name: a fixed production whose cost is mana at most. None when the
/// source itself is unproved. Only eligible restricted mana can fund this
/// purchase. Chosen objects and unknown effects need the seat.
fn source<'a>(
    catalog: &Catalog,
    view: &'a PermittedView,
    object_index: usize,
    object: &'a VisibleObject,
    offer: &ManaSource,
    work: &mut Work,
) -> Option<Vec<Source<'a>>> {
    if object.zone != Zone::Battlefield || object.controller != view.viewer || object.phased_out {
        return None;
    }
    let land = object.characteristics.as_ref()?.has_type(CardKind::Land);
    let flex = (offer.options.iter())
        .flat_map(|option| option.outputs.iter().flatten())
        .collect::<BTreeSet<_>>()
        .len();
    // A departed object can change a count or event this source reads, so
    // only sources whose every mana ability ignores them keep their rows.
    let printed = object_rows(catalog, object).and_then(|rows| rows.mana());
    let stable_after_departure = !(object.granted_abilities.iter())
        .any(|granted| matches!(granted.ability, GrantedAbility::Mana(_)))
        && printed.is_some_and(|abilities| abilities.iter().all(departure_stable));
    let mut rows = Vec::new();
    'options: for (option, offered) in (0u32..).zip(&offer.options) {
        work.charge(1 + offered.outputs.len() + offered.effects.len())?;
        // CR 106.6: a rider need not forbid spending on this purchase.
        if offered.restricted && !offered.eligible {
            continue;
        }
        let mut sacrifices = false;
        let mut harm = !offered.reversible;
        for effect in &offered.effects {
            match effect {
                ManaEffect::Damage { .. } | ManaEffect::Life { .. } => harm = true,
                ManaEffect::Sacrifice { source: true } => sacrifices = true,
                ManaEffect::Sacrifice { source: false }
                | ManaEffect::TapOther
                | ManaEffect::Other => continue 'options,
            }
        }
        // CR 107.4e, 602.2b: each announcement fixes one cost; the object
        // is still used at most once.
        let announcements =
            mtg_contracts::mana_announcements(offered.cost.as_ref(), &offered.hybrid);
        work.charge(announcements.len() * offered.outputs.len())?;
        for ((output, symbols), (cost, hybrid)) in ((0u32..).zip(&offered.outputs))
            .flat_map(|output| announcements.iter().map(move |a| (output, a)))
        {
            if symbols.is_empty() {
                continue;
            }
            let cost = cost
                .clone()
                .filter(|cost| cost.generic != Quantity::zero() || !cost.colored.is_empty());
            rows.push(Source {
                energy: Quantity::zero(),
                object_index,
                ability: None,
                offer: Some((option, output)),
                handle: &object.handle,
                land,
                taps: true,
                sacrifices,
                scoped: offered.restricted,
                payer: None,
                stable_after_departure,
                tap_other: None,
                amount: 1.into(),
                production: ManaProduction::Fixed {
                    symbols: symbols.clone(),
                },
                choose_bundle: false,
                colors: symbols
                    .iter()
                    .copied()
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect(),
                flex,
                cost,
                hybrid: hybrid.clone(),
                harm,
            });
        }
    }
    Some(rows)
}

fn stable_production(
    catalog: &Catalog,
    view: &PermittedView,
    offered: &BTreeSet<&String>,
    work: &mut Work,
) -> Option<bool> {
    // CR 114.4: card rows alone cannot prove that production is stable.
    if !view.emblems.is_empty() {
        return None;
    }
    let board = board_reads(catalog, view, work)?;
    for object in &view.objects {
        work.charge(1)?;
        if !relevant_zone(&object.zone)
            || object.phased_out
            || !view.live_turn_order.contains(&object.controller)
        {
            continue;
        }
        // CR 111.3, 708.2: skip printed rows only when they cannot affect production.
        // Grants below still apply independently of the token's recipe.
        if !object.face_down && !object.token.as_ref().is_some_and(|token| token.mana_quiet) {
            for rows in object_rows(catalog, object)?.possible() {
                for ability in rows.statics {
                    work.charge(1)?;
                    if functions_in(ability.functioning_zone, &object.zone)
                        && static_interference(
                            &ability.effect,
                            offered.contains(&object.handle.0),
                            board,
                            |steps| work.charge(steps),
                        )?
                    {
                        return Some(false);
                    }
                }
                for ability in rows.triggered {
                    work.charge(1)?;
                    if functions_in(ability.functioning_zone, &object.zone)
                        && triggers_on_mana_tap(ability, |steps| work.charge(steps))?
                    {
                        return Some(false);
                    }
                }
            }
        }
        for grant in &object.granted_abilities {
            work.charge(1)?;
            match &grant.ability {
                GrantedAbility::Triggered(ability)
                    if triggers_on_mana_tap(ability, |steps| work.charge(steps))? =>
                {
                    return Some(false);
                }
                GrantedAbility::Triggered(_)
                | GrantedAbility::Mana(_)
                | GrantedAbility::Activated(_) => {}
            }
        }
    }
    for effect in &view.effects {
        work.charge(1)?;
        match effect {
            // The offered options already read the current characteristics.
            VisibleEffect::Continuous { .. } | VisibleEffect::Copy { .. } => {}
            // CR 602.5, 109.2: a resolved player rule that bans activating
            // abilities of described permanents reads them live, as each
            // activation begins; its ban is published on each source
            // (`activation_ban`) and holds while the description reads only
            // what a tap can't change.
            VisibleEffect::PlayerRestriction {
                action:
                    PlayerAction::Activate {
                        sources: Some(filter),
                        ..
                    },
                ..
            } => {
                work.charge(filter.0.len())?;
                if !tap_stable(filter, board.counters_move) {
                    return Some(false);
                }
            }
            // CR 101.2, 119.8: any other resolved player rule reads no
            // object state a tap changes; each life payment it forbids is
            // already unoffered. A resolved activation ban is fixed to one
            // incarnation and published on it (`activation_ban`). A spell
            // grant reads each spell as it is cast, not a tapped object. An
            // untap skip is read only at the untap step (CR 502.3).
            VisibleEffect::RegenerationShield { .. }
            | VisibleEffect::UntapSkip { .. }
            | VisibleEffect::SpellRule { .. }
            | VisibleEffect::ActivationProhibition { .. }
            | VisibleEffect::MoveReplacement { .. }
            | VisibleEffect::CombatProhibition { .. }
            | VisibleEffect::PreventDamage { .. }
            | VisibleEffect::AdditionalLandPlays { .. }
            | VisibleEffect::PlayPermission { .. }
            | VisibleEffect::PlayerRestriction { .. }
            | VisibleEffect::PlayerKeywords { .. }
            | VisibleEffect::MaximumHandSize { .. }
            | VisibleEffect::DamageCantBePrevented { .. } => {}
            // CR 603.7: a waiting delayed trigger changes nothing until its event.
            VisibleEffect::DelayedTrigger { .. } => {}
        }
    }
    Some(true)
}

/// What the seat's view lets a payment change: whether any mana ability
/// there reads power or toughness, and whether anything can put counters.
fn board_reads(catalog: &Catalog, view: &PermittedView, work: &mut Work) -> Option<BoardReads> {
    let mut board = BoardReads::default();
    for object in view.objects.iter().filter(|o| relevant_zone(&o.zone)) {
        work.charge(1)?;
        if !object.face_down && !object.token.as_ref().is_some_and(|token| token.mana_quiet) {
            for rows in object_rows(catalog, object)?.possible() {
                board.reads_pt |= rows.mana.iter().any(mana_reads_pt);
                for ability in rows.statics {
                    work.charge(1)?;
                    board.counters_move |= damage_moves_counters(&ability.effect);
                    if let StaticEffect::Continuous { changes, .. } = &ability.effect {
                        board.reads_pt |= changes.iter().any(|change| {
                            matches!(change, Change::GrantAbility {
                                ability: GrantedAbility::Mana(mana)
                            } if mana_reads_pt(mana))
                        });
                    }
                }
            }
        }
        board.reads_pt |= object.granted_abilities.iter().any(
            |grant| matches!(&grant.ability, GrantedAbility::Mana(mana) if mana_reads_pt(mana)),
        );
    }
    // CR 615.5: the view doesn't say whether a shield's follow-up puts
    // counters, so any shield may.
    board.counters_move |= view
        .effects
        .iter()
        .any(|effect| matches!(effect, VisibleEffect::PreventDamage { .. }));
    Some(board)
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
