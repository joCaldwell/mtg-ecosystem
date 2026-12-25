use super::*;

/// A caster or drawer operand: `Some(qualified)` when the player prints
/// only a relation, optionally with a selection id or an `of` operand
/// (`qualified`); `None` for any other field.
pub(crate) fn selector(who: &ast::PlayerRef) -> Option<bool> {
    use ast::PlayerRef as P;
    match who {
        P::You(_)
        | P::YourTeam(_)
        | P::APlayer(_)
        | P::EachPlayer(_)
        | P::EachOpponent(_)
        | P::AnOpponent(_)
        | P::ThatPlayer(_)
        | P::ThosePlayers(_)
        | P::ThePlayer(_)
        | P::TheMonarch(_)
        | P::TheInitiativeHolder(_)
        | P::ActivePlayer(_)
        | P::They(_)
        | P::EnchantedPlayer(_)
        | P::ChosenPlayer(_)
        | P::DefendingPlayer(_)
        | P::AttackingPlayer(_) => Some(false),
        P::TargetPlayer(target)
            if target.count.is_none() && target.up_to.is_none() && target.random.is_none() =>
        {
            Some(target.selection_id.is_some())
        }
        P::TargetOpponent(target)
            if target.count.is_none() && target.up_to.is_none() && target.random.is_none() =>
        {
            Some(target.selection_id.is_some())
        }
        P::EachOpponentOf(_) | P::ThatPlayerOrController(_) | P::Controller(_) | P::Owner(_) => {
            Some(true)
        }
        _ => None,
    }
}

/// Whom a printed player names (CR 102.2-102.3).
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Who {
    One(PlayerExpr),
    /// "A player", "an opponent": any one of them.
    Some(PlayerExpr),
    /// "Each player", "each opponent": every one of them.
    Each(PlayerExpr),
}

impl Who {
    /// All it may name together.
    pub(crate) fn all(self) -> PlayerExpr {
        match self {
            Self::One(who) | Self::Some(who) | Self::Each(who) => who,
        }
    }
    /// Those who do what is said of them. Which "an opponent" it is, nothing
    /// says yet.
    pub(crate) fn doing(self) -> Option<PlayerExpr> {
        match self {
            Self::One(who) | Self::Each(who) => Some(who),
            Self::Some(_) => None,
        }
    }
    /// The one something happens to, whoever that is.
    pub(crate) fn any(self) -> Option<PlayerExpr> {
        match self {
            Self::One(who) | Self::Some(who) => Some(who),
            Self::Each(_) => None,
        }
    }
    fn of(self, among: impl FnOnce(PlayerExpr) -> PlayerExpr) -> Self {
        match self {
            Self::One(who) => Self::One(among(who)),
            Self::Some(who) => Self::Some(among(who)),
            Self::Each(who) => Self::Each(among(who)),
        }
    }
}

/// CR 102.1-102.4, 109.5: whom `who`, printed at `at`, names. The one reader
/// of a printed player.
pub(crate) fn players(who: &ast::PlayerRef, at: &mut dyn Place) -> Result<Who, Failure> {
    use ast::PlayerRef as P;
    if let Some(known) = at.known(who)? {
        return Ok(Who::One(known));
    }
    let opponents = |at: &dyn Place| PlayerExpr::opponents_of(at.you());
    Ok(match who {
        // CR 102.4: nobody shares a team.
        P::You(_) | P::YourTeam(_) => Who::One(at.you()),
        P::APlayer(_) => Who::Some(PlayerExpr::EachPlayer),
        P::AnOpponent(_) => Who::Some(opponents(at)),
        P::EachPlayer(_) => Who::Each(PlayerExpr::EachPlayer),
        P::EachOpponent(_) => Who::Each(opponents(at)),
        P::AnyOneOf(any) => Who::Some(players(&any.among, at)?.all()),
        P::EachOpponentOf(of) => match players(&of.of, at)? {
            Who::One(one) if !one.is_group() => Who::Each(PlayerExpr::opponents_of(one)),
            _ => return Err(operand("player", "opponents_of:multiple_players")),
        },
        P::Group(group) => Who::Each(PlayerExpr::Union {
            members: (group.members.iter())
                .map(|one| match players(one, at)? {
                    Who::One(one) => Ok(one),
                    _ => Err(operand("player", "group:member")),
                })
                .collect::<Result<_, _>>()?,
        }),
        P::EnchantedPlayer(_) => Who::One(PlayerExpr::Is {
            who: Ref::AttachedPlayer,
        }),
        // CR 726.1, 726.3: one player at most, and maybe nobody.
        P::TheMonarch(_) => Who::One(members(at, PlayerExpr::EachPlayer, |member| {
            kir::Cond::Designated {
                designation: kir::PlayerDesignation::Monarch,
                players: member,
            }
        })?),
        P::ActivePlayer(_) => Who::One(PlayerExpr::active()),
        P::Filtered(filtered) => qualified(filtered, at)?,
        P::ChosenPlayer(_) if let Some(chosen) = chosen_player(who, at.lasting()) => {
            Who::One(chosen)
        }
        who => Who::One(at.that_one(who)?),
    })
}

/// CR 608.2h: those of `players` for whom `test` holds.
fn members(
    at: &dyn Place,
    players: PlayerExpr,
    test: impl FnOnce(PlayerExpr) -> kir::Cond,
) -> Result<PlayerExpr, Failure> {
    let vars = at.vars().ok_or_else(|| operand("player", "unnamed"))?;
    let member = vars.bind();
    let var = member.id();
    let condition = test(PlayerExpr::Is {
        who: Ref::BoundVar { id: var },
    });
    Ok(PlayerExpr::Where {
        players: Box::new(players),
        var,
        condition: Box::new(condition),
    })
}

/// CR 608.2c, 608.2h: the players a printed filter leaves of its group, each
/// tested alone.
fn qualified(filtered: &ast::PlayerRefFiltered, at: &mut dyn Place) -> Result<Who, Failure> {
    // CR 601.2c, 602.2b, 608.2b: a target must satisfy its description
    // both when announced and on resolution. Where only filters the effect.
    if matches!(
        filtered.base.as_ref(),
        ast::PlayerRef::TargetPlayer(_) | ast::PlayerRef::TargetOpponent(_)
    ) {
        return Err(operand("player", "target_player:qualified"));
    }
    if filtered.random.is_some() {
        return Err(operand("player", "random"));
    }
    let base = players(&filtered.base, at)?;
    let filter = &*filtered.filter;
    let but = match (&filter.other, filter.other_than.as_deref()) {
        (None, None) => None,
        (Some(_), None) => Some(at.another(&base)),
        (None, Some(who)) => Some(players(who, at)?.all()),
        (Some(_), Some(_)) => return Err(operand("player", "other_than")),
    };
    // CR 508.3b: "attacking that player", of the attack the event is.
    let attackers = match filter.attacking_player.as_deref() {
        None => None,
        Some(attacked) => match players(attacked, at)? {
            Who::One(who)
                if who == PlayerExpr::event(kir::EventPlayerRole::DefendingPlayer)
                    || who
                        == (PlayerExpr::Is {
                            who: Ref::AttachedPlayer,
                        }) =>
            {
                Some(PlayerExpr::event(kir::EventPlayerRole::AttackingPlayer))
            }
            _ => return Err(operand("player", "attacking_player")),
        },
    };
    let asked = player_filter_fields(filter);
    let tested = asked
        .iter()
        .any(|field| !["other", "otherThan"].contains(field));
    // CR 102.2-102.3: "another player" is an opponent.
    if !tested && base == Who::Some(PlayerExpr::EachPlayer) && but == Some(at.you()) {
        return Ok(Who::Some(PlayerExpr::opponents_of(at.you())));
    }
    let vars = at.vars().ok_or_else(|| operand("player", "unnamed"))?;
    let member = vars.bind();
    let who = crate::compose::condition::Whom { but, attackers };
    let condition = crate::compose::condition::of_member(filter, who, at.you(), vars, member.id())?;
    Ok(base.of(|players| PlayerExpr::Where {
        players: Box::new(players),
        var: member.id(),
        condition: Box::new(condition),
    }))
}

/// [`players`], all together.
pub(crate) fn player(who: &ast::PlayerRef, at: &mut dyn Place) -> Result<PlayerExpr, Failure> {
    Ok(players(who, at)?.all())
}

/// The player an event is said to happen to, or who does it (CR 603.2).
pub(crate) fn event_player(who: &ast::PlayerRef) -> Option<PlayerExpr> {
    players(who, &mut Printed::event()).ok()?.any()
}

/// CR 122.1: the one kind of counter players have that `counter` names.
pub(crate) fn named_player_counter(
    counter: &ast::ObjectFilterCounterConstraintsItemCounter,
) -> Option<kir::PlayerCounterKind> {
    match counter {
        ast::ObjectFilterCounterConstraintsItemCounter::CounterSpec(spec) => {
            kir::PlayerCounterKind::named(&spec.r#type)
        }
        _ => None,
    }
}

/// The archive spellings of a player filter's present fields, in spelling
/// order. The destructure is exhaustive, so a new filter field must be named
/// here before any count can read it.
pub(crate) fn player_filter_fields(filter: &ast::PlayerFilter) -> Vec<&'static str> {
    let ast::PlayerFilter {
        all_of,
        attack_history,
        attacking_player,
        cast_history,
        chose_option,
        controls,
        counter_constraints,
        damage_history,
        event_results,
        friend_or_foe,
        hand_size,
        life_change,
        life_total,
        other,
        other_than,
        preceding_action,
        searched,
        voted_for,
        zone_change_history,
    } = filter;
    [
        ("allOf", all_of.is_some()),
        ("attackHistory", attack_history.is_some()),
        ("attackingPlayer", attacking_player.is_some()),
        ("castHistory", cast_history.is_some()),
        ("choseOption", chose_option.is_some()),
        ("controls", controls.is_some()),
        ("counterConstraints", counter_constraints.is_some()),
        ("damageHistory", damage_history.is_some()),
        ("eventResults", event_results.is_some()),
        ("friendOrFoe", friend_or_foe.is_some()),
        ("handSize", hand_size.is_some()),
        ("lifeChange", life_change.is_some()),
        ("lifeTotal", life_total.is_some()),
        ("other", other.is_some()),
        ("otherThan", other_than.is_some()),
        ("precedingAction", preceding_action.is_some()),
        ("searched", searched.is_some()),
        ("votedFor", voted_for.is_some()),
        ("zoneChangeHistory", zone_change_history.is_some()),
    ]
    .into_iter()
    .filter_map(|(name, present)| present.then_some(name))
    .collect()
}
