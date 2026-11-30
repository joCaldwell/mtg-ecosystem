//! CR 607.2a, 603.2: separate enter and leave triggers share only the cards
//! exiled by the proved linked ability of this permanent incarnation.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

pub(crate) const RETURN_OPERANDS: [&str; 2] =
    ["/effects/0/steps/0/what", "/effects/0/steps/0/controller"];

pub(crate) fn pair(blocks: &[ast::Ability]) -> Option<(usize, usize)> {
    let mut enters = None;
    let mut leaves = None;
    for (block, ability) in blocks.iter().enumerate() {
        let ast::Ability::Triggered(ability) = ability else {
            continue;
        };
        let Some(effect) = lone_effect(ability) else {
            continue;
        };
        match (&*ability.trigger, effect) {
            (ast::Trigger::Enters(event), ast::Effect::Exile(exile))
                if source(&event.what) && matches!(&*exile.what, ast::ObjectRef::Target(_)) =>
            {
                if enters.replace(block).is_some() {
                    return None;
                }
            }
            (ast::Trigger::Leaves(event), ast::Effect::MoveZone(movement))
                if source(&event.what) && returns_exiled_card(movement) =>
            {
                if leaves.replace(block).is_some() {
                    return None;
                }
            }
            _ => {}
        }
    }
    Some((enters?, leaves?))
}

fn source(what: &ast::ObjectRef) -> bool {
    matches!(
        what,
        ast::ObjectRef::This(_) | ast::ObjectRef::SelfObject(_)
    )
}

fn lone_effect(ability: &ast::AbilityTriggered) -> Option<&ast::Effect> {
    if ability.condition.is_some()
        || ability.limit.is_some()
        || ability.action_limit.is_some()
        || ability.variable_constraints.is_some()
    {
        return None;
    }
    let [
        ast::Sentence {
            condition: None,
            condition_kind: None,
            condition_position: None,
            steps,
            otherwise: None,
            bindings: None,
            after_conditional: None,
        },
    ] = ability.effects.as_slice()
    else {
        return None;
    };
    let [effect] = steps.as_slice() else {
        return None;
    };
    Some(effect)
}

fn returns_exiled_card(movement: &ast::EffectMoveZone) -> bool {
    let ast::EffectMoveZone {
        optional: None,
        decided_by: None,
        starting_with: None,
        for_each: None,
        for_each_beyond: None,
        for_each_vote: None,
        duration: None,
        what,
        to,
        from: None,
        tapped: None,
        controller: Some(ast::EffectMoveZoneController::Owner),
        order: None,
        who: None,
        entry: None,
    } = movement
    else {
        return false;
    };
    let ast::ObjectRef::Related(what) = what.as_ref() else {
        return false;
    };
    to.zone == ast::Zone::Battlefield
        && to.owner.is_none()
        && to.position.is_none()
        && to.depth.is_none()
        && what.number == ast::ObjectRefCopyResultNumber::Singular
        && what.filter.cls == Some(ast::ObjectFilterCls::Card)
        && crate::operands::present_fields(&what.filter) == ["cls"]
        && matches!(what.relation.as_ref(), ast::ObjectRelation::EventResult(
            relation
        ) if relation.period.is_none() && relation.who.is_none()
            && relation.event == ast::ObjectRelationEventResultEvent::Exile
            && relation.scope == ast::ObjectRelationEventResultScope::Contextual)
}

/// The source has one eligible exile producer. The ordinary exile lowerer
/// still proves the complete effect, including optionality and target domain.
pub(super) fn mark_exile(ability: &mut TriggeredAbility) -> Result<(), Failure> {
    let reject = || unsupported("compose.block", "trigger:linked-exile:producer");
    if *ability.condition.pattern() != EventPattern::self_enters() {
        return Err(reject());
    }
    let [Instruction::Kernel { node, .. }] = ability.program.instructions.as_mut_slice() else {
        return Err(reject());
    };
    let node = match node {
        kir::Node::Optional { node, .. } => node.as_mut(),
        node => node,
    };
    match node {
        kir::Node::Do(kir::Verb::Move {
            what: kir::SetExpr::One {
                object: kir::Ref::Target { .. },
            },
            to,
        }) if *to == kir::Destination::Exile => {
            *to = kir::Destination::ExileLinkedToSource;
            Ok(())
        }
        _ => Err(reject()),
    }
}
