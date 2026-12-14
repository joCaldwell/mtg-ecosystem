//! A choice among the cards an earlier inspection of the block showed of
//! the controller's own library prefix (CR 608.2c-d, 701.20a, 701.20e):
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
//! Bounds (CR 608.2d): "N" is N..N, "up to N" 0..N, and a printed "may",
//! which the control peel leaves on the selecting step
//! (`compose::inspection::prefix_choice`), lowers the minimum to 0. A
//! revealed selection shows the chosen cards to every player while the
//! steps that read them resolve (CR 701.20a).
//!
//! "The rest" is the inspection's cards less the block's one choice among
//! them, read as the step that moves them resolves, so a chosen card that
//! could not move is not among them.
//!
//! The pool is the controller's own library: CR 401.4 makes its owner the
//! one who orders the cards put back, and that owner is then the looker.
//! Another player's library rejects as `verb:look-at:library_owner`. Any
//! other count, constraint or rider rejects under `verb:look-at:<detail>`.
//!
//! Pinned Comprehensive Rules 2026-11-06:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
use ast::ObjectFilterZoneChangeHistoryFromZoneRefPosition as Position;

fn reject(detail: &str) -> Failure {
    step("look-at", detail)
}

/// A choice among an inspection's cards, before its chooser is bound.
struct Selection {
    pool: u32,
    filter: kir::Pred,
    minimum: u32,
    maximum: u32,
}

/// The pool printed at `pool`, when it is a library-prefix inspection of
/// the block: its variable. Another player's library rejects (CR 401.4).
fn prefix_pool(pool: &ast::ObjectRef) -> Result<Option<u32>, Failure> {
    let Some((var, owner)) = crate::references::inspection(pool) else {
        return Ok(None);
    };
    if !crate::references::is_prefix(var) {
        return Ok(None);
    }
    if !owner.is_you() {
        return Err(reject("library_owner"));
    }
    Ok(Some(var))
}

/// The selection `what` makes among a library-prefix inspection's cards,
/// or `None` when it selects from no such inspection. `optional` is a
/// printed "may" the control peel left on the step.
fn selection(what: &ast::ObjectRef, optional: bool) -> Result<Option<Selection>, Failure> {
    let (pool, filter, amount, up_to) = match what {
        ast::ObjectRef::Filter(selected) => {
            // The account records "them" by its printed node, so the pool
            // is read before the filter is copied without it.
            let Some(pool) = selected.filter.from_among.as_deref() else {
                return Ok(None);
            };
            let Some(pool) = prefix_pool(pool)? else {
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
            let mut filter = (**filter).clone();
            filter.from_among = None;
            (
                pool,
                crate::operands::lower_card_filter(&filter)?,
                count,
                *up_to == Some(true),
            )
        }
        ast::ObjectRef::FromPool(selected) => {
            let Some(pool) = prefix_pool(&selected.pool)? else {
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
    let maximum = super::look::count(amount)?;
    Ok(Some(Selection {
        pool,
        filter,
        minimum: if up_to || optional { 0 } else { maximum },
        maximum,
    }))
}

/// The choice of `selection` with an empty body, bound to `var`.
fn choose(cx: &StepCx<'_>, var: u32, selection: Selection) -> Instruction {
    crate::references::chose_from_prefix(selection.pool, var);
    Instruction::Kernel {
        node: kir::Node::Choose {
            var,
            chooser: kir::ChoiceBy::decision(PlayerExpr::you(cx.context)),
            domain: kir::ChoiceDomain::Objects {
                set: SetExpr::Revealed {
                    var: selection.pool,
                    filter: selection.filter,
                    except: None,
                },
                minimum: kir::Amount::fixed(i64::from(selection.minimum)),
                maximum: kir::Amount::fixed(i64::from(selection.maximum)),
            },
            body: Box::new(kir::Node::Seq(vec![])),
        },
        source_block: cx.source_block,
    }
}

fn revealed(var: u32) -> SetExpr {
    SetExpr::Revealed {
        var,
        filter: kir::Pred::default(),
        except: None,
    }
}

/// CR 608.2c-d, 701.20a, 701.20e: lower `step` when it selects among a
/// library-prefix inspection's cards, or a simultaneous group with such a
/// member, to its instructions; `None` for any other step.
pub(super) fn lower(
    cx: &mut StepCx<'_>,
    s: &ast::Effect,
) -> Result<Option<Vec<Instruction>>, Failure> {
    match s {
        ast::Effect::MoveZone(movement) => {
            let Some(selection) = selection(&movement.what, movement.optional.is_some())? else {
                return Ok(None);
            };
            reads_only(
                s,
                &["what", "to", "optional", "order", "tapped", "controller"],
            )?;
            let to = destination(cx, movement)?;
            let chosen = cx.vars.bind().hold();
            crate::references::selected(&movement.what, chosen, PlayerExpr::you(cx.context));
            Ok(Some(vec![
                choose(cx, chosen, selection),
                cx.act(Verb::Move {
                    what: revealed(chosen),
                    to,
                }),
            ]))
        }
        // CR 701.20a: the chosen cards are shown to every player while the
        // steps that read them resolve.
        ast::Effect::Reveal(shown) => {
            let Some(selection) = selection(&shown.what, shown.optional.is_some())? else {
                return Ok(None);
            };
            reads_only(s, &["who", "what", "optional"])?;
            if !matches!(shown.who.as_ref(), ast::PlayerRef::You(_)) {
                return Err(step("reveal", "revealer"));
            }
            let chosen = cx.vars.bind().hold();
            crate::references::inspected(s, chosen, PlayerExpr::you(cx.context), false);
            crate::references::selected(&shown.what, chosen, PlayerExpr::you(cx.context));
            let public = cx.vars.bind().hold();
            Ok(Some(vec![
                choose(cx, chosen, selection),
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
        ast::Effect::Simultaneous(group) => {
            let ast::EffectSimultaneous {
                optional: None,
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
            let selects = |member: &ast::Effect| match member {
                ast::Effect::MoveZone(movement) => {
                    selection(&movement.what, false).map(|selection| selection.is_some())
                }
                _ => Ok(false),
            };
            if !steps
                .iter()
                .map(selects)
                .collect::<Result<Vec<_>, _>>()?
                .contains(&true)
            {
                return Ok(None);
            }
            let mut instructions = vec![];
            for member in steps {
                match lower(cx, member)? {
                    Some(lowered) => instructions.extend(lowered),
                    None => instructions.push(lower_step(cx, member)?),
                }
            }
            Ok(Some(instructions))
        }
        _ => Ok(None),
    }
}

/// Where a selecting move puts the chosen cards: onto the battlefield
/// under your control (CR 110.2a), or one of your own zones.
fn destination(cx: &StepCx<'_>, movement: &ast::EffectMoveZone) -> Result<Destination, Failure> {
    let ast::EffectMoveZone {
        tapped,
        controller,
        order,
        who: None,
        to,
        ..
    } = movement
    else {
        return Err(step("move-zone", "mover"));
    };
    if library::zone_is(to, ast::Zone::Battlefield, None, None) {
        if order.is_some()
            || *tapped == Some(false)
            || matches!(controller, Some(ast::EffectMoveZoneController::Owner))
        {
            return Err(step("move-zone", "battlefield_entry_modifier"));
        }
        return Ok(Destination::Battlefield {
            face_down: false,
            controller: PlayerExpr::you(cx.context),
            tapped: *tapped == Some(true),
            counters: vec![],
            attacking: None,
        });
    }
    if tapped.is_some() {
        return Err(step("move-zone", "entry_modifier"));
    }
    if controller.is_some() {
        return Err(step("move-zone", "mover"));
    }
    inspected_destination(to, *order, &PlayerExpr::you(cx.context), true)
}

/// CR 400.3, 401.4, 701.20a: where inspected cards go, printed "your" when
/// you inspected your own cards and "their" when you inspected another
/// player's: their owner's hand or graveyard, or, for cards of your own
/// library (`library`), either end of it. With no printed order the owner
/// still orders cards put on top or bottom together (CR 401.4).
pub(super) fn inspected_destination(
    to: &ast::ZoneRef,
    order: Option<ast::EffectMoveZoneOrder>,
    owner: &PlayerExpr,
    library: bool,
) -> Result<Destination, Failure> {
    use ast::EffectMoveZoneOrder as Order;
    let ast::ZoneRef {
        zone,
        position,
        depth: None,
        owner: Some(printed),
    } = to
    else {
        return Err(operand("destination", "inspected_zone"));
    };
    if !match printed.as_ref() {
        Owner::Your => owner.is_you(),
        Owner::Their => !owner.is_you(),
        _ => false,
    } {
        return Err(operand("destination", "inspected_owner"));
    }
    match (zone, position, order) {
        (ast::Zone::Hand, None, None) => Ok(Destination::OwnerHand),
        (ast::Zone::Graveyard, None, None) => Ok(Destination::OwnerGraveyard),
        (ast::Zone::Library, Some(_), _) if !owner.is_you() => Err(reject("library_owner")),
        (ast::Zone::Library, Some(Position::Top), None | Some(Order::Any)) if library => {
            Ok(Destination::OwnerLibraryTop)
        }
        (ast::Zone::Library, Some(Position::Bottom), None | Some(Order::Any)) if library => {
            Ok(Destination::OwnerLibraryBottom)
        }
        (ast::Zone::Library, Some(Position::Bottom), Some(Order::Random)) if library => {
            Ok(Destination::OwnerLibraryBottomRandom)
        }
        _ => Err(operand("destination", "inspected_zone")),
    }
}

/// CR 608.2c: "the rest", the cards of a library-prefix inspection the
/// block's one choice among them did not choose, and their owner, you.
/// `None` when the account did not resolve `what` to the rest of such a
/// choice.
pub(super) fn rest(
    cx: &StepCx<'_>,
    what: &ast::ObjectRef,
) -> Result<Option<(SetExpr, PlayerExpr)>, Failure> {
    let Some(choices) = crate::references::remainder(what) else {
        return Ok(None);
    };
    match choices.as_slice() {
        [] => Ok(None),
        [(pool, chosen)] => Ok(Some((
            SetExpr::Revealed {
                var: *pool,
                filter: kir::Pred::default(),
                except: Some(*chosen),
            },
            PlayerExpr::you(cx.context),
        ))),
        _ => Err(reject("remainder_choice")),
    }
}

/// CR 701.17c, 400.7, 608.2c-d: "put a [filter] card from among the milled
/// cards into your hand" chooses among the cards your earlier mill moved,
/// each still in the public zone it reached, and moves the choice.
pub(super) fn milled(
    cx: &mut StepCx<'_>,
    movement: &ast::EffectMoveZone,
) -> Result<Option<Instruction>, Failure> {
    let ast::ObjectRef::Filter(selected) = movement.what.as_ref() else {
        return Ok(None);
    };
    let Some(ast::ObjectRef::Related(related)) = selected.filter.from_among.as_deref() else {
        return Ok(None);
    };
    if !matches!(related.relation.as_ref(), ast::ObjectRelation::EventResult(event)
        if event.event == ast::ObjectRelationEventResultEvent::Mill
            && event.period.is_none() && event.who.is_none())
    {
        return Ok(None);
    }
    let ast::EffectMoveZone {
        // CR 608.2d: move_zone or the peeled sentence folds a printed "may".
        optional: _,
        decided_by: None,
        starting_with: None,
        for_each: None,
        for_each_beyond: None,
        for_each_vote: None,
        duration: None,
        to,
        from: None,
        tapped: None,
        controller: None,
        order: None,
        who: None,
        entry: None,
        ..
    } = movement
    else {
        return Err(step("move-zone", "milled_modifier"));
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
    let you = PlayerExpr::you(cx.context);
    let to = inspected_destination(to, None, &you, false)?;
    if to != Destination::OwnerHand {
        return Err(step("move-zone", "milled_destination"));
    }
    let mut filter = (**filter).clone();
    filter.from_among = None;
    let mut pred = crate::operands::lower_card_filter(&filter)?;
    pred.0
        .extend(crate::operands::lower_card_filter(&related.filter)?.0);
    let maximum = super::look::count(count)?;
    let minimum = if *up_to == Some(true) { 0 } else { maximum };
    super::card_result::milled(cx)?;
    let var = cx.vars.bind().hold();
    Ok(Some(Instruction::Kernel {
        node: kir::Node::Choose {
            var,
            chooser: kir::ChoiceBy::decision(you),
            domain: kir::ChoiceDomain::Objects {
                set: SetExpr::LiveResult {
                    step: 0,
                    zone: kir::ResultZone::MillDestination,
                    filter: pred,
                },
                minimum: kir::Amount::fixed(i64::from(minimum)),
                maximum: kir::Amount::fixed(i64::from(maximum)),
            },
            body: Box::new(kir::Node::Do(Verb::Move {
                what: SetExpr::Pool {
                    pool: Ref::BoundVar { id: var },
                },
                to,
            })),
        },
        source_block: cx.source_block,
    }))
}
