//! Counter verbs: put, give, proliferate and remove counters (CR 122,
//! 701.34).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

pub(super) struct Counters;

impl VerbDesc for Counters {
    fn operands(&self, walk: &mut Walk<'_, '_>, verb: &Verb) -> Result<(), KirError> {
        match verb {
            Verb::Mark {
                on: MarkHolder::Objects(on),
                ..
            }
            | Verb::MarkExiled { on, .. } => walk.set(on),
            Verb::GiveCounters { player, amount, .. }
            | Verb::RemovePlayerCounters { player, amount, .. } => {
                walk.player(player)?;
                walk.amount(amount)
            }
            Verb::TransferCounters {
                from,
                to,
                counter,
                amount,
            } => {
                // CR 122.5: a fixed positive amount to one recipient, or
                // each chosen recipient's share of a resolution division
                // (CR 608.2d) among the set that division bound.
                match (amount, to) {
                    (Amount::Fixed { value }, SetExpr::One { object })
                        if *value > Quantity::zero() && object != from => {}
                    (
                        Amount::Share { var },
                        SetExpr::Pool {
                            pool: Ref::BoundVar { id },
                        },
                    ) if var == id && walk.division == Some(*var) => {}
                    _ => return kind("invalid counter transfer"),
                }
                walk.expect(from, &[RefKind::Object], "counter transfer origin")?;
                walk.set(to)?;
                if let CounterSelection::Chosen { of } = counter {
                    walk.expect(
                        of,
                        &[RefKind::Value(ValueKind::CounterKind)],
                        "counter transfer choice",
                    )?;
                }
                Ok(())
            }
            Verb::RemoveCounters {
                from,
                counter,
                amount,
            } => {
                match (counter, amount) {
                    (_, Some(amount)) if *amount <= Quantity::zero() => {
                        return kind("counter removal amount must be positive");
                    }
                    (None, Some(_)) => return kind("a counted removal names its kind"),
                    _ => {}
                }
                if amount.is_some() && !matches!(from, SetExpr::One { .. }) {
                    return kind("a counted removal has one recipient");
                }
                walk.set(from)?;
                match from {
                    SetExpr::One { object } => walk
                        .expect(object, &[RefKind::Object], "counter removal target")
                        .map(|_| ()),
                    _ => Ok(()),
                }
            }
            Verb::AddExistingCounters {
                on,
                players,
                amount,
            } => {
                walk.set(on)?;
                if players.is_none() != amount.reads_held_kind() {
                    return kind("only per-kind doubling omits players");
                }
                if let Some(players) = players {
                    walk.player(players)?;
                    walk.amount(amount)?;
                }
                Ok(())
            }
            // CR 122.6, 608.2c: each clause is one part; a repeated
            // (recipients, kind) pair is one clause written twice.
            Verb::PutCounters { parts } => {
                if let Some((_, participant)) = &walk.action
                    && !matches!(parts.as_slice(), [CounterPart { on:SetExpr::One{object}, counter:CounterKind::PlusOnePlusOne, .. }] if object == participant)
                {
                    return unaudited("unrelated keyword action placement");
                }
                if walk.required_target.is_some() && parts.len() > 1 {
                    return unaudited("optional target in multipart placement");
                }
                if parts.is_empty() {
                    return kind("empty counter parts");
                }
                for (
                    index,
                    CounterPart {
                        on,
                        counter,
                        amount,
                    },
                ) in parts.iter().enumerate()
                {
                    if matches!(counter, CounterKind::Named { name } if name.is_empty()) {
                        return kind("empty counter name");
                    }
                    if parts[..index]
                        .iter()
                        .any(|earlier| earlier.on == *on && earlier.counter == *counter)
                    {
                        return kind("repeated counter part");
                    }
                    match on {
                        SetExpr::TappedFor { .. } => walk.tapped_for()?,
                        on => walk.set(on)?,
                    }
                    if let Amount::Share { var } = amount
                        && (walk.division != Some(*var)
                            || *on
                                != (SetExpr::Pool {
                                    pool: Ref::BoundVar { id: *var },
                                }))
                    {
                        return scope("divided share outside its division's placement");
                    }
                    if !matches!(amount, Amount::Share { .. }) {
                        // CR 601.2d: a pick's announced share is put only on
                        // that pick.
                        walk.divided_hit = match on {
                            SetExpr::One {
                                object: Ref::Target { slot, member: None },
                            } => Some(*slot),
                            SetExpr::Targets { slots } => super::damage::sole_slot(slots),
                            _ => None,
                        };
                        let read = walk.per_recipient(|walk| walk.amount(amount));
                        walk.divided_hit = None;
                        read?;
                    }
                }
                walk.part_reads(
                    &parts
                        .iter()
                        .filter(|part| !part.amount.reads_per_recipient())
                        .map(|part| &part.amount)
                        .collect::<Vec<_>>(),
                )
            }
            _ => foreign(verb),
        }
    }

    fn audit(
        &self,
        walk: &Walk<'_, '_>,
        verb: &Verb,
        evaluated: Option<(&'static VerbSignature, Evaluated<'_>)>,
    ) -> Result<Tiers, KirError> {
        match (verb, evaluated) {
            // CR 702.170c, 702.185a: the cards an earlier step exiled.
            (Verb::MarkExiled { on, designation }, None) => match (designation, on) {
                (
                    crate::ExileDesignation::Plotted | crate::ExileDesignation::Warped,
                    SetExpr::Past {
                        of: Past::Step { .. },
                        reached: Some(ZoneExpr::Exile),
                        ..
                    },
                ) => Ok(Tiers::EXECUTES),
                _ => unaudited("exiled card's designation"),
            },
            (
                Verb::Mark {
                    on: MarkHolder::Objects(on),
                    name,
                    change,
                },
                None,
            ) => {
                if !matches!(
                    (name.form(), change),
                    (MarkForm::Number, MarkChange::Set(2..))
                        | (MarkForm::Flag | MarkForm::Giver, MarkChange::Give)
                        | (MarkForm::Half, MarkChange::Unlock(_) | MarkChange::Lock(_))
                ) && (*name, *change) != (MarkName::Suspected, MarkChange::Take)
                {
                    return kind("a mark that doesn't change like this");
                }
                match (name, on) {
                    // CR 717.2a: a Class's own level ability.
                    (
                        MarkName::Level,
                        SetExpr::One {
                            object: Ref::Source,
                        },
                    ) if walk.env.source_zone == FunctioningZone::Battlefield
                        && walk.env.context == Context::Activated => {}
                    // CR 720.3a: a Case solves itself.
                    (
                        MarkName::Solved,
                        SetExpr::One {
                            object: Ref::Source,
                        },
                    ) if walk.env.source_zone == FunctioningZone::Battlefield => {}
                    // CR 723.3a, 709.5f, 701.60a: what it can be done to is
                    // checked at resolution.
                    (MarkName::Prepared | MarkName::Unlocked | MarkName::Suspected, _) => {}
                    (
                        MarkName::RingBearer,
                        SetExpr::Pool {
                            pool: Ref::BoundVar { id },
                        },
                    ) if walk
                        .action
                        .is_some_and(|(_, actor)| matches!(actor, Ref::Controller { .. })) =>
                    {
                        if walk.bound_kind(*id) != Some(RefKind::Pool) {
                            return unaudited("chosen permanent");
                        }
                    }
                    (
                        MarkName::Monstrous | MarkName::Renowned | MarkName::Saddled,
                        SetExpr::One {
                            object: Ref::Source,
                        },
                    ) if walk.env.source_zone == FunctioningZone::Battlefield => {}
                    (
                        MarkName::Goaded,
                        SetExpr::One {
                            object: Ref::Target { slot, .. },
                        },
                    ) if walk.creature_target(*slot)? => {}
                    (MarkName::Goaded, SetExpr::Targets { slots }) => {
                        for slot in slots {
                            if !walk.creature_target(*slot)? {
                                return unaudited("goaded set of noncreatures");
                            }
                        }
                    }
                    (
                        MarkName::Goaded,
                        SetExpr::Matching {
                            zone: ZoneExpr::Battlefield,
                            filter,
                        },
                    ) if filter.only_creatures() => {}
                    // CR 608.2c, 701.15a: "goad each creature that had
                    // counters put on it this way" reads the placement.
                    (
                        MarkName::Goaded,
                        on @ SetExpr::Past {
                            of: Past::Step { .. },
                            ..
                        },
                    ) if walk.acted_creatures(on) => {}
                    (
                        MarkName::Goaded,
                        SetExpr::Past {
                            of: Past::Step { .. },
                            ..
                        },
                    ) => {
                        return unaudited("goaded set of noncreatures");
                    }
                    // `bind_objects` proves a goaded snapshot is of creatures.
                    (MarkName::Goaded, on)
                        if walk.chosen_creatures(on) || walk.counted_permanents(on) => {}
                    _ => return unaudited("marked permanents"),
                }
                Ok(Tiers::EXECUTES)
            }
            // CR 122.6, 608.2c: the placement is as hosted as its least
            // hosted part.
            (_, Some((_, Evaluated::Counters { parts }))) => {
                let mut tiers = Tiers::HOSTING;
                for CounterPart {
                    on,
                    counter,
                    amount,
                } in parts
                {
                    if !amount.reads_per_recipient() || amount.reads_recipient() {
                        walk.counts(Read::Step, amount)?;
                    }
                    tiers = tiers.meet(walk.audit_evaluated_counters(on, counter, amount)?);
                }
                Ok(tiers)
            }
            // CR 701.34a, 701.10e: proliferate adds a fixed amount to
            // bound holders. Doubling adds each target's own balance.
            (_, Some((_, Evaluated::ExistingCounters { on, amount, .. }))) => {
                if amount.reads_held_kind() {
                    walk.audit_counter_targets(on)?;
                } else {
                    if !matches!(
                        on,
                        SetExpr::Pool {
                            pool: Ref::BoundVar { .. }
                        }
                    ) {
                        return unaudited("existing counter recipients");
                    }
                    Walk::fixed_at_least(amount, 1, "existing counter amount")?;
                }
                Ok(Tiers::EXECUTES)
            }
            (Verb::GiveCounters { player, amount, .. }, None) => {
                walk.names(player)?;
                walk.counts(Read::Step, amount)?;
                Ok(Tiers::EXECUTES)
            }
            (Verb::RemovePlayerCounters { .. }, _) => unaudited("player counter removal"),
            // CR 122.5: the recipient is an announced permanent, the
            // source, or the permanent the trigger event names (CR 603.2, 608.2c).
            (
                Verb::TransferCounters {
                    from, to, counter, ..
                },
                None,
            ) if match to {
                SetExpr::One {
                    object: Ref::Source,
                } => own(walk),
                SetExpr::One {
                    object: Ref::Target { slot, .. },
                } => walk.permanent_target(*slot)?,
                // CR 608.2d: the division's chosen permanents.
                SetExpr::Pool {
                    pool: Ref::BoundVar { id },
                } => walk.chosen_permanents(&SetExpr::Pool {
                    pool: Ref::BoundVar { id: *id },
                }),
                SetExpr::One {
                    object: Ref::EventObject { role },
                } => {
                    public_event_object(*role)
                        && walk
                            .env
                            .event
                            .is_some_and(|event| event.supplies_battlefield_object(*role))
                }
                _ => false,
            } && match from {
                Ref::Source => own(walk),
                Ref::Target { slot: other, .. } => walk.permanent_target(*other)?,
                _ => false,
            } && match counter {
                CounterSelection::Named(kind) => kind.valid(),
                CounterSelection::Chosen { of } => {
                    (walk.value_choice).is_some_and(|(var, _)| of.answer_var() == Some(var))
                }
            } =>
            {
                Ok(Tiers::EXECUTES)
            }
            (Verb::TransferCounters { .. }, _) => unaudited("counter transfer operands"),
            (
                Verb::RemoveCounters {
                    from,
                    counter,
                    amount,
                },
                None,
            ) if counter.as_ref().is_none_or(CounterKind::valid) && amount.is_none() => {
                match from {
                    // CR 122.1, 608.2h: all counters (of a kind) from the exact
                    // source, a legal target, a bound object or a battlefield set.
                    SetExpr::One {
                        object: Ref::Source,
                    } if walk.env.context != Context::Spell
                        && matches!(walk.env.source_zone, FunctioningZone::Battlefield) =>
                    {
                        Ok(Tiers::EXECUTES)
                    }
                    SetExpr::One {
                        object: Ref::Target { slot, .. },
                    } if walk.permanent_target(*slot)? => Ok(Tiers::EXECUTES),
                    SetExpr::One {
                        object: Ref::BoundVar { .. },
                    } => Ok(Tiers::EXECUTES),
                    SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        ..
                    } => Ok(Tiers::EXECUTES),
                    _ => unaudited("counter removal recipient or amount"),
                }
            }
            (
                Verb::RemoveCounters {
                    from,
                    counter: Some(counter),
                    amount: Some(amount),
                },
                None,
            ) => match from {
                SetExpr::One { object: from } => match from {
                    // CR 113.6, 113.7: the source of an activated or triggered
                    // ability that functions on the battlefield, or of one that
                    // functions in exile (CR 702.62a).
                    Ref::Source
                        if walk.env.context != Context::Spell
                            && matches!(
                                walk.env.source_zone,
                                FunctioningZone::Battlefield | FunctioningZone::Exile
                            )
                            && counter.valid()
                            && *amount > Quantity::zero() =>
                    {
                        Ok(Tiers::EXECUTES)
                    }
                    Ref::Target { slot, .. }
                        if counter.valid()
                            && *amount > Quantity::zero()
                            && walk.permanent_target(*slot)? =>
                    {
                        Ok(Tiers::EXECUTES)
                    }
                    Ref::BoundVar { .. } if counter.valid() && *amount > Quantity::zero() => {
                        Ok(Tiers::EXECUTES)
                    }
                    _ => unaudited("counter removal recipient or amount"),
                },
                _ => unaudited("counter removal recipient or amount"),
            },
            (Verb::RemoveCounters { .. }, _) => unaudited("counter removal recipient or amount"),
            _ => foreign(verb),
        }
    }

    fn capabilities(&self, verb: &Verb, out: &mut BTreeSet<Capability>) {
        match verb {
            Verb::GiveCounters { .. } | Verb::RemovePlayerCounters { .. } => {
                out.insert(Capability::PlayerCountersV1);
            }
            // CR 701.34a.
            Verb::AddExistingCounters { .. } => {
                out.insert(Capability::ProliferateV1);
            }
            Verb::PutCounters { parts } => {
                for part in parts {
                    capabilities(&part.counter, &part.amount, out);
                }
            }
            Verb::Mark { .. } | Verb::MarkExiled { .. } => {}
            Verb::TransferCounters { counter, .. } => {
                if let CounterSelection::Named(kind) = counter {
                    counter_capabilities(kind, out);
                }
            }
            Verb::RemoveCounters { counter, .. } => {
                if let Some(counter) = counter {
                    counter_capabilities(counter, out)
                }
            }
            _ => foreign(verb),
        }
    }
}

impl Walk<'_, '_> {
    /// CR 400.7d, 702.51c: only the spell itself, or its permanent's own
    /// entry, reads what was tapped to pay for that spell.
    fn tapped_for(&self) -> Result<(), KirError> {
        if self.scan {
            return Ok(());
        }
        let own = match self.env.context {
            Context::Spell => true,
            Context::Triggered => self
                .env
                .event
                .is_some_and(|event| *event == EventPattern::self_enters()),
            Context::Activated => false,
        };
        if own && !self.nested_trigger {
            Ok(())
        } else {
            scope("permanents tapped for another object's cost")
        }
    }

    /// CR 122.1, 122.6: every recipient gets the same number of counters in
    /// one placement.
    fn audit_evaluated_counters(
        &self,
        on: &SetExpr,
        counter: &CounterKind,
        amount: &Amount,
    ) -> Result<Tiers, KirError> {
        if !counter.valid() {
            return unaudited("verb");
        }
        match on {
            SetExpr::One { object } => match object {
                Ref::Source
                | Ref::AttachedTo
                | Ref::EventObject { .. }
                | Ref::BoundVar { .. }
                | Ref::Past {
                    of: Past::Cost { .. },
                    ..
                } => {}
                Ref::Target { .. } => self.audit_counter_targets(on)?,
                _ => return unaudited("counter recipient"),
            },
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } => self.reads(&ZoneExpr::Battlefield, filter)?,
            SetExpr::Pool {
                pool: Ref::BoundVar { .. },
            } => {}
            on if self.earlier_permanents(on) => {}
            SetExpr::Past {
                of: Past::Event { role },
                ..
            } => self.event_members(*role)?,
            SetExpr::TappedFor { .. } => {}
            SetExpr::Targets { .. } => self.audit_counter_targets(on)?,
            _ => return unaudited("counter recipient"),
        }
        let fixed = amount.as_fixed().is_some_and(|n| *n >= Quantity::from(1));
        if *counter == CounterKind::PlusOnePlusOne && fixed {
            if *on == SetExpr::source() {
                return Ok(Tiers::HOSTING);
            }
            if let SetExpr::One {
                object: Ref::Target { slot, .. },
            } = on
                && self.creature_target(*slot)?
            {
                return Ok(Tiers::HOSTING);
            }
        }
        Ok(Tiers::EXECUTES)
    }

    /// CR 608.2b, 608.2f: one placement on the legal permanent targets.
    fn audit_counter_targets(&self, on: &SetExpr) -> Result<(), KirError> {
        let slots = match on {
            SetExpr::One {
                object: Ref::Target { slot, .. },
            } => std::slice::from_ref(slot),
            SetExpr::Targets { slots } => slots.as_slice(),
            _ => return unaudited("counter target"),
        };
        for &slot in slots {
            self.audit_counter_target_domain(slot)?;
        }
        Ok(())
    }

    /// CR 122.1, 122.1a-b, 208.3: counters can be placed on any permanent the
    /// target domain admits. P/T and keyword counters act while their meaning applies.
    fn audit_counter_target_domain(&self, slot: u32) -> Result<(), KirError> {
        if self.permanent_target(slot)? {
            Ok(())
        } else {
            unaudited("counter target domain")
        }
    }
}

/// CR 122.1.
pub(super) fn capabilities(counter: &CounterKind, amount: &Amount, out: &mut BTreeSet<Capability>) {
    counter_capabilities(counter, out);
    if amount.is_announced_x() {
        out.insert(Capability::AnnouncedXEffectsV1);
    }
}

/// CR 122.1: placement and removal both require support for the counter kind.
pub(crate) fn counter_capabilities(counter: &CounterKind, out: &mut BTreeSet<Capability>) {
    match counter {
        CounterKind::PlusOnePlusOne => {
            out.insert(Capability::PlusOneCountersV1);
        }
        // CR 122.1a: applied, placed and counted as a -1/-1 counter is.
        CounterKind::MinusOneMinusOne | CounterKind::PowerToughness { .. } => {
            out.insert(Capability::MinusOneCountersV1);
        }
        CounterKind::Keyword { keyword } => {
            out.insert(Capability::KeywordCountersV1);
            out.extend(keyword.facts().capability);
        }
        CounterKind::Loyalty => {
            out.insert(Capability::PlaneswalkerV1);
        }
        CounterKind::Stun => {
            out.insert(Capability::StunCountersV1);
        }
        CounterKind::Lore => {
            out.insert(Capability::SagaV1);
        }
        CounterKind::Level => {
            out.insert(Capability::LevelCountersV1);
        }
        CounterKind::Time => {
            out.insert(Capability::TimeCountersV1);
        }
        CounterKind::Shield => {
            out.insert(Capability::ShieldCountersV1);
        }
        CounterKind::Finality => {
            out.insert(Capability::FinalityCountersV1);
        }
        CounterKind::Named { .. } => {
            out.insert(Capability::NamedCountersV1);
        }
    }
}

/// Whether the source is a permanent its own ability can name.
fn own(walk: &Walk<'_, '_>) -> bool {
    walk.env.context != Context::Spell && walk.env.source_zone == FunctioningZone::Battlefield
}
