//! Amount operand scoping and auditing for KIR nodes.
use super::*;

/// CR 400.2, 608.2h: whether every seat sees the appearance an effect reads
/// for this event object: a permanent, a spell, or the object as it last
/// existed in one of those public zones. Exhaustive, so a role that can name
/// a hidden card (a drawn card) is classified here before it reaches a
/// characteristic read.
pub(super) fn public_event_object(role: EventObjectRole) -> bool {
    match role {
        EventObjectRole::Subject
        | EventObjectRole::Other
        | EventObjectRole::Chosen
        | EventObjectRole::ZoneChangeSuccessor => true,
    }
}

impl Walk<'_, '_> {
    pub(super) fn amount(&mut self, amount: &Amount) -> Result<(), KirError> {
        if let Some(reads) = &mut self.cost_reads {
            match amount {
                Amount::StatOf {
                    object:
                        Ref::Past {
                            of: Past::Cost { term },
                            ..
                        },
                    stat,
                } => reads.push(CostRead::Stat {
                    term: *term,
                    stat: *stat,
                }),
                Amount::Var {
                    of:
                        Ref::Past {
                            of: Past::Cost { .. },
                            ..
                        },
                } => reads.push(CostRead::Amount),
                _ => {}
            }
        }
        if matches!(
            amount,
            Amount::Sum { .. }
                | Amount::GreaterOf { .. }
                | Amount::Difference { .. }
                | Amount::Times { .. }
                | Amount::Fraction { .. }
                | Amount::Greatest { .. }
                | Amount::Least { .. }
                | Amount::Total { .. }
        ) {
            self.partial_operand(|part| part.amount(amount))?;
        }
        if let Amount::CountersOn {
            counter: CounterPick::Chosen { of },
            ..
        } = amount
        {
            self.expect(
                of,
                &[RefKind::Value(ValueKind::CounterKind)],
                "counted counter kind",
            )?;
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
            // CR 903.4f: read only as an activation's life cost.
            Amount::CommanderIdentityColors { .. } => {
                scope("commander identity colors outside an activation's life cost")
            }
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
            // CR 113.7: an ability's uses are counted for its own source.
            Amount::AbilityUses { .. } if self.scan => self.reference(&Ref::Source).map(drop),
            // [`Counting`] says which ability can ask it.
            Amount::AbilityUses { .. } => Ok(()),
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
                        of: Past::Step { id },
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
            Amount::StatOf { object, .. }
            | Amount::CountersOn {
                on: SetExpr::One { object },
                ..
            } => {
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
                self.filter_members.push(*var);
                let result = self.amount(of);
                self.filter_members.pop();
                self.bound.pop();
                self.bound_reads.remove(var);
                result
            }
            Amount::BlockersOf { object, .. } => self
                .expect(object, &[RefKind::Object], "blocked object")
                .map(drop),
            // CR 608.2h, 903.8: only an event that names a spell supplies one
            // whose retained total this reads.
            Amount::History { query } if **query == HistoryQuery::event_command_casts() => {
                if !(self.env.event)
                    .is_some_and(|event| event.names_spell(EventObjectRole::Subject))
                {
                    return scope("command-zone casts of no event spell");
                }
                self.reference(&HistoryQuery::EVENT_SPELL).map(drop)
            }
            Amount::History { query } => {
                if let Some(reads) = &mut self.event_reads {
                    reads.stack |= query.window == HistoryWindow::EventPrefix;
                    if let HistoryPlayer::EventPlayer { role } = query.player {
                        reads.players.insert(role);
                    } else if query.player == HistoryPlayer::EventParticipant {
                        reads.players.insert(EventPlayerRole::Actor);
                    }
                }
                if let HistoryPlayer::Target { slot, member } = query.player {
                    self.single_player(&PlayerExpr::Is {
                        who: Ref::Target { slot, member },
                    })?;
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
            Amount::Sum { terms } | Amount::GreaterOf { terms } => {
                terms.iter().try_for_each(|term| self.amount(term))
            }
            Amount::Difference {
                minuend,
                subtrahend,
            } => {
                self.amount(minuend)?;
                self.amount(subtrahend)
            }
            Amount::Devotion { player, .. }
            | Amount::LifeOf { player }
            | Amount::Party { player }
            | Amount::PlayerMark { player, .. }
            | Amount::StartingLife { player } => self.player(player),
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
            // CR 105.2, 205.2a, 208.1, 608.2h: which sets show these is
            // [`Counting`]'s to say.
            Amount::Distinct { set, .. }
            | Amount::MostAlike { set, .. }
            | Amount::CountersOn { on: set, .. }
            | Amount::Total { set, .. } => self.measured_set(set),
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
    /// of these reads (core `Binder::amount`).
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

    pub(super) fn question_amount(&mut self, amount: &Amount) -> Result<(), KirError> {
        self.amount(amount)?;
        if self.scan {
            return Ok(());
        }
        self.counts(Read::Question(Members::NONE), amount)
    }

    pub(super) fn nonnegative_question_amount(&mut self, amount: &Amount) -> Result<(), KirError> {
        self.question_amount(amount)?;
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
}
