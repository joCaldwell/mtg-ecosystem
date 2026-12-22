use super::costs::printed_alternative_terms;
use super::{cell, name};
use crate::*;

/// The keyword row (CR 702): evergreen keywords with no parameters.
fn keyword(d: &Definition, k: KeywordAbility) -> bool {
    use KeywordAbility as K;
    // CR 702.131b: spell ascend (702.131a) needs a resolving instruction.
    // CR 702.11b, 702.12b, 702.18a: hexproof, indestructible and shroud
    // are written for any permanent.
    if matches!(k, K::Ascend | K::Hexproof | K::Indestructible | K::Shroud) {
        return matches!(
            d.characteristics.kind,
            CardKind::Artifact
                | CardKind::Creature
                | CardKind::Enchantment
                | CardKind::Land
                | CardKind::Planeswalker
        );
    }
    // CR 702.80c, 702.90e: either keyword works in any zone, including on
    // an instant or another noncreature object that can deal damage.
    if matches!(k, K::Wither | K::Infect) {
        return true;
    }
    // CR 702.62a-b: suspend marks the card its time-counter exile action
    // made suspended; every card type with a spell has one.
    if k == K::Suspend {
        return d.hand_exile.as_ref().is_some_and(|a| {
            matches!(
                a.exiled,
                crate::HandExiled::WithCounters {
                    counter: crate::kir::CounterKind::Time,
                    ..
                }
            )
        });
    }
    let kind = if d.characteristics.subtypes == ["Vehicle"] {
        CardKind::Creature
    } else {
        d.characteristics.kind
    };
    match kind {
        CardKind::Creature => matches!(
            k,
            K::Flash
                | K::Defender
                | K::Trample
                | K::FirstStrike
                | K::DoubleStrike
                | K::Menace
                | K::Flying
                | K::Reach
                | K::Vigilance
                | K::Haste
                | K::Lifelink
                | K::Deathtouch
                // CR 702.16a-f: printed protection from one fixed color.
                | K::ProtectionFromWhite
                | K::ProtectionFromBlue
                | K::ProtectionFromBlack
                | K::ProtectionFromRed
                | K::ProtectionFromGreen
                // CR 702.13, 702.14, 702.28, 702.31, 702.36, 702.118.
                | K::Plainswalk
                | K::Islandwalk
                | K::Swampwalk
                | K::Mountainwalk
                | K::Forestwalk
                | K::Intimidate
                | K::Shadow
                | K::Horsemanship
                | K::Fear
                | K::Skulk
                // CR 702.25a, 702.147a: with their triggers.
                | K::Flanking
                | K::Decayed
        ),
        CardKind::Artifact | CardKind::Enchantment => k == K::Flash,
        CardKind::Land
        | CardKind::Instant
        | CardKind::Sorcery
        | CardKind::Planeswalker
        | CardKind::Kindred => false,
    }
}

/// CR 702.25a, 702.147a: on either a card face or a token recipe,
/// the marker and the trigger defined by the keyword come together.
pub(super) fn paired_keywords(d: &Definition) -> Result<(), String> {
    let paired = |marker, build: fn(u32) -> TriggeredAbility| {
        let present = d.triggered.iter().any(|ability| {
            ability
                .program
                .instructions
                .first()
                .is_some_and(|instruction| *ability == build(instruction.source_block()))
        });
        d.keywords.contains(&marker) == present
    };
    if !paired(KeywordAbility::Flanking, TriggeredAbility::flanking) {
        return cell("keyword", "flanking");
    }
    if !paired(KeywordAbility::Decayed, TriggeredAbility::decayed) {
        return cell("keyword", "decayed");
    }
    Ok(())
}

pub(super) fn check_printed_keywords(d: &Definition) -> Result<(), String> {
    let c = &d.characteristics;
    if !d.protection_qualities.is_empty()
        && (c.kind != CardKind::Creature || !kir::Pred::valid_protection(&d.protection_qualities))
    {
        return cell("keyword", "protection quality");
    }
    if let Some(k) = d.keywords.iter().find(|k| !keyword(d, **k)) {
        return cell("keyword", format!("{}:{}", name(k), name(&c.kind)));
    }
    if d.keywords
        .iter()
        .enumerate()
        .any(|(n, k)| d.keywords[..n].contains(k))
    {
        return cell("keyword", "duplicate");
    }
    Ok(())
}

/// Validates casting keywords (delve, improvise, convoke, flashback, graveyard
/// cast costs, morph, foretell/suspend hand exile, retrace, rebound, escape)
/// and returns whether the definition carries a chosen graveyard cast cost.
pub(super) fn check_cast_keywords(d: &Definition) -> Result<bool, String> {
    let c = &d.characteristics;
    // Keep payment surfaces that can select the same object out of one definition
    // until their selections can be validated together.
    let chosen_costs = || {
        d.activated
            .iter()
            .filter_map(|a| a.cost.chosen().map(|cost| (&a.cost, cost)))
    };
    let optional_costs = d
        .spell
        .iter()
        .chain(d.spell_programs())
        .flat_map(|p| &p.optional_additional_costs)
        .filter_map(OptionalCostDeclaration::chosen_object);
    if d.delve
        && chosen_costs()
            .map(|(_, cost)| cost)
            .chain(optional_costs)
            .any(|cost| cost.action == ChosenCostAction::EXILE_FROM_GRAVEYARD)
    {
        return cell("keyword", "delve:additional-graveyard-exile-cost");
    }
    if d.improvise && d.spell.is_none() {
        return cell("keyword", "improvise");
    }
    if d.convoke && d.spell.is_none() {
        return cell("keyword", "convoke");
    }
    if d.delve && d.spell.is_none() {
        return cell("keyword", "delve");
    }
    if d.modal_spell.is_some() && !matches!(c.kind, CardKind::Instant | CardKind::Sorcery) {
        return cell("modal", "nonspell");
    }
    // CR 702.34a: flashback is a fixed mana alternative cost of an instant
    // or sorcery whose own cost announces no X or hybrid choice.
    if let Some(cost) = &d.flashback
        && (!matches!(c.kind, CardKind::Instant | CardKind::Sorcery)
            || d.announces_x()
            || !c.hybrid_mana.is_empty()
            || cost.generic.is_negative()
            || cost.colored.contains(&Color::C))
    {
        return cell("keyword", "flashback");
    }
    // The announcement binds one chosen cohort. No admitted term may
    // choose an object created or moved by an earlier term (CR 400.7).
    let chosen_graveyard_cost = d.retrace
        || d.escape.is_some()
        || d.graveyard_costs
            .iter()
            .chain(d.play_permission_cost().into_iter().flat_map(|c| &c.terms))
            .any(|term| term.chosen_object().is_some());
    if (chosen_graveyard_cost || d.modal_spell.is_some() || d.alternative_cost.is_some())
        && d.spell.iter().chain(d.spell_programs()).any(|p| {
            p.optional_additional_costs
                .iter()
                .any(|c| c.chosen_object().is_some())
        })
    {
        return cell("keyword", "combined-object-cost");
    }
    if chosen_graveyard_cost
        && d.spell_programs().any(|p| {
            p.printed_cost_object().is_some()
                || p.optional_additional_costs.iter().any(|cost| {
                    cost.terms
                        .iter()
                        .any(|term| term.chosen_counter_placement().is_some())
                })
        })
    {
        return cell("keyword", "graveyard-cast-payment");
    }
    if !d.graveyard_costs.is_empty() {
        let valid = match d.graveyard_costs.as_slice() {
            [CostTerm::PayLife { amount }] => d.flashback.is_some() && *amount > Quantity::zero(),
            [term] => term.chosen_object().is_some_and(|cost| {
                !cost.another
                    && cost.minimum_power.is_none()
                    && cost.valid()
                    && match cost.action {
                        ChosenCostAction::Sacrifice => d.flashback.is_some(),
                        ChosenCostAction::Discard => {
                            d.has_graveyard_discard()
                                && cost.fixed_count() == Some(1)
                                && cost.filter.is_empty()
                        }
                        _ => false,
                    }
            }),
            _ => false,
        };
        if !valid
            || !matches!(c.kind, CardKind::Instant | CardKind::Sorcery)
            || d.retrace
            || d.escape.is_some()
            || d.spell.is_none()
        {
            return cell("keyword", "graveyard-cast-payment");
        }
    }
    // CR 702.37a-b: a permanent card of one face with a fixed mana morph
    // cost. An instant or sorcery cast face down would be a creature spell
    // with no permanent to become afterwards.
    if let Some(face_down) = &d.face_down
        && (matches!(c.kind, CardKind::Instant | CardKind::Sorcery)
            || d.back_face.is_some()
            || d.flashback.is_some()
            || face_down.cost.generic.is_negative()
            || face_down.cost.colored.contains(&Color::C))
    {
        return cell("keyword", "morph");
    }
    // CR 702.143a, 118.9, 702.62a: a one-face spell card exiled from hand
    // for fixed mana, foretold to be cast from exile for fixed mana or
    // exiled with time counters, with no X or hybrid choice and no other
    // alternative cost to announce with it.
    if let Some(action) = &d.hand_exile
        && (d.spell.is_none()
            || d.back_face.is_some()
            || d.cost_announces_x()
            || !c.hybrid_mana.is_empty()
            || d.alternative_cost.is_some()
            || matches!(&action.exiled, HandExiled::WithCounters { counter, amount }
                if *counter != kir::CounterKind::Time || *amount == 0)
            || std::iter::once(&action.cost)
                .chain(action.cast_cost())
                .any(|cost| cost.generic.is_negative() || cost.colored.contains(&Color::C)))
    {
        return cell(
            "keyword",
            match action.exiled {
                HandExiled::Foretold { .. } => "foretell",
                HandExiled::WithCounters { .. } => "hand_exile:counters",
            },
        );
    }
    // CR 702.81a: retrace is a graveyard permission of an instant or sorcery
    // without another graveyard route; its cast announces no X.
    if d.retrace
        && (!matches!(c.kind, CardKind::Instant | CardKind::Sorcery)
            || d.flashback.is_some()
            || d.announces_x()
            || d.spell.is_none())
    {
        return cell("keyword", "retrace");
    }
    // CR 702.88a: rebound is a one-face instant or sorcery's stack static
    // whose delayed free cast is the keyword's fixed node.
    if let Some(node) = &d.rebound
        && (!matches!(c.kind, CardKind::Instant | CardKind::Sorcery)
            || d.spell.is_none()
            || d.back_face.is_some()
            || !matches!(node, kir::Node::Delayed { program, .. }
                if program.instructions.first().is_some_and(|i| *node == kir::Node::rebound(i.source_block()))))
    {
        return cell("keyword", "rebound");
    }
    // CR 702.138a: escape is the only graveyard route of a card whose own
    // cost announces no X or hybrid choice; delve would race its exile.
    if let Some(cost) = &d.escape
        && (d.flashback.is_some()
            || d.retrace
            || d.delve
            || d.spell.is_none()
            || d.announces_x()
            || !c.hybrid_mana.is_empty()
            || cost.exile_other == 0
            || cost.mana.generic.is_negative()
            || cost.mana.colored.contains(&Color::C))
    {
        return cell("keyword", "escape");
    }
    Ok(chosen_graveyard_cost)
}

/// CR 702.74a, 702.109a, 118.9: evoke, dash, overload, disturb, spectacle and
/// printed alternative costs.
pub(super) fn check_alternative_costs(d: &Definition) -> Result<(), String> {
    let c = &d.characteristics;
    // CR 702.74a, 118.9: evoke is a fixed mana alternative cost of a
    // permanent card whose own cost announces no X or hybrid choice, and the
    // definition carries exactly the one sacrifice trigger that reads it.
    let evoke_triggers = d
        .triggered
        .iter()
        .filter(|t| {
            t.condition.event() == Some(&kir::EventPattern::self_enters()) && matches!(
                t.condition.intervening_if(),
                Some(condition) if kir::HistoryQuery::compared(condition).is_some_and(|(query, _, _)| query.paid_identity() == Some(crate::EVOKE_COST))
            )
        })
        .collect::<Vec<_>>();
    if d.alternative_spell.is_some()
        && d.alternative_cost.as_ref().is_none_or(|cost| {
            !matches!(
                cost.identity.as_str(),
                crate::OVERLOAD_COST | crate::MUTATE_COST
            )
        })
    {
        return cell("keyword", "alternative-program");
    }
    let valid_alternative_mana =
        |mana: &ManaCost| !mana.generic.is_negative() && !mana.colored.contains(&Color::C);
    let announced = |condition: &kir::Cond| {
        kir::check_cond(kir::CondSite::SpellAnnouncement, condition).is_ok()
    };
    match &d.alternative_cost {
        None if evoke_triggers.is_empty() => {}
        Some(cost)
            if cost.identity == crate::EVOKE_COST
                && !cost.repeatable
                && cost.condition.is_none()
                && cost.permanent_completion.is_none()
                && matches!(
                    c.kind,
                    CardKind::Creature | CardKind::Artifact | CardKind::Enchantment
                )
                && !d.announces_x()
                && c.hybrid_mana.is_empty()
                && cost.mana_only().is_some_and(valid_alternative_mana)
                && matches!(evoke_triggers.as_slice(), [t]
                    if **t == TriggeredAbility::evoke_sacrifice(cost.source_block)) => {}
        // CR 702.109a, 603.7d: dash alone admits a delayed trigger created by
        // a static ability functioning on the stack, via permanent completion.
        // The spell as it resolved supplies the source and controller.
        Some(cost)
            if cost.identity == crate::DASH_COST
                && !cost.repeatable
                && cost.condition.is_none()
                && evoke_triggers.is_empty()
                && c.kind == CardKind::Creature
                && !d.announces_x()
                && c.hybrid_mana.is_empty()
                && cost.mana_only().is_some_and(valid_alternative_mana)
                && cost
                    .permanent_completion
                    .as_ref()
                    .is_some_and(|completion| {
                        completion.grant_haste
                            && completion.delayed
                                == kir::Node::delayed_permanent_move(
                                    cost.source_block,
                                    kir::DelayedEvent::step(
                                        crate::BeginningStep::End,
                                        kir::PlayerExpr::EachPlayer,
                                        false,
                                    ),
                                    kir::Destination::OwnerHand,
                                )
                    }) => {}
        Some(cost)
            if cost.identity == crate::OVERLOAD_COST
                && !cost.repeatable
                && cost.condition.is_none()
                && cost.permanent_completion.is_none()
                && evoke_triggers.is_empty()
                && matches!(c.kind, CardKind::Instant | CardKind::Sorcery)
                && !d.announces_x()
                && c.hybrid_mana.is_empty()
                && d.modal_spell.is_none()
                && cost
                    .mana_only()
                    .is_some_and(|mana| !mana.generic.is_negative())
                && d.spell
                    .as_ref()
                    .zip(d.alternative_spell.as_ref())
                    .is_some_and(|(base, alternate)| {
                        base.targets.len() == 1
                            && alternate.targets.is_empty()
                            && !alternate.has_optional_targets()
                            && alternate.variable_target_count().is_none()
                            && alternate.timing == base.timing
                            && alternate.resolution == base.resolution
                            && alternate.additional_costs == base.additional_costs
                            && alternate.optional_additional_costs == base.optional_additional_costs
                    }) => {}
        // CR 702.140a: only a creature spell mutates, and its target rides on
        // the alternative program alone.
        Some(cost)
            if cost.identity == crate::MUTATE_COST
                && !cost.repeatable
                && cost.condition.is_none()
                && cost.permanent_completion.is_none()
                && evoke_triggers.is_empty()
                && c.kind == CardKind::Creature
                && d.back_face.is_none()
                && !d.announces_x()
                && c.hybrid_mana.is_empty()
                && cost.mana_only().is_some_and(valid_alternative_mana)
                && d.spell
                    .as_ref()
                    .is_some_and(|base| d.alternative_spell == Some(base.mutating())) => {}
        Some(cost)
            if cost.identity == crate::DISTURB_COST
                && !cost.repeatable
                && cost.condition.is_none()
                && cost.permanent_completion.is_none()
                && evoke_triggers.is_empty()
                && c.kind == CardKind::Creature
                && cost
                    .mana_only()
                    .is_some_and(|mana| !mana.generic.is_negative())
                && d.transforms()
                && d.back_face.as_ref().is_some_and(|back| {
                    (back.characteristics.kind == CardKind::Creature
                        || (back.characteristics.kind == CardKind::Enchantment
                            && back.characteristics.subtypes == ["Aura"]))
                        && back.spell.is_some()
                }) => {}
        Some(cost)
            if cost.identity == crate::SPECTACLE_COST
                && !cost.repeatable
                && cost.permanent_completion.is_none()
                && evoke_triggers.is_empty()
                && d.spell.is_some()
                && !d.announces_x()
                && c.hybrid_mana.is_empty()
                && cost.mana_only().is_some_and(valid_alternative_mana)
                && cost.condition.as_ref().is_some_and(announced) => {}
        // CR 118.9, 601.2b: a spell's own printed alternative cost, offered
        // under its printed condition. "Without paying its mana cost" pays
        // nothing in place of the mana cost; X would then be 0 (CR 107.3b)
        // and a hybrid symbol has nothing to choose, so neither is admitted.
        // Its terms are fixed mana, life (CR 119.4) and at most one chosen
        // sacrifice or discard (CR 601.2h), the cast's only chosen objects.
        Some(cost)
            if cost.identity == crate::PRINTED_ALTERNATIVE_COST
                && !cost.repeatable
                && cost.permanent_completion.is_none()
                && evoke_triggers.is_empty()
                && d.spell.is_some()
                && !d.announces_x()
                && c.hybrid_mana.is_empty()
                && printed_alternative_terms(&cost.terms, d.spell.as_ref())
                && cost.condition.as_ref().is_none_or(announced) => {}
        _ => return cell("keyword", "alternative-cost"),
    }
    Ok(())
}

/// CR 702.30a: an echo trigger is exactly the keyword's own ability on a
/// permanent card, paying one fixed mana cost.
pub(super) fn check_echo_triggers(d: &Definition) -> Result<(), String> {
    let c = &d.characteristics;
    for t in &d.triggered {
        if matches!(
            t.condition.intervening_if(),
            Some(kir::Cond::Compare {
                left: kir::Amount::UpkeepsInControl { .. },
                ..
            })
        ) {
            let echo = t.program.instructions.first().and_then(|i| match i {
                Instruction::Kernel {
                    node:
                        kir::Node::UnlessPays {
                            payment: kir::ResolutionCost::Mana { cost },
                            ..
                        },
                    source_block,
                } => cost.fixed_cost().map(|mana| (*source_block, mana)),
                _ => None,
            });
            if !matches!(
                c.kind,
                CardKind::Creature | CardKind::Artifact | CardKind::Enchantment
            ) || !echo.is_some_and(|(block, mana)| {
                !mana.generic.is_negative()
                    && !mana.colored.contains(&Color::C)
                    && (mana.generic > Quantity::zero() || !mana.colored.is_empty())
                    && *t == TriggeredAbility::echo(block, mana)
            }) {
                return cell("keyword", "echo");
            }
        }
    }
    Ok(())
}
