//! Site-specific leaf, amount, and history readers for condition evaluation.
use super::{CondCtx, TriggerRead, TriggerStage, Walk, witnessed_cast};
use crate::engine::history_query::{self, HistoryContext};
use crate::engine::{
    CastOptionKey, Characteristics, ObjectBefore, PaidOptions, PlayerId, Quantity, RulesTxn,
    TargetUse, TriggerEventWitness, Zone, triggers,
};
use crate::query::{self, Tri};
use mtg_contracts::kir::{
    Amount, Cond, HistoryQuery, HistoryWindow, PlayerExpr, Pred, Ref, Resolved, SetExpr, Stat,
};

// The operand reads, by site.
impl Walk<'_, '_, '_> {
    fn bound_var(&self, id: u32) -> Result<PlayerId, String> {
        self.vars
            .iter()
            .rev()
            .find(|(var, _)| *var == id)
            .map(|(_, player)| *player)
            .ok_or_else(|| "unbound condition player".into())
    }

    /// The players `expr` denotes, in seat order.
    pub(super) fn read_players(&self, expr: &PlayerExpr) -> Result<Vec<PlayerId>, String> {
        let txn = self.txn;
        let you = self.ctx.you(txn)?;
        Ok(match expr {
            _ if expr.is_you() => vec![you],
            player if player.is_opponents_of_you() => txn.opponents(you),
            PlayerExpr::EachPlayer => txn.live_players(),
            PlayerExpr::Is {
                who: Ref::ActivePlayer,
            } => txn.state.rules.active.into_iter().collect(),
            PlayerExpr::Is {
                who: Ref::BoundVar { id },
            } => vec![self.bound_var(*id)?],
            PlayerExpr::Is {
                who: Ref::EventPlayer { role },
            } if let CondCtx::Trigger(read) = self.ctx => vec![
                read.witness
                    .comparison_player(*role)
                    .ok_or("missing condition event player")?,
            ],
            _ => return Err("condition player has no binding at this site".into()),
        })
    }

    pub(super) fn one_player(&self, expr: &PlayerExpr) -> Result<PlayerId, String> {
        match self.read_players(expr)?.as_slice() {
            [player] => Ok(*player),
            _ => Err("condition reads one player".into()),
        }
    }

    pub(super) fn read_leaf(&self, cond: &Cond) -> Result<Option<bool>, String> {
        let txn = self.txn;
        Ok(match (self.ctx, cond) {
            // CR 400.7, 603.4, 702.26b: no LKI for existence.
            (
                CondCtx::Trigger(read),
                Cond::Exists {
                    set:
                        SetExpr::One {
                            object: Ref::Source,
                        },
                },
            ) => Some(
                txn.current(read.source)
                    .is_ok_and(|o| o.phased_out.is_none()),
            ),
            // CR 604.1: the source, or what it is attached to, if anything.
            (
                CondCtx::Static { source, at },
                Cond::Satisfies {
                    object: object @ (Ref::Source | Ref::AttachedTo),
                    filter,
                },
            ) => {
                let host = || (source.attached_to).and_then(crate::engine::AttachmentHost::object);
                let read = match object {
                    Ref::AttachedTo => host().and_then(|id| txn.current(id).ok()),
                    _ => Some(*source),
                };
                read.map(|object| {
                    let holder = crate::engine::effects::Holder::of(txn, source);
                    txn.described_at(filter, holder, object, *at, None)
                })
                .transpose()?
            }
            (
                CondCtx::Resolution { .. },
                Cond::Satisfies {
                    object: Ref::Source,
                    filter,
                },
            ) => {
                let entry = txn.entry(txn.kernel_root()?.stack_id)?;
                Some(txn.current(entry.source_id()?).is_ok_and(|o| {
                    o.present_on_battlefield()
                        && query::matches_pred(&txn.object_facts(o), entry.controller, filter)
                            == Tri::Yes
                }))
            }
            (CondCtx::Static { source, at }, Cond::Exists { set }) => {
                Some(!txn.static_members(source, set, *at, &self.vars)?.is_empty())
            }
            (CondCtx::Resolution { task }, Cond::Exists { set }) => {
                let counted = txn.counted_objects(task, set)?;
                Some(matches!(counted, Resolved::Present(objects) if !objects.is_empty()))
            }
            (CondCtx::Entry { entrant }, Cond::Exists { set }) => {
                Some(txn.entry_count(entrant, set)? > 0)
            }
            (_, Cond::Exists { set }) => Some(self.current_count(set)? > 0),
            (CondCtx::Static { source, .. }, Cond::Among { player, players }) => {
                let denoted = self.read_players(player)?;
                Some(
                    denoted
                        .into_iter()
                        .any(|player| txn.static_player(players, txn.seats(source), player)),
                )
            }
            (CondCtx::Resolution { task }, Cond::Among { player, players }) => {
                match (
                    txn.denoted_players(task, player)?,
                    txn.denoted_players(task, players)?,
                ) {
                    (Resolved::Present(player), Resolved::Present(players)) => {
                        Some(player.iter().any(|player| players.contains(player)))
                    }
                    _ => None,
                }
            }
            // CR 602.5, 726.3, 702.131c. The activation site admits only "you".
            (CondCtx::Activation { player, .. }, Cond::Designated { designation, .. }) => {
                Some(txn.holds_designation(*player, *designation))
            }
            (
                CondCtx::Static { source, .. },
                Cond::Designated {
                    designation,
                    players,
                },
            ) => Some(txn.live_players().into_iter().any(|holder| {
                txn.holds_designation(holder, *designation)
                    && txn.static_player(players, txn.seats(source), holder)
            })),
            (
                CondCtx::Trigger(_) | CondCtx::Resolution { .. } | CondCtx::Rule { .. },
                Cond::Designated {
                    designation,
                    players,
                },
            ) => Some(
                self.read_players(players)?
                    .into_iter()
                    .any(|holder| txn.holds_designation(holder, *designation)),
            ),
            // CR 118.12: an earlier step's does / doesn't / can't.
            (
                CondCtx::Resolution { task },
                Cond::Past {
                    of: mtg_contracts::kir::Past::Kept { id },
                    is,
                },
            ) => Some(txn.kept_decision(task, *id)? == Some(*is)),
            (_, Cond::DeclaredAttackers { .. }) => {
                return Err("declared attackers are read with their witness".into());
            }
            (CondCtx::Static { source, .. }, Cond::ChoseWord { of, word }) => {
                Some(txn.kept(source).has_word(of, word))
            }
            (CondCtx::Rule { source, .. }, Cond::ChoseWord { of, word }) => Some(
                (source.and_then(|id| txn.current(id).ok()))
                    .is_some_and(|source| txn.kept(source).has_word(of, word)),
            ),
            // CR 113.7a: a source that left is read as it last existed.
            (CondCtx::Trigger(read), Cond::ChoseWord { of, word }) => {
                match txn.current(read.source) {
                    Ok(source) => Some(txn.kept(source).has_word(of, word)),
                    Err(_) if read.last_known.object == read.source => {
                        Some(read.last_known.kept().has_word(of, word))
                    }
                    Err(_) => None,
                }
            }
            // CR 608.2d: a player who left before answering has no word.
            (CondCtx::Resolution { task }, Cond::ChoseWord { of, word }) => Some(
                matches!(task.answer(of), Some(mtg_contracts::kir::PickedValue::Word { word: chosen }) if chosen == word),
            ),
            (_, Cond::ChoseWord { .. }) => return Err("a chosen word has no reader here".into()),
            (_, Cond::DayNight { is }) => Some(txn.state.rules.day_night == Some(*is)),
            (_, Cond::CurrentPhase { phase, ordinal }) => Some(txn.in_phase(*phase, *ordinal)),
            (_, Cond::Past { .. }) => return Err("decision has no reader at this site".into()),
            (_, Cond::Among { player, players }) => {
                let denoted = self.read_players(player)?;
                let players = self.read_players(players)?;
                Some(denoted.iter().any(|player| players.contains(player)))
            }
            (
                CondCtx::Trigger(read),
                Cond::Satisfies {
                    object: Ref::EventObject { role },
                    filter,
                },
            ) => trigger_event_object_satisfies(txn, read, *role, filter)?,
            (
                CondCtx::Trigger(read),
                Cond::Satisfies {
                    object: Ref::Source,
                    filter,
                },
            ) => trigger_source_satisfies(txn, read, filter),
            // CR 611.2b, 400.7: the effect's source incarnation as it is now,
            // absent once it is gone from the battlefield.
            (
                CondCtx::Effect {
                    source, controller, ..
                },
                Cond::Satisfies {
                    object: Ref::Source,
                    filter,
                },
            ) => txn.duration_battlefield(*source).then(|| {
                txn.current(*source).is_ok_and(|o| {
                    query::matches_pred(&txn.object_facts(o), *controller, filter) == Tri::Yes
                })
            }),
            // CR 611.2b, 400.7a: "until you lose control of it" reads the
            // one captured recipient still the same object: the spell, then
            // the permanent it became. None remains once it is gone (a
            // countered spell), and the effect ends.
            (
                CondCtx::Effect {
                    controller,
                    recipients,
                    ..
                },
                Cond::Satisfies {
                    object: Ref::Recipient,
                    filter,
                },
            ) => {
                let mut live = recipients.iter().filter_map(|id| txn.current(*id).ok());
                Some(match (live.next(), live.next()) {
                    // CR 702.26f: phasing preserves the incarnation but
                    // ends a duration tracking the absent permanent.
                    (Some(o), None) if o.zone == Zone::Stack || txn.duration_battlefield(o.id) => {
                        query::matches_pred(&txn.object_facts(o), *controller, filter) == Tri::Yes
                    }
                    _ => false,
                })
            }
            // CR 506.4, 208.1: the source's own current facts.
            (
                CondCtx::Activation {
                    player,
                    source: Some(source),
                    ..
                }
                | CondCtx::Rule {
                    controller: player,
                    source: Some(source),
                },
                Cond::Satisfies {
                    object: Ref::Source,
                    filter,
                },
            ) => Some(
                query::matches_pred(&txn.object_facts(txn.current(*source)?), *player, filter)
                    == Tri::Yes,
            ),
            (
                CondCtx::Resolution { .. },
                Cond::Satisfies {
                    object: Ref::EventObject { role },
                    filter,
                },
            ) => resolution_event_object_satisfies(txn, *role, filter)?,
            (
                CondCtx::Resolution { .. },
                Cond::Satisfies {
                    object: Ref::AttachedTo,
                    filter,
                },
            ) => Some(resolution_host_satisfies(txn, self.ctx.you(txn)?, filter)?),
            (
                CondCtx::Resolution { .. },
                Cond::Satisfies {
                    object: Ref::Target { slot, member },
                    filter,
                },
            ) => resolution_target_satisfies(
                txn,
                self.ctx.you(txn)?,
                TargetUse::of(slot, member),
                filter,
            )?,
            // CR 608.2c: the one object the choice around the test took, as
            // it is now; a choice that took none satisfies nothing.
            (
                CondCtx::Resolution { task },
                Cond::Satisfies {
                    object: Ref::BoundVar { id },
                    filter,
                },
            ) => {
                let you = self.ctx.you(txn)?;
                let taken = task.objects(*id).ok_or("unbound tested object")?;
                Some(taken.iter().any(|&id| {
                    txn.current(id).is_ok_and(|o| {
                        query::matches_pred(&txn.object_facts(o), you, filter) == Tri::Yes
                    })
                }))
            }
            _ => return Err("condition leaf has no reader at this site".into()),
        })
    }

    pub(super) fn read_amount(&self, amount: &Amount) -> Result<Option<Quantity>, String> {
        // CR 119.1, 614.12: each static or entry quantifier member is
        // read in the same game state as its surrounding condition.
        if let Amount::LifeOf { player } = amount
            && matches!(self.ctx, CondCtx::Static { .. } | CondCtx::Entry { .. })
        {
            return self.life_of(player).map(Some);
        }
        if let Amount::PlayerCounters {
            player:
                player @ PlayerExpr::Is {
                    who: Ref::BoundVar { .. },
                },
            counter,
        } = amount
            && matches!(self.ctx, CondCtx::Static { .. } | CondCtx::Entry { .. })
        {
            let player = self.one_player(player)?;
            return Ok(Some(self.txn.player_counter_total(player, *counter)));
        }
        // CR 603.4, 608.2h: a signed stat is only ever the trigger source's.
        if let (CondCtx::Trigger(read), Amount::SignedStatOf { .. }) = (self.ctx, amount) {
            let source = trigger_source_facts(self.txn, read);
            return Ok(source_bound(
                source.as_ref().map(|s| &s.characteristics),
                amount,
            ));
        }
        match self.ctx {
            CondCtx::Static { .. }
                if let Amount::Greatest {
                    var,
                    over: mtg_contracts::kir::Domain::Players { players, .. },
                    of,
                } = amount =>
            {
                self.greatest_among_players(*var, players, |walk| walk.read_amount(of))
            }
            CondCtx::Static { source, at } => {
                self.txn.static_amount(source, amount, *at, &self.vars)
            }
            // CR 608.2b: an illegal target supplies nothing to compare.
            CondCtx::Resolution { task } if reads_named_stat(amount) => {
                Ok(match self.txn.evaluated_amount(task, amount)? {
                    Resolved::Present(value) => Some(value),
                    Resolved::Absent(_) => None,
                })
            }
            CondCtx::Resolution { task } => self.txn.signed_control_amount(task, amount).map(Some),
            CondCtx::Entry { entrant } => self.txn.entry_amount(entrant, amount).map(Some),
            CondCtx::Trigger(_) | CondCtx::Activation { .. } | CondCtx::Rule { .. } => {
                self.current_amount(amount)
            }
            CondCtx::Effect { .. } => Err("condition amount has no reader at this site".into()),
        }
    }

    pub(super) fn life_of(&self, player: &PlayerExpr) -> Result<Quantity, String> {
        let player = self.one_player(player)?;
        Ok(self.txn.state.rules.players[player.0 as usize].life.clone())
    }

    pub(super) fn current_history(&self, query: &HistoryQuery) -> Result<Quantity, String> {
        let cast = match self.ctx {
            CondCtx::Trigger(read) if query.window == HistoryWindow::CommittedCast => {
                if !matches!(read.witness, TriggerEventWitness::SpellCast { .. })
                    && let Some(PaidOptions::Own(options)) = query.paid_options()
                {
                    return entry_paid_cost(self.txn, read, options);
                }
                witnessed_cast(self.txn, read.source, read.witness)
            }
            _ => None,
        };
        // CR 603.2: a trigger reads history up to its own event, whose
        // player is the event's ("your second spell each turn").
        let (event, event_player) = match self.ctx {
            CondCtx::Trigger(read) => (read.witness.history_id(), read.witness.event_player()),
            _ => (None, None),
        };
        let spell = match self.ctx {
            CondCtx::Activation { spell, .. } => *spell,
            _ => None,
        };
        self.txn.read_history(
            query,
            HistoryContext {
                source: self.source(),
                spell,
                cast,
                event: event.as_ref(),
                event_player,
                ..HistoryContext::for_controller(self.ctx.you(self.txn)?)
            },
        )
    }
}

/// CR 608.2h: the trigger source's facts on the battlefield (or in exile,
/// CR 702.62a) now, or as it last existed there once it resolves.
pub(super) fn trigger_source_facts(txn: &RulesTxn, read: &TriggerRead<'_>) -> Option<ObjectBefore> {
    match txn.current(read.source) {
        Ok(o) if o.present_on_battlefield() || o.zone == Zone::Exile => {
            txn.object_before(read.source).ok()
        }
        _ => (read.stage == TriggerStage::Resolution
            && read.last_known.object == read.source
            && read.last_known.zone == Zone::Battlefield)
            .then(|| read.last_known.clone()),
    }
}

/// "Its power", or one more than that, of a target or an event object.
fn reads_named_stat(amount: &Amount) -> bool {
    match amount {
        Amount::StatOf { object, .. } => {
            matches!(object, Ref::Target { .. } | Ref::EventObject { .. })
        }
        Amount::Sum { terms } => terms.iter().any(reads_named_stat),
        _ => false,
    }
}

/// CR 107.1b, 208.3: a bound the checker admits for a measured event
/// object: fixed, or the source's signed power or toughness (a comparison
/// keeps the sign), or their sum. Absent when the source has no such stat.
pub(super) fn source_bound(source: Option<&Characteristics>, value: &Amount) -> Option<Quantity> {
    let stat = |stat: &Stat| match stat {
        Stat::Power => source?.power.clone(),
        Stat::Toughness => source?.toughness.clone(),
        Stat::ManaValue => None,
    };
    match value {
        Amount::Fixed { value } => Some(value.clone()),
        Amount::SignedStatOf {
            object: Ref::Source,
            stat: s,
        }
        | Amount::StatOf {
            object: Ref::Source,
            stat: s,
        } => stat(s),
        Amount::Sum { terms } => terms.iter().try_fold(Quantity::zero(), |mut total, term| {
            total.add(&source_bound(source, term)?);
            Some(total)
        }),
        _ => None,
    }
}

/// CR 603.4, 608.2h: check the linked payment again on resolution.
fn entry_paid_cost(
    txn: &RulesTxn,
    read: &TriggerRead<'_>,
    options: &[CastOptionKey],
) -> Result<Quantity, String> {
    // CR 603.10a: a dying permanent's ability looks back at it. Another
    // object's move says nothing of the source; a step's beginning does.
    if matches!(read.witness, TriggerEventWitness::ZoneChange { change, .. }
        if ![change.successor, change.previous].contains(&read.source))
    {
        return Ok(Quantity::zero());
    }
    let count = if read.stage == TriggerStage::Resolution && txn.is_battlefield_object(read.source)
    {
        history_query::payments(txn, txn.current(read.source)?, options, None)?
    } else {
        let at_match = (read.stage == TriggerStage::Match)
            .then_some(read.key)
            .flatten();
        history_query::payments(txn, &read.last_known.restored_object(), options, at_match)?
    };
    Ok(Quantity::from(i64::from(count > Quantity::zero())))
}

// CR 603.4, 608.2h: a live event object as it is now, or as it
// last existed, against bounds read from the source the same way.
// Both checks measure again; an unbound role is unsatisfied.
fn trigger_event_object_satisfies(
    txn: &RulesTxn,
    read: &TriggerRead<'_>,
    role: mtg_contracts::kir::EventObjectRole,
    filter: &Pred,
) -> Result<Option<bool>, String> {
    let Some(facts) = read.binding.measured_object(txn, role)? else {
        return Ok(Some(false));
    };
    let source = trigger_source_facts(txn, read);
    let absent = Resolved::Absent(mtg_contracts::kir::AbsentReason::NotPerformed);
    Ok(
        match filter.measured(&mut |value| {
            Ok::<_, String>(Some(
                source_bound(source.as_ref().map(|s| &s.characteristics), value)
                    .map_or_else(|| absent.clone(), Resolved::Present),
            ))
        })? {
            Resolved::Present(filter) => Some(triggers::holds(
                &filter,
                Some(&txn.frozen_event_fact(&facts)),
                read.controller.into(),
                facts.object,
                &|r: &Ref| (*r == Ref::Source).then_some(read.source),
            )),
            Resolved::Absent(_) => None,
        },
    )
}

// CR 506.4, 110.5: the source's own facts. At a trigger's match
// its current facts; as it resolves, current facts or the facts
// it last had on the battlefield (CR 608.2h). A phased-out
// source is read as it phased out (CR 702.26b).
fn trigger_source_satisfies(txn: &RulesTxn, read: &TriggerRead<'_>, filter: &Pred) -> Option<bool> {
    match txn.current(read.source) {
        // CR 702.62a: an ability that functions in exile reads its
        // card there, the same object while it stays exiled.
        Ok(o) if o.present_on_battlefield() || o.zone == Zone::Exile => {
            Some(query::matches_pred(&txn.object_facts(o), read.controller, filter) == Tri::Yes)
        }
        _ if read.stage == TriggerStage::Resolution
            && read.last_known.object == read.source
            && read.last_known.zone == Zone::Battlefield =>
        {
            let facts = triggers::Frozen {
                game: txn,
                facts: read.last_known,
                token: txn.is_token_card(read.last_known.components()),
                commander: None,
                live: false,
            };
            Some(query::matches_pred(&facts, read.controller, filter) == Tri::Yes)
        }
        _ => None,
    }
}

// CR 603.12, 608.2h: the event's object as the resolving
// ability's characteristic amounts read it. A face-down
// permanent or spell reads its face-down values (CR 708.2a);
// a face-down exiled card or a hand or library card is hidden
// and gives no answer (CR 406.3a).
fn resolution_event_object_satisfies(
    txn: &RulesTxn,
    role: mtg_contracts::kir::EventObjectRole,
    filter: &Pred,
) -> Result<Option<bool>, String> {
    let entry = txn.entry(txn.kernel_root()?.stack_id)?;
    let binding = entry.kind.event_binding()?;
    Ok((binding.measured_objects(txn, role))
        .filter(|facts| {
            facts.exiled_face_down.is_none()
                && !matches!(facts.zone, Zone::Hand { .. } | Zone::Library { .. })
        })
        .map(|facts| {
            query::matches_pred(&txn.frozen_event_fact(&facts), entry.controller, filter)
                == Tri::Yes
        })
        .reduce(|any, holds| any || holds))
}

// CR 301.5, 303.4, 608.2h: the source's host as it is now; no
// host is unsatisfied.
fn resolution_host_satisfies(txn: &RulesTxn, you: PlayerId, filter: &Pred) -> Result<bool, String> {
    let entry = txn.entry(txn.kernel_root()?.stack_id)?;
    Ok(txn.source_host(entry)?.is_some_and(|host| {
        txn.current(host).is_ok_and(|o| {
            o.present_on_battlefield()
                && query::matches_pred(&txn.object_facts(o), you, filter) == Tri::Yes
        })
    }))
}

// CR 608.2h: the bound target incarnation (never its successor,
// CR 400.7), read as it is now while it exists, otherwise from
// the facts the step that moved it recorded just before the
// move. A card in a graveyard has its front face (CR 712.6a). An
// illegal or unchosen target is unsatisfied (CR 608.2b).
fn resolution_target_satisfies(
    txn: &RulesTxn,
    you: PlayerId,
    at: TargetUse,
    filter: &Pred,
) -> Result<Option<bool>, String> {
    let frame = txn.kernel_root()?;
    let entry = txn.entry(frame.stack_id)?;
    Ok(match frame.legal_object(entry, at) {
        Some(id) => Some(match txn.current(id) {
            Ok(o) => query::matches_pred(&txn.object_facts(o), you, filter) == Tri::Yes,
            Err(_) => {
                let facts = frame
                    .facts(at)
                    .and_then(|facts| facts.object())
                    .ok_or("missing last-known target")?;
                let facts = triggers::Frozen {
                    game: txn,
                    facts,
                    token: txn.is_token_card(facts.components()),
                    commander: None,
                    live: false,
                };
                query::matches_pred(&facts, you, filter) == Tri::Yes
            }
        }),
        // CR 608.2b: nothing is known of a target that isn't there.
        None => None,
    })
}
