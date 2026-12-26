//! Invariants for lasting installed rules, play permissions, combat rules, and effect durations.
use super::continuous::acted_on_by_step;
use super::names_several;
use crate::engine::{
    Binder, BoundPlayer, LiveRule, ObjectId, Phase, PlayerId, Quantity, ResolvedEffect,
    ResolvedEffectKind, RulesTxn, SpellGift, SpellProgram, StackId, history_query,
};
use mtg_contracts::kir::{
    CombatRule, CombatSays, CombatScope, InstallableRule, Lasts, Past, PlayerExpr, Ref, SetExpr,
    SpellRule, SpellRuleGift, Until, Verb,
};
use std::collections::BTreeSet;

pub(super) fn validate_player_rule(
    txn: &RulesTxn,
    e: &ResolvedEffect,
    once: bool,
    rule: &InstallableRule,
    until: &Until,
    saved: &ResolvedEffectKind,
    players: &[PlayerId],
) -> bool {
    // CR 608.2h: the players read at resolution, in seat
    // order; one who has since left stays named.
    let same = match (rule, saved) {
        (InstallableRule::Player(r), ResolvedEffectKind::PlayerRestriction { action, .. }) => {
            &r.action == action
        }
        (
            InstallableRule::PlayerKeywords { keywords, .. },
            ResolvedEffectKind::PlayerKeywords {
                keywords: saved, ..
            },
        ) => keywords == saved,
        (
            InstallableRule::MaximumHandSize { change, .. },
            ResolvedEffectKind::MaximumHandSize { change: saved, .. },
        ) => change == saved,
        _ => false,
    };
    let mut seats = txn.seating().all();
    once && *until == e.duration.until
        && until.admits(&Lasts::Rule(rule))
        && same
        && !players.is_empty()
        && players
            .iter()
            .all(|player| seats.any(|seat| seat == *player))
        && e.target_handles.is_empty()
}

#[allow(clippy::too_many_arguments)]
pub(super) fn validate_spell_rule(
    txn: &RulesTxn,
    e: &ResolvedEffect,
    once: bool,
    rule: &InstallableRule,
    node_rule: &SpellRule,
    until: &Until,
    caster: PlayerId,
    spells: &mtg_contracts::kir::Pred,
    from: Option<mtg_contracts::kir::HistoryZone>,
    next: bool,
    gives: &SpellGift,
    spent_by: Option<StackId>,
) -> bool {
    // CR 113.10, 611.2a, 611.2f: one caster named as the
    // rule was installed (who may since have left), the
    // node's own scope and gift, and a spending spell only
    // for a `next` rule: an id already issued whose cast,
    // or announcement still on the stack, is the caster's.
    once && *until == e.duration.until
        && until.admits(&Lasts::Rule(rule))
        && node_rule.admitted()
        && node_rule.spells == *spells
        && node_rule.from == from
        && node_rule.next == next
        && match (&node_rule.gives, gives) {
            // CR 113.10a: the saved step is this
            // instruction on the effect's face.
            (SpellRuleGift::Trigger { .. }, SpellGift::Trigger { step })
            | (SpellRuleGift::Option(_), SpellGift::Option { step }) => e
                .origin
                .face_key()
                .and_then(|key| txn.face_definition(key).ok())
                .is_some_and(|face| {
                    matches!(
                        face.grant_steps().get(*step as usize),
                        Some((_, Verb::InstallRule {
                            rule: InstallableRule::SpellRule(own),
                            ..
                        })) if own == node_rule
                    )
                }),
            (SpellRuleGift::CantBeCountered, SpellGift::CantBeCountered) => true,
            (SpellRuleGift::TapPayment { keyword }, SpellGift::TapPayment { keyword: saved }) => {
                keyword == saved
            }
            (SpellRuleGift::AsThoughFlash, SpellGift::AsThoughFlash) => true,
            (SpellRuleGift::Follows { does }, SpellGift::Follows { does: saved }) => does == saved,
            (
                SpellRuleGift::Cost(change),
                SpellGift::Cost {
                    change: saved,
                    times,
                },
            ) => {
                change.by == *saved
                    && change.for_each.is_some() == times.is_some()
                    && times.as_ref().is_none_or(|n| !n.is_negative())
            }
            _ => false,
        }
        && txn.seating().has(caster)
        && e.target_handles.is_empty()
        && spent_by
            // CR 800.4a: an unfinished cast leaves no record
            // once its caster has left.
            .is_none_or(|id| {
                next && spent_by_caster(txn, id)
                    .map_or_else(|| !txn.is_live(caster), |by| by == caster)
            })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn validate_combat_effect(
    txn: &RulesTxn,
    e: &ResolvedEffect,
    program: &SpellProgram,
    once: bool,
    affects: &CombatScope<SetExpr, PlayerExpr, Ref>,
    rules: &[CombatRule],
    until: &Until,
    saved_scope: &CombatScope<ObjectId, PlayerId, ObjectId>,
    saved_rules: &[LiveRule],
) -> bool {
    use CombatScope as S;
    once && *until == e.duration.until
        && until.admits(&Lasts::Combat(affects.hold()))
        && combat_rules_bound(txn, e, rules, saved_rules)
        && match (affects, saved_scope) {
            (
                S::Target {
                    target:
                        SetExpr::Past {
                            of: Past::Step { id },
                            ..
                        },
                },
                S::Target { target },
            ) => {
                txn.handles_fit(&e.target_handles, 1)
                    && txn.state.rules.cards.contains_key(&target.card)
                    && acted_on_by_step(txn, e, program, *id, &[*target])
                    && !restricted_twice(txn, e)
            }
            // CR 608.2c-d, 611.2c: one member of a choice's
            // pool; the instruction restricts each once.
            (
                S::Target {
                    target:
                        SetExpr::Pool {
                            pool: Ref::BoundVar { .. },
                        },
                },
                S::Target { target },
            ) => {
                txn.handles_fit(&e.target_handles, 1)
                    && txn.state.rules.cards.contains_key(&target.card)
                    && !restricted_twice(txn, e)
            }
            // CR 608.2b: one announced member, or one
            // legal member of an announced group or of a
            // variable occurrence's sole slot (CR 601.2c).
            (
                S::Target {
                    target:
                        SetExpr::One {
                            object: Ref::Target { .. } | Ref::AttachedTo | Ref::EventObject { .. },
                        },
                },
                S::Target { target },
            ) => {
                txn.handles_fit(&e.target_handles, 1)
                    && txn.state.rules.cards.contains_key(&target.card)
            }
            (
                S::Target {
                    target: SetExpr::Targets { slots },
                },
                S::Target { target },
            ) => {
                (slots.len() >= 2 || names_several(txn, e, slots))
                    && txn.handles_fit(&e.target_handles, 1)
                    && txn.state.rules.cards.contains_key(&target.card)
            }
            // CR 611.2c: the ability's own source.
            (
                S::Target {
                    target:
                        SetExpr::One {
                            object: Ref::Source,
                        },
                },
                S::Target { target },
            ) => {
                Some(*target) == e.origin.source
                    && txn.handles_fit(&e.target_handles, 1)
                    && txn.state.rules.cards.contains_key(&target.card)
            }
            (
                S::Matching { filter, of, except },
                S::Matching {
                    filter: saved,
                    of: player,
                    except: other,
                },
            ) => {
                filter.answered_as(saved)
                    && e.target_handles.is_empty()
                    && of.is_some() == player.is_some()
                    && player.is_none_or(|player| txn.seating().has(player))
                    && other.is_none_or(|other| {
                        except.is_some() && txn.state.rules.cards.contains_key(&other.card)
                    })
            }
            _ => false,
        }
}

/// CR 601.2a, 601.2i: the player who cast, or is still announcing, the
/// spell `id` names. `None` for an id not yet issued or never a spell.
fn spent_by_caster(txn: &RulesTxn, id: StackId) -> Option<PlayerId> {
    if id.0 >= txn.state.rules.next_stack_id {
        return None;
    }
    let cast = history_query::HistoryId::Cast(id);
    txn.state
        .rules
        .history
        .records
        .iter()
        .rev()
        .find(|record| record.id == cast)
        .map(|record| record.player)
        .or_else(|| {
            txn.state
                .rules
                .stack
                .iter()
                .find(|entry| entry.id == id && entry.kind.is_spell())
                .map(|entry| entry.controller)
        })
}

pub(super) fn validate_durations(txn: &RulesTxn) -> Result<(), String> {
    let rules = &txn.state.rules;
    let holds = |effect: &ResolvedEffect| match &effect.duration.until {
        Until::AsLongAs { cond } => txn
            .evaluate_condition(&Binder::lasting(effect), cond)
            .map(Some),
        _ => Ok(None),
    };
    // CR 500.5a, 511.2: an effect "until end of combat" exists only inside
    // the combat phase that made it; the checker admits it only from a
    // program that runs there, and the phase's end removes it.
    let in_combat = rules.turn.step.phase() == Phase::Combat;
    for effect in rules.effects.iter().chain(&rules.pending_effects) {
        if effect.duration.until == Until::EndOfCombat && !in_combat {
            return Err("end of combat duration invariant".into());
        }
    }
    for effect in &rules.effects {
        let ended = effect.duration.until == Until::DuringNextTurn
            && (effect.next_turn_of() != Some(rules.turn_owner)
                || effect.duration.turn >= rules.turn.number);
        if ended || (!effect.over() && holds(effect)? == Some(false)) {
            return Err("ended duration invariant".into());
        }
    }
    if rules.pending_effects.is_empty() {
        return Ok(());
    }
    // CR 611.2b: a pending effect waits only inside the resolution that
    // created it; `finish_spell` discards any whose bound never held. One
    // "during a player's next turn" outlives it.
    let resolving = |id| rules.resumes(id);
    let mut ids: BTreeSet<_> = rules.effects.iter().map(|effect| effect.id).collect();
    if !rules
        .pending_effects
        .windows(2)
        .all(|rows| rows[0].id < rows[1].id)
    {
        return Err("pending effect order invariant".into());
    }
    for effect in &rules.pending_effects {
        let waits = match effect.duration.until {
            Until::DuringNextTurn => effect.next_turn_of().is_some(),
            _ => resolving(effect.origin.stack_id) && holds(effect)? == Some(false),
        };
        if !waits || !ids.insert(effect.id) {
            return Err("pending duration invariant".into());
        }
    }
    Ok(())
}

/// CR 107.3a, 608.2h: `rule` with the {X} it prices at fixed as `saved` has it.
fn fixed_price(mut rule: LiveRule, saved: &LiveRule) -> LiveRule {
    if let (
        CombatRule::Declare {
            says: CombatSays::Price {
                mana, multiplier, ..
            },
            ..
        },
        CombatRule::Declare {
            says: CombatSays::Price { mana: paid, .. },
            ..
        },
    ) = (&mut rule, saved)
        && multiplier.is_some()
        && paid.generic > Quantity::zero()
    {
        *multiplier = None;
        mana.generic = paid.generic.clone();
    }
    rule
}

/// Whether `saved` are the printed combat rules with each player and
/// permanent they name bound: "you" to the effect's controller, any other to
/// one the match has. A rule whose player or permanent was gone is not saved
/// (CR 608.2h).
fn combat_rules_bound(
    txn: &RulesTxn,
    effect: &ResolvedEffect,
    printed: &[CombatRule],
    saved: &[LiveRule],
) -> bool {
    let rules = &txn.state.rules;
    let mut saved = saved.iter().peekable();
    for printed in printed {
        let bound = saved.peek().is_some_and(|saved| {
            let mut named = saved.players();
            let bound = printed.bind(
                |who| {
                    let said = named.next().ok_or(())?;
                    BoundPlayer::bind(who, |one| match (one, said) {
                        (
                            PlayerExpr::Is {
                                who: Ref::Controller { .. },
                            },
                            _,
                        ) => Ok(effect.origin.controller),
                        (_, BoundPlayer::Is(player) | BoundPlayer::AllBut(player))
                            if txn.seating().has(*player) =>
                        {
                            Ok(*player)
                        }
                        _ => Err(()),
                    })
                },
                |_| {
                    let object = saved.object().ok_or(())?;
                    let known = rules.cards.contains_key(&object.card);
                    known.then_some(*object).ok_or(())
                },
            );
            bound.is_ok_and(|bound| fixed_price(bound, saved) == **saved)
        });
        let names_another =
            printed.object().is_some() || printed.players().any(|who| !who.all_but().0.is_you());
        if bound {
            saved.next();
        } else if !names_another && printed.multiplier().is_none() {
            return false;
        }
    }
    saved.next().is_none()
}

/// CR 608.2c, 611.2c: whether the instruction that made `effect` also made
/// another one on the same objects, though it acts on each member once.
fn restricted_twice(txn: &RulesTxn, effect: &ResolvedEffect) -> bool {
    let rules = &txn.state.rules;
    rules
        .effects
        .iter()
        .chain(&rules.pending_effects)
        .any(|other| {
            other.id != effect.id
                && other.origin.stack_id == effect.origin.stack_id
                && other.origin.cursor == effect.origin.cursor
                && other.origin.path == effect.origin.path
                && other.kind == effect.kind
        })
}
