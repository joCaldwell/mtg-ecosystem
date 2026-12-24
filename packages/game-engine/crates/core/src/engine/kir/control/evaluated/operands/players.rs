//! Denoted, live, and measured players, plus entry-attack player reads.

use std::collections::BTreeSet;

use mtg_contracts::kir::{
    self, AbsentReason, Amount, Cond, Past, PlayerExpr, Ref, Resolved, StepRole,
};

use super::super::super::Task;
use super::measured_object;
use crate::engine::{
    AttackDefender, EntryAttack, PlayerId, Quantity, Resolving, RulesTxn, StackInstance, TargetUse,
    condition, history_query,
};

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn denoted_players(
        &self,
        task: &Task,
        player: &PlayerExpr,
    ) -> Result<Resolved<Vec<PlayerId>>, String> {
        denoted_players(self, task, player)
    }

    #[inline]
    pub(in crate::engine::kir::control::evaluated) fn evaluated_players(
        &self,
        task: &Task,
        player: &PlayerExpr,
    ) -> Result<Resolved<Vec<PlayerId>>, String> {
        evaluated_players(self, task, player)
    }

    /// CR 800.4i: how many players who have left the game a counted group still
    /// includes, because its test is something that happened to them this turn.
    #[inline]
    pub(in crate::engine::kir::control) fn departed_members(
        &self,
        task: &Task,
        players: &PlayerExpr,
    ) -> Result<usize, String> {
        departed_members(self, task, players)
    }

    // CR 608.2b, 800.4i: a reference still denotes a player who was a legal
    // target at resolution start. Information reads can use departure LKI.
    #[inline]
    pub(in crate::engine::kir::control) fn measured_player(
        &self,
        task: &Task,
        player: &PlayerExpr,
    ) -> Result<Resolved<PlayerId>, String> {
        measured_player(self, task, player)
    }

    /// CR 508.4, 608.2h: what an entrant put onto the battlefield attacking
    /// attacks, read as the step is performed.
    #[inline]
    pub(in crate::engine::kir::control) fn evaluated_entry_attack(
        &self,
        task: &Task,
        attack: Option<&mtg_contracts::kir::AttackEntry>,
    ) -> Result<Option<EntryAttack>, String> {
        evaluated_entry_attack(self, task, attack)
    }
}

fn denoted_players(
    txn: &RulesTxn,
    task: &Task,
    player: &PlayerExpr,
) -> Result<Resolved<Vec<PlayerId>>, String> {
    denoted_players_in_frame(txn, txn.kernel_root()?, Some(task), player)
}

impl RulesTxn {
    /// CR 113.7a, 607.2d, 608.2c-h: the value an enclosing choice named, or
    /// the source did, read from it as it is now, or last was.
    pub(in crate::engine::kir::control) fn named_value(
        &self,
        task: &Task,
        of: &Ref,
    ) -> Result<Option<kir::PickedValue>, String> {
        self.value_in_frame(self.kernel_root()?, Some(task), of)
    }

    /// [`Self::named_value`] of the resolution `frame`, at `task` if it has
    /// come to one.
    pub(in crate::engine) fn value_in_frame(
        &self,
        frame: &Resolving,
        task: Option<&Task>,
        of: &Ref,
    ) -> Result<Option<kir::PickedValue>, String> {
        let Some(link) = of.answer_link() else {
            return Ok(task.and_then(|task| task.answer(of)).cloned());
        };
        let entry = self.entry(frame.stack_id)?;
        Ok(self.source_facts(entry)?.kept().value(link).cloned())
    }

    /// CR 608.2h: `is` as an effect of the resolution `frame` saves it, with
    /// each answer it reads in its place.
    pub(in crate::engine) fn told_in_frame(
        &self,
        frame: &Resolving,
        task: Option<&Task>,
        is: &kir::Pred,
    ) -> Result<kir::Pred, String> {
        is.answered(&mut |of| self.value_in_frame(frame, task, of).map(Some))
    }
}

fn denoted_player_is(
    txn: &RulesTxn,
    frame: &Resolving,
    task: Option<&Task>,
    entry: &StackInstance,
    who: &Ref,
) -> Result<Resolved<Vec<PlayerId>>, String> {
    let players = match who {
        Ref::Controller { .. } => vec![entry.controller],
        Ref::BoundVar { id } => task
            .and_then(|task| task.players(*id))
            .ok_or("missing kernel player binding")?
            .into_owned(),
        Ref::ActivePlayer => txn.state.rules.active.into_iter().collect(),
        // CR 113.7a, 607.2d, 608.2h: the player the source chose last, read
        // from it as it is now, or last was.
        who if let Some(link) = who.answer_link() => {
            let Some(player) = txn.source_facts(entry)?.kept().player(link) else {
                return Ok(Resolved::Absent(AbsentReason::NotChosen));
            };
            vec![player]
        }
        Ref::EventPlayer { role } => {
            // CR 603.2, 508.5: the attack on an enchanted player records
            // the attacking player in the occurrence's binding.
            let player = entry
                .kind
                .event_binding()?
                .role_player(*role)
                .filter(|player| {
                    *role != kir::EventPlayerRole::AttackingOpponent || *player != entry.controller
                });
            let Some(player) = player else {
                return Ok(Resolved::Absent(AbsentReason::NoEventMember));
            };
            vec![player]
        }
        // CR 702.174k, 800.4d: a chosen opponent who left gets nothing.
        Ref::ChosenOpponent => match history_query::chosen_opponent(txn, entry)? {
            None => return Ok(Resolved::Absent(AbsentReason::NotChosen)),
            Some(player) if !txn.is_live(player) => {
                return Ok(Resolved::Absent(AbsentReason::DepartedPlayer));
            }
            Some(player) => vec![player],
        },
        Ref::Target { slot, member } => {
            let Some(player) = entry.targets.player(TargetUse::of(slot, member)) else {
                return Ok(Resolved::Absent(AbsentReason::NotChosen));
            };
            if !frame.legal(TargetUse::of(slot, member)) {
                return Ok(Resolved::Absent(AbsentReason::IllegalTarget));
            }
            vec![player]
        }
        Ref::Past {
            of: Past::Cost,
            role: StepRole::Player,
            ..
        } => {
            let facts = txn
                .paid_cost_object(entry)
                .ok_or("missing paid cost result")?;
            vec![facts.controller]
        }
        Ref::Past {
            of: Past::Kept { id },
            ..
        } => {
            let task = task.ok_or("player step result requires a resolving task")?;
            let Some(result) = txn.kept_result(task, *id)? else {
                return Ok(Resolved::Absent(AbsentReason::NotPerformed));
            };
            result.players.clone()
        }
        _ => return Err("kernel player expression has no audited evaluation".into()),
    };
    Ok(Resolved::Present(players))
}

fn denoted_player_of(
    txn: &RulesTxn,
    frame: &Resolving,
    task: Option<&Task>,
    player: &PlayerExpr,
) -> Result<Resolved<Vec<PlayerId>>, String> {
    let players = match player {
        PlayerExpr::ControllerOf {
            object: Ref::EventStackObject,
        } => {
            vec![txn.event_stack_controller(frame.stack_id)?]
        }
        // CR 603.7c, 608.2h: a taken stack target is read only as the
        // controller it had.
        PlayerExpr::ControllerOf {
            object:
                Ref::Past {
                    of: Past::Kept { id },
                    ..
                },
        } if let Some(taken) = txn.taken_entry(frame, *id)?
            && taken.members().next().is_none() =>
        {
            taken.players().to_vec()
        }
        PlayerExpr::OwnerOf {
            object: Ref::BoundVar { id },
        } => {
            let objects = task
                .and_then(|task| task.objects(*id))
                .ok_or("missing owner binding")?;
            // CR 108.3: the card's owner is fixed even if the object leaves
            // during an entry choice. Move membership is checked separately.
            // CR 608.2f: an owner of several bound cards acts once.
            let owners = objects
                .iter()
                .map(|object| txn.state.rules.cards.get(&object.card).map(|c| c.owner))
                .collect::<Option<BTreeSet<_>>>()
                .ok_or("missing owned card")?;
            txn.apnap_seats().filter(|p| owners.contains(p)).collect()
        }
        PlayerExpr::OwnerOf {
            object: Ref::EventObject { role },
        } => {
            let binding = txn.entry(frame.stack_id)?.kind.event_binding()?;
            let Some(owner) = binding.owner(*role) else {
                return Ok(Resolved::Absent(AbsentReason::NoEventMember));
            };
            vec![owner]
        }
        // CR 108.3, 608.2b: each owner of a group's legal picks.
        PlayerExpr::OwnerOf {
            object: Ref::Target { slot, member: None },
        } if (txn.entry(frame.stack_id)?.targets.group(*slot)).len() > 1 => {
            let picks = txn.legal_kernel_object_targets(frame, &[*slot])?;
            let owners = (picks.iter())
                .map(|object| txn.state.rules.cards.get(&object.card).map(|c| c.owner))
                .collect::<Option<BTreeSet<_>>>()
                .ok_or("missing owned card")?;
            if owners.is_empty() {
                return Ok(Resolved::Absent(AbsentReason::IllegalTarget));
            }
            txn.apnap_seats().filter(|p| owners.contains(p)).collect()
        }
        PlayerExpr::ControllerOf { object } | PlayerExpr::OwnerOf { object } => {
            let owner = matches!(player, PlayerExpr::OwnerOf { .. });
            if let Ref::Target { slot, member } = object {
                let at = TargetUse::of(slot, member);
                // CR 601.2c: "up to" targets may leave a pick unchosen.
                // CR 108.4: a targeted player has no controller.
                let targets = &txn.entry(frame.stack_id)?.targets;
                if targets.pick(at).is_none() || targets.player(at).is_some() {
                    return Ok(Resolved::Absent(AbsentReason::NotChosen));
                }
                if !frame.legal(at) {
                    return Ok(Resolved::Absent(AbsentReason::IllegalTarget));
                }
                let target = txn.kernel_target_facts(frame, at)?;
                vec![if owner {
                    target.object().ok_or("missing target object facts")?.owner
                } else {
                    target.controller()
                }]
            } else {
                let Some(facts) = measured_object(txn, frame, task, object)? else {
                    return Ok(Resolved::Absent(AbsentReason::NoEventMember));
                };
                vec![if owner { facts.owner } else { facts.controller }]
            }
        }
        _ => return Err("kernel player expression has no audited evaluation".into()),
    };
    Ok(Resolved::Present(players))
}

pub(in crate::engine) fn denoted_players_in_frame(
    txn: &RulesTxn,
    frame: &Resolving,
    task: Option<&Task>,
    player: &PlayerExpr,
) -> Result<Resolved<Vec<PlayerId>>, String> {
    let entry = txn.entry(frame.stack_id)?;
    let players = match player {
        PlayerExpr::Is { who } => return denoted_player_is(txn, frame, task, entry, who),
        PlayerExpr::EachPlayer => txn.apnap_players(),
        PlayerExpr::OpponentsOf { player } => {
            match denoted_players_in_frame(txn, frame, task, player)? {
                Resolved::Present(players) => match players.as_slice() {
                    [player] => txn
                        .apnap_players()
                        .into_iter()
                        .filter(|other| other != player)
                        .collect(),
                    [] => Vec::new(),
                    _ => return Err("opponents require one reference player".into()),
                },
                Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
            }
        }
        PlayerExpr::Union { members } => {
            let mut present = false;
            let mut absent = None;
            let mut union = Vec::new();
            for member in members {
                match denoted_players_in_frame(txn, frame, task, member)? {
                    Resolved::Present(players) => {
                        present = true;
                        union.extend(players);
                    }
                    Resolved::Absent(reason) => {
                        absent.get_or_insert(reason);
                    }
                }
            }
            if !present {
                return Ok(Resolved::Absent(absent.ok_or("empty union of players")?));
            }
            txn.apnap_seats().filter(|p| union.contains(p)).collect()
        }
        PlayerExpr::Where {
            players,
            var,
            condition,
        } => {
            let players = match denoted_players_in_frame(txn, frame, task, players)? {
                Resolved::Present(players) => players,
                Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
            };
            let task = task.ok_or("player filter requires a resolving task")?;
            let mut selected = Vec::new();
            for player in players {
                if txn.evaluate_condition(
                    &condition::CondCtx::Resolution {
                        task: &task.with_player(*var, player)?,
                    },
                    condition,
                )? {
                    selected.push(player);
                }
            }
            selected
        }
        PlayerExpr::ControllerOf { .. } | PlayerExpr::OwnerOf { .. } => {
            return denoted_player_of(txn, frame, task, player);
        }
    };
    Ok(Resolved::Present(players))
}

fn evaluated_players(
    txn: &RulesTxn,
    task: &Task,
    player: &PlayerExpr,
) -> Result<Resolved<Vec<PlayerId>>, String> {
    if let Some(members) = txn.player_action_members(task)? {
        let mut players = BTreeSet::new();
        for (_, member) in members {
            if let Resolved::Present(resolved) = txn.evaluated_players(&member, player)? {
                players.extend(resolved);
            }
        }
        return Ok(Resolved::Present(
            txn.apnap_seats()
                .filter(|seat| players.contains(seat))
                .collect(),
        ));
    }
    let mut players = match txn.denoted_players(task, player)? {
        Resolved::Present(players) => players,
        Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
    };
    if !players.is_empty() {
        players.retain(|player| txn.is_live(*player));
        if players.is_empty() {
            return Ok(Resolved::Absent(AbsentReason::DepartedPlayer));
        }
    }
    Ok(Resolved::Present(players))
}

fn departed_members(txn: &RulesTxn, task: &Task, players: &PlayerExpr) -> Result<usize, String> {
    let mut count = 0;
    if let PlayerExpr::Where {
        players: group,
        var,
        condition,
    } = players
        && let Cond::Compare {
            left: Amount::History { .. },
            cmp: mtg_contracts::kir::Cmp::AtLeast,
            right: Amount::Fixed { value },
        } = condition.as_ref()
        && *value > Quantity::default()
        && (group.is_opponents_of_you() || **group == PlayerExpr::EachPlayer)
    {
        let you = txn.entry(txn.kernel_root()?.stack_id)?.controller;
        for seat in txn.apnap_seats() {
            if !txn.is_live(seat)
                && (seat != you || **group == PlayerExpr::EachPlayer)
                && txn.condition(&task.with_player(*var, seat)?, condition)?
            {
                count += 1;
            }
        }
    }
    Ok(count)
}

/// CR 508.4a: a named player that denotes nothing gives no attack. CR
/// 702.49c, 506.4c: "the same as" the creature a cost returned reads its
/// recorded attack; one not attacking, or whose planeswalker was removed
/// from combat, gives none.
fn evaluated_entry_attack(
    txn: &RulesTxn,
    task: &Task,
    attack: Option<&mtg_contracts::kir::AttackEntry>,
) -> Result<Option<EntryAttack>, String> {
    use mtg_contracts::kir::AttackEntry;
    let defender = |defender| Some(EntryAttack::Defender { defender });
    Ok(match attack {
        None => None,
        Some(AttackEntry::Chosen { player: None }) => Some(EntryAttack::Chosen { player: None }),
        Some(AttackEntry::Chosen {
            player: Some(player),
        }) => match measured_player(txn, task, &PlayerExpr::Is { who: *player })? {
            Resolved::Present(player) => Some(EntryAttack::Chosen {
                player: Some(player),
            }),
            Resolved::Absent(_) => None,
        },
        Some(AttackEntry::Player { player }) => {
            match measured_player(txn, task, &PlayerExpr::Is { who: *player })? {
                Resolved::Present(player) => defender(AttackDefender {
                    player,
                    planeswalker: None,
                }),
                Resolved::Absent(_) => None,
            }
        }
        Some(AttackEntry::SameAs {
            object:
                Ref::Past {
                    of: Past::Cost,
                    role: StepRole::Objects,
                    ..
                },
        }) => {
            let entry = txn.entry(txn.kernel_root()?.stack_id)?;
            txn.paid_cost_attack(entry).and_then(defender)
        }
        Some(AttackEntry::SameAs { .. }) => return Err("unaudited attack-like object".into()),
    })
}

fn measured_player(
    txn: &RulesTxn,
    task: &Task,
    player: &PlayerExpr,
) -> Result<Resolved<PlayerId>, String> {
    match denoted_players_in_frame(txn, txn.kernel_root()?, Some(task), player)? {
        Resolved::Present(players) => match players.as_slice() {
            [player] => Ok(Resolved::Present(*player)),
            [] => Ok(Resolved::Absent(AbsentReason::NoMatchingPlayer)),
            _ => Err("player measure requires one player".into()),
        },
        Resolved::Absent(reason) => Ok(Resolved::Absent(reason)),
    }
}
