use super::*;

/// CR 603.7, 603.12: whether a program creates a delayed or reflexive
/// trigger.
pub(in crate::kir) fn creates_trigger(program: &crate::SpellProgram) -> bool {
    program
        .instructions
        .iter()
        .any(|crate::Instruction::Kernel { node, .. }| {
            node.any_node(&mut |node| matches!(node, Node::Delayed { .. } | Node::Reflexive { .. }))
        })
}

/// CR 603.7c, 603.7e, 603.12: a trigger a granted creator cannot make. Its
/// delayed trigger takes the granted ability's source and controller and may
/// take tokens this program creates or a permanent supplied by its event; a reflexive trigger, a
/// trigger inside a created trigger and every other take are refused.
pub(in crate::kir) fn granted_creator_refused(
    program: &crate::SpellProgram,
    event: &EventPattern,
) -> bool {
    program
        .instructions
        .iter()
        .any(|crate::Instruction::Kernel { node, .. }| {
            node.any_along(Edges::RESOLUTION, &mut |node| match node {
                Node::Reflexive { .. } => true,
                Node::Delayed { take, ability, .. } => {
                    (ability.programs()).any(creates_trigger)
                        || take.iter().any(|take| {
                            !matches!(take.from, Past::Event {role} if event.supplies_battlefield_object(role)) && !take.kept().is_some_and(|(_, of)| {
                                program.instructions.iter().any(
                                    |crate::Instruction::Kernel { node, .. }| {
                                        node.kept() == Some(of)
                                            && node.controller_creation().is_some()
                                    },
                                )
                            })
                        })
                }
                _ => false,
            })
        })
}
