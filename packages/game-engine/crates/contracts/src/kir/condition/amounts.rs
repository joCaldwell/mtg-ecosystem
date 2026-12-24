//! Amount, set, and board-filter admission per condition site.
use crate::kir::statics::{Counting, Read};
use crate::kir::{
    Amount, Atom, DistinctCharacteristic, Domain, EventPattern, KirError, Plain, PlayerExpr, Pred,
    Ref, SetExpr, Stat, ZoneExpr, described,
};

use super::predicates::{
    Subject, attachment_hosts, collect_controllers, departure_role, facts_pred,
};
use super::{Checker, CondSite, designation_domain, require, trigger_source, unread};

/// CR 601.2c, 608.2b: a number a target's description compares with, read
/// from the public game with the ability's controller as "you".
pub(in crate::kir) fn reads_the_table(amount: &Amount) -> bool {
    let site = CondSite::Activation { source: false };
    let vars = vec![];
    matches!(Checker { site, vars }.amount(amount), Ok(false))
}

impl Checker<'_> {
    /// Whether the amount can read as absent, or why the site can't read it.
    pub(super) fn amount(&self, amount: &Amount) -> Result<bool, KirError> {
        if let Amount::Fixed { .. } = amount {
            return Ok(false);
        }
        if let Amount::Distinct {
            set,
            characteristic: DistinctCharacteristic::Power,
        } = amount
        {
            require(
                matches!(self.site, CondSite::Trigger { .. }),
                "distinct_power_site",
            )?;
            let SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } = set
            else {
                return Err(unread("distinct_power_set"));
            };
            // CR 208.3, 613.4: each member must have fully derived power.
            require(filter.only_creatures(), "distinct_power_of_noncreatures")?;
            self.board(filter)?;
            return Ok(false);
        }
        match self.site {
            CondSite::Resolution { scope } => scope.amount(amount, &self.vars),
            CondSite::Duration { .. } => Err(unread("duration_amount")),
            // CR 119.1, 614.12: each existential member is a live seat
            // with public life and counters, including before the entrant moves.
            CondSite::Static { .. } | CondSite::Entry
                if let Amount::LifeOf {
                    player:
                        PlayerExpr::Is {
                            who: Ref::BoundVar { id },
                        },
                }
                | Amount::PlayerCounters {
                    player:
                        PlayerExpr::Is {
                            who: Ref::BoundVar { id },
                        },
                    ..
                } = amount =>
            {
                require(self.vars.contains(id), "player")
            }
            CondSite::Static { .. }
                if let Amount::Greatest {
                    over: Domain::Players { .. },
                    ..
                } = amount =>
            {
                return self.site_amount(amount);
            }
            CondSite::Static { moment } => require(
                Counting {
                    site: self.static_site(moment),
                    read: Read::Condition,
                }
                .supplies(amount),
                "static_amount",
            ),
            CondSite::Entry => match amount {
                Amount::Count {
                    set:
                        SetExpr::Matching {
                            zone: ZoneExpr::Battlefield,
                            filter,
                        },
                } => require(crate::kir::statics::entry_pred(filter), "entry_count"),
                // CR 102.3: the number of opponents.
                Amount::CountPlayers { players } if players.is_opponents_of_you() => Ok(()),
                _ => Err(unread("entry_amount")),
            },
            CondSite::Trigger { .. }
            | CondSite::Activation { .. }
            | CondSite::SpellAnnouncement
            | CondSite::Rule { .. } => return self.site_amount(amount),
        }?;
        Ok(false)
    }

    fn site_amount(&self, amount: &Amount) -> Result<bool, KirError> {
        match amount {
            Amount::Count { set } => self.set(set),
            // CR 119.1: a player's life total.
            Amount::LifeOf { player } => self.player(player),
            // CR 122.1: the counters a player has.
            Amount::PlayerCounters { player, .. } => self.player(player),
            // CR 208.1, 208.3: the total power of matching creatures. Only
            // a creature has power, so the filter must admit only
            // creatures; a noncreature member would have none to add.
            Amount::Total {
                set:
                    SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        filter,
                    },
                stat: Stat::Power,
            } => {
                require(filter.only_creatures(), "total_power_of_noncreatures")?;
                self.board(filter)
            }
            // CR 102.2-102.3, 608.2h: the greatest value of `of` for
            // one player of a domain, each bound in turn as `var`.
            Amount::Greatest {
                var,
                over: Domain::Players { players, .. },
                of,
            } => {
                require(
                    designation_domain(players) && !self.vars.contains(var),
                    "player_domain",
                )?;
                let mut vars = self.vars.clone();
                vars.push(*var);
                return Checker {
                    site: self.site,
                    vars,
                }
                .amount(of);
            }
            // CR 202.3, 208.3: the greatest mana value among matching
            // permanents, or power or toughness among creatures.
            greatest @ Amount::Greatest { .. }
                if let Some((
                    SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        filter,
                    },
                    stat,
                )) = greatest.greatest_stat() =>
            {
                require(
                    stat == Stat::ManaValue || filter.only_creatures(),
                    "greatest_stat_of_noncreatures",
                )?;
                self.board(filter)
            }
            // CR 205.2a, 404: the card types among a graveyard's cards.
            Amount::Distinct {
                set:
                    SetExpr::Matching {
                        zone: ZoneExpr::Graveyard { of },
                        filter,
                    },
                characteristic: DistinctCharacteristic::CardType,
            } => {
                self.player(of)?;
                require(described(&Plain::CARD, filter).is_ok(), "graveyard_filter")
            }
            // CR 107.3m, 603.4: a self-entry trigger reads the X of the
            // spell that became its source, zero for any other entry.
            value
                if value.is_announced_x()
                    && matches!(self.site, CondSite::Trigger { pattern }
                    if *pattern == EventPattern::self_enters()) =>
            {
                Ok(())
            }
            // CR 608.2h, 702.30a: the source's control interval, absent
            // when "you" no longer control it.
            Amount::UpkeepsInControl {
                object: Ref::Source,
                player,
            } if let CondSite::Trigger { pattern } = self.site => {
                trigger_source(pattern)?;
                self.player(player)?;
                return Ok(true);
            }
            // CR 122.1–2, 603.4, 608.2h: both reads need a public
            // battlefield appearance. A missing appearance is absent.
            Amount::CountersOn { object, counter }
                if let CondSite::Trigger { pattern } = self.site =>
            {
                require(
                    counter
                        .as_ref()
                        .is_none_or(crate::kir::CounterKind::admitted),
                    "counter_kind",
                )?;
                match object {
                    Ref::Source => require(
                        pattern.functioning_zone() == Some(crate::FunctioningZone::Battlefield),
                        "source_zone",
                    )?,
                    Ref::EventObject { role } => departure_role(pattern, *role)?,
                    _ => return Err(unread("counter_object")),
                }
                return Ok(true);
            }
            // CR 122.1: counters of one kind on a battlefield static's
            // own permanent. A count of all kinds is rejected first.
            Amount::CountersOn {
                object: Ref::Source,
                counter: Some(counter),
            } if matches!(self.site, CondSite::Rule { source: true }) => {
                require(*counter != crate::kir::CounterKind::Loyalty, "counter_kind")
            }
            // CR 700.5: the static's controller's devotion.
            Amount::Devotion { player, colors } if matches!(self.site, CondSite::Rule { .. }) => {
                require(
                    player.is_you()
                        && !colors.is_empty()
                        && colors.iter().all(|c| *c != crate::Color::C),
                    "devotion",
                )
            }
            // CR 208.1, 608.2h: the source's own power or toughness, as it
            // is or last was. A source without one has nothing to compare:
            // both the comparison and its negation are then unmet.
            Amount::StatOf {
                object: Ref::Source,
                stat: Stat::Power | Stat::Toughness,
            } if let CondSite::Trigger { pattern } = self.site => trigger_source(pattern),
            Amount::History { query } => self.history(query),
            _ => Err(unread("amount")),
        }?;
        Ok(false)
    }

    /// CR 400.2, 402.3: a public set the current-state reader counts.
    pub(super) fn set(&self, set: &SetExpr) -> Result<(), KirError> {
        match self.site {
            CondSite::Resolution { scope } => scope.set(set),
            CondSite::Static { moment } => {
                if let SetExpr::Matching { filter, .. } = set {
                    attachment_hosts(filter, Subject::Board)?;
                }
                require(self.static_site(moment).counts(set), "static_set")
            }
            // CR 611.2b: a battlefield set the duration reader counts.
            CondSite::Duration { .. } => match set {
                SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    filter,
                } => self.board(filter),
                _ => Err(unread("set")),
            },
            CondSite::Entry => match set {
                SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    filter,
                } => require(crate::kir::statics::entry_pred(filter), "entry_count"),
                _ => Err(unread("entry_set")),
            },
            CondSite::Trigger { .. }
            | CondSite::Activation { .. }
            | CondSite::SpellAnnouncement
            | CondSite::Rule { .. } => match set {
                SetExpr::Matching {
                    zone: ZoneExpr::Battlefield,
                    filter,
                } => self.board(filter),
                // CR 404.2: every graveyard is public.
                SetExpr::Matching {
                    zone: ZoneExpr::Graveyards,
                    filter,
                } if matches!(self.site, CondSite::Rule { .. }) => {
                    require(described(&Plain::CARD, filter).is_ok(), "graveyard_filter")
                }
                SetExpr::Matching {
                    zone: ZoneExpr::Graveyard { of },
                    filter,
                } => {
                    self.player(of)?;
                    require(described(&Plain::CARD, filter).is_ok(), "graveyard_filter")
                }
                SetExpr::Matching {
                    zone: ZoneExpr::Hand { of },
                    filter,
                } => {
                    self.player(of)?;
                    // CR 402.3: a hand's size is public, its cards are not.
                    require(filter.0.is_empty(), "hidden_zone")
                }
                // CR 401.3: so is a library's.
                SetExpr::Matching {
                    zone: ZoneExpr::Library { of },
                    filter,
                } if matches!(self.site, CondSite::Rule { .. }) => {
                    self.player(of)?;
                    require(filter.0.is_empty(), "hidden_zone")
                }
                // CR 607.2a, 406.3: the cards in exile linked to the source
                // of the ability; a face-down card is counted, unseen.
                SetExpr::LinkedExile { filter }
                    if matches!(
                        self.site,
                        CondSite::Activation { source: true }
                            | CondSite::Trigger { .. }
                            | CondSite::Rule { source: true }
                    ) =>
                {
                    require(
                        described(&Plain::CARD, filter).is_ok(),
                        "linked_exile_filter",
                    )
                }
                _ => Err(unread("set")),
            },
        }
    }

    /// CR 109.5, 613: a battlefield filter over derived facts. A controller
    /// is "you", an opponent, any player or one bound player; identity names
    /// only the source.
    pub(super) fn board(&self, filter: &Pred) -> Result<(), KirError> {
        let mut controllers = Vec::new();
        collect_controllers(filter, &mut controllers);
        for player in controllers {
            if !designation_domain(player) {
                self.player(player)?;
            }
        }
        let subject = match self.site {
            CondSite::Duration { source, single } => Subject::DurationBoard { source, single },
            _ => Subject::Board,
        };
        attachment_hosts(filter, subject)?;
        for atom in &filter.0 {
            let Atom::IsNot { object } = atom else {
                continue;
            };
            let bound = match (self.site, object) {
                (_, Ref::Source)
                | (CondSite::Static { .. } | CondSite::Trigger { .. }, Ref::AttachedTo) => true,
                (CondSite::Trigger { pattern }, Ref::EventObject { role }) => {
                    pattern.supplies_object(*role)
                }
                _ => false,
            };
            require(bound, "excluded_object")?;
        }
        // CR 608.2h: a comparison with the greatest stat among permanents
        // is measured once, before the set is read.
        if subject == Subject::Board {
            for bound in filter.computed_bounds() {
                require(bound.greatest_stat().is_some(), "board_filter")?;
                self.amount(bound)?;
            }
        }
        require(facts_pred(filter, 0, subject), "board_filter")
    }
}
