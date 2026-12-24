//! Delayed and reflexive trigger node checking (CR 603.7, 603.12).
use super::kept::TakenEntry;
use super::*;

/// CR 603.7, 603.12: a created trigger is its own ability, whose
/// instructions each pass the ordinary audit.
pub(super) fn resolution_trigger_instructions(
    program: &SpellProgram,
) -> Result<Vec<&Node>, KirError> {
    if program.instructions.is_empty() {
        return unaudited("resolution trigger instruction count");
    }
    resolution_trigger_shell(program)?;
    Ok(program
        .instructions
        .iter()
        .map(|Instruction::Kernel { node, .. }| node)
        .collect())
}

fn resolution_trigger_shell(program: &SpellProgram) -> Result<(), KirError> {
    if program.resolution != SpellResolution::Instructions
        || program.timing != SpellTiming::Instant
        || program.functioning_zone != FunctioningZone::Stack
    {
        return unaudited("resolution trigger program shell");
    }
    Ok(())
}

impl Walk<'_, '_> {
    /// CR 603.7: check registration in the creator's scope and supply
    /// the turn watch's event to the triggered body.
    fn delayed_event(&mut self, event: &DelayedEvent) -> Result<Option<EventPattern>, KirError> {
        if let Some(target) = event.watched_target() {
            // CR 601.2c, 603.7c: the enclosing program supplies the
            // announced permanent; the event tests its identity only.
            self.reference(&target.reference())?;
            if !self.scan && !self.permanent_target(target.slot)? {
                return unaudited("delayed watch needs a permanent target");
            }
            return Ok(Some(event.pattern.clone()));
        }
        if event.turn == Some(NamedTurn::This) {
            let mut pattern = event.pattern.clone();
            let EventPattern::Cast { caster, spell, .. } = &mut pattern else {
                return unaudited("delayed trigger duration");
            };
            if spell.reads_targets() || (!self.scan && *caster != PlayerExpr::you(self.env.context))
            {
                return unaudited("delayed cast trigger");
            }
            // CR 603.7d–e: "you" is the creator's controller at
            // registration and the delayed ability's controller thereafter.
            self.player(caster)?;
            *caster = PlayerExpr::you(Context::Triggered);
            if pattern.casts_source() {
                return unaudited("delayed cast source");
            }
            check_event(&pattern, false, false)?;
            return Ok(Some(pattern));
        }
        let EventPattern::StepBegins { step, active } = &event.pattern else {
            return unaudited("delayed trigger pattern");
        };
        let controller = *active == PlayerExpr::you(self.env.context);
        let everyone = *active == PlayerExpr::EachPlayer;
        let admitted = match step {
            // CR 505.1: the precombat main phase begins each turn once.
            BeginningStep::Upkeep | BeginningStep::End | BeginningStep::PrecombatMain => {
                everyone || controller
            }
            BeginningStep::EndOfCombat => everyone,
            _ => false,
        };
        // A named turn has one such step, whoever's turn it is.
        if !admitted || event.turn.is_some() && !everyone {
            return unaudited("delayed trigger step or player");
        }
        self.player(active)?;
        Ok(None)
    }

    pub(super) fn delayed_node(
        &mut self,
        event: &DelayedEvent,
        take: &[Take],
        program: &SpellProgram,
        in_control: bool,
    ) -> Result<(), KirError> {
        if self.scan {
            self.scan_takes(take)?;
            if event.watched_target().is_some() {
                self.delayed_event(event)?;
            } else if self.event_subject.is_some() {
                self.delayed_event(event)?;
                self.program(program)?;
            }
            return Ok(());
        }
        if in_control {
            return unaudited("nested delayed trigger");
        }
        if !program.targets.is_empty() {
            return unaudited("delayed trigger targets");
        }
        // CR 603.7c: a death watch takes the target it watches.
        if let Some(TargetUse { slot, member }) = event.watched_target()
            && !matches!(take, [take] if take.from == TakeFrom::Target { slot, member })
        {
            return unaudited("delayed watch must take its watched target");
        }
        let condition = self.delayed_event(event)?;
        let children = resolution_trigger_instructions(program)?;
        if matches!(event.pattern, EventPattern::Cast { .. })
            && (!take.is_empty()
                || !matches!(
                    children.as_slice(),
                    [Node::Do(Verb::CopyStackObject {
                        what: Ref::EventStackObject,
                        ..
                    })]
                ))
        {
            return unaudited("delayed cast copy body");
        }
        if !take.is_empty()
            && event.turn == Some(NamedTurn::This)
            && event.watched_target().is_none()
        {
            return unaudited("delayed watch with a prior result");
        }
        let taken = self.taken_entries(take, None)?;
        let event = condition.as_ref().unwrap_or(&event.pattern);
        self.resolution_trigger_children(program, &children, taken, Some(event))?;
        self.resolution_trigger();
        Ok(())
    }

    /// What a created trigger's takes read of the ability creating it.
    fn scan_takes(&mut self, take: &[Take]) -> Result<(), KirError> {
        for take in take {
            match take.from {
                TakeFrom::Past { of } => {
                    self.past_reads.insert(of);
                }
                TakeFrom::Target { slot, member } => {
                    self.reference(&Ref::Target { slot, member })?;
                }
                TakeFrom::SourceSuccessor => {
                    self.reference(&Ref::SourceSuccessor)?;
                }
                TakeFrom::Event { .. } | TakeFrom::Became => {}
            }
        }
        Ok(())
    }

    /// CR 603.7c: everything a created trigger holds, each under its name.
    /// `performed`: the step whose movement the trigger holds as its event.
    pub(super) fn taken_entries(
        &mut self,
        take: &[Take],
        performed: Option<Past>,
    ) -> Result<Vec<TakenEntry>, KirError> {
        let mut ids = BTreeSet::new();
        (take.iter())
            .map(|&Take { id, from }| {
                if !ids.insert(id) {
                    return scope("created trigger takes two entries under one name");
                }
                self.taken_entry(id, from, performed)
            })
            .collect()
    }

    /// CR 603.7c: what a created trigger holds of `from` under its name `id`.
    fn taken_entry(
        &mut self,
        id: u32,
        from: TakeFrom,
        performed: Option<Past>,
    ) -> Result<TakenEntry, KirError> {
        match from {
            TakeFrom::Past { of } => {
                let proved = of.kept_id().and_then(|id| {
                    let exiled = || {
                        let zone = (self.producer(id)?.reaches()).filter(|_| performed == Some(of));
                        (zone? == &ZoneExpr::Exile).then_some((true, Home::Public))
                    };
                    self.names.provable(id).or_else(exiled)
                });
                let Some((one, home)) = proved else {
                    return unaudited("delayed trigger takes an unproved step");
                };
                Ok(TakenEntry::objects(id, one, home))
            }
            TakeFrom::Event { role } => {
                let home = self.event_entry(role)?;
                Ok(TakenEntry::objects(id, true, home))
            }
            TakeFrom::Target { slot, member } => {
                self.reference(&Ref::Target { slot, member })?;
                let target = self.target(slot)?;
                // CR 603.7c, 608.2h: a permanent is taken as the incarnation
                // the creator targeted, any other target as the facts its
                // frame recorded.
                Ok(if target.permanent().is_some() {
                    TakenEntry::objects(id, true, Home::Stay)
                } else {
                    TakenEntry::facts(id, target.records_controller())
                })
            }
            TakeFrom::SourceSuccessor => {
                self.reference(&Ref::SourceSuccessor)?;
                Ok(TakenEntry::objects(id, true, Home::Public))
            }
            // Only a keyword's own trigger takes it ([`Node::rebound`],
            // [`Node::delayed_permanent_move`]).
            TakeFrom::Became => unaudited("delayed trigger takes its own spell"),
        }
    }

    /// CR 603.7c, 603.7e: the enclosing trigger's object in `role`, whose
    /// identity and zone its creator proves: a permanent, or the card a
    /// permanent became in a public zone (CR 400.7e).
    fn event_entry(&self, role: EventObjectRole) -> Result<Home, KirError> {
        let granted = self.env.granted
            && !(self.env.source_zone == FunctioningZone::Command
                && role == EventObjectRole::CombatCounterpart);
        let home = (self.env.event)
            .filter(|_| self.env.context == Context::Triggered && !granted)
            .and_then(|event| {
                if event.supplies_battlefield_object(role) {
                    Some(Home::Stay)
                } else {
                    (role == EventObjectRole::ZoneChangeSuccessor && event.supplies_object(role))
                        .then_some(Home::Public)
                }
            });
        match home {
            Some(home) => Ok(home),
            None => unaudited("delayed trigger needs an intrinsic trigger's battlefield object"),
        }
    }

    pub(super) fn reflexive_node(
        &mut self,
        when: &ReflexiveWhen,
        take: &[Take],
        program: &SpellProgram,
        in_control: bool,
    ) -> Result<(), KirError> {
        if self.scan {
            if let ReflexiveWhen::Did { of, .. } = when {
                self.past_reads.insert(*of);
            }
            self.scan_takes(take)?;
            if self.event_subject.is_some() {
                self.program(program)?;
            }
            return Ok(());
        }
        if in_control {
            return unaudited("reflexive trigger control scope");
        }
        let performed = match when {
            // Admitted only as its payment's body (`IfPays`).
            ReflexiveWhen::Paid => {
                return unaudited("reflexive trigger outside its payment");
            }
            // CR 603.12: "When you do" names an earlier action, the
            // controller's own, whose result amount counts it
            // (`performed_producer`).
            ReflexiveWhen::Did { of, filter } => {
                if of.kept_id() != self.names.latest {
                    return unaudited("reflexive trigger producer adjacency");
                }
                let Some(producer) = of.kept_id().and_then(|id| self.producer(id)) else {
                    return unaudited(signatures::PerformedRejection::Producer.detail());
                };
                let (moves, singleton, zone) = match producer.performed {
                    Ok(moves) => (moves, producer.one(), producer.reaches().cloned()),
                    Err(rejection) => return unaudited(rejection.detail()),
                };
                // CR 603.12a: with several, it would trigger for each. A
                // tap keeps what was tapped before, too.
                if !filter.is_empty() {
                    if !singleton || !matches!(producer.verb(), Some(EvaluatedVerb::Discard)) {
                        return unaudited("reflexive trigger about one of several objects");
                    }
                    self.set(&SetExpr::Past {
                        of: *of,
                        reached: None,
                        filter: filter.clone(),
                    })?;
                }
                // The witness carries the one movement, which must
                // arrive in its verb's own zone (CR 400.7, 608.2c).
                if moves {
                    let Some(zone) = zone.filter(|_| singleton) else {
                        return unaudited("reflexive movement requires one moved object");
                    };
                    self.set(&SetExpr::Past {
                        of: *of,
                        reached: Some(zone),
                        filter: Pred::default(),
                    })?;
                }
                moves.then_some(*of)
            }
        };
        // CR 603.12: like a paid body, each instruction passes the
        // ordinary audit.
        let children = resolution_trigger_instructions(program)?;
        let taken = self.taken_entries(take, performed)?;
        self.resolution_trigger_children(program, &children, taken, None)?;
        self.resolution_trigger();
        Ok(())
    }

    pub(super) fn resolution_trigger(&mut self) {
        self.out
            .capabilities
            .insert(Capability::ResolutionTriggerV1);
        self.out.tiers = Tiers::EXECUTES;
    }

    /// The text of a created trigger, which starts with the entries `taken`.
    pub(super) fn resolution_trigger_children(
        &mut self,
        program: &SpellProgram,
        children: &[&Node],
        taken: Vec<TakenEntry>,
        event: Option<&EventPattern>,
    ) -> Result<(), KirError> {
        crate::kir::tiers::validate_resolution_targets(program).map_err(KirError::Unaudited)?;
        let env = Env {
            in_combat: event.is_some_and(EventPattern::only_in_combat),
            cast_options: self.env.cast_options,
            given: None,
            linked_type: false,
            aura: false,
            granted: false,
            context: Context::Triggered,
            source_zone: self.env.source_zone,
            targets: &program.targets,
            event,
            announced_x: false,
            divided: program.division.is_some(),
            single_cost_object: false,
            exiles_source: false,
            chosen_counter_removal: false,
        };
        let mut used = BTreeSet::new();
        let mut names = Names::taking(taken);
        for (index, child) in children.iter().enumerate() {
            let last = index + 1 == children.len();
            let admitted = check_step(child, &env, true, &mut names, last)?;
            used.extend(admitted.target_slots);
            self.out.tiers = self.out.tiers.meet(admitted.tiers);
            self.out.capabilities.extend(admitted.capabilities);
        }
        if used.into_iter().ne(0..program.targets.len() as u32) {
            return unaudited("resolution trigger target use");
        }
        Ok(())
    }
}
