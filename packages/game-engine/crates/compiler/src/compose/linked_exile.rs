//! CR 607.2a, 603.2: separate enter and leave triggers share only the cards
//! exiled by the proved linked ability of this permanent incarnation.
//! CR 607.2a, 607.3: so does a later ability that reads "the exiled card"
//! or "cards exiled with this", linked to the one ability that exiles.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use std::cell::Cell;

thread_local! {
    /// The block lowering is a reader of the face's [`links`].
    static READER: Cell<bool> = const { Cell::new(false) };
    /// Every card the face's linked ability can exile is an instant or
    /// sorcery card.
    static SPELL_CARDS: Cell<bool> = const { Cell::new(false) };
}

/// The one exiling ability of a face and the abilities that read the cards
/// it exiled (CR 607.2a).
pub(crate) struct Links {
    pub producer: usize,
    pub readers: Vec<usize>,
}

/// CR 607.2a, 607.1: a face whose abilities read the cards "exiled with"
/// it links them to its one exiling triggered or activated ability. A read
/// with no such single producer, or beside an until-leaves exile (CR
/// 610.3), is refused by name. `None` when no block reads a link or the
/// enter/leave [`pair`] already owns them.
pub(crate) fn links(blocks: &[ast::Ability]) -> Result<Option<Links>, Failure> {
    if pair(blocks).is_some() {
        return Ok(None);
    }
    let mut readers = vec![];
    let mut producers = vec![];
    let mut until = false;
    for (index, block) in blocks.iter().enumerate() {
        let mut exiles = false;
        block.visit_steps(|_, effect| match effect {
            ast::Effect::Exile(_) => exiles = true,
            ast::Effect::ExileUntil(_) => until = true,
            _ => {}
        });
        // CR 118.8: an activated ability's exile cost is its own result.
        let cost_exiles = matches!(block, ast::Ability::Activated(ability)
            if ability.costs.iter().any(|cost| matches!(cost, ast::Cost::Exile(_))));
        let mut reads = false;
        block.visit_operands(|_, node| match node {
            // CR 608.2c: an ability's own "the exiled card" is its own
            // exile's result, not a linked read.
            ast::AbilityNode::Object(ast::ObjectRef::Related(related)) => {
                reads |= !exiles && !cost_exiles && exiled_card(related);
            }
            ast::AbilityNode::Filter(filter) => reads |= linked_filter(filter),
            _ => {}
        });
        if reads {
            readers.push(index);
        } else if exiles
            && matches!(
                block,
                ast::Ability::Triggered(_) | ast::Ability::Activated(_)
            )
        {
            producers.push(index);
        }
    }
    if readers.is_empty() {
        return Ok(None);
    }
    if until {
        return Err(unsupported("compose.block", "linked-exile:until-reader"));
    }
    let [producer] = producers.as_slice() else {
        return Err(unsupported("compose.block", "linked-exile:producers"));
    };
    Ok(Some(Links {
        producer: *producer,
        readers,
    }))
}

/// Whether block `index` reads the face's links. A reader of a face whose
/// links are refused carries that refusal; other blocks are unaffected.
pub(crate) fn reader(blocks: &[ast::Ability], index: usize) -> Result<bool, Failure> {
    match links(blocks) {
        Ok(links) => Ok(links.is_some_and(|links| links.readers.contains(&index))),
        Err(refusal) if reads(blocks, index) => Err(refusal),
        Err(_) => Ok(false),
    }
}

/// Whether block `index` is the one exiling ability the face's readers read.
pub(crate) fn producer(blocks: &[ast::Ability], index: usize) -> bool {
    matches!(links(blocks), Ok(Some(links)) if links.producer == index)
}

fn reads(blocks: &[ast::Ability], index: usize) -> bool {
    let mut reads = false;
    blocks[index].visit_operands(|_, node| match node {
        ast::AbilityNode::Object(ast::ObjectRef::Related(related)) => {
            reads |= exiled_card(related);
        }
        ast::AbilityNode::Filter(filter) => reads |= linked_filter(filter),
        _ => {}
    });
    reads
}

/// CR 607.2a: the producer's one exile, of one announced permanent or of
/// cards its controller chooses from their hand, is linked to its source.
pub(crate) fn mark_producer(instructions: &mut [Instruction]) -> Result<(), Failure> {
    let reject = || unsupported("compose.block", "linked-exile:producer");
    let [Instruction::Kernel { node, .. }] = instructions else {
        return Err(reject());
    };
    let node = match node {
        kir::Node::Optional { node, .. } => node.as_mut(),
        node => node,
    };
    match node {
        kir::Node::Do(
            kir::Verb::Move {
                what:
                    kir::SetExpr::One {
                        object: kir::Ref::Target { .. },
                    },
                to,
            }
            | kir::Verb::Search {
                search:
                    kir::SearchSpec {
                        from: kir::SelectionZone::Hand,
                        to,
                        ..
                    },
                ..
            },
        ) if *to == kir::Destination::Exile => {
            *to = kir::Destination::ExileLinkedToSource;
            Ok(())
        }
        _ => Err(reject()),
    }
}

/// Lowers the rest of block `index` as a reader of the face's links
/// ([`read`]) when it is one, until the returned guard drops.
pub(crate) fn reading(blocks: &[ast::Ability], index: usize) -> Result<Reading, Failure> {
    let reader = reader(blocks, index)?;
    let spells = reader
        && matches!(links(blocks), Ok(Some(links)) if exiles_spell_cards(&blocks[links.producer]));
    Ok(Reading(
        READER.with(|cell| cell.replace(reader)),
        SPELL_CARDS.with(|cell| cell.replace(spells)),
    ))
}

/// Restores the enclosing block's reader flags when its block ends.
pub(crate) struct Reading(bool, bool);

impl Drop for Reading {
    fn drop(&mut self) {
        READER.with(|cell| cell.set(self.0));
        SPELL_CARDS.with(|cell| cell.set(self.1));
    }
}

/// CR 607.2a: in a reader block, every card linked to the source is an
/// instant or sorcery card.
pub(crate) fn spell_cards() -> bool {
    READER.with(Cell::get) && SPELL_CARDS.with(Cell::get)
}

/// Every exile of `block` names only instant or sorcery cards.
fn exiles_spell_cards(block: &ast::Ability) -> bool {
    let mut all = true;
    block.visit_steps(|_, effect| {
        if let ast::Effect::Exile(exile) = effect {
            all &= match &*exile.what {
                ast::ObjectRef::Filter(chosen) => spell_card_filter(&chosen.filter),
                ast::ObjectRef::Target(target) => spell_card_filter(&target.filter),
                _ => false,
            };
        }
    });
    all
}

/// A card filter that admits only instant and sorcery cards: a type list
/// (all of which a card has) naming one, a conjunct that does, or
/// alternatives that each do.
fn spell_card_filter(filter: &ast::ObjectFilter) -> bool {
    filter.types.as_deref().is_some_and(|types| {
        types
            .iter()
            .any(|kind| kind == "instant" || kind == "sorcery")
    }) || filter
        .all_of
        .as_deref()
        .is_some_and(|all| all.iter().any(spell_card_filter))
        || filter
            .any_of
            .as_deref()
            .is_some_and(|any| !any.is_empty() && any.iter().all(spell_card_filter))
}

/// CR 607.2a, 607.3: in a reader block, "the exiled card" or "(all) cards
/// exiled with this" names every card linked to the source.
pub(crate) fn read(what: &ast::ObjectRef) -> bool {
    READER.with(Cell::get)
        && match what {
            ast::ObjectRef::Related(related) => exiled_card(related),
            ast::ObjectRef::All(all) => linked_filter(&all.filter),
            _ => false,
        }
}

/// CR 607.2a: in a reader block, "if a card is exiled with this".
pub(crate) fn read_exists(condition: &ast::Condition) -> bool {
    READER.with(Cell::get)
        && matches!(condition, ast::Condition::Count(count)
            if linked_filter(&count.of)
                && count.comparison.op == ast::ComparisonOp::Ge
                && matches!(count.comparison.value.as_ref(), ast::Amount::Fixed(n) if n.value == 1))
}

/// The archive operand paths a reader block's linked reads take whole.
pub(crate) fn read_operands(blocks: &[ast::Ability], index: usize) -> Vec<String> {
    let Ok(Some(links)) = links(blocks) else {
        return vec![];
    };
    if !links.readers.contains(&index) {
        return vec![];
    }
    let mut paths = vec![];
    blocks[index].visit_operands(|path, node| match node {
        // CR 400.3: "its owner" of the moved read names each card's owner.
        ast::AbilityNode::Object(ast::ObjectRef::Related(related)) if exiled_card(related) => {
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

/// "the exiled card": one card the contextual exile put there.
fn exiled_card(what: &ast::ObjectRefRelated) -> bool {
    what.number == ast::ObjectRefCopyResultNumber::Singular
        && what.filter.cls == Some(ast::ObjectFilterCls::Card)
        && crate::operands::present_fields(&what.filter) == ["cls"]
        && matches!(what.relation.as_ref(), ast::ObjectRelation::EventResult(
            relation
        ) if relation.period.is_none() && relation.who.is_none()
            && relation.event == ast::ObjectRelationEventResultEvent::Exile
            && relation.scope == ast::ObjectRelationEventResultScope::Contextual)
}

/// "cards exiled with this <noun>" (CR 607.2a).
fn linked_filter(filter: &ast::ObjectFilter) -> bool {
    filter.cls == Some(ast::ObjectFilterCls::Card)
        && crate::operands::present_fields(filter) == ["cls", "relation"]
        && matches!(filter.relation.as_deref(), Some(ast::ObjectRelation::LinkedExile(linked))
            if linked.period.is_none() && linked.who.is_none() && source(&linked.source))
}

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
        let selected = match (&*ability.trigger, effect) {
            (ast::Trigger::Enters(event), ast::Effect::Exile(exile))
                if source(&event.what) && matches!(&*exile.what, ast::ObjectRef::Target(_)) =>
            {
                &mut enters
            }
            (ast::Trigger::Leaves(event), ast::Effect::MoveZone(movement))
                if source(&event.what) && returns_exiled_card(movement) =>
            {
                &mut leaves
            }
            _ => continue,
        };
        if selected.replace(block).is_some() {
            return None;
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
        && exiled_card(what)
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
