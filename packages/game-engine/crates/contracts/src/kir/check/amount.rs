//! Amount operand scoping and auditing for KIR nodes.
use super::*;

/// CR 400.2: whether `amount` reads cards of a hidden zone beyond their
/// number.
pub(super) fn counts_hidden_characteristics(amount: &Amount) -> bool {
    let hidden = |set: &SetExpr, counted: bool| match set {
        SetExpr::Matching { zone, filter } => {
            *zone == ZoneExpr::Anywhere || zone.hidden() && !(counted && filter.0.is_empty())
        }
        _ => false,
    };
    match amount {
        Amount::Count { set } => hidden(set, true),
        Amount::Greatest {
            over: Domain::Objects { set },
            ..
        }
        | Amount::Least {
            over: Domain::Objects { set },
            ..
        }
        | Amount::Total { set, .. }
        | Amount::Distinct { set, .. } => hidden(set, false),
        Amount::Greatest { of, .. } | Amount::Least { of, .. } => counts_hidden_characteristics(of),
        Amount::Times { of, .. } | Amount::Fraction { of, .. } => counts_hidden_characteristics(of),
        Amount::Sum { terms } => terms.iter().any(counts_hidden_characteristics),
        Amount::Difference {
            minuend,
            subtrahend,
        } => counts_hidden_characteristics(minuend) || counts_hidden_characteristics(subtrahend),
        _ => false,
    }
}

/// Whether `amount` counts distinct values of a characteristic anywhere.
pub(super) fn counts_distinct(amount: &Amount) -> bool {
    match amount {
        Amount::Distinct { .. } => true,
        Amount::Times { of, .. } | Amount::Fraction { of, .. } => counts_distinct(of),
        Amount::Sum { terms } => terms.iter().any(counts_distinct),
        Amount::Difference {
            minuend,
            subtrahend,
        } => counts_distinct(minuend) || counts_distinct(subtrahend),
        _ => false,
    }
}

/// CR 400.2, 608.2h: whether every seat sees the appearance an effect reads
/// for this event object: a permanent, a spell, or the object as it last
/// existed in one of those public zones. Exhaustive, so a role that can name
/// a hidden card (a drawn card) is classified here before it reaches a
/// characteristic read.
pub(super) fn public_event_object(role: EventObjectRole) -> bool {
    use EventObjectRole::*;
    match role {
        Entered | Died | DealtDamage | Damaged | CastSpell | ManaProducer | AbilitySource
        | Attacked | CombatCounterpart | Chosen | Sacrificed | LeftBattlefield
        | ZoneChangeSuccessor | TurnedFaceUp | Transformed | Spared | Host | Subject => true,
    }
}

impl Walk<'_, '_> {
    pub(super) fn amount(&mut self, amount: &Amount) -> Result<(), KirError> {
        if let Some(reads) = &mut self.cost_reads {
            match amount {
                Amount::StatOf {
                    object: Ref::Past { of: Past::Cost, .. },
                    stat,
                } => reads.push(CostRead::Stat(*stat)),
                Amount::Var {
                    of: Ref::Past { of: Past::Cost, .. },
                } => reads.push(CostRead::Amount),
                _ => {}
            }
        }
        if matches!(
            amount,
            Amount::Sum { .. }
                | Amount::Difference { .. }
                | Amount::Times { .. }
                | Amount::Fraction { .. }
                | Amount::Greatest { .. }
                | Amount::Least { .. }
                | Amount::Total { .. }
        ) {
            self.partial_operand(|part| part.amount(amount))?;
        }
        match amount {
            Amount::Fixed { .. } => Ok(()),
            Amount::CostPayments { options } => {
                self.reads_links = true;
                let counts_given = *options == [CastOptionKey::Given]
                    && (self.env.given).is_some_and(CastOption::repeats);
                if self.scan
                    || counts_given
                    || (!self.env.granted
                        && self.env.context != Context::Spell
                        && (self.env.source_zone == FunctioningZone::Battlefield
                            || self.env.event.is_some_and(EventPattern::casts_source))
                        && counts_repeatable(self.env.cast_options, options))
                {
                    Ok(())
                } else {
                    kind("unlinked payment count")
                }
            }
            // CR 702.140d: only an ability of the merged permanent counts it.
            Amount::Mutations {} if self.scan => self.reference(&Ref::Source).map(drop),
            Amount::Mutations {} => {
                if self.env.context != Context::Spell
                    && self.env.source_zone == FunctioningZone::Battlefield
                {
                    Ok(())
                } else {
                    kind("mutation count without a permanent")
                }
            }
            // CR 601.2f: read only as a spell cost change's multiplier.
            Amount::SpellTargets { .. } => scope("a spell's target count is read only by its cost"),
            // CR 903.4f: read only as an activation's life cost.
            Amount::CommanderIdentityColors { .. } => {
                scope("commander identity colors outside an activation's life cost")
            }
            // CR 107.1b: admitted only by `resolving_change`.
            Amount::SignedStatOf { .. } => scope("a signed stat outside a P/T change's own delta"),
            Amount::Var { of } => {
                self.sided(of, false)?;
                let chosen = RefKind::Value(ValueKind::Number);
                self.expect(of, &[RefKind::Number, chosen], "amount")
                    .map(drop)
            }
            // CR 701.38b: the tally of one of the vote's words.
            Amount::Votes { var, word } => match self.reference(&Ref::BoundVar { id: *var })? {
                _ if self.scan => Ok(()),
                RefKind::Votes { words } if (*word as usize) < words => Ok(()),
                _ => kind("a vote's tally names one of its words"),
            },
            // CR 608.2d: read only as a division's per-recipient counter
            // amount (`Counters::operands`).
            Amount::Share { .. } => scope("divided share outside its division's placement"),
            Amount::Count { set } => {
                // CR 400.2, 402.3, 401.2: the size of a hand or library is
                // public, which cards it holds is not. A filtered count of a
                // hidden zone would publish the answer of a private question.
                if let SetExpr::Matching { zone, filter } = set
                    && zone.hidden()
                    && !filter.0.is_empty()
                {
                    return Err(KirError::HiddenCount);
                }
                self.tested_set(set)
            }
            // CR 202.3e, 603.7c, 608.2h: of a taken spell, only the mana value
            // it had is known.
            Amount::StatOf {
                object,
                stat: Stat::ManaValue,
            } if self.took_controller(object) => Ok(()),
            // CR 400.7j, 608.2h: the one object an earlier step of the
            // sequence acted on and left in a public zone.
            Amount::StatOf {
                object:
                    pool @ Ref::Past {
                        of: Past::Kept { id },
                        role: StepRole::Objects,
                        side,
                    },
                ..
            } => {
                self.sided(pool, true)?;
                self.expect(pool, &[RefKind::Pool], "measured step object")?;
                if !self.scan && !self.producer(*id).is_some_and(|step| step.measured(*side)) {
                    return scope(format!("name {id} saves no single public object"));
                }
                Ok(())
            }
            // CR 202.3e, 608.2h: a spell's on the stack, or as it last was
            // there. An ability has none.
            Amount::StatOf {
                object: object @ Ref::Target { .. },
                stat: Stat::ManaValue | Stat::Power,
            } if !self.scan
                && self
                    .stack_operand_place(object)?
                    .is_some_and(|place| place.spells && !place.abilities()) =>
            {
                self.expect(object, &[RefKind::StackObject], "measured spell")
                    .map(drop)
            }
            Amount::StatOf { object, .. } | Amount::CountersOn { object, .. } => {
                self.sided(object, true)?;
                self.expect(object, &[RefKind::Object], "measured object")
                    .map(drop)
            }
            // CR 608.2h: `of` is read once per member, each bound as `var`.
            Amount::Greatest { var, over, of } | Amount::Least { var, over, of } => {
                let kind = match over {
                    Domain::Objects { set } => {
                        self.measured_set(set)?;
                        RefKind::Object
                    }
                    Domain::Players { players, .. } => {
                        self.player(players)?;
                        RefKind::Player
                    }
                };
                self.bind(*var, kind)?;
                let result = self.amount(of);
                self.bound.pop();
                self.bound_reads.remove(var);
                result
            }
            Amount::BlockersOf { object, .. } => self
                .expect(object, &[RefKind::Object], "blocked object")
                .map(drop),
            // CR 608.2h, 903.8: the reference proves the event supplies the
            // spell whose retained total this reads.
            Amount::History { query } if **query == HistoryQuery::event_command_casts() => {
                self.reference(&HistoryQuery::EVENT_SPELL).map(drop)
            }
            Amount::History { query } => {
                if let Some(reads) = &mut self.event_reads {
                    reads.stack |= query.window == HistoryWindow::EventPrefix;
                    if query.player == HistoryPlayer::EventPlayer {
                        reads.players.insert(EventPlayerRole::Caster);
                    }
                }
                self.history_reads(query);
                self.history_query(query, false)
            }
            Amount::Fraction { of, divisor, .. } => {
                if !matches!(divisor, 2 | 3) {
                    return kind("a fraction is a half or a third");
                }
                self.amount(of)
            }
            Amount::Times { of, .. } => self.amount(of),
            Amount::Sum { terms } => terms.iter().try_for_each(|term| self.amount(term)),
            Amount::Difference {
                minuend,
                subtrahend,
            } => {
                self.amount(minuend)?;
                self.amount(subtrahend)
            }
            Amount::Devotion { player, .. } | Amount::LifeOf { player } => self.player(player),
            // CR 122.1: a player's counters are read at runtime.
            Amount::PlayerCounters { player, .. } => {
                if !self.scan {
                    self.out.capabilities.insert(Capability::PlayerCountersV1);
                }
                self.player(player)
            }
            // CR 102.2-102.3, 608.2h: the live players of a relative set as
            // the verb reads it.
            Amount::CountPlayers { players } => self.player(players),
            // CR 105.2, 608.2h: an effect reads the colours of one public
            // event object, or of the permanents a battlefield set matches,
            // as it is applied; every object it reads is public (CR 400.2).
            // CR 404.2: card types are read only across all graveyards or
            // in your graveyard.
            Amount::Distinct { set, .. } if amount.counts_graveyard_types() => self.set(set),
            // CR 205.2a, 608.2h: the colours or card types among an earlier
            // step's objects, each read as a count's filter reads it.
            Amount::Distinct {
                set:
                    set @ SetExpr::Past {
                        of: Past::Kept { .. },
                        ..
                    },
                characteristic: DistinctCharacteristic::Color | DistinctCharacteristic::CardType,
            } => self.measured_set(set),
            Amount::Distinct {
                set,
                characteristic,
            } => {
                if *characteristic != DistinctCharacteristic::Color {
                    return kind("distinct card or land types outside a static or condition");
                }
                match set {
                    SetExpr::One {
                        object: Ref::EventObject { role },
                    } if public_event_object(*role) => self.set(set),
                    SetExpr::One { .. } => {
                        scope("distinct colours of an object not every seat sees")
                    }
                    SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        ..
                    } => self.set(set),
                    SetExpr::Matching { zone, .. }
                        if zone.hidden() || *zone == ZoneExpr::Anywhere =>
                    {
                        scope("distinct colours among cards no other seat sees")
                    }
                    SetExpr::Matching { .. } => {
                        kind("distinct colours of a set outside the battlefield")
                    }
                    _ => scope("distinct colours of a set that can hold a hidden card"),
                }
            }
            // CR 208.1, 208.3, 608.2h: the total power or toughness of the
            // permanents a battlefield set matches, read once as it is
            // applied; a member with none (a noncreature) adds 0. Every
            // object it reads is public (CR 400.2).
            Amount::Total {
                set:
                    set @ SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        ..
                    },
                stat: Stat::Power | Stat::Toughness,
            } => self.set(set),
            // CR 607.2a, 607.3, 202.3: the total over the cards this object's
            // linked ability exiled. No printed card reads one it exiled face
            // down, which has no characteristics (CR 406.3a).
            Amount::Total {
                set: set @ SetExpr::LinkedExile { filter },
                ..
            } if filter.is_empty() => self.set(set),
            // CR 608.2h: the total over an earlier step's objects, each as it
            // last was, or as the public card it became.
            Amount::Total {
                set:
                    set @ SetExpr::Past {
                        of: Past::Kept { .. },
                        ..
                    },
                ..
            } => self.measured_set(set),
            // CR 608.2h, 701.20a: the total over cards an earlier step showed
            // where they are.
            Amount::Total {
                set: set @ SetExpr::Revealed { .. },
                ..
            } => self.set(set),
            Amount::Total { .. } => kind("total outside the battlefield or of another stat"),
            Amount::UpkeepsInControl { .. } => kind("control history outside a trigger predicate"),
        }
    }

    /// CR 608.2b, 608.2h: in a step of several parts (damage hits, counter
    /// clauses) the kernel reads an absent amount as the whole step not
    /// performed. That is right only for a read every part's amount shares:
    /// then no part has its information. A read only some parts make would
    /// have to drop those parts alone, so it is refused, except the program's
    /// only target, mandatory and a single choice, whose being illegal stops
    /// the whole program. Every reason an amount can be absent comes from one
    /// of these reads (core `evaluated_amount`).
    pub(super) fn part_reads(&self, amounts: &[&Amount]) -> Result<(), KirError> {
        if self.scan || amounts.len() < 2 {
            return Ok(());
        }
        let reads = amounts
            .iter()
            .map(|amount| {
                let mut walk = Walk::scan(self.env, None);
                walk.absent_reads = Some(BTreeSet::new());
                Walk::amount(&mut walk, amount)
                    .map_err(|_| KirError::Unaudited("part amount reads".into()))?;
                Ok(walk.absent_reads.unwrap_or_default())
            })
            .collect::<Result<Vec<_>, KirError>>()?;
        let only_target = match self.env.targets {
            [only] if only.number.is_one() => Some(only.slot),
            _ => None,
        };
        for read in reads.iter().flatten() {
            let shared = reads.iter().all(|part| part.contains(read));
            let only = matches!(read, AbsentRead::Ref(Ref::Target { slot, .. }) if Some(*slot) == only_target);
            if !shared && !only {
                return kind("part amounts that differ in a read that can be absent (CR 608.2b)");
            }
        }
        Ok(())
    }

    pub(super) fn control_amount(&mut self, amount: &Amount) -> Result<(), KirError> {
        self.amount(amount)?;
        if self.scan {
            return Ok(());
        }
        self.audit_control_amount(amount, &[])
    }

    pub(super) fn nonnegative_control_amount(&mut self, amount: &Amount) -> Result<(), KirError> {
        self.control_amount(amount)?;
        if !self.scan && amount.as_fixed().is_some_and(Quantity::is_negative) {
            return kind("negative control amount");
        }
        Ok(())
    }

    /// A fixed amount of at least `minimum`.
    pub(super) fn fixed_at_least(
        amount: &Amount,
        minimum: i64,
        what: &str,
    ) -> Result<(), KirError> {
        match amount.as_fixed() {
            Some(value) if *value >= Quantity::from(minimum) => Ok(()),
            Some(_) => kind(format!("{what} below {minimum}")),
            None => unaudited(format!("computed {what}")),
        }
    }

    /// CR 608.2h: counts evaluated by the flat verb executor.
    /// CR 608.2h: a number the game state supplies as the verb reads it: a
    /// count of an audited set, the greatest power, toughness or mana value
    /// among an audited battlefield set, or the controller's devotion
    /// (CR 700.5).
    pub(super) fn audit_verb_amount(&self, amount: &Amount) -> Result<(), KirError> {
        match amount {
            Amount::Count { set } => self.audit_verb_count(set),
            greatest @ Amount::Greatest { .. }
                if let Some((
                    SetExpr::Matching {
                        zone: zone @ ZoneExpr::Battlefield,
                        filter,
                    },
                    _,
                )) = greatest.greatest_stat() =>
            {
                self.reads(zone, filter)
            }
            // CR 208.1: "the total power of attacking creatures".
            Amount::Total {
                set:
                    SetExpr::Matching {
                        zone: zone @ ZoneExpr::Battlefield,
                        filter,
                    },
                stat: Stat::Power,
            } => self.reads(zone, filter),
            Amount::Devotion { player, colors }
                if player.is_you() && !colors.is_empty() && !colors.contains(&Color::C) =>
            {
                Ok(())
            }
            Amount::Times { factor, of }
                if *factor > Quantity::from(1) && !matches!(**of, Amount::Times { .. }) =>
            {
                self.audit_verb_amount(of)
            }
            // CR 122.1, 608.2h: the source's own admitted counter kinds.
            Amount::CountersOn {
                object: Ref::Source,
                counter,
            } if counter.as_ref().is_none_or(CounterKind::admitted) => Ok(()),
            // CR 702.23a: creatures blocking the ability's own source.
            // CR 702.121a: the combat's declared defenders.
            Amount::BlockersOf {
                object: Ref::Source,
                ..
            }
            | Amount::CostPayments { .. }
            | Amount::Mutations {}
            | Amount::History { .. } => Ok(()),
            // CR 102.3, 608.2h: the controller's live opponents.
            Amount::CountPlayers { players } if players.is_opponents_of_you() => Ok(()),
            // CR 208.3, 113.7a: the source's own stat, last known once gone.
            Amount::StatOf {
                object: Ref::Source,
                ..
            } => Ok(()),
            // CR 608.2h: the stat of the paid cost object or the event object,
            // current or last known; the reference audit proves each is
            // recorded. An earlier step's object needs a resolving task, so
            // only the evaluated amount audit admits it.
            Amount::StatOf {
                object:
                    Ref::EventObject { .. }
                    | Ref::Past {
                        of: Past::Cost,
                        role: StepRole::Objects,
                        ..
                    },
                ..
            } => Ok(()),
            // CR 107.3a, 602.2b: the number the activation cost paid, which
            // the reference audit admits only where the cost records it.
            Amount::Var {
                of:
                    Ref::Past {
                        of: Past::Cost,
                        role: StepRole::Amount,
                        ..
                    },
            } => Ok(()),
            _ => unaudited("resolution count"),
        }
    }
}
