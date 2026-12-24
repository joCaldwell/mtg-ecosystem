//! Nested continuous effects, play permissions, and nested resolution effects.

use mtg_contracts::Keyword;
use mtg_contracts::kir::{
    Amount, Change, ChangeOp, ColorsValue, Evaluated, Fixed, Lasting, PickedValue, PlayerExpr, Ref,
    Resolved, SetExpr, SubtypeFamily, SubtypesValue, Verb, ZoneExpr,
};

use super::super::super::{Task, attach};
use super::{battlefield_result, result_zone};
use crate::engine::{
    InstructionOutcome, ObjectId, ResolvedChange, ResolvedEffectKind, RulesTxn, day_night,
    emptying, replacement, turns,
};

impl RulesTxn {
    #[inline]
    pub(in crate::engine::kir::control::evaluated) fn grant_play(
        &mut self,
        task: Task,
        operands: Evaluated<'_>,
        block: u32,
    ) -> Result<(), String> {
        grant_play(self, task, operands, block)
    }

    /// CR 611.2a-c, 613.1, 400.7: the continuous effect a step inside an
    /// evaluated program creates. A bound pool names the exact successors
    /// still in their recorded public zone; a matching set, as one member
    /// of an enclosing `ForEach`, captures the objects present as the step
    /// is performed. With no recipient it creates nothing.
    #[inline]
    pub(in crate::engine) fn nested_continuous_kind(
        &self,
        task: &Task,
        verb: &Verb,
    ) -> Result<Option<ResolvedEffectKind>, String> {
        nested_continuous_kind(self, task, verb)
    }

    #[inline]
    pub(in crate::engine) fn nested_continuous(
        &mut self,
        task: Task,
        verb: &Verb,
        block: u32,
    ) -> Result<(), String> {
        nested_continuous(self, task, verb, block)
    }

    #[inline]
    pub(in crate::engine) fn nested_effect(
        &mut self,
        task: Task,
        verb: &Verb,
        block: u32,
    ) -> Result<(), String> {
        nested_effect(self, task, verb, block)
    }

    #[inline]
    pub(in crate::engine) fn nested_add_phases(
        &mut self,
        task: Task,
        phases: &[mtg_contracts::kir::PhaseKind],
    ) -> Result<(), String> {
        nested_add_phases(self, task, phases)
    }

    #[inline]
    pub(in crate::engine) fn nested_set_day_night(
        &mut self,
        task: Task,
        to: mtg_contracts::kir::DayNight,
        block: u32,
    ) -> Result<(), String> {
        nested_set_day_night(self, task, to, block)
    }

    #[inline]
    pub(in crate::engine) fn nested_add_turns(
        &mut self,
        task: Task,
        player: &PlayerExpr,
        count: u32,
    ) -> Result<(), String> {
        nested_add_turns(self, task, player, count)
    }

    #[inline]
    pub(in crate::engine) fn nested_lose_mana(
        &mut self,
        task: Task,
        player: &PlayerExpr,
        block: u32,
    ) -> Result<(), String> {
        nested_lose_mana(self, task, player, block)
    }

    #[inline]
    pub(in crate::engine) fn nested_game_result(
        &mut self,
        task: Task,
        player: &PlayerExpr,
        result: mtg_contracts::kir::PlayerResult,
        block: u32,
    ) -> Result<(), String> {
        nested_game_result(self, task, player, result, block)
    }

    #[inline]
    pub(in crate::engine) fn nested_add_skips(
        &mut self,
        task: Task,
        player: &PlayerExpr,
        skip: turns::NewSkip,
    ) -> Result<(), String> {
        nested_add_skips(self, task, player, skip)
    }

    #[inline]
    pub(in crate::engine) fn nested_attach(
        &mut self,
        task: Task,
        what: Ref,
        to: Ref,
        block: u32,
    ) -> Result<(), String> {
        nested_attach(self, task, what, to, block)
    }
}

fn grant_play(
    txn: &mut RulesTxn,
    task: Task,
    operands: Evaluated<'_>,
    block: u32,
) -> Result<(), String> {
    use mtg_contracts::kir::PlayZone;
    let Evaluated::GrantPlay {
        what,
        action,
        holder,
        cost,
        spend,
        until,
    } = operands
    else {
        return Err("expected a play permission".into());
    };
    let zone = match what {
        SetExpr::Past {
            reached: Some(ZoneExpr::Exile),
            ..
        } => PlayZone::Exile,
        _ => PlayZone::OwnGraveyard,
    };
    let (mut objects, filter) = match what {
        // CR 611.2c: a rules change stays live, a granted ability captures
        // its recipients just like a targeted grant.
        SetExpr::Matching { filter, .. } if cost.is_none() => (vec![], Some(filter.clone())),
        _ => (
            match txn.evaluated_objects(&task, what)? {
                Resolved::Present(objects) => objects,
                Resolved::Absent(_) => vec![],
            },
            None,
        ),
    };
    // CR 111.7: a token that left the battlefield ceases to exist, so no
    // permission ever names one.
    objects.retain(|object| !txn.state.rules.tokens.contains_key(&object.card));
    objects.sort();
    objects.dedup();
    if objects.is_empty() && filter.is_none() {
        return txn.complete_evaluated(&task, None, [InstructionOutcome::Effect { actual: None }]);
    }
    let frame = txn.kernel_root()?.clone();
    let actual = txn.create_resolved_effect(
        (&frame, &task.path),
        ResolvedEffectKind::PlayPermission {
            zone,
            objects,
            filter,
            cost: cost.cloned(),
            spend,
            action,
            holder,
        },
        until,
        block,
    )?;
    txn.complete_evaluated(
        &task,
        None,
        [InstructionOutcome::Effect {
            actual: Some(actual),
        }],
    )
}

fn nested_continuous_targets(
    txn: &RulesTxn,
    task: &Task,
    what: &SetExpr,
    changes: &[Change],
) -> Result<Vec<ObjectId>, String> {
    let spell = txn.stack_spell_target(txn.kernel_root()?, what)?;
    let mut targets = match what {
        // CR 109.2b: the spell arm of a checked target.
        _ if spell.is_some() => spell.and_then(|spell| spell.source).into_iter().collect(),
        _ => match txn.evaluated_objects(task, what)? {
            Resolved::Present(objects) => objects,
            Resolved::Absent(_) => return Ok(Vec::new()),
        },
    };
    // CR 400.7, 611.2c, 702.26e: capture the current incarnation in
    // the result zone, otherwise a present permanent or targeted spell.
    let reached = match what {
        SetExpr::Past {
            reached: Some(reached),
            ..
        } => Some(result_zone(reached)?),
        _ => None,
    };
    targets.retain(|target| {
        txn.current(*target).is_ok_and(|o| match reached {
            Some(zone) => o.zone == zone && o.exiled_face_down.is_none(),
            None => {
                o.present_on_battlefield()
                    || spell.is_some_and(|spell| spell.source == Some(*target))
            }
        })
    });
    // CR 701.47a: "If it isn't a [subtype], it becomes a [subtype]" (amass's
    // bound Army): a member that already has every added subtype gets no
    // effect. A "[type] in addition" setter (CR 205.1b) shares this shape but
    // is never optional (`kir::optional_feasible`).
    let additions: Option<Vec<&String>> = changes
        .iter()
        .map(|change| match change {
            Change::Subtypes {
                op: ChangeOp::Add,
                family: SubtypeFamily::Creature,
                subtypes: SubtypesValue::Listed { subtypes },
            } => Some(subtypes),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()
        .map(|lists| lists.into_iter().flatten().collect());
    if let Some(subtypes) = additions {
        targets.retain(|target| {
            txn.characteristics(*target)
                .is_ok_and(|c| subtypes.iter().any(|subtype| !c.has_subtype(subtype)))
        });
    }
    targets.sort_unstable();
    targets.dedup();
    Ok(targets)
}

fn resolve_nested_change(
    txn: &RulesTxn,
    task: &Task,
    verb: &Verb,
    change: &Change,
    targets: &[ObjectId],
) -> Result<Option<ResolvedChange>, String> {
    Ok(Some(match change {
        // CR 108.3: each member's owner, whom the layer reads.
        Change::Controller {
            player: PlayerExpr::OwnerOf {
                object: Ref::Recipient,
            },
        } => ResolvedChange::Owners,
        Change::Controller { player } => {
            let [recipient] = txn.control_players(task, player)?[..] else {
                return Ok(None);
            };
            if !txn.is_live(recipient) {
                return Ok(None);
            }
            ResolvedChange::Controller { player: recipient }
        }
        // CR 608.2d, 608.2h: the colours the enclosing choice named, saved
        // as the effect begins.
        Change::Colors {
            op,
            colors: ColorsValue::Chosen { of },
        } => {
            let Some(PickedValue::Colors { colors }) = task.answer(of) else {
                return Err("missing chosen colors".into());
            };
            ResolvedChange::Colors {
                op: *op,
                colors: colors.clone(),
            }
        }
        // CR 608.2d, 608.2h: the type the enclosing choice named, saved
        // as the effect begins.
        Change::Subtypes {
            op,
            family,
            subtypes: SubtypesValue::Chosen { of },
        } => {
            let subtype =
                (task.answer(of).and_then(PickedValue::subtype)).ok_or("missing chosen subtype")?;
            ResolvedChange::Types {
                types: Change::Subtypes {
                    op: *op,
                    family: *family,
                    subtypes: SubtypesValue::list([subtype]),
                },
            }
        }
        // CR 608.2d, 105.4: the colour the enclosing choice named, saved
        // as its protection keyword.
        Change::ColorProtection {
            colors: ColorsValue::Chosen { of },
        } => {
            let Some(PickedValue::Colors { colors }) = task.answer(of) else {
                return Err("missing chosen colors".into());
            };
            ResolvedChange::AddKeywords {
                keywords: colors
                    .iter()
                    .map(|c| {
                        mtg_contracts::fixed_color_protection::keyword_for_color(*c)
                            .map(|keyword| Keyword::from(*keyword))
                            .ok_or("protection colour")
                    })
                    .collect::<Result<_, _>>()?,
            }
        }
        Change::QualityProtection { qualities }
            if qualities.iter().any(mtg_contracts::kir::Pred::reads_answer) =>
        {
            let told = |q: &mtg_contracts::kir::Pred| {
                q.answered(&mut |of| Ok::<_, String>(Some(task.answer(of).cloned())))
            };
            ResolvedChange::QualityProtection {
                qualities: qualities.iter().map(told).collect::<Result<_, _>>()?,
            }
        }
        Change::GrantAbility { .. } => ResolvedChange::GrantAbility {
            step: txn.grant_step(txn.kernel_root()?.stack_id, |step| step == verb)?,
        },
        // CR 608.2h, 611.2c: save a settled count as the effect begins.
        Change::PowerToughness { power, toughness } if !change.fixed_amounts() => {
            let delta = |amount: &Amount| {
                if let Some(value) = amount.as_fixed() {
                    return Ok(Some(value.clone()));
                }
                let (negated, count) = amount.sign_split();
                Ok::<_, String>(match txn.evaluated_amount(task, count)? {
                    Resolved::Present(count) => Some(
                        crate::engine::kir::exec::continuous::signed_delta(negated, count),
                    ),
                    Resolved::Absent(_) => None,
                })
            };
            match crate::engine::kir::exec::continuous::pump(txn, targets, power, toughness, delta)?
            {
                Some(pump) => pump,
                None => return Ok(None),
            }
        }
        // CR 107.1b, 611.2d, 613.4b: a base stat keeps its sign.
        Change::SetPowerToughness { power, toughness } => {
            let mut stats = [None, None];
            for (stat, amount) in stats.iter_mut().zip([power, toughness]) {
                let Some(amount) = amount else { continue };
                let Resolved::Present(value) = txn.evaluated_amount(task, amount)? else {
                    return Ok(None);
                };
                *stat = Some(value);
            }
            let [power, toughness] = stats;
            ResolvedChange::SetPowerToughness { power, toughness }
        }
        change => RulesTxn::fixed_resolved_change(change, targets.len())?
            .ok_or("nested continuous amount")?,
    }))
}

fn nested_continuous_kind(
    txn: &RulesTxn,
    task: &Task,
    verb: &Verb,
) -> Result<Option<ResolvedEffectKind>, String> {
    let Verb::Continuous(Lasting {
        hold: Fixed { what, .. },
        changes,
    }) = verb
    else {
        return Err("unexpected nested continuous effect".into());
    };
    let targets = nested_continuous_targets(txn, task, what, changes)?;
    if targets.is_empty() {
        return Ok(None);
    }
    if let [Change::Copy { of, exceptions }] = changes.as_slice() {
        let frame = txn.kernel_root()?;
        let original = txn.copied_original(frame, Some(task), of)?;
        let entry = txn.entry(frame.stack_id)?;
        return txn.copy_effect(&targets, original, exceptions, entry);
    }
    let mut resolved = Vec::with_capacity(changes.len());
    for change in changes {
        let Some(change) = resolve_nested_change(txn, task, verb, change, &targets)? else {
            return Ok(None);
        };
        resolved.push(change);
    }
    let announced_x = match changes.iter().any(RulesTxn::reads_announced_x) {
        true => txn.announced_x(txn.entry(txn.kernel_root()?.stack_id)?)?,
        false => None,
    };
    Ok(Some(ResolvedEffectKind::Continuous {
        targets,
        changes: resolved,
        announced_x,
    }))
}

fn nested_continuous(
    txn: &mut RulesTxn,
    task: Task,
    verb: &Verb,
    block: u32,
) -> Result<(), String> {
    let Some(kind) = txn.nested_continuous_kind(&task, verb)? else {
        return txn.complete_evaluated(&task, None, [InstructionOutcome::Effect { actual: None }]);
    };
    let Verb::Continuous(Lasting {
        hold: Fixed { until, .. },
        ..
    }) = verb
    else {
        return Err("unexpected nested continuous effect".into());
    };
    // CR 608.2c, 611.2c: the step's objects are the set the effect
    // captured ("them"), all on the battlefield as it begins.
    let targets = match &kind {
        ResolvedEffectKind::Continuous { targets, .. }
        | ResolvedEffectKind::Copy { targets, .. } => targets.as_slice(),
        _ => return Err("unexpected nested continuous effect".into()),
    };
    let result = battlefield_result(txn, targets)?;
    let frame = txn.kernel_root()?.clone();
    let actual = txn.create_resolved_effect((&frame, &task.path), kind, until, block)?;
    txn.complete_evaluated(
        &task,
        Some(result),
        [InstructionOutcome::Effect {
            actual: Some(actual),
        }],
    )
}

/// CR 506.4, 611.2, 614.1: a combat restriction, a resolving replacement or
/// an installed rule at a nested address, read as at top level from the instruction's
/// resolving frame. Its origin records the task's address; the checker
/// admits it only where each enclosing node performs it at most once.
fn nested_effect(txn: &mut RulesTxn, task: Task, verb: &Verb, block: u32) -> Result<(), String> {
    let frame = txn.kernel_root()?.clone();
    let (kinds, until) = match verb {
        // CR 608.2b, 611.2c: one restriction per legal member of a target
        // set, as at top level.
        Verb::SetCombatRules {
            affects,
            rules,
            until,
        } => (
            txn.combat_rule_kinds(&frame, Some(&task), affects, rules)?,
            until,
        ),
        Verb::InstallReplacement {
            replacement: rule,
            until,
        } => (
            replacement::installed(txn, &frame, Some(&task), rule)?,
            until,
        ),
        Verb::InstallRule { rule, until } => (
            txn.installed_rule_kinds(&frame, Some(&task), rule, until)?,
            until,
        ),
        _ => return Err("unexpected nested effect".into()),
    };
    if kinds.is_empty() {
        return txn.complete_evaluated(&task, None, [InstructionOutcome::Effect { actual: None }]);
    }
    let mut outcomes = Vec::with_capacity(kinds.len());
    for kind in kinds {
        let actual = txn.create_resolved_effect((&frame, &task.path), kind, until, block)?;
        outcomes.push(InstructionOutcome::Effect {
            actual: Some(actual),
        });
    }
    txn.complete_evaluated(&task, None, outcomes)
}

/// CR 500.8: "if you do, ... after this phase" or "after this main phase,
/// there is an additional combat phase".
fn nested_add_phases(
    txn: &mut RulesTxn,
    task: Task,
    phases: &[mtg_contracts::kir::PhaseKind],
) -> Result<(), String> {
    txn.add_phases(phases);
    txn.complete_evaluated(&task, None, [InstructionOutcome::Effect { actual: None }])
}

/// CR 732.1: "if it's night, it becomes day".
fn nested_set_day_night(
    txn: &mut RulesTxn,
    task: Task,
    to: mtg_contracts::kir::DayNight,
    block: u32,
) -> Result<(), String> {
    let cause = txn.instruction_cause(txn.kernel_root()?, block)?;
    day_night::set(txn, to, cause)?;
    txn.complete_evaluated(&task, None, [InstructionOutcome::Effect { actual: None }])
}

/// CR 500.7: "if you do, take an extra turn after this one".
fn nested_add_turns(
    txn: &mut RulesTxn,
    task: Task,
    player: &PlayerExpr,
    count: u32,
) -> Result<(), String> {
    if let Resolved::Present(players) = txn.evaluated_players(&task, player)? {
        txn.add_turns(&players, count)?;
    }
    txn.complete_evaluated(&task, None, [InstructionOutcome::Effect { actual: None }])
}

/// CR 106.4: "that player loses all unspent mana".
fn nested_lose_mana(
    txn: &mut RulesTxn,
    task: Task,
    player: &PlayerExpr,
    block: u32,
) -> Result<(), String> {
    if let Resolved::Present(players) = txn.evaluated_players(&task, player)? {
        let cause = txn.instruction_cause(txn.kernel_root()?, block)?;
        emptying::lose_all(txn, &players, cause)?;
    }
    txn.complete_evaluated(&task, None, [InstructionOutcome::Effect { actual: None }])
}

/// CR 104.2b, 104.3e: "if you don't, you lose the game".
fn nested_game_result(
    txn: &mut RulesTxn,
    task: Task,
    player: &PlayerExpr,
    result: mtg_contracts::kir::PlayerResult,
    block: u32,
) -> Result<(), String> {
    if let Resolved::Present(players) = txn.evaluated_players(&task, player)? {
        let cause = txn.instruction_cause(txn.kernel_root()?, block)?;
        // The game ends in the middle of the instruction.
        if txn.game_result(players, result, cause)? {
            return Ok(());
        }
    }
    txn.complete_evaluated(&task, None, [InstructionOutcome::Effect { actual: None }])
}

/// CR 614.10: "if you do, you skip your next turn".
fn nested_add_skips(
    txn: &mut RulesTxn,
    task: Task,
    player: &PlayerExpr,
    skip: turns::NewSkip,
) -> Result<(), String> {
    if let Resolved::Present(players) = txn.evaluated_players(&task, player)? {
        txn.add_skips(&players, skip)?;
    }
    txn.complete_evaluated(&task, None, [InstructionOutcome::Effect { actual: None }])
}

/// CR 701.3a-b: resolve both operands in the same continuation.
fn nested_attach(
    txn: &mut RulesTxn,
    task: Task,
    what: Ref,
    to: Ref,
    block: u32,
) -> Result<(), String> {
    let actual = attach::attach_during_resolution(txn, &task, &what, &to, block)?;
    txn.complete_evaluated(&task, None, [InstructionOutcome::Effect { actual }])
}
