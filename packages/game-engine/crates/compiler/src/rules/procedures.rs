//! Shared lowering for audited kernel effects and their trigger operands.
use super::*;

pub(crate) mod controller_library {
    use super::*;
    // Match both directions: an edited AST must not erase a printed lookup,
    // and an injected lookup cannot borrow a different printed effect.
    pub(crate) fn lower_cast_opponent_damage(
        condition: &TriggerCondition,
        effects: &[ast::Sentence],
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
            ast::Sentence {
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
        let ast::Effect::Damage(damage) = effect else {
            return Ok(None);
        };
        let ast::EffectDamage {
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
        } = damage.as_ref()
        else {
            return Ok(None);
        };
        let ast::DamageTarget::Player(to) = to.as_ref() else {
            return Ok(None);
        };
        let ast::PlayerRef::TargetOpponent(target) = to.r#ref.as_ref() else {
            return Ok(None);
        };
        if !bindings.as_ref().is_none_or(Vec::is_empty)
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
    fn selects_nonland_permanents(what: &ast::ObjectRef) -> bool {
        let ast::ObjectRef::All(all) = what else {
            return false;
        };
        let ast::ObjectRefAll { filter } = all.as_ref();
        present_fields(filter) == ["non_types", "cls"]
            && filter.cls == Some(ast::ObjectFilterCls::Permanent)
            && strings(&filter.non_types) == ["land"]
    }

    pub(crate) fn instruction(
        condition: &TriggerCondition,
        effects: &[ast::Sentence],
        intervening: Option<&kir::Intervening>,
        block: u32,
    ) -> Option<Instruction> {
        let [
            ast::Sentence {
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
            && bindings.as_ref().is_none_or(Vec::is_empty)
            && matches!(steps.as_slice(),
            [destroy @ ast::Effect::Destroy(destroyed)]
                if destroy.first_unread_field(&["what", "regenerationForbidden"]).is_none()
                    && destroyed.regeneration_forbidden.is_some()
                    && selects_nonland_permanents(&destroyed.what))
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
                what: SetExpr::battlefield(Pred::nonland_permanents()),
                regeneration_forbidden: true,
            },
            block,
        )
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

    /// A filter `Shape::Event` holds, counted `count`.
    pub(crate) fn minimum_power(
        filter: &ast::ObjectFilter,
        count: u32,
    ) -> Result<Quantity, Failure> {
        let Some([property]) = filter.properties.as_deref() else {
            return Err(shape_error());
        };
        let Some(minimum) = fixed_count(&property.comparison.value) else {
            return Err(shape_error());
        };
        if count != 1
            || strings(&filter.types) != ["creature"]
            || filter.control.is_some()
            || filter.other == Some(true)
            || filter.non_token == Some(true)
            || !strings(&filter.non_subtypes).is_empty()
            || property.property != ast::PropertyConstraintProperty::Power
            || property.comparison.op != ast::ComparisonOp::Ge
        {
            return Err(shape_error());
        }
        Ok(i64::from(minimum).into())
    }
}
