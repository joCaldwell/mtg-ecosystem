use super::*;
use mtg_contracts::kir::TargetKind;
use mtg_contracts::{Picker, Together};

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
    if cx.group.is_none() && cx.program.targets[slot as usize].number.is_several() {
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
    let occurrence = crate::operands::target_occurrence(what)?;
    occurrence_number(cx, occurrence)
}

pub(super) fn occurrence_number(
    cx: &mut StepCx<'_>,
    occurrence: crate::operands::Occurrence<'_>,
) -> Result<TargetNumber, Failure> {
    if let Some((group, number)) = &cx.group
        && group == occurrence.id
    {
        return Ok(number.clone());
    }
    let Some(count) = occurrence.count else {
        return Ok(TargetNumber::default());
    };
    let up_to = occurrence.up_to;
    let x = match count {
        ast::Amount::X(_) => cx.bound_x()?,
        ast::Amount::ThatMuch(_) => Some(cx.number(count)?),
        _ => None,
    };
    crate::operands::target_number(count, up_to, x)
}

/// CR 601.2c, 603.3d: who chooses the targets of a printed occurrence.
pub(super) fn picker(
    cx: &mut StepCx<'_>,
    occurrence: crate::operands::Occurrence<'_>,
) -> Result<Picker, Failure> {
    use crate::operands::PickedBy;
    Ok(match occurrence.picker {
        PickedBy::You => Picker::You,
        PickedBy::Chance => Picker::Chance,
        PickedBy::Of(ast::PlayerRef::AnOpponent(_)) => Picker::Opponent,
        PickedBy::Of(who) => match cx.doer(who)? {
            you if you.is_you() => Picker::You,
            who => Picker::Player { who },
        },
    })
}

/// [`target_number`] of an operand that holds one target.
fn one_target(cx: &mut StepCx<'_>, what: &ast::ObjectRef) -> Result<TargetNumber, Failure> {
    let number = target_number(cx, what)?;
    if number.is_several()
        && !cx.group.as_ref().is_some_and(|(id, _)| {
            crate::operands::target_occurrence(what).is_ok_and(|t| t.id == id)
        })
    {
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
    let damage = requirement == TargetRequirement::DamageRecipient;
    if damage && matches!(what, ast::ObjectRef::Target(t) if names_battle(&t.filter)) {
        return Err(operand("damage_recipient", "battle"));
    }
    let things = aimed_at(cx, what, None)?;
    let admits = |kind: &TargetKind| match (&kind.place, requirement) {
        (kir::Place::Players { .. }, _) => {
            damage || requirement == TargetRequirement::PermanentOrPlayer
        }
        (place, TargetRequirement::Stack) => matches!(place, kir::Place::Stack { .. }),
        // What each verb may do off the battlefield, the contracts say.
        (_, TargetRequirement::Permanent | TargetRequirement::PermanentOrPlayer) => true,
        (kir::Place::Battlefield, _) => kind.is.only_creatures() || damage && kind.damageable(),
        _ => false,
    };
    if !things.iter().all(admits) {
        let detail = requirement.noncreature_rejection().unwrap_or("place");
        return Err(operand("target", detail));
    }
    bind(cx, what, things, None)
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
    fn implicit(&mut self, named: &crate::resolution::ResolvedRef) -> Result<Ref, Failure> {
        self.step.implicit(named)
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
    let occurrence = crate::operands::target_occurrence(what)?;
    let distinct = crate::operands::distinct_slot(what, cx.slots)?.is_some();
    match what {
        ast::ObjectRef::Target(target) => {
            // "Of an opponent's choice they control": "they" are the picker.
            let picker = match occurrence.picker {
                crate::operands::PickedBy::Of(who) => crate::references::player_path(who),
                _ => None,
            };
            let vars = cx.vars;
            let picker = picker.map(|path| vars.bind_named(&path));
            let outer = cx.pick_player;
            cx.pick_player = picker.as_ref().map(|picker| picker.id()).or(outer);
            let things = aimed(cx, &target.filter, distinct, owner);
            cx.pick_player = outer;
            things
        }
        ast::ObjectRef::AnyTarget(target) => {
            let mut kinds = TargetKind::any_target();
            let mut at = Aiming {
                step: cx.at(None),
                distinct,
                owner: None,
            };
            for kind in &mut kinds {
                if kind.place != kir::Place::Battlefield {
                    continue;
                }
                if let Some(excluding) = target.excluding.as_deref() {
                    if names_battle(excluding) {
                        return Err(operand("damage_recipient", "battle"));
                    }
                    let is = crate::operands::describe(excluding, Thing::Permanent, &mut at)?;
                    kind.is.0.push(Atom::Not { is });
                }
                if target.other.is_some() && !distinct {
                    let object = references::other_damage_recipient(what)
                        .ok_or_else(|| operand("target", "other:ambiguous"))?;
                    kind.is.0.push(Atom::IsNot { object });
                }
            }
            Ok(kinds)
        }
        _ => Err(operand("target", "occurrence")),
    }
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
        // CR 406.3a: only a face-up card can have a printed keyword.
        // Consume explicit visibility here, not on untargeted sets.
        if matches!(
            kind.place,
            kir::Place::Cards {
                zone: kir::ZoneExpr::Exile
            }
        ) {
            if let Some(index) = kind.is.0.iter().position(|atom| *atom == Atom::FaceUp) {
                kind.is.0.remove(index);
            } else if !kind
                .is
                .0
                .iter()
                .any(|atom| matches!(atom, Atom::Keyword { .. }))
            {
                return Err(operand("target", "exile visibility"));
            }
        }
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
pub(super) fn bind(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    things: Vec<TargetKind>,
    owner: Option<u32>,
) -> Result<u32, Failure> {
    let occurrence = crate::operands::target_occurrence(what)?;
    let mut target = TargetSpec::new(0, occurrence.id, things);
    target.number = occurrence_number(cx, occurrence)?;
    target.picker = picker(cx, occurrence)?;
    target.together = crate::operands::target_together(what, cx.x.is_none())?;
    crate::operands::share_graveyard(&mut target, what)?;
    if let Some(player) = owner {
        if target.together.is_some() {
            return Err(operand("target", "group_constraints"));
        }
        target.together = Some(Together::Same {
            by: mtg_contracts::Compared::Owner,
            with: Some(player),
        });
    }
    // CR 601.2c: “that player controls” relates two picks. The player's
    // identity is not available while enumerating independent candidates.
    if let [kind] = target.things.as_mut_slice()
        && kind.place == kir::Place::Battlefield
        && let Some((at, player)) = kind.is.0.iter().enumerate().find_map(|(at, atom)| {
            let Atom::ControlledBy { player } = atom else {
                return None;
            };
            Some((at, player.target_slot()?))
        })
    {
        if target.together.is_some() {
            return Err(operand("target", "group_constraints"));
        }
        kind.is.0.remove(at);
        target.together = Some(Together::Same {
            by: mtg_contracts::Compared::Controller,
            with: Some(player),
        });
    }
    let prior = crate::operands::distinct_slot(what, cx.slots)?;
    crate::operands::distinguish(cx.program, &mut target, prior);
    crate::operands::bind_target_group(cx.program, cx.slots, target)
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

/// CR 115.2, 601.2c: card operands must prove the zones the verb
/// accepts. A printed owner can itself be the next player target.
#[derive(Clone, Copy)]
pub(super) enum Cards {
    Graveyard,
    YourGraveyard,
    Public,
}

pub(super) fn card_slot(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    domain: Cards,
    group: bool,
    owner: Option<PlayerExpr>,
) -> Result<u32, Failure> {
    if !group {
        one_target(cx, what)?;
    }
    let ast::ObjectRef::Target(t) = what else {
        return Err(operand("target", "card"));
    };
    let printed = &*t.filter;
    use ast::ZoneRefOwner as Owner;
    let own_only = matches!(domain, Cards::YourGraveyard);
    let zone = crate::operands::target_zone(printed);
    let mut following = None;
    let owner = match (owner, zone.and_then(|zone| zone.owner.as_deref())) {
        (Some(owner), _) => Some(owner),
        (None, Some(Owner::PlayerRef(player)))
            if !own_only
                && matches!(
                    **player,
                    ast::PlayerRef::TargetPlayer(_) | ast::PlayerRef::TargetOpponent(_)
                ) =>
        {
            let occurrence = crate::operands::target_occurrence(what)?;
            let slot = cx
                .slots
                .get(occurrence.id)
                .copied()
                .unwrap_or(cx.program.targets.len() as u32);
            following = Some(player);
            Some(PlayerExpr::target(slot + 1))
        }
        (None, Some(Owner::ThatPlayer | Owner::Their | Owner::PlayerRef(_))) if !own_only => {
            referent::zone_owner(cx, printed)?
        }
        _ => None,
    };
    let whose = owner.as_ref().and_then(PlayerExpr::target_slot);
    let things = aimed_at(cx, what, owner)?;
    if !things.iter().all(|kind| match &kind.place {
        kir::Place::Cards {
            zone: kir::ZoneExpr::Graveyard { of },
        } => !own_only || of.is_you(),
        kir::Place::Cards {
            zone: kir::ZoneExpr::Graveyards,
        } => !own_only,
        kir::Place::Cards {
            zone: kir::ZoneExpr::Exile,
        } => matches!(domain, Cards::Public),
        _ => false,
    }) {
        return Err(operand("target", "card domain"));
    }
    let slot = bind(cx, what, things, whose)?;
    if let Some(player) = following
        && cx.doer(player)? != PlayerExpr::target(slot + 1)
    {
        return Err(operand("target", "card owner occurrence"));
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
        let slot = card_slot(cx, what, Cards::Public, true, None)?;
        Ok(announced_set(cx, slot))
    } else {
        printed_set(cx, what, requirement)
    }
}
