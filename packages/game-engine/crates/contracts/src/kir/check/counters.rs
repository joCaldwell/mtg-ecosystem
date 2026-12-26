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
                if let CounterPick::Chosen { of } = counter {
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
                    (CounterPick::Any, _) => return kind("a total across kinds is divided"),
                    (_, Some(Amount::Fixed { value })) if *value <= Quantity::zero() => {
                        return kind("counter removal amount must be positive");
                    }
                    (CounterPick::Each, Some(Amount::Share { var }))
                        if walk.division == Some(*var) => {}
                    (_, Some(Amount::Share { .. })) => {
                        return scope("divided share outside its division's removal");
                    }
                    (_, Some(amount)) => walk.amount(amount)?,
                    (_, None) => {}
                }
                if let CounterPick::Chosen { of } = counter {
                    walk.expect(
                        of,
                        &[RefKind::Value(ValueKind::CounterKind)],
                        "counter removal choice",
                    )?;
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
                number,
                proliferate,
            } => {
                if on.is_none() && players.is_none() {
                    return kind("counters on nothing");
                }
                if *proliferate && !matches!(number, OfEachKind::Fixed { .. }) {
                    return kind("proliferating adds one of each kind");
                }
                if let Some(on) = on {
                    walk.set(on)?;
                }
                match (on, players) {
                    // CR 608.2b: "target permanent or player" is either.
                    (
                        Some(SetExpr::One { object }),
                        Some(PlayerExpr::Is {
                            who: who @ Ref::Target { .. },
                        }),
                    ) if who == object => walk
                        .expect(who, &[RefKind::Entity], "permanent or player")
                        .map(drop)?,
                    (_, Some(players)) => walk.player(players)?,
                    _ => {}
                }
                if let OfEachKind::HeldBy { object } = number {
                    walk.expect(object, &[RefKind::Object], "whose counters")?;
                }
                Ok(())
            }
            // CR 122.6, 608.2c: each clause is one part; a repeated
            // (recipients, kind) pair is one clause written twice.
            Verb::PutCounters { parts } => {
                if let Some((_, participant)) = &walk.action
                    && !matches!(parts.as_slice(), [CounterPart { on:SetExpr::One{object}, counter:CounterPick::Named(CounterKind::PlusOnePlusOne), .. }] if object == participant)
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
                    match counter {
                        CounterPick::Named(CounterKind::Named { name }) if name.is_empty() => {
                            return kind("empty counter name");
                        }
                        CounterPick::Named(_) => {}
                        CounterPick::Chosen { of } => {
                            walk.expect(of, &[RefKind::Value(ValueKind::CounterKind)], "counter")
                                .map(drop)?;
                        }
                        CounterPick::Any | CounterPick::Each => {
                            return kind("a part places one kind");
                        }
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
                    (MarkName::Goaded, on) => {
                        walk.recipients(on, Recipient::Goad)?;
                    }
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
                        walk.counts(Read::QUANTITY, amount)?;
                    }
                    tiers = tiers.meet(walk.audit_evaluated_counters(on, counter, amount)?);
                }
                Ok(tiers)
            }
            // CR 701.10e, 701.34a: of a fixed number or their own, each
            // holder gets it by itself.
            (
                _,
                Some((
                    _,
                    Evaluated::ExistingCounters {
                        on,
                        players,
                        number,
                        ..
                    },
                )),
            ) => {
                match number {
                    OfEachKind::Fixed { count } if !count.is_positive() => {
                        return kind("existing counter number");
                    }
                    // CR 122.8, 608.2h: the counters on an object as it last was.
                    OfEachKind::HeldBy {
                        object: Ref::Source | Ref::EventObject { .. },
                    } if players.is_none() => {}
                    OfEachKind::HeldBy { .. } => return unaudited("whose counters"),
                    _ => {}
                }
                let either = players.is_some();
                match on {
                    None => {}
                    // The checked target is a permanent or a player.
                    Some(SetExpr::One {
                        object: Ref::Target { .. },
                    }) if either => {}
                    Some(on) => walk.audit_counter_holder(on)?,
                }
                if let Some(players) = players {
                    walk.names(players)?;
                }
                Ok(Tiers::EXECUTES)
            }
            (Verb::GiveCounters { player, amount, .. }, None) => {
                walk.names(player)?;
                walk.counts(Read::QUANTITY, amount)?;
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
                CounterPick::Named(kind) => kind.valid(),
                CounterPick::Chosen { of } => {
                    (walk.value_choice).is_some_and(|(var, _)| of.answer_var() == Some(var))
                }
                CounterPick::Any | CounterPick::Each => false,
            } =>
            {
                Ok(Tiers::EXECUTES)
            }
            (Verb::TransferCounters { .. }, _) => unaudited("counter transfer operands"),
            // CR 122.1, 609.3: from wherever counters can be put.
            (
                Verb::RemoveCounters {
                    from,
                    counter,
                    amount,
                },
                None,
            ) => {
                if !counter.valid() {
                    return unaudited("counter kind");
                }
                // CR 113.6, 113.7, 702.62a: the source where its ability
                // functions, which can be exile.
                let own = *from == SetExpr::source()
                    && walk.env.context != Context::Spell
                    && matches!(
                        walk.env.source_zone,
                        FunctioningZone::Battlefield | FunctioningZone::Exile
                    );
                if !own {
                    walk.audit_counter_holder(from)?;
                }
                match amount {
                    None | Some(Amount::Share { .. }) => {}
                    Some(amount) => walk.counts(Read::QUANTITY, amount)?,
                }
                Ok(Tiers::EXECUTES)
            }
            _ => foreign(verb),
        }
    }

    fn capabilities(&self, verb: &Verb, out: &mut BTreeSet<Capability>) {
        match verb {
            Verb::GiveCounters { .. } | Verb::RemovePlayerCounters { .. } => {
                out.insert(Capability::PlayerCountersV1);
            }
            // CR 701.34a.
            Verb::AddExistingCounters { players, .. } => {
                out.insert(Capability::ProliferateV1);
                if players.is_some() {
                    out.insert(Capability::PlayerCountersV1);
                }
            }
            Verb::PutCounters { parts } => {
                for part in parts {
                    if let Some(counter) = part.counter.named() {
                        counter_capabilities(counter, out);
                    }
                    if part.amount.is_announced_x() {
                        out.insert(Capability::AnnouncedXEffectsV1);
                    }
                }
            }
            Verb::Mark { .. } | Verb::MarkExiled { .. } => {}
            Verb::TransferCounters { counter, .. } => {
                if let CounterPick::Named(kind) = counter {
                    counter_capabilities(kind, out);
                }
            }
            Verb::RemoveCounters { counter, .. } => {
                if let Some(counter) = counter.named() {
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
        counter: &CounterPick,
        amount: &Amount,
    ) -> Result<Tiers, KirError> {
        if !counter.valid() {
            return unaudited("verb");
        }
        self.audit_counter_holder(on)?;
        let fixed = amount.as_fixed().is_some_and(|n| *n >= Quantity::from(1));
        if counter.named() == Some(&CounterKind::PlusOnePlusOne) && fixed {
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

    /// CR 122.1: what counters can be put on or removed from.
    fn audit_counter_holder(&self, on: &SetExpr) -> Result<(), KirError> {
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
        Ok(())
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
            // CR 122.1, 702.62b: every alternative must support
            // counters, including a suspended card still in exile.
            if !self
                .target(slot)?
                .object_zones()
                .is_some_and(|zones| !zones.graveyard)
            {
                return unaudited("counter holder domain");
            }
        }
        Ok(())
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
