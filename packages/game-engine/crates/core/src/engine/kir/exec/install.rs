//! CR 611.2a-c: a rule a resolving instruction makes (`Verb::InstallRule`)
//! becomes one resolved effect, or one for each permanent it holds. What it
//! names is fixed as it is made.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::super::*;
use crate::engine::combat::{BoundPlayer, LiveRule};
use crate::engine::effects::RuleBound;
use mtg_contracts::kir::{
    CombatRule, CombatSays, GameRule, PlayerExpr, Ref, Rule, Scope, SetExpr, SpellCasts,
    SpellRuleGift, Subject, Until, Verb,
};

impl RulesTxn {
    /// The stored effects a resolving `InstallRule` makes: none, one, or one
    /// for each permanent it holds or player it waits for.
    #[inline]
    pub(in crate::engine) fn installed_rule_kinds(
        &self,
        frame: &Resolving,
        task: Option<&Task>,
        rule: &Rule,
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
        rule: &Rule,
        until: &Until,
        source_block: u32,
    ) -> Result<(), String> {
        let kinds = self.installed_rule_kinds(&frame, None, rule, until)?;
        self.commit_rule_effects(frame, kinds, until, source_block)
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

/// CR 608.2h, 800.4a: a rule affects the players its expression denotes now,
/// in seat order, among those still in the game; with none, nothing is made.
/// A rules-changing effect is not locked to its first players (CR 611.2c),
/// so the compiler admits only sets no game event can grow
/// (`compiler/src/rules/verbs/install.rs`), where reading them once equals
/// reading them live.
fn installed_players(
    txn: &RulesTxn,
    frame: &Resolving,
    task: Option<&Task>,
    player: &PlayerExpr,
) -> Result<Vec<PlayerId>, String> {
    let denoted = match control::denoted_players_in_frame(txn, frame, task, player)? {
        Resolved::Present(players) => players,
        Resolved::Absent(_) => vec![],
    };
    Ok((txn.seating().all())
        .filter(|player| denoted.contains(player) && txn.is_live(*player))
        .collect())
}

fn installed_rule_kinds(
    txn: &RulesTxn,
    frame: &Resolving,
    task: Option<&Task>,
    printed: &Rule,
    until: &Until,
) -> Result<Vec<ResolvedEffectKind>, String> {
    if !printed.admits(until) {
        return Err("unaudited installed rule".into());
    }
    let (mut rule, mut bound) = (printed.clone(), RuleBound::default());
    if let Some(player) = printed.player() {
        bound.players = installed_players(txn, frame, task, player)?;
        if bound.players.is_empty() {
            return Ok(vec![]);
        }
    }
    // CR 608.2d, 611.2d: keep the chosen quality, not the choice variable.
    if let Rule::PlayerKeywords {
        protection: Some(from),
        ..
    } = &mut rule
        && let mtg_contracts::kir::ProtectionFrom::ChosenColors(of) = from
    {
        let Some(mtg_contracts::kir::PickedValue::Colors { colors }) =
            task.and_then(|t| t.answer(of))
        else {
            return Err("missing chosen protection color".into());
        };
        *from = mtg_contracts::kir::ProtectionFrom::colors(colors.iter().copied());
    }
    match printed {
        Rule::Combat { rules, .. } => {
            bound.combat = combat_rules(txn, frame, task, rules)?;
            if bound.combat.is_empty() {
                return Ok(vec![]);
            }
        }
        Rule::Off {
            what: GameRule::Replacement { event },
        } => {
            let named = replacement::bind(txn, frame, task, event.named(), event)?;
            let Some(named) = named else {
                return Ok(vec![]);
            };
            bound.names = named;
        }
        Rule::SpellAbility(own) => match &own.gives {
            SpellRuleGift::Trigger { .. } | SpellRuleGift::Option(_) => {
                bound.step = Some(txn.grant_step(
                    frame.stack_id,
                    |step| matches!(step, Verb::InstallRule { rule, .. } if rule == printed),
                )?);
            }
            SpellRuleGift::Cost(change) => {
                bound.times = (change.for_each.as_ref())
                    .map(|by| Binder::resolving(txn, frame, None)?.amount(txn, by))
                    .transpose()?
                    .map(|times| times.max(Quantity::zero()));
            }
            _ => {}
        },
        _ => {}
    }
    let kind = |rule: &Rule, bound| ResolvedEffectKind::Rule {
        rule: Box::new(rule.clone()),
        bound: Box::new(bound),
        spent_by: None,
    };
    match rule.subject_mut() {
        Some(Subject::Live { scope, except, .. }) => {
            // CR 608.2h: with the excepted creature gone, all are others.
            bound.except = match except {
                Some(object) => held_object(txn, frame, object)?,
                None => None,
            };
            if let Scope::Matching { filter, .. } = scope {
                *filter = txn.told_in_frame(frame, task, filter)?;
            }
        }
        // CR 601.2c, 608.2b, 611.2c: each legal member still on the
        // battlefield is bound alone.
        Some(Subject::Held { what }) => {
            let held = held_objects(txn, frame, task, what)?;
            return Ok((held.into_iter())
                .map(|object| {
                    kind(
                        printed,
                        RuleBound {
                            object: Some(object),
                            ..bound.clone()
                        },
                    )
                })
                .collect());
        }
        None => {}
    }
    // "During that player's next turn", "the next spell": each has their own.
    let apart = *until == Until::DuringNextTurn
        || matches!(&rule, Rule::SpellAbility(own) if own.casts == SpellCasts::Next);
    if !apart || bound.players.len() < 2 {
        return Ok(vec![kind(&rule, bound)]);
    }
    let each = std::mem::take(&mut bound.players).into_iter();
    Ok(each
        .map(|player| {
            kind(
                &rule,
                RuleBound {
                    players: vec![player],
                    ..bound.clone()
                },
            )
        })
        .collect())
}

/// CR 608.2b, 608.2h: the combat rules with what they name. One about a
/// player or permanent that is gone, or was an illegal target, says nothing.
fn combat_rules(
    txn: &RulesTxn,
    frame: &Resolving,
    task: Option<&Task>,
    rules: &[CombatRule],
) -> Result<Vec<LiveRule>, String> {
    let one_player =
        |one: &PlayerExpr| match control::denoted_players_in_frame(txn, frame, task, one)
            .map_err(Some)?
        {
            Resolved::Present(players) => match players.as_slice() {
                [player] => Ok(*player),
                [] => Err(None),
                _ => Err(Some("one player expected in a combat rule".to_owned())),
            },
            Resolved::Absent(_) => Err(None),
        };
    let mut live = vec![];
    for rule in rules {
        let bound = rule.bind(
            |player| BoundPlayer::bind(player, one_player),
            |object| held_object(txn, frame, object).map_err(Some)?.ok_or(None),
        );
        let mut rule = match bound {
            Ok(rule) => rule,
            Err(None) => continue,
            Err(Some(error)) => return Err(error),
        };
        if let CombatRule::Declare {
            says: CombatSays::Price {
                mana, multiplier, ..
            },
            ..
        } = &mut rule
            && let Some(by) = multiplier.take()
        {
            // CR 107.3a, 608.2h: the announced X is fixed now, and a price
            // of {0} is no price.
            *mana = mana.times(&Binder::resolving(txn, frame, None)?.amount(txn, &by)?)?;
            if mana.is_zero() {
                continue;
            }
        }
        live.push(rule);
    }
    Ok(live)
}

/// CR 400.7, 608.2b-c: the permanents a held set names now: announced ones
/// still legal, the event's, or those of an earlier step or choice.
fn held_objects(
    txn: &RulesTxn,
    frame: &Resolving,
    task: Option<&Task>,
    what: &SetExpr,
) -> Result<Vec<ObjectId>, String> {
    let mut objects = match what {
        SetExpr::One { object } => held_object(txn, frame, object)?.into_iter().collect(),
        SetExpr::Targets { slots } => txn.legal_kernel_object_targets(frame, slots)?,
        SetExpr::Pool {
            pool: Ref::BoundVar { .. },
        }
        | SetExpr::Past {
            of: Past::Step { .. },
            ..
        } => match txn.evaluated_objects(task.ok_or("missing acted objects")?, what)? {
            Resolved::Present(objects) => objects,
            Resolved::Absent(_) => vec![],
        },
        _ => return Err("unaudited objects of a rule".into()),
    };
    objects.retain(|object| txn.is_battlefield_object(*object));
    Ok(objects)
}

/// CR 611.2c, 400.7: the one permanent an instruction names, while that
/// incarnation remains on the battlefield. It is fixed now; whether it is a
/// creature is read when it would attack or block (CR 508.1a, 509.1a).
fn held_object(
    txn: &RulesTxn,
    frame: &Resolving,
    object: &Ref,
) -> Result<Option<ObjectId>, String> {
    let entry = txn.entry(frame.stack_id)?;
    let object = match object {
        // CR 608.2b: the saved legality is the printed filter's recheck as
        // resolution starts.
        Ref::Target { slot, member } => frame.legal_object(entry, TargetUse::of(slot, member)),
        // CR 109.5, 400.7: the source as it was when activated.
        Ref::Source => Some(entry.source_id()?),
        // CR 301.5f, 303.4m, 608.2h: the host the source is attached to, or
        // was attached to when it left.
        Ref::AttachedTo => txn.source_host(entry)?,
        // CR 603.2: the permanent the trigger's event names.
        Ref::EventObject { role } => entry.kind.event_binding()?.live_object(txn, *role)?,
        _ => return Err("unaudited object of a rule".into()),
    };
    Ok(object.filter(|object| txn.is_battlefield_object(*object)))
}
