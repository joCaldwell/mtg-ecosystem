//! CR 603.4, 608.2h: the leaves of a condition that aren't amounts.
use super::{TriggerRead, TriggerStage, flag, present};
use crate::engine::described::Found;
use crate::engine::effects::Holder;
use crate::engine::history_query;
use crate::engine::kir::control;
use crate::engine::{
    Binder, CastOptionKey, Object, ObjectBefore, Quantity, RulesTxn, TargetUse,
    TriggerEventWitness, Zone,
};
use crate::query::{self, Tri};
use mtg_contracts::kir::{Atom, Cond, Measure, Past, Pred, Ref, SetExpr};
use std::borrow::Cow;
use std::collections::BTreeMap;

impl Binder<'_> {
    /// Whether a leaf holds; `None` when something it needs is missing.
    pub(super) fn leaf(&self, txn: &RulesTxn, cond: &Cond) -> Result<Option<bool>, String> {
        Ok(match cond {
            // CR 400.7, 603.4, 702.26b: no last known information of
            // whether something is still there.
            Cond::Exists {
                set: SetExpr::One {
                    object: Ref::Source,
                },
            } if self.holder.is_none() => {
                let source = self.source.ok_or("a condition's source is unknown")?;
                Some(
                    txn.current(source)
                        .is_ok_and(|row| row.phased_out.is_none()),
                )
            }
            Cond::Exists { set } => present(self.size(txn, set)?).map(|n| n > Quantity::zero()),
            Cond::Satisfies { object, filter } => self.satisfies(txn, object, filter)?,
            Cond::Among { player, players } => {
                let player = present(self.named(txn, player)?);
                let players = present(self.named(txn, players)?);
                player
                    .zip(players)
                    .map(|(player, players)| player.iter().any(|one| players.contains(one)))
            }
            // CR 726.3, 702.131c.
            Cond::Designated {
                players,
                designation,
            } => present(self.named(txn, players)?).map(|named| {
                named
                    .iter()
                    .any(|one| txn.holds_designation(*one, *designation))
            }),
            // CR 118.12: an earlier step's does / doesn't / can't.
            Cond::Past { of, is } => {
                let (Past::Kept { id }, Some(task)) = (of, self.task) else {
                    return Err("a decision outside its steps".into());
                };
                Some(txn.kept_decision(task, *id)? == Some(*is))
            }
            Cond::DayNight { is } => Some(txn.state.rules.day_night == Some(*is)),
            Cond::CurrentPhase { phase, ordinal } => Some(txn.in_phase(*phase, *ordinal)),
            Cond::Not { .. }
            | Cond::All { .. }
            | Cond::AnyPlayer { .. }
            | Cond::Compare { .. }
            | Cond::DeclaredAttackers { .. }
            | Cond::Measured { .. } => return Err("no leaf of a condition".into()),
        })
    }

    /// Whether what `object` names is what `is` describes, as it is or as it
    /// last was; `None` when nothing is known of it.
    pub(super) fn satisfies(
        &self,
        txn: &RulesTxn,
        object: &Ref,
        is: &Pred,
    ) -> Result<Option<bool>, String> {
        let things = self.things(txn, object)?;
        if let Some(holder) = self.holder {
            let read = |thing: &Found<'_>| match thing {
                Found::Now(row) => txn.described_at(is, Holder::of(holder), row, self.at, None),
                Found::Last(_) => Err("a static ability reads what is there".into()),
            };
            return things.first().map(read).transpose();
        }
        if things.is_empty() {
            return Ok(None);
        }
        let Some(meaning) = present(self.bind(txn, is)?) else {
            return Ok(None);
        };
        for thing in &things {
            let held = match thing {
                Found::Now(row) => meaning.holds(txn, &txn.object_facts(row), (*row).into())?,
                // CR 108.4, 701.54e: you control it only while it is there.
                Found::Last(_) if self.frame.is_some() && *object == Ref::Source && here(is) => {
                    false
                }
                Found::Last(facts) => {
                    let facts = facts.as_ref();
                    meaning.holds(txn, &txn.frozen_event_fact(facts), facts.into())?
                }
            };
            if held {
                return Ok(Some(true));
            }
        }
        Ok(Some(false))
    }

    /// What `object` names: as it is while it is there, else as it last was
    /// (CR 608.2h); nothing when that isn't known either.
    pub(in crate::engine) fn things<'t>(
        &self,
        txn: &'t RulesTxn,
        object: &Ref,
    ) -> Result<Vec<Found<'t>>, String>
    where
        Self: 't,
    {
        let now = |row: &'t Object| vec![Found::Now(row)];
        let last = |facts: Option<ObjectBefore>| {
            (facts.into_iter())
                .map(|facts| Found::Last(Cow::Owned(facts)))
                .collect()
        };
        let there = |row: &&Object| row.present_on_battlefield();
        Ok(match object {
            // CR 611.2b, 400.7, 702.26f: "as long as" sees the same object,
            // while it is there: a permanent, or the spell it was.
            Ref::Source | Ref::Recipient if self.lasting => {
                let named = match object {
                    Ref::Source => self.source.as_slice(),
                    // CR 400.7a: the spell, then the permanent it became.
                    _ => self.recipients,
                };
                let mut live = named.iter().filter_map(|id| txn.current(*id).ok());
                let row = match (live.next(), live.next()) {
                    (Some(row), None) => Some(row),
                    _ => None,
                };
                row.filter(|row| {
                    row.zone == Zone::Stack && *object == Ref::Recipient
                        || txn.duration_battlefield(row.id)
                })
                .map_or(vec![], now)
            }
            // CR 604.1: a static ability's source, as this moment reads it.
            Ref::Source if let Some(holder) = self.holder => vec![Found::Now(holder)],
            // CR 301.5, 303.4: what the source is attached to, if anything.
            Ref::AttachedTo => {
                let host = match self.holder {
                    Some(holder) => holder
                        .attached_to
                        .and_then(crate::engine::AttachmentHost::object),
                    None => self.host(txn)?,
                };
                let row = host.and_then(|host| txn.current(host).ok());
                row.filter(|row| self.holder.is_some() || there(row))
                    .map_or(vec![], now)
            }
            // CR 603.10a, 702.62a, 702.26b.
            Ref::Source if let Some(read) = self.trigger => match txn.current(read.source) {
                Ok(row) if there(&row) || row.zone == Zone::Exile => now(row),
                _ => last(trigger_source_facts(txn, &read)),
            },
            Ref::Source => match self.source.map(|source| txn.current(source)) {
                Some(Ok(row)) if self.frame.is_none() || there(&row) => now(row),
                _ => last(self.measured(txn, object)?),
            },
            // CR 603.12, 406.3a: nothing is known of a card in a hand or a
            // library or exiled face down.
            Ref::EventObject { role } if self.frame.is_some() => {
                let event = self
                    .event()
                    .ok_or("an event's object outside its trigger")?;
                (event.measured_objects(txn, *role))
                    .filter(|facts| {
                        facts.exiled_face_down.is_none()
                            && !matches!(facts.zone, Zone::Hand { .. } | Zone::Library { .. })
                    })
                    .map(|facts| Found::Last(Cow::Owned(facts)))
                    .collect()
            }
            // CR 603.10a, 608.2h.
            Ref::EventObject { role } => {
                let event = self
                    .event()
                    .ok_or("an event's object outside its trigger")?;
                match event.departure_facts(*role) {
                    Some(facts) => last(Some(facts.clone())),
                    None => last(event.measured_object(txn, *role)?),
                }
            }
            // CR 400.7, 608.2b, 712.6a: the chosen object itself, never what
            // it became; nothing is known of an illegal target.
            Ref::Target { slot, member } => {
                let (Some(frame), Some(entry)) = (self.frame, self.entry) else {
                    return Err("a target outside its spell or ability".into());
                };
                let at = TargetUse::of(slot, member);
                match frame.legal_object(entry, at).map(|id| txn.current(id)) {
                    Some(Ok(row)) => now(row),
                    Some(Err(_)) => last(self.measured(txn, object)?),
                    None => vec![],
                }
            }
            // CR 608.2c, 608.2h: what an earlier step acted on, as it was on
            // that side of it.
            Ref::Past {
                of: Past::Kept { id },
                side,
                ..
            } => {
                let task = self.task.ok_or("a step's object outside its steps")?;
                (control::kept_members(txn, task, *id, *side)?.into_iter())
                    .map(|facts| Found::Last(Cow::Owned(facts)))
                    .collect()
            }
            // CR 601.2h, 602.2b: what a cost acted on.
            Ref::Past { .. } => last(self.measured(txn, object)?),
            _ => return Err("a condition about an object nothing names".into()),
        })
    }

    /// The measures of CR 103.4, 305.3 and 602.5.
    pub(super) fn of_measure(&self, txn: &RulesTxn, measure: &Measure) -> Result<Quantity, String> {
        let player = self.you;
        let count = |n: usize| {
            i64::try_from(n)
                .map(Quantity::from)
                .map_err(|_| "condition count limit".to_string())
        };
        let matching = |o: &Object, filter: &Pred| {
            query::matches_battlefield_pred(&txn.object_facts(o), player, filter) == Tri::Yes
        };
        Ok(match measure {
            // CR 201.2a: the most matching permanents with one name in
            // common. An object with no name (CR 708.2a) shares none.
            Measure::SharedName { filter } => {
                let mut names: BTreeMap<&str, usize> = BTreeMap::new();
                for o in txn.state.rules.objects.values() {
                    if matching(o, filter) {
                        for name in txn.object_names(o)? {
                            *names.entry(name).or_default() += 1;
                        }
                    }
                }
                count(names.into_values().max().unwrap_or(0))?
            }
            // CR 103.4: the life total against the configured starting one,
            // never below zero.
            Measure::LifeAboveStarting {} => {
                let mut above = txn.state.rules.players[player.0 as usize].life.clone();
                above.subtract(&txn.prepared.config.initial_life(player));
                above.max(Quantity::zero())
            }
            // CR 305.3: only the active player can play a land.
            Measure::LandsPlayed {} => {
                let rules = &txn.state.rules;
                match rules.active == Some(player) {
                    true => count(rules.turn.lands_played as usize)?,
                    false => Quantity::zero(),
                }
            }
            // CR 400.7: this incarnation's own battlefield entry.
            Measure::SourceEnteredThisTurn {} => {
                flag(txn.entered_this_turn(self.source.ok_or("measure reads no source")?)?)
            }
        })
    }
}

/// Whether a description says what is only so of a permanent that is there.
fn here(is: &Pred) -> bool {
    (is.0.iter()).any(|atom| matches!(atom, Atom::ControlledBy { .. } | Atom::Designated { .. }))
}

/// CR 603.10a, 608.2h: the trigger source on the battlefield (or in exile, CR
/// 702.62a) now, or as it last was there.
pub(in crate::engine) fn trigger_source_facts(
    txn: &RulesTxn,
    read: &TriggerRead<'_>,
) -> Option<ObjectBefore> {
    match txn.current(read.source) {
        Ok(o) if o.present_on_battlefield() || o.zone == Zone::Exile => {
            txn.object_before(read.source).ok()
        }
        _ => {
            let last = read.last_known;
            (last.object == read.source
                && last.zone == Zone::Battlefield
                && last.phased_out.is_none())
            .then(|| last.clone())
        }
    }
}

/// CR 603.4, 608.2h: check the linked payment again on resolution.
pub(in crate::engine) fn entry_paid_cost(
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
