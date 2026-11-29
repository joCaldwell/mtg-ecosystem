//! Private looks at the controller's own library prefix (CR 401.2, 608.2c–d,
//! 701.20a/e), lowered from typed steps by the shared step lowering.
//!
//! Family inventory (each row consumes exactly the printed steps named):
//!
//! * "Look at the top N cards of your library, then put them back in any
//!   order": one sentence, [`Verb::ReorderLibraryTop`].
//! * "Look at the top N cards of your library. Put M of them into your hand
//!   and the rest on the bottom of your library [in any / a random order]":
//!   the look sentence and the simultaneous selection that follows it,
//!   [`Verb::LookChooseHand`] with a mandatory selection. Later sentences of
//!   the block lower independently.
//! * "Look at the top N cards of your library. You may reveal a [filter] card
//!   (or up to M [filter] cards) from among them and put it (them) into your
//!   hand. Put the rest on the bottom of your library in any / a random
//!   order": exactly these three sentences as the whole block,
//!   [`Verb::LookChooseHand`] with an optional, revealed selection. The
//!   printed "may" is the selection's lower bound (CR 608.2d), so control
//!   does not wrap this optional group ([`selects_privately`]).
//!
//! The pool is the controller's own prefix; only the chooser sees it, a
//! printed reveal publishes only the selected cards, and the selection and
//! remainder are bound to that one look before any card changes zone. Any
//! other chooser, zone, count, destination, order or rider rejects under
//! `verb:look-at:<detail>`.
//!
//! Pinned Comprehensive Rules 2026-09-25:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
use ast::ObjectFilterZoneChangeHistoryFromZoneRefPosition as Position;
use kir::LookSelection;
use serde_json::json;

fn reject(detail: &str) -> Failure {
    step("look-at", detail)
}

/// CR 107.1: the fixed positive count of a look or a selection.
fn count(amount: &ast::Amount) -> Result<u32, Failure> {
    match amount {
        ast::Amount::Fixed(n) => u32::try_from(n.value)
            .ok()
            .filter(|n| *n > 0)
            .ok_or_else(|| reject("fixed_positive_count")),
        _ => Err(reject("fixed_positive_count")),
    }
}

/// The controller's own zone, at `position` when one is printed.
fn own(zone: &ast::ZoneRef, kind: ast::Zone, at: Option<Position>) -> bool {
    let ast::ZoneRef {
        zone,
        position,
        depth: None,
        owner,
    } = zone
    else {
        return false;
    };
    *zone == kind && *position == at && owner.as_deref() == Some(&Owner::Your)
}

/// CR 401.2, 701.20e: you look at your own library's fixed prefix.
fn prefix(look: &ast::Effect) -> Result<u32, Failure> {
    let ast::Effect::LookAt(looked) = look else {
        return Err(reject("look_prefix"));
    };
    let ast::EffectLookAtWhat::LookTop(top) = looked.what.as_ref() else {
        return Err(reject("look_prefix"));
    };
    if look.unread(&["who", "what"]).is_some()
        || !matches!(looked.who.as_ref(), ast::PlayerRef::You(_))
        || !own(&top.of, ast::Zone::Library, None)
    {
        return Err(reject("look_prefix"));
    }
    count(&top.top)
}

/// "Put [object] into your hand": the moved object, with no other rider.
fn into_hand(movement: &ast::Effect) -> Option<&ast::ObjectRef> {
    match movement.plain_move()? {
        PlainMove {
            what,
            to,
            order: None,
            tapped: None,
            controller: None,
            who: None,
        } if own(to, ast::Zone::Hand, None) => Some(what),
        _ => None,
    }
}

/// "Put the rest on the bottom of your library": its printed order, if any.
fn rest_to_bottom(movement: &ast::Effect) -> Option<Option<ast::EffectMoveZoneOrder>> {
    match movement.plain_move()? {
        PlainMove {
            what: ast::ObjectRef::Rest(rest),
            to,
            order,
            tapped: None,
            controller: None,
            who: None,
        } if matches!(
            rest.as_ref(),
            ast::ObjectRefRest {
                of: None,
                exclude: None
            }
        ) && own(to, ast::Zone::Library, Some(Position::Bottom)) =>
        {
            Some(order)
        }
        _ => None,
    }
}

/// CR 401.4, 701.20e: the complement goes to the bottom in the chooser's
/// order or a random one. An unordered bottom is admitted only for a
/// mandatory selection that leaves at most one card.
fn complement(
    amount: u32,
    mut selection: LookSelection,
    rest: &ast::Effect,
) -> Result<LookSelection, Failure> {
    match rest_to_bottom(rest) {
        Some(Some(ast::EffectMoveZoneOrder::Random)) => selection.random_bottom = true,
        Some(Some(ast::EffectMoveZoneOrder::Any)) => {}
        Some(None) if !selection.optional && amount.saturating_sub(selection.maximum) <= 1 => {}
        _ => return Err(reject("remainder")),
    }
    Ok(selection)
}

/// "Put N of them into your hand and the rest on the bottom." The pool and
/// its complement are the preceding look, proved at consecutive members.
fn mandatory(amount: u32, members: &[ast::Effect]) -> Result<LookSelection, Failure> {
    let [take, rest] = members else {
        return Err(reject("selection_group"));
    };
    let Some(ast::ObjectRef::FromPool(pool)) = into_hand(take) else {
        return Err(reject("selection_pool"));
    };
    let ast::ObjectRefFromPool {
        pool,
        count: taken,
        up_to: None,
        group_constraints: None,
        random: None,
    } = pool.as_ref()
    else {
        return Err(reject("selection_pool"));
    };
    if !matches!(pool.as_ref(), ast::ObjectRef::Them(_)) {
        return Err(reject("selection_pool"));
    }
    let selection = LookSelection {
        maximum: count(taken)?,
        ..LookSelection::default()
    };
    complement(amount, selection, rest)
}

/// "You may reveal a [filter] card from among them and put it into your
/// hand": a revealed, optional selection from the looked pool.
fn revealed(reveal: &ast::Effect, movement: &ast::Effect) -> Result<LookSelection, Failure> {
    let ast::Effect::Reveal(revealed) = reveal else {
        return Err(reject("reveal"));
    };
    if reveal.unread(&["who", "what"]).is_some()
        || !matches!(revealed.who.as_ref(), ast::PlayerRef::You(_))
    {
        return Err(reject("reveal"));
    }
    let ast::ObjectRef::Filter(chosen) = revealed.what.as_ref() else {
        return Err(reject("reveal_pool"));
    };
    let ast::ObjectRefFilter {
        filter,
        count: printed,
        up_to,
        group_constraints: None,
        random: None,
    } = chosen.as_ref()
    else {
        return Err(reject("reveal_pool"));
    };
    let maximum = count(printed)?;
    match up_to {
        Some(true) => {}
        // "May reveal N" can decline or pick N, not every quantity in between.
        None if maximum == 1 => {}
        None => return Err(reject("optional_exact_multiple")),
        Some(false) => return Err(reject("reveal_pool")),
    }
    let mut filter = filter.as_ref().clone();
    if !matches!(
        filter.from_among.take().as_deref(),
        Some(ast::ObjectRef::Them(_))
    ) {
        return Err(reject("reveal_pool"));
    }
    let permanent = filter.permanent.take().is_some();
    let mut filter = lower_card_filter(&filter)?;
    if permanent {
        // CR 110.4b: a permanent card is a card of a permanent type.
        filter.0.push(kir::Atom::AnyType {
            kinds: CardKind::CARD_TYPES
                .into_iter()
                .filter(|kind| !matches!(kind, CardKind::Instant | CardKind::Sorcery))
                .collect(),
        });
    }
    let selected = match into_hand(movement) {
        Some(ast::ObjectRef::It(_)) if maximum == 1 => true,
        Some(ast::ObjectRef::That(that)) if maximum == 1 => {
            ast_is(that.as_ref(), json!({"filter":{"cls":"card"}}))
        }
        Some(ast::ObjectRef::Them(_)) => maximum > 1,
        _ => false,
    };
    if !selected {
        return Err(reject("selected_object"));
    }
    Ok(LookSelection {
        filter,
        maximum,
        optional: true,
        reveal: true,
        random_bottom: false,
    })
}

/// A sentence of steps alone, with no condition or count binding.
fn plain(sentence: &Sentence) -> bool {
    sentence.condition.is_none()
        && sentence.condition_kind.is_none()
        && sentence.bindings.is_empty()
}

/// CR 608.2d: whether a block begins with a private look followed by an
/// optional group, which this family owns as one selection rather than a
/// control wrap.
pub(crate) fn selects_privately(look: &Sentence, group: &Sentence) -> bool {
    matches!(look.steps.as_slice(), [ast::Effect::LookAt(_)])
        && matches!(group.steps.as_slice(), [ast::Effect::OptionalGroup(_)])
}

/// The optional revealed selection that is the whole block: the look, the
/// controller's optional reveal-and-take, and the remainder's placement.
/// `None` when the block does not begin with the [`selects_privately`] cue.
pub(crate) fn optional_block(
    effects: &[Sentence],
) -> Option<Result<(u32, LookSelection), Failure>> {
    if !matches!(effects, [look, group, ..] if selects_privately(look, group)) {
        return None;
    }
    Some(match effects {
        [look, group, rest] => certify(
            [&look.steps, &group.steps, &rest.steps],
            effects.iter().all(plain),
        ),
        _ => Err(reject("selection_sequence")),
    })
}

/// CR 608.2c/d, 701.20e: certify the complete private selection for reference
/// admission from the same step proof that lowers it.
pub(crate) fn certifies_inspection(effects: &[ast::Sentence]) -> bool {
    let [look, group, rest] = effects else {
        return false;
    };
    let plain = effects.iter().all(|sentence| {
        sentence.condition.is_none()
            && sentence.condition_kind.is_none()
            && sentence.condition_position.is_none()
            && sentence.otherwise.is_none()
            && sentence.bindings.as_ref().is_none_or(Vec::is_empty)
            && sentence.after_conditional.is_none()
    });
    certify([&look.steps, &group.steps, &rest.steps], plain).is_ok()
}

fn certify(steps: [&[ast::Effect]; 3], plain: bool) -> Result<(u32, LookSelection), Failure> {
    let [
        [look],
        [group_step @ ast::Effect::OptionalGroup(optional)],
        [rest],
    ] = steps
    else {
        return Err(reject("selection_sequence"));
    };
    if !plain {
        return Err(reject("qualified_sentence"));
    }
    let amount = prefix(look)?;
    let ([reveal, movement], true, None) = (
        optional.steps.as_slice(),
        matches!(optional.who.as_ref(), ast::PlayerRef::You(_)),
        group_step.unread(&["who", "steps"]),
    ) else {
        return Err(reject("selection_group"));
    };
    Ok((
        amount,
        complement(amount, revealed(reveal, movement)?, rest)?,
    ))
}

pub(super) fn choose_hand(context: Context, amount: u32, selection: LookSelection) -> Verb {
    Verb::LookChooseHand {
        player: PlayerExpr::you(context),
        amount: Amount::fixed(i64::from(amount)),
        selection,
    }
}

/// Lower the optional revealed selection block and report the selection's
/// pronoun binding for the frozen reference comparison.
pub(super) fn optional(
    effects: &[Sentence],
    context: Context,
    block: u32,
) -> Option<Result<Instruction, Failure>> {
    let lowered = optional_block(effects)?;
    Some(lowered.map(|(amount, selection)| {
        // The block's single local selection producer binds the pronoun.
        if let ast::Effect::OptionalGroup(group) = &effects[1].steps[0]
            && let Some(object) = group.steps.get(1).and_then(into_hand)
            && let Some(word) = match object {
                ast::ObjectRef::It(_) => Some("it"),
                ast::ObjectRef::That(_) => Some("that"),
                _ => None,
            }
        {
            crate::reference_trace::record(|| crate::reference_trace::Bound {
                block,
                word,
                resolved: crate::reference_trace::Resolved::StepResult {
                    step: "/effects/1/steps/0/steps/0/what".into(),
                    role: "selection",
                },
            });
        }
        Instruction::act(choose_hand(context, amount, selection), block)
    }))
}

/// A mandatory hand selection can be followed by independent instructions
/// in the same spell or ability. Consume precisely the two linked sentences.
pub(crate) fn mandatory_pair(
    look: &Sentence,
    movement: &Sentence,
    context: Context,
) -> Result<Option<Verb>, Failure> {
    let [look_step @ ast::Effect::LookAt(_)] = look.steps.as_slice() else {
        return Ok(None);
    };
    let [group @ ast::Effect::Simultaneous(members)] = movement.steps.as_slice() else {
        return Ok(None);
    };
    if look_step.unread(&["who", "what"]).is_some() || group.unread(&["steps"]).is_some() {
        return Ok(None);
    }
    if !(plain(look) && plain(movement)) {
        return Err(reject("qualified_sentence"));
    }
    let amount = prefix(look_step)?;
    Ok(Some(choose_hand(
        context,
        amount,
        mandatory(amount, &members.steps)?,
    )))
}

/// CR 401.2, 608.2c, 701.20e: one private look at your library's
/// fixed-size prefix, followed immediately by returning that exact pool
/// to the top in any order. "Them" refers to this look.
pub(super) fn reorder_top(
    cx: &mut StepCx<'_>,
    steps: &[ast::Effect],
) -> Result<Instruction, Failure> {
    uncounted(cx)?;
    let unlowered = || reject("unlowered");
    let [look @ ast::Effect::LookAt(looked), movement, ..] = steps else {
        return Err(unlowered());
    };
    reads_only(look, &["who", "what"])?;
    let Some(PlainMove {
        what: ast::ObjectRef::Them(_),
        to,
        order: Some(ast::EffectMoveZoneOrder::Any),
        tapped: None,
        controller: None,
        who: None,
    }) = movement.plain_move()
    else {
        return Err(unlowered());
    };
    let ast::EffectLookAtWhat::LookTop(top) = looked.what.as_ref() else {
        return Err(unlowered());
    };
    if !matches!(looked.who.as_ref(), ast::PlayerRef::You(_))
        || !own(to, ast::Zone::Library, Some(Position::Top))
        || !own(&top.of, ast::Zone::Library, None)
    {
        return Err(unlowered());
    }
    let amount = fixed_positive_amount(&top.top)?;
    Ok(cx.act(Verb::ReorderLibraryTop {
        player: PlayerExpr::you(cx.context),
        amount: Amount::Fixed { value: amount },
    }))
}
