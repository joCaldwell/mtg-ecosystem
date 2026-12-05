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
    library::zone_is(zone, kind, Some(&Owner::Your), at)
}

/// CR 401.2, 701.20e: you look at your own library's fixed prefix.
fn prefix(look: &ast::Effect) -> Result<u32, Failure> {
    let ast::Effect::LookAt(looked) = look else {
        return Err(reject("look_prefix"));
    };
    let ast::EffectLookAtWhat::LookTop(top) = looked.what.as_ref() else {
        return Err(reject("look_prefix"));
    };
    if look.first_unread_field(&["who", "what"]).is_some()
        || !matches!(looked.who.as_ref(), ast::PlayerRef::You(_))
        || !own(&top.of, ast::Zone::Library, None)
    {
        return Err(reject("look_prefix"));
    }
    count(&top.top)
}

/// "Put [object] into your hand": the moved object, with no other rider.
fn into_hand(movement: &ast::Effect) -> Option<&ast::ObjectRef> {
    match plain_move(movement)? {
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
    match plain_move(movement)? {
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
    if reveal.first_unread_field(&["who", "what"]).is_some()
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
        filter.0.push(kir::Atom::permanent_card());
    }
    let selected = match into_hand(movement) {
        Some(ast::ObjectRef::It(_)) if maximum == 1 => true,
        Some(ast::ObjectRef::That(that)) if maximum == 1 => {
            that.plural.is_none() && card_result::bare_card_filter(&that.filter)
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
fn plain(sentence: &ast::Sentence) -> bool {
    sentence.condition.is_none()
        && sentence.condition_kind.is_none()
        && sentence.bindings.as_ref().is_none_or(Vec::is_empty)
}

/// CR 608.2d: whether a block begins with a private look followed by an
/// unconditioned optional group, which this family owns as one selection
/// rather than a control wrap. A conditioned group ("If it's a creature
/// card, you may reveal it ...") reads the look's own card instead
/// ([`inspect`]).
pub(crate) fn selects_privately(look: &ast::Sentence, group: &ast::Sentence) -> bool {
    matches!(look.steps.as_slice(), [ast::Effect::LookAt(_)])
        && matches!(group.steps.as_slice(), [ast::Effect::OptionalGroup(_)])
        && group.condition.is_none()
        && group.condition_kind.is_none()
}

/// The optional revealed selection that is the whole block: the look, the
/// controller's optional reveal-and-take, and the remainder's placement.
/// `None` when the block does not begin with the [`selects_privately`] cue.
pub(crate) fn optional_block(
    effects: &[ast::Sentence],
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
        group_step.first_unread_field(&["who", "steps"]),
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

/// Lower the optional revealed selection block.
pub(super) fn optional(
    effects: &[ast::Sentence],
    context: Context,
    block: u32,
) -> Option<Result<Instruction, Failure>> {
    let lowered = optional_block(effects)?;
    Some(lowered.map(|(amount, selection)| {
        Instruction::act(choose_hand(context, amount, selection), block)
    }))
}

/// A mandatory hand selection can be followed by independent instructions
/// in the same spell or ability. Consume precisely the two linked sentences.
pub(crate) fn mandatory_pair(
    look: &ast::Sentence,
    movement: &ast::Sentence,
    context: Context,
) -> Result<Option<Verb>, Failure> {
    let [look_step @ ast::Effect::LookAt(_)] = look.steps.as_slice() else {
        return Ok(None);
    };
    let [group @ ast::Effect::Simultaneous(members)] = movement.steps.as_slice() else {
        return Ok(None);
    };
    if look_step.first_unread_field(&["who", "what"]).is_some()
        || group.first_unread_field(&["steps"]).is_some()
    {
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
    }) = plain_move(movement)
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

/// CR 701.20e, 401.2, 402.3: "you" look at the top cards of a library or at
/// a player's hand. The cards are shown to you alone while the instructions
/// that read them resolve; the block folds those into the inspection's body.
/// Another looker, a whole library and any other shape reject by name.
pub(super) fn inspect(cx: &mut StepCx<'_>, step: &ast::Effect) -> Result<Instruction, Failure> {
    uncounted(cx)?;
    let ast::Effect::LookAt(looked) = step else {
        return Err(reject("unlowered"));
    };
    reads_only(step, &["who", "what"])?;
    if !matches!(looked.who.as_ref(), ast::PlayerRef::You(_)) {
        return Err(reject("viewer"));
    }
    let source = match looked.what.as_ref() {
        ast::EffectLookAtWhat::LookTop(top) => {
            let ast::ZoneRef {
                zone: ast::Zone::Library,
                position: None,
                depth: None,
                owner,
            } = top.of.as_ref()
            else {
                return Err(reject("library_zone"));
            };
            let player = match owner.as_deref() {
                Some(Owner::Your) => PlayerExpr::you(cx.context),
                Some(Owner::PlayerRef(player)) => pilot_player(cx, player)?,
                _ => return Err(reject("library_owner")),
            };
            kir::InspectSource::LibraryTop {
                player,
                count: count(&top.top)?,
                until: None,
            }
        }
        ast::EffectLookAtWhat::ObjectRef(object) => match object.as_ref() {
            ast::ObjectRef::ZoneCards(cards) if cards.zone == ast::ObjectRefZoneCardsZone::Hand => {
                let player = pilot_player(cx, &cards.owner)?;
                kir::InspectSource::Hand { player }
            }
            ast::ObjectRef::ZoneCards(cards)
                if cards.zone == ast::ObjectRefZoneCardsZone::Library =>
            {
                return Err(reject("whole_library"));
            }
            _ => return Err(reject("object")),
        },
    };
    let owner = match &source {
        kir::InspectSource::LibraryTop { player, .. } | kir::InspectSource::Hand { player } => {
            player.clone()
        }
        kir::InspectSource::Objects { .. } => return Err(reject("object")),
    };
    // CR 608.2d: choosing some of the looked-at library cards is a
    // selection over the inspected prefix, which this lowering does not
    // own. A choice from a looked-at hand is its own step
    // (`choose_object`), inside this inspection.
    let hand = matches!(source, kir::InspectSource::Hand { .. });
    if !hand && crate::references::selected_from(step) {
        return Err(reject("selection_sequence"));
    }
    let var = cx.vars.bind().hold();
    crate::references::inspected(step, var, owner, hand);
    Ok(Instruction::Kernel {
        node: kir::Node::Inspect {
            var,
            viewer: PlayerExpr::you(cx.context),
            source,
            visibility: kir::InspectVisibility::Private,
            body: Box::new(kir::Node::Seq(vec![])),
        },
        source_block: cx.source_block,
    })
}

/// The look is the reorder of [`reorder_top`]: its next step puts "them"
/// back.
pub(super) fn reorders(steps: &[ast::Effect]) -> bool {
    matches!(steps, [ast::Effect::LookAt(_), ast::Effect::MoveZone(movement), ..]
        if matches!(movement.what.as_ref(), ast::ObjectRef::Them(_)))
}
