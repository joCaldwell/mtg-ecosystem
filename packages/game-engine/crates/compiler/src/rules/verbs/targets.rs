use super::*;
use mtg_contracts::Together;
use mtg_contracts::kir::TargetKind;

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
    // CR 120.1a, 120.3h: a battle is a damage recipient of its own kind.
    // Battle cards are not admitted, so a printed battle alternative is
    // rejected here rather than dropped from the recipients.
    let damage = requirement == TargetRequirement::DamageRecipient;
    if damage && names_battle(printed) {
        return Err(operand("damage_recipient", "battle"));
    }
    let things = aimed_at(cx, what, None)?;
    let admits = |kind: &TargetKind| match (&kind.place, requirement) {
        (kir::Place::Players { .. }, _) => damage,
        // What each verb may do off the battlefield, the contracts say.
        (_, TargetRequirement::Permanent) => true,
        (kir::Place::Battlefield, _) => kind.is.only_creatures() || damage && kind.damageable(),
        _ => false,
    };
    if !things.iter().all(admits) {
        let detail = requirement.noncreature_rejection().unwrap_or("place");
        return Err(operand("target", detail));
    }
    bind(cx, what, things)
}

/// The filter or one of its `allOf`/`anyOf` children prints the battle type.
fn names_battle(filter: &ast::ObjectFilter) -> bool {
    filter.types.iter().flatten().any(|kind| kind == "battle")
        || (filter.all_of.iter().chain(&filter.any_of).flatten()).any(names_battle)
}

/// CR 601.2c: a target's description, read as it is announced and again as it
/// is checked (CR 608.2b): the step's names, and only a kept choice's answer.
struct Aiming<'s, 'a> {
    step: Step<'s, 'a>,
    /// CR 115.3: "other" names an earlier target, which another rule keeps
    /// apart ([`TargetSpec::distinct_from`]).
    distinct: bool,
    /// Whose graveyard it is, where the caller knows.
    owner: Option<PlayerExpr>,
}

impl crate::operands::Place for Aiming<'_, '_> {
    fn you(&self) -> PlayerExpr {
        self.step.you()
    }
    fn member(&self) -> u32 {
        self.step.member()
    }
    fn object(&mut self, what: &ast::ObjectRef) -> Result<Ref, Failure> {
        self.step.object(what)
    }
    fn that_one(&mut self, who: &ast::PlayerRef) -> Result<PlayerExpr, Failure> {
        self.step.that_one(who)
    }
    fn known(&mut self, who: &ast::PlayerRef) -> Result<Option<PlayerExpr>, Failure> {
        self.step.known(who)
    }
    fn vars(&self) -> Option<&crate::compose::vars::VarIds<'_>> {
        self.step.vars()
    }
    fn count(&mut self, of: &ast::ObjectFilter) -> Result<Amount, Failure> {
        self.step.count(of)
    }
    fn own(&mut self, amount: &ast::Amount) -> Result<Option<Amount>, Failure> {
        self.step.own(amount)
    }
    fn among(&mut self, among: &ast::ObjectRef) -> Result<SetExpr, Failure> {
        self.step.among(among)
    }
    fn other(&mut self, of: &ast::ObjectFilter) -> Result<Option<Ref>, Failure> {
        match self.distinct {
            true => Ok(None),
            false => crate::operands::excluded_object(of),
        }
    }
    fn than(&mut self) -> Option<Ref> {
        self.step.than()
    }
    fn that_player(&mut self, of: &ast::ObjectFilter) -> Result<PlayerExpr, Failure> {
        let player = self.step.that_player(of)?;
        Ok(picked(self.step.cx, player))
    }
    fn controls(&self, player: PlayerExpr) -> PlayerExpr {
        picked(self.step.cx, player)
    }
    fn related(&mut self, what: &ast::ObjectRef) -> Result<Ref, Failure> {
        self.step.related(what)
    }
    fn shared(&mut self, with: &ast::CharacteristicOperand) -> Result<SetExpr, Failure> {
        self.step.shared(with)
    }
    fn owner(&mut self, of: &ast::ObjectFilter) -> Result<Option<PlayerExpr>, Failure> {
        use ast::ZoneRefOwner as Owner;
        // CR 404.1: "a single graveyard" has one owner, whoever that is.
        // So has "an opponent's graveyard" ([`crate::operands::share_graveyard`]).
        match of.zone.as_deref().and_then(|zone| zone.owner.as_deref()) {
            Some(Owner::AnySingle) => return Ok(Some(PlayerExpr::EachPlayer)),
            Some(Owner::AnOpponent) => return Ok(Some(PlayerExpr::opponents_of(self.you()))),
            _ => {}
        }
        let owner = match self.owner.clone() {
            Some(owner) => Some(owner),
            None => self.step.owner(of)?,
        };
        Ok(owner.map(|player| picked(self.step.cx, player)))
    }
}

/// CR 115.1, 601.2c: the kinds of thing the target `what` may be.
pub(super) fn aimed_at(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    owner: Option<PlayerExpr>,
) -> Result<Vec<TargetKind>, Failure> {
    let (printed, _) = crate::operands::target_occurrence(what)?;
    let distinct = crate::operands::distinct_slot(what, cx.slots)?.is_some();
    aimed(cx, printed, distinct, owner)
}

/// [`aimed_at`] of a description alone.
pub(super) fn aimed(
    cx: &mut StepCx<'_>,
    printed: &ast::ObjectFilter,
    distinct: bool,
    owner: Option<PlayerExpr>,
) -> Result<Vec<TargetKind>, Failure> {
    let mut at = Aiming {
        step: cx.at(None),
        distinct,
        owner,
    };
    let mut things = crate::operands::things(printed, &mut at)?;
    for kind in &mut things {
        // CR 115.4: an untyped "another target" is a damage recipient.
        if kind.place == kir::Place::Battlefield && untyped(printed) {
            return Err(operand("things", "untyped"));
        }
        // CR 601.2c, 603.3d: the cards of a player the trigger or a
        // per-player pick names. Another target is a condition on the whole
        // group ([`Together::Same`]).
        if let kir::Place::Cards { zone } = &mut kind.place
            && let kir::ZoneExpr::Graveyard { of } = zone
            && !of.is_you()
            && !of.is_opponents_of_you()
        {
            let of = std::mem::replace(of, PlayerExpr::EachPlayer);
            *zone = kir::ZoneExpr::Graveyards;
            if !of.is_target() {
                kind.is.0.push(Atom::OwnedBy { player: of });
            }
        }
    }
    Ok(things)
}

/// Whether a description says no kind of thing (CR 109.2, 903.3d).
fn untyped(filter: &ast::ObjectFilter) -> bool {
    filter.types.iter().flatten().next().is_none()
        && filter.commander.is_none()
        && filter.cls.is_none()
        && filter.subtypes.is_none()
        && filter.all_of.is_none()
        && filter.any_of.is_none()
}

/// CR 601.2c, 608.2b: announces one occurrence, how many it names, what they
/// satisfy together and which targets they differ from.
fn bind(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    mut things: Vec<TargetKind>,
) -> Result<u32, Failure> {
    let (_, selection) = crate::operands::target_occurrence(what)?;
    let number = target_number(cx, what)?;
    let mut together = crate::operands::target_together(what, cx.x.is_none())?;
    // CR 601.2c: “that player controls” relates two picks. The player's
    // identity is not available while enumerating independent candidates.
    if let [kind] = things.as_mut_slice()
        && kind.place == kir::Place::Battlefield
        && let Some((at, player)) = kind.is.0.iter().enumerate().find_map(|(at, atom)| {
            let Atom::ControlledBy { player } = atom else {
                return None;
            };
            Some((at, player.target_slot()?))
        })
    {
        if together.is_some() || !number.is_one() {
            return Err(operand("target", "group_constraints"));
        }
        kind.is.0.remove(at);
        together = Some(Together::Same {
            by: mtg_contracts::Compared::Controller,
            with: Some(player),
        });
    }
    let prior = crate::operands::distinct_slot(what, cx.slots)?;
    let slot =
        crate::operands::bind_target_group(cx.program, cx.slots, selection, things, &number)?;
    let target = &mut cx.program.targets[slot as usize];
    target.together = together;
    crate::operands::share_graveyard(target, what)?;
    crate::operands::distinguish(cx.program, slot, prior);
    Ok(slot)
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
    use ast::ZoneRefOwner as Owner;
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
            if cx.doer(player)? != next {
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
    let whose = owner.as_ref().and_then(PlayerExpr::target_slot);
    let things = aimed_at(cx, what, owner)?;
    let yours = |kind: &TargetKind| match &kind.place {
        kir::Place::Cards { zone } => {
            !own_only || matches!(zone, kir::ZoneExpr::Graveyard { of } if of.is_you())
        }
        _ => false,
    };
    if !things.iter().all(yours) {
        return Err(operand("target", "own_graveyard_filter"));
    }
    let slot = bind(cx, what, things)?;
    if let Some(player) = whose {
        let target = &mut cx.program.targets[slot as usize];
        if target.together.is_some() {
            return Err(operand("target", "group_constraints"));
        }
        target.together = Some(Together::Same {
            by: mtg_contracts::Compared::Owner,
            with: Some(player),
        });
    }
    Ok(slot)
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
