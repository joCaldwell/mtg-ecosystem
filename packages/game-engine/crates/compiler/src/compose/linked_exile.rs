//! CR 607.2a, 607.3: an ability that reads "the exiled card(s)" or "cards
//! exiled with this" reads only the cards its face's exiling abilities
//! exiled during this permanent incarnation, as a leaves trigger does
//! (CR 603.2).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::operands::{Printed, Thing};
use std::cell::Cell;

thread_local! {
    /// The block lowering is a reader of the face's [`links`].
    static READER: Cell<bool> = const { Cell::new(false) };
    /// Every card the face's linked ability can exile is an instant or
    /// sorcery card.
    static SPELL_CARDS: Cell<bool> = const { Cell::new(false) };
}

/// The exiling abilities of a face and the abilities that read the cards
/// they exiled (CR 607.2a). One ability can do both.
pub(crate) struct Links {
    pub producers: Vec<usize>,
    pub readers: Vec<usize>,
}

/// CR 607.2a, 607.1: a face whose abilities read the cards "exiled with"
/// it links them to each of its exiling triggered, activated or chapter
/// abilities (CR 715.2), an exile until it leaves (CR 610.3) among them.
/// "The exiled card" is each of several (CR 607.3). A read with no producer,
/// or beside an exile a cost makes, is refused by name. `None` when no block
/// reads a link.
pub(crate) fn links(blocks: &[ast::Ability]) -> Result<Option<Links>, Failure> {
    let mut readers = vec![];
    let mut producers = vec![];
    let mut paid = false;
    for (index, block) in blocks.iter().enumerate() {
        let mut exiles = false;
        block.visit_steps(|_, effect| match effect {
            ast::Effect::Exile(_) | ast::Effect::ExileUntil(_) => exiles = true,
            _ => {}
        });
        // CR 118.8: an activated ability's exile cost is its own result.
        // CR 601.2f: a spell's additional cost is its own as well.
        let cost_exiles = match block {
            ast::Ability::Activated(ability) => exile_cost(&ability.costs),
            ast::Ability::Spell(_) => blocks.iter().any(
                |block| matches!(block, ast::Ability::AdditionalCost(cost) if exile_cost(&cost.costs)),
            ),
            _ => false,
        };
        paid |= cost_exiles;
        let mut reads = false;
        block.visit_operands(|_, node| match node {
            // CR 608.2c: an ability's own "the exiled card" is its own
            // exile's result, not a linked read.
            ast::AbilityNode::Object(ast::ObjectRef::Related(related)) => {
                reads |= !exiles && !cost_exiles && exiled_card(related)
                    || linked_relation(&related.relation);
            }
            ast::AbilityNode::Filter(filter) => reads |= linked_filter(filter),
            ast::AbilityNode::Duration(duration) => reads |= next_exile(duration),
            _ => {}
        });
        reads |= !borrowed_operands(block).is_empty();
        // CR 702.75a: a keyword whose trigger exiles is the face's
        // exiling ability as a printed one is.
        let keyword_exiles = matches!(block, ast::Ability::Keywords(ability)
            if ability.keywords.iter().any(keywords::links_exile));
        if reads {
            readers.push(index);
        }
        if keyword_exiles
            || exiles
                && matches!(
                    block,
                    ast::Ability::Triggered(_)
                        | ast::Ability::Activated(_)
                        | ast::Ability::Chapter(_)
                )
        {
            producers.push(index);
        }
    }
    if readers.is_empty() {
        return Ok(None);
    }
    if producers.is_empty() {
        return Err(unsupported("compose.block", "linked-exile:unmade"));
    }
    if paid {
        return Err(unsupported("compose.block", "linked-exile:paid"));
    }
    Ok(Some(Links { producers, readers }))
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

/// Whether block `index` is an exiling ability the face's readers read.
pub(crate) fn producer(blocks: &[ast::Ability], index: usize) -> bool {
    matches!(links(blocks), Ok(Some(links)) if links.producers.contains(&index))
}

/// CR 607.2a, 400.7: a cost that exiles the source leaves no object whose
/// abilities could read that card.
fn exile_cost(costs: &[ast::Cost]) -> bool {
    costs
        .iter()
        .any(|cost| matches!(cost, ast::Cost::Exile(exile) if !source(&exile.what)))
}

fn reads(blocks: &[ast::Ability], index: usize) -> bool {
    let mut reads = !borrowed_operands(&blocks[index]).is_empty();
    blocks[index].visit_operands(|_, node| match node {
        ast::AbilityNode::Object(ast::ObjectRef::Related(related)) => {
            reads |= exiled_card(related) || linked_relation(&related.relation);
        }
        ast::AbilityNode::Filter(filter) => reads |= linked_filter(filter),
        ast::AbilityNode::Duration(duration) => reads |= next_exile(duration),
        _ => {}
    });
    reads
}

/// CR 607.2a: "until you exile another card with [this]".
fn next_exile(duration: &ast::Duration) -> bool {
    matches!(duration, ast::Duration::UntilNextLinkedExile(_))
}

/// CR 607.2a: every exile the producer itself performs, anywhere in its
/// program, is linked to its source. A producer with an exile that cannot
/// be linked (counters, a delayed or reflexive trigger's, CR 603.7, 603.12) or that would exile the source itself is refused, since
/// a reader would then miss or misread its cards.
pub(crate) fn mark_producer(instructions: &mut [Instruction]) -> Result<(), Failure> {
    // CR 111.7: a token exiled later leaves no card to read.
    let made: Vec<_> = (instructions.iter())
        .filter(|Instruction::Kernel { node, .. }| node.controller_creation().is_some())
        .filter_map(|Instruction::Kernel { node, .. }| node.kept())
        .collect();
    let mut marked = false;
    for Instruction::Kernel { node, .. } in instructions.iter_mut() {
        let tokens = matches!(node, kir::Node::Delayed { take, .. }
            if !take.is_empty()
                && take.iter().all(|take| take.kept().is_some_and(|(_, of)| made.contains(&of))));
        match tokens {
            true => marked = true,
            false => mark(node, &mut marked)?,
        }
    }
    if marked { Ok(()) } else { Err(rejected()) }
}

fn rejected() -> Failure {
    unsupported("compose.block", "linked-exile:producer")
}

fn mark(node: &mut kir::Node, marked: &mut bool) -> Result<(), Failure> {
    match node {
        kir::Node::Do(verb) => mark_verb(verb, marked),
        kir::Node::Delayed { .. } | kir::Node::Reflexive { .. } => {
            if node.any_along(
                kir::Edges::ALL,
                &mut |node| matches!(node, kir::Node::Do(verb) if exiles(verb)),
            ) {
                return Err(rejected());
            }
            Ok(())
        }
        node => node.try_children_mut(kir::Edges::RESOLUTION, &mut |child| mark(child, marked)),
    }
}

fn mark_verb(verb: &mut kir::Verb, marked: &mut bool) -> Result<(), Failure> {
    let exiling = exiles(verb);
    let to = match verb {
        // CR 607.2a: a reader of a source that exiled itself would read
        // that source's own card.
        kir::Verb::Move { what, .. } if exiling && moves_source(what) => {
            return Err(rejected());
        }
        kir::Verb::Move { to, .. } => to,
        kir::Verb::ExileLibraryTop { linked, .. } => {
            *linked = true;
            *marked = true;
            return Ok(());
        }
        _ if exiling => return Err(rejected()),
        _ => return Ok(()),
    };
    match to {
        kir::Destination::Exile {
            counters,
            face_down,
        } if counters.is_empty() => {
            *to = kir::Destination::ExileLinkedToSource {
                face_down: *face_down,
            };
            *marked = true;
        }
        kir::Destination::ExileLinkedToSource { .. } | kir::Destination::ExileUntilSourceLeaves => {
            *marked = true
        }
        kir::Destination::Exile { .. } => return Err(rejected()),
        _ => {}
    }
    Ok(())
}

/// The verb puts cards into exile.
fn exiles(verb: &kir::Verb) -> bool {
    match verb {
        kir::Verb::Move { to, .. } => {
            matches!(
                to,
                kir::Destination::Exile { .. }
                    | kir::Destination::ExileLinkedToSource { .. }
                    | kir::Destination::ExileUntilSourceLeaves
            )
        }
        kir::Verb::ExileLibraryTop { .. } => true,
        _ => false,
    }
}

fn moves_source(what: &kir::SetExpr) -> bool {
    match what {
        kir::SetExpr::One { object } => *object == kir::Ref::Source,
        kir::SetExpr::Union { parts } => parts.iter().any(moves_source),
        _ => false,
    }
}

/// Lowers the rest of block `index` as a reader of the face's links
/// ([`read`]) when it is one, until the returned guard drops.
pub(crate) fn reading(blocks: &[ast::Ability], index: usize) -> Result<Reading, Failure> {
    let reader = reader(blocks, index)?;
    let spells = reader
        && matches!(links(blocks), Ok(Some(links))
            if links.producers.iter().all(|index| exiles_spell_cards(&blocks[*index])));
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

/// `block` prints an exile, and every one names only instant or sorcery
/// cards (a keyword's exile names any card).
fn exiles_spell_cards(block: &ast::Ability) -> bool {
    let (mut any, mut all) = (false, true);
    block.visit_steps(|_, effect| {
        if let ast::Effect::Exile(exile) = effect {
            any = true;
            all &= match &*exile.what {
                ast::ObjectRef::Filter(chosen) => names_spells(&chosen.filter),
                ast::ObjectRef::Target(target) => names_spells(&target.filter),
                _ => false,
            };
        }
    });
    any && all
}

/// A card filter that admits only instant and sorcery cards: a type list
/// (all of which a card has) naming one, a conjunct that does, or
/// alternatives that each do.
fn names_spells(filter: &ast::ObjectFilter) -> bool {
    filter.types.as_deref().is_some_and(|types| {
        types
            .iter()
            .any(|kind| kind == "instant" || kind == "sorcery")
    }) || filter
        .all_of
        .as_deref()
        .is_some_and(|all| all.iter().any(names_spells))
        || filter
            .any_of
            .as_deref()
            .is_some_and(|any| !any.is_empty() && any.iter().all(names_spells))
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
        ast::ObjectRef::Related(related) if READER.with(Cell::get) => (exiled_card(related)
            || linked_relation(&related.relation))
        .then(|| (*related.filter).clone()),
        ast::ObjectRef::All(all) => matching(&all.filter),
        ast::ObjectRef::Each(each) => matching(&each.filter),
        _ => None,
    }
}

/// [`cards`], for "a [filter] card exiled with this".
pub(crate) fn matching(filter: &ast::ObjectFilter) -> Option<ast::ObjectFilter> {
    (READER.with(Cell::get) && linked_filter(filter)).then(|| {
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
    let mut paths = borrowed_operands(&blocks[index]);
    blocks[index].visit_operands(|path, node| match node {
        // CR 400.3: "its owner" of the moved read names each card's owner.
        ast::AbilityNode::Object(ast::ObjectRef::Related(related))
            if exiled_card(related) || linked_relation(&related.relation) =>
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
    if !READER.with(Cell::get) {
        return Ok(None);
    }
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
