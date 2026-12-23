//! Counted-event replacement settlement (draws, life, mills, counters, and mana).
use super::{
    ActiveReplacement, EntryGiver, OrderRequest, QuantityApplication, QuantityMember,
    QuantityOrder, QuantitySettlement, ReplacementAnswer, ReplacementChoice, active_replacements,
    body,
};
use crate::engine::{
    EffectKey, LifeChange, ObjectId, PlayerId, Quantity, ReplacementKey, ResolvedEffectKind,
    RuleError, RulesTxn, TargetEntity, TurnStep, effects, triggers,
};
use mtg_contracts::QuantityModification;
use mtg_contracts::kir::{
    EventChange, EventPlayerRole, PlayerAction, ReplacedEvent, ReplacedKind, ReplacementOrigin,
    ReplacementUses,
};
use std::collections::BTreeSet;

/// How a counted event changes: by an amount, or to nothing.
fn quantity_change<'a>(rule: &ActiveReplacement<'a>) -> Option<Option<&'a QuantityModification>> {
    match &rule.replacement.change {
        EventChange::Amount { change } => Some(Some(change)),
        EventChange::Nothing => Some(None),
        _ => None,
    }
}

fn applies(
    txn: &RulesTxn,
    rule: &ActiveReplacement<'_>,
    member: &QuantityMember<'_>,
    produced_by_effect: bool,
) -> Result<bool, String> {
    let player_is = |who, player| rule.reader.player_in(txn, who, player);
    Ok(match (&rule.replacement.event, member) {
        (ReplacedEvent::GainLife { player: who }, QuantityMember::GainLife { player, .. })
        | (ReplacedEvent::LoseLife { player: who }, QuantityMember::LoseLife { player })
        | (ReplacedEvent::Mill { player: who }, QuantityMember::Mill { player }) => {
            player_is(who, *player)
        }
        (
            ReplacedEvent::DrawCard {
                player: who,
                except_first_in_draw_step,
            },
            QuantityMember::DrawCard {
                player,
                first_in_draw_step,
                ..
            },
        ) => player_is(who, *player) && !(*except_first_in_draw_step && *first_in_draw_step),
        (ReplacedEvent::ProduceMana, QuantityMember::Mana { activator, .. }) => {
            *activator == rule.reader.you()
        }
        (
            ReplacedEvent::PutCounters {
                counter,
                by,
                on,
                origin,
            },
            QuantityMember::Counters {
                holder,
                controller,
                placer,
                counter: kind,
                seen,
                ..
            },
        ) => {
            counter.as_ref().is_none_or(|c| c == *kind)
                // CR 614.16: an effect-only clause matches what a resolving
                // effect or another replacement produces.
                && (*origin == ReplacementOrigin::Any || produced_by_effect)
                && (by.as_ref())
                    .is_none_or(|by| placer.is_some_and(|placer| player_is(by, placer)))
                && match *holder {
                    TargetEntity::Player { player } => {
                        on.players.as_ref().is_some_and(|who| player_is(who, player))
                    }
                    TargetEntity::Object { object } => match &on.permanents {
                        Some(scope) if controller.is_some() => {
                            (rule.reader).permanent_now(seen.unwrap_or(txn), scope, object)?
                        }
                        _ => false,
                    },
                }
        }
        _ => false,
    })
}

pub(super) fn live_quantity_rules(txn: &RulesTxn) -> Result<Vec<ActiveReplacement<'_>>, String> {
    active_replacements(
        txn,
        &[
            ReplacedKind::GainLife,
            ReplacedKind::LoseLife,
            ReplacedKind::Mill,
            ReplacedKind::DrawCard,
            ReplacedKind::ProduceMana,
            ReplacedKind::PutCounters,
        ],
    )
}

pub(super) fn has_counter_rules(txn: &RulesTxn) -> Result<bool, String> {
    Ok(!active_replacements(txn, &[ReplacedKind::PutCounters])?.is_empty())
}
pub(super) fn replace_quantity(
    txn: &RulesTxn,
    member: QuantityMember<'_>,
    original: &Quantity,
    produced_by_effect: bool,
) -> Result<QuantityApplication, RuleError> {
    replace_entry_quantity(txn, member, original, produced_by_effect, &[])
}
/// [`RulesTxn::replace_quantity`] for the counters a permanent enters with,
/// ordered with its `givers` of that counter.
pub(in crate::engine) fn replace_entry_quantity(
    txn: &RulesTxn,
    member: QuantityMember<'_>,
    original: &Quantity,
    produced_by_effect: bool,
    givers: &[&EntryGiver],
) -> Result<QuantityApplication, RuleError> {
    let settled = settle_quantity(txn, member, original, produced_by_effect, givers)?;
    match settled.body {
        None => Ok(settled.application),
        Some(_) => Err("this event cannot be replaced by instructions".into()),
    }
}

/// CR 614.6, 616.1: whether every order of `eligible` has one outcome that
/// nobody declines, and which applies then.
fn free_choice(member: &QuantityMember<'_>, eligible: &[&ActiveReplacement<'_>]) -> Option<usize> {
    if (eligible.iter()).any(|rule| rule.replacement.then.is_some() || rule.replacement.optional) {
        return (eligible.len() == 1 && !eligible[0].replacement.optional).then_some(0);
    }
    // CR 119.10: a gain replaced by nothing cannot be increased. Every order
    // with a skip ends at zero.
    let skip = |rule: &&ActiveReplacement<'_>| rule.replacement.change == EventChange::Nothing;
    if matches!(member, QuantityMember::GainLife { .. })
        && let Some(skip) = eligible.iter().position(skip)
    {
        return Some(skip);
    }
    let first = quantity_change(eligible[0]);
    let commute = |rule: &&ActiveReplacement<'_>| match (quantity_change(rule), first) {
        (Some(Some(a)), Some(Some(b))) => a.commutes_with(b),
        (a, b) => a == b,
    };
    eligible.iter().all(commute).then_some(0)
}

/// One effect that can still change a counted event (CR 616.1).
#[derive(Clone, Copy)]
enum Pending<'a> {
    /// CR 614.1d: applies even where no counter would be put yet.
    Giver(&'a EntryGiver),
    Rule(&'a ActiveReplacement<'a>),
}

impl Pending<'_> {
    fn key(self) -> ReplacementKey {
        match self {
            Self::Giver(giver) => giver.key,
            Self::Rule(rule) => rule.key,
        }
    }

    fn step(self) -> Result<Step, String> {
        let change = match self {
            Self::Giver(giver) => Some(QuantityModification::Add {
                amount: giver.amount.clone(),
            }),
            Self::Rule(rule) => quantity_change(rule)
                .ok_or("a counted event changes its count")?
                .cloned(),
        };
        Ok(Step {
            change,
            from_zero: matches!(self, Self::Giver(_)),
        })
    }
}

/// What a [`Pending`] effect does to the count; without a change, it leaves
/// nothing.
#[derive(PartialEq)]
struct Step {
    change: Option<QuantityModification>,
    from_zero: bool,
}

impl Step {
    fn apply(&self, amount: &Quantity) -> Quantity {
        (self.change.as_ref()).map_or_else(Quantity::zero, |change| change.apply(amount))
    }
}

/// CR 616.1f, 616.2: every total that some order of `left`, how many of each
/// step remain, makes of `amount`. None if there are too many ways to follow.
fn reachable_totals(
    steps: &[Step],
    amount: Quantity,
    left: Vec<usize>,
) -> Option<BTreeSet<Quantity>> {
    const MOST: usize = 2_000;
    let mut totals = BTreeSet::new();
    let mut followed = 0;
    // Each round applies one more effect, so equal ways meet in one round.
    let mut round = BTreeSet::from([(amount, left)]);
    while !round.is_empty() {
        followed += round.len();
        if followed > MOST {
            return None;
        }
        let mut next = BTreeSet::new();
        for (amount, left) in round {
            let mut settled = true;
            for (index, step) in steps.iter().enumerate() {
                if left[index] > 0 && (step.from_zero || amount > Quantity::zero()) {
                    let mut left = left.clone();
                    left[index] -= 1;
                    next.insert((step.apply(&amount), left));
                    settled = false;
                }
            }
            if settled {
                totals.insert(amount);
            }
        }
        round = next;
    }
    Some(totals)
}

/// Whether the same totals can follow whichever of the first `eligible` of
/// `pending` applies to `amount` next, so that nobody needs to choose. Too
/// many ways to follow leave the choice to the player (CR 616.1).
fn choice_is_idle(
    amount: &Quantity,
    pending: &[Pending<'_>],
    eligible: usize,
) -> Result<bool, String> {
    let mut steps: Vec<Step> = vec![];
    let mut left: Vec<usize> = vec![];
    let mut first = vec![];
    for (index, effect) in pending.iter().enumerate() {
        let step = effect.step()?;
        match steps.iter().position(|other| *other == step) {
            Some(known) => left[known] += 1,
            None => {
                if index < eligible {
                    first.push(steps.len());
                }
                steps.push(step);
                left.push(1);
            }
        }
    }
    if first.len() < 2 {
        return Ok(true);
    }
    let mut after = first.into_iter().map(|index| {
        let mut left = left.clone();
        left[index] -= 1;
        reachable_totals(&steps, steps[index].apply(amount), left)
    });
    let one = after.next().flatten();
    Ok(one.is_some() && after.all(|other| other == one))
}

/// CR 616.1: who chooses among the effects on `member`, now of `amount`.
fn order_request(
    member: &QuantityMember<'_>,
    amount: &Quantity,
    applied: Vec<ReplacementKey>,
    eligible: &[Pending<'_>],
) -> Result<OrderRequest, String> {
    let (chooser, holder, shown, detail) = match *member {
        QuantityMember::Counters {
            holder,
            controller,
            counter,
            shown,
            damage_source,
            ..
        } => (
            controller.ok_or("replacement needs a controlled permanent")?,
            holder,
            shown,
            QuantityOrder::Counters {
                counter: counter.clone(),
                amount: amount.clone(),
                damage_source,
            },
        ),
        QuantityMember::GainLife { player, source } => (
            player,
            TargetEntity::Player { player },
            None,
            QuantityOrder::GainLife {
                amount: amount.clone(),
                source,
            },
        ),
        QuantityMember::LoseLife { player } => (
            player,
            TargetEntity::Player { player },
            None,
            QuantityOrder::LoseLife {
                amount: amount.clone(),
            },
        ),
        QuantityMember::Mill { player } => (
            player,
            TargetEntity::Player { player },
            None,
            QuantityOrder::Mill {
                amount: amount.clone(),
            },
        ),
        QuantityMember::DrawCard { player, .. } => (
            player,
            TargetEntity::Player { player },
            None,
            QuantityOrder::Draw,
        ),
        QuantityMember::Mana { .. } => {
            return Err("quantity replacements must commute for this event".into());
        }
    };
    Ok(OrderRequest {
        chooser,
        holder,
        shown,
        choice: ReplacementChoice::Order {
            detail,
            applied,
            offered: eligible.iter().map(|effect| effect.key()).collect(),
            optional: (eligible.iter())
                .all(|effect| matches!(effect, Pending::Rule(rule) if rule.replacement.optional)),
        },
    })
}

fn settle_quantity(
    txn: &RulesTxn,
    member: QuantityMember<'_>,
    original: &Quantity,
    produced_by_effect: bool,
    givers: &[&EntryGiver],
) -> Result<QuantitySettlement, RuleError> {
    let mut amount = original.clone();
    let mut body = None;
    let inherited = match member {
        QuantityMember::DrawCard { inherited, .. } => inherited,
        _ => &[],
    };
    let mut applied: Vec<ReplacementKey> = vec![];
    if *original > Quantity::zero() || !givers.is_empty() {
        let rules = txn.live_quantity_rules()?;
        loop {
            // CR 614.16: an effect-only rule can apply after another
            // replacement puts counters, even if the original event wasn't an effect.
            let effect = produced_by_effect || !applied.is_empty();
            // CR 614.5: what already changed this event or the one it is part of.
            let spent = || (body::lineage(txn).iter()).chain(inherited).chain(&applied);
            let unspent = |key| spent().all(|other| *other != key);
            let mut changing: Vec<&ActiveReplacement<'_>> = vec![];
            for rule in &rules {
                if unspent(rule.key)
                    && !changing.iter().any(|other| rule.interchangeable(other))
                    && applies(txn, rule, &member, effect)?
                {
                    changing.push(rule);
                }
            }
            // Givers come first: a chooser with no preference adds before
            // it multiplies.
            let mut pending: Vec<Pending<'_>> = (givers.iter())
                .filter(|giver| unspent(giver.key))
                .map(|giver| Pending::Giver(giver))
                .collect();
            let given = pending.len();
            pending.extend(changing.iter().map(|rule| Pending::Rule(rule)));
            // CR 616.2: the others need a count to change.
            let eligible = if amount > Quantity::zero() {
                &pending[..]
            } else {
                &pending[..given]
            };
            if eligible.is_empty() {
                break;
            }
            let free = if given == 0 {
                free_choice(&member, &changing)
            } else {
                choice_is_idle(&amount, &pending, eligible.len())?.then_some(0)
            };
            let chosen = match free {
                Some(index) => eligible[index],
                None => {
                    let request =
                        order_request(&member, &amount, spent().copied().collect(), eligible)?;
                    let ReplacementAnswer::Order { key } = txn.replacement_answer(request)? else {
                        return Err("expected a replacement order answer".into());
                    };
                    let Some(key) = key else {
                        break;
                    };
                    *(eligible.iter().find(|effect| effect.key() == key))
                        .ok_or("replacement answer outside its offer")?
                }
            };
            if let Pending::Rule(rule) = chosen {
                let before: Vec<_> = inherited.iter().chain(&applied).copied().collect();
                body = body::of_effect(txn, &rule.key, body::descent(txn, &before), |_| {
                    let (player, amount) = match member {
                        QuantityMember::DrawCard { player, .. } => {
                            ((EventPlayerRole::DrawingPlayer, player), None)
                        }
                        QuantityMember::GainLife { player, .. } => (
                            (EventPlayerRole::GainingPlayer, player),
                            Some(amount.clone()),
                        ),
                        _ => return Err("this event has no instructions instead".into()),
                    };
                    Ok(triggers::EventBinding::replaced(Some(player), [], amount))
                })?;
            }
            amount = chosen.step()?.apply(&amount);
            applied.push(chosen.key());
            // CR 121.6b: the next event is a child draw, with its
            // own library and history, never a multiplied instruction.
            if matches!(member, QuantityMember::DrawCard { .. }) {
                break;
            }
        }
    }
    let (holder, counter, player) = match member {
        QuantityMember::Counters {
            holder, counter, ..
        } => match holder {
            TargetEntity::Object { object } => (Some(object), Some(counter.clone()), None),
            TargetEntity::Player { player } => (None, Some(counter.clone()), Some(player)),
        },
        QuantityMember::DrawCard { player, .. }
        | QuantityMember::LoseLife { player }
        | QuantityMember::Mill { player } => (None, None, Some(player)),
        QuantityMember::GainLife { player, source } => (source, None, Some(player)),
        QuantityMember::Mana {
            source, recipient, ..
        } => (Some(source), None, Some(recipient)),
    };
    Ok(QuantitySettlement {
        application: QuantityApplication {
            holder,
            counter,
            player,
            original: original.clone(),
            amount,
            applied,
        },
        body,
    })
}
pub(in crate::engine) fn replace_draw(
    txn: &RulesTxn,
    player: PlayerId,
    inherited: &[ReplacementKey],
) -> Result<QuantitySettlement, RuleError> {
    let rules = &txn.state.rules;
    let member = QuantityMember::DrawCard {
        player,
        first_in_draw_step: rules.turn.step == TurnStep::Draw
            && rules.active == Some(player)
            && !rules.history.drew_in_step(player),
        inherited,
    };
    settle_quantity(txn, member, &Quantity::from(1), false, &[])
}
pub(super) fn replace_life_gain(
    txn: &RulesTxn,
    player: PlayerId,
    source: Option<ObjectId>,
    amount: &Quantity,
) -> Result<QuantitySettlement, RuleError> {
    // CR 119.7: a gain the player can't make doesn't happen and isn't an
    // event, so no replacement applies to it (CR 614.1) and nothing
    // triggers; the total stays as it was.
    if txn.player_restricted(player, PlayerAction::GainLife)? {
        return Ok(QuantitySettlement {
            application: QuantityApplication {
                holder: source,
                player: Some(player),
                counter: None,
                original: amount.clone(),
                amount: Quantity::zero(),
                applied: vec![],
            },
            body: None,
        });
    }
    let member = QuantityMember::GainLife { player, source };
    settle_quantity(txn, member, amount, false, &[])
}
pub(super) fn apply_life_gain(
    txn: &mut RulesTxn,
    QuantitySettlement { application, body }: QuantitySettlement,
) -> Result<LifeChange, String> {
    let player = application.player.ok_or("missing life gain recipient")?;
    let life = &mut txn.rules_mut().players[player.0 as usize].life;
    let previous = life.clone();
    life.add(&application.amount);
    let change = LifeChange {
        player,
        previous,
        current: life.clone(),
        source: application.holder,
    };
    txn.record_quantity(application);
    body::queue(txn, body)?;
    Ok(change)
}
pub(super) fn replace_life_loss(
    txn: &RulesTxn,
    player: PlayerId,
    amount: &Quantity,
) -> Result<QuantityApplication, RuleError> {
    // CR 119.8: a loss the player can't take doesn't happen, so nothing
    // replaces it.
    if txn.player_restricted(player, PlayerAction::LoseLife)? {
        return Ok(QuantityApplication {
            holder: None,
            player: Some(player),
            counter: None,
            original: amount.clone(),
            amount: Quantity::zero(),
            applied: vec![],
        });
    }
    txn.replace_quantity(QuantityMember::LoseLife { player }, amount, false)
}
pub(super) fn apply_life_loss(
    txn: &mut RulesTxn,
    application: QuantityApplication,
) -> Result<LifeChange, String> {
    let player = application.player.ok_or("missing life loss recipient")?;
    let (previous, current) =
        txn.rules_mut().players[player.0 as usize].lose_life(&application.amount);
    txn.record_quantity(application);
    Ok(LifeChange {
        player,
        previous,
        current,
        source: None,
    })
}

pub(super) fn record_quantity(txn: &mut RulesTxn, application: QuantityApplication) {
    // CR 614.11: "the next time" is used up.
    let used = |effect: &effects::ResolvedEffect| {
        let key = ReplacementKey::Effect {
            effect: EffectKey::Resolved { id: effect.id },
        };
        matches!(&effect.kind, ResolvedEffectKind::Replacement { replacement, .. }
            if replacement.uses == ReplacementUses::Next)
            && application.applied.contains(&key)
    };
    if txn.state.rules.effects.iter().any(used) {
        txn.rules_mut().effects.retain(|effect| !used(effect));
    }
    // Counter settlement checks the committed amount even if no quantity
    // replacement applied. The trace still projects replacement lineage.
    if application.counter.is_some() || !application.applied.is_empty() {
        txn.quantity_log.push(application);
    }
}
