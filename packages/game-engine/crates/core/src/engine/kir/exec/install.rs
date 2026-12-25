//! CR 611.2a-c: a rule a resolving instruction installs (`Verb::InstallRule`)
//! becomes one resolved effect per affected member. Its players are fixed as it is installed.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::super::*;
use mtg_contracts::kir::{
    ActivationProhibition, InstallableRule, PlayerRestriction, Ref, SetExpr, SpellRule,
    SpellRuleGift, Until, Verb,
};

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn installed_rule_kinds(
        &self,
        frame: &Resolving,
        task: Option<&Task>,
        rule: &InstallableRule,
        until: &Until,
    ) -> Result<Vec<ResolvedEffectKind>, String> {
        installed_rule_kinds(self, frame, task, rule, until)
    }

    /// Commit all effects of one instruction before advancing resolution.
    #[inline]
    pub(in crate::engine) fn commit_rule_effects(
        &mut self,
        frame: Resolving,
        kinds: Vec<ResolvedEffectKind>,
        until: &Until,
        source_block: u32,
    ) -> Result<(), String> {
        commit_rule_effects(self, frame, kinds, until, source_block)
    }

    #[inline]
    pub(in crate::engine) fn kernel_install_rule(
        &mut self,
        frame: Resolving,
        rule: &InstallableRule,
        until: &Until,
        source_block: u32,
    ) -> Result<(), String> {
        kernel_install_rule(self, frame, rule, until, source_block)
    }
}

fn commit_rule_effects(
    txn: &mut RulesTxn,
    frame: Resolving,
    mut kinds: Vec<ResolvedEffectKind>,
    until: &Until,
    source_block: u32,
) -> Result<(), String> {
    match kinds.len() {
        0 => txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None }),
        1 => txn.commit_resolved_effect(frame, kinds.remove(0), until, source_block),
        _ => {
            let mut outcomes = Vec::with_capacity(kinds.len());
            for kind in kinds {
                let actual =
                    txn.create_resolved_effect((&frame, &[]), kind, until, source_block)?;
                outcomes.push(InstructionOutcome::Effect {
                    actual: Some(actual),
                });
            }
            txn.finish_instruction(frame, InstructionOutcome::Kernel { outcomes })
        }
    }
}

/// CR 608.2h, 800.4a: a player rule affects the players its expression
/// denotes now, in seat order, among those still in the game; with none,
/// nothing is installed. A rules-changing effect is not locked to its
/// first players (CR 611.2c), so the compiler admits only sets no game
/// event can grow (`compiler/src/rules/verbs/install.rs`), where reading
/// them once equals reading them live.
fn installed_players(
    txn: &RulesTxn,
    frame: &Resolving,
    task: Option<&Task>,
    player: &mtg_contracts::kir::PlayerExpr,
) -> Result<Option<Vec<PlayerId>>, String> {
    let denoted = match control::denoted_players_in_frame(txn, frame, task, player)? {
        mtg_contracts::kir::Resolved::Present(players) => players,
        mtg_contracts::kir::Resolved::Absent(_) => vec![],
    };
    let players: Vec<PlayerId> = txn
        .state
        .rules
        .original_seating
        .iter()
        .copied()
        .filter(|player| denoted.contains(player) && txn.is_live(*player))
        .collect();
    Ok((!players.is_empty()).then_some(players))
}

fn installed_rule_kinds(
    txn: &RulesTxn,
    frame: &Resolving,
    task: Option<&Task>,
    rule: &InstallableRule,
    until: &Until,
) -> Result<Vec<ResolvedEffectKind>, String> {
    let kind = match rule {
        InstallableRule::Player(PlayerRestriction { player, action }) => {
            let players = installed_players(txn, frame, task, player)?.unwrap_or_default();
            let kind = |players: &[PlayerId]| ResolvedEffectKind::PlayerRestriction {
                players: players.to_vec(),
                action: action.clone(),
            };
            // "During that player's next turn": each waits for their own.
            let at_once = match until {
                Until::DuringNextTurn => 1,
                _ => players.len().max(1),
            };
            return Ok(players.chunks(at_once).map(kind).collect());
        }
        InstallableRule::PlayerKeywords { player, keywords } => {
            installed_players(txn, frame, task, player)?.map(|players| {
                ResolvedEffectKind::PlayerKeywords {
                    players,
                    keywords: keywords.clone(),
                }
            })
        }
        InstallableRule::MaximumHandSize { player, change } => {
            installed_players(txn, frame, task, player)?.map(|players| {
                ResolvedEffectKind::MaximumHandSize {
                    players,
                    change: change.clone(),
                }
            })
        }
        InstallableRule::DamageCantBePrevented { event } => {
            Some(ResolvedEffectKind::DamageCantBePrevented { kind: event.kind })
        }
        // CR 608.2b, 400.7, 701.35a: the saved legality is the printed
        // filter's recheck as resolution starts, and the bound incarnation
        // must still be on the battlefield; the ban then follows that
        // incarnation whoever controls it.
        InstallableRule::Activation(ActivationProhibition {
            affects: Ref::Target { slot, member },
            abilities,
        }) => {
            let entry = txn.entry(frame.stack_id)?;
            let Some(object) = frame.legal_object(entry, TargetUse::of(slot, member)) else {
                return Ok(vec![]);
            };
            txn.is_battlefield_object(object)
                .then_some(ResolvedEffectKind::ActivationProhibition {
                    target: object,
                    abilities: *abilities,
                })
        }
        InstallableRule::Activation(_) => return Err("unaudited activation ban scope".into()),
        // CR 608.2h, 611.2a, 800.4a: the caster is the one player the
        // expression denotes now, while still in the game.
        InstallableRule::SpellRule(rule @ SpellRule { caster, .. }) if rule.admitted() => {
            let denoted = match control::denoted_players_in_frame(txn, frame, task, caster)? {
                mtg_contracts::kir::Resolved::Present(players) => players,
                mtg_contracts::kir::Resolved::Absent(_) => vec![],
            };
            match denoted.as_slice() {
                [caster] if txn.is_live(*caster) => Some(ResolvedEffectKind::SpellRule {
                    caster: *caster,
                    spells: rule.spells.clone(),
                    from: rule.from,
                    next: rule.next,
                    gives: match &rule.gives {
                        SpellRuleGift::Trigger { .. } => SpellGift::Trigger {
                            step: txn.grant_step(frame.stack_id, |step| {
                                matches!(step, Verb::InstallRule {
                                    rule: InstallableRule::SpellRule(own), ..
                                } if own == rule)
                            })?,
                        },
                        SpellRuleGift::CantBeCountered => SpellGift::CantBeCountered,
                        SpellRuleGift::TapPayment { keyword } => {
                            SpellGift::TapPayment { keyword: *keyword }
                        }
                        SpellRuleGift::AsThoughFlash => SpellGift::AsThoughFlash,
                        SpellRuleGift::Cost(change) => SpellGift::Cost {
                            change: change.by.clone(),
                            times: (change.for_each.as_ref())
                                .map(|by| Binder::resolving(txn, frame, None)?.amount(txn, by))
                                .transpose()?
                                .map(|times| times.max(Quantity::zero())),
                        },
                        SpellRuleGift::Option(_) => {
                            return Err("unaudited installed cast option".into());
                        }
                    },
                    spent_by: None,
                }),
                [_] | [] => None,
                _ => return Err("installed spell grant names several casters".into()),
            }
        }
        InstallableRule::SpellRule(_) => return Err("unaudited installed spell rule".into()),
        // CR 608.2b-c, 400.7, 502.3: an announced permanent still legal, or
        // the event's object or a member of an earlier step's set still on
        // the battlefield, binds as installed; a departed one installs
        // nothing.
        InstallableRule::UntapSkip {
            affects,
            next,
            yours,
        } => {
            let objects = match affects {
                SetExpr::Targets { slots } => txn.legal_kernel_object_targets(frame, slots)?,
                SetExpr::One {
                    object: Ref::Target { slot, member },
                } => (frame.legal_object(txn.entry(frame.stack_id)?, TargetUse::of(slot, member)))
                    .into_iter()
                    .collect(),
                SetExpr::One {
                    object: Ref::EventObject { role },
                } => txn
                    .entry(frame.stack_id)?
                    .kind
                    .event_binding()?
                    .live_object(txn, *role)?
                    .into_iter()
                    .collect(),
                // CR 109.5, 400.7: the source as it was when activated.
                SetExpr::One {
                    object: Ref::Source,
                } => vec![txn.entry(frame.stack_id)?.source_id()?],
                SetExpr::Pool {
                    pool: Ref::BoundVar { .. },
                }
                | SetExpr::Past {
                    of: Past::Step { .. },
                    ..
                } => {
                    let task = task.ok_or("missing acted objects")?;
                    match txn.evaluated_objects(task, affects)? {
                        mtg_contracts::kir::Resolved::Present(objects) => objects,
                        mtg_contracts::kir::Resolved::Absent(_) => vec![],
                    }
                }
                _ => return Err("unaudited untap skip scope".into()),
            };
            let you = txn.entry(frame.stack_id)?.controller;
            return Ok(objects
                .into_iter()
                .filter(|object| txn.is_battlefield_object(*object))
                .map(|target| ResolvedEffectKind::UntapSkip {
                    target,
                    next: *next,
                    of: yours.then_some(you),
                })
                .collect());
        }
        InstallableRule::CantBeReplaced { event } => {
            let bound = crate::engine::replacement::bind(txn, frame, task, event.named(), event)?;
            bound.map(|bound| ResolvedEffectKind::CantBeReplaced {
                event: event.clone(),
                bound,
            })
        }
    };
    Ok(kind.into_iter().collect())
}

fn kernel_install_rule(
    txn: &mut RulesTxn,
    frame: Resolving,
    rule: &InstallableRule,
    until: &Until,
    source_block: u32,
) -> Result<(), String> {
    let kinds = txn.installed_rule_kinds(&frame, None, rule, until)?;
    txn.commit_rule_effects(frame, kinds, until, source_block)
}
