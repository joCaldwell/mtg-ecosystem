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

/// CR 603.7: the event of a created ability. It is no permanent's, so it has
/// no chapter, limit or state (CR 603.8), and functions from the command zone.
/// Its intervening "if" asks nothing of a source: its creator may be a spell.
fn created_condition<'a>(
    ability: &'a TriggeredAbility,
    taken: &[u32],
) -> Result<&'a EventPattern, KirError> {
    let TriggerCondition::Event {
        pattern,
        intervening_if,
        match_if: None,
        once_each_turn: false,
        action_once_each_turn: false,
        turn: None,
    } = &ability.condition
    else {
        return unaudited("created trigger condition");
    };
    if ability.chapter.is_some()
        || ability.functioning_zone != FunctioningZone::Command
        || ability.modal.is_some()
    {
        return unaudited("created trigger shell");
    }
    crate::kir::events::check_created_event(pattern, taken)?;
    if let Some(condition) = intervening_if {
        Asker::trigger(pattern).check(condition)?;
        if !source_free_condition(condition) {
            return unaudited("created trigger condition source");
        }
    }
    Ok(pattern)
}

/// CR 603.7b: whether a trigger on `event` can wait as `waits` says. A
/// trigger that waits for the next of several events its controller would
/// choose among isn't read; one step, one cast or one object is alone.
fn waiting(event: &EventPattern, waits: &Waits) -> Result<(), KirError> {
    if let EventPattern::StepBegins { step, active } = event {
        let everyone = *active == PlayerExpr::EachPlayer;
        let admitted = everyone
            || *step != BeginningStep::EndOfCombat
                && *active == PlayerExpr::you(Context::Triggered);
        // A named turn has one such step, whoever's turn it is.
        if !admitted
            || waits.times != WaitTimes::Next
            || !matches!(waits.until, None | Some(Until::EndOfTurn))
            || waits.turn.is_some() && !(everyone && waits.until.is_none())
        {
            return unaudited("delayed trigger step or player");
        }
        return Ok(());
    }
    let ends = match waits.until {
        None => waits.times == WaitTimes::Next,
        Some(ref until) => matches!(
            until,
            Until::EndOfTurn
                | Until::EndOfCombat
                | Until::ControllerNextTurn
                | Until::EndOfControllerNextTurn
        ),
    };
    if !ends || waits.turn.is_some() {
        return unaudited("delayed trigger duration");
    }
    let one = |event: &EventPattern| {
        matches!(
            event,
            EventPattern::Cast { .. } | EventPattern::AttackDeclaration { .. }
        ) || (event.object())
            .is_some_and(|object| object.0.iter().any(|atom| matches!(atom, Atom::Is { .. })))
    };
    if waits.times == WaitTimes::Next && !event.alternatives().all(one) {
        return unaudited("delayed trigger choice of events");
    }
    Ok(())
}

impl Walk<'_, '_> {
    pub(super) fn delayed_node(
        &mut self,
        ability: &TriggeredAbility,
        waits: &Waits,
        take: &[Take],
        in_control: bool,
    ) -> Result<(), KirError> {
        if self.scan {
            // Its text reads its own event, never the creator's.
            return self.scan_takes(take);
        }
        // A created trigger's record names a printed ability, not another
        // created one.
        if in_control || self.nested_trigger {
            return unaudited("nested delayed trigger");
        }
        let taken = self.taken_entries(take)?;
        let single: Vec<_> = taken.iter().filter_map(TakenEntry::single).collect();
        let event = created_condition(ability, &single)?;
        waiting(event, waits)?;
        let children = resolution_trigger_instructions(&ability.program)?;
        self.resolution_trigger_children(
            &ability.program,
            &children,
            taken,
            Some(event),
            false,
            false,
        )?;
        self.resolution_trigger();
        Ok(())
    }

    /// What a created trigger's takes read of the ability creating it.
    fn scan_takes(&mut self, take: &[Take]) -> Result<(), KirError> {
        for take in take {
            match take.from {
                of @ Past::Step { .. } => {
                    self.past_reads.insert(of);
                }
                Past::Target { slot, member } => {
                    self.reference(&Ref::Target { slot, member })?;
                }
                Past::Next { of: Next::Source } => {
                    self.reference(&Ref::NEXT_OF_SOURCE)?;
                }
                Past::Event { .. }
                | Past::Next {
                    of: Next::Resolving,
                }
                | Past::Cost { .. }
                | Past::Shown { .. }
                | Past::Linked { .. } => {}
            }
        }
        Ok(())
    }

    /// CR 603.7c: everything a created trigger holds, each under its name.
    pub(super) fn taken_entries(&mut self, take: &[Take]) -> Result<Vec<TakenEntry>, KirError> {
        let mut ids = BTreeSet::new();
        (take.iter())
            .map(|Take { id, from, is }| {
                if !ids.insert(*id) {
                    return scope("created trigger takes two entries under one name");
                }
                self.taken_entry(*id, *from, is)
            })
            .collect()
    }

    /// CR 603.7c: what a created trigger holds of `from` under its name `id`.
    fn taken_entry(&mut self, id: u32, from: Past, is: &Pred) -> Result<TakenEntry, KirError> {
        if !is.is_empty() {
            self.some_done(from, is)?;
        }
        match from {
            Past::Step { id: step } => {
                let Some(left) = self.names.provable(step) else {
                    return unaudited("delayed trigger takes an unproved step");
                };
                Ok(TakenEntry::step(id, left))
            }
            Past::Event { role } => {
                let home = self.event_entry(role)?;
                Ok(TakenEntry::objects(id, true, home))
            }
            Past::Target { slot, member } => {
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
            Past::Next { of: Next::Source } => {
                self.reference(&Ref::NEXT_OF_SOURCE)?;
                Ok(TakenEntry::objects(id, true, Home::Public))
            }
            // Only a keyword's own trigger takes it ([`Node::rebound`],
            // [`Node::delayed_permanent_move`]).
            Past::Next {
                of: Next::Resolving,
            } => unaudited("delayed trigger takes its own spell"),
            Past::Cost { term } => {
                let one = self.env.paid.one(term);
                self.set(&SetExpr::Past {
                    of: from,
                    reached: None,
                    filter: Pred::default(),
                })?;
                Ok(TakenEntry::objects(id, one, Home::Public))
            }
            Past::Shown { .. } | Past::Linked { .. } => {
                unaudited("delayed trigger takes no proved objects")
            }
        }
    }

    /// CR 603.12a: some of the objects of the step `of`, those that are `is`.
    fn some_done(&mut self, of: Past, is: &Pred) -> Result<(), KirError> {
        let step = of.kept_id().and_then(|id| self.producer(id));
        // A tap keeps what was tapped before, too.
        let Some(step) = step.filter(|step| step.verb() != Some(EvaluatedVerb::TapStatus)) else {
            return unaudited("reflexive trigger about one of several objects");
        };
        let reached = step.reaches().cloned();
        self.set(&SetExpr::Past {
            of,
            reached,
            filter: is.clone(),
        })?;
        Ok(())
    }

    /// CR 603.7c, 603.7e: the enclosing trigger's object in `role`, whose
    /// identity and zone its creator proves: a permanent, or the card a
    /// permanent became in a public zone (CR 400.7e).
    fn event_entry(&self, role: EventObjectRole) -> Result<Home, KirError> {
        let granted = self.env.granted
            && !(self.env.source_zone == FunctioningZone::Battlefield
                && self
                    .env
                    .event
                    .is_some_and(|event| event.supplies_battlefield_object(role)))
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
            None => unaudited("delayed trigger needs the creating trigger's battlefield object"),
        }
    }

    pub(super) fn reflexive_node(
        &mut self,
        node: &Node,
        when: &ReflexiveWhen,
        take: &[Take],
        in_control: bool,
    ) -> Result<(), KirError> {
        if self.scan {
            self.past_reads.insert(when.of);
            if let Some(condition) = &when.condition {
                self.condition(condition)?;
            }
            self.scan_takes(take)?;
            if self.event_subject.is_some() {
                for program in node.created_programs() {
                    self.program(program)?;
                }
            }
            return Ok(());
        }
        if in_control || self.nested_trigger {
            return unaudited("reflexive trigger control scope");
        }
        let ReflexiveWhen {
            of,
            filter,
            condition,
        } = when;
        if let Some(condition) = condition {
            self.condition(condition)?;
        }
        // CR 603.12, 118.12: starting to pay a price is the event.
        if let Some(pay) = of.kept_id().and_then(|id| self.kept_payment(id)) {
            if !filter.is_empty() {
                return unaudited("reflexive trigger about one of several objects");
            }
            let (event, x) = (self.paid_event(&pay)?, pay.chooses_x());
            return self.reflexive_texts(node, event.as_ref(), x);
        }
        // CR 603.12: "When you do" names an earlier action, the
        // controller's own, whose result amount counts it
        // ([`you_did`]).
        let Some(producer) = of.kept_id().and_then(|id| self.producer(id)) else {
            return unaudited("reflexive trigger producer");
        };
        let (moves, singleton, zone) = match producer.performed {
            Ok(moves) => (moves, producer.one(), producer.reaches().cloned()),
            Err(rule) => return unaudited(rule),
        };
        // CR 603.12a: it triggers once, if any of the step's objects is one
        // of these.
        if !filter.is_empty() {
            self.some_done(*of, filter)?;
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
        self.reflexive_texts(node, None, false)
    }

    /// CR 603.12, 700.2b: each text the reflexive trigger `node` can have
    /// passes the ordinary audit. `event` is the payment it follows, whose X its text reads when `x`.
    pub(super) fn reflexive_texts(
        &mut self,
        node: &Node,
        event: Option<&EventPattern>,
        x: bool,
    ) -> Result<(), KirError> {
        let Node::Reflexive {
            take,
            program,
            modal,
            ..
        } = node
        else {
            return unaudited("reflexive trigger outside its payment");
        };
        if let Some(modal) = modal {
            if modal.up_to_x && !x {
                return unaudited("mode count without its payment");
            }
            if modal.unchosen.is_some() {
                return unaudited("used modes of a reflexive trigger");
            }
            crate::kir::tiers::modal_shape(program, modal, Context::Triggered)
                .map_err(KirError::Unaudited)?;
        }
        for text in node.created_programs() {
            // CR 700.2a: choosing no mode leaves the trigger no text.
            if modal.is_some() && text == &**program {
                continue;
            }
            let children = resolution_trigger_instructions(text)?;
            let taken = self.taken_entries(take)?;
            let event = self.reflexive_event(text, event)?;
            self.resolution_trigger_children(text, &children, taken, event, x, modal.is_some())?;
        }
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
        announced_x: bool,
        modal: bool,
    ) -> Result<(), KirError> {
        let counts = |of: &Ref| (taken.iter()).any(|entry| entry.tells(of));
        crate::kir::tiers::validate_resolution_targets(program, event, announced_x, modal, &counts)
            .map_err(KirError::Unaudited)?;
        let env = Env {
            in_combat: event.is_some_and(EventPattern::only_in_combat),
            cast_options: self.env.cast_options,
            given: None,
            links: Links::default(),
            aura: false,
            spell_grantor: false,
            granted: false,
            context: Context::Triggered,
            source_zone: self.env.source_zone,
            targets: &program.targets,
            event,
            announced_x,
            divided: program.division.is_some(),
            paid: PaidObjects::None,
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

impl<'e> Walk<'_, 'e> {
    /// The event the text of a reflexive trigger reads: `own`, what the
    /// controller did, or the creator's when it reads only players of that
    /// ("defending player", CR 508.5, 603.12).
    pub(super) fn reflexive_event<'r>(
        &self,
        program: &SpellProgram,
        own: Option<&'r EventPattern>,
    ) -> Result<Option<&'r EventPattern>, KirError>
    where
        'e: 'r,
    {
        let mut reads = super::event_reads(program)?;
        let kinds = program.targets.iter().flat_map(|target| &target.things);
        let atoms = kinds.flat_map(|kind| &kind.is.0);
        reads.players.extend(atoms.filter_map(|atom| match atom {
            Atom::ControlledBy {
                player:
                    PlayerExpr::Is {
                        who: Ref::EventPlayer { role },
                    },
            } => Some(*role),
            _ => None,
        }));
        let players = std::mem::take(&mut reads.players);
        let creator = !players.is_empty() && reads == EventReads::default();
        Ok(if creator { self.env.event } else { own })
    }
}
