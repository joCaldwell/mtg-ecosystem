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
        let your_colored = |event: &EventPattern| {
            event.happening().is_some_and(|one| {
                one.act == kir::EventAct::Casts
                    && one.who.as_ref().is_some_and(PlayerExpr::is_you)
                    && matches!(one.thing().0.as_slice(), [Atom::Color { .. }])
            })
        };
        if !condition.event().is_some_and(your_colored) {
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
            vec![kir::TargetKind::player(PlayerExpr::opponents(
                Context::Spell,
            ))],
        )?;
        Ok(Some(Instruction::act(
            Verb::damage(
                Ref::Source,
                kir::DamageTo::Ref {
                    who: Ref::Target { slot, member: None },
                },
                kir::Amount::Fixed {
                    value: fixed_positive_amount(amount)?,
                },
            ),
            block,
        )))
    }
}
