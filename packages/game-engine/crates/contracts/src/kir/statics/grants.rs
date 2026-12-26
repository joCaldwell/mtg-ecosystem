use super::*;

/// CR 607.2a: a condition that asks about the cards linked to its source.
pub(in crate::kir) fn reads_linked(condition: &Cond) -> bool {
    condition.any_cond(&mut |condition| {
        matches!(
            condition,
            Cond::Exists {
                set: SetExpr::Past {
                    of: Past::Linked { .. },
                    ..
                },
            } | Cond::Compare {
                left: Amount::Count {
                    set: SetExpr::Past {
                        of: Past::Linked { .. },
                        ..
                    },
                },
                ..
            }
        )
    })
}

/// CR 607.2a: a static's change that reads the cards linked to its source.
pub(in crate::kir) fn change_reads_linked(change: &Change) -> bool {
    let total = |amount: &Amount| {
        amount.any_ask(|ask| {
            matches!(
                ask,
                Ask::Things {
                    set: SetExpr::Past {
                        of: Past::Linked { .. },
                        ..
                    },
                    fact: OfThings::Total(_)
                }
            )
        })
    };
    match change {
        Change::AbilitiesOf { of } => of.reads_links(),
        Change::PowerToughness { power, toughness } => total(power) || total(toughness),
        _ => false,
    }
}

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
