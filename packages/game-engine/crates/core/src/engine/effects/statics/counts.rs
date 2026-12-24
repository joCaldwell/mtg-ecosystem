//! Static membership, counts, amounts, devotion, and pre-entry condition readers (`static_members`).
use mtg_contracts::kir::{
    Amount, Atom, Cond, DistinctCharacteristic, Layer, Needs, PickedValue, PlayerExpr, Pred, Ref,
    Resolved, SetExpr, ZoneExpr,
};
use mtg_contracts::{Color, PaidOptions, Quantity};

use crate::engine::described::Binder;
use crate::engine::{CondCtx, Object, ObjectId, PlayerId, RulesTxn, Zone, effects, history_query};

use super::{Holder, ReadAt};

/// The players an "an opponent …" condition has bound around what it reads.
pub(in crate::engine) type Bound<'a> = &'a [(u32, PlayerId)];

impl RulesTxn {
    /// CR 614.12: counts read the prior zone occupancy. In particular the
    /// entrant does not yet add its mana symbols to devotion (THB Release Notes).
    /// https://magic.wizards.com/en/news/feature/theros-beyond-death-release-notes-2020-01-10
    #[inline]
    pub(in crate::engine::effects) fn objects_for_static_counts(
        &self,
    ) -> impl Iterator<Item = &Object> {
        objects_for_static_counts(self)
    }

    /// The public objects of `set` as a static ability of `source` counts
    /// them at `at`. A failed layer read is an error, never a smaller count.
    #[inline]
    pub(in crate::engine) fn static_members<'a>(
        &'a self,
        source: &'a Object,
        set: &SetExpr,
        at: ReadAt<'a>,
        bound: Bound<'_>,
    ) -> Result<Vec<&'a Object>, String> {
        static_members(self, source, set, at, bound)
    }

    /// CR 800.4i: the size of a static set. The hand or graveyard of a chosen
    /// player who has left is as it last was.
    pub(in crate::engine) fn static_count(
        &self,
        source: &Object,
        set: &SetExpr,
        at: ReadAt<'_>,
        bound: Bound<'_>,
    ) -> Result<Quantity, String> {
        if let SetExpr::Matching { zone, filter } = set
            && let ZoneExpr::Hand { of } | ZoneExpr::Graveyard { of } = zone
            && let Some(Some(player)) = self.seats(source).chosen(of)
            && let Some(last) = &self.state.rules.players[usize::from(player.0)].last_known
        {
            if matches!(zone, ZoneExpr::Hand { .. }) {
                return Ok(Quantity::from(i64::from(last.hand_count)));
            }
            let reader = Binder::sourced(source.controller, Some(source.id));
            let Resolved::Present(meaning) = reader.bind(self, filter)? else {
                return Ok(Quantity::zero());
            };
            let mut count = 0;
            for card in &last.graveyard {
                count += i64::from(meaning.held_by(self, card)?);
            }
            return Ok(Quantity::from(count));
        }
        count_of(&self.static_members(source, set, at, bound)?)
    }

    #[inline]
    pub(in crate::engine) fn static_amount(
        &self,
        source: &Object,
        amount: &Amount,
        at: ReadAt<'_>,
        bound: Bound<'_>,
    ) -> Result<Option<Quantity>, String> {
        static_amount(self, source, amount, at, bound)
    }

    /// How many different values of `characteristic` `members` have.
    #[inline]
    pub(in crate::engine) fn distinct_among(
        &self,
        members: &[&Object],
        characteristic: DistinctCharacteristic,
        at: ReadAt<'_>,
    ) -> Result<Quantity, String> {
        distinct_among(self, members, characteristic, at)
    }

    /// CR 601.2f, 614.12: an amount read once, as a total cost is determined
    /// or a permanent enters: a static count, a history read once, the
    /// greatest or total power or toughness among public permanents by their
    /// current characteristics, or a total mana value. A negative total
    /// counts as zero (CR 107.1b).
    #[inline]
    pub(in crate::engine) fn cost_amount(
        &self,
        source: &Object,
        amount: &Amount,
    ) -> Result<Option<Quantity>, String> {
        cost_amount(self, source, amount)
    }

    /// CR 700.5, 700.5a: the mana symbols of `colors` among the mana costs
    /// of the permanents `player` controls; a hybrid symbol contributes at
    /// most one.
    #[inline]
    pub(in crate::engine) fn devotion(
        &self,
        player: PlayerId,
        colors: &[Color],
    ) -> Result<Quantity, String> {
        devotion(self, player, colors)
    }

    /// CR 614.12: whether an entry condition holds against the battlefield
    /// before `entrant` enters.
    #[inline]
    pub(in crate::engine) fn entry_condition(
        &self,
        entrant: &Object,
        condition: &Cond,
    ) -> Result<bool, String> {
        entry_condition(self, entrant, condition)
    }

    /// CR 614.12: the permanents matching a battlefield set before
    /// `entrant` enters; its own card is not yet among them.
    #[inline]
    pub(in crate::engine) fn entry_count(
        &self,
        entrant: &Object,
        set: &SetExpr,
    ) -> Result<usize, String> {
        entry_count(self, entrant, set)
    }

    /// CR 707.5, 614.12: the permanents matching `filter` on the
    /// battlefield before `entrant` enters, which it may enter as a copy of.
    #[inline]
    pub(in crate::engine) fn entry_candidates(
        &self,
        entrant: &Object,
        filter: &Pred,
    ) -> Result<Vec<ObjectId>, String> {
        entry_candidates(self, entrant, filter)
    }

    /// CR 614.12, 102.3: an entry condition's battlefield count or the
    /// number of the entering controller's opponents.
    #[inline]
    pub(in crate::engine) fn entry_amount(
        &self,
        entrant: &Object,
        amount: &Amount,
    ) -> Result<Quantity, String> {
        entry_amount(self, entrant, amount)
    }

    /// CR 604.1, 611.3a: whether a static ability's condition holds at `at`.
    #[inline]
    pub(in crate::engine) fn static_condition(
        &self,
        source: &Object,
        condition: &Cond,
        at: ReadAt<'_>,
    ) -> Result<bool, String> {
        static_condition(self, source, condition, at)
    }
}

fn objects_for_static_counts(txn: &RulesTxn) -> impl Iterator<Item = &Object> {
    let entry = txn.prospective_entry.as_ref();
    txn.state
        .rules
        .objects
        .values()
        .filter(move |object| entry.is_none_or(|entry| entry.entrant != object.id))
        .chain(entry.and_then(|entry| entry.previous.as_ref()))
}

fn static_members<'a>(
    txn: &'a RulesTxn,
    source: &'a Object,
    set: &SetExpr,
    at: ReadAt<'a>,
    bound: Bound<'_>,
) -> Result<Vec<&'a Object>, String> {
    let (zone, filter) = match set {
        SetExpr::One {
            object: Ref::Source,
        } => return Ok(vec![source]),
        SetExpr::Matching { zone, filter } => (zone, filter),
        _ => return Err("static ability's set has no reader".into()),
    };
    let named = |player: &PlayerExpr| match player {
        PlayerExpr::Is {
            who: Ref::BoundVar { id },
        } => bound
            .iter()
            .rev()
            .find(|(var, _)| var == id)
            .map(|(_, p)| *p),
        _ => None,
    };
    let is = |of: &PlayerExpr, player: PlayerId| match named(of) {
        Some(one) => one == player,
        None => txn.static_player(of, txn.seats(source), player),
    };
    // "An opponent controls": each opponent is asked in turn.
    let mut controllers = vec![];
    let mut filter = std::borrow::Cow::Borrowed(filter);
    if !bound.is_empty() {
        filter.to_mut().0.retain(|atom| {
            let one = match atom {
                Atom::ControlledBy { player } => named(player),
                _ => None,
            };
            controllers.extend(one);
            one.is_none()
        });
    }
    let mut members = vec![];
    for target in txn.objects_for_static_counts() {
        let there = match (zone, target.zone) {
            (ZoneExpr::Battlefield, _) => target.present_on_battlefield(),
            (ZoneExpr::Graveyards, Zone::Graveyard { .. }) => true,
            (ZoneExpr::Graveyard { of }, Zone::Graveyard { owner })
            | (ZoneExpr::Hand { of }, Zone::Hand { owner }) => is(of, owner),
            _ => false,
        };
        // CR 108.2, 111.7: a token is no card.
        if !there
            || target.zone != Zone::Battlefield
                && txn.state.rules.tokens.contains_key(&target.id.card)
            || controllers.iter().any(|one| *one != target.controller)
        {
            continue;
        }
        if filter.is_empty()
            || txn.described_at(&filter, Holder::of(txn, source), target, at, None)?
        {
            members.push(target);
        }
    }
    Ok(members)
}

fn distinct_among(
    txn: &RulesTxn,
    members: &[&Object],
    characteristic: DistinctCharacteristic,
    at: ReadAt<'_>,
) -> Result<Quantity, String> {
    let needs = Needs {
        settled: Some(match characteristic {
            DistinctCharacteristic::Color => Layer::Color,
            _ => Layer::Type,
        }),
        ..Needs::default()
    };
    let values = members
        .iter()
        .map(|member| {
            Ok(txn
                .facts_at(at, member, needs, None)?
                .into_characteristics())
        })
        .collect::<Result<Vec<_>, String>>()?;
    effects::distinct_values(characteristic, values.iter().map(AsRef::as_ref))
}

fn count_of(members: &[&Object]) -> Result<Quantity, String> {
    i64::try_from(members.len())
        .map(Quantity::from)
        .map_err(|_| "count exceeds object limit".into())
}

fn static_amount(
    txn: &RulesTxn,
    source: &Object,
    amount: &Amount,
    at: ReadAt<'_>,
    bound: Bound<'_>,
) -> Result<Option<Quantity>, String> {
    Ok(match amount {
        Amount::Fixed { value } => Some(value.clone()),
        Amount::CostPayments { options } => {
            Some(history_query::payments(txn, source, options, None)?)
        }
        // CR 607.2i: what the spell that became the source paid.
        Amount::History { query } if let Some(PaidOptions::Own(options)) = query.paid_options() => {
            Some(history_query::payments(txn, source, options, None)?)
        }
        Amount::History { query } if query.static_read() => Some(txn.read_history(
            query,
            history_query::HistoryContext::for_controller(source.controller),
        )?),
        Amount::Count { set } => Some(txn.static_count(source, set, at, bound)?),
        Amount::Times { factor, of } => {
            txn.static_amount(source, of, at, bound)?.map(|mut value| {
                value.multiply(factor);
                value
            })
        }
        // CR 122.1: counters of one kind on the source; a count of all
        // kinds is rejected at validation (`kir::statics`).
        Amount::CountersOn {
            object: Ref::Source,
            counter: Some(counter),
        } => Some(source.counter_count(counter)),
        Amount::PlayerCounters { player, counter } => {
            Some(txn.static_player_counters(player, txn.seats(source), *counter))
        }
        // CR 700.5: statics admit only their controller's devotion
        // (`kir::statics`).
        Amount::Devotion { player, colors } => {
            if *player != PlayerExpr::static_controller() {
                return Ok(None);
            }
            Some(txn.devotion(source.controller, colors)?)
        }
        // CR 205.2a, 404.2: the card types among the static controller's
        // graveyard cards (`kir::statics`), each type counted once.
        Amount::Distinct {
            set,
            characteristic,
        } => Some(txn.distinct_among(
            &txn.static_members(source, set, at, bound)?,
            *characteristic,
            at,
        )?),
        _ => None,
    })
}

fn cost_amount(
    txn: &RulesTxn,
    source: &Object,
    amount: &Amount,
) -> Result<Option<Quantity>, String> {
    use mtg_contracts::kir::Stat;
    let (set, stat) = match amount {
        // CR 607.2d, 702.155a: the number chosen for the source.
        Amount::Var { of } if let Some(link) = of.answer_link() => {
            return Ok(match txn.kept(source).value(link) {
                Some(PickedValue::Number { number }) => Some(number.clone()),
                _ => None,
            });
        }
        // CR 601.2f, 602.2b: use current colors when locking the cost.
        Amount::Distinct {
            set,
            characteristic:
                characteristic @ (DistinctCharacteristic::Color | DistinctCharacteristic::BasicLandType),
        } => {
            let members = txn.static_members(source, set, ReadAt::Now, &[])?;
            return txn
                .distinct_among(&members, *characteristic, ReadAt::Now)
                .map(Some);
        }
        Amount::CountPlayers { players } if players.is_opponents_of_you() => {
            return Ok(Some(Quantity::from(
                txn.opponents(source.controller).len() as i64
            )));
        }
        greatest @ Amount::Greatest { .. }
            if let Some((set, stat @ (Stat::Power | Stat::Toughness))) =
                greatest.greatest_stat() =>
        {
            (set, stat)
        }
        // CR 400.7: "another" excludes the reader's own incarnation.
        Amount::History { query } if query.read_once() => {
            let context = history_query::HistoryContext {
                source: Some(source.id),
                ..history_query::HistoryContext::for_controller(source.controller)
            };
            return txn.read_history(query, context).map(Some);
        }
        // CR 202.3b, 202.3e: a permanent's or a card's X is zero.
        Amount::Total {
            set,
            stat: Stat::ManaValue,
        } => {
            let mut total = Quantity::zero();
            for member in txn.static_members(source, set, ReadAt::Now, &[])? {
                let c = txn.structural_characteristics(member.id)?;
                total.add(&c.printed_mana_value());
            }
            return Ok(Some(total));
        }
        Amount::Total {
            set,
            stat: stat @ (Stat::Power | Stat::Toughness),
        } => {
            let members = txn.static_members(source, set, ReadAt::Now, &[])?;
            let total = txn.total_stat(members.iter().map(|o| o.id), *stat)?;
            return Ok(Some(total.max(Quantity::zero())));
        }
        _ => return txn.static_amount(source, amount, ReadAt::Now, &[]),
    };
    let mut result = Quantity::zero();
    for member in txn.static_members(source, set, ReadAt::Now, &[])? {
        let current = txn.characteristics(member.id)?;
        let value = if stat == Stat::Power {
            current.power
        } else {
            current.toughness
        }
        .unwrap_or_else(Quantity::zero);
        result = result.max(value);
    }
    Ok(Some(result.max(Quantity::zero())))
}

fn devotion(txn: &RulesTxn, player: PlayerId, colors: &[Color]) -> Result<Quantity, String> {
    let mut count = Quantity::zero();
    for permanent in txn
        .objects_for_static_counts()
        .filter(|p| p.present_on_battlefield() && p.controller == player)
    {
        let c = &txn.copiable_definition(permanent.id)?.characteristics;
        count.add(&(c.devotion_symbols(colors) as i64).into());
    }
    Ok(count)
}

fn entry_condition(txn: &RulesTxn, entrant: &Object, condition: &Cond) -> Result<bool, String> {
    txn.evaluate_condition(&CondCtx::Entry { entrant }, condition)
}

fn entry_count(txn: &RulesTxn, entrant: &Object, set: &SetExpr) -> Result<usize, String> {
    let SetExpr::Matching {
        zone: ZoneExpr::Battlefield,
        filter,
    } = set
    else {
        return Err("entry condition set has no pre-entry reader".into());
    };
    Ok(txn.entry_candidates(entrant, filter)?.len())
}

fn entry_candidates(
    txn: &RulesTxn,
    entrant: &Object,
    filter: &Pred,
) -> Result<Vec<ObjectId>, String> {
    let mut candidates = vec![];
    for target in txn
        .battlefield_static_sources(None)
        .filter(|target| target.id.card != entrant.id.card)
    {
        let at = ReadAt::Below(Layer::Color);
        if txn.described_at(filter, Holder::of(txn, entrant), target, at, None)? {
            candidates.push(target.id);
        }
    }
    Ok(candidates)
}

fn entry_amount(txn: &RulesTxn, entrant: &Object, amount: &Amount) -> Result<Quantity, String> {
    let count = |n: usize| {
        i64::try_from(n)
            .map(Quantity::from)
            .map_err(|_| "condition count limit".to_string())
    };
    match amount {
        Amount::Fixed { value } => Ok(value.clone()),
        Amount::Count { set } => count(txn.entry_count(entrant, set)?),
        Amount::CountPlayers { players } if players.is_opponents_of_you() => count(
            txn.live_players()
                .into_iter()
                .filter(|p| *p != entrant.controller)
                .count(),
        ),
        // CR 903.4f: read only as an activation's locked life cost.
        Amount::CommanderIdentityColors { .. } => {
            Err("commander identity colors outside an activation's life cost".into())
        }
        _ => Err("entry condition amount has no pre-entry reader".into()),
    }
}

fn static_condition(
    txn: &RulesTxn,
    source: &Object,
    condition: &Cond,
    at: ReadAt<'_>,
) -> Result<bool, String> {
    txn.evaluate_condition(&CondCtx::Static { source, at }, condition)
}
