use super::*;
use mtg_contracts::kir::EventAct;

pub(super) fn activation(
    costs: &[ast::Cost],
    effects: &[ast::Sentence],
    timing: SpellTiming,
    block: usize,
    printed: costs::PrintedCosts<'_>,
    vars: &VarIds,
) -> Result<ActivatedAbility, Failure> {
    let mut ability = activation_header(costs, timing, printed)?;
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
    Ok(ActivatedAbility {
        keyword: None,
        name: None,
        modal: None,
        cost_changes: vec![],
        functioning_zone,
        restriction: None,
        price: cost.into(),
        program: SpellProgram::instructions(timing),
    })
}

/// CR 603.8: a state trigger of a permanent ("When this has four or more
/// page counters on it, ..."). Its condition is read as a static rule's is,
/// over the current game with its controller as "you"; it has no event, so
/// its effects read no event role, and no intervening "if".
fn state_trigger(
    state: &ast::TriggerState,
    effects: &[ast::Sentence],
    intervening: Option<(&ast::Condition, &[crate::resolution::RefEntry])>,
    block: usize,
    vars: &VarIds,
) -> Result<TriggeredAbility, Failure> {
    let reject = |what: &str| unsupported("compose.block", format!("trigger:state:{what}"));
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

/// CR 603.2, 603.4: a triggered ability: its event ([`events::pattern`]), or
/// the alternatives of it that function from the given zone, its intervening
/// clause ([`events::intervening`]) and its effects, lowered once against that
/// event. A discard of this card triggers from the graveyard (CR 702.29c).
pub(super) fn trigger(
    card: &Card<'_>,
    (trigger, zone, each): (&ast::Trigger, Option<FunctioningZone>, bool),
    effects: &[ast::Sentence],
    condition: Option<(&ast::Condition, &[crate::resolution::RefEntry])>,
    block: usize,
    vars: &VarIds,
) -> Result<TriggeredAbility, Failure> {
    // CR 603.8: a state trigger names no event to qualify.
    if let Some(state) = events::state(trigger) {
        return state_trigger(state, effects, condition, block, vars);
    }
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
    let events::Watched {
        event: mut pattern,
        gate,
        ordinal,
    } = events::pattern(card, trigger, each)?;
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
    if gate.is_some() && condition.is_some() {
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
        match_if: gate.or(ordinal),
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
    let functioning_zone = functioning_zone?;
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

/// What a trigger's printed limit asks (CR 603.2).
#[derive(Clone, Copy)]
pub(super) struct Limit {
    /// At most one triggering per source incarnation each turn.
    pub once: bool,
    /// CR 603.2c: "one or more", read of each one: the first of a turn is the
    /// same.
    pub each: bool,
}

/// "This ability triggers only once each turn"; other counts or periods
/// reject by name.
pub(super) fn trigger_limit(ability: &ast::AbilityTriggered) -> Result<Limit, Failure> {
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
    let grouped = |one: &ast::Happened| {
        one.together.is_some()
            && !matches!(
                one.act,
                ast::HappenedAct::Attacks | ast::HappenedAct::DeclaresAttack
            )
    };
    let each = once
        && crate::resolution::printed_events::happened(&ability.trigger)
            .iter()
            .any(|(_, one)| grouped(one));
    Ok(Limit { once, each })
}

/// CR 113.6, 603.7a: refuse the default battlefield zone on a spell card.
/// A delayed trigger must be created by resolution.
/// CR 603.2c: a grouped event capped at once each turn has the same first
/// occurrence as its per-object form. A condition or an event subject read
/// can distinguish the occurrences and precludes that fold.
pub(super) fn finish_printed_trigger(
    ability: &mut TriggeredAbility,
    Limit { once, each }: Limit,
    action_once: bool,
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
    if each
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
