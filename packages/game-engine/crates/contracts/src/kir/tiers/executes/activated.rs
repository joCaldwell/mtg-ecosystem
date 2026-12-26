use super::costs::hybrid_symbol;
use super::programs::{modal_links, modal_shape, program, validate_program};
use super::{attachment_source, cell};
use crate::kir::PaidObjects;
use crate::*;

fn check_equip_activation(d: &Definition, a: &ActivatedAbility) -> Result<(), String> {
    // CR 702.6a: only the Equip keyword imposes sorcery timing and
    // the controlled creature target on this use of Attach.
    if a.counts_as(KeywordAbility::Equip)
        && !(a.functioning_zone == FunctioningZone::Battlefield
            && a.modal.is_none()
            && d.characteristics.has_subtype("Equipment")
            && a.program.timing == SpellTiming::MainPhase
            && matches!(a.program.targets.as_slice(), [t]
                if t.number.is_one() && t.permanent().is_some_and(equip_filter))
            && matches!(
                a.program.instructions.as_slice(),
                [Instruction::Kernel {
                    node: kir::Node::Do(kir::Verb::Attach {
                        what: kir::SetExpr::One {
                            object: kir::Ref::Source,
                        },
                        to: kir::Ref::Target { slot: 0, .. }
                    }),
                    ..
                }]
            ))
    {
        return cell("activated", "equip");
    }
    Ok(())
}

/// Whether another object's effect changes what this ability costs, or
/// pays for it, by its keyword.
fn payable_by_name(a: &ActivatedAbility) -> bool {
    use KeywordAbility::{Crew, Cycling, Equip};
    [Equip, Crew, Cycling].iter().any(|k| a.counts_as(*k))
}

fn check_activation_costs(d: &Definition, a: &ActivatedAbility) -> Result<(), String> {
    // CR 601.2f, 602.2b: a computed life locks with a battlefield stack
    // ability's total; a keyword or zone activation has no such lock.
    if let Some(amount) = a.cost().terms.computed_life() {
        if let Err(reason) = kir::life_price(amount) {
            return cell("cost", format!("computed_life:{reason}"));
        }
        if payable_by_name(a) || a.functioning_zone != FunctioningZone::Battlefield {
            return cell("cost", "computed_life:keyword_or_zone");
        }
    }
    // Only what was chosen in secret is there to reveal.
    let links = kir::Links::of(d);
    if !(a.cost().terms.revealed_choices()).all(|link| links.is_secret(link)) {
        return cell("cost", "reveal_choice");
    }
    // CR 601.2h: restore finds the exile recorded directly before the
    // activation, so no Phyrexian life payment may come between them.
    if !a.cost().valid_activation(a.functioning_zone, false)
        || a.functioning_zone == FunctioningZone::Battlefield
            && a.cost().terms.source_act(kir::Act::Exile)
            && (!a.cost().hybrid().is_empty() || !a.cost_changes.is_empty() || payable_by_name(a))
    {
        return cell(
            "cost",
            a.cost()
                .terms
                .competing_counter_cost()
                .unwrap_or("activation_terms"),
        );
    }
    // CR 607.2d: what may be paid with reads only choices this card asks for.
    let terms = &a.cost().terms;
    if !(terms.all_things().flat_map(kir::Things::filters))
        .chain(terms.iter().filter_map(CostTerm::counters_on_chosen))
        .all(|filter| kir::answers_linked(filter, d))
    {
        return cell("cost", "answer_not_asked");
    }
    if a.cost().terms.picked_removal().is_some()
        && (a.cost().terms.source_act(kir::Act::Sacrifice)
            || a.cost()
                .terms
                .things()
                .is_some_and(|cost| cost.act == kir::Act::Sacrifice))
    {
        return cell("cost", "competing_cost_result");
    }
    if a.cost().terms.is_loyalty()
        && (d.characteristics.kind != CardKind::Planeswalker
            || a.program.timing != SpellTiming::MainPhase)
    {
        return cell("cost", "loyalty");
    }
    // CR 605.1a: a cost that moves a card from a library makes it no mana
    // ability.
    let mills = a.price.0.iter().any(|cost| cost.terms.mills());
    if !a.cost().terms.is_loyalty()
        && !mills
        && (a.programs()).any(|p| kir::immediate_mana_program(p) != Some(false))
    {
        return cell("activated", "mana_production_requires_immediate_resolution");
    }
    // CR 601.2f, 602.2b: an ability's own cost change applies to the mana
    // its mana window pays.
    if !a.cost_changes.is_empty()
        && (a.cost().base().is_none()
            || !a
                .cost_changes
                .iter()
                .all(kir::CostChange::own_supported)
            // CR 118.7e: a reduction by a hybrid symbol is a choice.
            || a.cost_changes.iter().any(|change| change.own_mana_cost)
                && !d.characteristics.hybrid_mana.is_empty())
    {
        return cell("activated", "cost_change");
    }
    // CR 107.3a, 107.4e-f, 602.2b: an ability's X and hybrid or Phyrexian
    // symbols are announced before its targets and paid in its mana window; a
    // modal ability has no announcement. An X of chosen objects is announced
    // the same way (CR 601.2b).
    if (a.cost().announces_x() || !a.cost().hybrid().is_empty())
        && (a.modal.is_some()
            || !matches!(
                a.functioning_zone,
                FunctioningZone::Battlefield | FunctioningZone::Hand | FunctioningZone::Graveyard
            ))
    {
        return cell("activated", "announced_mana");
    }
    if (a.cost().xs() > 0 || !a.cost().hybrid().is_empty())
        && (a.cost().terms.energy().is_some()
            || a.cost().base().is_none()
            || !a.cost().hybrid().iter().all(hybrid_symbol)
            // CR 119.4, 601.2h: a Phyrexian life payment beside a printed
            // "Pay N life" would need one combined life check.
            || (a.cost().hybrid()
                .iter()
                .any(|s| s.colors.contains(&HybridPayment::PayTwoLife))
                && a.cost().terms.life().is_some()))
    {
        return cell("activated", "announced_mana");
    }
    Ok(())
}

fn check_crew_activation(d: &Definition, a: &ActivatedAbility) -> Result<(), String> {
    // CR 702.122a: the keyword alone makes an activation a crew ability.
    let crew = a.counts_as(KeywordAbility::Crew);
    let total_power = a
        .cost()
        .terms
        .things()
        .is_some_and(|cost| matches!(cost.total(), Some((kir::Stat::Power, _))));
    // CR 208.3, 301.7b, 702.122a: only a Vehicle, this one or an announced
    // one, becomes an artifact creature with its printed power and toughness.
    let animates = |changes: &[kir::Change]| {
        changes.iter().any(
            |c| matches!(c, kir::Change::AddTypes { kinds } if kinds.contains(&CardKind::Creature)),
        ) && !changes
            .iter()
            .any(|c| matches!(c, kir::Change::SetPowerToughness { power: Some(_), .. }))
    };
    let vehicle = d.characteristics.subtypes.iter().any(|s| s == "Vehicle");
    let animates_vehicle = |program: &SpellProgram, what: &kir::SetExpr| match what {
        kir::SetExpr::One {
            object: kir::Ref::Source,
        } => vehicle,
        kir::SetExpr::One {
            object: kir::Ref::Target { slot, .. },
        } => program
            .targets
            .iter()
            .find(|target| target.slot == *slot)
            .and_then(TargetSpec::permanent)
            .is_some_and(kir::Pred::only_vehicles),
        _ => false,
    };
    let unsupported_animation = a.programs().any(|program| {
        program.instructions.iter().enumerate().any(|(index, i)| {
            let crate::kernel!(Continuous(kir::Lasting { hold, changes })) = i.verb() else { return false; };
            if !animates(changes) || animates_vehicle(program, &hold.what) { return false; }
            // CR 608.2c, 613.4b: the same resolution can give the
            // animated permanent an unconditional live base for that duration.
            let gives_base = |c: &kir::Change| matches!(c,
                kir::Change::GrantAbility { ability: kir::GrantedAbility::Static(a) }
                if matches!(&a.effect, kir::StaticEffect::Continuous(kir::Lasting {
                    hold: kir::Open { scope: kir::Scope::Source, condition: None }, changes
                }) if changes.iter().any(|c| matches!(c, kir::Change::SetPowerToughness { power: Some(_), toughness: Some(_) }))));
            !(matches!(hold.what, kir::SetExpr::One { object: kir::Ref::Source })
                && (changes.iter().any(gives_base) || matches!(program.instructions.get(index+1).and_then(Instruction::verb),
                    crate::kernel!(Continuous(next)) if next.hold == *hold && next.changes.iter().any(gives_base))))
        })
    });
    // The payment of a total-power cost is settled alone.
    if total_power && (a.cost().terms.len() != 1 || a.cost().mana.is_some()) {
        return cell("activated", "total_power_beside_another_cost");
    }
    let saddle = a.counts_as(KeywordAbility::Saddle);
    // CR 702.171a: of any permanent, at sorcery speed.
    let saddles = || {
        a.modal.is_none()
            && a.restriction.is_none()
            && a.program.timing == SpellTiming::MainPhase
            && a.program.targets.is_empty()
            && matches!(a.program.instructions.as_slice(), [i] if matches!(i.verb(),
                crate::kernel!(Mark { name: kir::MarkName::Saddled, .. })))
    };
    if (crew || saddle) && !total_power
        || saddle && !saddles()
        || unsupported_animation
        || crew
            && (d.characteristics.subtypes != ["Vehicle"]
                || a.modal.is_some()
                || a.restriction.is_some()
                || a.program.timing != SpellTiming::Instant
                || !a.program.targets.is_empty()
                || !matches!(a.program.instructions.as_slice(), [i] if matches!(i.verb(), crate::kernel!(Continuous(kir::Lasting { hold: kir::Fixed { until: kir::Until::EndOfTurn, .. }, changes }))
            if animates(changes) && !changes.iter().any(|c| c.grants_unquoted() || matches!(c, kir::Change::Colors { .. })))))
    {
        return cell("activated", "crew_shape");
    }
    Ok(())
}

/// CR 602.5, 602.5b: the printed "Activate only" terms are read as the
/// activation begins. Uses are counted for a permanent, and a condition may
/// read the source only where `source` says that it is one.
fn restriction_supported(a: &ActivatedAbility, source: bool) -> bool {
    a.restriction.as_ref().is_none_or(|r| {
        (r.window.is_some() || r.limit.is_some() || r.condition.is_some())
            && r.limit.is_none_or(|limit| limit.uses() > 0)
            && !(r.window.is_some() && a.program.timing == SpellTiming::MainPhase)
            && r.window.as_ref().is_none_or(crate::PlayWindow::admitted)
            && (source || r.limit.is_none())
            && r.condition.as_ref().is_none_or(|c| {
                let asker = match source {
                    true => kir::Asker::PERMANENT,
                    false => kir::Asker::GAME,
                };
                asker.check(c).is_ok()
            })
    })
}

/// Handles off-battlefield activations that validate and return early
/// (exile-from-graveyard, unearth/own-zone move, hand discard).
fn try_off_battlefield_activation(
    d: &Definition,
    a: &ActivatedAbility,
) -> Option<Result<(), String>> {
    if a.functioning_zone == FunctioningZone::Graveyard
        && a.cost().terms.source_act(kir::Act::Exile)
    {
        // CR 702.129a: "[Cost], Exile this card": mana, and perhaps cards
        // discarded.
        if a.cost().base().is_none()
            || a.cost().terms.len() != 1 + usize::from(a.cost().terms.things().is_some())
        {
            return Some(cell("activated", "off_battlefield_cost"));
        }
        if !restriction_supported(a, false) {
            return Some(cell("activated", "restriction"));
        }
        return Some(validate_program(
            &[],
            &a.program,
            Context::Activated,
            a.functioning_zone,
            None,
            false,
            false,
            PaidObjects::None,
            d.characteristics.kind == CardKind::Creature,
            false,
            false,
            kir::Links::default(),
            false,
        ));
    }
    // CR 113.6m, 110.4, 400.4a: a graveyard ability with no other use for
    // its card, or a hand ability moving it, moves that card; only a permanent card enters the battlefield (CR 702.84a's unearth among
    // them), with its back face up when the ability says "transformed".
    let moves_own_card = a.moves_own_zone_card();
    if moves_own_card
        || a.functioning_zone == FunctioningZone::Graveyard && a.cost().mana_only().is_some()
    {
        let enters = |turned: bool| {
            a.program
                .instructions
                .iter()
                .any(|Instruction::Kernel { node, .. }| {
                    node.any_verb(&mut |verb| {
                        matches!(verb, kir::Verb::Move {
                            to: kir::Destination::Battlefield { face, .. },
                            ..
                        } if (*face == kir::EntryFace::Transformed) == turned)
                    })
                })
        };
        let permanent = |face: &Definition| {
            matches!(
                face.characteristics.kind,
                CardKind::Land
                    | CardKind::Creature
                    | CardKind::Artifact
                    | CardKind::Enchantment
                    | CardKind::Planeswalker
            )
        };
        if !moves_own_card
            || (enters(false) && !permanent(d))
            || (enters(true) && !d.back_face.as_deref().is_some_and(permanent))
            || a.cost().mana_only().is_some_and(|cost| {
                cost.generic.is_negative() || cost.colored.contains(&Color::C) || cost.is_zero()
            })
        {
            return Some(cell("activated", "unearth"));
        }
        if !restriction_supported(a, false) {
            return Some(cell("activated", "restriction"));
        }
        return Some(program(
            &a.program,
            Context::Activated,
            a.functioning_zone,
            None,
            false,
        ));
    }
    // CR 702.29a/e, 602.2a: cycling and typecycling discard the exact hand
    // card, then draw one or search, reveal and shuffle.
    if a.functioning_zone == FunctioningZone::Hand && a.counts_as(KeywordAbility::Cycling) {
        if !restriction_supported(a, false) || !a.cost().terms.source_act(kir::Act::Discard) {
            return Some(cell("activated", "cycling"));
        }
        return Some(program(
            &a.program,
            Context::Activated,
            a.functioning_zone,
            None,
            false,
        ));
    }
    None
}

pub(super) fn activated(d: &Definition, a: &ActivatedAbility) -> Result<(), String> {
    activation_shape(d, a)?;
    if let Some(result) = try_off_battlefield_activation(d, a) {
        return result;
    }
    activation_site(d, a)?;
    for p in a.programs() {
        if a.modal.as_ref().and_then(|m| m.selections.get(&0)) != Some(p) {
            attachment_source(d, p)?;
            validate_program(
                &d.cast_options,
                p,
                Context::Activated,
                a.functioning_zone,
                None,
                a.cost().announces_x(),
                a.modal.is_some(),
                super::super::activation_cost_object(a),
                a.cost().terms.source_act(kir::Act::Exile),
                a.cost().terms.picked_removal().is_some(),
                a.only_in_combat(),
                kir::Links::of(d).revealed_by(a.cost()),
                false,
            )?;
        }
    }
    Ok(())
}

/// The cost, modes and keyword of an activated ability of `d`.
fn activation_shape(d: &Definition, a: &ActivatedAbility) -> Result<(), String> {
    check_equip_activation(d, a)?;
    check_activation_costs(d, a)?;
    check_crew_activation(d, a)?;
    // CR 602.2b, 733.1: an activation that can't be paid is taken back, and
    // its random target with it. So nothing may stand in the way.
    let sure = |term: &CostTerm| {
        matches!(
            term,
            CostTerm::Tap
                | CostTerm::The {
                    what: kir::Ref::Source,
                    ..
                }
        )
    };
    let random = (a.programs()).any(|p| p.targets.iter().any(|t| t.picker == Picker::Chance));
    if random && !(a.cost().mana.is_none() && a.cost().terms.iter().all(sure)) {
        return cell("target", "chance:payment");
    }
    // CR 602.2b, 700.2: a modal activation is a battlefield ability whose
    // every selection is checked below as its own program.
    if let Some(modal) = &a.modal {
        if a.functioning_zone != FunctioningZone::Battlefield {
            return cell("modal", "activation_source");
        }
        if modal.up_to_x {
            return cell("modal", "announced_count");
        }
        modal_shape(&a.program, modal, Context::Activated)?;
        modal_links(d, modal)?;
    }
    Ok(())
}

/// Where the ability is activated from, and when.
fn activation_site(d: &Definition, a: &ActivatedAbility) -> Result<(), String> {
    // CR 113.6, 602.2a: any other hand ability (CR 702.49a's ninjutsu among
    // them) is checked as a permanent's is, from its hand source.
    if a.functioning_zone != FunctioningZone::Hand
        && (a.functioning_zone != FunctioningZone::Battlefield
            || !matches!(
                d.characteristics.kind,
                CardKind::Creature
                    | CardKind::Artifact
                    | CardKind::Enchantment
                    | CardKind::Land
                    | CardKind::Planeswalker
            ))
    {
        return cell("activated", "source");
    }
    if !restriction_supported(a, true) {
        return cell("activated", "restriction");
    }
    Ok(())
}

/// CR 113.10a: whether an object like `holder` may be given this ability.
/// Its programs are checked with the card that says them, which they may
/// name (CR 201.5a).
pub(in crate::kir) fn given_activation(
    holder: &Definition,
    a: &ActivatedAbility,
) -> Result<(), String> {
    match a.functioning_zone {
        FunctioningZone::Battlefield => {
            activation_shape(holder, a)?;
            activation_site(holder, a)
        }
        _ => activated(holder, a),
    }
}

/// CR 702.6c: additional equip restrictions apply only while targeting.
fn equip_filter(filter: &kir::Pred) -> bool {
    filter.0.contains(&kir::Atom::Type {
        kind: CardKind::Creature,
    }) && (filter.0.iter())
        .any(|atom| matches!(atom, kir::Atom::ControlledBy { player } if player.is_you()))
}
