//! Static membership, counts, amounts, devotion, and pre-entry condition readers (`static_members`).
use mtg_contracts::kir::{Amount, Cond, PlayerExpr, Pred, Ref, SetExpr, ZoneExpr};
use mtg_contracts::{Characteristics, Color, PaidOptions, Quantity};

use crate::engine::layers::types::Layer4;
use crate::engine::{CondCtx, Object, ObjectId, PlayerId, RulesTxn, Zone, effects, history_query};

use super::Holder;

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

    /// A failed layer read is an error, never a smaller count.
    /// `types` is the in-progress layer-4 state a layer-4 gate reads (CR
    /// 613.8a); `None` reads each object's layer-4 result.
    #[inline]
    pub(in crate::engine) fn static_count(
        &self,
        source: &Object,
        set: &SetExpr,
        types: Option<&Layer4<'_>>,
    ) -> Result<usize, String> {
        static_count(self, source, set, types)
    }

    #[inline]
    pub(in crate::engine) fn static_amount(
        &self,
        source: &Object,
        amount: &Amount,
        types: Option<&Layer4<'_>>,
    ) -> Result<Option<Quantity>, String> {
        static_amount(self, source, amount, types)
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

    /// CR 604.1, 611.3a: whether a static ability's condition holds now.
    #[inline]
    pub(in crate::engine) fn static_condition(
        &self,
        source: &Object,
        condition: &Cond,
    ) -> Result<bool, String> {
        static_condition(self, source, condition)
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

fn static_count(
    txn: &RulesTxn,
    source: &Object,
    set: &SetExpr,
    types: Option<&Layer4<'_>>,
) -> Result<usize, String> {
    Ok(match set {
        SetExpr::One {
            object: Ref::Source,
        } => 1,
        // CR 402.3: only the unfiltered hand size is read.
        SetExpr::Matching {
            zone: ZoneExpr::Hand { of },
            filter,
        } if filter.0.is_empty() => txn
            .objects_for_static_counts()
            .filter(|target| {
                matches!(target.zone, Zone::Hand { owner }
                    if txn.static_player(of, source.controller, owner))
            })
            .count(),
        SetExpr::Matching { zone, filter } => {
            let mut count = 0usize;
            static_members(txn, source, zone, filter, types, |_| count += 1)?;
            count
        }
        _ => 0,
    })
}

/// Visits the characteristics of each public object in `zone` that `filter`
/// matches, read through the same layer as the count (`types`, else each
/// object's layer-4 result). Tokens in a graveyard are not cards (CR 111.7).
fn static_members<'t>(
    txn: &'t RulesTxn,
    source: &Object,
    zone: &ZoneExpr,
    filter: &Pred,
    types: Option<&'t Layer4<'_>>,
    mut visit: impl FnMut(std::borrow::Cow<'t, Characteristics>),
) -> Result<(), String> {
    for target in txn.objects_for_static_counts() {
        let present = match zone {
            ZoneExpr::Battlefield => target.present_on_battlefield(),
            ZoneExpr::Graveyards => matches!(target.zone, Zone::Graveyard { .. }),
            ZoneExpr::Graveyard { of } => {
                matches!(target.zone, Zone::Graveyard { owner }
                if txn.static_player(of, source.controller, owner))
            }
            _ => false,
        };
        if present
            && (!matches!(target.zone, Zone::Graveyard { .. })
                || !txn.state.rules.tokens.contains_key(&target.id.card))
        {
            let characteristics = match types {
                Some(state) => txn.layer4_facts(state, target.id)?,
                None => txn.structural_characteristics(target.id)?,
            };
            if txn.static_predicate(
                filter,
                Holder::of(source),
                target,
                &characteristics,
                target.controller,
            )? {
                visit(characteristics);
            }
        }
    }
    Ok(())
}

fn static_amount(
    txn: &RulesTxn,
    source: &Object,
    amount: &Amount,
    types: Option<&Layer4<'_>>,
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
        Amount::Count { set } => Some((txn.static_count(source, set, types)? as i64).into()),
        Amount::Times { factor, of } => txn.static_amount(source, of, types)?.map(|mut value| {
            value.multiply(factor);
            value
        }),
        // CR 122.1: counters of one kind on the source; a count of all
        // kinds is rejected at validation (`kir::statics`).
        Amount::CountersOn {
            object: Ref::Source,
            counter: Some(counter),
        } => Some(source.counter_count(counter)),
        Amount::PlayerCounters { player, counter } => {
            Some(txn.static_player_counters(player, source.controller, *counter))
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
            set: SetExpr::Matching { zone, filter },
            characteristic: characteristic @ mtg_contracts::kir::DistinctCharacteristic::CardType,
        } if matches!(zone, ZoneExpr::Graveyard { .. }) => {
            let mut members = Vec::new();
            static_members(txn, source, zone, filter, types, |c| members.push(c))?;
            Some(effects::distinct_values(
                *characteristic,
                members.iter().map(AsRef::as_ref),
            )?)
        }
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
        // CR 601.2f, 602.2b: use current colors when locking the cost.
        Amount::Distinct {
            set,
            characteristic: characteristic @ mtg_contracts::kir::DistinctCharacteristic::Color,
        } => {
            let members = txn.characteristic_set(source, set)?;
            return effects::distinct_values(*characteristic, members.iter().map(|(_, c)| c))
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
            for (_, c) in txn.characteristic_set(source, set)? {
                total.add(&c.printed_mana_value());
            }
            return Ok(Some(total));
        }
        Amount::Total {
            set,
            stat: stat @ (Stat::Power | Stat::Toughness),
        } => {
            let members = txn.characteristic_set(source, set)?;
            let total = txn.total_stat(members.into_iter().map(|(id, _)| id), *stat)?;
            return Ok(Some(total.max(Quantity::zero())));
        }
        _ => return txn.static_amount(source, amount, None),
    };
    let mut result = Quantity::zero();
    for (id, _) in txn.characteristic_set(source, set)? {
        let current = txn.characteristics(id)?;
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
    let mut count = 0;
    for target in txn
        .battlefield_static_sources(None)
        .filter(|target| target.id.card != entrant.id.card)
    {
        let characteristics = txn.structural_characteristics(target.id)?;
        if txn.static_predicate(
            filter,
            Holder::of(entrant),
            target,
            &characteristics,
            target.controller,
        )? {
            count += 1;
        }
    }
    Ok(count)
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
        let characteristics = txn.structural_characteristics(target.id)?;
        if txn.static_predicate(
            filter,
            Holder::of(entrant),
            target,
            &characteristics,
            target.controller,
        )? {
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

fn static_condition(txn: &RulesTxn, source: &Object, condition: &Cond) -> Result<bool, String> {
    txn.evaluate_condition(
        &CondCtx::Static {
            source,
            types: None,
        },
        condition,
    )
}
