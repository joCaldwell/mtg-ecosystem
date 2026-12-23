//! Object-set operand scoping and auditing for KIR nodes.
use super::*;

impl Walk<'_, '_> {
    /// CR 400.7j, 608.2c: only this direct operand may read a search
    /// successor. Recursion into other sets and amounts uses the ordinary
    /// reference walk. Creation grants must capture the whole fresh batch.
    pub(super) fn battlefield_recipient(&mut self, what: &SetExpr) -> Result<(), KirError> {
        let SetExpr::Past {
            of: Past::Kept { id },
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
                of,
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
        if matches!(set, SetExpr::Union { .. } | SetExpr::Matching { .. })
            || matches!(set, SetExpr::Targets { slots } if slots.len() > 1)
        {
            self.partial_operand(|part| part.set(set))?;
        }
        match set {
            SetExpr::EventMembers { role } if !self.scan => self.event_members(*role),
            SetExpr::EventMembers { role } => {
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
            SetExpr::LinkedExile { .. } if self.nested_trigger => {
                scope("linked exile read inside a delayed or reflexive ability")
            }
            SetExpr::LinkedExile { filter }
                if self.scan
                    || matches!(self.env.context, Context::Activated | Context::Triggered) =>
            {
                for atom in &filter.0 {
                    match atom {
                        Atom::OwnedBy { player } if player.is_you() => self.player(player)?,
                        atom if self.scan => self.pred(&Pred(vec![atom.clone()]))?,
                        atom => Self::library_card_atom(atom, false)?,
                    }
                }
                self.reads_links = true;
                self.linked_cards = true;
                Ok(())
            }
            SetExpr::LinkedExile { .. } => {
                scope("linked exile read outside an ability of its object")
            }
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
                for atom in &filter.0 {
                    if let Atom::AttachedTo { host } = atom {
                        if *zone != ZoneExpr::Battlefield {
                            return unaudited("attachment host outside the battlefield");
                        }
                        self.expect(host, &[RefKind::Object], "attachment host")?;
                    }
                }
                self.pred(&without_attachment_host(filter))
            }
            SetExpr::Pool { pool } => self.expect(pool, &[RefKind::Pool], "pool").map(drop),
            // CR 115.3: distinct announced slots. The program may bind one
            // slot to a variable number of members.
            SetExpr::Targets { slots } => {
                if slots.is_empty() || slots.windows(2).any(|w| w[0] >= w[1]) {
                    return unaudited("target set slots");
                }
                slots.iter().try_for_each(|slot| {
                    self.expect(&Ref::Target { slot: *slot }, &[RefKind::Object], "object")
                        .map(drop)
                })
            }
            // CR 608.2c, 700.1: one canonical set per printed "A and B". Only
            // the set verbs' audits admit a union.
            SetExpr::Union { parts } => {
                union_shape(parts)?;
                parts.iter().try_for_each(|part| self.set(part))
            }
            SetExpr::Past {
                of,
                reached,
                filter,
            } => {
                let Past::Kept { id } = of else {
                    return unaudited("a cost's objects as a set");
                };
                self.pred(filter)?;
                if !self.exiled_from_hand(*id, reached.as_ref()) {
                    self.expect(
                        &Ref::kept(*id, StepRole::Objects),
                        &[RefKind::Pool],
                        "result",
                    )?;
                }
                if self.scan {
                    return Ok(());
                }
                let producer = self.kept_projection(*id, StepRole::Objects)?;
                // CR 400.7j, 701.17c: where they went tells what kind of
                // object the filter reads.
                let cards = producer.left_cards();
                let told_apart = filter.is_empty() || reached.is_some() || cards;
                if !told_apart || !producer.finds(reached.as_ref()) {
                    return unaudited("live result destination");
                }
                if cards {
                    return Self::library_card_filter(filter);
                }
                Ok(())
            }
            SetExpr::Revealed {
                var,
                filter,
                except,
            } => {
                self.expect(
                    &Ref::BoundVar { id: *var },
                    &[RefKind::Inspected],
                    "revealed pool",
                )?;
                if let Some(id) = except {
                    self.expect(
                        &Ref::BoundVar { id: *id },
                        &[RefKind::Inspected],
                        "excluded pool",
                    )?;
                }
                // CR 607.2d: the linked answer reads as one subtype atom (or
                // none) before the core reads the hidden card.
                self.reads_links |= filter.reads_source_type();
                // CR 107.3a, 107.3c: a comparison reads the announced X.
                for bound in filter.computed_bounds() {
                    self.amount(bound)?;
                }
                if self.scan {
                    return Ok(());
                }
                let printed = if self.env.linked_type {
                    &filter.with_source_choice(None)
                } else {
                    filter
                };
                printed
                    .0
                    .iter()
                    .try_for_each(|atom| Self::library_card_atom(atom, true))
            }
        }
    }

    /// CR 400.7j: whether the step `id` is a hand choice whose card, exiled
    /// face up, is public in the zone `reached`.
    fn exiled_from_hand(&self, id: u32, reached: Option<&ZoneExpr>) -> bool {
        !self.scan
            && reached == Some(&ZoneExpr::Exile)
            && self.producer(id).is_some_and(|producer| {
                producer.verb() == Some(EvaluatedVerb::Search) && producer.finds(reached)
            })
    }

    /// CR 608.2c, 608.2h: the objects of an earlier action as it happened,
    /// for a reader that counts or tests them.
    fn counted_past(
        &mut self,
        of: Past,
        reached: Option<&ZoneExpr>,
        filter: &Pred,
    ) -> Result<(), KirError> {
        let Past::Kept { id } = of else {
            return unaudited("a cost's objects as a set");
        };
        if filter.is_empty() && self.exiled_from_hand(id, reached) {
            return Ok(());
        }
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
                        && filter.0.iter().all(|atom| *atom == Atom::NotToken) =>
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
            || matches!(
                verb,
                Some(EvaluatedVerb::Destroy | EvaluatedVerb::Sacrifice)
            )
            || verb == Some(EvaluatedVerb::Move) && (to == Some(ZoneExpr::Exile) || left);
        let controlled = permanents || verb == Some(EvaluatedVerb::Discard);
        let mut printed = vec![];
        for atom in &filter.0 {
            match atom {
                Atom::ControlledBy { player }
                    if controlled && Self::evaluated_singleton(player) =>
                {
                    self.player(player)?;
                }
                Atom::Token | Atom::NotToken if permanents || to_hand => {}
                atom => printed.push(atom.clone()),
            }
        }
        Self::library_card_filter(&Pred(printed))
    }

    pub(super) fn event_members(&self, role: EventObjectRole) -> Result<(), KirError> {
        if self
            .env
            .event
            .is_some_and(|event| event.supplies_battlefield_members(role))
        {
            Ok(())
        } else {
            scope("event has no grouped battlefield members in this role")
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
            } if of.is_you() => self.audit_verb_count(set),
            // CR 608.2b: the core resolves an announced player's or the
            // event player's permanents before the ordinary predicate.
            // Its computed comparisons are measured before the set is read
            // (core `measured_filter`, CR 608.2h).
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } => self.resolving_board_filter(filter, true, &self.bound),
            SetExpr::Matching {
                zone: zone @ ZoneExpr::Graveyards,
                filter,
            } => Self::audited_filter(zone, filter),
            SetExpr::One {
                object: Ref::Source | Ref::BoundVar { .. },
            }
            | SetExpr::Pool {
                pool: Ref::BoundVar { .. },
            } => Ok(()),
            set if self.takes(set) => Ok(()),
            SetExpr::Revealed { .. } | SetExpr::LinkedExile { .. } => Ok(()),
            SetExpr::One {
                object: Ref::Target { slot },
            } if !matches!(
                self.domain(*slot)?,
                TargetDomain::AnyDamageTarget
                    | TargetDomain::Stack { .. }
                    | TargetDomain::StackOrBattlefield
            ) =>
            {
                Ok(())
            }
            // CR 608.2b, 608.2d: the legal targets among cards in graveyards,
            // which a choice may take from as the instruction resolves.
            SetExpr::Targets { slots }
                if slots.iter().all(|slot| {
                    matches!(self.domain(*slot), Ok(TargetDomain::GraveyardCard { .. }))
                }) =>
            {
                Ok(())
            }
            _ => unaudited("control object set"),
        }
    }

    pub(super) fn audit_verb_count(&self, set: &SetExpr) -> Result<(), KirError> {
        match set {
            SetExpr::Pool {
                pool: Ref::BoundVar { id },
            } if self.counted_pool == Some(*id) => Ok(()),
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } => self.resolving_board_filter(
                self.comparison_terms(&Self::battlefield_count_terms(filter), true)?
                    .as_ref(),
                false,
                &self.bound,
            ),
            SetExpr::Matching {
                zone: zone @ ZoneExpr::Graveyards,
                filter,
            } => Self::audited_filter(zone, filter),
            SetExpr::Matching {
                zone: ZoneExpr::Graveyard { of },
                filter,
            } if of.is_you() => Self::audited_filter(&ZoneExpr::Graveyards, filter),
            SetExpr::Matching {
                zone: ZoneExpr::Hand { of },
                filter,
            } if of.is_you() && filter.0.is_empty() => Ok(()),
            _ => unaudited("count set"),
        }
    }
}
