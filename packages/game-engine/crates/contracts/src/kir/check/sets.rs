//! Object-set operand scoping and auditing for KIR nodes.
use super::numbers::Counting;
use super::*;

pub(super) fn count_parts(parts: &[SetExpr]) -> Result<(), KirError> {
    if !parts
        .iter()
        .all(|part| matches!(part, SetExpr::Matching { filter, .. } if !filter.needs_controller_binding()))
    {
        return unaudited("potentially overlapping count");
    }
    super::union::union_shape(parts)
}

impl Counting<'_, '_, '_> {
    /// CR 608.2h, 109.5: how many things a set has.
    pub(super) fn size(&self, set: &SetExpr) -> Result<(), KirError> {
        let walk = self.walk;
        if let SetExpr::Union { parts } = set {
            // The count reader adds parts. Prove they occupy disjoint zones.
            count_parts(parts)?;
            return parts.iter().try_for_each(|set| self.size(set));
        }
        match (self.read, set) {
            (
                Read::Step(_) | Read::Question(_),
                SetExpr::Past {
                    of: Past::Step { .. } | Past::Cost { .. },
                    ..
                },
            ) => Ok(()),
            // CR 608.2d: whether a single pick was made. Never test
            // the identity of a private card or filter an unseen hand.
            (
                Read::Question(_),
                SetExpr::Past {
                    of: Past::Shown { var },
                    reached: None,
                    filter,
                },
            ) if walk.single_vars.contains(var)
                && walk.inspected_zone(*var).is_some_and(|zone| zone.hand)
                && filter.is_empty() =>
            {
                Ok(())
            }
            // CR 701.20a: every player sees them.
            (
                Read::Step(_) | Read::Price,
                SetExpr::Past {
                    of: Past::Shown { var },
                    ..
                },
            ) if walk.shown_vars.contains(var) => Ok(()),
            // CR 401.3, 402.3: a hand's or library's size is public, its
            // cards are not.
            (
                Read::Step(_) | Read::Question(_),
                SetExpr::Matching {
                    zone: ZoneExpr::Hand { of } | ZoneExpr::Library { of },
                    filter,
                },
            ) if filter.is_empty() && (self.member(of) || of.names_one()) => self.one(of),
            (
                Read::Step(_) | Read::Question(_),
                SetExpr::Matching {
                    zone: ZoneExpr::Graveyard { of },
                    filter,
                },
            ) if self.member(of) || of.names_one() => {
                self.one(of)?;
                walk.reads(&ZoneExpr::Graveyards, filter)
            }
            (Read::Question(_), set) => walk.audit_control_set(set),
            (Read::Step(_), set) if walk.audit_control_set(set).is_ok() => Ok(()),
            (Read::Price | Read::Copies, set) if !matches!(set, SetExpr::Matching { .. }) => {
                self.closed()
            }
            (Read::Step(_) | Read::Price | Read::Copies, set) => walk.count_members(set),
        }
    }
}

/// Which guarantees a simultaneous action requires, after scope checking.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Recipient {
    Status,
    Destroy { no_regeneration: bool },
    Pump { fixed: bool },
    Change,
    Grant { quoted: bool },
    Attachment,
    Goad,
}

impl Walk<'_, '_> {
    /// CR 400.7, 608.2b,f, 611.2c: each part must supply live objects
    /// to the same action. A union can rely only on their common guarantees.
    pub(super) fn recipients(&self, what: &SetExpr, need: Recipient) -> Result<Tiers, KirError> {
        use Recipient::*;
        let executes = Ok(Tiers::EXECUTES);
        let capture = matches!(need, Pump { .. } | Change | Grant { .. });
        match what {
            SetExpr::Union { parts }
                if !matches!(need, Attachment | Goad | Change | Grant { quoted: true }) =>
            {
                for part in parts {
                    if capture
                        && !matches!(
                            part,
                            SetExpr::One { .. }
                                | SetExpr::Targets { .. }
                                | SetExpr::Matching {
                                    zone: ZoneExpr::Battlefield,
                                    ..
                                }
                        )
                    {
                        return unaudited("capture requires battlefield parts");
                    }
                    self.recipients(part, need)?;
                }
                executes
            }
            SetExpr::Without { from, less } if matches!(need, Status | Destroy { .. }) => {
                self.recipients(from, need)?;
                for part in less {
                    self.recipients(part, need)?;
                }
                executes
            }
            SetExpr::One { object } if need == Attachment => {
                self.attachment_end(object)?;
                executes
            }
            SetExpr::One {
                object: Ref::Source,
            } if need != Goad
                && (need == Status || self.env.source_zone == FunctioningZone::Battlefield) =>
            {
                Ok(if need == (Pump { fixed: true }) {
                    Tiers::ALL
                } else {
                    Tiers::EXECUTES
                })
            }
            SetExpr::One {
                object: Ref::AttachedTo,
            } if need != Goad => executes,
            SetExpr::One {
                object: Ref::EventObject { role },
            } if need != Goad => {
                // CR 702.122b: only the permanent whose ability was paid for.
                let paid_for = *role == EventObjectRole::Other
                    && (self.env.event)
                        .is_some_and(|event| event.all(|one| one.act == EventAct::BecomesTapped));
                if need == (Grant { quoted: true }) && !paid_for {
                    return unaudited("granted ability source");
                }
                if capture && need != Change {
                    return self.audit_continuous_event_object(*role);
                }
                if !self.scan
                    && !self
                        .env
                        .event
                        .is_some_and(|e| e.supplies_battlefield_object(*role))
                {
                    return unaudited("event recipient zone");
                }
                executes
            }
            SetExpr::One {
                object: Ref::Target { slot, .. },
            } => {
                if !self.permanent_target(*slot)? || need == Goad && !self.creature_target(*slot)? {
                    return unaudited("recipient target domain");
                }
                match need {
                    Pump { fixed: true } => Ok(Tiers::ALL),
                    Destroy {
                        no_regeneration: false,
                    } if self.unqualified_creature_target(*slot)? => Ok(Tiers::HOSTING),
                    _ => executes,
                }
            }
            SetExpr::Targets { slots } if need != Attachment => {
                for slot in slots {
                    self.recipients(&SetExpr::target(*slot), need)?;
                }
                executes
            }
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } => {
                if (need == Goad && !filter.only_creatures())
                    || (need == Attachment && !filter.only_attachments())
                {
                    return unaudited("recipient type");
                }
                self.reads(&ZoneExpr::Battlefield, filter)?;
                if need
                    == (Destroy {
                        no_regeneration: false,
                    })
                    && *filter == Pred::creatures()
                {
                    return Ok(Tiers::HOSTING);
                }
                executes
            }
            SetExpr::Past {
                of: Past::Event { role },
                ..
            } if matches!(need, Grant { .. }) && *role != EventObjectRole::ZoneChangeSuccessor
                || matches!(need, Pump { .. }) && *role == EventObjectRole::Subject =>
            {
                self.event_members(*role)?;
                executes
            }
            SetExpr::Past {
                of: Past::Step { .. },
                reached: Some(ZoneExpr::Stack | ZoneExpr::Exile),
                ..
            } if matches!(need, Grant { .. }) => executes,
            SetExpr::Past {
                of: Past::Step { .. },
                ..
            } if need == Goad && self.acted_creatures(what) => executes,
            SetExpr::One {
                object: Ref::BoundVar { id },
            } if need == Change
                && self
                    .permanent_choices
                    .iter()
                    .any(|(var, _, single)| var == id && *single) =>
            {
                executes
            }
            _ if need == Goad && (self.chosen_creatures(what) || self.counted_permanents(what)) => {
                executes
            }
            _ if need == Status && self.counted_permanents(what) => executes,
            _ if matches!(need, Status | Destroy { .. } | Change | Attachment)
                && self.chosen_permanents(what) =>
            {
                executes
            }
            _ if !matches!(need, Goad | Status) && self.earlier_permanents(what) => executes,
            _ if need
                == (Destroy {
                    no_regeneration: false,
                })
                && self.takes(what) =>
            {
                executes
            }
            _ => unaudited("recipient without a live route"),
        }
    }

    /// CR 400.7j, 608.2c: only this direct operand may read a search
    /// successor. Recursion into other sets and amounts uses the ordinary
    /// reference walk. Creation grants must capture the whole fresh batch.
    pub(super) fn battlefield_recipient(&mut self, what: &SetExpr) -> Result<(), KirError> {
        let SetExpr::Past {
            of: Past::Step { id },
            reached: Some(ZoneExpr::Battlefield),
            filter,
        } = what
        else {
            return self.set(what);
        };
        if self.scan {
            return self.set(what);
        }
        self.kept_projection(*id, StepRole::Objects)?;
        if !filter.is_empty() || !self.earlier_permanents(what) {
            return unaudited("live battlefield recipient");
        }
        Ok(())
    }

    /// A set whose members are counted or tested, not acted on: an earlier
    /// action's objects are then read as it happened (CR 608.2i).
    pub(super) fn tested_set(&mut self, set: &SetExpr) -> Result<(), KirError> {
        match set {
            SetExpr::Past {
                of: of @ (Past::Step { .. } | Past::Cost { .. }),
                reached,
                filter,
            } => self.counted_past(*of, reached.as_ref(), filter),
            set => self.set(set),
        }
    }

    /// CR 608.2h: [`Self::tested_set`], for a value read of each member.
    pub(super) fn measured_set(&mut self, set: &SetExpr) -> Result<(), KirError> {
        if !self.scan
            && let Some(id) = set.kept_id()
            && !self.producer(id).is_some_and(StepProducer::shows_objects)
        {
            return unaudited("result without public card characteristics");
        }
        self.tested_set(set)
    }

    pub(super) fn set(&mut self, set: &SetExpr) -> Result<(), KirError> {
        if let Some(target) = self.required_target {
            // CR 608.2b: a zone owner or positive ownership/control
            // conjunct is necessary for every member of this set. A
            // negation or one arm of a union cannot prove that.
            let names = |player: &PlayerExpr| matches!(player, PlayerExpr::Is { who } if *who == target.reference());
            let partial = match set {
                SetExpr::Union { .. } => true,
                SetExpr::Targets { slots } => slots.len() > 1,
                SetExpr::Matching { zone, filter } => {
                    !matches!(zone, ZoneExpr::Graveyard { of } | ZoneExpr::Hand { of } | ZoneExpr::Library { of } if names(of))
                        && !filter.0.iter().any(|atom| matches!(atom,
                            Atom::ControlledBy { player } | Atom::OwnedBy { player } if names(player)))
                }
                _ => false,
            };
            if partial {
                self.partial_operand(|part| part.set(set))?;
            }
        }
        match set {
            // An event's members are read whole.
            SetExpr::Past {
                of: Past::Event { .. },
                filter,
                reached,
            } if !filter.0.is_empty() || reached.is_some() => {
                unaudited("event members by description")
            }
            SetExpr::Past {
                of: Past::Event { role },
                ..
            } if !self.scan => self.event_members(*role),
            SetExpr::Past {
                of: Past::Event { role },
                ..
            } => {
                if let Some(reads) = &mut self.absent_reads {
                    reads.insert(AbsentRead::EventMembers(*role));
                }
                if let Some(found) = &mut self.event_subject {
                    *found = true;
                }
                if let Some(reads) = &mut self.event_reads {
                    reads.members.insert(*role);
                }
                Ok(())
            }
            // CR 603.7c: a created trigger reads what it took as it is.
            set if self.takes(set) => Ok(()),
            // CR 607.2a: only an ability of the linked object reads its
            // exiled cards; a delayed or reflexive ability it creates later
            // is not one of the pair.
            SetExpr::Past {
                of: Past::Linked { .. },
                ..
            } if self.nested_trigger => {
                scope("linked exile read inside a delayed or reflexive ability")
            }
            SetExpr::Past {
                of: Past::Linked { link: 0 },
                filter,
                ..
            } if self.scan
                || matches!(self.env.context, Context::Activated | Context::Triggered) =>
            {
                self.pred(filter)?;
                if !self.scan {
                    self.reads_cards(filter)?;
                }
                self.reads_links = true;
                self.linked_cards = true;
                Ok(())
            }
            SetExpr::Past {
                of: Past::Linked { .. },
                ..
            } => scope("linked exile read outside an ability of its object"),
            // CR 702.51c: read only by its two own operands
            // ([`Walk::tapped_for`], [`Walk::one_at_a_time`]).
            SetExpr::TappedFor { .. } if self.scan => self.reference(&Ref::Source).map(drop),
            SetExpr::TappedFor { .. } => unaudited("permanents tapped for a cost"),
            // CR 609.7a: only a player's choice reads it.
            SetExpr::DamageSources { filter } if self.scan => self.pred(filter),
            SetExpr::DamageSources { .. } => unaudited("sources of damage"),
            SetExpr::One { object } => self
                .expect(
                    object,
                    &[RefKind::Object, RefKind::StackObject, RefKind::Entity],
                    "object",
                )
                .map(drop),
            SetExpr::Matching { zone, filter } => {
                self.zone(zone)?;
                self.pred(filter)
            }
            SetExpr::Pool { pool } => self.expect(pool, &[RefKind::Pool], "pool").map(drop),
            // CR 115.3: every pick of distinct announced groups.
            SetExpr::Targets { slots } => {
                if slots.is_empty() || slots.windows(2).any(|w| w[0] >= w[1]) {
                    return unaudited("target set slots");
                }
                slots
                    .iter()
                    .try_for_each(|slot| self.target_group(*slot, &[RefKind::Object], "object"))
            }
            // CR 608.2c, 700.1: one canonical set per printed "A and B". Only
            // the set verbs' audits admit a union.
            SetExpr::Union { parts } => {
                union_shape(parts)?;
                parts.iter().try_for_each(|part| self.set(part))
            }
            // CR 400.7j: the cards what the cost took became.
            SetExpr::Past {
                of: of @ Past::Cost { term },
                reached: None,
                filter,
            } if self.scan
                || self.env.context != Context::Triggered && self.env.paid.finds(*term) =>
            {
                self.past_reads.insert(*of);
                self.pred(filter)
            }
            SetExpr::Past {
                of,
                reached,
                filter,
            } => {
                let id = match of {
                    Past::Step { id } => id,
                    Past::Shown { var } if reached.is_none() => {
                        self.expect(
                            &Ref::BoundVar { id: *var },
                            &[RefKind::Inspected],
                            "shown cards",
                        )?;
                        self.pred(filter)?;
                        if self.scan {
                            return Ok(());
                        }
                        return self.reads_cards(filter);
                    }
                    _ => return unaudited("a set of nothing an earlier step left"),
                };
                self.pred(filter)?;
                self.expect(
                    &Ref::kept(*id, StepRole::Objects),
                    &[RefKind::Pool],
                    "result",
                )?;
                if self.scan {
                    return Ok(());
                }
                let producer = self.kept_projection(*id, StepRole::Objects)?;
                // CR 400.7j, 701.17c: where they went tells what kind of
                // object the filter reads.
                let cards = producer.left_cards();
                let told_apart = filter.is_empty() || reached.is_some() || cards || producer.stay();
                if !told_apart || !producer.finds(reached.as_ref()) {
                    return unaudited("live result destination");
                }
                if cards {
                    return self.reads_cards(filter);
                }
                Ok(())
            }
            // CR 607.2a: the cards exiled with the source but for the ones
            // this ability exiled.
            SetExpr::Without { from, less }
                if from.reads_links()
                    && less.iter().all(|set| {
                        matches!(
                            set,
                            SetExpr::Past {
                                of: Past::Step { .. },
                                reached: Some(ZoneExpr::Exile),
                                ..
                            }
                        )
                    }) =>
            {
                self.set(from)?;
                less.iter().try_for_each(|set| self.set(set))
            }
            // CR 608.2c: the shown cards but the pick among them.
            SetExpr::Without { from, less } => {
                if from.shown_cards().is_none()
                    || !matches!(less.as_slice(), [less] if less.shown_cards().is_some())
                {
                    return unaudited("the rest of a set");
                }
                self.set(from)?;
                less.iter().try_for_each(|set| self.set(set))
            }
        }
    }

    /// CR 608.2c, 608.2h: the objects of an earlier action as it happened,
    /// for a reader that counts or tests them.
    fn counted_past(
        &mut self,
        of: Past,
        reached: Option<&ZoneExpr>,
        filter: &Pred,
    ) -> Result<(), KirError> {
        if let Past::Cost { term } = of {
            self.past_reads.insert(of);
            // CR 601.2h, 608.2h: what the cost took, as it last was.
            return if self.scan || self.env.paid.took(term).is_some() && reached.is_none() {
                self.pred(filter)
            } else {
                scope("invocation cost records no group")
            };
        }
        let Past::Step { id } = of else {
            return unaudited("a count of nothing an earlier step left");
        };
        let member = std::mem::take(&mut self.member_steps);
        // A direct sequence member reads the shared result.
        // A sequence inside a player group has per-player steps.
        let group = self.player_group;
        if member {
            self.player_group = None;
        }
        let read = self.expect(
            &Ref::kept(id, StepRole::Objects),
            &[RefKind::Pool],
            "result",
        );
        self.member_steps = member;
        self.player_group = group;
        read?;
        let producer = self.producer(id);
        let verb = producer.and_then(StepProducer::verb);
        let to = producer.and_then(|producer| producer.reaches().cloned());
        let left = producer.is_some_and(StepProducer::left_battlefield);
        let stay = producer.is_some_and(StepProducer::stay);
        // How many there were needs no characteristic.
        let to_hand = matches!(reached, Some(ZoneExpr::Hand { .. }));
        let counted = to_hand || reached == Some(&ZoneExpr::Battlefield) && filter.is_empty();
        if !self.scan
            && !counted
            && (reached.is_some() || !filter.is_empty())
            && !producer.is_some_and(StepProducer::shows_objects)
        {
            return unaudited("result without public card characteristics");
        }
        match reached {
            None => {}
            Some(ZoneExpr::Graveyard { of }) => {
                self.player(of)?;
                if !self.scan && !of.is_you() && self.player_target(of)?.is_none() {
                    return unaudited("result destination owner");
                }
            }
            Some(ZoneExpr::Graveyards)
                if self.scan
                    || matches!(
                        verb,
                        Some(
                            EvaluatedVerb::Destroy
                                | EvaluatedVerb::Mill
                                | EvaluatedVerb::Move
                                | EvaluatedVerb::Sacrifice
                                | EvaluatedVerb::Discard
                        )
                    ) => {}
            // CR 608.2h: the members a face-up exile put into exile, only
            // after a step that reaches exile, as an acting read asks. A
            // member a replacement put elsewhere is not one (CR 614.6).
            Some(ZoneExpr::Exile) if self.scan || to == Some(ZoneExpr::Exile) => {}
            // CR 400.7: how many of a step's objects entered.
            Some(ZoneExpr::Battlefield)
                if self.scan || counted && to == Some(ZoneExpr::Battlefield) => {}
            // CR 400.2: everyone saw how many objects went to a hand.
            Some(ZoneExpr::Hand { of })
                if self.scan
                    || of.is_you()
                        && verb == Some(EvaluatedVerb::Move)
                        && filter.0.iter().all(|atom| *atom == Atom::isnt(Atom::Token)) =>
            {
                self.player(of)?;
            }
            Some(_) => return unaudited("result destination"),
        }
        // CR 111.1, 608.2h: a destroyed, sacrificed or exiled
        // permanent keeps its last-known controller and whether it
        // is a token, which the filter may test; a discarded card's
        // controller is its owner, who discarded it (CR 108.4a).
        // A scan, which knows no producers, admits both.
        let permanents = self.scan
            || stay
            || matches!(
                verb,
                Some(EvaluatedVerb::Destroy | EvaluatedVerb::Sacrifice)
            )
            || verb == Some(EvaluatedVerb::Move) && (to == Some(ZoneExpr::Exile) || left);
        let controlled = permanents || verb == Some(EvaluatedVerb::Discard);
        let mut printed = vec![];
        for atom in &filter.0 {
            match atom {
                Atom::ControlledBy { player } if controlled && player.names_one() => {
                    self.player(player)?;
                }
                // CR 108.3: a card's owner never changes.
                Atom::OwnedBy { player } if player.names_one() => self.player(player)?,
                atom if *atom.stripped() == Atom::Token && (permanents || to_hand) => {}
                atom => {
                    if let Atom::Chosen { what, of, .. } = atom {
                        self.expect(of, &[RefKind::Value(*what)], "chosen value")?;
                    }
                    printed.push(atom.clone());
                }
            }
        }
        self.reads_cards(&Pred(printed))
    }

    pub(super) fn event_members(&self, role: EventObjectRole) -> Result<(), KirError> {
        if self
            .env
            .event
            .is_some_and(|event| event.supplies_members(role))
        {
            Ok(())
        } else {
            scope("event has no grouped members in this role")
        }
    }

    pub(super) fn control_set(&mut self, set: &SetExpr) -> Result<(), KirError> {
        self.set(set)?;
        self.audit_control_set(set)
    }

    pub(super) fn audit_control_set(&self, set: &SetExpr) -> Result<(), KirError> {
        if self.scan {
            return Ok(());
        }
        match set {
            SetExpr::Matching {
                zone: ZoneExpr::Graveyard { of },
                ..
            } if of.is_you() => self.count_members(set),
            // CR 608.2b: the core resolves an announced player's or the
            // event player's permanents before the ordinary predicate.
            // Its computed comparisons are measured before the set is read
            // (core `measured_filter`, CR 608.2h).
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } => self.reads(&ZoneExpr::Battlefield, filter),
            SetExpr::Matching {
                zone: zone @ ZoneExpr::Graveyards,
                filter,
            } => self.reads(zone, filter),
            SetExpr::One {
                object: Ref::Source | Ref::BoundVar { .. },
            }
            | SetExpr::Pool {
                pool: Ref::BoundVar { .. },
            } => Ok(()),
            set if self.takes(set) => Ok(()),
            SetExpr::Past {
                of: Past::Shown { .. } | Past::Linked { .. },
                ..
            }
            | SetExpr::Without { .. } => Ok(()),
            SetExpr::One {
                object: Ref::Target { slot, .. },
            } if matches!(
                self.target(*slot)?.route(),
                Some(TargetRoute::Object | TargetRoute::Player)
            ) =>
            {
                Ok(())
            }
            // CR 608.2b, 608.2d: the legal targets among cards in graveyards,
            // which a choice may take from as the instruction resolves.
            SetExpr::Targets { slots }
                if slots.iter().all(|slot| {
                    (self.target(*slot)).is_ok_and(|target| target.graveyard().is_some())
                }) =>
            {
                Ok(())
            }
            _ => unaudited("control object set"),
        }
    }

    pub(super) fn count_members(&self, set: &SetExpr) -> Result<(), KirError> {
        match set {
            SetExpr::Union { parts } => {
                count_parts(parts)?;
                parts.iter().try_for_each(|set| self.count_members(set))
            }
            SetExpr::Pool {
                pool: Ref::BoundVar { id },
            } if self.counted_pool == Some(*id) => Ok(()),
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } => self.reads(&ZoneExpr::Battlefield, filter),
            SetExpr::Matching {
                zone: zone @ (ZoneExpr::Graveyards | ZoneExpr::Exile),
                filter,
            } => self.reads(zone, filter),
            SetExpr::Matching {
                zone: ZoneExpr::Graveyard { of },
                filter,
            } if of.is_you() => self.reads(&ZoneExpr::Graveyards, filter),
            SetExpr::Matching {
                zone: ZoneExpr::Hand { of },
                filter,
            } if of.is_you() && filter.0.is_empty() => Ok(()),
            _ => unaudited("count set"),
        }
    }
}
