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
    effects: &[ast::Sentence],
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
                let first = sentence_index == 0
                    && step_index == 0
                    && sentence.bindings.as_ref().is_none_or(Vec::is_empty);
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
    effects: &[ast::Sentence],
) -> Result<(), Failure> {
    // The events whose first-step pronoun "it" is the source itself.
    let pattern = condition.pattern();
    let first_it_is_self = pattern.object_role().is_some()
        || *pattern == EventPattern::self_dies()
        || *pattern == EventPattern::self_enters()
        || matches!(pattern, EventPattern::Attacks { attacker } if *attacker == Pred::source())
        || matches!(pattern, EventPattern::DealsDamage { source, .. } if *source == Pred::source());
    validate_damage_sources(
        effects,
        DamageSourceBinding::Invocation { first_it_is_self },
    )
}

/// A trigger outside the reviewed forms, or one field of it no lowerer
/// reads: `trigger:<name>:<field>`.
pub(crate) fn trigger_field(name: &str, field: &str) -> Failure {
    unsupported("abilities.trigger", format!("trigger:{name}:{field}"))
}

/// One trigger field read through the narrower operand form its lowerer
/// takes; a shape that form does not hold rejects at that field.
/// The cast spell a `cast` trigger prints, when its caster is a player
/// relation and the spell prints only type and color terms (CR 601.2i).
pub(crate) fn cast_operands(cast: &ast::TriggerCast) -> Result<ast::ObjectFilter, Failure> {
    let field = |field| trigger_field("cast", field);
    selector(&cast.who).ok_or_else(|| field("who"))?;
    let ast::TriggerCastWhat::ObjectFilter(what) = cast.what.as_ref() else {
        return Err(field("what"));
    };
    let what = cast_object(what);
    if !type_terms_only(&what) {
        return Err(field("what"));
    }
    Ok(what)
}

/// CR 601.2i: the event of a reviewed `cast` trigger.
pub(crate) fn cast_trigger(cast: &ast::TriggerCast) -> Result<EventPattern, Failure> {
    let what = cast_operands(cast)?;
    if selector(&cast.who) == Some(true) {
        return Err(unsupported("trigger.who", "unsupported caster qualifier"));
    }
    let caster = match cast.who.as_ref() {
        ast::PlayerRef::You(_) => PlayerExpr::you(Context::Triggered),
        ast::PlayerRef::APlayer(_) => PlayerExpr::EachPlayer,
        ast::PlayerRef::AnOpponent(_) => PlayerExpr::EachOpponent,
        _ => return Err(unsupported("trigger.who", "unsupported caster relation")),
    };
    if cast.not_from.is_some() {
        return Err(unsupported(
            "trigger.cast.origin",
            "unsupported cast-origin predicate",
        ));
    }
    Ok(EventPattern::Cast {
        caster,
        spell: lower_type_predicate(&what, Some(ast::ObjectFilterCls::Spell), true, 0)?,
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
        EventPattern::BlockingPair {
            subject: kir::BlockingSubject::Attacker,
            blocker,
            ..
        } => Some(blocker),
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
            EventPattern::BlockingPair {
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

pub(crate) fn trigger_player_binding(condition: &TriggerCondition) -> PlayerBinding {
    if let Some(role) = kir::event_player_role(condition) {
        PlayerBinding::EventPlayer(role, condition.pattern().object_role())
    } else if condition
        .pattern()
        .supplies_player(kir::EventPlayerRole::DamagedPlayer)
    {
        PlayerBinding::DamageRecipient
    } else if matches!(condition.pattern(), EventPattern::GainsLife { .. }) {
        PlayerBinding::LifeGain
    } else if *condition.pattern() == EventPattern::opponent_creature_dies() {
        PlayerBinding::DeathController
    } else if let Some(role) = condition.pattern().object_role()
        && condition.pattern().object().is_some_and(|object| {
            object.0.contains(&Atom::ControlledBy {
                player: PlayerExpr::EachOpponent,
            })
        })
    {
        // CR 603.2, 608.2h: "a creature an opponent controls" names the
        // opponent who controlled it as the event occurred; "that player"
        // is that opponent.
        PlayerBinding::EventPlayer(kir::EventPlayerRole::ControllerOfEventObject, Some(role))
    } else if let Some(role) = condition.pattern().object_role() {
        PlayerBinding::EventObject(role)
    } else {
        PlayerBinding::Unbound
    }
}

/// CR 603.2, 608.2: the typed effects of a triggered ability, lowered once
/// against its event: a trigger quantity ("that much") only as a standalone
/// draw, every damage source bound to the invocation, then an audited
/// kernel procedure or the shared effect lowering.
pub(crate) fn triggered_effects(
    condition: &TriggerCondition,
    intervening: Option<&kir::Intervening>,
    effects: &[ast::Sentence],
    block: usize,
    program: &mut SpellProgram,
) -> Result<(), Failure> {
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
        && !matches!(effects, [ast::Sentence {bindings, steps, condition: None, condition_kind: None, ..}] if bindings.as_ref().is_none_or(Vec::is_empty)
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
    validate_trigger_damage_sources(condition, effects)?;
    let block_id = source_block(block)?;
    if let Some(instruction) =
        source_dies_nonland_destroy::instruction(condition, effects, intervening, block_id)
    {
        program.instructions.push(instruction);
    } else if *condition.pattern() == EventPattern::self_enters()
        && intervening == Some(&kir::Intervening::SourceCastByController)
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
            trigger_scope(condition),
            Context::Triggered,
        )?;
    }
    Ok(())
}
