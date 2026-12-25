use super::*;

/// CR 115.10a, 608.2d: only printed targets announce slots. A set
/// selected during resolution acts as a single operand of the verb.
pub(super) fn printed_set(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    requirement: TargetRequirement,
) -> Result<SetExpr, Failure> {
    match what {
        ast::ObjectRef::Filter(selection) => Ok(SetExpr::Pool {
            pool: choose_permanents(cx, selection, PlayerExpr::you(cx.context), false)?,
        }),
        _ => {
            let slot = printed_group(cx, what, requirement)?;
            Ok(announced_set(cx, slot))
        }
    }
}

/// The targets of `slot`, as the set an action is done to at once.
pub(super) fn announced_set(cx: &StepCx<'_>, slot: u32) -> SetExpr {
    if cx.program.targets[slot as usize].number.is_several() {
        SetExpr::group(slot)
    } else {
        SetExpr::target(slot)
    }
}

/// The number of targets `what` announces. A repeated mention of an
/// occurrence names the number it announced.
pub(super) fn target_number(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
) -> Result<TargetNumber, Failure> {
    let Some((count, up_to, _)) = target_group::printed_count(what) else {
        return Ok(TargetNumber::default());
    };
    let x = match count {
        ast::Amount::X(_) => cx.bound_x()?,
        ast::Amount::ThatMuch(_) => Some(cx.number(count)?),
        _ => None,
    };
    crate::operands::target_number(count, up_to, x)
}

/// [`target_number`] of an operand that holds one target.
fn one_target(cx: &mut StepCx<'_>, what: &ast::ObjectRef) -> Result<TargetNumber, Failure> {
    let number = target_number(cx, what)?;
    if number.is_several() {
        let field = if number.is_optional() {
            "up_to"
        } else {
            "count"
        };
        return Err(operand("target", field));
    }
    Ok(number)
}

/// CR 601.2c, 608.2b: one printed target, with the player its filter's
/// "that player" or "defending player" resolved to.
pub(super) fn printed_target(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    requirement: TargetRequirement,
) -> Result<u32, Failure> {
    one_target(cx, what)?;
    printed_group(cx, what, requirement)
}

/// [`printed_target`] of any number.
fn printed_group(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    requirement: TargetRequirement,
) -> Result<u32, Failure> {
    let (printed, _) = crate::operands::target_occurrence(what)?;
    let number = target_number(cx, what)?;
    let controller = printed_controller(cx, printed, None)?;
    let controller = controller.map(|player| picked(cx, player));
    let reads = TargetReads {
        number,
        ..target_reads(cx, printed, controller.as_ref())
    };
    bind_printed_target(cx.program, cx.slots, what, requirement, &reads)
}

/// CR 601.2c: "that player" in a per-player pick is the pick's player.
fn picked(cx: &StepCx<'_>, player: PlayerExpr) -> PlayerExpr {
    match player {
        PlayerExpr::Is {
            who: Ref::BoundVar { id },
        } if cx.pick_player == Some(id) => PlayerExpr::Is {
            who: Ref::PickPlayer,
        },
        other => other,
    }
}

/// CR 601.2c, 608.2b: what a target's printed description reads. "That
/// spell" resolves through the block account, so `printed` is the account's
/// own node; another object's stat is not read when targets are chosen. A
/// number the sentence computes is read then, and again as they are checked.
pub(super) fn target_reads<'a>(
    cx: &mut StepCx<'_>,
    printed: &ast::ObjectFilter,
    controller: Option<&'a PlayerExpr>,
) -> TargetReads<'a> {
    let (context, announced) = (cx.context, cx.x.is_none());
    let than = than(cx);
    let named = |cx: &StepCx<'_>, amount: &_| match crate::operands::measured_attribute(amount)? {
        (object @ (ast::ObjectRef::That(_) | ast::ObjectRef::It(_)), stat) => {
            let role = references::object(object)?.event_object_role()?;
            (cx.event.supplies_object(role)).then_some(Amount::StatOf {
                object: Ref::EventObject { role },
                stat,
            })
        }
        _ => None,
    };
    let mut bound = |amount: &ast::Amount| match amount {
        ast::Amount::X(_) if announced => None,
        ast::Amount::X(_)
        | ast::Amount::Count(_)
        | ast::Amount::LifeTotal(_)
        | ast::Amount::CounterCount(_) => cx.number(amount).ok(),
        _ => named(cx, amount),
    };
    TargetReads {
        controller,
        than,
        measured: printed
            .properties
            .iter()
            .flatten()
            .map(|property| bound(&property.comparison.value))
            .collect(),
        ..TargetReads::new(context, announced)
    }
}

/// CR 115.2, 601.2c: a printed target card in a graveyard, with the player
/// its zone's "that player" or "defending player" resolved to.
pub(super) fn graveyard_target(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    own_only: bool,
) -> Result<u32, Failure> {
    one_target(cx, what)?;
    graveyard_group(cx, what, own_only)
}

/// [`graveyard_target`] of any number.
pub(super) fn graveyard_group(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    own_only: bool,
) -> Result<u32, Failure> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    let (printed, ..) = crate::operands::target_occurrence(what)?;
    let zone = crate::operands::target_zone(printed);
    let owner = match zone.and_then(|zone| zone.owner.as_deref()) {
        // CR 601.2c: "target cards from target player's graveyard" announces
        // the cards, then the player, in the order printed.
        Some(Owner::PlayerRef(player))
            if !own_only
                && matches!(
                    **player,
                    ast::PlayerRef::TargetPlayer(_) | ast::PlayerRef::TargetOpponent(_)
                ) =>
        {
            let next = PlayerExpr::target(cx.program.targets.len() as u32 + 1);
            let cards = owned_graveyard_target(cx, what, own_only, Some(next.clone()))?;
            if pilot_player(cx, player)? != next {
                return Err(operand("target", "own_graveyard_filter"));
            }
            return Ok(cards);
        }
        Some(Owner::ThatPlayer | Owner::Their | Owner::PlayerRef(_)) if !own_only => {
            referent::zone_owner(cx, printed)?
        }
        _ => None,
    };
    owned_graveyard_target(cx, what, own_only, owner)
}

/// [`graveyard_target`] whose named owner the caller resolved from the
/// printed node.
pub(super) fn owned_graveyard_target(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    own_only: bool,
    owner: Option<PlayerExpr>,
) -> Result<u32, Failure> {
    let (printed, ..) = crate::operands::target_occurrence(what)?;
    let number = target_number(cx, what)?;
    let owner = owner.map(|player| picked(cx, player));
    let reads = TargetReads {
        number,
        owner: owner.as_ref(),
        ..target_reads(cx, printed, None)
    };
    bind_graveyard_target(cx.program, cx.slots, what, own_only, &reads)
}

/// The zone a target prints, other than the battlefield a permanent is on.
pub(super) fn printed_target_zone(what: &ast::ObjectRef) -> Option<&ast::ZoneRef> {
    match what {
        ast::ObjectRef::Target(target) => crate::operands::target_zone(&target.filter)
            .filter(|zone| !crate::operands::battlefield(zone)),
        _ => None,
    }
}

/// CR 115.2: a target is a permanent unless its description names another
/// zone.
pub(super) fn zoned_target(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    requirement: TargetRequirement,
) -> Result<SetExpr, Failure> {
    if printed_target_zone(what).is_some() {
        let slot = graveyard_group(cx, what, false)?;
        Ok(announced_set(cx, slot))
    } else {
        printed_set(cx, what, requirement)
    }
}
