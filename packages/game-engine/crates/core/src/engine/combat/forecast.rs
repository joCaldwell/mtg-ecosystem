//! What the combat damage still to come would do to each attacked player
//! and planeswalker, read from the engine's own damage steps run on a copy (CR 510).
use super::*;
use std::panic::{AssertUnwindSafe, catch_unwind};

/// Rule steps one forecast may take on its copy.
const STEP_LIMIT: u32 = 1_000;

impl RulesTxn {
    /// Each seat's rows. A seat paying for its declaration reads them as if
    /// that declaration were made.
    #[inline]
    pub fn combat_forecasts(&self) -> Seats<Vec<CombatForecast>> {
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
    damage: BTreeMap<DamageRecipient, Quantity>,
    losses: Vec<Loss>,
    /// CR 704.5g: attacked permanents the next check removes.
    dying: Vec<ObjectId>,
}

impl Outcome {
    fn dealt(&self, to: DamageRecipient) -> Quantity {
        self.damage.get(&to).cloned().unwrap_or_default()
    }
}

fn combat_forecasts(txn: &RulesTxn) -> Seats<Vec<CombatForecast>> {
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
    .unwrap_or_else(|_| txn.seating().seats(|_| vec![]))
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
fn forecast(txn: &RulesTxn) -> Seats<Vec<CombatForecast>> {
    let rules = &txn.state.rules;
    // Players in seating order, then their permanents; each with its player.
    let mut attacked: Vec<(DamageRecipient, PlayerId)> = vec![];
    for attack in &rules.combat {
        let on = txn.combat_defender(attack).map(|on| (on, attack.defender));
        attacked.extend(on.filter(|on| !attacked.contains(on)));
    }
    attacked.sort_by_key(|(on, player)| (matches!(on, DamageRecipient::Permanent { .. }), *player));
    let Some(steps) = steps_to_come(txn).filter(|_| !attacked.is_empty()) else {
        return txn.seating().seats(|_| vec![]);
    };
    let outcome = (!dealing(txn))
        .then(|| guarded(|| deal(txn, steps, &attacked)).ok())
        .flatten();
    let undeclared = declaration_cost::undeclared_blockers(txn);
    txn.seating().seats(|viewer| {
        let hidden = hidden_commanders(txn, viewer);
        let told = |&(on, player): &(DamageRecipient, PlayerId)| {
            let permanent = match on {
                DamageRecipient::Player { .. } => None,
                DamageRecipient::Permanent { object } => Some(txn.handle_for(viewer, object).ok()?),
            };
            Some(CombatForecast {
                player,
                permanent,
                blocks: match rules.turn.step {
                    TurnStep::DeclareAttackers => false,
                    TurnStep::DeclareBlockers => {
                        !matches!(rules.frame, Frame::EnterStep) && !undeclared.contains(&player)
                    }
                    _ => true,
                },
                result: outcome.as_ref().map(|outcome| match on {
                    DamageRecipient::Player { player } => {
                        row(txn, outcome, usize::from(viewer.0), player, &hidden)
                    }
                    DamageRecipient::Permanent { object } => permanent_row(outcome, object),
                }),
            })
        };
        attacked.iter().filter_map(told).collect()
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
        damage: outcome.dealt(DamageRecipient::Player { player }),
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

/// CR 120.3c: a planeswalker loses that much loyalty.
fn permanent_row(outcome: &Outcome, object: ObjectId) -> CombatForecastResult {
    let left = (outcome.after.current(object).ok())
        .filter(|o| o.present_on_battlefield() && !outcome.dying.contains(&object))
        .map(|o| o.counters_of(Some(&mtg_contracts::kir::CounterKind::Loyalty)));
    CombatForecastResult {
        damage: outcome.dealt(DamageRecipient::Permanent { object }),
        life: left.unwrap_or_default(),
        poison_added: Quantity::zero(),
        poison: Quantity::zero(),
        commanders: vec![],
        loses: None,
    }
}

/// Deal `steps`' damage on a copy. An error is any reason to give no numbers.
fn deal(
    txn: &RulesTxn,
    steps: &[TurnStep],
    attacked: &[(DamageRecipient, PlayerId)],
) -> Result<Outcome, String> {
    let mut outcome = Outcome {
        after: scratch(txn),
        damage: Default::default(),
        losses: vec![],
        dying: vec![],
    };
    // An open CR 704.3 check has not committed its choices yet. Forecast
    // the attack as it stands, without choosing for any seat on the copy.
    let checking = txn
        .state
        .rules
        .levels()
        .flat_map(|(_, parents)| parents)
        .any(|f| matches!(f, Frame::Stabilize { .. }));
    let mut open = OpenCheck {
        allow_legends: checking,
        can_defer: checking,
        deferred: Vec::new(),
    };
    let copy = &mut outcome.after;
    let mut left = STEP_LIMIT;
    for &step in steps {
        settle_state_based_actions(copy, &mut left, &mut open)?;
        open.can_defer = false;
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
        let (stop, journal) = copy.with_actual_journal(|copy| run(copy, &mut left))?;
        if matches!(stop, Stop::Choice) {
            return Err("the damage waits for a choice".into());
        }
        for actual in &journal.actuals {
            if let Some(Facet::Damage {
                hit, counters, ..
            }) = actual.facet(FacetKind::Damage)
                // CR 120.3b-c: such damage costs a planeswalker loyalty all the
                // same, but a player no life.
                && !(*counters && matches!(hit.recipient, DamageRecipient::Player { .. }))
            {
                let dealt = outcome.damage.entry(hit.recipient).or_default();
                dealt.add(&hit.amount);
            }
        }
        outcome.losses.extend(losses(copy)?);
    }
    // CR 704.3: what keeps a player in the game may die in the same combat, and
    // so may an attacked planeswalker that is a creature.
    let spared = |p| loss_reason(copy, p).is_some() && outcome.losses.iter().all(|l| l.player != p);
    let on_table =
        |of: &RulesTxn, object| of.current(object).is_ok_and(Object::present_on_battlefield);
    let creatures: Vec<_> = (attacked.iter())
        .filter_map(|(on, _)| match *on {
            DamageRecipient::Permanent { object } => Some(object),
            DamageRecipient::Player { .. } => None,
        })
        .filter(|&object| {
            on_table(copy, object)
                && (copy.characteristics(object)).is_ok_and(|c| c.has_type(CardKind::Creature))
        })
        .collect();
    let spares = copy.live_players().into_iter().any(spared);
    if spares || !creatures.is_empty() {
        let later = guarded(|| {
            let mut later = scratch(copy);
            settle_state_based_actions(&mut later, &mut left, &mut open)?;
            if learned_something(txn, &later) {
                return Err("the next check shows a hidden card".into());
            }
            let gone = creatures.into_iter().filter(|&o| !on_table(&later, o));
            let losses = if spares { losses(&later)? } else { vec![] };
            Ok((losses, gone.collect::<Vec<_>>()))
        });
        let (losses, dying) = later.unwrap_or_default();
        outcome.losses.extend(losses);
        outcome.dying = dying;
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

enum Stop {
    Complete,
    Choice,
}

/// Divide damage as suggested. Stop before answering any other question.
fn run(copy: &mut RulesTxn, left: &mut u32) -> Result<Stop, String> {
    loop {
        let rules = &copy.state.rules;
        if rules.interrupted.is_empty() && matches!(rules.frame, Frame::Stabilize { .. }) {
            return Ok(Stop::Complete);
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
                return Ok(Stop::Choice);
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
        match copy.step() {
            Ok(()) => {}
            Err(RuleError::ReplacementOrder(_)) => return Ok(Stop::Choice),
            Err(error) => return Err(error.into()),
        }
    }
}

/// Only the wave waiting on the live table may be left unresolved. Later
/// sweeps still have to settle new events, e.g. deaths from first strike.
struct OpenCheck {
    allow_legends: bool,
    can_defer: bool,
    deferred: Vec<ProposedEvent>,
}

/// CR 704.3, except that nobody loses the game, no commander is offered its
/// return and no trigger is placed.
fn settle_state_based_actions(
    copy: &mut RulesTxn,
    left: &mut u32,
    open: &mut OpenCheck,
) -> Result<(), String> {
    loop {
        let mut found = find_state_based_actions(copy)?;
        // The sweep already leaves unchosen legends in play. Still settle
        // other actions, including deaths between the two damage steps.
        if !open.allow_legends && !found.legends.is_empty() {
            return Err("the legend rule waits for a choice".into());
        }
        found.occurrences.retain(|event| {
            !matches!(event, ProposedEvent::Lose { .. }) && !open.deferred.contains(event)
        });
        if found.occurrences.is_empty() {
            return copy.consume_checked_deathtouch(&found.checked_deathtouch);
        }
        let before = open
            .can_defer
            .then(|| (scratch(copy), found.occurrences.clone()));
        let parent = copy.save_frame(Frame::Priority);
        let resume = copy.save_frame(Frame::Stabilize {
            resume: parent,
            cleanup: false,
            changed: true,
        });
        let batch = copy.settle_event_batch(
            BatchCause::StateBased,
            found.occurrences,
            BatchCompletion::StateBased {
                resume,
                checked: found.checked_deathtouch,
                kept: vec![],
            },
        );
        // Some batch operations defer a replacement request to the transaction
        // boundary. The forecast steps directly, so observe it here too.
        let stop = match batch.and_then(|()| run(copy, left)) {
            Err(_) if copy.replacement_request.is_some() => Stop::Choice,
            result => result?,
        };
        if matches!(stop, Stop::Choice) {
            // A replacement or other question can interrupt the batch. No
            // part of that wave counts, nor may we use a reveal it made.
            let Some((before, wave)) = before.filter(|(old, _)| !learned_something(old, copy))
            else {
                return Err("a state-based action waits for a choice".into());
            };
            open.deferred = wave;
            *copy = before;
            return Ok(());
        }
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
