//! Triggered abilities and their event subjects (CR 603).
use super::*;

/// A trigger outside the reviewed forms, or one field of it no lowerer
/// reads: `trigger:<name>:<field>`.
pub(crate) fn trigger_field(name: &str, field: &str) -> Failure {
    unsupported("abilities.trigger", format!("trigger:{name}:{field}"))
}

/// CR 601.2a: the zone a spell is cast from, as printed. "Your" zones
/// are the zones of the player the reader passes; an owner the vocabulary
/// can't say, a library, or a position within a zone has none.
pub(crate) fn cast_origin(zone: &ast::ZoneRef) -> Option<kir::HistoryZone> {
    use ast::ZoneRefOwner as Owner;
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
        && let [untap @ ast::Effect::Variant104(untapped)] = steps.as_slice()
        && untapped.effect == ast::EffectVariant104Effect::Untap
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
