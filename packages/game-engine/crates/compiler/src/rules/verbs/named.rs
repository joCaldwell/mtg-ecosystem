//! CR 400.7j, 608.2c, 608.2h: the objects of an earlier step, as the block
//! account named them. The account decides which step a mention names; what
//! that step leaves to find is `kir::supplies`. One read for every verb: an
//! action takes the live objects, a value takes the facts of the one object.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::compose::linked_exile;
use crate::compose::takes::Source;
use crate::references::{self, Resolved};
use crate::resolution::vocabulary::{RefEntry, ResolvedRef, ResolvedRefStepResult, StepResultRole};

/// An earlier step whose objects a mention names.
pub(super) struct Earlier {
    at: At,
    supply: kir::Supply,
    /// Whether the step put or made its objects where they are.
    made: bool,
    /// Whether the step copied the source's linked cards, which may be one or
    /// several (CR 607.3).
    linked: bool,
}

#[derive(Clone, Copy)]
enum At {
    /// The instruction of this program at this index.
    Own(usize),
    /// CR 603.7c: that of the ability creating this one.
    Creator(usize),
}

impl Earlier {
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
pub(super) fn step(cx: &StepCx<'_>, result: &ResolvedRefStepResult) -> Option<Earlier> {
    let selected = ["/on", "/what", "/to/ref"].iter();
    let steps: Vec<_> = match result.role {
        StepResultRole::Objects => vec![result.step.as_str()],
        StepResultRole::Selection => selected
            .filter_map(|field| result.step.strip_suffix(field))
            .collect(),
        _ => return None,
    };
    let find = |step: &&str| references::instruction_of(step);
    let Some(index) = steps.iter().find_map(find) else {
        let taken = |step: &&str| cx.vars.takes.step(step);
        let (index, supply, made) = steps.iter().find_map(taken)?;
        return Some(Earlier {
            at: At::Creator(index),
            supply,
            made,
            linked: false,
        });
    };
    let index = own(cx, index)?;
    let supply = supply(&cx.program.instructions, index)?;
    let Instruction::Kernel { node, .. } = &cx.program.instructions[index];
    let creates = matches!(
        kir::step_producer_verb(node),
        Some(kir::Producer {
            verb: Verb::CreateTokens { .. },
            ..
        })
    );
    let linked = matches!(
        node.verb(),
        Some(Verb::CopyCard {
            what: SetExpr::LinkedExile { .. },
            ..
        })
    );
    Some(Earlier {
        linked,
        at: At::Own(index),
        made: supply.enters() || creates,
        supply,
    })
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
    match kir::step_producer_verb(node)?.on()? {
        SetExpr::One {
            object: object @ (Ref::Target { .. } | Ref::Source | Ref::EventObject { .. }),
        } => Some(*object),
        _ => None,
    }
}

/// What the instruction at `index` supplies, given those before it.
pub(crate) fn supply(instructions: &[Instruction], index: usize) -> Option<kir::Supply> {
    let earlier = &instructions[..index];
    let kept = |id: u32| {
        (earlier.iter())
            .position(|Instruction::Kernel { node, .. }| node.kept() == Some(id))
            .and_then(|at| supply(instructions, at))
            .is_some_and(|supply| supply.one)
    };
    let var = |id: u32| {
        (earlier.iter()).any(|Instruction::Kernel { node, .. }| holds_one(node.unnamed(), id))
    };
    let Instruction::Kernel { node, .. } = &instructions[index];
    kir::supplies(
        node,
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
        } if *player != PlayerExpr::EachPlayer && !player.is_opponents_of_you() => (var, count),
        _ => return false,
    };
    *bound == id && maximum.as_fixed() == Some(&Quantity::from(1))
}

/// Whether a back reference names several objects; `None` for any other
/// operand.
pub(crate) fn plural(object: &ast::ObjectRef) -> Option<bool> {
    use ast::ObjectRefCopyResultNumber::Plural;
    match object {
        ast::ObjectRef::It(_) => Some(false),
        ast::ObjectRef::Them(_) => Some(true),
        ast::ObjectRef::That(mention) => Some(mention.plural.is_some()),
        ast::ObjectRef::Related(mention) => Some(mention.number == Plural),
        ast::ObjectRef::CopyResult(mention) => Some(mention.number == Plural),
        _ => None,
    }
}

/// The step result an answer of the account names.
pub(super) fn step_result(resolved: Resolved) -> Option<ResolvedRefStepResult> {
    let RefEntry::Ref(entry) = resolved.entry else {
        return None;
    };
    match *entry.r#ref {
        ResolvedRef::StepResult(result) => Some(*result),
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
    agreed(found, plural).map(Some)
}

fn agreed(found: Earlier, plural: bool) -> Result<Earlier, Failure> {
    if found.supply.one == plural && !(plural && found.linked) {
        return Err(operand("result", "movement_cardinality"));
    }
    Ok(found)
}

/// CR 607.2a: the cards exiled with the source that match `cards`. Once this
/// ability has moved one of them, every one still in exile is another; what
/// it exiled itself would have to be left out, which no reader does.
pub(super) fn linked(
    cx: &mut StepCx<'_>,
    mut cards: ast::ObjectFilter,
) -> Result<SetExpr, Failure> {
    let took = |Instruction::Kernel { node, .. }: &Instruction| {
        matches!(
            node.unnamed(),
            kir::Node::Choose {
                domain: kir::ChoiceDomain::Objects {
                    set: SetExpr::LinkedExile { .. },
                    ..
                },
                ..
            }
        )
    };
    if cards.other.take().is_some() && !cx.program.instructions.last().is_some_and(took) {
        return Err(operand("filter", "linked_exile_other"));
    }
    Ok(SetExpr::LinkedExile {
        filter: crate::operands::lower_card_filter(&cards)?,
    })
}

/// CR 400.7j, 603.7c, 608.2c: the live objects of the earlier step `object`
/// names, or the one its creator's event or target was, for an action on them.
pub(super) fn live(
    cx: &mut StepCx<'_>,
    object: &ast::ObjectRef,
) -> Result<Option<SetExpr>, Failure> {
    if let Some(cards) = linked_exile::cards(object) {
        return linked(cx, cards).map(Some);
    }
    if let Some(set) = referent::taken(cx, object) {
        return Ok(Some(set));
    }
    let Some(found) = earlier(cx, object)? else {
        return Ok(None);
    };
    acted(cx, &found).map(Some)
}

/// CR 608.2c, 611.2c: [`live`], for a recipient's "they".
pub(super) fn recipients(
    cx: &mut StepCx<'_>,
    what: &ast::EffectGainAbilitiesWhat,
) -> Result<Option<SetExpr>, Failure> {
    let found = references::recipient(what)
        .and_then(step_result)
        .and_then(|result| step(cx, &result));
    match found {
        Some(found) => acted(cx, &agreed(found, true)?).map(Some),
        None => Ok(None),
    }
}

/// The live objects of `found`, named now if it has no name.
pub(super) fn acted(cx: &mut StepCx<'_>, found: &Earlier) -> Result<SetExpr, Failure> {
    if found.supply.home == kir::Home::Hidden {
        return Err(operand("object", "step_result_hidden"));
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
    facts(cx, &result, names_card(object))
}

/// CR 608.2h: the facts of the one object `result` names; `card` when the
/// text calls it a card.
pub(super) fn facts(
    cx: &mut StepCx<'_>,
    result: &ResolvedRefStepResult,
    card: bool,
) -> Result<Option<Ref>, Failure> {
    let past = |of, side| Ref::Past {
        of,
        role: kir::StepRole::Objects,
        side: Some(side),
    };
    if result.step.starts_with("/costs/")
        && matches!(
            result.role,
            StepResultRole::Objects | StepResultRole::Selection
        )
    {
        return Ok(Some(past(kir::Past::Cost, kir::Side::Was)));
    }
    let Some(found) = step(cx, result) else {
        return Ok(None);
    };
    let found = agreed(found, false)?;
    let side = if found.made || card && found.supply.home != kir::Home::Hidden {
        kir::Side::Became
    } else {
        kir::Side::Was
    };
    let id = found.name(cx);
    Ok(Some(past(kir::Past::Kept { id }, side)))
}

/// CR 400.7j, 608.2c: the one live object of the step `result` names, for an
/// operand that is a single object.
pub(super) fn one(
    cx: &mut StepCx<'_>,
    result: &ResolvedRefStepResult,
) -> Result<Option<Ref>, Failure> {
    let Some(found) = step(cx, result) else {
        return Ok(None);
    };
    let set = acted(cx, &agreed(found, false)?)?;
    Ok(set
        .kept_id()
        .map(|id| Ref::kept(id, kir::StepRole::Objects)))
}

/// Whether a mention's noun is "card".
pub(super) fn names_card(object: &ast::ObjectRef) -> bool {
    let filter = match object {
        ast::ObjectRef::That(mention) => &mention.filter,
        ast::ObjectRef::Related(mention) => &mention.filter,
        _ => return false,
    };
    filter.cls == Some(ast::ObjectFilterCls::Card)
}
