//! CR 107.1, 608.2h: the one reader of numbers. A number asks for facts; the
//! moment that built the [`Binder`] says which it has. The sign is kept: a
//! comparison and a set or doubled value need it, and every other
//! instruction takes less than none as none (CR 107.1b).
use super::meaning::Found;
use super::*;
use crate::query::ObjectFacts as _;
use kir::control;
use mtg_contracts::kir::{
    CounterKind, CounterPick, DistinctCharacteristic, Domain, Extremum, HistoryQuery,
    HistoryWindow, Past, SetExpr, SharedCharacteristic, StepRole,
};
use mtg_contracts::{CastOptionKey, PaidOptions};
use std::borrow::Cow;

/// A player or an object a quantifier around the number names in turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::engine) enum Named {
    Player(PlayerId),
    Object(ObjectId),
}

type Number = Result<Resolved<Quantity>, String>;

/// The value, or the end of the read: what it needs is missing.
macro_rules! present {
    ($read:expr) => {
        match $read {
            Resolved::Present(value) => value,
            Resolved::Absent(reason) => return Ok(Resolved::Absent(reason)),
        }
    };
}

/// CR 201.2b: the most things of which no two share a name, by the names of
/// each. One with two names (CR 709.5) is tried in and out; one with none
/// never counts.
fn differently_named(mut names: BTreeSet<Vec<String>>) -> usize {
    names.retain(|own| !own.is_empty());
    let Some(several) = names.iter().find(|own| own.len() > 1).cloned() else {
        return names.len();
    };
    names.remove(&several);
    let mut apart = names.clone();
    apart.retain(|own| own.iter().all(|name| !several.contains(name)));
    (1 + differently_named(apart)).max(differently_named(names))
}

fn counted(n: usize) -> Result<Quantity, String> {
    let n = i64::try_from(n).map_err(|_| "count exceeds object limit")?;
    Ok(n.into())
}

impl<'a> Binder<'a> {
    pub(in crate::engine) fn number(&self, txn: &RulesTxn, amount: &Amount) -> Number {
        Ok(Resolved::Present(match amount {
            Amount::Fixed { value } => value.clone(),
            Amount::Sum { terms } => {
                let mut sum = Quantity::zero();
                for term in terms {
                    sum.add(&present!(self.number(txn, term)?));
                }
                sum
            }
            Amount::GreaterOf { terms } => {
                let mut greatest = None;
                for term in terms {
                    greatest = greatest.max(Some(present!(self.number(txn, term)?)));
                }
                greatest.ok_or("the greatest of no numbers")?
            }
            Amount::Difference {
                minuend,
                subtrahend,
            } => {
                let mut left = present!(self.number(txn, minuend)?);
                left.subtract(&present!(self.number(txn, subtrahend)?));
                left
            }
            Amount::Times { factor, of } => {
                let mut value = present!(self.number(txn, of)?);
                value.multiply(factor);
                value
            }
            // CR 107.1a: the printed rounding of an exact half or third.
            Amount::Fraction {
                of,
                divisor,
                round_up,
            } => present!(self.number(txn, of)?).divided(*divisor, *round_up),
            Amount::Greatest {
                var,
                over: Domain::Players { players, .. },
                of,
            } => return self.extreme_player(txn, Extremum::Greatest, *var, players, of),
            Amount::Least {
                var,
                over: Domain::Players { players, .. },
                of,
            } => return self.extreme_player(txn, Extremum::Least, *var, players, of),
            Amount::Greatest { .. } | Amount::Least { .. } => {
                let (extremum, set, stat) = amount
                    .extremum_stat()
                    .ok_or("the greatest of a number no object has")?;
                let values = present!(self.stats(txn, set, stat)?).into_iter();
                match extremum {
                    Extremum::Greatest => values.max(),
                    Extremum::Least => values.min(),
                }
                .unwrap_or_default()
            }
            Amount::Total { set, stat } => {
                let mut total = Quantity::zero();
                for value in present!(self.stats(txn, set, *stat)?) {
                    total.add(&value);
                }
                total
            }
            Amount::Distinct {
                set,
                characteristic,
            } => return self.distinct(txn, set, *characteristic),
            Amount::MostAlike { set, sharing } => {
                let members = present!(self.known_things(txn, set)?);
                counted(match sharing {
                    SharedCharacteristic::Name => {
                        triggers::most(self.names(txn, &members)?.into_iter().flatten())
                    }
                    sharing => {
                        let values = self.characteristics(txn, &members, sharing.needs())?;
                        triggers::most_alike(*sharing, values.iter().map(AsRef::as_ref))
                    }
                })?
            }
            Amount::Count { set } => return self.size(txn, set),
            Amount::Var { of } => return self.held(txn, of),
            Amount::Votes { var, word } => {
                control::bound_votes(self.task.ok_or("votes outside their vote")?, *var, *word)?
            }
            Amount::AbilityUses { made } => {
                txn.ability_uses(self.entry.ok_or("uses outside an ability")?, *made)
            }
            Amount::Share { var } => control::bound_share(
                self.task.ok_or("a share outside its division")?,
                *var,
                &Candidate::Object {
                    object: self.recipient().ok_or("a share outside its recipient")?,
                },
            )?,
            Amount::StatOf { object, stat } => return self.stat(txn, object, *stat),
            Amount::CountersOn { on, counter } => {
                let kind = self.counted_kind(counter)?;
                let kind = kind.as_ref();
                if let SetExpr::One { object } = on {
                    return self.counters(txn, object, kind);
                }
                let mut total = Quantity::zero();
                for member in present!(self.known_things(txn, on)?) {
                    total.add(&match member {
                        Found::Now(row) => row.counters_of(kind),
                        Found::Last(facts) => facts.counter_balance(kind),
                    });
                }
                total
            }
            Amount::CountPlayers { players } => return self.how_many(txn, players),
            // CR 119.1, 800.4i: a player who left had their last total.
            Amount::LifeOf { player } => {
                let player = present!(self.one(txn, player)?);
                let row = &txn.state.rules.players[player.0 as usize];
                (row.last_known.as_ref())
                    .map_or(&row.life, |last| &last.life)
                    .clone()
            }
            Amount::PlayerCounters { player, counter } => {
                let players = if player.is_group() {
                    present!(self.acting(txn, player)?)
                } else {
                    vec![present!(self.one(txn, player)?)]
                };
                txn.player_counter_sum(&players, *counter)
            }
            Amount::PlayerMark { player, name } => {
                let player = present!(self.one(txn, player)?);
                i64::from(txn.player(player).marks.number(*name)).into()
            }
            Amount::Party { player } => return self.party(txn, player),
            Amount::StartingLife { player } => txn
                .prepared
                .config
                .initial_life(present!(self.one(txn, player)?)),
            // CR 700.5, 800.4i.
            Amount::Devotion { player, colors } => {
                let player = present!(self.one(txn, player)?);
                match &txn.state.rules.players[player.0 as usize].last_known {
                    None => txn.devotion(player, colors)?,
                    Some(last) => {
                        let mask = Characteristics::devotion_color_mask(colors.iter().copied());
                        let pips = last.devotion.iter().filter(|(pips, _)| pips & mask != 0);
                        Quantity::from(pips.map(|(_, n)| i64::from(*n)).sum::<i64>())
                    }
                }
            }
            // CR 702.124c, 903.4f: undefined for a player with no commander.
            Amount::CommanderIdentityColors { player } => {
                let player = present!(self.one(txn, player)?);
                let commanders = txn.state.rules.commanders.records.values();
                match crate::query::commander_colors(commanders, player) {
                    Some(colors) => counted(colors.iter().filter(|c| **c != Color::C).count())?,
                    None => return Ok(Resolved::Absent(AbsentReason::NotChosen)),
                }
            }
            Amount::BlockersOf { object, beyond } => {
                let source = match object {
                    Ref::Source => self.source.ok_or("blockers of no source")?,
                    _ => return Err("blockers of another creature".into()),
                };
                counted(blockers(txn, source).saturating_sub(*beyond as usize))?
            }
            Amount::UpkeepsInControl { object, player } => {
                let player = present!(self.one(txn, player)?);
                return self.upkeeps_held(txn, object, player);
            }
            Amount::History { query } => {
                if let mtg_contracts::kir::HistoryPlayer::Target { slot, member } = query.player
                    && !self
                        .frame
                        .is_some_and(|f| f.legal(TargetUse { slot, member }))
                {
                    return Ok(Resolved::Absent(AbsentReason::IllegalTarget));
                }
                self.history(txn, query)?
            }
            Amount::CostPayments { options } => self.payments(txn, options)?,
            Amount::Mutations {} => match self.measured(txn, &Ref::Source)? {
                Some(source) => counted(source.merged.len().saturating_sub(1))?,
                None => return Ok(Resolved::Absent(AbsentReason::NotPerformed)),
            },
        }))
    }

    /// The number with nothing for an absent one: what an instruction or a
    /// price takes (CR 107.1b, 608.2h).
    pub(in crate::engine) fn amount(
        &self,
        txn: &RulesTxn,
        amount: &Amount,
    ) -> Result<Quantity, String> {
        Ok(match self.number(txn, amount)? {
            Resolved::Present(value) => value.max(Quantity::zero()),
            Resolved::Absent(_) => Quantity::zero(),
        })
    }

    /// CR 102.2-102.3, 608.2h: one end of what `of` is for each of
    /// `players`; zero for none.
    fn extreme_player(
        &self,
        txn: &RulesTxn,
        extremum: Extremum,
        var: u32,
        players: &PlayerExpr,
        of: &Amount,
    ) -> Number {
        let mut extreme: Option<Quantity> = None;
        let everyone = match of {
            Amount::History { .. } => self.with_departed(txn, players)?,
            _ => self.acting(txn, players)?,
        };
        for player in present!(everyone) {
            let value = present!(self.for_each(var, player, |binder| binder.number(txn, of))?);
            extreme = Some(match (extreme, extremum) {
                (Some(before), Extremum::Greatest) => before.max(value),
                (Some(before), Extremum::Least) => before.min(value),
                (None, _) => value,
            });
        }
        Ok(Resolved::Present(extreme.unwrap_or_default()))
    }

    /// `read` with `player` as the one the quantifier `var` names.
    pub(in crate::engine) fn for_each<T>(
        &self,
        var: u32,
        player: PlayerId,
        read: impl FnOnce(&Binder<'_>) -> Result<T, String>,
    ) -> Result<T, String> {
        if let Some(task) = self.task {
            let task = task.with_player(var, player)?;
            return read(&Binder {
                task: Some(&task),
                ..*self
            });
        }
        let mut vars = self.vars.to_vec();
        vars.push((var, Named::Player(player)));
        read(&Binder {
            vars: &vars,
            ..*self
        })
    }

    pub(super) fn var(&self, id: u32) -> Option<Named> {
        let named = self.vars.iter().rev().find(|(var, _)| *var == id);
        named.map(|(_, named)| *named)
    }

    /// A number a step, a choice, a price or the event holds.
    fn held(&self, txn: &RulesTxn, of: &Ref) -> Number {
        let missing = Ok(Resolved::Absent(AbsentReason::NotPerformed));
        Ok(Resolved::Present(match of {
            // CR 705.2, 706.2: a coin or a die.
            Ref::BoundVar { id } => {
                control::bound_number(self.task.ok_or("a result outside its step")?, *id)?
            }
            Ref::AnnouncedX => match self.announced_x(txn)? {
                Some(x) => x,
                None => return missing,
            },
            Ref::EventAmount { role } => {
                let event = self
                    .event()
                    .ok_or("an event's number outside its trigger")?;
                match event.role_amount(*role) {
                    Some(amount) => amount.clone(),
                    None => return Ok(Resolved::Absent(AbsentReason::NoEventMember)),
                }
            }
            // CR 602.2b, 608.2h: the number the cost paid.
            Ref::Past {
                of: Past::Cost { .. },
                role: StepRole::Amount,
                ..
            } => match (self.removed, self.entry) {
                (Some(removed), _) => removed.clone(),
                (None, Some(entry)) => txn.paid_cost_amount(entry)?,
                (None, None) => return Err("a paid number before its cost is paid".into()),
            },
            Ref::Past {
                of: Past::Step { id },
                role: role @ (StepRole::Amount | StepRole::Excess | StepRole::ExcessToNamed),
                ..
            } => {
                let held = match (self.task, self.entry) {
                    (Some(task), _) => txn.kept_number(task, *id, *role)?,
                    // CR 601.2c, 603.7c: as a created trigger's targets are
                    // announced.
                    (None, Some(entry)) => {
                        (txn.taken_by(entry, *id)?).and_then(|taken| taken.number(txn, *role))
                    }
                    (None, None) => return Err("a step's number outside its steps".into()),
                };
                match held {
                    Some(amount) => amount,
                    None => return missing,
                }
            }
            // CR 601.2d: a target's own share, or all that was divided.
            Ref::DividedShare { slot } => {
                let entry = self.entry.ok_or("a share outside its spell")?;
                if let Some(object) = self.recipient() {
                    let share = (entry.targets).share_of(*slot, TargetEntity::Object { object });
                    return share
                        .map(Resolved::Present)
                        .ok_or_else(|| "a divided placement on no target".into());
                }
                let mut total = Quantity::zero();
                let picks = entry.targets.group(*slot);
                for share in picks.iter().filter_map(|pick| pick.share.as_ref()) {
                    total.add(share);
                }
                total
            }
            // CR 607.2d, 608.2c-d: a chosen number.
            Ref::Answer { .. } => match self.answer(txn, of) {
                Some(Some(PickedValue::Number { number })) => number,
                _ => return Ok(Resolved::Absent(AbsentReason::NotChosen)),
            },
            _ => return Err("a number nothing here holds".into()),
        }))
    }

    /// CR 107.3: the X announced for what is asking, or for the spell its
    /// source or event was.
    pub(super) fn announced_x(&self, txn: &RulesTxn) -> Result<Option<Quantity>, String> {
        if let Some((_, spell)) = self.entering {
            return Ok(Some(
                spell
                    .and_then(|spell| spell.declaration.x.clone())
                    .unwrap_or_default(),
            ));
        }
        if let Some(read) = self.trigger {
            return kir::entry_x(txn, read.source, read.deed);
        }
        if let Some((x, _)) = self.x {
            return Ok(match x {
                XBound::Entry(x) => x.cloned(),
                XBound::Unannounced => None,
            });
        }
        match self.entry {
            Some(entry) => txn.announced_x(entry),
            None => Ok(None),
        }
    }

    /// Whether `amount` waits for an X nobody has announced yet (CR 601.2b).
    pub(super) fn waits_for_x(&self, amount: &Amount) -> bool {
        // CR 107.3m, 603.3d: a trigger reads the entrant's X even
        // while checking that a mandatory target exists before placement.
        self.trigger.is_none()
            && matches!(self.x, Some((XBound::Unannounced, _)))
            && (amount.is_announced_x() || amount.parts().any(|part| self.waits_for_x(part)))
    }

    /// CR 608.2h: a characteristic of one thing, now or as it last was. CR
    /// 107.2, 208.3: one with no power or toughness has 0.
    fn stat(&self, txn: &RulesTxn, object: &Ref, stat: Stat) -> Number {
        Ok(Resolved::Present(match (object, stat) {
            // CR 202.3e: its X counts even once the spell has left the stack.
            (
                Ref::EventObject {
                    role: EventObjectRole::Subject,
                },
                Stat::ManaValue,
            ) if let Some(entry) = self.entry
                && entry
                    .trigger_deed()
                    .is_some_and(|deed| deed.spell().is_some()) =>
            {
                entry.kind.cast_mana_value()?
            }
            (Ref::Target { slot, member }, _) if let Some(frame) = self.frame => {
                let at = TargetUse::of(slot, member);
                if !frame.legal(at) {
                    return Ok(Resolved::Absent(AbsentReason::IllegalTarget));
                }
                let facts = frame.facts(at).ok_or("missing target facts")?;
                match stat {
                    Stat::ManaValue => facts.mana_value().clone(),
                    Stat::Power => facts.power().cloned().unwrap_or_default(),
                    Stat::Toughness => facts.toughness().cloned().unwrap_or_default(),
                }
            }
            (
                Ref::Past {
                    of: Past::Step { id },
                    role: StepRole::Objects,
                    side,
                },
                _,
            ) => {
                if stat == Stat::ManaValue
                    && let Some(entry) = self.entry
                    && let Some(taken) = txn.taken_by(entry, *id)?
                    && let Some(value) = taken.mana_value()
                {
                    return Ok(Resolved::Present(value.clone()));
                }
                // CR 701.17d: when a replacement made one card into several,
                // the value is the sum of theirs.
                let members = control::kept_members(txn, (self.task, self.entry), *id, *side)?;
                if members.is_empty() {
                    return Ok(Resolved::Absent(AbsentReason::NoEventMember));
                }
                let mut sum = Quantity::zero();
                for facts in &members {
                    sum.add(&txn.stat_of(facts, stat));
                }
                sum
            }
            // CR 605.3b: what a mana ability's own cost sacrificed. Before it
            // is paid, `removed` stands for the number.
            (
                Ref::Past {
                    of: Past::Cost { .. },
                    role: StepRole::Objects,
                    ..
                },
                _,
            ) if self.entry.is_none() => match (self.given, self.removed) {
                (Some((before, characteristics)), _) => {
                    let mut facts = before.clone();
                    facts.characteristics = characteristics.clone();
                    txn.stat_of(&facts, stat)
                }
                (None, Some(number)) => number.clone(),
                (None, None) => return Err("a paid object before its cost is paid".into()),
            },
            _ => {
                if let Some(row) = self.live(txn, object)? {
                    return self.stat_now(txn, row, stat).map(Resolved::Present);
                }
                match self.measured(txn, object)? {
                    // CR 208.3, 603.4: nothing to compare with.
                    Some(facts)
                        if self.trigger.is_some() && !facts.characteristics.has_stat(stat) =>
                    {
                        return Ok(Resolved::Absent(AbsentReason::NoEventMember));
                    }
                    Some(facts) => txn.stat_of(&facts, stat),
                    None => return Ok(Resolved::Absent(missing(object))),
                }
            }
        }))
    }

    /// CR 122.1, 608.2d: the kind counted; none is all of them together.
    fn counted_kind(&self, pick: &CounterPick) -> Result<Option<CounterKind>, String> {
        Ok(match pick {
            CounterPick::Named(kind) => Some(kind.clone()),
            CounterPick::Any => None,
            CounterPick::Chosen { of } => {
                let task = self.task.ok_or("a chosen kind outside its choice")?;
                Some(control::chosen_kind(task, of)?)
            }
            CounterPick::Each => return Err("one number for each kind".into()),
        })
    }

    /// CR 122.1, 608.2h: the counters on one thing, now or as it last was.
    fn counters(&self, txn: &RulesTxn, object: &Ref, counter: Option<&CounterKind>) -> Number {
        // CR 611.2b: "for as long as it has a counter on it" ends with it.
        if self.lasting && matches!(object, Ref::Source | Ref::Recipient) {
            return Ok(match self.things(txn, object)?.first() {
                Some(Found::Now(row)) => Resolved::Present(row.counters_of(counter)),
                _ => Resolved::Absent(missing(object)),
            });
        }
        if let (Ref::Target { slot, member }, Some(frame)) = (object, self.frame) {
            let at = TargetUse::of(slot, member);
            if !frame.legal(at) {
                return Ok(Resolved::Absent(AbsentReason::IllegalTarget));
            }
            let facts = frame.facts(at).ok_or("missing target facts")?;
            return Ok(Resolved::Present(facts.counter_balance(counter)));
        }
        if let Some(row) = self.live(txn, object)? {
            return Ok(Resolved::Present(row.counters_of(counter)));
        }
        Ok(match self.measured(txn, object)? {
            Some(facts) => Resolved::Present(facts.counter_balance(counter)),
            None => Resolved::Absent(missing(object)),
        })
    }

    /// CR 122.8, 608.2h: every kind of counter on `object`, as it is or as it
    /// last was, with its number.
    pub(in crate::engine) fn counters_of_each(
        &self,
        txn: &RulesTxn,
        object: &Ref,
    ) -> Result<Vec<(CounterKind, Quantity)>, String> {
        let each = |kinds: Vec<CounterKind>, count: &dyn Fn(&CounterKind) -> Quantity| {
            let all = kinds.into_iter().map(|kind| (count(&kind), kind));
            (all.filter(|(n, _)| n.is_positive())
                .map(|(n, kind)| (kind, n)))
            .collect()
        };
        if let Some(row) = self.live(txn, object)? {
            return Ok(each(row.counter_kinds().collect(), &|kind| {
                row.counter_count(kind)
            }));
        }
        Ok(match self.measured(txn, object)? {
            Some(facts) => each(facts.counter_kinds(), &|kind| {
                facts.counter_balance(Some(kind))
            }),
            None => vec![],
        })
    }

    /// An object this moment reads from the game as it is, so that a read in
    /// the layers asks for no later one.
    pub(super) fn live<'t>(
        &'t self,
        txn: &'t RulesTxn,
        object: &Ref,
    ) -> Result<Option<&'t Object>, String> {
        Ok(match object {
            Ref::Source => self.holder.and_then(Maker::object),
            Ref::AttachedTo if self.holder.is_some() => {
                self.host(txn)?.and_then(|id| txn.current_opt(id))
            }
            Ref::BoundVar { id } => match self.var(*id) {
                Some(Named::Object(id)) => Some(txn.current(id)?),
                _ => None,
            },
            Ref::Recipient => self.recipient().map(|id| txn.current(id)).transpose()?,
            _ => None,
        })
    }

    /// CR 601.2f, 611.2c: the one object an effect is on, an instruction acts
    /// on or a price is for.
    pub(in crate::engine) fn recipient(&self) -> Option<ObjectId> {
        match self.recipients {
            [one] => Some(*one),
            _ => None,
        }
    }

    /// CR 613.8: `stat` of an object as this moment reads it.
    fn stat_now(&self, txn: &RulesTxn, row: &Object, stat: Stat) -> Result<Quantity, String> {
        let facts = txn.facts_at(self.at, row, stat.needs(), None)?;
        let c = facts.into_characteristics();
        Ok(match stat {
            Stat::Power => c.power.clone().unwrap_or_default(),
            Stat::Toughness => c.toughness.clone().unwrap_or_default(),
            Stat::ManaValue => txn.mana_value_of(row.id, &c),
        })
    }

    /// `stat` of each thing `set` names.
    fn stats(
        &self,
        txn: &RulesTxn,
        set: &SetExpr,
        stat: Stat,
    ) -> Result<Resolved<Vec<Quantity>>, String> {
        let members = present!(self.known_things(txn, set)?).into_iter();
        let values = members.map(|member| match member {
            Found::Now(row) => self.stat_now(txn, row, stat),
            Found::Last(facts) => Ok(txn.stat_of(&facts, stat)),
        });
        values.collect::<Result<_, _>>().map(Resolved::Present)
    }

    /// CR 105.1, 205.2a, 205.3i: how many different values the things `set`
    /// names have.
    fn distinct(&self, txn: &RulesTxn, set: &SetExpr, what: DistinctCharacteristic) -> Number {
        let members = present!(self.known_things(txn, set)?);
        match what {
            DistinctCharacteristic::Name => {
                let names = self.names(txn, &members)?.into_iter().collect();
                counted(differently_named(names)).map(Resolved::Present)
            }
            DistinctCharacteristic::ManaValue => {
                let values = present!(self.stats(txn, set, Stat::ManaValue)?);
                counted(values.into_iter().collect::<BTreeSet<_>>().len()).map(Resolved::Present)
            }
            DistinctCharacteristic::CounterKind => {
                let mut kinds = BTreeSet::new();
                for member in &members {
                    match member {
                        Found::Now(row) => kinds.extend(row.counter_kinds()),
                        Found::Last(_) => return Err("kinds of counters nothing kept".into()),
                    }
                }
                counted(kinds.len()).map(Resolved::Present)
            }
            _ => {
                let values = self.characteristics(txn, &members, what.needs())?;
                effects::distinct_values(what, values.iter().map(AsRef::as_ref))
                    .map(Resolved::Present)
            }
        }
    }

    /// CR 201.2, 613.1a: the names of each, which no layer after copying
    /// changes; none for a face-down one.
    fn names(&self, txn: &RulesTxn, members: &[Found<'_>]) -> Result<Vec<Vec<String>>, String> {
        let names = members.iter().map(|member| {
            let names = match member {
                Found::Now(row) => {
                    let facts = txn.object_facts(row);
                    let names = facts.names().ok_or("a name nothing here holds")?;
                    return Ok(names.into_iter().map(str::to_owned).collect());
                }
                Found::Last(facts) => txn.fact_names(facts)?,
            };
            Ok(names.into_iter().map(str::to_owned).collect())
        });
        names.collect()
    }

    fn characteristics<'t>(
        &'t self,
        txn: &'t RulesTxn,
        members: &'t [Found<'t>],
        needs: mtg_contracts::kir::Needs,
    ) -> Result<Vec<Cow<'t, Characteristics>>, String> {
        let values = members.iter().map(|member| {
            Ok(match member {
                Found::Now(row) => txn
                    .facts_at(self.at, row, needs, None)?
                    .into_characteristics(),
                Found::Last(facts) => Cow::Borrowed(&facts.characteristics),
            })
        });
        values.collect()
    }

    /// CR 700.8a-c: the most creatures `player` controls that can each stand
    /// for another of the four types.
    fn party(&self, txn: &RulesTxn, player: &PlayerExpr) -> Number {
        const ROLES: [&str; 4] = ["Cleric", "Rogue", "Warrior", "Wizard"];
        let set = SetExpr::battlefield(Pred(vec![
            Atom::Type {
                kind: CardKind::Creature,
            },
            Atom::ControlledBy {
                player: player.clone(),
            },
        ]));
        let members = present!(self.found(txn, &set)?);
        let needs = Amount::Party {
            player: player.clone(),
        }
        .needs();
        // Which roles some of the creatures so far can fill, as bits.
        let mut filled = BTreeSet::from([0u8]);
        for c in self.characteristics(txn, &members, needs)? {
            let mut next = filled.clone();
            for (role, _) in (ROLES.iter().enumerate()).filter(|(_, role)| c.has_subtype(role)) {
                next.extend(filled.iter().map(|roles| roles | 1 << role));
            }
            filled = next;
        }
        let most = filled.iter().map(|roles| roles.count_ones()).max();
        counted(most.unwrap_or_default() as usize).map(Resolved::Present)
    }

    /// CR 102.2-102.3, 608.2h: how many players a set names, with those who
    /// left whom the turn's history still places in it (CR 800.4i). Absent
    /// when what tells them apart is.
    fn how_many(&self, txn: &RulesTxn, players: &PlayerExpr) -> Number {
        let PlayerExpr::Where {
            players,
            var,
            condition,
        } = players
        else {
            return counted(present!(self.acting(txn, players)?).len()).map(Resolved::Present);
        };
        let everyone = match condition.happened() {
            true => self.with_departed(txn, players)?,
            false => self.acting(txn, players)?,
        };
        let mut count = 0;
        for (_, held) in self.asked_of_each(txn, present!(everyone), *var, condition)? {
            match held {
                Some(held) => count += usize::from(held),
                None => return Ok(Resolved::Absent(AbsentReason::NoMatchingPlayer)),
            }
        }
        counted(count).map(Resolved::Present)
    }

    /// CR 608.2h, 702.30a: the upkeeps since `player` began to control the
    /// source; absent when they don't.
    fn upkeeps_held(&self, txn: &RulesTxn, object: &Ref, player: PlayerId) -> Number {
        let absent = Ok(Resolved::Absent(AbsentReason::NoMatchingPlayer));
        let Some(facts) = self.measured(txn, object)? else {
            return absent;
        };
        let Some(since) = facts.control_upkeeps.filter(|_| facts.controller == player) else {
            return absent;
        };
        let upkeeps = txn.state.rules.players[player.0 as usize].steps.upkeeps();
        Ok(match upkeeps.checked_sub(since) {
            Some(held) => Resolved::Present(Quantity::from_u64(held)),
            None => Resolved::Absent(AbsentReason::NoMatchingPlayer),
        })
    }

    /// CR 608.2h, 608.2i: what the turn, or a cast, holds of the past.
    pub(in crate::engine) fn history(
        &self,
        txn: &RulesTxn,
        query: &HistoryQuery,
    ) -> Result<Quantity, String> {
        use history_query::HistoryContext;
        if let Some((entrant, spell)) = self.entering {
            return txn.read_history(
                query,
                HistoryContext {
                    cast: spell.map(|spell| spell.id),
                    entrant: Some(entrant),
                    ..HistoryContext::for_controller(self.you)
                },
            );
        }
        if let Some(PaidOptions::Own(options)) = query.paid_options()
            && let Some(holder) = self.holder.and_then(Maker::object)
        {
            // CR 607.2i: what the spell that became the source paid.
            return history_query::payments(txn, holder, options, None);
        }
        let bound_player = match query.player {
            mtg_contracts::kir::HistoryPlayer::Target { slot, member } => self
                .entry
                .and_then(|entry| entry.targets.player(TargetUse { slot, member })),
            mtg_contracts::kir::HistoryPlayer::BoundVar { id } => match (self.var(id), self.task) {
                (Some(Named::Player(player)), _) => Some(player),
                (_, Some(task)) => Some(control::bound_player(task, id)?),
                _ => return Err("history names a player nobody bound".into()),
            },
            _ => None,
        };
        if let Some(frame) = self.frame {
            return kir::frame_history(txn, frame, query, bound_player);
        }
        let cast = match self.trigger {
            Some(read) if query.excludes_invocation() => condition::entrant_cast(txn, read.deed),
            Some(read) if query.window == HistoryWindow::CommittedCast => {
                if read.deed.cast().is_none()
                    && let Some(PaidOptions::Own(options)) = query.paid_options()
                {
                    return condition::entry_paid_cost(txn, &read, options);
                }
                match query.named_cast() {
                    Some(_) => condition::entrant_cast(txn, read.deed),
                    None => condition::witnessed_cast(txn, read.source, read.deed),
                }
            }
            _ => None,
        };
        // CR 603.2: a trigger reads history up to its own event, whose
        // player is the event's ("your second spell each turn").
        let event = self.trigger.and_then(|read| read.deed.history_id());
        txn.read_history(
            query,
            HistoryContext {
                source: self.source,
                spell: self.spell,
                cast,
                event: event.as_ref(),
                event_player: self
                    .trigger
                    .and_then(|read| read.deed.event_player(query.player)),
                bound_player,
                ..HistoryContext::for_controller(self.you)
            },
        )
    }

    /// CR 400.7d, 601.2b, 607.2i: how often linked costs were paid.
    fn payments(&self, txn: &RulesTxn, options: &[CastOptionKey]) -> Result<Quantity, String> {
        if let Some(holder) = self.holder.and_then(Maker::object) {
            return history_query::payments(txn, holder, options, None);
        }
        let entry = self.entry.ok_or("payments outside a spell or its source")?;
        // CR 702.56a: the spell's own cast; any other source reads its own.
        if let StackKind::Triggered { deed, .. } = &entry.kind
            && let Some(cast) = deed.cast()
            && entry.source == deed.subject()
        {
            if *options == [CastOptionKey::Given] {
                let origin = entry.kind.granted_origin().ok_or("no gift to count")?;
                return spell_gifts::times_paid(txn, cast.stack_id, &origin);
            }
            return history_query::cast_payments(txn, cast.stack_id, options);
        }
        // CR 601.2b-c: a spell on the stack keeps its own announcement.
        if entry.kind.is_spell() {
            return Ok(history_query::times_paid(
                entry.declaration.chosen(),
                options,
            ));
        }
        let source = txn.source_facts(entry)?;
        history_query::payments(txn, &source.restored_object(), options, None)
    }
}

/// Why nothing is known of `object`.
fn missing(object: &Ref) -> AbsentReason {
    match object {
        Ref::AttachedTo => AbsentReason::Unattached,
        _ => AbsentReason::NoEventMember,
    }
}

/// CR 509.1g, 506.4, 702.23a-b: the creatures still blocking `attacker`; one
/// removed from combat or phased out no longer does (CR 702.26b).
fn blockers(txn: &RulesTxn, attacker: ObjectId) -> usize {
    let combat = &txn.state.rules.combat;
    let attack = combat.iter().find(|attack| attack.attacker == attacker);
    let blocking = |id: &&ObjectId| {
        txn.state.rules.blocking_creatures.contains(id)
            && (txn.current(**id)).is_ok_and(|o| o.id == **id && o.present_on_battlefield())
    };
    attack.map_or(0, |attack| attack.blockers.iter().filter(blocking).count())
}

impl RulesTxn {
    /// CR 608.2h: `amount` as the step `task` reads it.
    pub(in crate::engine) fn number(&self, task: &kir::Task, amount: &Amount) -> Number {
        Binder::resolving(self, self.kernel_root()?, Some(task))?.number(self, amount)
    }

    /// CR 107.1b, 608.2h: how much the step `task` takes; none for a number
    /// that is missing or less than none.
    pub(in crate::engine) fn amount(
        &self,
        task: &kir::Task,
        amount: &Amount,
    ) -> Result<Quantity, String> {
        Binder::resolving(self, self.kernel_root()?, Some(task))?.amount(self, amount)
    }
}
