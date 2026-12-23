//! Resolving condition and game-history auditing for KIR nodes.
use super::*;

impl Walk<'_, '_> {
    /// CR 608.2h: when scanning, the references a history query reads
    /// ([`member_amount`]): "you" for an actor or defender that is the
    /// controller or their opponents and for "during your turn", the event's
    /// caster for the event player, an object an appearance names ("other
    /// than this spell") and the source whose own cast a window names. Any
    /// player and the counted candidate's controller are no fixed reference.
    pub(super) fn history_reads(&mut self, query: &HistoryQuery) {
        fn named(pred: &Pred, out: &mut BTreeSet<Ref>) {
            for atom in &pred.0 {
                match atom {
                    Atom::Is { object } | Atom::IsNot { object } => {
                        out.insert(*object);
                    }
                    Atom::AnyOf { alternatives } => {
                        alternatives.iter().for_each(|pred| named(pred, out))
                    }
                    _ => {}
                }
            }
        }
        if !self.scan {
            return;
        }
        let you = Ref::Controller {
            role: self.env.context.controller_role(),
        };
        if matches!(
            query.window,
            HistoryWindow::CommittedCast | HistoryWindow::CastInProgress
        ) {
            self.reads.insert(Ref::Source);
        }
        let mut players = vec![query.player];
        let mut preds = Vec::new();
        match &query.event {
            HistoryEvent::Cast { filter } => {
                if filter.own_turn {
                    self.reads.insert(you);
                }
                if filter.exclude_invocation {
                    self.reads.insert(Ref::Source);
                }
                preds.push(&filter.spell);
            }
            HistoryEvent::Move { object, .. } => preds.push(object),
            HistoryEvent::CombatDeclaration {
                participant,
                defender,
                counterpart,
                ..
            } => {
                players.extend(*defender);
                preds.push(participant);
                preds.extend(counterpart);
            }
            HistoryEvent::Damage { source, .. } => preds.push(source),
            HistoryEvent::CountersPlaced { holder } => preds.push(holder),
            HistoryEvent::Sacrifice { object } => preds.push(object),
            HistoryEvent::Activate { .. }
            | HistoryEvent::Life { .. }
            | HistoryEvent::Draw {}
            | HistoryEvent::Discard { .. }
            | HistoryEvent::CreateToken {}
            | HistoryEvent::KeywordAction { .. } => {}
        }
        for player in players {
            match player {
                HistoryPlayer::Controller | HistoryPlayer::Opponents => {
                    self.reads.insert(you);
                }
                HistoryPlayer::EventPlayer => {
                    self.reads.insert(Ref::EventPlayer {
                        role: EventPlayerRole::Caster,
                    });
                }
                HistoryPlayer::Any
                | HistoryPlayer::CandidateController
                | HistoryPlayer::BoundVar { .. } => {}
            }
        }
        for pred in preds {
            named(pred, &mut self.reads);
        }
    }

    pub(super) fn history_query(
        &self,
        query: &HistoryQuery,
        candidate: bool,
    ) -> Result<(), KirError> {
        // CR 608.2h, 903.8: this limits game history to the controller's
        // retained command-zone cast total, available at resolution.
        query.check()?;
        if self.scan {
            return Ok(());
        }
        if query.player == HistoryPlayer::CandidateController && !candidate
            || query.player == HistoryPlayer::EventPlayer
                && !(query.window == HistoryWindow::EventPrefix
                    && self
                        .env
                        .event
                        .is_some_and(|event| matches!(event, EventPattern::Cast { .. })))
        {
            return scope("history player role outside its context");
        }
        // CR 608.2h: only a player filter's member, a player, is bound.
        if let HistoryPlayer::BoundVar { id } = query.player
            && !(self.filter_members.contains(&id) && self.bound_kind(id) == Some(RefKind::Player))
        {
            return scope(format!("history player {id} is no player filter's member"));
        }
        match query.window {
            HistoryWindow::EventPrefix
                if !self
                    .env
                    .event
                    .is_some_and(|event| matches!(event, EventPattern::Cast { .. })) =>
            {
                scope("history prefix requires a cast event")
            }
            HistoryWindow::CommittedCast
                if self.env.context != Context::Spell
                    && !(query.paid_options().is_some()
                        && self
                            .env
                            .event
                            .is_some_and(|event| *event == EventPattern::self_enters())) =>
            {
                scope("committed cast history requires a spell invocation")
            }
            HistoryWindow::CastInProgress => scope("history window outside resolution"),
            _ => Ok(()),
        }
    }

    /// CR 608.2c: a resolving "if". This pass walks the operands for their
    /// references, scope and result steps; [`crate::kir::check_cond`] at
    /// [`CondSite::Resolution`] decides admission through this walk's
    /// [`ResolutionScope`].
    pub(super) fn condition(&mut self, condition: &Cond) -> Result<(), KirError> {
        self.condition_operands(condition)?;
        if self.scan {
            return Ok(());
        }
        crate::kir::check_cond(CondSite::Resolution { scope: &*self }, condition)
    }

    fn condition_operands(&mut self, condition: &Cond) -> Result<(), KirError> {
        match condition {
            // CR 400.7d: the mana-symbol comparison reads the cast that
            // became this exact source, even in the trigger's resolving body.
            Cond::Compare { .. }
                if !self.scan
                    && self.env.context == Context::Triggered
                    && self
                        .env
                        .event
                        .is_some_and(|event| *event == EventPattern::self_enters())
                    && HistoryQuery::compared(condition)
                        .is_some_and(|(query, cmp, value)| query.entry_mana_test(cmp, value)) =>
            {
                Ok(())
            }
            // CR 601.2h, 608.2h: the payment of a cast trigger's event spell,
            // read at resolution even after that spell left the stack.
            Cond::Compare { .. }
                if !self.scan
                    && self.env.context == Context::Triggered
                    && self.env.event.is_some_and(|event| {
                        matches!(event, EventPattern::Cast { .. }) && !event.casts_source()
                    })
                    && HistoryQuery::compared(condition)
                        .is_some_and(|(query, _, _)| query.event_mana_test()) =>
            {
                Ok(())
            }
            Cond::Compare { left, right, .. } => {
                self.amount(left)?;
                self.amount(right)
            }
            Cond::Exists { set } => self.set(set),
            // CR 726.3: "you" or a domain; [`crate::kir::check_cond`] admits the
            // players, and the holder is read from the game state.
            Cond::Designated { players, .. } if self.scan => self.player(players),
            Cond::Designated { .. } => Ok(()),
            // CR 118.12: [`crate::kir::check_cond`] asks the scope for the step.
            Cond::Decision { step, .. } => {
                if self.scan {
                    self.step_reads.insert(*step);
                }
                Ok(())
            }
            Cond::Not { condition } => self.condition_operands(condition),
            Cond::All { conditions } => conditions
                .iter()
                .try_for_each(|c| self.condition_operands(c)),
            Cond::Satisfies { object, filter } => {
                self.expect(object, &[RefKind::Object], "condition object")?;
                if self.scan {
                    return self.pred(filter);
                }
                self.out.tiers = Tiers::EXECUTES;
                Ok(())
            }
            Cond::Among { player, players } => {
                self.single_player(player)?;
                self.player(players)
            }
            Cond::AnyPlayer {
                var,
                players,
                condition,
            } => {
                self.player(players)?;
                self.bind(*var, RefKind::Player)?;
                let checked = self.condition_operands(condition);
                self.bound.pop();
                checked
            }
            // CR 508.3d: [`crate::kir::check_cond`] asks the scope.
            Cond::DeclaredAttackers { .. } => {
                self.reads_declaration = true;
                Ok(())
            }
            Cond::CurrentPhase { .. } | Cond::DayNight { .. } => Ok(()),
            // Your life total is always readable.
            Cond::Measured {
                measure: crate::kir::Measure::LifeAboveStarting {},
                ..
            } => Ok(()),
            // No resolving reader: a scan stops here, as the check rejects.
            Cond::Measured { .. } => {
                if self.scan {
                    unaudited("condition leaf without a resolution reader")
                } else {
                    Ok(())
                }
            }
        }
    }

    /// CR 122.1, 608.2c, 608.2h: a resolving "if" reads its own triggered
    /// source's counters of one admitted kind. The executor reads the live
    /// source, or the facts kept when it left or phased out from the
    /// battlefield (`retain_source_lki`), so the read is never absent.
    /// Only a top-level triggered ability functioning from the battlefield
    /// keeps those facts; a delayed or reflexive program's are optional.
    /// Unlike the trigger site ([`crate::kir::CondSite::Trigger`]), "any counter"
    /// is refused: no admitted sum over kinds exists. This arm is the
    /// resolving site's alone; choice bounds and costs still refuse it.
    fn source_counters(&self, object: &Ref, counter: Option<&CounterKind>) -> Result<(), KirError> {
        if !counter.is_some_and(CounterKind::admitted) {
            return unaudited("condition:counter_kind");
        }
        if *object != Ref::Source {
            return unaudited("condition:counter_object");
        }
        if self.env.context != Context::Triggered
            || self.env.source_zone != FunctioningZone::Battlefield
            || self.nested_trigger
        {
            return unaudited("condition:source_zone");
        }
        Ok(())
    }
}

/// CR 608.2c, 608.2h: the resolving frame's operand audits for
/// [`crate::kir::check_cond`].
impl ResolutionScope for Walk<'_, '_> {
    fn amount(&self, amount: &Amount, members: &[u32]) -> Result<(), KirError> {
        match amount {
            Amount::CountersOn { object, counter } => {
                self.source_counters(object, counter.as_ref())
            }
            _ => self.audit_control_amount(amount, members),
        }
    }

    fn membership(
        &self,
        player: &PlayerExpr,
        players: &PlayerExpr,
        negated: bool,
    ) -> Result<(), KirError> {
        fn always_present(walk: &Walk<'_, '_>, player: &PlayerExpr) -> bool {
            match player {
                PlayerExpr::Is {
                    who: Ref::Controller { .. } | Ref::BoundVar { .. },
                }
                | PlayerExpr::EachPlayer => true,
                PlayerExpr::Is {
                    who:
                        Ref::StepResult {
                            step,
                            role: StepRole::Player,
                        },
                } => {
                    walk.direct_sequence_member
                        && walk.player_group.is_none()
                        && walk
                            .steps
                            .get(*step as usize)
                            .and_then(Option::as_ref)
                            .is_some_and(|step| step.settled_group_movement)
                }
                PlayerExpr::OpponentsOf { player } => always_present(walk, player),
                // A filter can exclude its member when a read is absent.
                // Its input alone cannot prove the filtered membership.
                PlayerExpr::Where { .. } => false,
                PlayerExpr::Union { members } => members.iter().all(|p| always_present(walk, p)),
                _ => false,
            }
        }
        // CR 800.4j: a turn can continue without an active player. The
        // active-player set is then known and empty, so "not your turn"
        // is decidable. An absent target is a different read (CR 608.2b).
        let active = *player == PlayerExpr::active();
        // CR 608.2b: resolving required the sole mandatory target to be
        // legal. CR 603.2: a damage event retains the exact recipient.
        // Only a member testing its own exclusion needs these proofs.
        let member = matches!(player, PlayerExpr::Is { who: Ref::BoundVar { id } }
            if self.filter_members.last() == Some(id));
        let known_exclusion = member
            && match players {
                PlayerExpr::Is {
                    who: Ref::Target { slot: 0 },
                } => matches!(self.env.targets, [target] if !target.announcement.optional
                    && matches!(target.domain, TargetDomain::AnyPlayer | TargetDomain::OpponentPlayer)),
                PlayerExpr::Is {
                    who:
                        Ref::EventPlayer {
                            role: EventPlayerRole::DamagedPlayer | EventPlayerRole::DefendingPlayer,
                        },
                } => self.supplies_event_player(players),
                _ => false,
            };
        if negated
            && !known_exclusion
            && ((!active && !always_present(self, player)) || !always_present(self, players))
        {
            return unaudited("condition:negated_absent");
        }
        if !active {
            self.audit_evaluated_player(player)?;
        }
        self.audit_evaluated_player(players)
    }

    fn set(&self, set: &SetExpr) -> Result<(), KirError> {
        match set {
            // Audited with its producing step by the operand pass.
            SetExpr::Result { .. } => Ok(()),
            // CR 608.2c: a condition is read once, not per member, so no
            // member binds the candidate a move in its history names.
            SetExpr::Matching { filter, .. }
                if crate::kir::events::any_atom(filter, &|atom| {
                    matches!(atom, Atom::History { query, .. }
                        if matches!(query.event, HistoryEvent::Move { candidate: true, .. }))
                }) =>
            {
                scope("condition set reads no candidate history")
            }
            _ => self.audit_control_set(set),
        }
    }

    /// CR 400.7, 608.2h, 712.6a: an announced object, read as it is now or,
    /// once an earlier instruction moved it, as it last existed; the core
    /// reader reads exactly this (`engine::condition`).
    fn object(&self, object: &Ref, filter: &Pred) -> Result<(), KirError> {
        match object {
            // CR 108.4, 701.54e: the core reads the source permanent's
            // current facts, exact only for atoms that hold solely while it
            // remains on the battlefield (a designation, your control), in
            // any order. Anything else needs last-known facts (CR 608.2h).
            Ref::Source
                if self.env.source_zone == FunctioningZone::Battlefield
                    && !filter.0.is_empty()
                    && filter.0.iter().all(|atom| match atom {
                        Atom::Designated { .. } => true,
                        Atom::ControlledBy { player } => player.is_you(),
                        _ => false,
                    }) =>
            {
                Ok(())
            }
            // CR 603.12, 608.2h: condition_operands has proved the event
            // binds this object, read as it is now or as it last existed;
            // the core gives no answer for hidden facts (CR 406.3a).
            Ref::EventObject { role }
                if public_event_object(*role)
                    && crate::kir::condition::object_facts_pred(filter) =>
            {
                Ok(())
            }
            // CR 301.5, 303.4, 608.2h: the source permanent's host as it is now.
            Ref::AttachedTo
                if self.env.source_zone == FunctioningZone::Battlefield
                    && crate::kir::condition::object_facts_pred(filter) =>
            {
                Ok(())
            }
            Ref::Target { slot }
                if matches!(
                    self.domain(*slot)?,
                    TargetDomain::BattlefieldPermanent
                        | TargetDomain::ControlledBattlefieldPermanent
                        | TargetDomain::GraveyardCard { .. }
                        | TargetDomain::OwnGraveyardCard
                        | TargetDomain::OwnGraveyardCreatureCard
                ) && crate::kir::condition::object_facts_pred(filter) =>
            {
                Ok(())
            }
            _ => unaudited("resolving condition object"),
        }
    }

    /// CR 118.12: an earlier sibling of the innermost sequence that records
    /// its decision (`core` `kir::control`, `decide`).
    fn decision(&self, step: u32) -> Result<bool, KirError> {
        match self.decisions.get(step as usize) {
            Some(Some(guarded)) => Ok(*guarded),
            _ => scope("decision step does not precede its reader"),
        }
    }

    /// CR 603.4, 603.7: a delayed or reflexive ability has its own event.
    fn whole_declaration(&self) -> bool {
        self.env.context == Context::Triggered
            && !self.nested_trigger
            && (self.env.event).is_some_and(EventPattern::is_whole_declaration)
    }
}
