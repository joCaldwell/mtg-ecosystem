//! Evaluated amounts, object stats, and past-step quantity reads.

use mtg_contracts::kir::{
    self, AbsentReason, Amount, Domain, Past, PlayerExpr, Pred, Ref, Resolved, SetExpr, Stat,
    StepRole, ZoneExpr,
};

use super::super::super::{Task, bound_number, bound_values, bound_votes};
use super::{measured_member, measured_object};
use crate::engine::{ObjectBefore, Quantity, Resolving, RulesTxn};

impl RulesTxn {
    #[inline]
    pub(in crate::engine::kir::control) fn evaluated_amount(
        &self,
        task: &Task,
        amount: &Amount,
    ) -> Result<Resolved<Quantity>, String> {
        evaluated_amount(self, task, amount)
    }

    #[inline]
    pub(in crate::engine) fn stat_of(
        &self,
        facts: &ObjectBefore,
        stat: mtg_contracts::kir::Stat,
    ) -> Quantity {
        stat_of(self, facts, stat)
    }

    /// CR 608.2h: a resolving kernel amount's read of a referenced object's
    /// stat (the paid cost object, the event object), current in its expected
    /// zone, else last known, as the evaluated reader measures it. An event
    /// object it can't read gives 0; a missing cost result is an error.
    #[inline]
    pub(in crate::engine::kir) fn measured_stat(
        &self,
        frame: &Resolving,
        object: &Ref,
        stat: mtg_contracts::kir::Stat,
    ) -> Result<Quantity, String> {
        measured_stat(self, frame, object, stat)
    }
}

/// The earlier step whose objects `amount` measures one by one.
fn measured_past(amount: &Amount) -> Option<(u32, Option<&ZoneExpr>, &Pred)> {
    let set = match amount {
        Amount::Total { set, .. } | Amount::Distinct { set, .. } => set,
        amount => amount.greatest_stat()?.0,
    };
    match set {
        SetExpr::Past {
            of: Past::Kept { id },
            reached,
            filter,
        } => Some((*id, reached.as_ref(), filter)),
        _ => None,
    }
}

fn evaluated_zone_count(
    txn: &RulesTxn,
    frame: &Resolving,
    task: &Task,
    zone: &ZoneExpr,
    of: &PlayerExpr,
    filter: &Pred,
) -> Result<Resolved<Quantity>, String> {
    let owner = match txn.measured_player(task, of)? {
        Resolved::Present(owner) => owner,
        Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
    };
    let count = if matches!(zone, ZoneExpr::Hand { .. }) {
        txn.player_hand_count(owner)
    } else {
        txn.count_graveyard(
            owner,
            txn.entry(frame.stack_id)?.controller,
            &bound_values(task, filter)?,
        )
    };
    Ok(Resolved::Present(Quantity::from(
        i64::try_from(count).map_err(|_| "zone count exceeds object limit")?,
    )))
}

fn evaluated_greatest_over_players(
    txn: &RulesTxn,
    task: &Task,
    var: u32,
    players: &PlayerExpr,
    of: &Amount,
) -> Result<Resolved<Quantity>, String> {
    let players = match txn.evaluated_players(task, players)? {
        Resolved::Present(players) => players,
        Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
    };
    let mut greatest = Quantity::zero();
    for player in players {
        match txn.evaluated_amount(&task.with_player(var, player)?, of)? {
            Resolved::Present(value) => greatest = greatest.max(value),
            Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
        }
    }
    Ok(Resolved::Present(greatest))
}

fn evaluated_sum(
    txn: &RulesTxn,
    task: &Task,
    terms: &[Amount],
) -> Result<Resolved<Quantity>, String> {
    let mut sum = Quantity::zero();
    // A term's absence (an illegal target's stat) is the sum's.
    for term in terms {
        match txn.evaluated_amount(task, term)? {
            Resolved::Present(value) => sum.add(&value),
            absent @ Resolved::Absent(_) => return Ok(absent),
        }
    }
    Ok(Resolved::Present(sum))
}

fn evaluated_difference(
    txn: &RulesTxn,
    task: &Task,
    minuend: &Amount,
    subtrahend: &Amount,
) -> Result<Resolved<Quantity>, String> {
    match (
        txn.evaluated_amount(task, minuend)?,
        txn.evaluated_amount(task, subtrahend)?,
    ) {
        (Resolved::Present(mut left), Resolved::Present(right)) => {
            left.subtract(&right);
            Ok(Resolved::Present(left))
        }
        (absent @ Resolved::Absent(_), _) | (_, absent @ Resolved::Absent(_)) => Ok(absent),
    }
}

fn evaluated_measured_past(
    txn: &RulesTxn,
    task: &Task,
    amount: &Amount,
    id: u32,
    reached: Option<&ZoneExpr>,
    filter: &Pred,
) -> Result<Resolved<Quantity>, String> {
    let members = match txn.result_facts(task, id, filter, reached)? {
        Resolved::Present(members) => members,
        Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
    };
    let value = match amount {
        Amount::Total { stat, .. } => {
            let mut total = Quantity::zero();
            for facts in &members {
                total.add(&stat_of(txn, facts, *stat));
            }
            total
        }
        Amount::Distinct { characteristic, .. } => crate::engine::effects::distinct_values(
            *characteristic,
            members.iter().map(|facts| &facts.characteristics),
        )?,
        greatest => {
            let (_, stat) = greatest.greatest_stat().ok_or("no greatest value")?;
            (members.iter())
                .map(|facts| stat_of(txn, facts, stat))
                .max()
                .unwrap_or_default()
        }
    };
    Ok(Resolved::Present(value))
}

fn evaluated_distinct_battlefield(
    txn: &RulesTxn,
    task: &Task,
    zone: &ZoneExpr,
    filter: &Pred,
    characteristic: kir::DistinctCharacteristic,
) -> Result<Resolved<Quantity>, String> {
    match txn.evaluated_set(task, zone, filter)? {
        Resolved::Present(objects) => {
            let members = objects
                .into_iter()
                .map(|object| txn.characteristics(object))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(Resolved::Present(crate::engine::effects::distinct_values(
                characteristic,
                &members,
            )?))
        }
        Resolved::Absent(reason) => Ok(Resolved::Absent(reason)),
    }
}

fn evaluated_amount(
    txn: &RulesTxn,
    task: &Task,
    amount: &Amount,
) -> Result<Resolved<Quantity>, String> {
    let frame = txn.kernel_root()?;
    let value = match amount {
        Amount::Var {
            of: Ref::BoundVar { id },
        } => bound_number(task, *id)?,
        // CR 701.38a: the votes a finished vote's word received.
        Amount::Votes { var, word } => bound_votes(task, *var, *word)?,
        // CR 608.2d: read only per recipient (`recipient_amount`).
        Amount::Share { .. } => return Err("divided share outside its recipient".into()),
        Amount::Var {
            of: Ref::EventAmount,
        } => match txn
            .entry(frame.stack_id)?
            .kind
            .event_binding()?
            .role_amount(kir::EventAmountRole::Occurrence)
        {
            Some(amount) => amount.clone(),
            None => return Ok(Resolved::Absent(AbsentReason::NoEventMember)),
        },
        Amount::Count {
            set:
                SetExpr::Matching {
                    zone: zone @ ZoneExpr::Battlefield,
                    filter,
                },
        } => match txn.evaluated_set(task, zone, filter)? {
            Resolved::Present(objects) => Quantity::from(objects.len() as i64),
            Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
        },
        Amount::Count {
            set:
                SetExpr::Matching {
                    zone: zone @ (ZoneExpr::Hand { of } | ZoneExpr::Graveyard { of }),
                    filter,
                },
        } => return evaluated_zone_count(txn, frame, task, zone, of, filter),
        // CR 608.2h, 701.39a: the greatest or least current stat among the
        // matching permanents, signed (CR 107.1b); zero when none match,
        // which a choice over the same set never acts on.
        extreme @ (Amount::Greatest { .. } | Amount::Least { .. })
            if let Some((
                extremum,
                SetExpr::Matching {
                    zone: zone @ ZoneExpr::Battlefield,
                    filter,
                },
                stat,
            )) = extreme.extremum_stat() =>
        {
            match txn.evaluated_set(task, zone, filter)? {
                Resolved::Present(objects) => txn.extreme_stat(objects, stat, extremum)?,
                Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
            }
        }
        // CR 608.2h: the greatest value of `of` with each player bound in
        // turn as `var`; zero when no player is denoted.
        Amount::Greatest {
            var,
            over: Domain::Players { players, .. },
            of,
        } => return evaluated_greatest_over_players(txn, task, *var, players, of),
        Amount::CountersOn {
            object: Ref::Target { slot },
            counter,
        } => {
            if frame.legal_targets.get(*slot as usize) != Some(&true) {
                return Ok(Resolved::Absent(AbsentReason::IllegalTarget));
            }
            txn.kernel_target_facts(frame, *slot)?
                .counter_balance(counter.as_ref())
        }
        Amount::CountersOn { object, counter } => {
            let Some(facts) = measured_object(txn, frame, Some(task), object)? else {
                return Ok(Resolved::Absent(AbsentReason::NoEventMember));
            };
            facts.counter_balance(counter.as_ref())
        }
        // CR 107.1b: arithmetic stays signed until the verb reads it.
        Amount::Sum { terms } => return evaluated_sum(txn, task, terms),
        Amount::Difference {
            minuend,
            subtrahend,
        } => return evaluated_difference(txn, task, minuend, subtrahend),
        Amount::Times { factor, of } => {
            let Resolved::Present(mut value) = txn.evaluated_amount(task, of)? else {
                return Ok(Resolved::Absent(AbsentReason::NotPerformed));
            };
            value.multiply(factor);
            value
        }
        // CR 107.1a: the printed rounding of an exact half or third.
        Amount::Fraction {
            of,
            divisor,
            round_up,
        } => {
            let Resolved::Present(value) = txn.evaluated_amount(task, of)? else {
                return Ok(Resolved::Absent(AbsentReason::NotPerformed));
            };
            value.divided(*divisor, *round_up)
        }
        Amount::Var {
            of:
                Ref::Past {
                    of: Past::Kept { id },
                    role: StepRole::Amount,
                    ..
                },
        } => {
            let Some(amount) = txn
                .kept_result(task, *id)?
                .and_then(|result| result.amount.clone())
            else {
                return Ok(Resolved::Absent(AbsentReason::NotPerformed));
            };
            amount
        }
        // CR 608.2h, 701.20a: the cards an earlier step showed, read where
        // they still are.
        Amount::Total {
            set:
                SetExpr::Revealed {
                    var,
                    filter,
                    except,
                },
            stat,
        } => {
            let mut total = Quantity::zero();
            for card in txn.revealed_objects(task, *var, filter, *except)? {
                total.add(&stat_of(txn, &txn.object_before(card)?, *stat));
            }
            total
        }
        // CR 202.3, 208.1, 608.2h: the total or greatest value, or the
        // distinct ones, among an earlier step's objects.
        amount if let Some((id, reached, filter)) = measured_past(amount) => {
            return evaluated_measured_past(txn, task, amount, id, reached, filter);
        }
        Amount::StatOf {
            object: Ref::Target { slot },
            stat,
        } => {
            if frame.legal_targets.get(*slot as usize) != Some(&true) {
                return Ok(Resolved::Absent(AbsentReason::IllegalTarget));
            }
            let facts = txn.kernel_target_facts(frame, *slot)?;
            match stat {
                Stat::ManaValue => facts.mana_value().clone(),
                Stat::Power => facts.power().cloned().unwrap_or_default(),
                Stat::Toughness => facts.toughness().cloned().unwrap_or_default(),
            }
        }
        // CR 202.3e: a spell's mana value counts its X while on the stack.
        Amount::StatOf {
            object:
                Ref::EventObject {
                    role: kir::EventObjectRole::CastSpell,
                },
            stat: Stat::ManaValue,
        } => txn.entry(frame.stack_id)?.kind.cast_mana_value()?,
        // CR 105.2, 202.2, 608.2h: the object's colours after continuous
        // effects, as it is now in its expected zone, else as it last
        // existed there; never as it was when the event happened.
        Amount::Distinct {
            set: SetExpr::One { object },
            characteristic,
        } => {
            let Some(facts) = measured_object(txn, frame, Some(task), object)? else {
                return Ok(Resolved::Absent(AbsentReason::NoEventMember));
            };
            crate::engine::effects::distinct_values(
                *characteristic,
                std::iter::once(&facts.characteristics),
            )?
        }
        // CR 105.2, 608.2h: the colours among the permanents the set
        // matches as the step is performed, each after continuous effects.
        Amount::Distinct {
            set:
                SetExpr::Matching {
                    zone: zone @ ZoneExpr::Battlefield,
                    filter,
                },
            characteristic,
        } => return evaluated_distinct_battlefield(txn, task, zone, filter, *characteristic),
        Amount::StatOf {
            object:
                Ref::Past {
                    of: Past::Kept { id },
                    ..
                },
            stat: Stat::ManaValue,
        } if let Some(value) =
            (txn.taken_entry(frame, *id)?).and_then(|taken| taken.mana_value()) =>
        {
            value.clone()
        }
        // CR 701.17d: when a replacement effect made one card into several,
        // the value is the sum of their answers.
        Amount::StatOf {
            object:
                Ref::Past {
                    of: Past::Kept { id },
                    role: StepRole::Objects,
                    side,
                },
            stat,
        } => {
            let Some(result) = txn.kept_result(task, *id)? else {
                return Ok(Resolved::Absent(AbsentReason::NoEventMember));
            };
            let mut sum = None;
            for member in &result.objects {
                if let Some(facts) = measured_member(txn, member, *side)? {
                    (sum.get_or_insert_with(Quantity::zero)).add(&stat_of(txn, &facts, *stat));
                }
            }
            match sum {
                Some(sum) => sum,
                None => return Ok(Resolved::Absent(AbsentReason::NoEventMember)),
            }
        }
        Amount::StatOf { object, stat } => {
            let Some(facts) = measured_object(txn, frame, Some(task), object)? else {
                return Ok(Resolved::Absent(AbsentReason::NoEventMember));
            };
            stat_of(txn, &facts, *stat)
        }
        Amount::Count { set }
            if !matches!(
                set,
                SetExpr::Matching {
                    zone: ZoneExpr::Hand { .. } | ZoneExpr::Graveyard { .. },
                    ..
                }
            ) =>
        {
            match txn.counted_objects(task, set)? {
                Resolved::Present(objects) => Quantity::from(objects.len() as i64),
                Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
            }
        }
        // CR 102.2-102.3, 800.4a: the players of the set still in the game,
        // and those who left whom the turn's history still places in it.
        Amount::CountPlayers { players } => match txn.evaluated_players(task, players)? {
            Resolved::Present(live) => {
                Quantity::from((live.len() + txn.departed_members(task, players)?) as i64)
            }
            Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
        },
        Amount::LifeOf { player } => {
            let player = match txn.measured_player(task, player)? {
                Resolved::Present(player) => &txn.state.rules.players[player.0 as usize],
                Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
            };
            player
                .last_known
                .as_ref()
                .map_or(&player.life, |last| &last.life)
                .clone()
        }
        // CR 122.1: the counters a player has, or a group's added together;
        // one who has left has none.
        Amount::PlayerCounters { player, counter } if player.is_group() => {
            match txn.evaluated_players(task, player)? {
                Resolved::Present(players) => txn.player_counter_sum(&players, *counter),
                Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
            }
        }
        Amount::PlayerCounters { player, counter } => match txn.measured_player(task, player)? {
            Resolved::Present(player) => txn.player_counter_total(player, *counter),
            Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
        },
        _ => txn.kernel_amount(frame, amount)?,
    };
    Ok(Resolved::Present(value))
}

fn measured_stat(
    txn: &RulesTxn,
    frame: &Resolving,
    object: &Ref,
    stat: mtg_contracts::kir::Stat,
) -> Result<Quantity, String> {
    use mtg_contracts::kir::Stat;
    if let (
        Ref::EventObject {
            role: kir::EventObjectRole::CastSpell,
        },
        Stat::ManaValue,
    ) = (object, stat)
    {
        return txn.entry(frame.stack_id)?.kind.cast_mana_value();
    }
    let Some(facts) = measured_object(txn, frame, None, object)? else {
        return Ok(Quantity::zero());
    };
    Ok(stat_of(txn, &facts, stat))
}

/// The one read of a measured object's stat, for kernel and evaluated amounts.
fn stat_of(txn: &RulesTxn, facts: &ObjectBefore, stat: mtg_contracts::kir::Stat) -> Quantity {
    use mtg_contracts::kir::Stat;
    match stat {
        Stat::Power => facts.characteristics.power.clone().unwrap_or_default(),
        Stat::Toughness => facts.characteristics.toughness.clone().unwrap_or_default(),
        Stat::ManaValue => txn.mana_value_of(facts.object, &facts.characteristics),
    }
}
