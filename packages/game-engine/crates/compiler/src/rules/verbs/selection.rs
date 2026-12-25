//! A choice among the cards an earlier inspection of the block showed of
//! the top of a library (CR 608.2c-d, 701.20a, 701.20e):
//! "put up to two creature cards from among them onto the battlefield",
//! "put one of them into your hand", "you may reveal a creature card from
//! among them", and "the rest" of those cards.
//!
//! A selecting step lowers to a [`kir::Node::Choose`] over the inspected
//! cards that match its filter, with an empty body, then the step's own
//! action on the chosen cards. The block's inspection fold gives the choice
//! that action and every later step that reads it (`compose::inspection`),
//! so the chosen cards and the rest are both bound before any card moves.
//!
//! Bounds (CR 608.2d): "N" is N..N, "up to N" 0..N, "any number" from none
//! to every card of an inspection of a fixed size (CR 107.1c), and a printed
//! "may", which the control peel leaves on the selecting step
//! (`compose::inspection`), lowers the minimum to 0. A
//! revealed selection shows the chosen cards to every player while the
//! steps that read them resolve (CR 701.20a).
//!
//! "All [X] cards revealed this way" are the inspection's cards that match
//! the filter, moved with no choice.
//!
//! Several picks from one inspection act in printed order, and a card one
//! of them moved out of the library is no longer among the inspected cards.
//! "The rest", and each later pick, is the inspection's cards less the one
//! earlier pick that can still be in the library: one put on its top or
//! bottom, or one that could not enter the battlefield. With no such pick
//! it leaves out the last. Two such picks reject. "Shuffle the rest into
//! your library" is a shuffle of the library the rest never left.
//!
//! Whoever looked at the cards chooses among them and orders the ones they
//! put back (CR 701.20e); you choose among revealed ones, whose owner orders
//! them (CR 401.4). Any other count, constraint or rider rejects under
//! `verb:look-at:<detail>`.
//!
//! Pinned Comprehensive Rules 2026-11-06:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::references::{self, Shown};
use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;

fn reject(detail: &str) -> Failure {
    step("look-at", detail)
}

/// A choice among shown cards, before its chooser is bound.
pub(super) struct Selection {
    pub(super) pool: Shown,
    filter: kir::Pred,
    minimum: kir::Amount,
    maximum: kir::Amount,
}

/// CR 608.2c-d: the shown cards of `filter` that the picks among them left
/// where they were ([`but`]).
fn left(pool: &Shown, filter: kir::Pred) -> Result<SetExpr, Failure> {
    let mut picks = references::picked_from(pool.var);
    picks.retain(|pick| pick.chosen);
    but(pool, filter, &picks)
}

/// The cards of `filter` in `pool` but the one of `picks` that can still be
/// there, or but the last.
fn but(pool: &Shown, filter: kir::Pred, picks: &[Shown]) -> Result<SetExpr, Failure> {
    let staying: Vec<_> = picks.iter().filter(|pick| !pick.gone).collect();
    let except = match staying.as_slice() {
        [] => picks.last(),
        [pick] => Some(*pick),
        _ => return Err(reject("remainder_choice")),
    };
    Ok(SetExpr::shown(pool.var, filter).without(except.map(Shown::set)))
}

/// Whether cards put `to` a destination are sure to leave the library. A
/// card that cannot enter the battlefield stays where it is (CR 303.4g,
/// 614.17).
fn leaves_library(to: &Destination) -> bool {
    matches!(
        to,
        Destination::OwnerHand | Destination::OwnerGraveyard | Destination::Exile { .. }
    )
}

/// Who acts on shown cards when nobody else is named: the player who sees
/// them, or you once they are revealed.
fn actor(cx: &StepCx<'_>, shown: &Shown) -> PlayerExpr {
    (shown.looker.clone()).unwrap_or_else(|| PlayerExpr::you(cx.context))
}

/// CR 110.2a: who moves the shown cards: the player `who` names, who saw
/// them or whose revealed cards they are.
pub(super) fn mover(
    cx: &mut StepCx<'_>,
    who: Option<&ast::PlayerRef>,
    shown: &Shown,
) -> Result<PlayerExpr, Failure> {
    let actor = actor(cx, shown);
    let Some(who) = who else {
        return Ok(actor);
    };
    if shown.who.as_ref() == Some(who) {
        return Ok(actor);
    }
    let named = pilot_player(cx, who)?;
    match named == actor || shown.looker.is_none() && named == shown.owner {
        true => Ok(named),
        false => Err(step("move-zone", "mover")),
    }
}

/// CR 107.3a, 607.2d, 608.2c: the filter of a card picked among inspected
/// ones. X is the announced one unless the sentence defines it.
pub(super) fn picked_filter(
    cx: &mut StepCx<'_>,
    filter: &ast::ObjectFilter,
) -> Result<kir::Pred, Failure> {
    let announced = cx.x.is_none();
    card_filter(cx, filter, |filter| {
        crate::operands::lower_picked_card_filter(filter, announced)
    })
}

/// CR 608.2c, 608.2g: the shown cards `among` names, for a cast among them:
/// `None` when it names none. A cast card leaves the pool for the stack.
pub(super) fn cast_pool(among: &ast::ObjectRef) -> Result<Option<SetExpr>, Failure> {
    (references::shown(among))
        .map(|pool| left(&pool, Pred::default()))
        .transpose()
}

/// The selection `what` makes among shown cards, or `None` when it selects
/// from none. `optional` is a printed "may" the control peel left on the step.
pub(super) fn selection(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    optional: bool,
) -> Result<Option<Selection>, Failure> {
    let (pool, filter, amount, up_to) = match what {
        ast::ObjectRef::Filter(selected) => {
            // The account records "them" by its printed node, so the pool
            // is read before the filter is copied without it.
            let pool = selected.filter.from_among.as_deref();
            let Some(pool) = pool.and_then(references::shown) else {
                return Ok(None);
            };
            let ast::ObjectRefFilter {
                filter,
                count,
                up_to,
                group_constraints: None,
                random: None,
            } = selected.as_ref()
            else {
                return Err(reject("selection"));
            };
            let mut plain = (**filter).clone();
            plain.from_among = None;
            let plain = references::copied(&**filter, plain);
            (
                pool,
                picked_filter(cx, &plain)?,
                count,
                *up_to == Some(true),
            )
        }
        ast::ObjectRef::FromPool(selected) => {
            let Some(pool) = references::shown(&selected.pool) else {
                return Ok(None);
            };
            let ast::ObjectRefFromPool {
                pool: _,
                count,
                up_to,
                group_constraints: None,
                random: None,
            } = selected.as_ref()
            else {
                return Err(reject("selection"));
            };
            (pool, kir::Pred::default(), count, up_to.is_some())
        }
        _ => return Ok(None),
    };
    // CR 107.1c, 608.2d: "any number" of them is up to every card shown.
    let any = super::counters::any_number(amount);
    let maximum = if any {
        pool.total()
    } else {
        super::look::prefix_count(cx, amount)?
    };
    let none = any || up_to || optional;
    Ok(Some(Selection {
        pool,
        filter,
        minimum: match none {
            true => kir::Amount::fixed(0),
            false => maximum.clone(),
        },
        maximum,
    }))
}

/// Every one of some shown cards.
pub(super) struct Every {
    pub(super) pool: Shown,
    filter: kir::Pred,
    pub(super) set: SetExpr,
}

/// CR 608.2c, 701.20a: "all [X] cards revealed this way", the matching ones of
/// the shown cards that are still there, or "all other cards" but the one the
/// text named. `None` for any other object.
pub(super) fn every(cx: &mut StepCx<'_>, what: &ast::ObjectRef) -> Result<Option<Every>, Failure> {
    let printed = match what {
        ast::ObjectRef::All(all) => &all.filter,
        ast::ObjectRef::Each(each) => &each.filter,
        _ => return Ok(None),
    };
    // "All [X] cards from among them" names the pool in its filter.
    let named = printed.from_among.as_deref().unwrap_or(what);
    let this_way = matches!(printed.relation.as_deref(), Some(ast::ObjectRelation::EventResult(of))
        if of.event == ast::ObjectRelationEventResultEvent::Reveal
            && of.scope == ast::ObjectRelationEventResultScope::ThisWay
            && of.who.is_none());
    let pool =
        references::shown(named).or_else(|| this_way.then(references::revealed_this_way).flatten());
    let Some(pool) = pool else {
        return Ok(None);
    };
    let mut filter = (**printed).clone();
    if filter.from_among.take().is_none() {
        filter.relation = None;
    }
    let other = filter.other.take().is_some();
    let filter = references::copied(&**printed, filter);
    let filter = picked_filter(cx, &filter)?;
    let set = match other {
        true => {
            // CR 608.2c: other than the one the text named: a source is
            // never among them.
            let one = references::other(printed)
                .and_then(|one| references::shown_past(&one))
                .filter(|one| one.from == Some(pool.var));
            let picks = one.map_or_else(|| references::picked_from(pool.var), |one| vec![one]);
            if picks.is_empty() {
                return Err(reject("remainder_choice"));
            }
            but(&pool, filter.clone(), &picks)?
        }
        false => left(&pool, filter.clone())?,
    };
    Ok(Some(Every { pool, filter, set }))
}

/// CR 107.1c, 608.2c-d: "a creature card and/or a land card from among
/// them": the filter of each slot, which a different card fills or none
/// does. `None` for any other object.
fn slots(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
) -> Result<Option<(Shown, Vec<kir::Pred>)>, Failure> {
    let ast::ObjectRef::CardExtractionGroup(group) = what else {
        return Ok(None);
    };
    let Some(ast::ObjectRefCardExtractionGroupSource::Pool(source)) = group.source.as_deref()
    else {
        return Ok(None);
    };
    let Some(pool) = references::shown(&source.pool) else {
        return Ok(None);
    };
    if group.combine != ast::ObjectRefCardExtractionGroupCombine::AnyNonempty {
        return Err(reject("selection"));
    }
    let slots = (group.members.iter())
        .map(|slot| match slot {
            ast::CardExtractionSlot {
                filter,
                count,
                up_to: None,
                group_constraints: None,
            } if matches!(&**count, ast::Amount::Fixed(n) if n.value == 1) => {
                picked_filter(cx, filter)
            }
            _ => Err(reject("selection")),
        })
        .collect::<Result<_, _>>()?;
    Ok(Some((pool, slots)))
}

/// The choice of `selection`, printed at `what`, with an empty body, and the
/// pick it binds, whose cards go `to` a destination or stay for a later step.
pub(super) fn choose(
    cx: &StepCx<'_>,
    what: &ast::ObjectRef,
    selection: Selection,
    to: Option<&Destination>,
) -> Result<(Instruction, Shown), Failure> {
    let set = left(&selection.pool, selection.filter)?;
    let var = cx.vars.bind().hold();
    let pick = Shown {
        chosen: true,
        gone: to.is_some_and(leaves_library),
        ..selection.pool.pick(var)
    };
    references::picks(what, pick.clone());
    let node = kir::Node::Choose {
        var,
        chooser: kir::ChoiceBy::decision(actor(cx, &selection.pool)),
        domain: kir::ChoiceDomain::Objects {
            set,
            minimum: selection.minimum,
            maximum: selection.maximum,
            together: None,
        },
        body: Box::new(kir::Node::Seq(vec![])),
        keep: None,
    };
    let source_block = cx.source_block;
    Ok((Instruction::Kernel { node, source_block }, pick))
}

/// `selection`, printed at `what`, and its cards put `to` one place.
fn choose_and_move(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    selection: Selection,
    to: Destination,
) -> Result<Vec<Instruction>, Failure> {
    let (choice, pick) = choose(cx, what, selection, Some(&to))?;
    let what = pick.set();
    Ok(vec![choice, cx.act(Verb::Move { what, to })])
}

/// CR 608.2c-d, 701.20a, 701.20e: lower `step` when it selects among a
/// library-prefix inspection's cards, or a simultaneous group with such a
/// member, to its instructions; `None` for any other step.
pub(super) fn lower(
    cx: &mut StepCx<'_>,
    s: &ast::Effect,
) -> Result<Option<Vec<Instruction>>, Failure> {
    lower_at(cx, s, cx.program.instructions.len())
}

/// [`lower`], whose first instruction will be the block program's `at`.
fn lower_at(
    cx: &mut StepCx<'_>,
    s: &ast::Effect,
    at: usize,
) -> Result<Option<Vec<Instruction>>, Failure> {
    match s {
        ast::Effect::MoveZone(movement) => {
            let what = &movement.what;
            let reads = [
                "what",
                "to",
                "order",
                "tapped",
                "controller",
                "entry",
                "who",
            ];
            if let Some(Every { pool, filter, set }) = every(cx, what)? {
                reads_only(s, &reads)?;
                let to = destination(cx, movement, &pool)?;
                // A card that may stay behind is not one of the rest, so
                // they are chosen, every one of them.
                if !leaves_library(&to) {
                    let all = pool.total();
                    let every = Selection {
                        pool,
                        filter,
                        minimum: all.clone(),
                        maximum: all,
                    };
                    return choose_and_move(cx, what, every, to).map(Some);
                }
                return Ok(Some(vec![cx.act(Verb::Move { what: set, to })]));
            }
            let may = s.modifiers().optional;
            if may && let Some((pool, slots)) = slots(cx, what)? {
                reads_besides_offer(s, &["what", "to", "entry"])?;
                let to = destination(cx, movement, &pool)?;
                // Each pick leaves out only the one before it.
                if !leaves_library(&to) {
                    return Err(reject("selection"));
                }
                let mut instructions = vec![];
                for filter in slots {
                    let selection = Selection {
                        pool: pool.clone(),
                        filter,
                        minimum: kir::Amount::fixed(0),
                        maximum: kir::Amount::fixed(1),
                    };
                    instructions.extend(choose_and_move(cx, what, selection, to.clone())?);
                }
                return Ok(Some(instructions));
            }
            let Some(selection) = selection(cx, what, may)? else {
                return Ok(None);
            };
            // CR 608.2c: "that creature" is the one this move put there.
            references::lowered(s, at + 1);
            reads_besides_offer(s, &reads)?;
            let to = destination(cx, movement, &selection.pool)?;
            choose_and_move(cx, what, selection, to).map(Some)
        }
        // CR 406.3: "exile one of them" exiles the chosen cards face up
        // unless it says face down.
        ast::Effect::Exile(exile) => {
            let named = match every(cx, &exile.what)? {
                Some(Every { pool, set, .. }) => Some((set, pool)),
                None => rest(&exile.what)?,
            };
            if let Some((what, pool)) = named {
                reads_only(s, &["what", "who"])?;
                mover(cx, exile.who.as_deref(), &pool)?;
                let to = Destination::exile();
                return Ok(Some(vec![cx.act(Verb::Move { what, to })]));
            }
            let face_down = exile.face_down.is_some();
            let Some(selection) = selection(cx, &exile.what, s.modifiers().optional)? else {
                return Ok(None);
            };
            reads_besides_offer(s, &["what", "faceDown"])?;
            let to = if face_down {
                super::exile::face_down_exile()
            } else {
                Destination::exile()
            };
            // CR 608.2c: "that card" is the one this move exiled.
            references::lowered(s, at + 1);
            choose_and_move(cx, &exile.what, selection, to).map(Some)
        }
        // CR 701.20a: the chosen cards are shown to every player while the
        // steps that read them resolve.
        ast::Effect::Reveal(shown) => {
            let Some(selection) = selection(cx, &shown.what, s.modifiers().optional)? else {
                return Ok(None);
            };
            reads_besides_offer(s, &["who", "what"])?;
            let viewer = mover(cx, Some(&shown.who), &selection.pool)
                .map_err(|_| step("reveal", "revealer"))?;
            // CR 701.20b: revealing a card leaves it where it is.
            let (choice, pick) = choose(cx, &shown.what, selection, None)?;
            references::shows(s, "", pick.clone());
            let public = kir::Node::Inspect {
                var: cx.vars.bind().hold(),
                viewer,
                source: kir::InspectSource::Objects { set: pick.set() },
                visibility: kir::InspectVisibility::Public,
                body: Box::new(kir::Node::Seq(vec![])),
            };
            let source_block = cx.source_block;
            let public = Instruction::Kernel {
                node: public,
                source_block,
            };
            Ok(Some(vec![choice, public]))
        }
        // CR 608.2c: "put one of them into your hand and the rest into your
        // graveyard" is the selection and the rest, each its own step.
        // CR 608.2d: "you may put up to one ... and up to one ..." is those
        // picks; choosing none declines.
        ast::Effect::Simultaneous(group) => {
            let ast::EffectSimultaneous {
                optional,
                decided_by: None,
                starting_with: None,
                for_each: None,
                for_each_beyond: None,
                for_each_vote: None,
                duration: None,
                steps,
            } = group.as_ref()
            else {
                return Ok(None);
            };
            let mut picks = vec![];
            let mut named = false;
            for member in steps {
                let what = match member {
                    ast::Effect::MoveZone(movement) => &movement.what,
                    ast::Effect::Exile(exile) => &exile.what,
                    _ => {
                        picks.push(None);
                        continue;
                    }
                };
                named |= referent::inspection(what).is_some();
                picks.push(picked(cx, what)?);
            }
            if picks.iter().all(Option::is_none) && !named
                || (optional.is_some() && picks.iter().any(|pick| *pick != Some(Picked::UpTo)))
            {
                return Ok(None);
            }
            let mut instructions = vec![];
            for member in steps {
                match lower_at(cx, member, at + instructions.len())? {
                    Some(lowered) => instructions.extend(lowered),
                    None => instructions.push(lower_step(cx, member)?),
                }
            }
            Ok(Some(instructions))
        }
        _ => Ok(None),
    }
}

/// How an object picks among a library-prefix inspection's cards.
#[derive(PartialEq)]
enum Picked {
    /// "Up to N" or "any number" of them, so possibly none.
    UpTo,
    /// A number of them, or every one of a description.
    Exactly,
}

fn picked(cx: &mut StepCx<'_>, what: &ast::ObjectRef) -> Result<Option<Picked>, Failure> {
    if every(cx, what)?.is_some() {
        return Ok(Some(Picked::Exactly));
    }
    Ok(selection(cx, what, false)?.map(|selection| {
        match selection.minimum == kir::Amount::fixed(0) {
            true => Picked::UpTo,
            false => Picked::Exactly,
        }
    }))
}

/// Where a move puts `shown` cards: onto the battlefield under the mover's
/// control (CR 110.2a), or into one of their owner's zones.
pub(super) fn destination(
    cx: &mut StepCx<'_>,
    movement: &ast::EffectMoveZone,
    shown: &Shown,
) -> Result<Destination, Failure> {
    let mover = mover(cx, movement.who.as_deref(), shown)?;
    printed_destination(cx, movement, &shown.owner, mover, shown.looker.as_ref())
}

/// [`destination`] of cards of `owner`, put there by `actor`.
fn printed_destination(
    cx: &mut StepCx<'_>,
    movement: &ast::EffectMoveZone,
    owner: &PlayerExpr,
    actor: PlayerExpr,
    looker: Option<&PlayerExpr>,
) -> Result<Destination, Failure> {
    let ast::EffectMoveZone {
        tapped,
        controller,
        order,
        to,
        ..
    } = movement;
    if library::zone_is(to, ast::Zone::Battlefield, None, None) {
        if order.is_some()
            || *tapped == Some(false)
            || matches!(controller, Some(ast::EffectMoveZoneController::Owner))
        {
            return Err(step("move-zone", "battlefield_entry_modifier"));
        }
        let controller = match controller {
            Some(ast::EffectMoveZoneController::You) => PlayerExpr::you(cx.context),
            _ => actor,
        };
        return moving::arrival(
            cx,
            controller,
            *tapped == Some(true),
            movement.entry.as_deref(),
        );
    }
    if tapped.is_some() || movement.entry.is_some() {
        return Err(step("move-zone", "entry_modifier"));
    }
    if controller.is_some() {
        return Err(step("move-zone", "mover"));
    }
    inspected_destination(cx, to, *order, owner, looker)
}

/// CR 400.3, 401.4, 701.20a: where shown cards of `owner` go: their hand,
/// graveyard or library. A card can only go to its owner's zone, so a named
/// player there is that owner. The `looker` orders the cards they put into
/// another player's library; revealed ones are ordered by their owner.
fn inspected_destination(
    cx: &mut StepCx<'_>,
    to: &ast::ZoneRef,
    order: Option<ast::EffectMoveZoneOrder>,
    owner: &PlayerExpr,
    looker: Option<&PlayerExpr>,
) -> Result<Destination, Failure> {
    let own = owner.is_you();
    let rejected = |detail| Err(operand("destination", detail));
    if !match to.owner.as_deref() {
        Some(Owner::Your) => own,
        Some(Owner::ItsOwner) => true,
        Some(Owner::PlayerRef(player)) => pilot_player(cx, player)? == *owner,
        Some(Owner::Their | Owner::ThatPlayer) => !own,
        _ => false,
    } {
        return rejected("inspected_owner");
    }
    match moving::place(to, order, |_| true) {
        // CR 401.4: "in any order" tells you to order revealed cards that
        // belong to another player.
        Some(Destination::Library { .. })
            if looker.is_none() && !own && order == Some(ast::EffectMoveZoneOrder::Any) =>
        {
            Err(reject("library_owner"))
        }
        Some(to @ Destination::Library { .. }) if to != Destination::bottom_at_random() => {
            Ok(match looker.filter(|looker| *looker != owner) {
                Some(looker) => to.ordered_by(looker.clone()),
                None => to,
            })
        }
        Some(to) => Ok(to),
        None => rejected("inspected_zone"),
    }
}

/// CR 608.2c: the shown cards "it", "those cards" or "the rest" names, and
/// the group they are of.
pub(super) fn named_cards(what: &ast::ObjectRef) -> Result<Option<(SetExpr, Shown)>, Failure> {
    match referent::inspection(what) {
        Some(shown) => Ok(Some((shown.set(), shown))),
        None => rest(what),
    }
}

/// CR 608.2c: "the rest", the shown cards the block's picks and casts among
/// them left. `None` when the account did not resolve `what` to that.
fn rest(what: &ast::ObjectRef) -> Result<Option<(SetExpr, Shown)>, Failure> {
    let Some(pool) = references::shown_rest(what) else {
        return Ok(None);
    };
    let picks = references::picked_from(pool.var);
    Ok(Some((but(&pool, Pred::default(), &picks)?, pool)))
}

/// CR 701.24a, 701.24d: "shuffle the rest into your library". The rest never
/// left the top of your library, so shuffling it is the whole step, even with
/// no cards shown. `None` when `what` is not the rest of such picks. A pick
/// put at an end of the library would lose its place. Whose library it is.
pub(super) fn shuffle_rest(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
) -> Result<Option<PlayerExpr>, Failure> {
    let every = every(cx, what)?.filter(|every| every.filter.is_empty());
    let named = match every {
        Some(every) => Some(every.pool),
        None => rest(what)?.map(|(_, pool)| pool),
    };
    let Some(pool) = named else {
        return Ok(None);
    };
    let placed = |verb: &Verb| {
        matches!(verb, Verb::Move { what, to: Destination::Library { .. } }
            if what.shown_cards().is_some())
    };
    if (cx.program.instructions.iter())
        .any(|Instruction::Kernel { node, .. }| node.any_verb(&mut |verb| placed(verb)))
    {
        return Err(reject("remainder_shuffle"));
    }
    Ok(Some(pool.owner))
}

/// CR 400.7j, 608.2c-d, 701.17c: "put a [filter] card from among them into
/// your hand" chooses among the cards an earlier step put in a public zone,
/// each still there, and moves the choice where `to` says, given whose they
/// all are. `None` when `what` picks from no such step.
pub(super) fn earlier_cards(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    to: impl FnOnce(&mut StepCx<'_>, Option<&PlayerExpr>) -> Result<Destination, Failure>,
) -> Result<Option<Instruction>, Failure> {
    let ast::ObjectRef::Filter(selected) = what else {
        return Ok(None);
    };
    let Some((set, filter, owner)) = super::card_result::public_cards(cx, &selected.filter)? else {
        return Ok(None);
    };
    let ast::ObjectRefFilter {
        filter: _,
        count,
        up_to,
        group_constraints: None,
        random: None,
    } = selected.as_ref()
    else {
        return Err(reject("selection"));
    };
    let to = to(cx, owner.as_ref())?;
    let set = matching(set, crate::operands::lower_card_filter(&filter)?);
    let maximum = super::look::count(count)?;
    let minimum = if *up_to == Some(true) { 0 } else { maximum };
    let var = cx.vars.bind().hold();
    Ok(Some(Instruction::Kernel {
        node: moving::choice(
            var,
            kir::ChoiceBy::decision(PlayerExpr::you(cx.context)),
            kir::ChoiceDomain::Objects {
                set,
                minimum: kir::Amount::fixed(i64::from(minimum)),
                maximum: kir::Amount::fixed(i64::from(maximum)),
                together: None,
            },
            |what| kir::Node::Do(Verb::Move { what, to }),
        ),
        source_block: cx.source_block,
    }))
}

/// The cards of an earlier step that match `filter`; the cards exiled with
/// the source already carry theirs.
pub(super) fn matching(set: SetExpr, filter: kir::Pred) -> SetExpr {
    match set {
        SetExpr::Past {
            of: of @ kir::Past::Step { .. },
            reached,
            ..
        } => SetExpr::Past {
            of,
            reached,
            filter,
        },
        linked => linked,
    }
}

/// CR 400.7e, 603.2c, 608.2d: "put one of them onto the battlefield", of the
/// cards the members of a "one or more" event became.
fn event_pick(
    cx: &mut StepCx<'_>,
    movement: &ast::EffectMoveZone,
    pick: &ast::ObjectRefFromPool,
) -> Result<Option<Instruction>, Failure> {
    let Some(set) = super::named::live(cx, &pick.pool)?.filter(SetExpr::event_cards) else {
        return Ok(None);
    };
    if pick.random.is_some() || pick.group_constraints.is_some() || movement.who.is_some() {
        return Err(reject("selection"));
    }
    let you = PlayerExpr::you(cx.context);
    let mut plain = movement.clone();
    let owner = plain
        .controller
        .take_if(|by| matches!(by, ast::EffectMoveZoneController::Owner));
    let to = printed_destination(cx, &plain, &you.clone(), you.clone(), None)?;
    let up_to = pick.up_to.is_some();
    let domain = super::choose_object::selected(set, Some((&pick.count, up_to)), None)?;
    let var = cx.vars.bind().hold();
    let chooser = kir::ChoiceBy::decision(you);
    Ok(Some(Instruction::Kernel {
        node: moving::choice(var, chooser, domain, |what| match owner {
            Some(_) => super::move_zone::owner_return(cx, what, to),
            None => kir::Node::Do(Verb::Move { what, to }),
        }),
        source_block: cx.source_block,
    }))
}

/// [`earlier_cards`] for a zone move: onto the battlefield under your
/// control (CR 110.2a), or into your hand.
pub(super) fn earlier_move(
    cx: &mut StepCx<'_>,
    movement: &ast::EffectMoveZone,
) -> Result<Option<Instruction>, Failure> {
    if let ast::ObjectRef::FromPool(pick) = movement.what.as_ref() {
        return event_pick(cx, movement, pick);
    }
    earlier_cards(cx, &movement.what, |cx, owner| {
        let yours = owner.is_some_and(PlayerExpr::is_you);
        let ast::EffectMoveZone {
            optional: _,
            decided_by: None,
            starting_with: None,
            for_each: None,
            for_each_beyond: None,
            for_each_vote: None,
            duration: None,
            from: None,
            order: None,
            who: None,
            entry: _,
            to,
            ..
        } = movement
        else {
            return Err(step("move-zone", "milled_modifier"));
        };
        // CR 400.3: "into its owner's graveyard".
        if !yours && matches!(to.zone, ast::Zone::Graveyard) {
            return super::move_zone::owners_place(to, None);
        }
        let hand = matches!(to.zone, ast::Zone::Hand);
        if hand && !yours {
            return Err(step("move-zone", "milled_player"));
        }
        if !hand && to.zone != ast::Zone::Battlefield {
            return Err(step("move-zone", "milled_destination"));
        }
        let you = PlayerExpr::you(cx.context);
        printed_destination(cx, movement, &you.clone(), you, None)
    })
}
