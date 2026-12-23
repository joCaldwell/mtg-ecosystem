//! What the combat damage still to come would do to each attacked player,
//! read from the engine's own damage steps run on a copy (CR 510).
use super::*;
use std::panic::{AssertUnwindSafe, catch_unwind};

/// Rule steps one forecast may take on its copy.
const STEP_LIMIT: u32 = 1_000;

impl RulesTxn {
    /// Each seat's rows. A seat paying for its declaration reads them as if
    /// that declaration were made.
    #[inline]
    pub fn combat_forecasts(&self) -> [Vec<CombatForecast>; 4] {
        combat_forecasts(self)
    }

    /// `viewer`'s rows as if it declared `picks`, which may be half made.
    #[inline]
    pub fn draft_combat_forecast(
        &self,
        viewer: PlayerId,
        picks: &[Vec<u32>],
    ) -> Result<Vec<CombatForecast>, String> {
        draft_combat_forecast(self, viewer, picks)
    }
}

/// A player's loss as one check found it (CR 704.5).
struct Loss {
    player: PlayerId,
    reason: PlayerLossReason,
    /// CR 903.10a: the commanders with 21 or more damage to this player.
    commanders: Vec<CardId>,
}

/// The copy once its damage is dealt.
struct Outcome {
    after: RulesTxn,
    damage: [Quantity; 4],
    losses: Vec<Loss>,
}

fn combat_forecasts(txn: &RulesTxn) -> [Vec<CombatForecast>; 4] {
    guarded(|| {
        let mut seats = forecast(txn);
        if let Some(player) = declaration_cost::paying_declaration(txn) {
            seats[player.0 as usize] = guarded(|| {
                let mut copy = scratch(txn);
                declaration_cost::declare_open_payment(txn, &mut copy)?;
                Ok(std::mem::take(&mut forecast(&copy)[player.0 as usize]))
            })
            .unwrap_or_default();
        }
        Ok(seats)
    })
    .unwrap_or_default()
}

fn draft_combat_forecast(
    txn: &RulesTxn,
    viewer: PlayerId,
    picks: &[Vec<u32>],
) -> Result<Vec<CombatForecast>, String> {
    guarded(|| {
        let mut copy = scratch(txn);
        declaration_cost::declare_draft(txn, &mut copy, viewer, picks)?;
        let mut rows = std::mem::take(&mut forecast(&copy)[viewer.0 as usize]);
        if picks.iter().all(Vec::is_empty) {
            for row in rows.iter_mut().filter(|row| row.player == viewer) {
                row.blocks = false;
            }
        }
        Ok(rows)
    })
}

/// A forecast never fails the caller, even by a broken invariant.
fn guarded<T>(run: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(run)).unwrap_or_else(|_| Err("the forecast panicked".into()))
}

/// A copy that publishes nothing and has no work of its own left.
fn scratch(txn: &RulesTxn) -> RulesTxn {
    let mut copy = txn.fork();
    copy.in_rule_step = true;
    copy.trace = TraceEvidence::new(TraceMode::Off);
    copy.table_events = None;
    copy.actual_journal = None;
    copy.replacement_answers = None;
    let rules = copy.rules_mut();
    rules.pending = None;
    // The old frame may name a parent in the list cleared here.
    rules.frame = Frame::Priority;
    rules.frames.clear();
    rules.interrupted.clear();
    rules.replacement_bodies.clear();
    copy
}

/// The rows of every seat for the attack as declared on `txn`.
fn forecast(txn: &RulesTxn) -> [Vec<CombatForecast>; 4] {
    let rules = &txn.state.rules;
    let attacked: Vec<_> = (rules.original_seating.iter().copied())
        .filter(|&player| {
            let on = crate::query::Attacked::Player(player);
            txn.is_live(player) && rules.combat.iter().any(|a| a.attacked() == on)
        })
        .collect();
    let Some(steps) = steps_to_come(txn).filter(|_| !attacked.is_empty()) else {
        return Default::default();
    };
    let outcome = (!dealing(txn))
        .then(|| guarded(|| deal(txn, steps)).ok())
        .flatten();
    let undeclared = declaration_cost::undeclared_blockers(txn);
    std::array::from_fn(|seat| {
        let hidden = hidden_commanders(txn, PlayerId(seat as u8));
        (attacked.iter())
            .map(|&player| CombatForecast {
                player,
                blocks: match rules.turn.step {
                    TurnStep::DeclareAttackers => false,
                    TurnStep::DeclareBlockers => {
                        !matches!(rules.frame, Frame::EnterStep) && !undeclared.contains(&player)
                    }
                    _ => true,
                },
                result: outcome
                    .as_ref()
                    .map(|outcome| row(txn, outcome, seat, player, &hidden)),
            })
            .collect()
    })
}

/// Whether combat damage is being divided or dealt right now.
fn dealing(txn: &RulesTxn) -> bool {
    txn.state.rules.all_frames().any(|frame| match frame {
        Frame::Damage | Frame::DamageChoice { .. } => true,
        Frame::SettleBatch { batch } => matches!(batch.completion, BatchCompletion::Combat { .. }),
        _ => false,
    })
}

/// CR 510.4: the damage steps not yet dealt; None outside those of combat
/// that lead to one.
fn steps_to_come(txn: &RulesTxn) -> Option<&'static [TurnStep]> {
    use TurnStep::{CombatDamage, DeclareAttackers, DeclareBlockers, FirstStrikeDamage};
    let turn = &txn.state.rules.turn;
    let entering = matches!(txn.state.rules.frame, Frame::EnterStep);
    match turn.step {
        _ if turn.ending => None,
        DeclareAttackers | DeclareBlockers => Some(&[FirstStrikeDamage, CombatDamage]),
        FirstStrikeDamage if entering => Some(&[FirstStrikeDamage, CombatDamage]),
        FirstStrikeDamage => Some(&[CombatDamage]),
        CombatDamage if entering || dealing(txn) => Some(&[CombatDamage]),
        _ => None,
    }
}

/// CR 708.5: the face-down commanders `viewer` may not look at.
fn hidden_commanders(txn: &RulesTxn, viewer: PlayerId) -> Vec<CardId> {
    present_battlefield(txn)
        .into_iter()
        .filter(|o| txn.is_face_down(o.id) && !txn.component_visible(viewer, o))
        .flat_map(|o| txn.commander_cards(o.components()))
        .collect()
}

fn row(
    before: &RulesTxn,
    outcome: &Outcome,
    seat: usize,
    player: PlayerId,
    hidden: &[CardId],
) -> CombatForecastResult {
    let after = &outcome.after.state.rules;
    let poison = |txn: &RulesTxn| {
        txn.state.rules.players[player.0 as usize]
            .counter_count(mtg_contracts::kir::PlayerCounterKind::Poison)
    };
    let mut poison_added = poison(&outcome.after);
    poison_added.subtract(&poison(before));
    let earlier = &before.state.rules.commanders.records;
    let mut commanders: Vec<_> = (after.commanders.records.iter().enumerate())
        .filter(|(_, (card, _))| !hidden.contains(card))
        .filter_map(|(index, (card, history))| {
            let total = history.combat_damage.get(&player)?;
            (earlier[card].combat_damage.get(&player) != Some(total)).then(|| {
                CommanderDamageForecast {
                    designation: format!("v{seat}-c{index}"),
                    damage: total.clone(),
                }
            })
        })
        .collect();
    commanders.sort_by(|a, b| b.damage.cmp(&a.damage));
    CombatForecastResult {
        damage: outcome.damage[player.0 as usize].clone(),
        life: after.players[player.0 as usize].life.clone(),
        poison_added,
        poison: poison(&outcome.after),
        commanders,
        loses: (outcome.losses.iter())
            .filter(|loss| loss.player == player)
            .find_map(|loss| match loss.reason {
                PlayerLossReason::Life => Some(ForecastLoss::Life),
                PlayerLossReason::Poison => Some(ForecastLoss::Poison),
                _ => (loss.commanders.iter().any(|card| !hidden.contains(card)))
                    .then_some(ForecastLoss::CommanderDamage),
            }),
    }
}

/// Deal `steps`' damage on a copy. An error is any reason to give no numbers.
fn deal(txn: &RulesTxn, steps: &[TurnStep]) -> Result<Outcome, String> {
    let mut outcome = Outcome {
        after: scratch(txn),
        damage: Default::default(),
        losses: vec![],
    };
    let copy = &mut outcome.after;
    let mut left = STEP_LIMIT;
    for &step in steps {
        settle_state_based_actions(copy, &mut left)?;
        if step == TurnStep::FirstStrikeDamage {
            // CR 510.4: without one of these this step doesn't happen.
            let strikers = copy.first_strikers()?;
            if strikers.is_empty() {
                continue;
            }
            copy.rules_mut().first_strike_participants = strikers;
        }
        if learned_something(txn, copy) {
            return Err("what comes before the damage shows a hidden card".into());
        }
        copy.rules_mut().turn.step = step;
        copy.rules_mut().frame = Frame::Damage;
        let ((), journal) = copy.with_actual_journal(|copy| run(copy, &mut left))?;
        for actual in &journal.actuals {
            if let Some(Facet::Damage {
                hit,
                counters: false,
                ..
            }) = actual.facet(FacetKind::Damage)
                && let DamageRecipient::Player { player } = hit.recipient
            {
                outcome.damage[player.0 as usize].add(&hit.amount);
            }
        }
        outcome.losses.extend(losses(copy)?);
    }
    // CR 704.3: what keeps a player in the game may die in the same combat.
    let spared = |p| loss_reason(copy, p).is_some() && outcome.losses.iter().all(|l| l.player != p);
    if copy.live_players().into_iter().any(spared) {
        let later = guarded(|| {
            let mut later = scratch(copy);
            settle_state_based_actions(&mut later, &mut left)?;
            (!learned_something(txn, &later))
                .then(|| losses(&later))
                .transpose()
        });
        outcome
            .losses
            .extend(later.ok().flatten().unwrap_or_default());
    }
    Ok(outcome)
}

/// The losses one check finds.
fn losses(copy: &RulesTxn) -> Result<Vec<Loss>, String> {
    let found = find_state_based_actions(copy)?.occurrences.into_iter();
    let loss = |event| match event {
        ProposedEvent::Lose { player, reason } => Some(Loss {
            player,
            reason,
            commanders: copy.state.rules.commanders.lethal_to(player).collect(),
        }),
        _ => None,
    };
    Ok(found.filter_map(loss).collect())
}

/// Step until the work on the copy is done, dividing damage as each question
/// suggests. Any other question ends the forecast.
fn run(copy: &mut RulesTxn, left: &mut u32) -> Result<(), String> {
    loop {
        let rules = &copy.state.rules;
        if rules.interrupted.is_empty() && matches!(rules.frame, Frame::Stabilize { .. }) {
            return Ok(());
        }
        if let Some(decision) = copy.pending_decision()? {
            let (
                Reason::CombatDamage { .. },
                Shape::Distribute {
                    default_amounts, ..
                }
                | Shape::CombatDistribute {
                    default_amounts, ..
                },
            ) = (&decision.reason, &decision.shape)
            else {
                return Err("the damage waits for a choice".into());
            };
            let input = AcceptedInput {
                decision_id: decision.id,
                player: decision.player,
                answer: Answer::Distribute {
                    amounts: default_amounts.clone(),
                },
            };
            copy.rules_mut().pending = Some(PendingInput { input, decision });
        }
        *left = left.checked_sub(1).ok_or("the forecast takes too long")?;
        copy.step_first_batch = Some(copy.state.rules.next_batch_id);
        copy.step()?;
    }
}

/// CR 704.3, except that nobody loses the game, no commander is offered its
/// return and no trigger is placed.
fn settle_state_based_actions(copy: &mut RulesTxn, left: &mut u32) -> Result<(), String> {
    loop {
        let mut found = find_state_based_actions(copy)?;
        if !found.legends.is_empty() {
            return Err("the legend rule waits for a choice".into());
        }
        (found.occurrences).retain(|event| !matches!(event, ProposedEvent::Lose { .. }));
        if found.occurrences.is_empty() {
            return copy.consume_checked_deathtouch(&found.checked_deathtouch);
        }
        let parent = copy.save_frame(Frame::Priority);
        let resume = copy.save_frame(Frame::Stabilize {
            resume: parent,
            cleanup: false,
            changed: true,
        });
        copy.settle_event_batch(
            BatchCause::StateBased,
            found.occurrences,
            BatchCompletion::StateBased {
                resume,
                checked: found.checked_deathtouch,
                kept: vec![],
            },
        )?;
        run(copy, left)?;
    }
}

/// Whether the copy turned over a card or a random outcome that nobody has
/// seen in the game yet.
fn learned_something(txn: &RulesTxn, copy: &RulesTxn) -> bool {
    let (was, is) = (&txn.state.rules, &copy.state.rules);
    let left = |o: &&Object| copy.current(o.id).is_err();
    was.next_random_outcome != is.next_random_outcome
        || (present_battlefield(txn).iter()).any(|o| txn.is_face_down(o.id) && left(o))
        || (was.objects.values())
            .filter(|o| matches!(o.zone, Zone::Hand { .. }))
            .any(|o| left(&o))
        || was.libraries.iter().any(|(owner, cards)| {
            let now = &is.libraries[owner];
            now != cards && cards.iter().any(|card| !now.contains(card))
        })
}
