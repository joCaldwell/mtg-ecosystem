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
//! (`compose::inspection::prefix_choice`), lowers the minimum to 0. A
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
use crate::references::PrefixPick;
use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;

fn reject(detail: &str) -> Failure {
    step("look-at", detail)
}

/// A choice among an inspection's cards, before its chooser is bound.
struct Selection {
    pool: u32,
    filter: kir::Pred,
    minimum: u32,
    maximum: u32,
    /// The earlier choice whose cards this one cannot offer.
    except: Option<u32>,
}

/// CR 608.2c-d: the one choice a later read of the inspection `pool` must
/// leave out, given the `picks` before it: the pick that can still be in
/// the library, else the last one.
fn except(pool: u32, picks: &[PrefixPick]) -> Result<Option<u32>, Failure> {
    let picks: Vec<_> = picks.iter().filter(|pick| pick.pool == pool).collect();
    let staying: Vec<_> = picks.iter().filter(|pick| pick.stays).collect();
    match staying.as_slice() {
        [] => Ok(picks.last().and_then(|pick| pick.chosen)),
        [pick] if pick.chosen.is_some() => Ok(pick.chosen),
        _ => Err(reject("remainder_choice")),
    }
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

/// The pool printed at `pool`, when it is a library-prefix inspection of
/// the block: its variable.
fn prefix_pool(pool: &ast::ObjectRef) -> Option<u32> {
    let (var, _) = crate::references::inspection(pool)?;
    crate::references::is_prefix(var).then_some(var)
}

/// Whose cards the inspection `pool` shows, and who acts on them: the player
/// who looked, or you for revealed cards.
fn players(cx: &StepCx<'_>, pool: u32) -> Result<(PlayerExpr, PlayerExpr), Failure> {
    let owner = crate::references::inspected_owner(pool).ok_or_else(|| reject("library_owner"))?;
    let actor = crate::references::looker(pool).unwrap_or_else(|| PlayerExpr::you(cx.context));
    Ok((owner, actor))
}

/// Whether the printed mover, if any, is the `actor`.
fn moved_by(
    cx: &mut StepCx<'_>,
    who: Option<&ast::PlayerRef>,
    actor: &PlayerExpr,
) -> Result<bool, Failure> {
    Ok(match who {
        None => true,
        Some(ast::PlayerRef::You(_)) => actor.is_you(),
        Some(who) => pilot_player(cx, who)? == *actor,
    })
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

/// CR 608.2c, 608.2g: the inspected cards `among` names, in a library or a
/// hand, for a cast among them: `None` when it names no inspection. A cast
/// card leaves the pool for the stack, so "the rest" of a library's cards
/// is the pool itself.
pub(super) fn cast_pool(among: &ast::ObjectRef) -> Result<Option<SetExpr>, Failure> {
    let Some((var, _)) = crate::references::inspection(among) else {
        return Ok(None);
    };
    let except = except(var, &crate::references::prefix_picks())?;
    if crate::references::is_prefix(var) {
        crate::references::picked_from_prefix(PrefixPick {
            pool: var,
            chosen: None,
            stays: false,
            placed: false,
        });
    }
    Ok(Some(SetExpr::shown(var, kir::Pred::default()).without(
        except.map(|var| SetExpr::shown(var, Pred::default())),
    )))
}

/// The selection `what` makes among a library-prefix inspection's cards,
/// or `None` when it selects from no such inspection. `optional` is a
/// printed "may" the control peel left on the step.
fn selection(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    optional: bool,
) -> Result<Option<Selection>, Failure> {
    let (pool, filter, amount, up_to) = match what {
        ast::ObjectRef::Filter(selected) => {
            // The account records "them" by its printed node, so the pool
            // is read before the filter is copied without it.
            let Some(pool) = selected.filter.from_among.as_deref() else {
                return Ok(None);
            };
            let Some(pool) = prefix_pool(pool) else {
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
            let plain = crate::references::copied(&**filter, plain);
            (
                pool,
                picked_filter(cx, &plain)?,
                count,
                *up_to == Some(true),
            )
        }
        ast::ObjectRef::FromPool(selected) => {
            let Some(pool) = prefix_pool(&selected.pool) else {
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
        crate::references::prefix_count(pool).ok_or_else(|| reject("any_number_computed_count"))?
    } else {
        super::look::count(amount)?
    };
    Ok(Some(Selection {
        pool,
        filter,
        minimum: if any || up_to || optional { 0 } else { maximum },
        maximum,
        except: except(pool, &crate::references::prefix_picks())?,
    }))
}

/// CR 608.2c, 701.20a: "all [X] cards revealed this way", the matching
/// cards of a library-prefix inspection and its variable. `None` for any
/// other object: the account names an "all" by a step only as this.
fn revealed_group(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
) -> Result<Option<(u32, kir::Pred)>, Failure> {
    let ast::ObjectRef::All(all) = what else {
        return Ok(None);
    };
    // "All [X] cards from among them" names the pool in its filter.
    let named = all.filter.from_among.as_deref().unwrap_or(what);
    let Some(pool) = prefix_pool(named) else {
        return Ok(None);
    };
    let mut filter = (*all.filter).clone();
    if filter.from_among.take().is_none() {
        filter.relation = None;
    }
    let filter = crate::references::copied(&*all.filter, filter);
    Ok(Some((pool, picked_filter(cx, &filter)?)))
}

/// CR 107.1c, 608.2c-d: "a creature card and/or a land card from among
/// them": the filter of each slot, which a different card fills or none
/// does. `None` for any other object.
fn slots(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
) -> Result<Option<(u32, Vec<kir::Pred>)>, Failure> {
    let ast::ObjectRef::CardExtractionGroup(group) = what else {
        return Ok(None);
    };
    let Some(ast::ObjectRefCardExtractionGroupSource::Pool(source)) = group.source.as_deref()
    else {
        return Ok(None);
    };
    let Some(pool) = prefix_pool(&source.pool) else {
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

/// The pick among `pool` whose cards go `to` a destination, or, with none,
/// where a later step puts them.
fn pick(pool: u32, chosen: Option<u32>, to: Option<&Destination>) -> PrefixPick {
    PrefixPick {
        pool,
        chosen,
        stays: !to.is_some_and(leaves_library),
        placed: to
            .is_none_or(|to| !leaves_library(to) && !matches!(to, Destination::Battlefield { .. })),
    }
}

/// The choice of `selection` with an empty body, bound to `var`, whose
/// cards the pick puts `to` a destination, or leaves to a later step.
fn choose(
    cx: &StepCx<'_>,
    var: u32,
    selection: Selection,
    to: Option<&Destination>,
) -> Instruction {
    crate::references::picked_from_prefix(pick(selection.pool, Some(var), to));
    let looker = crate::references::looker(selection.pool);
    if let Some(looker) = &looker {
        crate::references::looked_by(var, looker.clone());
    }
    Instruction::Kernel {
        node: kir::Node::Choose {
            var,
            chooser: kir::ChoiceBy::decision(looker.unwrap_or_else(|| PlayerExpr::you(cx.context))),
            domain: kir::ChoiceDomain::Objects {
                set: SetExpr::shown(selection.pool, selection.filter).without(
                    selection
                        .except
                        .map(|var| SetExpr::shown(var, Pred::default())),
                ),
                minimum: kir::Amount::fixed(i64::from(selection.minimum)),
                maximum: kir::Amount::fixed(i64::from(selection.maximum)),
                together: None,
            },
            body: Box::new(kir::Node::Seq(vec![])),
            keep: None,
        },
        source_block: cx.source_block,
    }
}

fn revealed(var: u32) -> SetExpr {
    SetExpr::shown(var, kir::Pred::default())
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
            if let Some((pool, filter)) = revealed_group(cx, &movement.what)? {
                let reads = [
                    "what",
                    "to",
                    "order",
                    "tapped",
                    "controller",
                    "entry",
                    "who",
                ];
                reads_only(s, &reads)?;
                let to = destination(cx, movement, pool)?;
                let left = except(pool, &crate::references::prefix_picks())?;
                // A card that may stay behind is not one of the rest, so
                // they are chosen, every one of them.
                if !leaves_library(&to)
                    && let Some(all) = crate::references::prefix_count(pool)
                {
                    let chosen = cx.vars.bind().hold();
                    let every = Selection {
                        pool,
                        filter,
                        minimum: all,
                        maximum: all,
                        except: left,
                    };
                    return Ok(Some(vec![
                        choose(cx, chosen, every, Some(&to)),
                        cx.act(Verb::Move {
                            what: revealed(chosen),
                            to,
                        }),
                    ]));
                }
                crate::references::picked_from_prefix(pick(pool, None, Some(&to)));
                return Ok(Some(vec![
                    cx.act(Verb::Move {
                        what: SetExpr::shown(pool, filter)
                            .without(left.map(|var| SetExpr::shown(var, Pred::default()))),
                        to,
                    }),
                ]));
            }
            if movement.optional.is_some()
                && let Some((pool, slots)) = slots(cx, &movement.what)?
            {
                reads_only(s, &["what", "to", "optional", "entry"])?;
                let to = destination(cx, movement, pool)?;
                // Each pick leaves out only the one before it.
                if !leaves_library(&to) {
                    return Err(reject("selection"));
                }
                let mut instructions = vec![];
                for filter in slots {
                    let chosen = cx.vars.bind().hold();
                    let selection = Selection {
                        pool,
                        filter,
                        minimum: 0,
                        maximum: 1,
                        except: except(pool, &crate::references::prefix_picks())?,
                    };
                    instructions.push(choose(cx, chosen, selection, Some(&to)));
                    instructions.push(cx.act(Verb::Move {
                        what: revealed(chosen),
                        to: to.clone(),
                    }));
                }
                return Ok(Some(instructions));
            }
            let Some(selection) = selection(cx, &movement.what, movement.optional.is_some())?
            else {
                return Ok(None);
            };
            reads_only(
                s,
                &[
                    "what",
                    "to",
                    "optional",
                    "order",
                    "tapped",
                    "controller",
                    "entry",
                    "who",
                ],
            )?;
            let to = destination(cx, movement, selection.pool)?;
            let (owner, _) = players(cx, selection.pool)?;
            let chosen = cx.vars.bind().hold();
            crate::references::selected(&movement.what, chosen, owner);
            Ok(Some(vec![
                choose(cx, chosen, selection, Some(&to)),
                cx.act(Verb::Move {
                    what: revealed(chosen),
                    to,
                }),
            ]))
        }
        // CR 406.3: "exile one of them" exiles the chosen cards face up
        // unless it says face down.
        ast::Effect::Exile(exile) => {
            if let Some(rest) = rest(&exile.what)? {
                reads_only(s, &["what", "who"])?;
                let (_, actor) = players(cx, rest.pool)?;
                if !moved_by(cx, exile.who.as_deref(), &actor)? {
                    return Err(step("exile", "mover"));
                }
                return Ok(Some(vec![cx.act(Verb::Move {
                    what: rest.set,
                    to: Destination::exile(),
                })]));
            }
            let face_down = exile.face_down.is_some();
            let Some(selection) = selection(cx, &exile.what, exile.optional.is_some())? else {
                return Ok(None);
            };
            reads_only(s, &["what", "optional", "faceDown"])?;
            let to = if face_down {
                super::exile::face_down_exile()
            } else {
                Destination::exile()
            };
            let (owner, _) = players(cx, selection.pool)?;
            let chosen = cx.vars.bind().hold();
            crate::references::selected(&exile.what, chosen, owner);
            // CR 608.2c: "that card" is the one this move exiled.
            crate::references::lowered(s, at + 1);
            Ok(Some(vec![
                choose(cx, chosen, selection, Some(&to)),
                cx.act(Verb::Move {
                    what: revealed(chosen),
                    to,
                }),
            ]))
        }
        // CR 701.20a: the chosen cards are shown to every player while the
        // steps that read them resolve.
        ast::Effect::Reveal(shown) => {
            let Some(selection) = selection(cx, &shown.what, shown.optional.is_some())? else {
                return Ok(None);
            };
            reads_only(s, &["who", "what", "optional"])?;
            if !matches!(shown.who.as_ref(), ast::PlayerRef::You(_)) {
                return Err(step("reveal", "revealer"));
            }
            let (owner, _) = players(cx, selection.pool)?;
            let chosen = cx.vars.bind().hold();
            crate::references::inspected(s, chosen, owner.clone(), false);
            crate::references::selected(&shown.what, chosen, owner);
            let public = cx.vars.bind().hold();
            Ok(Some(vec![
                // CR 701.20b: revealing a card leaves it where it is.
                choose(cx, chosen, selection, None),
                Instruction::Kernel {
                    node: kir::Node::Inspect {
                        var: public,
                        viewer: PlayerExpr::you(cx.context),
                        source: kir::InspectSource::Objects {
                            set: revealed(chosen),
                        },
                        visibility: kir::InspectVisibility::Public,
                        body: Box::new(kir::Node::Seq(vec![])),
                    },
                    source_block: cx.source_block,
                },
            ]))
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
            for member in steps {
                picks.push(match member {
                    ast::Effect::MoveZone(movement) => picked(cx, &movement.what)?,
                    ast::Effect::Exile(exile) => picked(cx, &exile.what)?,
                    _ => None,
                });
            }
            if picks.iter().all(Option::is_none)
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
    if revealed_group(cx, what)?.is_some() {
        return Ok(Some(Picked::Exactly));
    }
    Ok(
        selection(cx, what, false)?.map(|selection| match selection.minimum {
            0 => Picked::UpTo,
            _ => Picked::Exactly,
        }),
    )
}

/// Where a selecting move puts cards of the inspection `pool`: onto the
/// battlefield under the mover's control (CR 110.2a), or one of their
/// owner's zones.
pub(super) fn destination(
    cx: &mut StepCx<'_>,
    movement: &ast::EffectMoveZone,
    pool: u32,
) -> Result<Destination, Failure> {
    let (owner, actor) = players(cx, pool)?;
    if !moved_by(cx, movement.who.as_deref(), &actor)? {
        return Err(step("move-zone", "mover"));
    }
    let looker = crate::references::looker(pool);
    printed_destination(cx, movement, &owner, actor, looker.as_ref())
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
        return moving::arrival(cx, actor, *tapped == Some(true), movement.entry.as_deref());
    }
    if tapped.is_some() {
        return Err(step("move-zone", "entry_modifier"));
    }
    if controller.is_some() {
        return Err(step("move-zone", "mover"));
    }
    inspected_destination(to, *order, owner, looker, true)
}

/// CR 400.3, 401.4, 701.20a: where inspected cards of `owner` go: their
/// hand, graveyard or library. A card can only go to its owner's zone, so a
/// named player there is that owner. The `looker` orders the cards they put
/// into another player's library; revealed ones are ordered by their owner.
pub(super) fn inspected_destination(
    to: &ast::ZoneRef,
    order: Option<ast::EffectMoveZoneOrder>,
    owner: &PlayerExpr,
    looker: Option<&PlayerExpr>,
    library: bool,
) -> Result<Destination, Failure> {
    use kir::LibraryPlace as Place;
    let own = owner.is_you();
    let rejected = |detail| Err(operand("destination", detail));
    if !match to.owner.as_deref() {
        Some(Owner::Your) => own,
        Some(Owner::Their | Owner::ThatPlayer | Owner::PlayerRef(_)) => !own,
        _ => false,
    } {
        return rejected("inspected_owner");
    }
    let foreign = looker.filter(|looker| *looker != owner);
    match moving::place(to, order, |_| true) {
        Some(to @ (Destination::OwnerHand | Destination::OwnerGraveyard)) => Ok(to),
        Some(to) if library && to == Destination::bottom_at_random() => Ok(to),
        Some(
            to @ Destination::Library {
                at: Place::Top | Place::Bottom,
                ..
            },
        ) => match foreign {
            Some(looker) => Ok(to.ordered_by(looker.clone())),
            // CR 401.4: "in any order" tells you to order revealed cards
            // that belong to another player.
            None if looker.is_none() && !own && order.is_some() => Err(reject("library_owner")),
            None => Ok(to),
        },
        // CR 402.3: a card you saw in a hand goes to its owner's library.
        Some(to @ Destination::Library { .. }) if !library => Ok(match foreign {
            Some(looker) => to.ordered_by(looker.clone()),
            None => to,
        }),
        _ => rejected("inspected_zone"),
    }
}

/// "The rest" of an inspection's cards.
pub(super) struct Rest {
    pub(super) pool: u32,
    pub(super) set: SetExpr,
    pub(super) owner: PlayerExpr,
}

/// CR 608.2c: "the rest", the cards of a library-prefix inspection the
/// block's picks and casts among them left, and their owner. `None` when
/// the account did not resolve `what` to the rest of such picks.
pub(super) fn rest(what: &ast::ObjectRef) -> Result<Option<Rest>, Failure> {
    let Some(picks) = crate::references::remainder(what) else {
        return Ok(None);
    };
    let Some(pool) = picks.first().map(|pick| pick.pool) else {
        return Ok(None);
    };
    if picks.iter().any(|pick| pick.pool != pool) {
        return Err(reject("remainder_choice"));
    }
    let owner =
        crate::references::inspected_owner(pool).ok_or_else(|| reject("remainder_choice"))?;
    Ok(Some(Rest {
        pool,
        set: SetExpr::shown(pool, kir::Pred::default())
            .without(except(pool, &picks)?.map(|var| SetExpr::shown(var, Pred::default()))),
        owner,
    }))
}

/// CR 701.24a, 701.24d: "shuffle the rest into your library". The rest never
/// left the top of your library, so shuffling it is the whole step, even with
/// no cards inspected. `None` when `what` is not the rest of such picks. A
/// pick that can have a place at an end of the library would lose it.
pub(super) fn shuffle_rest(
    cx: &StepCx<'_>,
    what: &ast::ObjectRef,
) -> Result<Option<Instruction>, Failure> {
    let Some(Rest { owner, .. }) = rest(what)? else {
        return Ok(None);
    };
    if crate::references::prefix_picks()
        .iter()
        .any(|pick| pick.placed)
    {
        return Err(reject("remainder_shuffle"));
    }
    Ok(Some(cx.act(Verb::Shuffle {
        player: owner,
        except: None,
    })))
}

/// CR 400.7j, 608.2c-d, 701.17c: "put a [filter] card from among them into
/// your hand" chooses among the cards an earlier step put in a public zone,
/// each still there, and moves the choice where `to` says, given whether the
/// cards are all yours. `None` when `what` picks from no such step.
pub(super) fn earlier_cards(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    to: impl FnOnce(&mut StepCx<'_>, bool) -> Result<Destination, Failure>,
) -> Result<Option<Instruction>, Failure> {
    let ast::ObjectRef::Filter(selected) = what else {
        return Ok(None);
    };
    let Some((set, filter, yours)) = super::card_result::public_cards(cx, &selected.filter)? else {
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
    let to = to(cx, yours)?;
    let set = matching(set, crate::operands::lower_card_filter(&filter)?);
    let maximum = super::look::count(count)?;
    let minimum = if *up_to == Some(true) { 0 } else { maximum };
    let var = cx.vars.bind().hold();
    Ok(Some(Instruction::Kernel {
        node: kir::Node::Choose {
            var,
            chooser: kir::ChoiceBy::decision(PlayerExpr::you(cx.context)),
            domain: kir::ChoiceDomain::Objects {
                set,
                minimum: kir::Amount::fixed(i64::from(minimum)),
                maximum: kir::Amount::fixed(i64::from(maximum)),
                together: None,
            },
            body: Box::new(kir::Node::Do(Verb::Move {
                what: SetExpr::Pool {
                    pool: Ref::BoundVar { id: var },
                },
                to,
            })),
            keep: None,
        },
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
    let what = SetExpr::Pool {
        pool: Ref::BoundVar { id: var },
    };
    let body = match owner {
        Some(_) => super::move_zone::owner_return(cx, what, to),
        None => kir::Node::Do(Verb::Move { what, to }),
    };
    Ok(Some(Instruction::Kernel {
        node: kir::Node::Choose {
            var,
            chooser: kir::ChoiceBy::decision(you),
            domain,
            body: Box::new(body),
            keep: None,
        },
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
    earlier_cards(cx, &movement.what, |cx, yours| {
        let ast::EffectMoveZone {
            // CR 608.2d: move_zone or the peeled sentence folds a printed "may".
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
