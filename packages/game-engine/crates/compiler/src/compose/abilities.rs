use super::*;
use mtg_contracts::kir::EventAct;

/// CR 606.3-4: a loyalty ability's sole cost, as its card prints it, and the
/// header it makes.
pub(super) fn loyalty_header(
    cost: &ast::AbilityLoyaltyCost,
) -> Result<(String, ActivatedAbility), Failure> {
    use ast::{AbilityLoyaltyCostAmount as Amount, AbilityLoyaltyCostSign as Sign};
    let (printed, n) = match (&*cost.sign, &*cost.amount) {
        (Sign::N1, Amount::Number(n)) if *n > 0 => (format!("+{n}"), kir::CostN::of(*n)),
        (Sign::Minus1, Amount::Number(n)) if *n > 0 => (format!("-{n}"), kir::CostN::of(*n)),
        // CR 107.3a: a [-X] cost announces X on activation.
        (Sign::Minus1, Amount::X) => ("-X".to_owned(), kir::CostN::X),
        (Sign::N0, Amount::Number(0)) => ("0".to_owned(), kir::CostN::of(0)),
        _ => return Err(unsupported("compose.cost", "unsupported loyalty cost")),
    };
    let up = matches!(*cost.sign, Sign::N1);
    let price = CostTerm::Loyalty { up, n }.into();
    Ok((
        printed,
        header(FunctioningZone::Battlefield, price, SpellTiming::MainPhase),
    ))
}

/// The ability of `header`'s cost and timing with these effects.
pub(super) fn activation(
    header: &ActivatedAbility,
    effects: &[ast::Sentence],
    block: usize,
    vars: &VarIds,
) -> Result<ActivatedAbility, Failure> {
    let mut ability = header.clone();
    let own_zone = own_card_zone(effects);
    if let Some(zone) = own_zone {
        if ability.functioning_zone != FunctioningZone::Battlefield {
            return Err(unsupported(
                "compose.cost",
                "own-card move with a zone cost",
            ));
        }
        ability.functioning_zone = zone;
    }
    append_effects(
        &mut ability.program,
        effects,
        block,
        &mut BTreeMap::new(),
        Context::Activated,
        Scope {
            own_zone_source: own_zone.is_some(),
            ..Scope::default()
        },
        vars,
    )?;
    if own_zone.is_some() && !ability.moves_own_zone_card() {
        return Err(unsupported("compose.effects", "graveyard ability shape"));
    }
    Ok(ability)
}

/// CR 113.6m: a triggered ability moving its own card "from your
/// graveyard" functions there, except an Aura's host-departure trigger,
/// which functions on the battlefield and finds the card the Aura became
/// (CR 400.7f, 603.6e).
pub(crate) fn graveyard_source(pattern: &kir::EventPattern, effects: &[ast::Sentence]) -> bool {
    own_card_zone(effects) == Some(FunctioningZone::Graveyard) && !pattern.host_departs()
}

/// CR 113.6m: an ability whose effect moves its own card "from your
/// graveyard" or "from your hand" functions from that zone; `None` when no
/// step names one, or steps name both.
fn own_card_zone(effects: &[ast::Sentence]) -> Option<FunctioningZone> {
    let mut zones = effects
        .iter()
        .flat_map(|sentence| &sentence.steps)
        .filter_map(|step| {
            let (what, from) = match step {
                ast::Effect::MoveZone(movement) => (&movement.what, &movement.from),
                ast::Effect::ReturnToHand(movement) => (&movement.what, &movement.from),
                // CR 608.2g: "you may cast this card from your graveyard."
                ast::Effect::PlayCard(play) => {
                    return crate::rules::casts_own_graveyard_card(play)
                        .then_some(FunctioningZone::Graveyard);
                }
                _ => return None,
            };
            let from = from.as_deref()?;
            if !crate::references::names_source(what) {
                None
            } else if costs::your_graveyard(from) {
                Some(FunctioningZone::Graveyard)
            } else if costs::your_hand(from) {
                Some(FunctioningZone::Hand)
            } else {
                None
            }
        });
    let first = zones.next()?;
    zones.all(|zone| zone == first).then_some(first)
}

pub(super) fn activation_header(
    costs: &[ast::Cost],
    timing: SpellTiming,
    printed: costs::PrintedCosts<'_>,
) -> Result<ActivatedAbility, Failure> {
    costs::printed(costs, printed)?;
    let waterbend = costs::waterbend(costs);
    let costs = waterbend.as_deref().unwrap_or(costs);
    let (mut cost, functioning_zone) = match costs::source_zone(costs)? {
        Some(cost) => cost,
        None => (
            costs::announced_number(costs::activation(costs)?),
            FunctioningZone::Battlefield,
        ),
    };
    if let (true, Some(mana)) = (waterbend.is_some(), &mut cost.mana) {
        mana.by_tapping = true;
    }
    Ok(header(functioning_zone, cost.into(), timing))
}

fn header(
    functioning_zone: FunctioningZone,
    price: kir::Price,
    timing: SpellTiming,
) -> ActivatedAbility {
    ActivatedAbility {
        keyword: None,
        name: None,
        modal: None,
        cost_changes: vec![],
        functioning_zone,
        restriction: None,
        price,
        program: SpellProgram::instructions(timing),
    }
}

/// CR 603.2: a triggered ability's event, intervening clause and effects.
/// "[event] during your turn" or "during each opponent's turn" (CR 102.1,
/// 102.3, 500.1) lowers the event without the window, then records whose turn
/// the event must occur in. A beginning-of-step event of each player's turn
/// narrows to opponents' turns instead, as "each opponent's [step]" does. "Your/
/// their Nth [filtered] spell or card each turn" lowers the event without
/// the ordinal, then attaches it to the event it counts
/// ([`kir::HistoryQuery::event_prefix`]); any other rejects by name.
pub(super) fn trigger(
    card: &Card<'_>,
    event: (&ast::Trigger, Option<FunctioningZone>),
    modifiers: &ast::TriggerModifiers,
    effects: &[ast::Sentence],
    condition: Option<(&ast::Condition, &[crate::resolution::RefEntry])>,
    block: usize,
    vars: &VarIds,
) -> Result<TriggeredAbility, Failure> {
    // CR 603.8: a state trigger names no event to qualify.
    if let Some(state) = events::state(event.0) {
        return state_trigger(event.0, state, modifiers, effects, condition, block, vars);
    }
    let mut turn = match modifiers.during {
        None => None,
        Some(ast::TurnOwner::Your) => Some(PlayerExpr::you(Context::Triggered)),
        Some(ast::TurnOwner::EachOpponent) => Some(PlayerExpr::opponents(Context::Triggered)),
        Some(_) => return Err(unsupported("compose.block", "trigger:window:during")),
    };
    let reject =
        |detail: &str| unsupported("compose.block", format!("trigger:occurrence:{detail}"));
    // "Other than your first" is the second or any later one.
    let (mut event, mut unqualified) = (event, None);
    let mut printed = (modifiers.occurrence.as_deref())
        .map(|nth| (nth.ordinal, nth.per.is_some(), kir::Cmp::Exactly));
    if let (ast::Trigger::Cast(cast), None) = (event.0, printed)
        && let Some(first) = &cast.not_occurrence
    {
        printed = Some((first.ordinal + 1, first.per.is_some(), kir::Cmp::AtLeast));
        let mut cast = cast.clone();
        cast.not_occurrence = None;
        event.0 = &*unqualified.insert(ast::Trigger::Cast(cast));
    }
    let occurrence = printed
        .map(|(nth, per_player, cmp)| {
            let nth = u32::try_from(nth).ok().filter(|nth| match cmp {
                kir::Cmp::AtLeast => *nth == 2,
                _ => (1..=4).contains(nth),
            });
            Ok((nth.ok_or_else(|| reject("ordinal"))?, per_player, cmp))
        })
        .transpose()?;
    let mut ability = trigger_event(card, event, effects, condition, block, vars)?;
    let TriggerCondition::Event {
        pattern, match_if, ..
    } = &mut ability.condition
    else {
        return Err(invalid(
            "abilities.trigger",
            "event trigger lowered without its event",
        ));
    };
    if modifiers.during == Some(ast::TurnOwner::EachOpponent)
        && let EventPattern::Happens(step) = &mut *pattern
        && step.act == EventAct::StepBegins
    {
        if step.who != Some(PlayerExpr::EachPlayer) {
            return Err(unsupported("compose.block", "trigger:window:during:step"));
        }
        step.who = turn.take();
    }
    if let Some(whose) = turn {
        pattern.each_happening(&mut |one| {
            one.when = Some(Box::new(kir::Happening::turn_of(whose.clone())));
        });
    }
    let Some((nth, per_player, cmp)) = occurrence else {
        return Ok(ability);
    };
    if match_if.is_some() {
        return Err(reject("event_gated"));
    }
    let cast = pattern.is(EventAct::Casts);
    let player = (pattern.happening())
        .filter(|one| one.together.is_none())
        .filter(|one| {
            one.act.is_action()
                || matches!(
                    one.act,
                    EventAct::Casts
                        | EventAct::Draws
                        | EventAct::GainsLife
                        | EventAct::LosesLife
                        | EventAct::Discards
                )
        })
        .and_then(|one| one.who.as_ref());
    // "The Nth spell of a turn" includes every caster. Per-player
    // wording names the event player, even when a different seat observes.
    use kir::HistoryPlayer::{Any, Controller, EventParticipant, Opponents};
    let selections = match player {
        Some(_) if per_player => vec![EventParticipant],
        Some(PlayerExpr::EachPlayer) if cast => vec![Any],
        Some(p) if p.is_you() => vec![EventParticipant],
        Some(_) => return Err(reject("player")),
        // The event itself says whose are counted.
        None => vec![Any, Controller, Opponents],
    };
    let ordinal = (selections.into_iter())
        .find_map(|player| kir::HistoryQuery::event_prefix(pattern, player))
        .map(|query| query.compare(cmp, i64::from(nth).into()))
        .filter(|ordinal| kir::HistoryQuery::is_ordinal(pattern, ordinal))
        .ok_or_else(|| reject(pattern.reporting_key()))?;
    *match_if = Some(ordinal);
    Ok(ability)
}

/// CR 603.8: a state trigger of a permanent ("When this has four or more
/// page counters on it, ..."). Its condition is read as a static rule's is,
/// over the current game with its controller as "you"; it has no event, so
/// its effects read no event role. A turn window, ordinal, grouping,
/// intervening "if" or any other printed field rejects by name.
fn state_trigger(
    trigger: &ast::Trigger,
    state: &ast::TriggerState,
    modifiers: &ast::TriggerModifiers,
    effects: &[ast::Sentence],
    intervening: Option<(&ast::Condition, &[crate::resolution::RefEntry])>,
    block: usize,
    vars: &VarIds,
) -> Result<TriggeredAbility, Failure> {
    let reject = |what: &str| unsupported("compose.block", format!("trigger:state:{what}"));
    if let Some(field) = trigger.first_unread_field(&["condition"]) {
        return Err(reject(field));
    }
    if modifiers.during.is_some() || modifiers.occurrence.is_some() || modifiers.grouped {
        return Err(reject("modifier"));
    }
    if intervening.is_some() {
        return Err(reject("intervening_if"));
    }
    let condition = TriggerCondition::State {
        condition: crate::rules::state_trigger_condition(&state.condition)?,
    };
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    triggered_effects(&condition, None, effects, block, &mut program, vars)?;
    Ok(TriggeredAbility {
        chapter: None,
        modal: None,
        functioning_zone: FunctioningZone::Battlefield,
        condition,
        program,
    })
}

/// The zones one printed triggered ability lowers for, an ability each
/// ([`events::zones`], CR 113.6): `None` alone when one ability holds the
/// whole event. The abilities of a split line would each count a printed
/// limit apart, so such a line rejects by name.
pub(super) fn trigger_zones(
    card: &Card<'_>,
    trigger: &ast::Trigger,
    limited: bool,
) -> Result<Vec<Option<FunctioningZone>>, Failure> {
    let zones = events::zones(card, trigger);
    if zones.len() < 2 {
        return Ok(vec![None]);
    }
    if limited {
        return Err(unsupported("compose.block", "trigger:split_zones:limit"));
    }
    Ok(zones.into_iter().map(Some).collect())
}

/// The base event ([`events::pattern`]), or its alternatives that function
/// from the given zone, its intervening clause ([`events::intervening`]) and
/// the ability's effects, lowered once against that event (CR 603.2, 603.4).
/// A discard of this card triggers from the graveyard (CR 702.29c).
fn trigger_event(
    card: &Card<'_>,
    (trigger, zone): (&ast::Trigger, Option<FunctioningZone>),
    effects: &[ast::Sentence],
    condition: Option<(&ast::Condition, &[crate::resolution::RefEntry])>,
    block: usize,
    vars: &VarIds,
) -> Result<TriggeredAbility, Failure> {
    // CR 603.2: a printed "while" is part of the event, read as it occurs
    // ([`events::pattern`]). The rules core keeps one condition read at the
    // event, so a gate never stands beside an intervening "if".
    // CR 605.1a: a printed "if it isn't a mana ability" is the event's own
    // non-mana reading, not a second read.
    let normalized =
        condition.and_then(|(clause, _)| crate::resolution::non_mana_trigger(trigger, clause));
    let (trigger, condition) = match &normalized {
        Some(trigger) => (trigger, None),
        None => (trigger, condition),
    };
    let (mut pattern, match_if) = events::pattern(card, trigger)?;
    if let Some(zone) = zone {
        pattern = events::in_zone(&pattern, zone)
            .ok_or_else(|| invalid("abilities.trigger", "no alternative in this zone"))?;
    }
    if pattern.casts_source() && crate::references::effects_read_cast_source() {
        return Err(trigger_field("cast", "source_read"));
    }
    // CR 601.2h: this trigger's cast is another spell's, not its source's.
    if pattern.is(EventAct::Casts)
        && !pattern.casts_source()
        && crate::references::measures_own_cast()
    {
        return Err(trigger_field("cast", "source_mana"));
    }
    if match_if.is_some() && condition.is_some() {
        return Err(unsupported(
            "compose.block",
            "trigger:event_gated:intervening_if",
        ));
    }
    // CR 603.4: the clause is read against the event; a clause no row reads
    // rejects after the effects, so an effect rejection names the effect.
    let intervening = condition
        .map(|(clause, refs)| {
            let leaf = |path: &str, clause: &ast::Condition| {
                let cast = |at: &str, _: &ast::ObjectRef| {
                    turn_facts::trigger_reads_cast(Some(trigger), refs, at).then_some(None)
                };
                if let Some(read) = turn_facts::mana_spent(clause, path, &cast) {
                    return read
                        .map(Some)
                        .map_err(|why| unsupported("abilities.condition", why));
                }
                if turn_facts::asks_tribute(clause) {
                    return Ok(super::keywords::tribute_paid());
                }
                Ok(turn_facts::trigger_cast(&pattern, refs, path, clause)
                    .map(|check| check.query.compare(check.cmp, check.value)))
            };
            events::intervening(clause, &pattern, Some(&leaf))
        })
        .transpose();
    let functioning_zone = pattern.functioning_zone().ok_or_else(|| {
        unsupported(
            "abilities.trigger",
            "alternatives differ in functioning zone",
        )
    });
    // CR 113.6m: an effect moving this card "from your graveyard".
    let graveyard = graveyard_source(&pattern, effects);
    let object_effect = match effects {
        [sentence] => events::object_effect(&pattern, sentence, block)?,
        _ => None,
    };
    let condition = TriggerCondition::Event {
        pattern,
        intervening_if: intervening.as_ref().ok().cloned().flatten(),
        match_if,
        once_each_turn: false,
        action_once_each_turn: false,
    };
    let mut program = SpellProgram::instructions(SpellTiming::Instant);
    if let Some(pump) = object_effect {
        program.instructions.push(pump);
    } else {
        let clause = intervening.as_ref().ok().and_then(Option::as_ref);
        triggered_effects(&condition, clause, effects, block, &mut program, vars)?;
    }
    intervening?;
    let functioning_zone = match (functioning_zone?, condition.intervening_if()) {
        (
            FunctioningZone::Battlefield,
            Some(kir::Cond::Exists {
                set:
                    kir::SetExpr::Matching {
                        zone: kir::ZoneExpr::Exile,
                        filter,
                    },
            }),
        ) if filter.is_ref(kir::Ref::Source)
            && kir::Pred::suspended()
                .0
                .iter()
                .all(|test| filter.0.contains(test)) =>
        {
            FunctioningZone::Exile
        }
        (zone, _) => zone,
    };
    let mut ability = TriggeredAbility {
        chapter: None,
        modal: None,
        functioning_zone,
        condition,
        program,
    };
    if graveyard {
        if ability.functioning_zone != FunctioningZone::Battlefield {
            return Err(unsupported("compose.effects", "graveyard ability shape"));
        }
        // `finish_printed_trigger` checks the shape its control completes.
        ability.functioning_zone = FunctioningZone::Graveyard;
    }
    Ok(ability)
}

/// "This ability triggers only once each turn" (CR 603.2): the one printed
/// limit, at most one triggering per source incarnation each turn. Other
/// counts or periods reject by name. CR 603.2c: the turn window, ordinal and
/// grouping are taken off the event, to be read apart from it.
pub(super) fn trigger_limit(
    ability: &mut ast::AbilityTriggered,
) -> Result<(bool, ast::TriggerModifiers), Failure> {
    let once = match ability.limit.as_deref() {
        None => false,
        Some(ast::TriggerLimit {
            maximum: 1,
            period: ast::TriggerLimitPeriod::Turn,
        }) => true,
        Some(_) => return Err(unsupported("compose.block", "trigger:limit:period")),
    };
    // CR 508.1m: even under a turn limit the declaration is one event, with
    // no individual attacker binding.
    let fold = once && !matches!(ability.trigger.as_ref(), ast::Trigger::Attacks(_));
    Ok((once, ability.trigger.take_modifiers(fold)))
}

/// CR 113.6, 603.7a: refuse the default battlefield zone on a spell card.
/// A delayed trigger must be created by resolution.
/// CR 603.2c: a grouped event capped at once each turn has the same first
/// occurrence as its per-object form. A condition or an event subject read
/// can distinguish the occurrences and precludes that fold.
pub(super) fn finish_printed_trigger(
    ability: &mut TriggeredAbility,
    (once, action_once): (bool, bool),
    grouped: bool,
    spell_kind: bool,
) -> Result<(), Failure> {
    if spell_kind && ability.functioning_zone == FunctioningZone::Battlefield {
        return Err(unsupported(
            "compose.block",
            "battlefield trigger on a spell card",
        ));
    }
    // CR 113.6m: the event functions elsewhere, so only the whole effect
    // can place this ability in the graveyard.
    if ability.functioning_zone == FunctioningZone::Graveyard
        && ability
            .condition
            .event()
            .and_then(EventPattern::functioning_zone)
            != Some(FunctioningZone::Graveyard)
        && !ability.moves_own_graveyard_card()
    {
        return Err(unsupported("compose.effects", "graveyard ability shape"));
    }
    if grouped
        && (ability.condition.intervening_if().is_some()
            || ability.programs().any(kir::reads_event_subject))
    {
        return Err(unsupported(
            "compose.block",
            "trigger:grouping:event-reference",
        ));
    }
    let TriggerCondition::Event {
        once_each_turn,
        action_once_each_turn,
        ..
    } = &mut ability.condition
    else {
        // CR 603.8: a state trigger already can't trigger again while it
        // is pending or on the stack; a printed limit is not read.
        if once || action_once {
            return Err(unsupported("compose.block", "trigger:state:limit"));
        }
        return Ok(());
    };
    *once_each_turn = once;
    *action_once_each_turn = action_once;
    Ok(())
}

/// The "when that mana is spent" rider of a printed mana ability.
pub(super) fn spend_trigger_rider(
    sentences: &[ast::Sentence],
) -> Option<&ast::ManaSpendingRiderDelayedTrigger> {
    sentences
        .iter()
        .flat_map(|s| &s.steps)
        .filter_map(|step| match step {
            ast::Effect::AddMana(added) => added.riders.as_deref(),
            _ => None,
        })
        .flatten()
        .find_map(|rider| match rider {
            ast::ManaSpendingRider::DelayedTrigger(trigger) => Some(&**trigger),
            _ => None,
        })
}
