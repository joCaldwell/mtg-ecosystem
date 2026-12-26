//! Invariants for lasting installed rules, play permissions, combat rules, and effect durations.
use super::continuous::acted_on_by_step;
use super::replacement::valid_bindings;
use crate::engine::effects::{RuleBound, rule::given_by_step};
use crate::engine::{
    Binder, BoundPlayer, LiveRule, ObjectId, Phase, PlayerId, Quantity, ResolvedEffect, RulesTxn,
    SpellProgram, StackId, history_query,
};
use mtg_contracts::kir::{
    CombatRule, CombatSays, GameRule, Past, PlayerExpr, Ref, Rule, Scope, SetExpr, SpellCasts,
    SpellRule, SpellRuleGift, Subject, Until, Verb,
};
use std::collections::BTreeSet;

/// Whether `e` is what `printed` can have made: the same rule, with what each
/// of its names was (CR 608.2h, 611.2c). Replay authenticates which players
/// and permanents those were; one who has since left stays named.
pub(super) fn valid_rule(
    txn: &RulesTxn,
    e: &ResolvedEffect,
    program: &SpellProgram,
    printed: &Rule,
) -> bool {
    let Some((rule, bound)) = e.rule() else {
        return false;
    };
    let known = |object: &ObjectId| txn.state.rules.cards.contains_key(&object.card);
    printed.admits(&e.duration.until)
        && as_told(printed, rule)
        && printed.player().is_some() != bound.players.is_empty()
        && (txn.seating().all())
            .filter(|seat| bound.players.contains(seat))
            .eq(bound.players.iter().copied())
        && txn.handles_fit(&e.target_handles, bound.objects().len())
        && bound.except.iter().all(known)
        && match printed.subject() {
            Some(Subject::Held { what }) => bound.object.is_some_and(|object| {
                known(&object)
                    && bound.except.is_none()
                    && valid_held(txn, e, program, what, object)
            }),
            Some(Subject::Live { except, .. }) => {
                bound.object.is_none() && (except.is_some() || bound.except.is_none())
            }
            None => bound.object.is_none() && bound.except.is_none(),
        }
        && match printed {
            Rule::Combat { rules, .. } => {
                !bound.combat.is_empty() && combat_rules_bound(txn, e, rules, &bound.combat)
            }
            _ => bound.combat.is_empty(),
        }
        && match printed {
            Rule::Off {
                what: GameRule::Replacement { event },
            } => valid_bindings(txn, e, event, &event.named(), &bound.names),
            _ => bound.names.is_empty(),
        }
        && match printed {
            Rule::SpellAbility(own) => valid_spell_rule(txn, e, own, bound),
            _ => bound.step.is_none() && bound.times.is_none() && e.spent_by().is_none(),
        }
}

/// Whether `saved` is `printed` with a value in the place of each answer its
/// class reads.
fn as_told(printed: &Rule, saved: &Rule) -> bool {
    let mut told = printed.clone();
    if let (
        Some(Subject::Live {
            scope: Scope::Matching { filter, .. },
            ..
        }),
        Some(Subject::Live {
            scope: Scope::Matching { filter: saved, .. },
            ..
        }),
    ) = (told.subject_mut(), saved.subject())
        && filter.answered_as(saved)
    {
        *filter = saved.clone();
    }
    use mtg_contracts::kir::ProtectionFrom;
    if let (
        Rule::PlayerKeywords {
            protection: Some(from),
            ..
        },
        Rule::PlayerKeywords {
            protection: Some(ProtectionFrom::Qualities(q)),
            ..
        },
    ) = (&mut told, saved)
        && matches!(from, ProtectionFrom::ChosenColors(_))
        && q.len() == 1
        && ProtectionFrom::keyword(&q[0]).is_some()
    {
        *from = ProtectionFrom::Qualities(q.clone());
    }
    told == *saved
}

/// CR 608.2b-d, 611.2c: whether `object` can be a member of the set `what`,
/// each of which the instruction binds once.
fn valid_held(
    txn: &RulesTxn,
    e: &ResolvedEffect,
    program: &SpellProgram,
    what: &SetExpr,
    object: ObjectId,
) -> bool {
    match what {
        SetExpr::One {
            object: Ref::Source,
        } => Some(object) == e.origin.source,
        SetExpr::Past {
            of: Past::Step { id },
            ..
        } => acted_on_by_step(txn, e, program, *id, &[object]) && !made_twice(txn, e),
        SetExpr::Pool { .. } => !made_twice(txn, e),
        _ => true,
    }
}

/// CR 113.10, 611.2a, 611.2f: an ability's place on the effect's face, and a
/// spending spell only for a `next` rule: an id already issued whose cast, or
/// announcement still on the stack, is the caster's.
fn valid_spell_rule(
    txn: &RulesTxn,
    e: &ResolvedEffect,
    printed: &SpellRule,
    bound: &RuleBound,
) -> bool {
    let step = |step: u32| {
        e.origin
            .face_key()
            .and_then(|key| txn.face_definition(key).ok())
            .is_some_and(|face| {
                matches!(
                    face.grant_steps().get(step as usize),
                    Some((_, Verb::InstallRule { rule: Rule::SpellAbility(own), .. }))
                        if own == printed
                )
            })
    };
    let counts = matches!(&printed.gives, SpellRuleGift::Cost(change) if change.for_each.is_some());
    given_by_step(printed) == bound.step.is_some()
        && bound.step.is_none_or(step)
        && counts == bound.times.is_some()
        && (bound.times.as_ref()).is_none_or(|n| !n.is_negative())
        && match bound.players.as_slice() {
            [caster] => {
                e.spent_by()
                    // CR 800.4a: an unfinished cast leaves no record
                    // once its caster has left.
                    .is_none_or(|id| {
                        printed.casts == SpellCasts::Next
                            && spent_by_caster(txn, id)
                                .map_or_else(|| !txn.is_live(*caster), |by| by == *caster)
                    })
            }
            _ => printed.casts != SpellCasts::Next && e.spent_by().is_none(),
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
fn made_twice(txn: &RulesTxn, effect: &ResolvedEffect) -> bool {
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
