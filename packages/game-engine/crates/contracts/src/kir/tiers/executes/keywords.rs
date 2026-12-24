use super::costs::{alternative_mana, fixed_mana, printed_alternative_terms};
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
    // CR 702.145a, d, g: the two halves of one double-faced card, each
    // written for any permanent.
    if matches!(k, K::Daybound | K::Nightbound) {
        return !matches!(
            d.characteristics.kind,
            CardKind::Instant | CardKind::Sorcery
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

/// CR 601.2b: one announcement asks about at most this many options.
const MAX_CAST_OPTIONS: usize = 8;

/// An option that changes neither the spell nor the permanent it becomes,
/// and is always offered.
fn plain(option: &CastOption) -> bool {
    option.when.is_none()
        && option.timing.is_none()
        && option.becomes.is_none()
        && option.completion.is_none()
}

/// CR 601.2b, 601.2f-h: the option that opens a face's own graveyard: the
/// keyword's price and terms, and where the spell goes.
fn graveyard_route(d: &Definition, option: &CastOption) -> bool {
    let c = &d.characteristics;
    let instant_or_sorcery = matches!(c.kind, CardKind::Instant | CardKind::Sorcery);
    let required = CastRole::Extra {
        required: true,
        repeat: false,
    };
    let terms = option.fixed_terms();
    let object = match option.terms.as_slice() {
        [term] => term.chosen_object(),
        _ => None,
    };
    let harmonize = option.keyword == Some(CastKeyword::Harmonize);
    d.spell.is_some()
        && (plain(option) || option.keyword == Some(CastKeyword::Mayhem))
        && option.opens == [CastZone::Graveyard]
        && option.usable_from == [CastZone::Graveyard]
        && terms.len() == option.terms.len()
        && alternative_mana(option)
        && option.less == harmonize.then_some(PaidReduction::Power)
        && match option.keyword {
            // CR 702.34a: mana, one life payment or one fixed cohort
            // sacrificed or tapped.
            Some(CastKeyword::Flashback) => {
                instant_or_sorcery
                    && option.role == CastRole::Instead
                    && option.then == Some(CastDeparture::Exile)
                    && match terms.as_slice() {
                        [] => option.mana.is_some(),
                        [CostTerm::PayLife { amount }] => *amount > Quantity::zero(),
                        _ => object.is_some_and(|cost| {
                            matches!(
                                cost.action,
                                ChosenCostAction::Sacrifice | ChosenCostAction::Tap
                            ) && !cost.another
                                && cost.minimum_power.is_none()
                                && cost.valid()
                        }),
                    }
            }
            // CR 702.180a: mana, and up to one untapped creature tapped.
            Some(CastKeyword::Harmonize) => {
                instant_or_sorcery
                    && option.role == CastRole::Instead
                    && option.then == Some(CastDeparture::Exile)
                    && option.mana.is_some()
                    && object.is_some_and(|cost| {
                        *cost
                            == ChosenObjectCost {
                                action: ChosenCostAction::Tap,
                                filter: kir::Pred::creatures(),
                                count: CostQuantity::UpTo(1),
                                random: false,
                                minimum_power: None,
                                another: false,
                            }
                    })
            }
            // CR 702.133a: the printed mana cost and one unrestricted discard.
            Some(CastKeyword::JumpStart) => {
                instant_or_sorcery
                    && option.role == required
                    && option.then == Some(CastDeparture::Exile)
                    && option.mana.is_none()
                    && option.discards_any_card()
                    && object.is_some_and(|cost| cost.fixed_count() == Some(1) && cost.valid())
            }
            // CR 702.81a: the printed mana cost, announcing no X, and one
            // discarded land card.
            Some(CastKeyword::Retrace) => {
                instant_or_sorcery
                    && option.role == required
                    && option.then.is_none()
                    && option.mana.is_none()
                    && !d.announces_x()
                    && object.is_some_and(|cost| {
                        cost.action == ChosenCostAction::Discard
                            && cost.fixed_count() == Some(1)
                            && cost.filter
                                == kir::Pred(vec![kir::Atom::Type {
                                    kind: CardKind::Land,
                                }])
                            && cost.valid()
                    })
            }
            // CR 702.138a: mana and other cards exiled from the same
            // graveyard; delve would race that exile.
            Some(CastKeyword::Escape) => {
                option.role == CastRole::Instead
                    && option.then.is_none()
                    && option.mana.is_some()
                    && !d.delve
                    && object.is_some_and(|cost| {
                        cost.action == ChosenCostAction::EXILE_FROM_GRAVEYARD
                            && matches!(cost.fixed_count(), Some(1..))
                            && cost.another
                            && cost.minimum_power.is_none()
                            && cost.filter.is_empty()
                    })
            }
            // CR 702.187b: mana, only on the turn its player discarded
            // the card.
            Some(CastKeyword::Mayhem) => {
                let when =
                    Some(kir::HistoryQuery::own_discard().compare(kir::Cmp::AtLeast, 1.into()));
                plain(&CastOption {
                    when: None,
                    ..option.clone()
                }) && option.when == when
                    && option.role == CastRole::Instead
                    && option.then.is_none()
                    && option.mana_only().is_some()
            }
            _ => false,
        }
}

/// Validates casting keywords (delve, improvise, convoke, flashback, graveyard
/// cast costs, morph, foretell/suspend hand exile, retrace, rebound, escape)
/// and returns whether the definition carries a chosen graveyard cast cost.
pub(super) fn check_cast_keywords(d: &Definition) -> Result<bool, String> {
    let c = &d.characteristics;
    let instant_or_sorcery = matches!(c.kind, CardKind::Instant | CardKind::Sorcery);
    if d.cast_options.len() > MAX_CAST_OPTIONS {
        return cell("keyword", "cast-options");
    }
    // Keep payment surfaces that can select the same object out of one definition
    // until their selections can be validated together.
    let chosen_costs = || {
        d.activated
            .iter()
            .filter_map(|a| a.cost.chosen().map(|cost| (&a.cost, cost)))
    };
    let extra_costs = d
        .cast_options
        .iter()
        .filter(|option| option.announced_extra() || option.required())
        .flat_map(|option| &option.terms)
        .filter_map(CostTerm::chosen_object);
    if d.delve
        && chosen_costs()
            .map(|(_, cost)| cost)
            .chain(extra_costs)
            .any(|cost| cost.action == ChosenCostAction::EXILE_FROM_GRAVEYARD)
    {
        return cell("keyword", "delve:additional-graveyard-exile-cost");
    }
    // CR 702.51a, 702.66a, 702.126a: these pay generic mana, and what "Spend
    // only" covers of it is no plain generic mana.
    if d.spend_only.is_some() && (d.delve || d.improvise || d.convoke) {
        return cell("keyword", "spend-only:other-payment");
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
    let mut openers = d.cast_options.iter().filter(|option| {
        option.opens.contains(&CastZone::Graveyard)
            && !matches!(option.becomes, Some(CastForm::Face(_)))
    });
    let route = openers.next();
    // CR 702.34a.
    if route
        .is_some_and(|option| option.keyword == Some(CastKeyword::Flashback) && !instant_or_sorcery)
    {
        return cell("keyword", "flashback");
    }
    // CR 122.1: counters put for an extra cost are not judged beside the
    // objects a graveyard cast gives up.
    let chosen_graveyard_cost = route.is_some_and(|option| option.chosen_object().is_some())
        || d.play_permission_costs()
            .flat_map(|cost| &cost.terms)
            .any(|term| term.chosen_object().is_some());
    let replaces_mana = d
        .cast_options
        .iter()
        .any(|option| option.alternative() || matches!(option.becomes, Some(CastForm::Face(_))));
    if chosen_graveyard_cost
        && d.cast_options
            .iter()
            .filter(|option| option.announced_extra())
            .flat_map(|option| &option.terms)
            .any(|term| term.chosen_counter_placement().is_some())
    {
        return cell("keyword", "graveyard-cast-payment");
    }
    if let Some(option) = route
        && (openers.next().is_some() || !graveyard_route(d, option))
    {
        return cell(
            "keyword",
            match option.keyword {
                Some(CastKeyword::Retrace) => "retrace",
                Some(CastKeyword::Escape) => "escape",
                _ => "graveyard-cast-payment",
            },
        );
    }
    // CR 702.37a-b: a permanent card of one face with a fixed mana morph
    // cost. An instant or sorcery cast face down would be a creature spell
    // with no permanent to become afterwards.
    if let Some(face_down) = &d.face_down
        && (instant_or_sorcery
            || d.back_face.is_some()
            || face_down.cost.generic.is_negative()
            || face_down.cost.colored.contains(&Color::C))
    {
        return cell("keyword", "morph");
    }
    // CR 702.143a, 118.9, 702.62a: a one-face spell card exiled from hand
    // for fixed mana, foretold to be cast from exile for fixed mana or
    // exiled with time counters, with no X or hybrid choice and no other
    // alternative cost to announce with it. CR 702.170d: a plotted card's
    // later cast is any free cast.
    let foretell: Vec<_> = d
        .cast_options
        .iter()
        .filter(|option| option.opens.contains(&CastZone::Exile))
        .collect();
    let foretold = d
        .hand_exile
        .as_ref()
        .is_some_and(|action| action.designation() == Some(ExileDesignation::Foretold));
    if foretell.len() != usize::from(foretold)
        || foretell.iter().any(|option| {
            option.keyword != Some(CastKeyword::Foretell)
                || option.role != CastRole::Instead
                || option.opens != [CastZone::Exile]
                || option.usable_from != [CastZone::Exile]
                || !plain(option)
                || option.then.is_some()
                || option.announces_mana()
                || !option.mana_only().is_some_and(fixed_mana)
        })
    {
        return cell("keyword", "foretell");
    }
    if let Some(action) = &d.hand_exile
        && (d.spell.is_none()
            || !matches!(action.exiled, HandExiled::Plotted {})
                && (d.back_face.is_some()
                    || d.cost_announces_x()
                    || !c.hybrid_mana.is_empty()
                    || replaces_mana
                    || d.cast_options.iter().any(|option| option.timing.is_some()))
            || (action.timing == HandExileTiming::OwnersMainPhase)
                != matches!(action.exiled, HandExiled::Plotted {})
            || matches!(&action.exiled, HandExiled::WithCounters { counter, amount }
                if *counter != kir::CounterKind::Time || *amount == 0)
            || !fixed_mana(&action.cost))
    {
        return cell(
            "keyword",
            match action.exiled {
                HandExiled::Foretold {} => "foretell",
                HandExiled::Plotted {} => "plot",
                HandExiled::WithCounters { .. } => "hand_exile:counters",
            },
        );
    }
    // CR 702.88a: rebound is a one-face instant or sorcery's stack static
    // whose delayed free cast is the keyword's fixed node.
    if let Some(node) = &d.rebound
        && (!instant_or_sorcery
            || d.spell.is_none()
            || d.back_face.is_some()
            || !matches!(node, kir::Node::Delayed { program, .. }
                if program.instructions.first().is_some_and(|i| *node == kir::Node::rebound(i.source_block()))))
    {
        return cell("keyword", "rebound");
    }
    Ok(chosen_graveyard_cost)
}

/// CR 118.9: the alternative cost keywords and printed alternative costs, of
/// which a face has at most one.
pub(super) fn check_alternative_costs(d: &Definition) -> Result<(), String> {
    let mut options = d.keyed_cast_options().filter(|(_, option)| {
        option.role == CastRole::Instead
            && (option.opens.is_empty() || matches!(option.becomes, Some(CastForm::Face(_))))
    });
    let found = options.next();
    let evoke_triggers = d
        .triggered
        .iter()
        .filter(|t| {
            let paid = t
                .condition
                .intervening_if()
                .and_then(kir::HistoryQuery::compared)
                .and_then(|(query, _, _)| query.paid_options());
            t.condition.event() == Some(&kir::EventPattern::self_enters())
                && matches!(paid, Some(PaidOptions::Own(keys)) if keys.iter().any(|key| {
                    d.cast_option(*key)
                        .is_some_and(|o| o.keyword == Some(CastKeyword::Evoke))
                }))
        })
        .collect::<Vec<_>>();
    let valid = match found {
        None => true,
        Some((key, option)) => alternative(d, key, option, &evoke_triggers),
    };
    if !valid || options.next().is_some() {
        return cell("keyword", "alternative-cost");
    }
    Ok(())
}

fn alternative(
    d: &Definition,
    key: CastOptionKey,
    option: &CastOption,
    evoke_triggers: &[&TriggeredAbility],
) -> bool {
    use CastKeyword::{
        Awaken, Bestow, Blitz, Cleave, Dash, Disturb, Emerge, Evoke, Freerunning, Impending,
        Mutate, Overload, Prowl, Sneak, Spectacle, Surge, Warp, WebSlinging,
    };
    let c = &d.characteristics;
    let mana = || option.mana_only().is_some() && alternative_mana(option);
    let announced = |condition: &kir::Cond| {
        kir::check_cond(kir::CondSite::SpellAnnouncement, condition).is_ok()
    };
    // CR 118.9: a printed alternative is there wherever the card is cast,
    // under any permission without an alternative cost of its own.
    let from: &[CastZone] = match option.keyword {
        Some(Disturb) => &[CastZone::Graveyard],
        Some(Warp) => &[CastZone::Hand],
        _ => &[],
    };
    // A changed program, what the permanent does and an offer condition each
    // belong to the keywords below that use them.
    let read = match option.keyword {
        Some(Prowl | Surge | Freerunning | Spectacle) => {
            option.when.as_ref().is_some_and(announced)
        }
        None => option.when.as_ref().is_none_or(announced),
        _ => option.when.is_none(),
    };
    let shape = option.then.is_none()
        && option.usable_from == from
        && (option.opens.is_empty() || option.keyword == Some(Disturb))
        && (option.becomes.is_none()
            || matches!(
                option.keyword,
                Some(Awaken | Bestow | Cleave | Disturb | Mutate | Overload)
            ))
        && (option.completion.is_none()
            || matches!(option.keyword, Some(Dash | Blitz | Sneak | Warp)))
        && read
        && (option.timing == Some(CastTiming::DeclareBlockers)) == (option.keyword == Some(Sneak))
        && option.timing != Some(CastTiming::Flash)
        && option.less == (option.keyword == Some(Emerge)).then_some(PaidReduction::ManaValue)
        && (evoke_triggers.is_empty() || option.keyword == Some(Evoke));
    shape
        && match option.keyword {
            // CR 702.74a: exactly the one sacrifice trigger reads evoke.
            Some(Evoke) => {
                matches!(
                    c.kind,
                    CardKind::Creature | CardKind::Artifact | CardKind::Enchantment
                ) && printed_alternative_terms(d, option)
                    && matches!(evoke_triggers, [t] if t.program.instructions.first().is_some_and(
                        |i| **t == TriggeredAbility::evoke_sacrifice(i.source_block(), key)
                    ))
            }
            // CR 702.109a, 702.152a, 603.7d: a delayed trigger created by a
            // static ability functioning on the stack, via permanent
            // completion. The spell as it resolved supplies the source and
            // controller.
            Some(Dash) => {
                c.kind == CardKind::Creature
                    && mana()
                    && completes(option, PermanentCompletion::dash)
            }
            Some(Blitz) => {
                let draws = d.triggered.iter().filter(|t| {
                    t.program
                        .instructions
                        .first()
                        .is_some_and(|i| **t == TriggeredAbility::blitz_draw(i.source_block(), key))
                });
                c.kind == CardKind::Creature
                    && mana()
                    && completes(option, PermanentCompletion::blitz)
                    && draws.count() == 1
            }
            // CR 702.185a.
            Some(Warp) => {
                !matches!(c.kind, CardKind::Instant | CardKind::Sorcery)
                    && d.spell.is_some()
                    && printed_alternative_terms(d, option)
                    && completes(option, PermanentCompletion::warp)
            }
            // CR 702.190a-b: only a permanent has anything to enter.
            Some(Sneak) => {
                let completion = (!matches!(c.kind, CardKind::Instant | CardKind::Sorcery))
                    .then(PermanentCompletion::sneak);
                d.spell.is_some()
                    && printed_alternative_terms(d, option)
                    && returns_one(option)
                    && option.completion == completion
            }
            // CR 702.188a.
            Some(WebSlinging) => {
                d.spell.is_some() && printed_alternative_terms(d, option) && returns_one(option)
            }
            // CR 702.96b, 702.148a: the program of the spell's changed text,
            // which overload leaves no target.
            Some(Overload | Cleave) => {
                matches!(c.kind, CardKind::Instant | CardKind::Sorcery)
                    && d.modal_spell.is_none()
                    && mana()
                    && d.spell
                        .as_ref()
                        .zip(option.program())
                        .is_some_and(|(base, changed)| {
                            (option.keyword == Some(Cleave)
                                || !base.targets.is_empty()
                                    && changed.targets.is_empty()
                                    && changed.variable_target_count().is_none())
                                && changed.timing == base.timing
                                && changed.resolution == base.resolution
                        })
            }
            Some(Awaken) => {
                matches!(c.kind, CardKind::Instant | CardKind::Sorcery)
                    && d.modal_spell.is_none()
                    && mana()
                    && d.spell
                        .as_ref()
                        .zip(option.program())
                        .is_some_and(|(base, changed)| base.awakens(changed))
            }
            // CR 702.176a: its three abilities on the battlefield read this
            // option.
            Some(Impending) => {
                let count = d
                    .static_abilities
                    .iter()
                    .find_map(|ability| match &ability.effect {
                        kir::StaticEffect::EntersWithCounters {
                            kind: kir::CounterKind::Time,
                            amount,
                            condition: Some(_),
                            ..
                        } => amount.as_fixed()?.to_u32(),
                        _ => None,
                    });
                c.kind == CardKind::Creature
                    && mana()
                    && count.is_some_and(|count| {
                        count > 0
                            && StaticAbility::impending(count, key)
                                .iter()
                                .all(|ability| d.static_abilities.contains(ability))
                    })
                    && d.triggered.iter().any(|t| {
                        t.program.instructions.first().is_some_and(|i| {
                            *t == TriggeredAbility::impending(i.source_block(), key)
                        })
                    })
            }
            // CR 702.140a: only a creature spell mutates, and its target rides
            // on the alternative program alone.
            Some(Mutate) => {
                c.kind == CardKind::Creature
                    && d.back_face.is_none()
                    && mana()
                    && d.spell
                        .as_ref()
                        .is_some_and(|base| option.program() == Some(&base.mutating()))
            }
            // CR 702.103a-b: a creature card, which is then an Aura with
            // enchant creature.
            Some(Bestow) => {
                c.kind == CardKind::Creature
                    && d.back_face.is_none()
                    && mana()
                    && option.makes_aura()
                    && d.spell
                        .as_ref()
                        .is_some_and(|base| option.program() == Some(&base.bestowed()))
            }
            Some(Disturb) => {
                option.opens == [CastZone::Graveyard]
                    && option.becomes == Some(CastForm::Face(CardFace::Back))
                    && c.kind == CardKind::Creature
                    && mana()
                    && option.x == 0
                    && d.transforms()
                    && d.back_face.as_ref().is_some_and(|back| {
                        (back.characteristics.kind == CardKind::Creature
                            || (back.characteristics.kind == CardKind::Enchantment
                                && back.characteristics.subtypes == ["Aura"]))
                            && back.spell.is_some()
                    })
            }
            // CR 702.119a, c: a creature sacrificed, chosen with the option.
            Some(Emerge) => {
                d.spell.is_some()
                    && printed_alternative_terms(d, option)
                    && option.mana.is_some()
                    && option.chosen_object().is_some_and(|cost| {
                        cost.action == ChosenCostAction::Sacrifice && cost.fixed_count() == Some(1)
                    })
            }
            Some(Prowl | Surge | Freerunning | Spectacle) => {
                d.spell.is_some() && printed_alternative_terms(d, option)
            }
            // CR 118.9, 601.2b: a spell's own printed alternative cost, offered
            // under its printed condition. "Without paying its mana cost" pays
            // nothing in place of the mana cost.
            // Its terms are fixed mana, life (CR 119.4) and at most one chosen
            // sacrifice or discard (CR 601.2h), the cast's only chosen objects.
            None => d.spell.is_some() && printed_alternative_terms(d, option),
            _ => false,
        }
}

/// Whether the permanent does exactly what the keyword's line makes it.
fn completes(option: &CastOption, keyword: fn(u32) -> PermanentCompletion) -> bool {
    let Some(completion) = &option.completion else {
        return false;
    };
    matches!(&completion.delayed, Some(kir::Node::Delayed { program, .. })
        if program.instructions.first().is_some_and(|i| *completion == keyword(i.source_block())))
}

/// CR 702.188a, 702.190a: mana, and one creature returned to its owner's hand.
fn returns_one(option: &CastOption) -> bool {
    option.mana.is_some()
        && option.chosen_object().is_some_and(|cost| {
            cost.action == ChosenCostAction::ReturnToHand && cost.fixed_count() == Some(1)
        })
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
                    && !mana.is_zero()
                    && *t == TriggeredAbility::echo(block, mana)
            }) {
                return cell("keyword", "echo");
            }
        }
    }
    Ok(())
}
