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
pub(crate) fn lower_player_count(
    count: &ast::AmountPlayerCount,
    context: Context,
    vars: &crate::compose::vars::VarIds,
) -> Result<Amount, Failure> {
    let players = match count.of.as_ref() {
        ast::PlayerRef::Filtered(filtered) => filtered_players(filtered, context, vars, None)?,
        base => player_group(base, context)?,
    };
    Ok(Amount::CountPlayers { players })
}

/// CR 102.3: the base population before testing any member.
fn player_group(base: &ast::PlayerRef, context: Context) -> Result<PlayerExpr, Failure> {
    match base {
        ast::PlayerRef::EachOpponent(_) => Ok(PlayerExpr::opponents(context)),
        ast::PlayerRef::EachPlayer(_) => Ok(PlayerExpr::EachPlayer),
        other => Err(operand("player", format!("base:{}", variant(other)))),
    }
}

/// CR 608.2c/h: bind the same member for the whole predicate. Only a
/// resolving instruction can supply an excluded target or event player.
pub(crate) fn filtered_players(
    filtered: &ast::PlayerRefFiltered,
    context: Context,
    vars: &crate::compose::vars::VarIds,
    excluded: Option<PlayerExpr>,
) -> Result<PlayerExpr, Failure> {
    if filtered.random.is_some() {
        return Err(operand("player", "random"));
    }
    let players = player_group(&filtered.base, context)?;
    let filter = &filtered.filter;
    let member = vars.bind();
    let var = member.id();
    let who = PlayerExpr::Is {
        who: Ref::BoundVar { id: var },
    };
    let condition = if let (Some(word), ["friendOrFoe"]) =
        (filter.friend_or_foe, &player_filter_fields(filter)[..])
    {
        crate::operands::scope::given_word(var, word.as_str())
            .ok_or_else(|| operand("player", "friendOrFoe"))?
    } else if crate::compose::reads_player_history(filter) {
        crate::compose::player_history(
            filter,
            kir::HistoryPlayer::BoundVar { id: var },
            &|detail| operand("player", detail),
        )?
    } else if let Some(excluded) = excluded {
        kir::Cond::Not {
            condition: Box::new(kir::Cond::Among {
                player: who,
                players: excluded,
            }),
        }
    } else {
        player_measure(filter, who, context)?
    };
    Ok(PlayerExpr::Where {
        players: Box::new(players),
        var,
        condition: Box::new(condition),
    })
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

// CR 122.1f, 608.2h: the member's own public counters, permanents or hand size.
fn player_measure(
    filter: &ast::PlayerFilter,
    who: PlayerExpr,
    context: Context,
) -> Result<kir::Cond, Failure> {
    let fields = player_filter_fields(filter);
    let (measure, comparison) = match (&filter.controls, &filter.hand_size) {
        (Some(controls), None) if fields == ["controls"] => {
            let mut filter = lower_filter(&controls.filter, context)?;
            if filter
                .0
                .iter()
                .any(|atom| matches!(atom, Atom::ControlledBy { .. }))
            {
                return Err(operand("player", "controls:controller"));
            }
            filter.0.push(Atom::ControlledBy { player: who });
            (
                Amount::Count {
                    set: SetExpr::battlefield(filter),
                },
                controls.comparison.as_ref(),
            )
        }
        (None, Some(comparison)) if fields == ["handSize"] => (
            Amount::Count {
                set: SetExpr::Matching {
                    zone: kir::ZoneExpr::Hand { of: who },
                    filter: Pred::default(),
                },
            },
            comparison.as_ref(),
        ),
        (None, None) if fields == ["counterConstraints"] => {
            let Some([constraint]) = filter.counter_constraints.as_deref() else {
                return Err(operand("player", "counter_constraints:count"));
            };
            (
                Amount::PlayerCounters {
                    player: who,
                    counter: Some(
                        named_player_counter(&constraint.counter)
                            .ok_or_else(|| operand("player", "counter_constraints:kind"))?,
                    ),
                },
                constraint.comparison.as_ref(),
            )
        }
        _ => {
            return Err(operand("player", format!("filter:{}", fields.join("+"))));
        }
    };
    let value = player_test_value(&comparison.value, context)?;
    let one = || Amount::fixed(1);
    // Integers: "more than N" is "at least N+1" (CR 107.1).
    let (cmp, value) = match comparison.op {
        ast::ComparisonOp::Ge => (Cmp::AtLeast, value),
        ast::ComparisonOp::Gt => (
            Cmp::AtLeast,
            Amount::Sum {
                terms: vec![value, one()],
            },
        ),
        ast::ComparisonOp::Le => (Cmp::AtMost, value),
        ast::ComparisonOp::Lt => (
            Cmp::AtMost,
            Amount::Difference {
                minuend: Box::new(value),
                subtrahend: Box::new(one()),
            },
        ),
        ast::ComparisonOp::Eq => (Cmp::Exactly, value),
    };
    Ok(kir::Cond::Compare {
        left: measure,
        cmp,
        right: value,
    })
}

/// The number a player's measure is compared with: fixed, the controller's
/// own count, or a sum of those.
fn player_test_value(amount: &ast::Amount, context: Context) -> Result<Amount, Failure> {
    match amount {
        ast::Amount::Fixed(number) if number.value >= 0 => Ok(Amount::fixed(number.value)),
        ast::Amount::Count(count) => {
            let counted = lower_count(count, context)?;
            let Amount::Count {
                set: SetExpr::Matching { zone, filter },
            } = &counted
            else {
                return Err(operand("player", "value:count"));
            };
            let yours = match zone {
                kir::ZoneExpr::Hand { of } => of.is_you(),
                kir::ZoneExpr::Battlefield => filter
                    .0
                    .iter()
                    .any(|atom| matches!(atom, Atom::ControlledBy { player } if player.is_you())),
                _ => false,
            };
            if !yours {
                return Err(operand("player", "value:not_yours"));
            }
            Ok(counted)
        }
        ast::Amount::Plus(sum) => Ok(Amount::Sum {
            terms: vec![
                player_test_value(&sum.a, context)?,
                player_test_value(&sum.b, context)?,
            ],
        }),
        other => Err(operand("player", format!("value:{}", variant(other)))),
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
