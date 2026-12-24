//! Current-state board, graveyard, count, amount, and measure readers for conditions.
use super::leaves::{source_bound, trigger_source_facts};
use super::{CondCtx, Mode, TriggerStage, Walk, flag};
use crate::engine::{Object, ObjectId, Quantity, Zone, triggers};
use crate::query::{self, ObjectFacts, Tri};
use mtg_contracts::kir::{
    Amount, Atom, DistinctCharacteristic, Measure, PlayerExpr, Pred, Ref, Resolved, SetExpr, Stat,
    ZoneExpr,
};
use std::collections::{BTreeMap, BTreeSet};

// The current-state reader: trigger, activation and mana `Instead`
// conditions read derived `object_facts` (CR 613) as the condition is
// checked.
impl Walk<'_, '_, '_> {
    /// CR 611.2c: an attachment host is the duration's one captured
    /// recipient; the checker admits no other.
    fn recipient(&self, host: &Ref) -> Result<ObjectId, String> {
        match (self.ctx, host) {
            (
                CondCtx::Effect {
                    recipients: [one], ..
                },
                Ref::Recipient,
            ) => Ok(*one),
            // CR 301.5a, 303.4b: a battlefield static's own permanent.
            (
                CondCtx::Rule {
                    source: Some(source),
                    ..
                },
                Ref::Source,
            ) => Ok(*source),
            _ => Err("attachment host has no reader at this site".into()),
        }
    }

    pub(super) fn source(&self) -> Option<ObjectId> {
        match self.ctx {
            CondCtx::Trigger(read) => Some(read.source),
            CondCtx::Activation { source, .. } | CondCtx::Rule { source, .. } => *source,
            CondCtx::Effect { source, .. } => Some(*source),
            _ => None,
        }
    }

    /// CR 109.5, 110.1, 702.26b: the phased-in permanents matching
    /// `filter`. A `ControlledBy` atom naming a player other than "you" is
    /// resolved to that player; the source compares by identity, including
    /// after it has left (CR 603.4).
    pub(super) fn board(&self, filter: &Pred) -> Result<Vec<ObjectId>, String> {
        let txn = self.txn;
        let you = self.ctx.you(txn)?;
        // CR 608.2h: each computed comparison is measured once.
        let absent = Resolved::Absent(mtg_contracts::kir::AbsentReason::NotPerformed);
        let measured = filter.measured(&mut |value| {
            Ok::<_, String>(Some(
                self.current_amount(value)?
                    .map_or_else(|| absent.clone(), Resolved::Present),
            ))
        })?;
        let Resolved::Present(filter) = measured else {
            return Ok(Vec::new());
        };
        let mut controller = None;
        let mut hosts = Vec::new();
        let mut rest = Vec::with_capacity(filter.0.len());
        for atom in &filter.0 {
            match atom {
                // CR 303.4b, 611.2c: the duration's one captured recipient.
                Atom::AttachedTo { host } => hosts.push(self.recipient(host)?),
                // CR 102.2-102.3: "an opponent" and "a player" are read per
                // permanent; any other player is one bound player.
                Atom::ControlledBy {
                    player: player @ PlayerExpr::Is { .. },
                } if !player.is_you() => {
                    let player = self.one_player(player)?;
                    if controller.is_some_and(|c| c != player) {
                        return Ok(Vec::new());
                    }
                    controller = Some(player);
                }
                _ => rest.push(atom.clone()),
            }
        }
        let rest = Pred(rest);
        let source = self.source();
        let identity = |r: &Ref| match r {
            Ref::Source => source,
            // CR 301.5a: a battlefield rule names the current host only.
            Ref::AttachedTo => txn.current(source?).ok()?.attached_to?.object(),
            // CR 603.4: the object the trigger's event named.
            Ref::EventObject { role } => match self.ctx {
                CondCtx::Trigger(read) => read.binding.named_object(*role),
                _ => None,
            },
            _ => None,
        };
        Ok(txn
            .state
            .rules
            .objects
            .values()
            .filter(|o| o.present_on_battlefield())
            // CR 800.4a: a duration reads the battlefield without a departed
            // owner's objects, even mid-removal.
            .filter(|o| {
                !matches!(self.ctx, CondCtx::Effect { .. }) || txn.duration_battlefield(o.id)
            })
            .filter(|o| controller.is_none_or(|c| o.controller == c))
            .filter(|o| hosts.iter().all(|host| o.is_attached_to(*host)))
            .filter(|o| {
                triggers::holds(
                    &rest,
                    Some(&txn.object_facts(o)),
                    you.into(),
                    o.id,
                    &identity,
                )
            })
            .map(|o| o.id)
            .collect())
    }

    /// CR 111.8, 404.1: the cards a player owns in their graveyard.
    pub(super) fn graveyard(&self, of: &PlayerExpr, filter: &Pred) -> Result<Vec<&Object>, String> {
        let txn = self.txn;
        let owner = self.one_player(of)?;
        let you = self.ctx.you(txn)?;
        Ok(txn
            .state
            .rules
            .objects
            .values()
            .filter(|o| {
                let facts = txn.object_facts(o);
                o.zone == (Zone::Graveyard { owner })
                    && facts.is_token() == Tri::No
                    && query::matches_pred(&facts, you, filter) == Tri::Yes
            })
            .collect())
    }

    pub(super) fn current_count(&self, set: &SetExpr) -> Result<usize, String> {
        let txn = self.txn;
        Ok(match set {
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } => self.board(filter)?.len(),
            SetExpr::Matching {
                zone: ZoneExpr::Graveyard { of },
                filter,
            } => self.graveyard(of, filter)?.len(),
            // CR 404.2: the cards in every graveyard.
            SetExpr::Matching {
                zone: ZoneExpr::Graveyards,
                filter,
            } => {
                let you = self.ctx.you(txn)?;
                txn.state
                    .rules
                    .objects
                    .values()
                    .filter(|o| {
                        let facts = txn.object_facts(o);
                        matches!(o.zone, Zone::Graveyard { .. })
                            && facts.is_token() == Tri::No
                            && query::matches_pred(&facts, you, filter) == Tri::Yes
                    })
                    .count()
            }
            // CR 402.3: the number of cards in a hand is public. CR 108.2:
            // a token isn't a card.
            SetExpr::Matching {
                zone: ZoneExpr::Hand { of },
                filter,
            } if filter.0.is_empty() => {
                let owner = self.one_player(of)?;
                txn.state
                    .rules
                    .objects
                    .values()
                    .filter(|o| {
                        o.zone == (Zone::Hand { owner })
                            && !txn.state.rules.tokens.contains_key(&o.id.card)
                    })
                    .count()
            }
            // CR 401.3: a library's size is public.
            SetExpr::Matching {
                zone: ZoneExpr::Library { of },
                filter,
            } if filter.0.is_empty() => txn
                .state
                .rules
                .libraries
                .get(&self.one_player(of)?)
                .map_or(0, Vec::len),
            // CR 607.2a, 400.7: the cards linked to the ability's source.
            SetExpr::LinkedExile { filter } => {
                let you = self.ctx.you(txn)?;
                let mut cards =
                    txn.linked_cards(self.source().ok_or("linked exile read has no source")?);
                cards.retain(|id| {
                    filter.is_empty()
                        || txn.current(*id).is_ok_and(|card| {
                            query::matches_pred(&txn.object_facts(card), you, filter) == Tri::Yes
                        })
                });
                cards.len()
            }
            _ => return Err("condition set has no current-state reader".into()),
        })
    }

    pub(super) fn current_amount(&self, amount: &Amount) -> Result<Option<Quantity>, String> {
        let txn = self.txn;
        let quantity = |n: usize| {
            i64::try_from(n)
                .map(Quantity::from)
                .map_err(|_| "condition count limit".to_string())
        };
        Ok(Some(match amount {
            // CR 102.2-102.3, 608.2h: the greatest value of `of` with each
            // player of the domain bound in turn; zero when there is none.
            Amount::Greatest {
                var,
                over: mtg_contracts::kir::Domain::Players { players, .. },
                of,
            } => {
                let mut greatest = Quantity::zero();
                for member in self.read_players(players)? {
                    let mut vars = self.vars.clone();
                    vars.push((*var, member));
                    let walk = Walk {
                        txn,
                        ctx: self.ctx,
                        mode: Mode::Live(None),
                        vars,
                    };
                    let Some(value) = walk.current_amount(of)? else {
                        return Ok(None);
                    };
                    greatest = greatest.max(value);
                }
                greatest
            }
            Amount::History { query } => self.current_history(query)?,
            Amount::Fixed { value } => value.clone(),
            // CR 208.1, 603.4, 608.2h: the trigger's own source.
            Amount::SignedStatOf {
                object: Ref::Source,
                ..
            } if let CondCtx::Trigger(read) = self.ctx => {
                let source = trigger_source_facts(txn, read);
                return Ok(source_bound(
                    source.as_ref().map(|facts| &facts.characteristics),
                    amount,
                ));
            }
            Amount::Count { set } => quantity(self.current_count(set)?)?,
            // CR 119.1: a player's life total.
            Amount::LifeOf { player } => self.life_of(player)?,
            // CR 122.1: the counters a player has.
            Amount::PlayerCounters { player, counter } => {
                txn.player_counter_total(self.one_player(player)?, *counter)
            }
            // CR 122.1, 603.4, 608.2h: at collection the event observer
            // provides the source appearance. At resolution the invocation
            // owns the last-known balance, refreshed on departure.
            Amount::CountersOn {
                object: Ref::Source,
                counter,
            } if let CondCtx::Trigger(read) = self.ctx => {
                if read.stage == TriggerStage::Resolution && txn.is_battlefield_object(read.source)
                {
                    return Ok(Some(
                        txn.object_before(read.source)?
                            .counter_balance(counter.as_ref()),
                    ));
                }
                let facts = read.last_known;
                return Ok((facts.object == read.source
                    && facts.zone == Zone::Battlefield
                    && facts.phased_out.is_none())
                .then(|| facts.counter_balance(counter.as_ref())));
            }
            // CR 122.1: counters of one kind on a battlefield static's own
            // permanent, as it is now.
            Amount::CountersOn {
                object: Ref::Source,
                counter: Some(counter),
            } if let CondCtx::Rule {
                source: Some(source),
                ..
            } = self.ctx =>
            {
                txn.current(*source)?.counter_count(counter)
            }
            // CR 700.5: a player's devotion.
            Amount::Devotion { player, colors } if matches!(self.ctx, CondCtx::Rule { .. }) => {
                txn.devotion(self.one_player(player)?, colors)?
            }
            // CR 208.1, 208.3: total power or toughness of the matching
            // permanents.
            Amount::Total {
                set:
                    SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        filter,
                    },
                stat: stat @ (Stat::Power | Stat::Toughness),
            } => txn.total_stat(self.board(filter)?, *stat)?,
            // CR 202.3, 208.1: the greatest stat among the matching
            // permanents; zero when none match.
            greatest @ Amount::Greatest { .. }
                if let Some((
                    SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        filter,
                    },
                    stat,
                )) = greatest.greatest_stat() =>
            {
                txn.extreme_stat(
                    self.board(filter)?,
                    stat,
                    mtg_contracts::kir::Extremum::Greatest,
                )?
            }
            // CR 107.1b, 208.3, 613.4: negative and positive derived
            // powers both contribute one value, however many objects share it.
            Amount::Distinct {
                set:
                    SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        filter,
                    },
                characteristic: DistinctCharacteristic::Power,
            } => {
                let mut powers = BTreeSet::new();
                for object in self.board(filter)? {
                    powers.insert(
                        txn.characteristics(object)?
                            .power
                            .ok_or("missing battlefield creature power")?,
                    );
                }
                quantity(powers.len())?
            }
            // CR 205.2a, 404: every card type among a player's graveyard cards.
            Amount::Distinct {
                set:
                    SetExpr::Matching {
                        zone: ZoneExpr::Graveyard { of },
                        filter,
                    },
                characteristic: DistinctCharacteristic::CardType,
            } => {
                let cards = self
                    .graveyard(of, filter)?
                    .into_iter()
                    .map(|o| {
                        txn.object_facts(o)
                            .derived()
                            .map(std::borrow::Cow::into_owned)
                            .ok_or("graveyard card characteristics")
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                crate::engine::effects::distinct_values(DistinctCharacteristic::CardType, &cards)?
            }
            // CR 608.2h, 702.30a: the source's current control interval, or
            // the interval it had as it departed. Absent when the player
            // doesn't control it.
            Amount::UpkeepsInControl {
                object: Ref::Source,
                player,
            } => {
                let CondCtx::Trigger(read) = self.ctx else {
                    return Err("control history has no reader at this site".into());
                };
                let player = self.one_player(player)?;
                let (holder, since) = match txn.current(read.source) {
                    Ok(o) if o.zone == Zone::Battlefield => (o.controller, o.control_upkeeps),
                    _ => (read.last_known.controller, read.last_known.control_upkeeps),
                };
                let upkeeps = txn.state.rules.players[player.0 as usize].steps.upkeeps();
                let Some(since) = since.filter(|_| holder == player) else {
                    return Ok(None);
                };
                let Some(held) = upkeeps.checked_sub(since) else {
                    return Ok(None);
                };
                Quantity::from_u64(held)
            }
            // CR 903.4f: read only as an activation's locked life cost.
            Amount::CommanderIdentityColors { .. } => {
                return Err("commander identity colors outside an activation's life cost".into());
            }
            _ => return Err("condition amount has no current-state reader".into()),
        }))
    }

    /// The activation measures (CR 602.5), one of them also read by a
    /// resolving "if" (CR 608.2c) and a static's "as long as" (CR 604.2).
    pub(super) fn measured(&self, measure: &Measure) -> Result<Option<Quantity>, String> {
        let txn = self.txn;
        let (player, source) = match self.ctx {
            CondCtx::Activation { player, source, .. }
            | CondCtx::Rule {
                controller: player,
                source,
            } => (*player, *source),
            CondCtx::Resolution { .. } | CondCtx::Static { .. }
                if matches!(measure, Measure::LifeAboveStarting {}) =>
            {
                (self.ctx.you(txn)?, None)
            }
            _ => return Err("measure has no reader at this site".into()),
        };
        let count = |n: usize| {
            i64::try_from(n)
                .map(Quantity::from)
                .map_err(|_| "condition count limit".to_string())
        };
        let matching = |o: &Object, filter: &Pred| {
            query::matches_battlefield_pred(&txn.object_facts(o), player, filter) == Tri::Yes
        };
        Ok(Some(match measure {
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
                flag(txn.entered_this_turn(source.ok_or("measure reads no source")?)?)
            }
        }))
    }
}
