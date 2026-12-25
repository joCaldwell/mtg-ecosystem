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

/// CR 102.2–3, 608.2h: a count reads the same set as an instruction.
pub(crate) fn counted_players(
    of: &ast::PlayerRef,
    context: Context,
    vars: &crate::compose::vars::VarIds,
) -> Result<PlayerExpr, Failure> {
    match of {
        ast::PlayerRef::Filtered(filtered) => {
            crate::compose::condition::who(filtered, PlayerExpr::you(context), vars, None)
        }
        ast::PlayerRef::EachOpponent(_) | ast::PlayerRef::AnOpponent(_) => {
            Ok(PlayerExpr::opponents(context))
        }
        ast::PlayerRef::EachPlayer(_) | ast::PlayerRef::APlayer(_) => Ok(PlayerExpr::EachPlayer),
        other => Err(operand("player", format!("base:{}", variant(other)))),
    }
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

/// CR 109.5, 119.3: the player a step names. "You" is the controller of
/// this kind of stack object. A pronoun ("that player", "they") is the block
/// account's to resolve, so it is not lowered here.
pub(crate) fn lower_player_ref(
    program: &mut SpellProgram,
    slots: &mut BTreeMap<String, u32>,
    who: ast::PlayerRef,
    context: Context,
) -> Result<PlayerExpr, Failure> {
    match who {
        ast::PlayerRef::You(_) => Ok(PlayerExpr::you(context)),
        ast::PlayerRef::EachOpponent(_) => Ok(PlayerExpr::opponents(context)),
        ast::PlayerRef::TargetPlayer(target) => match *target {
            ast::PlayerRefTargetPlayer {
                count: None,
                up_to: None,
                random: None,
                selection_id: Some(id),
            } => Ok(PlayerExpr::target(bind_target(
                program,
                slots,
                &id,
                vec![kir::TargetKind::player(PlayerExpr::EachPlayer)],
            )?)),
            _ => Err(operand("player", "target_player:qualified")),
        },
        other => crate::operands::chosen_player(&other, false)
            .ok_or_else(|| operand("player", variant(&other))),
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
