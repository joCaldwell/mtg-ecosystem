//! Delayed and reflexive trigger node checking (CR 603.7, 603.12).
use super::*;

/// CR 603.7c: what a delayed or reflexive body may read of its creator's
/// capture.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Captured {
    Nothing,
    /// [`SetExpr::Captured`]: the captured incarnations.
    Objects,
    /// [`Ref::Captured`]: a departed target's facts, which name its
    /// controller when its domain records one (CR 608.2h).
    Facts {
        records_controller: bool,
    },
}

fn resolution_trigger_body(program: &SpellProgram) -> Result<&Node, KirError> {
    let [Instruction::Kernel { node, .. }] = program.instructions.as_slice() else {
        return unaudited("resolution trigger instruction count");
    };
    resolution_trigger_shell(program)?;
    Ok(node)
}

/// CR 603.12: a reflexive trigger is its own ability, whose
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
        // A variable occurrence's optional slot is its minimum (CR 115.6).
        || (program.has_optional_targets() && program.variable_target_count().is_none())
    {
        return unaudited("resolution trigger program shell");
    }
    Ok(())
}

impl Walk<'_, '_> {
    /// CR 603.7: check registration in the creator's scope and supply
    /// the turn watch's event to the triggered body.
    fn delayed_event(&mut self, event: &DelayedEvent) -> Result<Option<EventPattern>, KirError> {
        if let Some(slot) = event.watched_target() {
            // CR 601.2c, 603.7c: the enclosing program supplies the
            // announced permanent; the event tests its identity only.
            self.reference(&Ref::Target { slot })?;
            if !self.scan
                && !matches!(
                    self.domain(slot)?,
                    TargetDomain::BattlefieldPermanent
                        | TargetDomain::ControlledBattlefieldPermanent
                )
            {
                return unaudited("delayed watch needs a permanent target");
            }
            return Ok(Some(event.pattern.clone()));
        }
        if event.turn == Some(NamedTurn::This) {
            let mut pattern = event.pattern.clone();
            let EventPattern::Cast {
                caster,
                targets_source: false,
                target,
                ..
            } = &mut pattern
            else {
                return unaudited("delayed trigger duration");
            };
            if !target.is_empty() || (!self.scan && *caster != PlayerExpr::you(self.env.context)) {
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
        capture_from: Option<u32>,
        capture_event_object: Option<EventObjectRole>,
        capture_target: Option<u32>,
        program: &SpellProgram,
        in_control: bool,
    ) -> Result<(), KirError> {
        if self.scan {
            if let Some(slot) = capture_target {
                self.reference(&Ref::Target { slot })?;
            }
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
        if capture_event_object.is_some()
            && (capture_from.is_some() || event.watched_target().is_some())
            || capture_target.is_some()
                && (capture_from.is_some() || capture_event_object.is_some())
        {
            return unaudited("delayed trigger has multiple capture producers");
        }
        // CR 603.7c: a death watch captures the target it watches.
        if event.watched_target().is_some() && event.watched_target() != capture_target {
            return unaudited("delayed watch must capture its watched target");
        }
        let condition = self.delayed_event(event)?;
        let child = resolution_trigger_body(program)?;
        if matches!(event.pattern, EventPattern::Cast { .. }) {
            if capture_from.is_some()
                || capture_target.is_some()
                || capture_event_object.is_some()
                || !matches!(
                    child,
                    Node::Do(Verb::CopyStackObject {
                        what: Ref::EventStackObject,
                        ..
                    })
                )
            {
                return unaudited("delayed cast copy body");
            }
            self.resolution_trigger_children(
                program,
                &[child],
                Captured::Nothing,
                condition.as_ref(),
            )?;
            self.resolution_trigger();
            return Ok(());
        }
        if let Some(slot) = capture_target.filter(|_| event.watched_target().is_none()) {
            return self.delayed_target_capture(slot, program, child);
        }
        if let Some(role) = capture_event_object {
            return self.delayed_event_object_capture(role, program, child);
        }
        if condition.is_some() && capture_from.is_some() {
            return unaudited("delayed watch with a prior result capture");
        }
        self.delayed_body_audit(event, capture_from, condition.as_ref(), program, child)?;
        self.resolution_trigger();
        Ok(())
    }

    fn delayed_target_capture(
        &mut self,
        slot: u32,
        program: &SpellProgram,
        child: &Node,
    ) -> Result<(), KirError> {
        self.reference(&Ref::Target { slot })?;
        let domain = self.domain(slot)?;
        // CR 603.7c, 608.2h: any other target is captured as the
        // facts the creator's frame recorded; the body reads them
        // only as [`Ref::Captured`].
        if !domain.is_battlefield_permanent() {
            let records_controller = domain.records_controller();
            self.resolution_trigger_child(program, child, Captured::Facts { records_controller })?;
            self.resolution_trigger();
            return Ok(());
        }
        // CR 603.7c, 400.7: only the captured permanent, while it
        // is still the incarnation the creator targeted.
        if !matches!(
            child,
            Node::Do(Verb::Destroy {
                what: SetExpr::Captured {},
                ..
            })
        ) {
            return unaudited("delayed target capture body");
        }
        self.resolution_trigger_child(program, child, Captured::Objects)?;
        self.resolution_trigger();
        Ok(())
    }

    fn delayed_event_object_capture(
        &mut self,
        role: EventObjectRole,
        program: &SpellProgram,
        child: &Node,
    ) -> Result<(), KirError> {
        // CR 603.7c/e: the intrinsic creator proves the identity
        // and zone. The delayed body reads only the captured set.
        let supplies = |battlefield: bool| {
            self.env.event.is_some_and(|condition| {
                let pattern = condition;
                if battlefield {
                    pattern.supplies_battlefield_object(role)
                } else {
                    pattern.supplies_object(role)
                }
            })
        };
        // CR 400.7e: a death's successor card, in the public
        // zone the trigger saw it go to.
        let public_successor =
            role == EventObjectRole::ZoneChangeSuccessor && !supplies(true) && supplies(false);
        if self.env.context != Context::Triggered
            || (self.env.granted
                && !(self.env.source_zone == FunctioningZone::Command
                    && role == EventObjectRole::CombatCounterpart))
            || !(supplies(true) || public_successor)
        {
            return unaudited(
                "delayed capture needs an intrinsic trigger's battlefield event object",
            );
        }
        let uses_capture = match child {
            // CR 400.3: the captured card goes to its owner's hand.
            Node::Do(Verb::Move {
                what: SetExpr::Captured {},
                to: Destination::OwnerHand,
            }) => public_successor,
            // CR 110.2a, 400.7e: the captured card enters
            // under the trigger's controller or its owner.
            Node::Do(Verb::Move {
                what: SetExpr::Captured {},
                to:
                    Destination::Battlefield {
                        face: EntryFace::Front | EntryFace::Transformed,
                        controller,
                        tapped: false,
                        counters,
                        attacking: None,
                    },
            }) if counters.is_empty() && controller.is_you() => public_successor,
            _ if public_successor => child.returns_captured_members(),
            Node::Do(Verb::Sacrifice {
                player: PlayerExpr::EachPlayer,
                count: None,
                what: SetExpr::Captured {},
            }) => true,
            Node::Do(Verb::Destroy {
                what: SetExpr::Captured {},
                ..
            }) => true,
            Node::Do(Verb::Continuous(Lasting {
                hold:
                    Fixed {
                        what: SetExpr::Captured {},
                        ..
                    },
                changes,
            })) => matches!(changes.as_slice(), [Change::Controller { .. }]),
            // CR 120.1, 603.7c: the single bound incarnation is
            // the recipient of the directed damage instruction.
            Node::ForEach {
                var,
                over:
                    Domain::Objects {
                        set: SetExpr::Captured {},
                    },
                body,
            } => matches!(
                body.as_ref(),
                Node::Do(Verb::Damage { hits, .. })
                    if matches!(hits.as_slice(), [hit]
                        if hit.to == [DamageTo::Ref { who: Ref::BoundVar { id: *var } }])
            ),
            _ => false,
        };
        if !uses_capture {
            return unaudited("delayed event capture body");
        }
        self.resolution_trigger_child(program, child, Captured::Objects)?;
        self.resolution_trigger();
        Ok(())
    }

    fn delayed_body_audit(
        &mut self,
        event: &DelayedEvent,
        capture_from: Option<u32>,
        condition: Option<&EventPattern>,
        program: &SpellProgram,
        child: &Node,
    ) -> Result<(), KirError> {
        match (capture_from, child) {
            (Some(_), child) if child.returns_captured_members() => {
                // CR 603.7c: restore proves the exiled identities
                // from recent movement history. The next global end
                // step keeps that producer within the retained turns.
                if *event != DelayedEvent::step(BeginningStep::End, PlayerExpr::EachPlayer, None) {
                    return unaudited("exiled capture needs the next end step");
                }
                self.resolution_trigger_child(program, child, Captured::Objects)?;
            }
            // CR 603.7c: the enclosing program proves the capture's
            // producer. The child checks its verb and capture read normally.
            (
                Some(_),
                Node::Do(
                    Verb::Move {
                        what: SetExpr::Captured {},
                        ..
                    }
                    | Verb::Sacrifice {
                        what: SetExpr::Captured {},
                        ..
                    },
                ),
            ) => {
                self.resolution_trigger_child(program, child, Captured::Objects)?;
            }
            (
                None,
                Node::Do(Verb::Discard {
                    player,
                    amount: Some(amount),
                    random: true,
                    what: None,
                }),
            ) if *player == PlayerExpr::you(Context::Triggered)
                && amount.as_fixed().is_some_and(|n| *n > Quantity::zero()) =>
            {
                self.resolution_trigger_child(program, child, Captured::Nothing)?;
            }
            (None, Node::Do(Verb::Draw { player, amount }))
                if player.is_you() && amount.as_fixed().is_some_and(|n| *n > Quantity::zero()) =>
            {
                self.resolution_trigger_children(program, &[child], Captured::Nothing, condition)?;
            }
            // CR 104.3e: the controller loses the game.
            (
                None,
                Node::Do(Verb::GameResult {
                    player,
                    result: PlayerResult::Loses,
                }),
            ) if player.is_you() => {
                self.resolution_trigger_child(program, child, Captured::Nothing)?;
            }
            // CR 106.4, 701.22a: the controller's own mana or scry.
            // The step event is the mana's origin (CR 605.1b).
            (
                None,
                Node::Do(Verb::AddMana { player, .. } | Verb::PartitionLibraryTop { player, .. }),
            ) if *player == PlayerExpr::you(Context::Triggered)
                && event.turn != Some(NamedTurn::This) =>
            {
                self.resolution_trigger_children(
                    program,
                    &[child],
                    Captured::Nothing,
                    Some(&event.pattern),
                )?;
            }
            // CR 400.7e, 603.7c: the watched death supplies the
            // one successor card to the ordinary move checker.
            (
                None,
                Node::Do(Verb::Move {
                    what:
                        SetExpr::One {
                            object:
                                Ref::EventObject {
                                    role: EventObjectRole::ZoneChangeSuccessor,
                                },
                        },
                    ..
                }),
            ) if event.watched_target().is_some() => {
                self.resolution_trigger_children(program, &[child], Captured::Nothing, condition)?;
            }
            (None, Node::Do(Verb::Damage { .. })) if condition.is_some() => {
                self.resolution_trigger_children(program, &[child], Captured::Nothing, condition)?;
            }
            (
                None,
                Node::Do(
                    Verb::CreateTokens { .. }
                    | Verb::Destroy {
                        what:
                            SetExpr::One {
                                object: Ref::Source,
                            },
                        ..
                    }
                    | Verb::Sacrifice {
                        what:
                            SetExpr::One {
                                object: Ref::Source,
                            },
                        ..
                    }
                    | Verb::ChangeFace {
                        what:
                            SetExpr::One {
                                object: Ref::Source,
                            },
                    },
                ),
            ) => self.resolution_trigger_child(program, child, Captured::Nothing)?,
            _ => return unaudited("delayed trigger body"),
        }
        Ok(())
    }

    pub(super) fn reflexive_node(
        &mut self,
        when: &ReflexiveWhen,
        program: &SpellProgram,
        in_control: bool,
    ) -> Result<(), KirError> {
        if self.scan {
            if let ReflexiveWhen::Performed { step } = when {
                self.step_reads.insert(*step);
            }
            if self.event_subject.is_some() {
                self.program(program)?;
            }
            return Ok(());
        }
        if in_control || self.env.context != Context::Triggered {
            return unaudited("reflexive trigger control scope");
        }
        match when {
            // Admitted only as its payment's body (`IfPays`).
            ReflexiveWhen::Paid => {
                return unaudited("reflexive trigger outside its payment");
            }
            // CR 603.12: "When you do" names the action immediately
            // before it, the controller's own action whose result
            // amount counts it (`performed_producer`).
            ReflexiveWhen::Performed { step } => {
                if *step as usize + 1 != self.steps.len() {
                    return unaudited("reflexive trigger producer adjacency");
                }
                let Some(producer) = self.steps.get(*step as usize).and_then(Option::as_ref) else {
                    return unaudited(signatures::PerformedRejection::Producer.detail());
                };
                let (moves, singleton_move, zone) = match producer.performed {
                    Ok(moves) => (moves, producer.singleton_move, producer.result_zone),
                    Err(rejection) => return unaudited(rejection.detail()),
                };
                // The witness carries the one movement, which must
                // arrive in its verb's own zone (CR 400.7, 608.2c).
                if moves {
                    let Some(zone) = zone.filter(|_| singleton_move) else {
                        return unaudited("reflexive movement requires one moved object");
                    };
                    self.set(&SetExpr::LiveResult {
                        step: *step,
                        zone,
                        filter: Pred::default(),
                    })?;
                }
            }
        }
        // CR 603.12: like a paid body, each instruction passes the
        // ordinary audit.
        let children = resolution_trigger_instructions(program)?;
        self.resolution_trigger_children(program, &children, Captured::Nothing, None)?;
        self.resolution_trigger();
        Ok(())
    }

    pub(super) fn resolution_trigger(&mut self) {
        self.out
            .capabilities
            .insert(Capability::ResolutionTriggerV1);
        self.out.tiers = Tiers::EXECUTES;
    }

    fn resolution_trigger_child(
        &mut self,
        program: &SpellProgram,
        child: &Node,
        capture: Captured,
    ) -> Result<(), KirError> {
        self.resolution_trigger_children(program, &[child], capture, None)
    }

    pub(super) fn resolution_trigger_children(
        &mut self,
        program: &SpellProgram,
        children: &[&Node],
        capture: Captured,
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
            exiles_graveyard_source: false,
            chosen_counter_removal: false,
        };
        let mut used = BTreeSet::new();
        for child in children {
            let admitted = check_with_capture(child, &env, Some(capture))?;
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
