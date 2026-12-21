//! Triggered abilities and their event subjects (CR 603).
use super::*;

/// A trigger outside the reviewed forms, or one field of it no lowerer
/// reads: `trigger:<name>:<field>`.
pub(crate) fn trigger_field(name: &str, field: &str) -> Failure {
    unsupported("abilities.trigger", format!("trigger:{name}:{field}"))
}

/// One trigger field read through the narrower operand form its lowerer
/// takes; a shape that form does not hold rejects at that field.
/// The frozen spell predicate and player relation a cast trigger prints
/// (CR 601.2i).
pub(crate) fn cast_operands(cast: &ast::TriggerCast) -> Result<Pred, Failure> {
    let field = |field| trigger_field("cast", field);
    selector(&cast.who).ok_or_else(|| field("who"))?;
    match cast.what.as_ref() {
        ast::TriggerCastWhat::ObjectFilter(what) => lower_cast_filter(&cast_object(what)),
        // CR 113.6k, 601.2i: this source's own cast, from the stack.
        ast::TriggerCastWhat::ObjectRef(object)
            if matches!(object.as_ref(), ast::ObjectRef::This(this) if this.noun == "spell")
                && matches!(cast.who.as_ref(), ast::PlayerRef::You(_))
                && crate::references::names_source(object) =>
        {
            Ok(Pred::source())
        }
        _ => Err(field("what")),
    }
}

/// CR 601.2i: the event of a reviewed `cast` trigger.
pub(crate) fn cast_trigger(
    cast: &ast::TriggerCast,
    context: Context,
) -> Result<EventPattern, Failure> {
    let spell = cast_operands(cast)?;
    let caster = event_caster(&cast.who, context)?;
    // CR 601.2a: "your" zones are the ability controller's, whoever casts.
    let zone = |zone: &Option<Box<ast::ZoneRef>>, field| {
        zone.as_deref()
            .map(|zone| cast_origin(zone).ok_or_else(|| trigger_field("cast", field)))
            .transpose()
    };
    let (from, not_from) = (zone(&cast.from, "from")?, zone(&cast.not_from, "notFrom")?);
    if from.is_some() && not_from.is_some() {
        return Err(trigger_field("cast", "notFrom"));
    }
    Ok(EventPattern::Cast {
        caster,
        spell,
        targets_source: false,
        target: Pred::default(),
        from,
        not_from,
    })
}

/// CR 116.2a, 305.4: the event of a reviewed `plays` trigger. The played
/// land is matched as the permanent it became, so its printed filter is an
/// entering-object filter. Glossary "Play" 2: playing "a card" is playing
/// it as a land or casting it, so that class is either event; a copy of a
/// card that is cast is a spell and not a card (CR 108.2, 707.12).
pub(crate) fn plays_trigger(plays: &ast::TriggerPlays) -> Result<EventPattern, Failure> {
    let field = |field| trigger_field("plays", field);
    let ast::TriggerCastWhat::ObjectFilter(what) = plays.what.as_ref() else {
        return Err(field("what"));
    };
    let what = cast_object(what);
    let card = match what.cls {
        None => false,
        Some(ast::ObjectFilterCls::Card) if present_fields(&what) == ["cls"] => true,
        Some(_) => return Err(field("what")),
    };
    // CR 305.4: "your" zones are the ability controller's.
    let zone = |zone: &Option<Box<ast::ZoneRef>>, name| {
        zone.as_deref()
            .map(|zone| cast_origin(zone).ok_or_else(|| field(name)))
            .transpose()
    };
    let (from, not_from) = (
        zone(&plays.from, "from")?,
        zone(&plays.not_from, "notFrom")?,
    );
    if from.is_some() && not_from.is_some() {
        return Err(field("notFrom"));
    }
    let player = event_caster(&plays.who, Context::Triggered)?;
    if !card {
        return Ok(EventPattern::LandPlayed {
            player,
            land: lower_event_filter(&what)?,
            from,
            not_from,
        });
    }
    Ok(EventPattern::AnyOf {
        first: Box::new(EventPattern::LandPlayed {
            player: player.clone(),
            land: Pred::default(),
            from,
            not_from,
        }),
        second: Box::new(EventPattern::Cast {
            caster: player,
            spell: move_subject(&what, false).ok_or_else(|| field("what"))?,
            targets_source: false,
            target: Pred::default(),
            from,
            not_from,
        }),
    })
}

/// CR 601.2a: the zone a spell is cast from, as printed. "Your" zones
/// are the zones of the player the reader passes; an owner the vocabulary
/// can't say, a library, or a position within a zone has none.
pub(crate) fn cast_origin(zone: &ast::ZoneRef) -> Option<kir::HistoryZone> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    if zone.position.is_some() || zone.depth.is_some() {
        return None;
    }
    Some(match (zone.zone, zone.owner.as_deref()) {
        (ast::Zone::Hand, Some(Owner::Your)) => kir::HistoryZone::OwnHand,
        (ast::Zone::Graveyard, Some(Owner::Your)) => kir::HistoryZone::OwnGraveyard,
        (ast::Zone::Hand, None | Some(Owner::Any)) => kir::HistoryZone::Hand,
        (ast::Zone::Graveyard, None | Some(Owner::Any)) => kir::HistoryZone::Graveyard,
        (ast::Zone::Exile, None) => kir::HistoryZone::Exile,
        (ast::Zone::Command, None) => kir::HistoryZone::Command,
        _ => return None,
    })
}

/// CR 707.10: the event of a reviewed `copy` trigger: a player puts a copy
/// of a spell matching the cast filter onto the stack.
pub(crate) fn copy_trigger(copy: &ast::TriggerCopy) -> Result<EventPattern, Failure> {
    Ok(EventPattern::Copy {
        copier: event_caster(&copy.who, Context::Triggered)?,
        spell: lower_cast_filter(&copy.what)?,
    })
}

/// CR 601.2, 707.10, 305.1: "you", "a player" or "an opponent" who casts
/// or copies the spell, or plays the land.
fn event_caster(who: &ast::PlayerRef, context: Context) -> Result<PlayerExpr, Failure> {
    if selector(who) == Some(true) {
        return Err(unsupported("trigger.who", "unsupported caster qualifier"));
    }
    match who {
        ast::PlayerRef::You(_) => Ok(PlayerExpr::you(context)),
        ast::PlayerRef::APlayer(_) => Ok(PlayerExpr::EachPlayer),
        ast::PlayerRef::AnOpponent(_) => Ok(PlayerExpr::opponents(context)),
        _ => Err(unsupported("trigger.who", "unsupported caster relation")),
    }
}

/// CR 201.5, 700.7, 603.2: the trigger's event roles, and whether its event
/// object is the source itself ("when this creature enters").
pub(crate) fn trigger_scope(condition: &TriggerCondition) -> Scope {
    // CR 603.8: a state trigger has no event, so it supplies no roles.
    let event = condition.event().map(EventRoles::of).unwrap_or_default();
    Scope {
        event,
        event_is_source: event.has_source_object(),
        ..Scope::default()
    }
}

/// CR 603.2, 608.2: the typed effects of a triggered ability, lowered once
/// against its event, with every damage source bound to the invocation,
/// using an audited kernel procedure or the shared effect lowering.
pub(crate) fn triggered_effects(
    condition: &TriggerCondition,
    intervening: Option<&kir::Cond>,
    effects: &[ast::Sentence],
    block: usize,
    program: &mut SpellProgram,
    vars: &VarIds,
) -> Result<(), Failure> {
    let block_id = source_block(block)?;
    let taps_for_mana = condition.event().is_some_and(EventPattern::taps_for_mana);
    if taps_for_mana
        && effects
            .iter()
            .flat_map(|s| &s.steps)
            .any(|step| matches!(step, ast::Effect::AddMana(_)))
        && !matches!(effects, [ast::Sentence { steps, bindings, condition: None, condition_kind: None, .. }]
            if matches!(steps.as_slice(), [ast::Effect::AddMana(_)])
                && bindings.as_ref().is_none_or(Vec::is_empty))
    {
        return Err(trigger_field("mana-production", "immediate-body"));
    }
    if condition.event() == Some(&EventPattern::self_enters())
        && intervening == Some(&kir::HistoryQuery::own_cast().compare(kir::Cmp::AtLeast, 1.into()))
        && let [
            ast::Sentence {
                bindings,
                steps,
                condition: None,
                condition_kind: None,
                ..
            },
        ] = effects
        && bindings.as_ref().is_none_or(Vec::is_empty)
        && let [untap @ ast::Effect::Variant105(untapped)] = steps.as_slice()
        && untapped.effect == ast::EffectVariant105Effect::Untap
        && untap.first_unread_field(&["what"]).is_none()
        && matches!(untapped.what.as_ref(), ast::ObjectRef::All(all)
            if present_fields(&all.filter) == ["types", "control"]
                && strings(&all.filter.types) == ["land"]
                && all.filter.control == Some(ast::ObjectFilterControl::You))
    {
        program
            .instructions
            .push(Instruction::untap_lands_you_control(
                kir::Context::Triggered,
                block_id,
            ));
    } else if let Some(instruction) =
        controller_library::lower_cast_opponent_damage(condition, effects, block_id, program)?
    {
        program.instructions.push(instruction);
    } else {
        append_spell_effects(
            program,
            effects,
            block,
            &mut BTreeMap::new(),
            Scope {
                own_zone_source: condition
                    .event()
                    .is_some_and(|event| crate::compose::graveyard_source(event, effects)),
                ..trigger_scope(condition)
            },
            Context::Triggered,
            vars,
        )?;
    }
    if taps_for_mana && !program.targets.is_empty() {
        return Err(trigger_field("mana-production", "targets"));
    }
    Ok(())
}

/// CR 700.2, 608.2c: a later chosen mode of a modal trigger, appended to the
/// selection's program above the modes before it, whose targets and
/// instructions its references never reach.
pub(crate) fn append_triggered_mode(
    condition: &TriggerCondition,
    effects: &[ast::Sentence],
    block: usize,
    program: &mut SpellProgram,
    vars: &VarIds,
) -> Result<(), Failure> {
    let floor = Floor {
        targets: program.targets.len(),
        instructions: program.instructions.len(),
    };
    append_spell_effects(
        program,
        effects,
        block,
        &mut BTreeMap::new(),
        Scope {
            own_zone_source: condition
                .event()
                .is_some_and(|event| crate::compose::graveyard_source(event, effects)),
            floor,
            ..trigger_scope(condition)
        },
        Context::Triggered,
        vars,
    )
}
