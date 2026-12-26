//! CR 607.2a, 607.3: an ability that reads "the exiled card(s)" or "cards
//! exiled with this" reads only the cards its face's exiling abilities
//! exiled during this permanent incarnation, as a leaves trigger does
//! (CR 603.2).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::operands::with_source;
/// CR 607.2a, 607.3: link results only after every ability has lowered.
/// An instruction that keeps a local result can also share it on the source.
/// Until the source leaves is a separate return instruction (CR 610.3).
pub(super) fn bind(face: &mut Definition) -> Result<(), Failure> {
    use kir::{Destination, Node, SetExpr, Verb};
    let reads_player = face.triggered.iter().any(|a| {
        a.program
            .instructions
            .iter()
            .any(|Instruction::Kernel { node, .. }| {
                node.any_verb(&mut |verb| {
                    matches!(
                        verb,
                        Verb::GainLife {
                            player: kir::PlayerExpr::Is {
                                who: kir::Ref::Past {
                                    of: kir::Past::Linked { link: 1 },
                                    ..
                                }
                            },
                            ..
                        } | Verb::LoseLife {
                            player: kir::PlayerExpr::Is {
                                who: kir::Ref::Past {
                                    of: kir::Past::Linked { link: 1 },
                                    ..
                                }
                            },
                            ..
                        }
                    )
                })
            })
    });
    if reads_player {
        let mut makers = face
            .triggered
            .iter_mut()
            .filter(|a| a.condition.event() == Some(&kir::EventPattern::self_enters()))
            .flat_map(|a| &mut a.program.instructions)
            .filter(|Instruction::Kernel { node, .. }| node.affects_target_player());
        let Some(Instruction::Kernel { node, .. }) = makers.next() else {
            return Err(unsupported("compose.block", "link:missing-player"));
        };
        if makers.next().is_some() {
            return Err(unsupported("compose.block", "link:ambiguous-player"));
        }
        node.share(1);
    }
    if !face
        .reads_exiled_cards()
        .map_err(|why| unsupported("compose.block", why))?
    {
        return Ok(());
    }
    let copies = face
        .triggered
        .iter()
        .flat_map(|a| a.programs())
        .chain(face.activated.iter().flat_map(|a| a.programs()))
        .flat_map(|p| &p.instructions)
        .any(|Instruction::Kernel { node, .. }| {
            node.any_verb(&mut |v| matches!(v, Verb::CopyCard { what, .. } if what.reads_links()))
        });
    if face.exiles_as_paid() {
        if copies {
            return Err(unsupported("compose.block", "link:copy-payment"));
        }
        face.payment_link = Some(0);
    }
    for ability in &mut face.static_abilities {
        if let kir::StaticEffect::Rule {
            rule: kir::Rule::Replacement { replacement },
            ..
        } = &mut ability.effect
            && replacement.exiles_card()
        {
            if copies {
                return Err(unsupported("compose.block", "link:copy-replacement"));
            }
            replacement.link = Some(0);
        }
    }
    let programs = face
        .triggered
        .iter_mut()
        .map(|a| (&mut a.program, &mut a.modal))
        .chain(
            face.activated
                .iter_mut()
                .map(|a| (&mut a.program, &mut a.modal)),
        );
    for (program, modal) in programs {
        for program in
            std::iter::once(program).chain(modal.iter_mut().flat_map(|m| m.selections.values_mut()))
        {
            for Instruction::Kernel { node, .. } in &mut program.instructions {
                let mut writes = false;
                node.try_walk(kir::Edges::RESOLUTION, &mut |step| {
                    let Node::Do(v) = step else { return Ok(()) };
                    if v.exiles_cards() {
                        let safe_copy = match v {
                            Verb::Move {
                                what,
                                to: Destination::Exile { face_down, .. },
                            } => {
                                if what.parts().contains(&SetExpr::source()) {
                                    return Err(unsupported("compose.block", "link:source"));
                                }
                                !face_down
                                    && match what {
                                        SetExpr::One {
                                            object: kir::Ref::Target { slot, .. },
                                        } => program
                                            .targets
                                            .iter()
                                            .find(|t| t.slot == *slot)
                                            .is_some_and(|target| {
                                                !target.things.is_empty()
                                                    && target.things.iter().all(|kind| {
                                                        kind.is.requires_instant_or_sorcery()
                                                    })
                                            }),
                                        SetExpr::Pool {
                                            pool: kir::Ref::BoundVar { id },
                                        } => node.any_along(kir::Edges::RESOLUTION, &mut |n| {
                                            let Node::Choose {
                                                var,
                                                domain:
                                                    kir::ChoiceDomain::Objects {
                                                        set: SetExpr::Matching { filter, .. },
                                                        ..
                                                    },
                                                body,
                                                ..
                                            } = n
                                            else {
                                                return false;
                                            };
                                            var == id
                                                && filter.requires_instant_or_sorcery()
                                                && body.verb() == Some(v)
                                        }),
                                        SetExpr::Matching { filter, .. } => {
                                            filter.requires_instant_or_sorcery()
                                        }
                                        _ => false,
                                    }
                            }
                            _ => false,
                        };
                        if copies && !safe_copy {
                            return Err(unsupported("compose.block", "link:copy-permanent"));
                        }
                        writes = true;
                    }
                    Ok(())
                })?;
                if writes {
                    node.share(0);
                }
            }
        }
    }
    Ok(())
}

/// CR 607.2a, 607.3: what a card must be for `what` to name it among those
/// exiled with the source: "the exiled card" in a reader block, or "(all)
/// cards exiled with this". `None` when `what` names no such cards.
pub(crate) fn linked(what: &ast::ObjectRef) -> Option<ast::ObjectFilter> {
    let ast::ObjectRef::Related(related) = what else {
        let filter = crate::operands::group_filter(what)?;
        return crate::operands::exiled_with_this(filter).then(|| filter.clone());
    };
    let mut filter = (*related.filter).clone();
    filter.relation = Some(related.relation.clone());
    if contextual(related) && crate::references::object(what).is_none() {
        let noun = "permanent".into();
        let source = ast::ObjectRef::This(Box::new(ast::ObjectRefThis { noun }));
        filter.relation = Some(Box::new(ast::ObjectRelation::LinkedExile(Box::new(
            ast::ObjectRelationLinkedExile {
                period: None,
                who: None,
                source: Box::new(source),
            },
        ))));
    }
    filter
        .relation
        .as_deref()
        .is_some_and(with_source)
        .then_some(filter)
}

/// CR 607.2a: whether `what` is every card exiled with the source.
pub(crate) fn every_linked(what: &ast::ObjectRef) -> bool {
    linked(what)
        .is_some_and(|filter| crate::operands::present_fields(&filter) == ["cls", "relation"])
}

/// The archive operand paths a reader block's linked reads take whole.
pub(crate) fn read_operands(blocks: &[ast::Ability], index: usize) -> Vec<String> {
    let read = operands(blocks, index).into_iter();
    read.map(|(path, _)| path).collect()
}

/// [`read_operands`], but for the words that name the source themselves:
/// "cards exiled with this creature" is a mention of it (CR 608.2c).
pub(super) fn closed_operands(blocks: &[ast::Ability], index: usize) -> Vec<String> {
    let read = operands(blocks, index).into_iter();
    read.filter_map(|(path, mentions)| (!mentions).then_some(path))
        .collect()
}

/// Each path, and whether its words name the source.
fn operands(blocks: &[ast::Ability], index: usize) -> Vec<(String, bool)> {
    let Some(ability) = blocks.get(index) else {
        return vec![];
    };
    // CR 608.2c: leave local results to ordinary reference resolution.
    // Only an unbound "the exiled card" names a different ability.
    let mut local = matches!(ability, ast::Ability::Spell(_));
    let mut paths = vec![];
    ability.visit_operands(|path, node| match node {
        ast::AbilityNode::Cost(ast::Cost::Exile(_))
        | ast::AbilityNode::Effect(ast::Effect::Exile(_) | ast::Effect::ExileUntil(_)) => {
            local = true
        }
        ast::AbilityNode::Object(ast::ObjectRef::Related(related))
            if match contextual(related) {
                true => !local,
                false => with_source(&related.relation),
            } =>
        {
            paths.push((path.to_owned(), !contextual(related)));
            // CR 400.3: "its owner" of the moved read names each card's owner.
            if let Some(step) = path.strip_suffix("/what") {
                paths.extend(["to", "controller"].map(|field| (format!("{step}/{field}"), false)));
            }
        }
        // Which cards "other" leaves out is the lowerer's to say.
        ast::AbilityNode::Filter(filter)
            if filter.other.is_some() && crate::operands::exiled_with_this(filter) =>
        {
            paths.push((path.to_owned(), false));
        }
        _ => {}
    });
    paths
}

/// "the exiled card" or "the exiled cards": the cards the contextual exile
/// put there (CR 607.2a).
fn contextual(what: &ast::ObjectRefRelated) -> bool {
    what.filter.cls == Some(ast::ObjectFilterCls::Card)
        && crate::operands::present_fields(&what.filter) == ["cls"]
        && matches!(what.relation.as_ref(), ast::ObjectRelation::EventResult(
            relation
        ) if relation.period.is_none() && relation.who.is_none()
            && relation.event == ast::ObjectRelationEventResultEvent::Exile
            && relation.scope == ast::ObjectRelationEventResultScope::Contextual)
}

/// "Exiled with it", rather than with a named source.
pub(crate) fn with_it(filter: &ast::ObjectFilter) -> bool {
    matches!(filter.relation.as_deref(), Some(ast::ObjectRelation::LinkedExile(linked))
        if matches!(&*linked.source, ast::ObjectRef::It(_)))
}
