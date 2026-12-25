//! CR 608.2g, 118.9, 107.3b: "you may cast [cards]", for their own costs or
//! another, while the instruction resolves. The controller chooses one card
//! at a time from a set read once; each cast follows 601.2a-i, X is 0 in a
//! free one, and the resolution then continues. A printed quality is the cast
//! spell's, not the card's (CR 601.3e). "Play" also offers lands (CR 305.2a).
//! A condition is peeled as an "if" sentence.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::rules::permits::{Place, exile_after, permit};

pub(super) fn lower(
    cx: &mut StepCx<'_>,
    effect: &ast::EffectPlayCard,
) -> Result<Instruction, Failure> {
    let ast::EffectPlayCard {
        optional,
        decided_by,
        starting_with,
        for_each,
        for_each_beyond,
        for_each_vote,
        duration,
        instruction,
    } = effect;
    for (field, present) in [
        ("decided_by", decided_by.is_some()),
        ("starting_with", starting_with.is_some()),
        ("for_each", for_each.is_some()),
        ("for_each_beyond", for_each_beyond.is_some()),
        ("for_each_vote", for_each_vote.is_some()),
        ("duration", duration.is_some()),
        // CR 608.2g: a mandatory cast still needs "if able" handling; "cast
        // any number" may cast none.
        (
            "mandatory",
            optional.is_none()
                && !matches!(&*instruction.what, ast::ObjectRef::Filter(chosen)
                    if matches!(chosen_count(chosen), Ok(true))),
        ),
    ] {
        if present {
            return Err(operand("play_card", field));
        }
    }
    let permit = permit(Place::Now(cx), instruction)?;
    Ok(cx.act(Verb::Play { permit }))
}

/// The exact cards an instruction offers, the spell each may be cast as, and
/// whether any number of them may be.
pub(in crate::rules) fn offered_cards(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    among: Option<&ast::ObjectRef>,
    from: Option<&kir::ZoneExpr>,
) -> Result<(SetExpr, kir::Pred, bool), Failure> {
    let any = kir::Pred::default;
    Ok(match (what, among) {
        // "spells from among them/those cards" after an earlier exile or
        // inspection.
        (ast::ObjectRef::Filter(chosen), Some(among)) => {
            let any_number = chosen_count(chosen)?;
            let spell = spell_quality(cx, &chosen.filter)?;
            (among_cards(cx, among)?, spell, any_number)
        }
        // CR 608.2g: "you may cast each [spell] from among them" lets you
        // cast any of them, one at a time.
        (ast::ObjectRef::Each(each), Some(among)) => {
            let spell = spell_quality(cx, &each.filter)?;
            (among_cards(cx, among)?, spell, true)
        }
        // CR 607.2a: "[any number of] [filter] cards exiled with this".
        (ast::ObjectRef::Filter(chosen), None)
            if let Some(cards) = crate::compose::linked_exile::matching(&chosen.filter) =>
        {
            let any_number = chosen_count(chosen)?;
            (named::linked(cx, cards)?, any(), any_number)
        }
        // CR 607.2a: "the exiled card" a linked ability reads.
        (exiled, None) if crate::compose::linked_exile::read(exiled) => {
            if !matches!(exiled, ast::ObjectRef::Related(related)
                if related.number == ast::ObjectRefCopyResultNumber::Singular)
            {
                return Err(operand("play_card_subject", "linked_exile_cards"));
            }
            (SetExpr::linked(any()), any(), false)
        }
        // CR 707.12a: "the copy" / "the copies" an earlier step made.
        (copies @ ast::ObjectRef::CopyResult(mention), None) => {
            let Some(set) = named::live(cx, copies)? else {
                return Err(operand("play_card_subject", "copy_result"));
            };
            (
                set,
                any(),
                mention.number == ast::ObjectRefCopyResultNumber::Plural,
            )
        }
        // CR 608.2c: "it", "that card": what an earlier step or the event
        // left where its player can see it.
        (mention, None) if let Some(plural) = named::plural(mention) => {
            let cards = match from {
                None => among_cards(cx, mention)?,
                Some(zone) => played_from(cx, mention, zone)?,
            };
            (cards, any(), plural)
        }
        (other, _) => return Err(operand("play_card_subject", variant(other))),
    })
}

/// CR 601.2c: `printed`, one card of the graveyard `owner` prints.
pub(in crate::rules) fn offered_target(
    cx: &mut StepCx<'_>,
    printed: &ast::ObjectRef,
    chosen: &ast::ObjectRefTarget,
    owner: Option<&ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner>,
) -> Result<SetExpr, Failure> {
    // CR 601.2c, 115.6: a per-player pick's "up to one" is the
    // announcement's; no other cast target is optional.
    let up_to = chosen.up_to.filter(|_| cx.pick_player.is_none());
    if count(&chosen.count, up_to)? {
        return Err(operand("play_card_subject", "target_count"));
    }
    // The account answers for the printed zone, not for its copy.
    let owner = crate::references::possessive(owner)
        .map(|owner| referent::answer(cx, &owner))
        .transpose()?;
    let slot = owned_graveyard_target(cx, printed, false, owner)?;
    Ok(SetExpr::One {
        object: Ref::Target { slot, member: None },
    })
}

/// CR 608.2c: the cards "from among them" names: the ones an earlier step
/// looked at or revealed, or the live ones the step just before exiled.
fn among_cards(cx: &mut StepCx<'_>, among: &ast::ObjectRef) -> Result<SetExpr, Failure> {
    match selection::cast_pool(among)? {
        Some(pool) => Ok(pool),
        None => exiled_cards(cx, among),
    }
}

/// CR 400.7: "cast it from your graveyard": the card, if it is there.
fn played_from(
    cx: &mut StepCx<'_>,
    card: &ast::ObjectRef,
    zone: &kir::ZoneExpr,
) -> Result<SetExpr, Failure> {
    match named::live(cx, card)? {
        Some(set) if play_permission::moved_where(&set, Some(zone)) => Ok(set),
        Some(SetExpr::One { object }) => Ok(SetExpr::Matching {
            zone: zone.clone(),
            filter: kir::Pred(vec![kir::Atom::Is { object }]),
        }),
        _ => Err(operand("play_card_from", variant(card))),
    }
}

fn exiled_cards(cx: &mut StepCx<'_>, exiled: &ast::ObjectRef) -> Result<SetExpr, Failure> {
    match named::live(cx, exiled)? {
        Some(
            set @ (SetExpr::Past {
                of: kir::Past::Linked { .. },
                ..
            }
            | SetExpr::Past {
                of: kir::Past::Shown { .. },
                ..
            }),
        ) => Ok(set),
        Some(set) if play_permission::moved_where(&set, None) => Ok(set),
        // CR 601.2c: "choose target card in your graveyard".
        Some(
            set @ SetExpr::One {
                object: Ref::Target { slot, .. },
            },
        ) if (cx.program.targets.get(slot as usize))
            .is_some_and(|target| target.graveyard().is_some()) =>
        {
            Ok(set)
        }
        Some(_) => Err(operand("play_card_subject", "result_zone")),
        None => Err(operand("play_card_subject", variant(exiled))),
    }
}

/// One card (`false`) or any number of them (`true`).
pub(in crate::rules) fn chosen_count(chosen: &ast::ObjectRefFilter) -> Result<bool, Failure> {
    if chosen.group_constraints.is_some() || chosen.random.is_some() {
        return Err(operand("play_card_count", "constrained"));
    }
    count(&chosen.count, chosen.up_to)
}

fn count(count: &ast::Amount, up_to: Option<bool>) -> Result<bool, Failure> {
    if up_to == Some(true) {
        return Err(operand("play_card_count", "up_to"));
    }
    match count {
        ast::Amount::Fixed(n) if n.value == 1 => Ok(false),
        ast::Amount::Chosen(n) if n.minimum == 0 && n.maximum.is_none() => Ok(true),
        other => Err(operand("play_card_count", variant(other))),
    }
}

/// CR 601.1a, 601.3e: the quality of the spell a card would be cast as;
/// lands are never offered because they have no spell.
pub(in crate::rules) fn spell_quality(
    cx: &mut StepCx<'_>,
    filter: &ast::ObjectFilter,
) -> Result<kir::Pred, Failure> {
    let card = crate::references::copied(filter, as_card(filter));
    selection::picked_filter(cx, &card)
}

/// `filter` asking a card, in every alternative, what it asks a spell.
fn as_card(filter: &ast::ObjectFilter) -> ast::ObjectFilter {
    let mut card = filter.clone();
    if card.cls == Some(ast::ObjectFilterCls::Spell) {
        card.cls = Some(ast::ObjectFilterCls::Card);
    }
    for parts in [&mut card.any_of, &mut card.all_of].into_iter().flatten() {
        *parts = parts.iter().map(as_card).collect();
    }
    card
}

/// "That spell", or "a spell cast this way": what the casts just before made.
pub(super) fn is_cast_spell(what: &ast::ObjectRef) -> bool {
    let spell = |filter: &ast::ObjectFilter, fields: &[&str]| {
        filter.cls == Some(ast::ObjectFilterCls::Spell)
            && crate::operands::present_fields(filter) == fields
    };
    match what {
        ast::ObjectRef::That(that) => that.plural.is_none() && spell(&that.filter, &["cls"]),
        ast::ObjectRef::Filter(one) => {
            crate::operands::fixed_count(&one.count) == Some(1)
                && one.up_to.is_none()
                && one.group_constraints.is_none()
                && one.random.is_none()
                && spell(&one.filter, &["cls", "relation"])
                && matches!(one.filter.relation.as_deref(),
                    Some(ast::ObjectRelation::EventResult(result))
                        if result.period.is_none()
                            && result.who.is_none()
                            && result.event == ast::ObjectRelationEventResultEvent::Cast
                            && result.scope == ast::ObjectRelationEventResultScope::ThisWay)
        }
        _ => false,
    }
}

/// The replacement sentence folds into the immediately preceding cast, now or
/// permitted for later: each spell cast this way is exiled instead of going to
/// a graveyard.
pub(super) fn exile_cast_spells(cx: &mut StepCx<'_>) -> Result<Instruction, Failure> {
    let floor = cx.floor.instructions;
    let mut verb = match cx.program.instructions.last() {
        Some(last) if cx.program.instructions.len() > floor => last.verb().cloned(),
        _ => None,
    };
    let Some(Verb::Play { permit } | Verb::Permit { permit, .. }) = &mut verb else {
        return Err(step("create-replacement", "replacement"));
    };
    if !exile_after(Some(permit)) {
        return Err(operand("play_card", "exiled_twice"));
    }
    cx.program.instructions.pop();
    Ok(cx.act(verb.expect("matched above")))
}
