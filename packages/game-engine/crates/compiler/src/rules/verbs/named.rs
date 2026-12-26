//! CR 400.7j, 608.2c, 608.2h: the one reader of what a word names ([`name`]).
//! The block account decides which target, event object or step a mention
//! means; what a step leaves to find is `kir::supplies`. Every verb asks here
//! what to act on ([`acts_on`]), and refuses only what a rule forbids it.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::compose::links;
use crate::compose::takes::Source;
use crate::references::{self, Resolved};
use crate::resolution::vocabulary::{Past, RefEntry, ResolvedRef};

/// An earlier step whose objects a mention names.
pub(super) struct Earlier {
    at: At,
    selection: Option<String>,
    supply: kir::Supply,
    /// Whether the step put or made its objects where they are.
    made: bool,
    /// Whether the step copied the source's linked cards, which may be one or
    /// several (CR 607.3).
    linked: bool,
    /// Whose library they are cards from the top of.
    pub(super) owner: Option<PlayerExpr>,
}

#[derive(Clone, Copy)]
enum At {
    /// The instruction of this program at this index.
    Own(usize),
    /// CR 603.7c: that of the ability creating this one.
    Creator(usize),
}

impl Earlier {
    pub(super) fn permanents(&self) -> bool {
        self.supply.permanents()
    }

    /// What the step did, when it is one of this program.
    pub(super) fn verb<'c>(&self, cx: &'c StepCx<'_>) -> Option<&'c Verb> {
        match self.at {
            At::Own(index) => cx.program.instructions[index].verb(),
            At::Creator(_) => None,
        }
    }

    /// The step's name, given now if it has none.
    pub(super) fn name(&self, cx: &mut StepCx<'_>) -> u32 {
        match self.at {
            At::Own(index) => card_result::keep(cx, index),
            At::Creator(index) => cx.vars.takes.take(Source::Step(index)),
        }
    }
}

/// CR 608.2c: the instruction `result` names and what it supplies: one of
/// this block, in this mode (CR 700.2), or of the ability that creates this
/// one (CR 603.7c). A selection names the step that printed it as its own
/// operand. `None` when it is no instruction of its own, or records no
/// objects.
pub(super) fn step(cx: &StepCx<'_>, result: &Past) -> Option<Earlier> {
    let selected = ["/on", "/what", "/to/ref"].iter();
    let steps: Vec<_> = match result {
        Past::Step(at) => vec![at.as_str()],
        Past::Picked(at) => selected
            .filter_map(|field| at.strip_suffix(field))
            .collect(),
        _ => return None,
    };
    let find = |step: &&str| references::instruction_of(step);
    let Some(index) = steps.iter().find_map(find) else {
        let taken = |step: &&str| cx.vars.takes.step(step);
        let (index, left) = steps.iter().find_map(taken)?;
        return Some(Earlier {
            at: At::Creator(index),
            selection: None,
            supply: left.supply,
            made: left.made,
            linked: left.linked,
            owner: left.yours.then(|| PlayerExpr::you(cx.context)),
        });
    };
    let index = own(cx, index)?;
    let supply = supply(&cx.program.instructions, index)?;
    let Instruction::Kernel { node, .. } = &cx.program.instructions[index];
    Some(Earlier {
        linked: copies_linked(node),
        owner: library_owner(node).cloned(),
        at: At::Own(index),
        selection: match result {
            Past::Picked(path) => Some(path.clone()),
            _ => None,
        },
        made: makes(node, &supply),
        supply,
    })
}

/// CR 607.3: whether the step `node` copies "the exiled card", which may be
/// several, and then so are its copies.
pub(crate) fn copies_linked(node: &kir::Node) -> bool {
    match node.unnamed() {
        kir::Node::Do(Verb::CopyCard { what, .. })
        | kir::Node::ForEach {
            over: kir::Domain::Objects { set: what },
            ..
        } => what.reads_links(),
        _ => false,
    }
}

/// CR 400.3: the player from the top of whose library the step `node` took its
/// cards, whose hand and graveyard are theirs.
pub(crate) fn library_owner(node: &kir::Node) -> Option<&PlayerExpr> {
    let player = match node.unnamed() {
        kir::Node::Do(Verb::ExileLibraryTop { player, .. })
        | kir::Node::Inspect {
            source: kir::InspectSource::LibraryTop { player, .. },
            ..
        } => player,
        _ => return None,
    };
    (!player.is_group()).then_some(player)
}

/// Whether the step `node` put or made its objects where they are.
fn makes(node: &kir::Node, supply: &kir::Supply) -> bool {
    let verb = kir::step_of(node).map(|step| step.verb);
    supply.enters() || matches!(verb, Some(Verb::CreateTokens { .. }))
}

/// CR 400.7j, 608.2h: the facts read of a thing a step left as `supply`:
/// what the step made of it, or what it was; `card` when the text calls it a
/// card.
fn side(supply: &kir::Supply, made: bool, card: bool) -> kir::Side {
    match made || card && supply.home != kir::Home::Hidden {
        true => kir::Side::Became,
        false => kir::Side::Was,
    }
}

/// CR 608.2c, 608.2h: the one object the step `node`, called `of`, left, as
/// an "if" after it reads it.
pub(crate) fn left(node: &kir::Node, of: kir::Past, supply: &kir::Supply, card: bool) -> Ref {
    Ref::Past {
        of,
        role: kir::StepRole::Objects,
        side: Some(side(supply, makes(node, supply), card)),
    }
}

/// CR 608.2c, 700.2: the instruction the archive path `step` lowered to: one
/// of this block, in this mode.
pub(super) fn instruction(cx: &StepCx<'_>, step: &str) -> Option<usize> {
    own(cx, references::instruction_of(step)?)
}

fn own(cx: &StepCx<'_>, index: usize) -> Option<usize> {
    let here = index >= cx.floor.instructions
        && cx.program.instructions.get(index)?.source_block() == cx.source_block;
    here.then_some(index)
}

/// CR 115.1: the announced target the step named `id` acted on.
pub(super) fn acted_target(cx: &StepCx<'_>, id: u32) -> Option<u32> {
    match acted_object(cx, id)? {
        Ref::Target { slot, .. } => Some(slot),
        _ => None,
    }
}

/// The one target, source or event object the step named `id` acted on.
pub(super) fn acted_object(cx: &StepCx<'_>, id: u32) -> Option<Ref> {
    let Instruction::Kernel { node, .. } = cx.kept(id)?;
    match kir::step_of(node)?.on()? {
        SetExpr::One {
            object: object @ (Ref::Target { .. } | Ref::Source | Ref::EventObject { .. }),
        } => Some(*object),
        _ => None,
    }
}

/// What the instruction at `index` supplies, given those before it.
pub(crate) fn supply(instructions: &[Instruction], index: usize) -> Option<kir::Supply> {
    let nodes = instructions[..=index].iter();
    let nodes: Vec<_> = nodes.map(|Instruction::Kernel { node, .. }| node).collect();
    supplied(&nodes, index)
}

/// What the step at `index` of `nodes` supplies, given those before it.
pub(crate) fn supplied(nodes: &[&kir::Node], index: usize) -> Option<kir::Supply> {
    let earlier = &nodes[..index];
    let kept = |id: u32| {
        (earlier.iter())
            .position(|node| node.kept() == Some(id))
            .and_then(|at| supplied(nodes, at))
            .is_some_and(|supply| supply.one)
    };
    let var = |id: u32| (earlier.iter()).any(|node| holds_one(node.unnamed(), id));
    kir::supplies(
        nodes[index],
        kir::Singles {
            kept: &kept,
            var: &var,
        },
    )
}

/// CR 608.2d, 701.20a: whether `node` binds `id` to a choice of at most one
/// object, or to the one card looked at on one library.
fn holds_one(node: &kir::Node, id: u32) -> bool {
    let (bound, maximum) = match node {
        kir::Node::Inspect {
            source: kir::InspectSource::Search { .. },
            body,
            ..
        } => return holds_one(body, id),
        kir::Node::Choose {
            domain: kir::ChoiceDomain::Instructions { options, .. },
            ..
        } => return options.iter().any(|option| holds_one(option.unnamed(), id)),
        kir::Node::Choose {
            var,
            domain: kir::ChoiceDomain::Objects { maximum, .. },
            ..
        } => (var, maximum),
        kir::Node::Inspect {
            var,
            source:
                kir::InspectSource::LibraryTop {
                    player,
                    count,
                    until: None,
                },
            ..
        } if !player.is_group() => (var, count),
        kir::Node::Inspect {
            source:
                kir::InspectSource::LibraryTop {
                    player,
                    count,
                    until: Some(until),
                },
            ..
        } if !player.is_group() => (&until.found, count),
        _ => return false,
    };
    *bound == id && maximum.as_fixed() == Some(&Quantity::from(1))
}

/// Whether a back reference names several objects; `None` for any other
/// operand.
pub(crate) fn plural(object: &ast::ObjectRef) -> Option<bool> {
    use ast::ObjectRefCopyResultNumber::Plural;
    match object {
        ast::ObjectRef::It(_) | ast::ObjectRef::AmassedArmy(_) => Some(false),
        ast::ObjectRef::Them(_) => Some(true),
        ast::ObjectRef::That(mention) => Some(mention.plural.is_some()),
        ast::ObjectRef::Related(mention) => Some(mention.number == Plural),
        ast::ObjectRef::CopyResult(mention) => Some(mention.number == Plural),
        _ => None,
    }
}

/// The step result an answer of the account names.
pub(super) fn step_result(resolved: Resolved) -> Option<Past> {
    let RefEntry::Ref(entry) = resolved.entry else {
        return None;
    };
    match *entry.r#ref {
        ResolvedRef::Past(past) if past.own() => Some(past),
        _ => None,
    }
}

/// CR 608.2c: the earlier step `object` names, which supplies as many objects
/// as the mention says. A replacement may still make more (CR 614.1).
pub(super) fn earlier(
    cx: &StepCx<'_>,
    object: &ast::ObjectRef,
) -> Result<Option<Earlier>, Failure> {
    let (Some(plural), Some(result)) = (plural(object), references::step_result(object)) else {
        return Ok(None);
    };
    let Some(found) = step(cx, &result) else {
        return Ok(None);
    };
    names_action(cx, object, &found)?;
    agreed(found, plural).map(Some)
}

/// CR 608.2c: "the sacrificed creature" is what a sacrifice acted on: the
/// account finds the step in the text, and the verb it lowered to must be the
/// one the word names.
fn names_action(cx: &StepCx<'_>, object: &ast::ObjectRef, found: &Earlier) -> Result<(), Failure> {
    use ast::ObjectRelationEventResultEvent as Event;
    let (ast::ObjectRef::Related(related), At::Own(index)) = (object, found.at) else {
        return Ok(());
    };
    let Instruction::Kernel { node, .. } = &cx.program.instructions[index];
    let same = match crate::resolution::event_result(related) {
        // No verb of its own: a card is shown or picked by what holds it.
        None | Some(Event::Reveal | Event::Choose | Event::Goad) => true,
        // CR 406.3a: a card exiled face down is still the exiled card.
        Some(Event::Exile) => found.supply.home == kir::Home::Reached(kir::ZoneExpr::Exile),
        Some(event) => {
            kir::step_of(node).is_some_and(|step| card_result::Did::Event(event).by(step.verb))
        }
    };
    match same {
        true => Ok(()),
        false => Err(operand("result", "another_action")),
    }
}

fn agreed(found: Earlier, plural: bool) -> Result<Earlier, Failure> {
    if found.supply.one == plural && !found.linked {
        return Err(operand("result", "movement_cardinality"));
    }
    Ok(found)
}

/// CR 607.2a: the cards exiled with the source that match `cards`. "Other"
/// ones are not those this ability exiled just now. Once it has moved one of
/// them, every one still in exile is another.
pub(super) fn linked(
    cx: &mut StepCx<'_>,
    mut cards: ast::ObjectFilter,
) -> Result<SetExpr, Failure> {
    let took = |Instruction::Kernel { node, .. }: &Instruction| {
        matches!(
            node.unnamed(),
            kir::Node::Choose {
                domain: kir::ChoiceDomain::Objects {
                    set: SetExpr::Past {
                        of: kir::Past::Linked { .. },
                        ..
                    },
                    ..
                },
                ..
            }
        )
    };
    let other = cards.other.take().is_some();
    let set = SetExpr::linked(cx.cards(&cards)?);
    if !other || cx.program.instructions.last().is_some_and(took) {
        return Ok(set);
    }
    let mut own = vec![];
    for index in cx.floor.instructions..cx.program.instructions.len() {
        let exiled = supply(&cx.program.instructions, index)
            .filter(|supply| supply.home == kir::Home::Reached(kir::ZoneExpr::Exile));
        if let Some(exiled) = exiled {
            let id = card_result::keep(cx, index);
            own.extend(exiled.live(id));
        }
    }
    match own.is_empty() {
        true => Err(operand("filter", "linked_exile_other")),
        false => Ok(set.without(own)),
    }
}

/// What the reader of a word does with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Want {
    /// CR 400.7j: the object as it is now, or the one it became.
    Act,
    /// CR 608.2h: what it is, or last was.
    Measure,
}

/// What a word names.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Referent {
    One(Ref),
    Group(SetExpr),
}

impl Referent {
    pub(super) fn set(self) -> SetExpr {
        match self {
            Self::One(object) => SetExpr::One { object },
            Self::Group(set) => set,
        }
    }
}

/// CR 400.7, 603.7c, 608.2c, 608.2h: what `object` names: the source, a
/// target, the event's object, or what an earlier step, the cost or the
/// ability that created this one acted on. `None` for a description, which
/// names nothing yet.
pub(super) fn name(
    cx: &mut StepCx<'_>,
    object: &ast::ObjectRef,
    want: Want,
) -> Result<Option<Referent>, Failure> {
    if want == Want::Measure {
        return referent::facts(cx, object).map(|facts| Some(Referent::One(facts)));
    }
    if let Some(all) = crate::operands::each_of(object) {
        return name(cx, all, want);
    }
    let group = |set| Ok(Some(Referent::Group(set)));
    if let Some(cards) = links::cards(object) {
        return group(linked(cx, cards)?);
    }
    if is_set(object) && !crate::operands::names_chosen(object) {
        return Ok(card_result::set_this_way(cx, object)?.map(Referent::Group));
    }
    if let Some(shown) = referent::inspection(object) {
        return group(shown.set());
    }
    if let Some(set) = card_result::counted_group(cx, object)
        .or_else(|| card_result::linked_capture(cx, references::object(object)))
    {
        return group(set);
    }
    if let Some(set) = stopped_at(cx, object) {
        return group(set);
    }
    referent::live(cx, object)
}

/// CR 406.2, 608.2c: "that card" after "exile cards from the top of your
/// library until you exile a [description] card": the one exiled card of that
/// description, while it is there.
fn stopped_at(cx: &mut StepCx<'_>, object: &ast::ObjectRef) -> Option<SetExpr> {
    let Past::Picked(at) = references::step_result(object)? else {
        return None;
    };
    let index = instruction(cx, at.strip_suffix("/until")?)?;
    let Some(Verb::ExileLibraryTop {
        amount,
        until: Some(found),
        ..
    }) = cx.program.instructions[index].verb()
    else {
        return None;
    };
    let one = *amount == Amount::fixed(1);
    let filter = found.clone();
    (one != plural(object)?).then(|| SetExpr::Past {
        of: kir::Past::Step {
            id: card_result::keep(cx, index),
        },
        reached: Some(kir::ZoneExpr::Exile),
        filter,
    })
}

/// CR 608.2c, 611.2c: the objects an instruction acts on together: a set, the
/// source, its host, what a pronoun names, or a target or choice of its own.
pub(super) fn acts_on(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    requirement: TargetRequirement,
) -> Result<SetExpr, Failure> {
    if is_set(what) {
        return referent::board_set(cx, what);
    }
    if references::names_source(what) && cx.context != Context::Spell {
        return Ok(SetExpr::source());
    }
    if let Some(object) = attached_host(cx, what, TargetRequirement::Permanent)? {
        return Ok(SetExpr::One { object });
    }
    if let Some(named) = name(cx, what, Want::Act)? {
        if requirement == TargetRequirement::Permanent {
            referent::on_battlefield(cx, &named)?;
        }
        return Ok(named.set());
    }
    printed_set(cx, what, requirement)
}

/// CR 400.7j, 608.2c: the live objects a back reference names.
pub(super) fn live(
    cx: &mut StepCx<'_>,
    object: &ast::ObjectRef,
) -> Result<Option<SetExpr>, Failure> {
    Ok(name(cx, object, Want::Act)?.map(Referent::set))
}

/// CR 608.2c, 700.2: the one step of this mode before `end` that acted on
/// `named` and moved it, which is where a later mention finds it (CR 400.7j).
pub(super) fn mover(cx: &StepCx<'_>, named: Ref, end: usize) -> Result<Option<Earlier>, Failure> {
    let start = cx.floor.instructions;
    let steps = cx.program.instructions.get(start..end).unwrap_or_default();
    let moved = |at: &usize| kir::references_moved_object(std::slice::from_ref(&steps[*at]), named);
    let Some(at) = (0..steps.len()).rev().find(moved) else {
        return Ok(None);
    };
    // CR 400.7: its cards are found only where that step alone put them.
    let whole = |Instruction::Kernel { node, .. }: &Instruction| {
        kir::step_of(node).is_some_and(|step| step.on() == Some(&SetExpr::One { object: named }))
    };
    let gone = || operand("object", "CR 400.7:moved");
    if !whole(&steps[at]) {
        return Err(gone());
    }
    let supply = supply(&cx.program.instructions, start + at).ok_or_else(gone)?;
    Ok(Some(Earlier {
        at: At::Own(start + at),
        selection: None,
        made: supply.enters(),
        supply,
        linked: false,
        owner: None,
    }))
}

/// CR 608.2c, 611.2c: [`name`], for a recipient's "they".
pub(super) fn recipients(
    cx: &mut StepCx<'_>,
    what: &ast::EffectGainAbilitiesWhat,
) -> Result<Option<SetExpr>, Failure> {
    let found = references::recipient(what)
        .and_then(step_result)
        .and_then(|result| step(cx, &result));
    match found {
        Some(found) => acted(cx, &agreed(found, true)?).map(Some),
        None => match references::recipient(what).map(|they| they.entry) {
            Some(RefEntry::Ref(row)) if matches!(*row.r#ref, ResolvedRef::Together(_)) => {
                referent::together(cx, &row.r#ref).map(Some)
            }
            _ => Ok(None),
        },
    }
}

/// The live objects of `found`, named now if it has no name.
pub(super) fn acted(cx: &mut StepCx<'_>, found: &Earlier) -> Result<SetExpr, Failure> {
    if found.supply.home == kir::Home::Hidden {
        return Err(operand("object", "step_result_hidden"));
    }
    // CR 608.2c, 614.6: "those creatures" names the described group
    // even if no counters were placed. "This way" still reads the result.
    if let Some(path) = &found.selection
        && let Some(verb @ Verb::PutCounters { .. }) = found.verb(cx)
        && matches!(
            verb.acted_set(),
            Some(SetExpr::Matching {
                zone: kir::ZoneExpr::Battlefield,
                ..
            })
        )
    {
        let id = cx
            .vars
            .named(path)
            .unwrap_or_else(|| cx.vars.bind_named(path).hold());
        return Ok(SetExpr::Pool {
            pool: Ref::BoundVar { id },
        });
    }
    let id = found.name(cx);
    Ok(found.supply.live(id).expect("found in a public place"))
}

/// CR 601.2h, 602.2b, 608.2h: the one object whose facts `object` reads: what
/// an earlier step or the invocation's cost acted on, as it last was, or what
/// that step made of it ("the exiled card", a permanent put or made there).
pub(super) fn measured(
    cx: &mut StepCx<'_>,
    object: &ast::ObjectRef,
) -> Result<Option<Ref>, Failure> {
    if plural(object) != Some(false) {
        return Ok(None);
    }
    let Some(result) = references::step_result(object) else {
        return Ok(None);
    };
    if let Some(found) = step(cx, &result) {
        names_action(cx, object, &found)?;
    }
    facts(cx, &result, names_card(object))
}

/// CR 608.2h: the facts of the one object `result` names; `card` when the
/// text calls it a card.
pub(super) fn facts(
    cx: &mut StepCx<'_>,
    result: &Past,
    card: bool,
) -> Result<Option<Ref>, Failure> {
    let past = |of, side| Ref::Past {
        of,
        role: kir::StepRole::Objects,
        side: Some(side),
    };
    if let Some(paid) = result.objects().and_then(references::payment_at) {
        return Ok(Some(past(paid, kir::Side::Was)));
    }
    let Some(found) = step(cx, result) else {
        return Ok(None);
    };
    let found = agreed(found, false)?;
    let side = side(&found.supply, found.made, card);
    let id = found.name(cx);
    Ok(Some(past(kir::Past::Step { id }, side)))
}

/// Whether a mention's noun is "card".
pub(crate) fn names_card(object: &ast::ObjectRef) -> bool {
    let filter = match object {
        ast::ObjectRef::That(mention) => &mention.filter,
        ast::ObjectRef::Related(mention) => &mention.filter,
        _ => return false,
    };
    filter.cls == Some(ast::ObjectFilterCls::Card)
}
