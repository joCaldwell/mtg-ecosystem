//! Triggered abilities and their event subjects (CR 603).
use super::*;

// CR 120.2b/608.2h: the object specified by the instruction deals damage.
// An event/cost pronoun is not automatically this invocation's physical source.
// https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
#[derive(Clone, Copy)]
pub(crate) enum DamageSourceBinding {
    Spell,
    Invocation { first_it_is_self: bool },
}

pub(crate) fn validate_damage_sources(
    effects: &[Sentence],
    binding: DamageSourceBinding,
) -> Result<(), Failure> {
    /// Whether one step's damage source is bound; `first` is the first
    /// step of an unbound top-level first sentence; a mode's steps never
    /// are.
    fn bound(step: &ast::Effect, binding: DamageSourceBinding, first: bool) -> bool {
        match step {
            ast::Effect::Damage(damage) => match binding {
                DamageSourceBinding::Spell => {
                    matches!(damage.source.as_ref(), ast::ObjectRef::SelfObject(_))
                }
                DamageSourceBinding::Invocation { first_it_is_self } => {
                    !matches!(damage.source.as_ref(), ast::ObjectRef::It(_))
                        || first_it_is_self && first
                }
            },
            ast::Effect::Modal(modal) => modal
                .options
                .iter()
                .flat_map(|option| &option.effects)
                .flat_map(|sentence| &sentence.steps)
                .all(|step| bound(step, binding, false)),
            _ => true,
        }
    }
    let all_bound = effects
        .iter()
        .enumerate()
        .all(|(sentence_index, sentence)| {
            sentence.steps.iter().enumerate().all(|(step_index, step)| {
                let first = sentence_index == 0 && step_index == 0 && sentence.bindings.is_empty();
                bound(step, binding, first)
            })
        });
    if !all_bound {
        return Err(match binding {
            DamageSourceBinding::Spell => unsupported(
                "damage.source",
                "a spell must refer to its own spell source",
            ),
            DamageSourceBinding::Invocation { .. } => unsupported(
                "abilities.effects.source",
                "pronoun damage source requires a first-step proven invocation source",
            ),
        });
    }
    Ok(())
}

pub(crate) fn validate_trigger_damage_sources(
    condition: &TriggerCondition,
    effects: &[Sentence],
) -> Result<(), Failure> {
    // The events whose first-step pronoun "it" is the source itself.
    let pattern = condition.pattern();
    let first_it_is_self = pattern.object_role().is_some()
        || *pattern == EventPattern::self_dies()
        || matches!(pattern, EventPattern::Dies { object } if *object == Pred::source())
        || *pattern == EventPattern::self_enters()
        || matches!(pattern, EventPattern::Attacks { attacker } if *attacker == Pred::source())
        || matches!(pattern, EventPattern::DealsDamage { source, .. } if *source == Pred::source());
    validate_damage_sources(
        effects,
        DamageSourceBinding::Invocation { first_it_is_self },
    )
}

/// CR 700.4, 603.10a: a filtered creature death the reviewed row admits:
/// a creature you control, optionally another, nontoken or non-Spirit one.
fn creature_death(what: &TriggerObject) -> Option<(Pred, bool)> {
    match what {
        TriggerObject::Filter { filter: f, count }
            if fixed_one(count)
                && f.properties.is_none()
                && f.types == ["creature"]
                && f.control.as_deref() == Some("you")
                && f.non_subtypes.iter().all(|s| s == "Spirit")
                && f.non_subtypes.len() <= 1 =>
        {
            let mut atoms = vec![Atom::Type {
                kind: CardKind::Creature,
            }];
            atoms.extend(
                f.non_subtypes
                    .iter()
                    .map(|s| Atom::NotSubtype { subtype: s.clone() }),
            );
            atoms.push(Atom::ControlledBy {
                player: PlayerExpr::you(Context::Triggered),
            });
            if f.non_token {
                atoms.push(Atom::NotToken);
            }
            Some((Pred(atoms), f.other))
        }
        _ => None,
    }
}

/// A trigger outside the reviewed forms, or one field of it no lowerer
/// reads: `trigger:<name>:<field>`.
pub(crate) fn trigger_field(name: &str, field: &str) -> Failure {
    unsupported("abilities.trigger", format!("trigger:{name}:{field}"))
}

/// One trigger field read through the narrower operand form its lowerer
/// takes; a shape that form does not hold rejects at that field.
pub(crate) fn narrow_trigger<T: serde::de::DeserializeOwned>(
    value: &impl serde::Serialize,
    name: &str,
    field: &str,
) -> Result<T, Failure> {
    serde_json::from_value(archived(value)).map_err(|_| trigger_field(name, field))
}

/// CR 603.2: the reviewed trigger forms and the fields each reads. A trigger
/// outside them, or printing a field its form does not read (a controller,
/// occurrence, phase or cause qualifier), rejects at that field, so no
/// reviewed lowerer ever drops a printed qualifier.
///
/// | Trigger | Fields read |
/// | --- | --- |
/// | `deals-damage` | `what`, `combat`, `to` (required), `grouping` |
/// | `attacks`, `attacks-and-isnt-blocked` | `what` |
/// | `cast` | `who`, `what`, `notFrom` |
/// | `draws` | `who` |
/// | `phase` (no `firstEachTurn`) | `phase`, `whose` |
/// | `put-into-graveyard` | `what`, `from` (a zone name), `to` |
/// | `enters`, `dies`, `becomes-tapped`, `turned-face-up` | `what` |
/// | `any-of` | `events` (each read by its own form) |
pub(crate) fn reviewed_trigger(trigger: &ast::Trigger) -> Result<(), Failure> {
    use ast::Trigger as T;
    let name = trigger.name();
    let reads = |read: &[&str]| match trigger.unread(read) {
        Some(field) => Err(trigger_field(&name, &field)),
        None => Ok(()),
    };
    let object = |what: &ast::ObjectRef| narrow_trigger::<TriggerObject>(what, &name, "what");
    match trigger {
        T::DealsDamage(damage) => {
            reads(&["what", "combat", "to", "grouping"])?;
            damage
                .to
                .as_ref()
                .ok_or_else(|| trigger_field(&name, "to"))?;
            narrow_trigger::<SourceDamageObject>(&damage.what, &name, "what")?;
        }
        T::Attacks(attack) => {
            reads(&["what"])?;
            narrow_trigger::<SourceAttacker>(&attack.what, &name, "what")?;
        }
        T::AttacksAndIsntBlocked(attack) => {
            reads(&["what"])?;
            narrow_trigger::<SourceAttacker>(&attack.what, &name, "what")?;
        }
        T::Cast(cast) => {
            reads(&["who", "what", "notFrom"])?;
            cast_operands(cast)?;
        }
        T::Draws(draw) => {
            reads(&["who"])?;
            narrow_trigger::<PlayerSelector>(&draw.who, &name, "who")?;
        }
        T::Variant37(_) => reads(&["phase", "whose"])?,
        T::PutIntoGraveyard(put) => {
            reads(&["what", "from", "to"])?;
            if !archived(&put.from).is_string() {
                return Err(trigger_field(&name, "from"));
            }
            object(&put.what)?;
        }
        T::Enters(enters) => {
            reads(&["what"])?;
            object(&enters.what)?;
        }
        T::Dies(dies) => {
            reads(&["what"])?;
            object(&dies.what)?;
        }
        T::Variant25(tapped) if tapped.trigger == ast::TriggerVariant25Trigger::BecomesTapped => {
            reads(&["what"])?;
            object(&tapped.what)?;
        }
        T::Variant33(face_up) if face_up.trigger == ast::TriggerVariant33Trigger::TurnedFaceUp => {
            reads(&["what"])?;
            object(&face_up.what)?;
        }
        T::AnyOf(_) => reads(&["events"])?,
        _ => return Err(trigger_field(&name, "unlowered")),
    }
    Ok(())
}

/// The object a reviewed `enters` trigger names.
pub(crate) fn enters(trigger: &ast::Trigger) -> Option<TriggerObject> {
    match trigger {
        ast::Trigger::Enters(enters) if reviewed_trigger(trigger).is_ok() => {
            narrow_trigger(&enters.what, "enters", "what").ok()
        }
        _ => None,
    }
}

/// The object a reviewed `dies` trigger names.
pub(crate) fn dies(trigger: &ast::Trigger) -> Option<TriggerObject> {
    match trigger {
        ast::Trigger::Dies(dies) if reviewed_trigger(trigger).is_ok() => {
            narrow_trigger(&dies.what, "dies", "what").ok()
        }
        _ => None,
    }
}

/// The caster, cast object and excluded origin a `cast` trigger prints.
fn cast_operands(
    cast: &ast::TriggerCast,
) -> Result<(PlayerSelector, SourceTypeFilter, Option<serde_json::Value>), Failure> {
    Ok((
        narrow_trigger(&cast.who, "cast", "who")?,
        narrow_trigger(&cast.what, "cast", "what")?,
        cast.not_from.as_deref().map(archived),
    ))
}

/// CR 601.2i: the event of a reviewed `cast` trigger.
pub(crate) fn cast_trigger(cast: &ast::TriggerCast) -> Result<EventPattern, Failure> {
    let (who, what, not_from) = cast_operands(cast)?;
    cast_event(&who, &what, not_from.as_ref())
}

pub(crate) fn cast_event(
    who: &PlayerSelector,
    what: &SourceTypeFilter,
    not_from: Option<&serde_json::Value>,
) -> Result<EventPattern, Failure> {
    if who.selection_id.is_some() || who.of.is_some() {
        return Err(unsupported("trigger.who", "unsupported caster qualifier"));
    }
    let caster = match who.player.as_str() {
        "you" => PlayerExpr::you(Context::Triggered),
        "a-player" => PlayerExpr::EachPlayer,
        "an-opponent" => PlayerExpr::EachOpponent,
        _ => return Err(unsupported("trigger.who", "unsupported caster relation")),
    };
    if not_from.is_some() {
        return Err(unsupported(
            "trigger.cast.origin",
            "unsupported cast-origin predicate",
        ));
    }
    Ok(EventPattern::Cast {
        caster,
        spell: lower_type_predicate(what, Some("spell"), true, 0)?,
        nth: None,
        targets_source: false,
        target: Pred::default(),
    })
}

/// CR 201.5, 700.7, 603.2: the trigger's bindings, and whether its event object is
/// the source itself ("when this creature enters").
pub(crate) fn trigger_scope(condition: &TriggerCondition) -> Scope {
    let player = trigger_player_binding(condition);
    // The pattern of the object the event role names: a blocked-by trigger
    // names the blocker, though its matched object is the attacker.
    let object = match condition.pattern() {
        EventPattern::BlockedByCreature { blocker, .. } => Some(blocker),
        pattern => pattern.object(),
    };
    let event_is_source = player.event_object_role().is_some()
        && object.is_some_and(|object| {
            object.0.contains(&Atom::Is {
                object: Ref::Source,
            })
        });
    let event_types = object.map_or(0, |object| {
        object
            .0
            .iter()
            .flat_map(|atom| match atom {
                Atom::Type { kind } => std::slice::from_ref(kind),
                Atom::AnyType { kinds } => kinds.as_slice(),
                _ => &[],
            })
            .fold(0u8, |bits, kind| bits | 1 << kind.card_type_index())
    });
    // CR 201.5, 700.7: a source the condition names besides its event object
    // ("a spell that targets this creature", "this creature becomes blocked
    // by a creature") is a candidate for a later bare "it". "Another"
    // excludes the source rather than naming it.
    let named = |pred: &Pred| {
        pred.0.contains(&Atom::Is {
            object: Ref::Source,
        })
    };
    let source_named = !event_is_source
        && match condition.pattern() {
            EventPattern::Cast { targets_source, .. } => *targets_source,
            EventPattern::BlockedByCreature {
                attacker: other, ..
            }
            | EventPattern::BlocksCreature {
                attacker: other, ..
            } => named(other),
            _ => false,
        };
    Scope {
        event_is_source,
        event_types,
        source_named,
        ..player.into()
    }
}

/// [`trigger_scope`] for a trigger whose condition names the source apart
/// from its event object, when that clause is attached after the effects
/// lower ("a spell that targets this creature", CR 115.1, 601.2c).
pub(crate) fn trigger_scope_naming_source(condition: &TriggerCondition, names: bool) -> Scope {
    let mut scope = trigger_scope(condition);
    scope.source_named |= names && !scope.event_is_source;
    scope
}

pub(crate) fn trigger_player_binding(condition: &TriggerCondition) -> PlayerBinding {
    if let Some(role) = kir::event_player_role(condition) {
        PlayerBinding::EventPlayer(role, condition.pattern().object_role())
    } else if matches!(condition.pattern(), EventPattern::DealsDamage { .. }) {
        PlayerBinding::DamageRecipient
    } else if matches!(condition.pattern(), EventPattern::GainsLife { .. }) {
        PlayerBinding::LifeGain
    } else if *condition.pattern() == EventPattern::opponent_creature_dies() {
        PlayerBinding::DeathController
    } else if let Some(role) = condition.pattern().object_role() {
        PlayerBinding::EventObject(role)
    } else {
        PlayerBinding::Unbound
    }
}

pub(crate) fn lower_trigger(
    trigger: &ast::Trigger,
    effects: &[Sentence],
    intervening: Option<&SourceCondition>,
    block: usize,
    names_source: bool,
) -> Result<TriggeredAbility, Failure> {
    reviewed_trigger(trigger)?;
    if let Some(ability) = land_entry_gain_life::lower(trigger, effects, intervening, block)? {
        return Ok(ability);
    }
    // The archive reference-binding object is diagnostic/nonexecutable. This
    // Rust semantic binder consumes the complete typed AST instead: "other"
    // excludes this exact source incarnation (CR 201.5), and the exact disjoint
    // union [this creature dies OR another creature dies] is every creature
    // death, once per actual move. It does not bind an unused event pronoun.
    // ETB checks the resulting battlefield; dies checks the prior battlefield
    // (CR 603.6a/603.10/700.4). Runtime captures those event/source facts.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
    let creature_dies = match trigger {
        ast::Trigger::Dies(_) => {
            dies(trigger)
                .as_ref()
                .and_then(creature_death)
                .map(|(mut pred, other)| {
                    if other {
                        pred.0.push(Atom::IsNot {
                            object: Ref::Source,
                        });
                    }
                    pred
                })
        }
        ast::Trigger::AnyOf(any) => match any.events.as_slice() {
            [first, second]
                if dies(first).is_some_and(|what| is_source_creature(&what))
                    && dies(second).is_some() =>
            {
                match dies(second).as_ref().and_then(creature_death) {
                    // This creature or another creature you control: every
                    // creature you control.
                    Some((pred, true)) if pred.0.len() == 2 => Some(pred),
                    Some(_) => return Err(unsupported("trigger", "non-disjoint dies union")),
                    None => None,
                }
            }
            _ => None,
        },
        _ => None,
    };
    fn draws_quantity(step: &ast::Effect) -> bool {
        match step {
            ast::Effect::Draw(draw) => matches!(draw.amount.as_ref(), ast::Amount::ThatMuch(_)),
            ast::Effect::Modal(modal) => modal
                .options
                .iter()
                .flat_map(|option| &option.effects)
                .flat_map(|sentence| &sentence.steps)
                .any(draws_quantity),
            _ => false,
        }
    }
    if effects.iter().flat_map(|s| &s.steps).any(draws_quantity)
        && !matches!(effects, [Sentence {bindings, steps, condition: None, condition_kind: None, ..}] if bindings.is_empty()
            && matches!(steps.as_slice(), [ast::Effect::Draw(draw)] if matches!(draw.amount.as_ref(), ast::Amount::ThatMuch(_))))
    {
        // Prior effects may produce another quantity. This finite binder only
        // proves the standalone trigger-quantity reference; it never guesses
        // the antecedent of "that much" in an arbitrary instruction sequence.
        return Err(unsupported(
            "effects.draw",
            "damage quantity requires a standalone draw sentence",
        ));
    }
    let you = || PlayerExpr::you(Context::Triggered);
    let creature = || {
        Pred(vec![Atom::Type {
            kind: CardKind::Creature,
        }])
    };
    use ast::Trigger as T;
    let name = trigger.name();
    let to = |damage: &ast::TriggerDealsDamage| damage.to.as_deref().map(archived);
    let pattern = match trigger {
        T::DealsDamage(damage)
            if damage.combat == Some(true)
                && damage.grouping.is_none()
                && to(damage) == Some(serde_json::json!("any")) =>
        {
            EventPattern::DealsDamage {
                source: lower_damage_subject(&narrow_trigger(&damage.what, &name, "what")?)?,
                combat: true,
                recipient: PlayerExpr::EachPlayer,
            }
        }
        T::DealsDamage(damage)
            if damage.combat.is_none()
                && damage.grouping.is_none()
                && to(damage) == Some(serde_json::json!({"player":"an-opponent"})) =>
        {
            EventPattern::DealsDamage {
                source: lower_damage_subject(&narrow_trigger(&damage.what, &name, "what")?)?,
                combat: false,
                recipient: PlayerExpr::EachOpponent,
            }
        }
        T::Attacks(attack) => EventPattern::Attacks {
            attacker: lower_attack_subject(&narrow_trigger(&attack.what, &name, "what")?)?,
        },
        T::Cast(cast) => cast_trigger(cast)?,
        T::AttacksAndIsntBlocked(attack) => EventPattern::AttacksUnblocked {
            attacker: lower_attack_subject(&narrow_trigger(&attack.what, &name, "what")?)?,
        },
        T::Draws(draw) => {
            let who: PlayerSelector = narrow_trigger(&draw.who, &name, "who")?;
            let player = match (who.player.as_str(), &who.selection_id, &who.of) {
                ("you", None, None) => you(),
                ("an-opponent", None, None) => PlayerExpr::EachOpponent,
                ("a-player", None, None) => PlayerExpr::EachPlayer,
                _ => return Err(unsupported("trigger.who", "unsupported drawing player")),
            };
            EventPattern::Draws { player, nth: None }
        }
        T::Variant37(phase) => {
            let step = match archived(&phase.phase).as_str() {
                Some("upkeep") => BeginningStep::Upkeep,
                Some("draw-step") => BeginningStep::Draw,
                Some("end-step") => BeginningStep::End,
                // CR 507.1, 511.1: the beginning and end of combat steps.
                Some("combat") => BeginningStep::BeginningOfCombat,
                Some("end-of-combat") => BeginningStep::EndOfCombat,
                // CR 505.1a: the main phase before combat, and the one after
                // the turn's only combat phase.
                Some("precombat-main") => BeginningStep::PrecombatMain,
                Some("postcombat-main" | "second-main") => BeginningStep::PostcombatMain,
                _ => {
                    return Err(unsupported(
                        "abilities.trigger.phase",
                        "unsupported beginning step",
                    ));
                }
            };
            let active = match archived(&phase.whose).as_str() {
                Some("your") => you(),
                Some("each-player") => PlayerExpr::EachPlayer,
                Some("each-opponent") => PlayerExpr::EachOpponent,
                _ => {
                    return Err(unsupported(
                        "abilities.trigger.whose",
                        "unsupported turn relation",
                    ));
                }
            };
            EventPattern::StepBegins { step, active }
        }
        T::Dies(_)
            if matches!(dies(trigger), Some(TriggerObject::Filter { filter, count })
                if fixed_one(&count) && filter.properties.is_none() && filter.types == ["creature"]
                    && filter.control.as_deref() == Some("opponent") && !filter.other
                    && !filter.non_token && filter.non_subtypes.is_empty()) =>
        {
            EventPattern::opponent_creature_dies()
        }
        _ if creature_dies.is_some() => EventPattern::Dies {
            object: creature_dies.clone().unwrap_or_default(),
        },
        T::Enters(_) if matches!(enters(trigger), Some(TriggerObject::This { noun }) if noun == "enchantment") => {
            EventPattern::self_enters()
        }
        T::Dies(_) if dies(trigger).is_some_and(|what| is_source_creature(&what)) => {
            EventPattern::self_dies()
        }
        T::Enters(_) if enters(trigger).is_some_and(|what| is_source_creature(&what)) => {
            EventPattern::self_enters()
        }
        T::Enters(_) if enters(trigger).is_some_and(|what| is_other_creature(&what)) => {
            EventPattern::other_creature_enters()
        }
        // CR 700.4: this creature or another creature dying is every
        // creature dying, once per actual move.
        T::AnyOf(any)
            if any.events.len() == 2
                && any
                    .events
                    .iter()
                    .filter(|event| dies(event).is_some_and(|what| is_source_creature(&what)))
                    .count()
                    == 1
                && any
                    .events
                    .iter()
                    .filter(|event| dies(event).is_some_and(|what| is_other_creature(&what)))
                    .count()
                    == 1 =>
        {
            EventPattern::Dies { object: creature() }
        }
        _ => {
            return Err(unsupported(
                "abilities.trigger",
                "unsupported complete event/source/other/alternative trigger binding",
            ));
        }
    };
    let mut condition = TriggerCondition::on(pattern);
    validate_trigger_damage_sources(&condition, effects)?;
    let pattern = condition.pattern().clone();
    let mut program = SpellProgram {
        optional_additional_costs: vec![],
        additional_sacrifice: None,
        timing: SpellTiming::Instant,
        resolution: SpellResolution::Instructions,
        functioning_zone: FunctioningZone::Stack,
        optional_target: false,
        variable_target_count: None,
        targets: vec![],
        instructions: vec![],
    };
    if let Some(instruction) = source_dies_nonland_destroy::instruction(
        &condition,
        effects,
        intervening,
        source_block(block)?,
    ) {
        program.instructions.push(instruction);
    } else if pattern == EventPattern::self_enters()
        && matches!(intervening, Some(SourceCondition::WasCast { .. }))
        && let [
            Sentence {
                bindings,
                steps,
                condition: None,
                condition_kind: None,
                ..
            },
        ] = effects
        && bindings.is_empty()
        && let [untap @ ast::Effect::Variant105(untapped)] = steps.as_slice()
        && untapped.effect == ast::EffectVariant105Effect::Untap
        && untap.unread(&["what"]).is_none()
        && archived(&untapped.what)
            == serde_json::json!({"ref":"all","filter":{"types":["land"],"control":"you"}})
    {
        program
            .instructions
            .push(Instruction::untap_lands_you_control(
                kir::Context::Triggered,
                source_block(block)?,
            ));
    } else if let Some(instruction) = controller_library::lower_cast_opponent_damage(
        &condition,
        effects,
        source_block(block)?,
        &mut program,
    )? {
        program.instructions.push(instruction);
    } else {
        append_spell_effects(
            &mut program,
            effects,
            block,
            &mut BTreeMap::new(),
            trigger_scope_naming_source(&condition, names_source),
            Context::Triggered,
        )?;
    }
    let intervening_if = intervening_condition(Some(trigger), &pattern, intervening)?;
    condition = TriggerCondition::Event {
        pattern,
        intervening_if: intervening_if.map(|i| i.condition()),
        once_each_turn: false,
        your_turn: false,
    };
    Ok(TriggeredAbility {
        modal: None,
        functioning_zone: FunctioningZone::Battlefield,
        condition,
        program,
    })
}

/// CR 603.4: the reviewed intervening "if" clauses, each against the events
/// it was reviewed for. `trigger` is the typed trigger when one decoded.
pub(crate) fn intervening_condition(
    trigger: Option<&ast::Trigger>,
    pattern: &EventPattern,
    intervening: Option<&SourceCondition>,
) -> Result<Option<kir::Intervening>, Failure> {
    Ok(match intervening {
        None => None,
        Some(SourceCondition::WasCast { what, by })
            if *pattern == EventPattern::self_enters()
                && *what == serde_json::json!({"ref":"it"})
                && by.player == "you"
                && by.of.is_none()
                && by.selection_id.is_none() =>
        {
            Some(kir::Intervening::SourceCastByController)
        }
        Some(SourceCondition::Control {
            who,
            what: TriggerObject::Filter { filter, count },
        }) if matches!(trigger.and_then(enters), Some(TriggerObject::This { noun }) if noun == "enchantment")
            && who.player == "you" =>
        {
            Some(kir::Intervening::ControllerHasCreatureWithPower {
                minimum_power: power_entry_draw::minimum_power(filter, count)?,
            })
        }
        Some(SourceCondition::CardsInHand { who, comparison })
            if (*pattern == EventPattern::self_dies()
                || matches!(pattern, EventPattern::StepBegins { .. }))
                && who.player == "you"
                && who.selection_id.is_none()
                && who.of.is_none()
                && comparison.op == "eq"
                && comparison.value.amount == "fixed"
                && comparison.value.value == 0 =>
        {
            Some(kir::Intervening::ControllerHandEmpty)
        }
        Some(SourceCondition::Status {
            what: TriggerObject::This { noun },
            status,
        }) if matches!(pattern, EventPattern::StepBegins { .. })
            && matches!(
                noun.as_str(),
                "artifact" | "creature" | "enchantment" | "permanent"
            ) =>
        {
            Some(kir::Intervening::SourceTapped {
                tapped: *status == TapStatus::Tapped,
            })
        }
        _ => {
            return Err(unsupported(
                "abilities.condition",
                "unsupported complete intervening-if condition",
            ));
        }
    })
}
