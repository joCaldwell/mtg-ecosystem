//! CR 607.2a, 607.3: an ability that reads "the exiled card(s)" or "cards
//! exiled with this" reads only the cards its face's exiling abilities
//! exiled during this permanent incarnation, as a leaves trigger does
//! (CR 603.2).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::operands::{Printed, Thing};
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
    let spell = |k: &CardKind| matches!(k, CardKind::Instant | CardKind::Sorcery);
    let only_spells = |pred: &kir::Pred| {
        pred.0.iter().any(|a| match a {
            kir::Atom::Type { kind } => spell(kind),
            kir::Atom::AnyType { kinds } => !kinds.is_empty() && kinds.iter().all(spell),
            _ => false,
        })
    };
    if face.delve
        || face
            .required_objects()
            .any(|term| term.act == kir::Act::Exile)
    {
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
                                                    && target
                                                        .things
                                                        .iter()
                                                        .all(|kind| only_spells(&kind.is))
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
                                                && only_spells(filter)
                                                && body.verb() == Some(v)
                                        }),
                                        SetExpr::Matching { filter, .. } => only_spells(filter),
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

/// CR 607.2a, 607.3: in a reader block, "the exiled card" or "(all) cards
/// exiled with this" names every card linked to the source.
pub(crate) fn read(what: &ast::ObjectRef) -> bool {
    cards(what).is_some_and(|rest| crate::operands::present_fields(&rest) == ["cls"])
}

/// CR 607.2a, 607.3: in a reader block, what a card linked to the source
/// must also be for `what` to name it. `None` when `what` names no linked
/// cards.
pub(crate) fn cards(what: &ast::ObjectRef) -> Option<ast::ObjectFilter> {
    match what {
        ast::ObjectRef::Related(related) => (crate::references::object(what).is_none()
            && exiled_card(related)
            || linked_relation(&related.relation))
        .then(|| (*related.filter).clone()),
        ast::ObjectRef::All(all) => matching(&all.filter),
        ast::ObjectRef::Each(each) => matching(&each.filter),
        _ => None,
    }
}

/// [`cards`], for "a [filter] card exiled with this".
pub(crate) fn matching(filter: &ast::ObjectFilter) -> Option<ast::ObjectFilter> {
    linked_filter(filter).then(|| {
        let mut rest = filter.clone();
        rest.relation = None;
        rest
    })
}

/// CR 607.2a: "[a number of] [filter] cards exiled with this", counted by a
/// condition of a reader block.
pub(crate) fn counted(filter: &ast::ObjectFilter) -> Result<Option<kir::SetExpr>, Failure> {
    let Some(rest) = matching(filter) else {
        return Ok(None);
    };
    if rest.other.is_some() {
        return Err(crate::operands::operand("filter", "linked_exile_other"));
    }
    Ok(Some(kir::SetExpr::linked(
        Printed::event().describe(&rest, Thing::Card(None))?,
    )))
}

/// CR 607.2a, 607.3: in a reader block, the power, toughness or mana value
/// of "the exiled card": the sum of the answers when there are several.
pub(crate) fn measured(amount: &ast::Amount) -> Option<kir::Amount> {
    let (what, stat) = crate::operands::measured_attribute(amount)?;
    read(what).then(|| kir::Amount::Total {
        set: linked_cards(),
        stat,
    })
}

/// CR 607.2a: in a reader block, "the exiled card's owner".
pub(crate) fn owner_is_read(who: &ast::PlayerRef) -> bool {
    matches!(who, ast::PlayerRef::Owner(owner) if read(&owner.of))
}

/// CR 108.3, 608.2f: `act` by [`owner_is_read`]'s player: each owner of a
/// linked card once, whatever number of them they own.
pub(crate) fn owner_acts(
    vars: &super::vars::VarIds,
    act: impl FnOnce(kir::PlayerExpr) -> kir::Verb,
) -> kir::Node {
    let var = vars.bind().id();
    kir::Node::BindObjects {
        var,
        set: linked_cards(),
        body: Box::new(kir::Node::Do(act(kir::PlayerExpr::OwnerOf {
            object: kir::Ref::BoundVar { id: var },
        }))),
    }
}

fn linked_cards() -> kir::SetExpr {
    kir::SetExpr::linked(kir::Pred::default())
}

/// CR 607.2a: in a reader block, "if a card is exiled with this".
pub(crate) fn read_exists(condition: &ast::Condition) -> bool {
    matches!(condition, ast::Condition::Count(count)
            if linked_filter(&count.of)
                && count.comparison.op == ast::ComparisonOp::Ge
                && matches!(count.comparison.value.as_ref(), ast::Amount::Fixed(n) if n.value == 1))
}

/// The archive operand paths a reader block's linked reads take whole.
pub(crate) fn read_operands(blocks: &[ast::Ability], index: usize) -> Vec<String> {
    let Some(ability) = blocks.get(index) else {
        return vec![];
    };
    // CR 608.2c: leave local results to ordinary reference resolution.
    // Only an unbound "the exiled card" names a different ability.
    let mut local = matches!(ability, ast::Ability::Spell(_));
    let mut paths = borrowed_operands(ability);
    ability.visit_operands(|path, node| match node {
        ast::AbilityNode::Cost(ast::Cost::Exile(_))
        | ast::AbilityNode::Effect(ast::Effect::Exile(_) | ast::Effect::ExileUntil(_)) => {
            local = true
        }
        // CR 400.3: "its owner" of the moved read names each card's owner.
        ast::AbilityNode::Object(ast::ObjectRef::Related(related))
            if !local && exiled_card(related) || linked_relation(&related.relation) =>
        {
            paths.push(path.to_owned());
            if let Some(step) = path.strip_suffix("/what") {
                paths.extend(["to", "controller"].map(|field| format!("{step}/{field}")));
            }
        }
        ast::AbilityNode::Filter(filter) if linked_filter(filter) => {
            paths.push(path.to_owned());
        }
        _ => {}
    });
    paths
}

/// CR 113.10, 607.2a: in a reader block, "all activated abilities of all
/// [type] cards exiled with this": the linked cards of the listed card types,
/// each read as its own printed characteristics (CR 205.2). `None` for every
/// other set.
pub(crate) fn borrowed(
    grant: &ast::GainedAbilityAbilitiesOf,
    subject: &ast::ObjectRef,
) -> Result<Option<kir::SetExpr>, Failure> {
    let Some(filter) = borrowed_cards(grant, subject) else {
        return Ok(None);
    };
    let atoms = filter
        .types
        .iter()
        .flatten()
        .map(|name| crate::operands::card_kind(name, "filter").map(|kind| kir::Atom::Type { kind }))
        .collect::<Result<_, _>>()?;
    Ok(Some(kir::SetExpr::linked(kir::Pred(atoms))))
}

/// The linked cards whose activated abilities a static gives `subject`. "it"
/// is the static's own source when that source is its subject (CR 608.2c).
fn borrowed_cards<'a>(
    grant: &'a ast::GainedAbilityAbilitiesOf,
    subject: &ast::ObjectRef,
) -> Option<&'a ast::ObjectFilter> {
    let ast::ObjectRef::All(all) = &*grant.of else {
        return None;
    };
    let filter = &all.filter;
    let activated = grant.kinds == [ast::GainedAbilityAbilitiesOfKindsItem::Activated];
    (activated
        && grant.except.is_none()
        && filter.cls == Some(ast::ObjectFilterCls::Card)
        && crate::operands::present_fields(filter)
            .iter()
            .all(|field| ["cls", "relation", "types"].contains(field))
        && filter.relation.as_deref().is_some_and(linked_relation)
        && (source(subject) || !of_it(filter)))
    .then_some(filter)
}

/// The operand paths of the sets a static `block` reads through
/// [`borrowed_cards`].
fn borrowed_operands(block: &ast::Ability) -> Vec<String> {
    let ast::Ability::Static(ability) = block else {
        return vec![];
    };
    let ast::StaticEffect::Modify(modify) = &*ability.effect else {
        return vec![];
    };
    let mut paths = vec![];
    for (m, modifier) in modify.modifiers.iter().enumerate() {
        let ast::StaticModifier::Abilities(gained) = modifier else {
            continue;
        };
        for (a, grant) in gained.abilities.iter().enumerate() {
            if let ast::GainedAbility::AbilitiesOf(grant) = grant
                && borrowed_cards(grant, &modify.what).is_some()
            {
                paths.push(format!("/effect/modifiers/{m}/abilities/{a}/of"));
            }
        }
    }
    paths
}

/// "the exiled card" or "the exiled cards": the cards the contextual exile
/// put there (CR 607.2a).
fn exiled_card(what: &ast::ObjectRefRelated) -> bool {
    what.filter.cls == Some(ast::ObjectFilterCls::Card)
        && crate::operands::present_fields(&what.filter) == ["cls"]
        && matches!(what.relation.as_ref(), ast::ObjectRelation::EventResult(
            relation
        ) if relation.period.is_none() && relation.who.is_none()
            && relation.event == ast::ObjectRelationEventResultEvent::Exile
            && relation.scope == ast::ObjectRelationEventResultScope::Contextual)
}

/// "[Filter] cards exiled with this <noun>" (CR 607.2a), saying no more of
/// a card than what it is, whose it is and that it is another one.
fn linked_filter(filter: &ast::ObjectFilter) -> bool {
    let read = [
        "cls",
        "relation",
        "types",
        "all_of",
        "permanent",
        "own",
        "other",
    ];
    filter.cls == Some(ast::ObjectFilterCls::Card)
        && crate::operands::present_fields(filter)
            .iter()
            .all(|field| read.contains(field))
        && filter.relation.as_deref().is_some_and(linked_relation)
}

/// "Exiled with this <noun>" or "exiled with it": no object but the source
/// has cards exiled with it (CR 607.2a).
fn linked_relation(relation: &ast::ObjectRelation) -> bool {
    matches!(relation, ast::ObjectRelation::LinkedExile(linked)
        if linked.period.is_none() && linked.who.is_none()
            && (source(&linked.source) || matches!(&*linked.source, ast::ObjectRef::It(_))))
}

/// "Exiled with it", rather than with a named source.
fn of_it(filter: &ast::ObjectFilter) -> bool {
    matches!(filter.relation.as_deref(), Some(ast::ObjectRelation::LinkedExile(linked))
        if matches!(&*linked.source, ast::ObjectRef::It(_)))
}

fn source(what: &ast::ObjectRef) -> bool {
    matches!(
        what,
        ast::ObjectRef::This(_) | ast::ObjectRef::SelfObject(_)
    )
}
