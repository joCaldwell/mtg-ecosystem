//! Shared lowering for audited kernel effects and their trigger operands.
use super::*;
use serde_json::{Value, json};

pub(crate) mod controller_library {
    use super::*;
    // Match both directions: an edited AST must not erase a printed lookup,
    // and an injected lookup cannot borrow a different printed effect.
    pub(crate) fn lower_cast_opponent_damage(
        condition: &TriggerCondition,
        effects: &[Sentence],
        block: u32,
        program: &mut SpellProgram,
    ) -> Result<Option<Instruction>, Failure> {
        // Trigger lowering has already bound the damage source to the invocation.
        let EventPattern::Cast { caster, spell, .. } = condition.pattern() else {
            return Ok(None);
        };
        if !caster.is_you() || !matches!(spell.0.as_slice(), [Atom::Color { .. }]) {
            return Ok(None);
        }
        let [
            Sentence {
                bindings,
                steps,
                condition: None,
                condition_kind: None,
                ..
            },
        ] = effects
        else {
            return Ok(None);
        };
        let [effect] = steps.as_slice() else {
            return Ok(None);
        };
        let Some(ast::EffectDamage {
            optional: None,
            decided_by: None,
            starting_with: None,
            for_each: None,
            for_each_beyond: None,
            for_each_vote: None,
            duration: None,
            amount,
            to,
            unpreventable: None,
            excess_to: None,
            ..
        }) = effect.damage()
        else {
            return Ok(None);
        };
        let ast::DamageTarget::Player(to) = to.as_ref() else {
            return Ok(None);
        };
        let ast::PlayerRef::TargetOpponent(target) = to.r#ref.as_ref() else {
            return Ok(None);
        };
        if !bindings.is_empty()
            || target.count.is_some()
            || target.up_to.is_some()
            || target.random.is_some()
        {
            return Ok(None);
        }
        let selection = target
            .selection_id
            .as_deref()
            .filter(|id| !id.is_empty())
            .ok_or_else(|| unsupported("damage.target", "missing bound opponent occurrence"))?;
        let slot = bind_target(
            program,
            &mut BTreeMap::new(),
            selection,
            TargetDomain::OpponentPlayer,
        )?;
        Ok(Some(Instruction::act(
            Verb::Damage {
                source: Ref::Source,
                to: kir::DamageTo::Ref {
                    who: Ref::Target { slot },
                },
                amount: kir::Amount::Fixed {
                    value: fixed_positive_amount(amount)?,
                },
            },
            block,
        )))
    }
}
pub(crate) mod source_dies_nonland_destroy {
    use super::*;
    fn selection() -> Value {
        json!({"ref":"all","filter":{"nonTypes":["land"],"cls":"permanent"}})
    }

    pub(crate) fn instruction(
        condition: &TriggerCondition,
        effects: &[Sentence],
        intervening: Option<&SourceCondition>,
        block: u32,
    ) -> Option<Instruction> {
        let [
            Sentence {
                condition: None,
                condition_kind: None,
                bindings,
                steps,
                ..
            },
        ] = effects
        else {
            return None;
        };
        if *condition.pattern() == EventPattern::self_dies()
            && intervening.is_none()
            && bindings.is_empty()
            && matches!(steps.as_slice(),
            [destroy @ ast::Effect::Destroy(destroyed)]
                if destroy.unread(&["what", "regenerationForbidden"]).is_none()
                    && destroyed.regeneration_forbidden.is_some()
                    && archived(&destroyed.what) == selection())
        {
            Some(sweep(block))
        } else {
            None
        }
    }

    /// CR 701.8, 701.19c: destroy every nonland permanent; none regenerates.
    fn sweep(block: u32) -> Instruction {
        Instruction::act(
            Verb::Destroy {
                what: ObjectSet::NonlandPermanents.kernel(Context::Triggered),
                regeneration_forbidden: true,
            },
            block,
        )
    }
}
pub(crate) mod land_entry_gain_life {
    use super::*;
    pub(crate) fn lower(
        trigger: &ast::Trigger,
        effects: &[Sentence],
        intervening: Option<&SourceCondition>,
        block: usize,
    ) -> Result<Option<TriggeredAbility>, Failure> {
        if !matches!(super::triggers::enters(trigger), Some(TriggerObject::This { noun }) if noun == "land")
        {
            return Ok(None);
        }
        let [
            Sentence {
                bindings,
                steps,
                condition: None,
                condition_kind: None,
                ..
            },
        ] = effects
        else {
            return Ok(None);
        };
        let [step] = steps.as_slice() else {
            return Ok(None);
        };
        let ast::Effect::Variant99(life) = step else {
            return Ok(None);
        };
        let ast::EffectVariant99 {
            optional: None,
            decided_by: None,
            starting_with: None,
            for_each: None,
            for_each_beyond: None,
            for_each_vote: None,
            duration: None,
            effect: ast::ReplacementEventVariant4Event::GainLife,
            who,
            amount,
        } = life.as_ref()
        else {
            return Ok(None);
        };
        if intervening.is_some()
            || !bindings.is_empty()
            || !matches!(who.as_ref(), ast::PlayerRef::You(_))
        {
            return Err(unsupported(
                "abilities.trigger",
                "entry life gain must be mandatory for the trigger controller",
            ));
        }
        let amount = fixed_positive_amount(amount)?;
        Ok(Some(TriggeredAbility {
            modal: None,
            functioning_zone: FunctioningZone::Battlefield,
            condition: TriggerCondition::on(EventPattern::self_enters()),
            program: SpellProgram {
                functioning_zone: FunctioningZone::Stack,
                timing: SpellTiming::Instant,
                resolution: SpellResolution::Instructions,
                optional_additional_costs: vec![],
                additional_sacrifice: None,
                optional_target: false,
                variable_target_count: None,
                targets: vec![],
                instructions: vec![Instruction::act(
                    Verb::GainLife {
                        player: PlayerExpr::you(Context::Triggered),
                        amount: Amount::Fixed { value: amount },
                    },
                    source_block(block)?,
                )],
            },
        }))
    }
}
pub(crate) mod power_entry_draw {
    use super::*;
    fn shape_error() -> Failure {
        unsupported(
            "abilities.power-entry-draw",
            "requires complete power-filtered entry draw source",
        )
    }

    pub(crate) fn minimum_power(
        filter: &TriggerFilter,
        count: &Count,
    ) -> Result<Quantity, Failure> {
        let Some([property]) = &filter.properties else {
            return Err(shape_error());
        };
        if !fixed_one(count)
            || filter.types != ["creature"]
            || filter.control.is_some()
            || filter.other
            || filter.non_token
            || !filter.non_subtypes.is_empty()
            || property.property != "power"
            || property.comparison.op != "ge"
            || property.comparison.value.amount != "fixed"
        {
            return Err(shape_error());
        }
        Ok(i64::from(property.comparison.value.value).into())
    }
}
