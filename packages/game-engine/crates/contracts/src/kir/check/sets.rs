//! Object-set operand scoping and auditing for KIR nodes.
use super::*;

impl Walk<'_, '_> {
    /// CR 400.7j, 608.2c: only this direct operand may read a search
    /// successor. Recursion into other sets and amounts uses the ordinary
    /// reference walk. Creation grants must capture the whole fresh batch.
    pub(super) fn battlefield_recipient(&mut self, what: &SetExpr) -> Result<(), KirError> {
        self.live_recipient(what, false)
    }

    /// A continuous effect's recipients, which may also be a mass
    /// return's successors, fixed when the effect begins (CR 611.2c).
    pub(super) fn continuous_recipient(&mut self, what: &SetExpr) -> Result<(), KirError> {
        self.live_recipient(what, true)
    }

    fn live_recipient(&mut self, what: &SetExpr, continuous: bool) -> Result<(), KirError> {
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
        let producer = self.kept_projection(*id, StepRole::Objects)?;
        if !filter.0.is_empty()
            || producer.reaches != Some(ZoneExpr::Battlefield)
            || !(producer.battlefield_producer || continuous && producer.mass_return)
        {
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
            SetExpr::Captured {} if self.scan => {
                self.reads_capture = true;
                Ok(())
            }
            SetExpr::Captured {} if self.capture => Ok(()),
            SetExpr::Captured {} => scope("captured objects outside a delayed ability"),
            // CR 607.2a: only an ability of the linked object reads its
            // exiled cards; a delayed or reflexive ability it creates later
            // is not one of the pair.
            SetExpr::LinkedExile { filter } if !filter.is_empty() => {
                unaudited("filtered linked exile outside a borrowed-abilities change")
            }
            SetExpr::LinkedExile { .. } if self.nested_trigger => {
                scope("linked exile read inside a delayed or reflexive ability")
            }
            SetExpr::LinkedExile { .. }
                if self.scan
                    || matches!(self.env.context, Context::Activated | Context::Triggered) =>
            {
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
                self.expect(
                    &Ref::kept(*id, StepRole::Objects),
                    &[RefKind::Pool],
                    "result",
                )?;
                if self.scan {
                    return Ok(());
                }
                let producer = self.kept_projection(*id, StepRole::Objects)?;
                let supplied = match reached {
                    Some(_) => producer.reaches == *reached,
                    // CR 701.17c: only a mill's cards are told apart here.
                    None => filter.is_empty() || producer.miller.is_some(),
                };
                if !supplied {
                    return unaudited("live result destination");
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
        let to = producer.and_then(|producer| producer.reaches.clone());
        // How many there were needs no characteristic.
        if !self.scan
            && (reached.is_some() || !filter.is_empty())
            && !producer
                .and_then(|producer| producer.signature)
                .is_some_and(|s| s.object_result_read == ObjectUse::ReadCurrentOrLastKnown)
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
                    || matches!(verb, Some(EvaluatedVerb::Destroy | EvaluatedVerb::Mill)) => {}
            // CR 608.2h: the members a face-up exile put into exile, only
            // after a step that reaches exile, as an acting read asks. A
            // member a replacement put elsewhere is not one (CR 614.6).
            Some(ZoneExpr::Exile) if self.scan || to == Some(ZoneExpr::Exile) => {}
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
            || verb == Some(EvaluatedVerb::Move) && to == Some(ZoneExpr::Exile);
        let controlled = permanents || verb == Some(EvaluatedVerb::Discard);
        let mut printed = vec![];
        for atom in &filter.0 {
            match atom {
                Atom::ControlledBy { player }
                    if controlled && Self::evaluated_singleton(player) =>
                {
                    self.player(player)?;
                }
                Atom::Token | Atom::NotToken if permanents => {}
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
            SetExpr::Captured {} if self.capture => Ok(()),
            SetExpr::Revealed { .. } => Ok(()),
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
