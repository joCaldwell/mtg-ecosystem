//! Advice for a committed payment offer, using only the seat's view and public definitions.
//! CR 601.2f–h, 605.3, 106.12.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::{Planner, Source, Work, active_face, departure_stable, token_abilities};
use mtg_contracts::kir::{
    ActivationProhibition, Atom, Change, EventPattern, GrantedAbility, PlayerAction,
    PlayerRestriction, Pred, QuantityEvent, Ref, Scope, StaticRule,
};
use mtg_contracts::{
    CardKind, Catalog, Color, CostTerm, Definition, FunctioningZone, KeywordAbility,
    ManaProduction, Quantity, StaticEffect,
};
use mtg_view::{
    Action, Answer, Candidate, ManaEffect, ManaPool, ManaSource, ObjectHandle, Observation,
    PayAnswer, PayStep, PermittedView, Reason, Shape, StackHandle, VisibleAbility, VisibleEffect,
    VisibleObject, VisibleStackEntry, Zone,
};
use std::collections::{BTreeMap, BTreeSet};

const MAX_STEPS: usize = 10_000;
const MAX_ACTIVATIONS: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PaymentAdvice {
    Answer {
        stack: StackHandle,
        answer: Answer,
    },
    Plan {
        stack: StackHandle,
        activations: Vec<ActivationAdvice>,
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
    pub pool_after: ManaPool,
}

/// A preview for the viewer's current mana payment: a spell or ability being
/// put on the stack, or a payment while the top entry resolves.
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
    let Shape::Pay { cost, pool, step } = &decision.shape else {
        return None;
    };
    if decision.player != view.viewer
        || !matches!(
            (&decision.reason, step),
            (Reason::Mana { source: None }, PayStep::Produce { .. })
                | (Reason::SpendMana { source: None }, PayStep::Spend { .. })
        )
    {
        return None;
    }
    // The anchor is the entry this payment belongs to: the spell or ability
    // being put on the stack (CR 601.2g-h, 602.2b) or, mid-resolution, the
    // resolving entry (CR 608.2d, 118.12).
    let entry = view.stack.last()?;
    let stack = entry.handle.as_ref()?;
    work.charge(view.stack.len() + view.objects.len())?;
    let mut objects = BTreeMap::new();
    for (index, object) in view.objects.iter().enumerate() {
        if objects.insert(&object.handle.0, (index, object)).is_some() {
            return None;
        }
    }
    let incomplete = |spell: bool| {
        view.stack
            .iter()
            .filter(|row| !row.cast_complete && (!spell || row.spell.is_some()))
            .count()
    };
    if entry.cast_complete {
        if incomplete(false) != 0 {
            return None;
        }
    } else if entry.controller != view.viewer || entry.triggered.is_some() {
        return None;
    } else if let Some(ability) = &entry.ability {
        if incomplete(false) != 1
            || !mana_only_activation(catalog, &objects, ability, entry, &mut work)?
        {
            return None;
        }
    } else {
        if incomplete(true) != 1 {
            return None;
        }
        let (_, spell) = *objects.get(&entry.spell.as_ref()?.0)?;
        if spell.zone != Zone::Stack || spell.controller != view.viewer || spell.token.is_some() {
            return None;
        }
        let definition = active_face(catalog, spell)?;
        if !mana_only_cast(definition, entry, &mut work)? {
            return None;
        }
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
            stack: stack.clone(),
            answer: Answer::Pay { pay },
        });
    }
    let PayStep::Produce { sources, .. } = step else {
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
        pools_after: Some(vec![]),
    };
    if !planner.fund(cost, false, &mut work)? || planner.plan.len() > MAX_ACTIVATIONS {
        return None;
    }
    work.charge(planner.plan.len() * (1 + pool.restricted.len()))?;
    let activations = planner
        .plan
        .into_iter()
        .zip(planner.pools_after?)
        .map(|(row, unrestricted)| {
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
                pool_after: ManaPool {
                    unrestricted,
                    restricted: pool.restricted.clone(),
                },
            })
        })
        .collect::<Option<_>>()?;
    Some(PaymentAdvice::Plan {
        stack: stack.clone(),
        activations,
    })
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
    let activated = active_face(catalog, source)?
        .activated
        .get(index as usize)?;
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
        let terms = modal.selected_cost_terms(mask, entry.spell_copy).ok()?;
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
/// source itself is unproved. Restricted mana, chosen objects and other
/// effects need the seat.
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
    let printed = match object.token {
        Some(_) => token_abilities(object).map(|abilities| &abilities.mana_abilities),
        None => active_face(catalog, object).map(|definition| &definition.mana_abilities),
    };
    let stable_after_departure = !(object.granted_abilities.iter())
        .any(|granted| matches!(granted.ability, GrantedAbility::Mana(_)))
        && printed.is_some_and(|abilities| abilities.iter().all(departure_stable));
    let mut rows = Vec::new();
    for (option, offered) in (0u32..).zip(&offer.options) {
        work.charge(1 + offered.outputs.len() + offered.effects.len())?;
        if offered.restricted
            || offered.effects.iter().any(|effect| {
                matches!(
                    effect,
                    ManaEffect::TapOther
                        | ManaEffect::Other
                        | ManaEffect::Sacrifice { source: false }
                )
            })
        {
            continue;
        }
        let sacrifices = (offered.effects.iter())
            .any(|effect| matches!(effect, ManaEffect::Sacrifice { source: true }));
        // Life, damage and anything irreversible are used last.
        let harm = !offered.reversible
            || (offered.effects.iter()).any(|effect| {
                matches!(effect, ManaEffect::Damage { .. } | ManaEffect::Life { .. })
            });
        let cost = offered
            .cost
            .clone()
            .filter(|cost| cost.generic != Quantity::zero() || !cost.colored.is_empty());
        for (output, symbols) in (0u32..).zip(&offered.outputs) {
            if symbols.is_empty() {
                continue;
            }
            rows.push(Source {
                energy: Quantity::zero(),
                object_index,
                ability: None,
                offer: Some((option, output)),
                handle: &object.handle,
                land,
                taps: true,
                sacrifices,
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
                cost: cost.clone(),
                hybrid: vec![],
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
    for object in &view.objects {
        work.charge(1)?;
        if !relevant_zone(&object.zone)
            || object.phased_out
            || !view.live_turn_order.contains(&object.controller)
        {
            continue;
        }
        // CR 708.2: a face-down object's hidden text never functions.
        if !object.face_down {
            // A predefined token's recipe is checked; any other token's text
            // isn't identified by its display name.
            let (statics, triggered) = match object.token {
                Some(_) => {
                    let abilities = token_abilities(object)?;
                    (&abilities.static_abilities, &abilities.triggered)
                }
                None => {
                    let definition = active_face(catalog, object)?;
                    (&definition.static_abilities, &definition.triggered)
                }
            };
            for ability in statics {
                work.charge(1)?;
                if functions_in(ability.functioning_zone, &object.zone)
                    && static_interference(&ability.effect, object, offered, work)?
                {
                    return Some(false);
                }
            }
            for ability in triggered {
                work.charge(1)?;
                if functions_in(ability.functioning_zone, &object.zone)
                    && mana_tap(ability.condition.pattern(), work)?
                {
                    return Some(false);
                }
            }
        }
        for grant in &object.granted_abilities {
            work.charge(1)?;
            match &grant.ability {
                GrantedAbility::Triggered(ability)
                    if mana_tap(ability.condition.pattern(), work)? =>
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
                if !tap_stable(filter) {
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
            | VisibleEffect::DamageCantBePrevented { .. } => {}
            // CR 603.7: a waiting delayed trigger changes nothing until its event.
            VisibleEffect::DelayedTrigger { .. } => {}
        }
    }
    Some(true)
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

fn static_interference(
    effect: &StaticEffect,
    object: &VisibleObject,
    offered: &BTreeSet<&String>,
    work: &mut Work,
) -> Option<bool> {
    Some(match effect {
        StaticEffect::Continuous {
            affects, changes, ..
        } => {
            work.charge(changes.len())?;
            let reaches_source = match affects {
                Scope::Source => offered.contains(&object.handle.0),
                Scope::Matching { .. } => true,
            };
            for change in changes {
                let interferes = match change {
                    Change::GrantAbility { ability } => match ability {
                        // CR 613.1f: a tap can change which recipients qualify.
                        GrantedAbility::Triggered(ability) => {
                            mana_tap(ability.condition.pattern(), work)?
                        }
                        GrantedAbility::Mana(_) => reaches_source,
                        GrantedAbility::Activated(_) => false,
                    },
                    Change::RemoveAllAbilities { .. }
                    | Change::Subtypes { .. }
                    | Change::Colors { .. }
                    | Change::AddTypes { .. }
                    | Change::AddSupertype { .. }
                    | Change::SetCardTypes { .. }
                    | Change::RemoveCardTypes { .. }
                    | Change::AllCreatureTypes
                    | Change::Controller { .. }
                    | Change::Copy { .. }
                    | Change::PowerToughness { .. }
                    | Change::SetPowerToughness { .. } => reaches_source,
                    Change::AddKeywords { keywords }
                    | Change::RemoveKeywords { keywords }
                    | Change::ForbidKeywords { keywords } => {
                        work.charge(keywords.len())?;
                        reaches_source && keywords.contains(&KeywordAbility::Haste)
                    }
                };
                if interferes {
                    return Some(true);
                }
            }
            false
        }
        StaticEffect::Rule { rule, condition } => match rule {
            StaticRule::ModifyQuantity { event, .. } => match event {
                QuantityEvent::ProduceMana => true,
                QuantityEvent::DrawCards { .. }
                | QuantityEvent::DrawFromEmptyLibrary
                | QuantityEvent::DrawCard { .. }
                | QuantityEvent::GainLife { .. }
                | QuantityEvent::CreateTokens { .. }
                | QuantityEvent::PutCounters { .. } => false,
            },
            // CR 602.5: each source's ban is published on it
            // (`VisibleObject::activation_ban`); the plan relies on that
            // proof only while the ban's reach can't change as sources tap.
            // A conditional ban may switch on mid-sequence, so it interferes.
            // Only statics are enumerated here: a resolved ban
            // (`ResolvedEffectKind::ActivationProhibition`, CR 701.35a) is
            // fixed to one incarnation and doesn't change as sources tap, so
            // the published `activation_ban` already covers it.
            StaticRule::ActivationProhibition(ActivationProhibition { affects, .. }) => {
                condition.is_some()
                    || match affects {
                        Scope::Source => false,
                        Scope::Matching { filter, .. } => {
                            work.charge(filter.0.len())?;
                            !tap_stable(filter)
                        }
                    }
            }
            // CR 101.2, 119.8: a player rule reads no object state a tap
            // changes, so only a condition can switch it on mid-sequence.
            // Each life payment it forbids is already unoffered. CR 602.5,
            // 109.2: a ban on activating abilities of described permanents
            // reads them as the activation begins, so its description must
            // read only what a tap can't change.
            StaticRule::PlayerRestriction(PlayerRestriction { action, .. }) => {
                condition.is_some()
                    || match action {
                        PlayerAction::Activate {
                            sources: Some(filter),
                            ..
                        } => {
                            work.charge(filter.0.len())?;
                            !tap_stable(filter)
                        }
                        _ => false,
                    }
            }
            // CR 605.1a: a change to what mana abilities cost reaches the
            // sources' prices, which this plan reads as printed.
            StaticRule::ActivationCost { abilities, .. } => abilities.covers(true),
            StaticRule::CostContribution { .. }
            | StaticRule::Combat { .. }
            | StaticRule::CantBeCountered { .. }
            | StaticRule::RestrictStackActions
            | StaticRule::Replacement { .. }
            | StaticRule::SpellCost { .. }
            | StaticRule::MaximumHandSize { .. }
            | StaticRule::AdditionalLandPlays { .. }
            | StaticRule::AdditionalTriggers { .. }
            | StaticRule::LookPermission { .. }
            | StaticRule::LinkedExileLook
            | StaticRule::RevealAsDrawn
            | StaticRule::PlayPermission { .. }
            | StaticRule::CastAsThoughFlash { .. }
            | StaticRule::Block { .. }
            | StaticRule::AttackRestriction { .. }
            | StaticRule::DeclarationCost { .. }
            | StaticRule::DeclarationLimit { .. }
            | StaticRule::PreventDamage { .. }
            | StaticRule::RedirectDamage { .. }
            | StaticRule::ModifyDamage { .. }
            | StaticRule::DamageCantBePrevented { .. }
            | StaticRule::PlayerKeywords { .. }
            | StaticRule::SpellAbility(_) => false,
            // CR 502.3: read only as the untap step builds its set, never
            // while a mana sequence is open.
            StaticRule::UntapStep { .. } => false,
        },
        StaticEffect::ChooseOnEntry { .. }
        | StaticEffect::EnterAsCopy { .. }
        | StaticEffect::EntersTapped { .. }
        | StaticEffect::PayLifeOrEnterTapped { .. }
        | StaticEffect::RevealOrEnterTapped { .. }
        | StaticEffect::EntersWithCounters { .. }
        | StaticEffect::EntersWithAnnouncedXCounters { .. } => false,
        StaticEffect::DefinePowerToughness { .. } => offered.contains(&object.handle.0),
    })
}

/// Whether every object `filter` admits stays admitted, and every other
/// stays out, while mana sources tap: it reads only card types, control and
/// the attachment host, none of which a tap changes.
fn tap_stable(filter: &Pred) -> bool {
    filter.0.iter().all(|atom| match atom {
        Atom::Type { .. } | Atom::NotType { .. } | Atom::ControlledBy { .. } => true,
        Atom::Is {
            object: Ref::AttachedTo,
        } => true,
        Atom::AnyOf { alternatives } => alternatives.iter().all(tap_stable),
        _ => false,
    })
}

fn mana_tap(event: &EventPattern, work: &mut Work) -> Option<bool> {
    work.charge(1)?;
    Some(match event {
        EventPattern::BecomesTapped { activator, .. } => activator.is_some(),
        EventPattern::AnyOf { first, second } => mana_tap(first, work)? || mana_tap(second, work)?,
        EventPattern::Grouped { pattern, .. } => mana_tap(pattern, work)?,
        EventPattern::CounterThreshold { .. }
        | EventPattern::CountersPlaced { .. }
        | EventPattern::Enters { .. }
        | EventPattern::Dies { .. }
        | EventPattern::BecomesStatus { .. }
        | EventPattern::Attacks { .. }
        | EventPattern::AttackDeclaration { .. }
        | EventPattern::AttacksAlone { .. }
        | EventPattern::AttacksWithGreaterPower { .. }
        | EventPattern::AttacksUnblocked { .. }
        | EventPattern::Copy { .. }
        | EventPattern::Activates { .. }
        | EventPattern::Cast { .. }
        | EventPattern::ManaSpent { .. }
        | EventPattern::BecomesTarget { .. }
        | EventPattern::Draws { .. }
        | EventPattern::GainsLife { .. }
        | EventPattern::Sacrifices { .. }
        | EventPattern::Discards { .. }
        | EventPattern::Mills { .. }
        | EventPattern::CoinFlip { .. }
        | EventPattern::LinkedStaticApplied { .. }
        | EventPattern::KeywordAction { .. }
        | EventPattern::LandPlayed { .. }
        | EventPattern::Moves { .. }
        | EventPattern::LeavesBattlefield { .. }
        | EventPattern::Blocks { .. }
        | EventPattern::BecomesBlocked { .. }
        | EventPattern::BlockingPair { .. }
        | EventPattern::IsDealtDamage { .. }
        | EventPattern::StepBegins { .. }
        | EventPattern::DealsDamage { .. } => false,
    })
}
