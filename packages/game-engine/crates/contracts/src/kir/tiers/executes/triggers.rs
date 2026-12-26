use super::costs::{cost_conditions, paid_cost_reads};
use super::programs::{modal_links, modal_shape, validate_program};
use super::{attachment_source, cell};
use crate::kir::PaidObjects;
use crate::*;

/// The event row: an admitted event pattern and intervening condition
/// (CR 603.2, 603.4) on a battlefield permanent's triggered ability.
pub(super) fn triggered_mana_body(a: &TriggeredAbility) -> Result<(), String> {
    if a.condition
        .event()
        .is_some_and(kir::EventPattern::taps_for_mana)
        && a.programs()
            .flat_map(|p| &p.instructions)
            .any(|instruction| match instruction {
                Instruction::Kernel { node, .. } => {
                    node.any_verb(&mut |verb| matches!(verb, kir::Verb::AddMana { .. }))
                }
            })
        && a.immediate_mana_output().is_none()
    {
        return cell("trigger", "mana-production:immediate-body");
    }
    Ok(())
}

/// CR 603.11, 607.2a: where the trigger linked to static `ability` looks
/// for its event: madness's discard replacement leaves the card in exile
/// (CR 702.35a); a miracle card is revealed in hand (CR 702.94a); a creature
/// is exerted as it attacks (CR 607.2h, 701.43d).
fn linked_static_zone(d: &Definition, ability: u32) -> Option<FunctioningZone> {
    let a = d.static_abilities.get(usize::try_from(ability).ok()?)?;
    match &a.effect {
        kir::StaticEffect::Rule {
            rule: kir::Rule::RevealAsDrawn,
            condition: None,
        } if a.functioning_zone == FunctioningZone::Hand => Some(FunctioningZone::Hand),
        kir::StaticEffect::Rule {
            rule:
                kir::Rule::Replacement {
                    replacement:
                        kir::Replacement {
                            event:
                                kir::ReplacedEvent::Move {
                                    object: kir::Scope::Source,
                                    cause: Some(kir::MoveCause::Discard { .. }),
                                    ..
                                },
                            change:
                                kir::EventChange::Destination {
                                    to: kir::Destination::Exile { .. },
                                    ..
                                },
                            ..
                        },
                },
            condition: None,
        } if a.functioning_zone == FunctioningZone::Hand => Some(FunctioningZone::Exile),
        kir::StaticEffect::Rule {
            rule: kir::Rule::Combat { rules, .. },
            ..
        } if rules.iter().any(kir::CombatRule::optional) => Some(FunctioningZone::Battlefield),
        _ => None,
    }
}

/// CR 603.2h: "Do this only once each turn" names the indicated action, so
/// the ability's controller must decide one action: exactly one optional
/// node or optional payment of the program (CR 118.12), decided by its
/// controller, at the top of the program (its body may be a sequence). Two
/// such decisions, a group chooser, a nested decision, a payment nobody may
/// decline or that prevents the action, or a modal program leave the
/// indicated action ambiguous.
fn action_allowance(a: &TriggeredAbility) -> Result<(), &'static str> {
    if a.modal.is_some() {
        return Err("modal");
    }
    let nodes = || {
        a.program.instructions.iter().map(|instruction| {
            let Instruction::Kernel { node, .. } = instruction;
            node
        })
    };
    let mut optional = 0;
    let mut payment = false;
    for node in nodes() {
        node.each_node(&mut |node| match node {
            kir::Node::Optional { .. } => optional += 1,
            kir::Node::Pay(pay) if !pay.must => optional += 1,
            kir::Node::Pay(_) => payment = true,
            node if kir::plays(node) => optional += 1,
            _ => {}
        });
    }
    let steps: Vec<_> = nodes().collect();
    if payment
        || (steps.windows(2)).any(|step| matches!(step[0].bought(step[1]), Some((_, false, _))))
    {
        return Err("payment");
    }
    if optional != 1 {
        return Err("optional_count");
    }
    match nodes().find_map(|node| match node.unnamed() {
        kir::Node::Optional { chooser, .. } => Some(chooser),
        kir::Node::Pay(pay) => Some(&pay.who),
        _ => None,
    }) {
        // CR 603.2h: the action is one play, which spends the allowance
        // wherever it stands.
        None if one_play(&steps) => Ok(()),
        None => Err("nested"),
        Some(chooser) if chooser.is_group() => Err("group_chooser"),
        Some(chooser) if !chooser.is_you() => Err("chooser"),
        Some(_) => Ok(()),
    }
}

/// Whether the one play the steps offer is of one card, to "you".
fn one_play(steps: &[&kir::Node]) -> bool {
    steps.iter().any(|step| {
        step.any_node(&mut |node| {
            matches!(node, kir::Node::Do(kir::Verb::Play { permit }) if permit.plays_one()
                && matches!(&permit.who, kir::PermitHolder::Is(who) if who.is_you()))
        })
    })
}

pub(super) fn triggered(d: &Definition, a: &TriggeredAbility) -> Result<(), String> {
    match (a.condition.event(), a.condition.state()) {
        (Some(pattern), _) => event_trigger(d, a, pattern)?,
        (None, Some(state)) => state_trigger(d, a, state)?,
        (None, None) => return cell("trigger", "condition"),
    }
    triggered_program(d, a)
}

/// CR 603.8: a state trigger of a permanent. Its state reads as a rule of
/// the source does, and its program runs with no triggering event.
fn state_trigger(d: &Definition, a: &TriggeredAbility, state: &kir::Cond) -> Result<(), String> {
    if a.functioning_zone != FunctioningZone::Battlefield
        || matches!(
            d.characteristics.kind,
            CardKind::Instant | CardKind::Sorcery | CardKind::Planeswalker
        )
        || a.chapter.is_some()
    {
        return cell("trigger", "state:source");
    }
    kir::Asker::PERMANENT
        .check(state)
        .map_err(|e| format!("cell:trigger:state:{e}"))
}

/// CR 603.2, 603.4: an event trigger's pattern, gates and functioning zone.
fn event_trigger(
    d: &Definition,
    a: &TriggeredAbility,
    pattern: &kir::EventPattern,
) -> Result<(), String> {
    let kind = d.characteristics.kind;
    let key = a.condition.reporting_key();
    for crate::Instruction::Kernel { node, .. } in &a.program.instructions {
        if let Some(kir::LinkWrite::Join {
            kind: kir::LinkKind::Paired,
            ..
        }) = node.write()
        {
            let (_, condition, _) =
                kir::Node::pair_entry(*pattern != kir::EventPattern::self_enters());
            if a.condition.intervening_if() != Some(&condition) || a.program.instructions.len() != 1
            {
                return cell("trigger", "pair:condition");
            }
        }
    }
    kir::check_event(pattern, d.attaches(), kir::Links::of(d))
        .map_err(|e| format!("cell:trigger:{key}:{e}"))?;
    if pattern.names_enchanted_player() && !kir::statics::enchants_player(d) {
        return cell("trigger", "enchanted_player:aura_host");
    }
    if let Some(chapter) = a.chapter
        && (!d.characteristics.is_saga()
            || *pattern
                != kir::EventPattern::own_counters_reach(kir::CounterKind::Lore, chapter, false)
            || a.condition.once_each_turn()
            || a.condition.turn().is_some()
            || a.condition.intervening_if().is_some())
    {
        return cell("trigger", "saga_chapter:source_or_restriction");
    }
    // CR 603.2: a condition of the triggering occurrence is either a turn
    // ordinal of the event, or a printed "while"
    // gate. The rules core keeps one condition record per pending trigger,
    // so it never stands beside an intervening "if" (CR 603.4).
    if let Some(condition) = a.condition.match_if() {
        if !kir::HistoryQuery::is_ordinal(pattern, condition)
            && kir::check_trigger_gate(pattern, condition).is_err()
        {
            return match kir::HistoryQuery::compared(condition) {
                Some(_) => cell("trigger", "event_history_match"),
                None => cell("trigger", "match_if:gate"),
            };
        }
        if a.condition.intervening_if().is_some() {
            return cell("trigger", "match_if:intervening_if");
        }
    }
    if a.condition.once_each_turn()
        && pattern
            .alternatives()
            .any(|event| matches!(event, kir::EventPattern::BecomesTarget { .. }))
    {
        return cell("trigger", "target_announcement:once_each_turn");
    }
    if a.condition.action_once_each_turn() {
        action_allowance(a).map_err(|what| format!("cell:trigger:action_once_each_turn:{what}"))?;
    }
    if let Some(condition) = a.condition.intervening_if() {
        if kir::Asker::trigger(pattern).check(condition).is_err() {
            return cell("trigger", format!("{key}:intervening_if"));
        }
        if !kir::words_linked(condition, d) {
            return cell("trigger", "unchosen_word_condition");
        }
        // CR 607.2i, 702.33e, 702.74a: a condition on this card's own entry
        // or cast reads a cost declared by its own face. A trigger on another
        // cast can read a different spell's declaration.
        // CR 107.3m: only a face that announces X reads it on entry.
        if condition.any_cond(&mut |c| {
            matches!(c, kir::Cond::Compare { left, right, .. }
                if left.is_announced_x() || right.is_announced_x())
        }) && !d.entry_trigger_reads_x(a)
        {
            return cell("trigger", "undeclared_x_condition");
        }
        if *pattern == kir::EventPattern::self_enters()
            || pattern.casts_source()
            || matches!(pattern, kir::EventPattern::StepBegins { .. })
        {
            let mut paid = Vec::new();
            paid_cost_reads(condition, &mut paid);
            if paid.iter().any(|paid| !d.declares_paid(paid)) {
                return cell("trigger", "undeclared_cost_condition");
            }
        }
    }
    // CR 113.6m: the event names the zone, unless the effect moves the
    // card out of its graveyard.
    // CR 702.62a: an exile ability observes a game event from exile.
    let linked = match pattern {
        kir::EventPattern::LinkedStaticApplied { ability } => {
            match linked_static_zone(d, *ability) {
                Some(zone) => Some(zone),
                None => return cell("trigger", format!("{key}:linked_static")),
            }
        }
        _ => None,
    };
    let zone = if let Some(zone) = linked {
        zone
    } else if a.moves_own_graveyard_card() {
        FunctioningZone::Graveyard
    } else if a.functioning_zone == FunctioningZone::Exile
        && pattern.functioning_zone() == Some(FunctioningZone::Battlefield)
        && !pattern.looks_back()
    {
        FunctioningZone::Exile
    } else {
        pattern.functioning_zone().expect("checked event zone")
    };
    let source_kind = match zone {
        // CR 702.85a, 305.9: any spell, never a land.
        FunctioningZone::Stack => kind != CardKind::Land,
        // CR 113.6k/m, 702.29c: self-discard and own-graveyard moves
        // also function on instant and sorcery cards.
        FunctioningZone::Graveyard => kind != CardKind::Planeswalker,
        FunctioningZone::Battlefield => !matches!(kind, CardKind::Instant | CardKind::Sorcery),
        // CR 702.62a: a card in exile, of any kind.
        FunctioningZone::Exile => true,
        // CR 114.4: only an emblem's ability functions in the command zone.
        // CR 607.2a: a hand ability triggers only on its linked static.
        FunctioningZone::Hand => linked.is_some(),
        FunctioningZone::Any | FunctioningZone::Command => false,
    };
    if a.functioning_zone != zone || !source_kind {
        return cell("trigger", format!("{key}:source"));
    }
    Ok(())
}

/// CR 113.10a: whether an object like `holder` may be given this ability, as
/// [`super::activated::given_activation`] tells it of an activated one.
pub(in crate::kir) fn given_trigger(
    holder: &Definition,
    a: &TriggeredAbility,
) -> Result<(), String> {
    let pattern = a.condition.event().ok_or("cell:trigger:condition")?;
    event_trigger(holder, a, pattern)?;
    trigger_mana(holder, a)
}

fn trigger_mana(d: &Definition, a: &TriggeredAbility) -> Result<(), String> {
    triggered_mana_body(a)?;
    // CR 607.2d: the chosen color is an answer this definition asks for.
    let links = kir::Links::of(d);
    match (a.chosen_mana()).all(|of| links.answers(&of, kir::ValueKind::Colors)) {
        true => Ok(()),
        false => cell("trigger", "mana-production:source-chosen-color"),
    }
}

/// The program of a checked trigger, against its event or none (CR 603.8).
fn triggered_program(d: &Definition, a: &TriggeredAbility) -> Result<(), String> {
    trigger_mana(d, a)?;
    if let Some(modal) = &a.modal {
        if modal.up_to_x {
            return cell("modal", "announced_count");
        }
        modal_shape(&a.program, modal, Context::Triggered)?;
        modal_links(d, modal)?;
    }
    for p in a.programs() {
        // CR 702.138b: a step "if"/"unless" reads a cost this card declares.
        let mut paid = vec![];
        for Instruction::Kernel { node, .. } in &p.instructions {
            cost_conditions(node, &BTreeSet::new(), &mut paid).ok();
        }
        if paid.iter().any(|paid| !d.declares_paid(paid)) {
            return cell("program", "undeclared_cost_condition");
        }
        if a.modal.as_ref().and_then(|m| m.selections.get(&0)) != Some(p) {
            attachment_source(d, p)?;
            validate_program(
                &d.cast_options,
                p,
                Context::Triggered,
                a.functioning_zone,
                a.condition.event(),
                d.trigger_reads_x(a),
                a.modal.is_some(),
                PaidObjects::None,
                false,
                false,
                a.condition.only_in_combat(),
                kir::Links::of(d),
                d.characteristics.subtypes.iter().any(|s| s == "Aura"),
            )?;
        }
    }
    Ok(())
}

/// CR 607.2a: count linked-exile producers and readers across `d`'s abilities,
/// rejecting self-cast announcements with turn restrictions along the way.
/// A producer is an ability whose program links any exile; the chapters
/// one Saga block prints share its program and are one producer (CR 715.2c).
pub(in crate::kir) fn count_linked_exile(d: &Definition) -> Result<(usize, usize), String> {
    let mut chapters: Vec<&SpellProgram> = vec![];
    if d.payment_link.is_some_and(|id| {
        id != 0 || !d.delve && !d.required_objects().any(|term| term.act == kir::Act::Exile)
    }) {
        return cell("trigger", "unbound payment link");
    }
    let replacements = d.static_abilities.iter().filter(|a| {
        matches!(&a.effect, kir::StaticEffect::Rule {
            rule: kir::Rule::Replacement { replacement }, ..
        } if replacement.link.is_some())
    });
    let mut linked_exiles = usize::from(d.payment_link.is_some()) + replacements.count();
    let mut linked_reads = 0;
    let abilities = (d.triggered.iter())
        .map(|a| {
            (
                a.chapter.is_some(),
                &a.program,
                a.programs().collect::<Vec<_>>(),
            )
        })
        .chain((d.activated.iter()).map(|a| (false, &a.program, a.programs().collect())))
        .chain((d.mana_abilities.iter()).filter_map(|a| {
            let program = a.then.as_deref()?;
            Some((false, program, vec![program]))
        }));
    for (chapter, program, programs) in abilities {
        let nodes = || {
            programs
                .iter()
                .flat_map(|program| &program.instructions)
                .map(|Instruction::Kernel { node, .. }| node)
        };
        if nodes().any(|node| node.link() == Some(0)) && !(chapter && chapters.contains(&program)) {
            linked_exiles += 1;
            if chapter {
                chapters.push(program);
            }
        }
        linked_reads += nodes().filter(|node| kir::reads_linked_cards(node)).count();
    }
    let conditions = d
        .mana_abilities
        .iter()
        .flat_map(|ability| (ability.production.conditions()).chain(&ability.condition))
        .chain(
            d.activated
                .iter()
                .filter_map(|ability| ability.restriction.as_ref()?.condition.as_ref()),
        )
        .chain((d.triggered.iter()).filter_map(|ability| ability.condition.intervening_if()));
    linked_reads += conditions
        .filter(|condition| kir::statics::reads_linked(condition))
        .count();
    linked_reads += (d.static_abilities.iter())
        .filter_map(|ability| match &ability.effect {
            kir::StaticEffect::Continuous(kir::Lasting { changes, .. }) => Some(changes),
            _ => None,
        })
        .flatten()
        .filter(|change| kir::statics::change_reads_linked(change))
        .count();
    linked_reads += (d.static_abilities.iter())
        .filter(|ability| {
            matches!(&ability.effect, kir::StaticEffect::Rule {
                rule: kir::Rule::Permit(permit),
                ..
            } if matches!(permit.cards, kir::SetExpr::Past { of: kir::Past::Linked { .. }, .. }))
        })
        .count();
    for ability in &d.triggered {
        if let Some(kir::EventPattern::BecomesTapped { object, .. }) = ability.condition.event()
            && object.0.iter().any(kir::Atom::shares_linked_name)
        {
            linked_reads += 1;
        }
        if ability
            .condition
            .event()
            .is_some_and(kir::EventPattern::casts_source)
            && (ability.condition.once_each_turn() || ability.condition.turn().is_some())
        {
            return cell("trigger", "self-cast-announcement");
        }
    }
    Ok((linked_exiles, linked_reads))
}

pub(super) fn check_granted_triggered(d: &Definition) -> Result<(), String> {
    for a in d.granted_triggered() {
        if a.functioning_zone == FunctioningZone::Exile {
            triggered(d, a)?;
        }
    }
    Ok(())
}
