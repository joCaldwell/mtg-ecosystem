//! Resolving condition and game-history auditing for KIR nodes.
use super::filter::Reading;
use super::numbers::{Counting, Read};
use super::*;
use crate::kir::condition::event_object;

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
                    atom => atom.parts().iter().for_each(|pred| named(pred, out)),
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
            HistoryEvent::Move { object: is, .. }
            | HistoryEvent::EnterGraveyard { card: is, .. }
            | HistoryEvent::LeaveGraveyard { card: is } => preds.push(is),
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
            HistoryEvent::Damage { source: is, .. }
            | HistoryEvent::ObjectDamage { other: is, .. } => preds.push(is),
            HistoryEvent::CountersChanged { holder, .. } => preds.push(holder),
            HistoryEvent::Sacrifice { object } => preds.push(object),
            HistoryEvent::Discard { card, .. } => preds.push(card),
            HistoryEvent::BecomeTarget { .. } => {
                self.reads.insert(Ref::Source);
            }
            HistoryEvent::Activate { .. }
            | HistoryEvent::Life { .. }
            | HistoryEvent::Draw {}
            | HistoryEvent::CreateToken {}
            | HistoryEvent::PlayLand {}
            | HistoryEvent::Acted { .. } => {}
        }
        for player in players {
            match player {
                HistoryPlayer::Controller | HistoryPlayer::Opponents => {
                    self.reads.insert(you);
                }
                HistoryPlayer::EventPlayer { role } => {
                    self.reads.insert(Ref::EventPlayer { role });
                }
                HistoryPlayer::EventParticipant => {
                    self.reads.insert(Ref::EventPlayer {
                        role: EventPlayerRole::Actor,
                    });
                }
                HistoryPlayer::Target { slot, member } => {
                    self.reads.insert(Ref::Target { slot, member });
                }
                HistoryPlayer::BoundVar { id } => {
                    self.reads.insert(Ref::BoundVar { id });
                }
                HistoryPlayer::Any | HistoryPlayer::CandidateController => {}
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
        if matches!(query.player, HistoryPlayer::Target { .. }) && candidate
            || query.player == HistoryPlayer::CandidateController && !candidate
            || matches!(query.player, HistoryPlayer::EventPlayer {role} if !self.env.event.is_some_and(|p| p.supplies_player(role)))
            || query.player == HistoryPlayer::EventParticipant
                && !(query.window == HistoryWindow::EventPrefix
                    && self
                        .env
                        .event
                        .is_some_and(|event| event.is(EventAct::Casts)))
        {
            return scope("history player role outside its context");
        }
        // CR 608.2h: a player filter or instruction must bind the participant.
        if let HistoryPlayer::BoundVar { id } = query.player
            && self.bound_kind(id) != Some(RefKind::Player)
        {
            return scope(format!("history player {id} is not bound as a player"));
        }
        match query.window {
            HistoryWindow::EventPrefix
                if !self
                    .env
                    .event
                    .is_some_and(|event| event.is(EventAct::Casts)) =>
            {
                scope("history prefix requires a cast event")
            }
            // CR 608.2h: an announced spell, on the stack or gone from it.
            HistoryWindow::CommittedCast if let Some(object) = query.named_cast() => {
                let spell = match object {
                    Ref::Target { slot, .. } => {
                        (self.target(slot)?.stack()).is_some_and(|sorts| !sorts.abilities())
                    }
                    // CR 400.7d: what the thing that entered was cast as.
                    _ => query.entry_cast() && self.env.event.is_some_and(EventPattern::enters),
                };
                match spell {
                    true => Ok(()),
                    false => scope("a named cast is an announced spell's"),
                }
            }
            // CR 400.7d, 601.2h: the cast of a trigger's event, or the one
            // that became its source.
            HistoryWindow::CommittedCast
                if self.env.context != Context::Spell
                    && !(query.cast_number()
                        && self.env.context == Context::Triggered
                        && self.env.event.is_some_and(|event| {
                            event.enters_itself() || event.is(EventAct::Casts)
                        }))
                    && !(query.paid_options().is_some()
                        && self.env.event.is_some_and(EventPattern::reads_own_payment)) =>
            {
                scope("committed cast history requires a spell invocation")
            }
            HistoryWindow::CastInProgress => scope("history window outside resolution"),
            _ => Ok(()),
        }
    }

    /// CR 608.2c: a resolving "if". This pass walks the operands for their
    /// references, scope and result steps; [`asked`] decides whether the step
    /// can answer it.
    pub(super) fn condition(&mut self, condition: &Cond) -> Result<(), KirError> {
        self.condition_operands(condition)?;
        if self.scan {
            return Ok(());
        }
        self.asks(condition)
    }

    fn condition_operands(&mut self, condition: &Cond) -> Result<(), KirError> {
        match condition {
            Cond::Compare { left, right, .. } => {
                self.amount(left)?;
                self.amount(right)
            }
            Cond::Exists { set } => self.tested_set(set),
            // CR 726.3: "you" or a domain; the holder is read from the game state.
            Cond::CompletedDungeon {
                player: players, ..
            }
            | Cond::Marked { players, .. }
                if self.scan =>
            {
                self.player(players)
            }
            Cond::CompletedDungeon { .. } | Cond::Marked { .. } => Ok(()),
            Cond::Past { of, .. } => {
                if self.scan {
                    self.past_reads.insert(*of);
                }
                Ok(())
            }
            Cond::Not { condition } => self.condition_operands(condition),
            Cond::All { conditions } => conditions
                .iter()
                .try_for_each(|c| self.condition_operands(c)),
            Cond::Satisfies { object, filter } => {
                let named = [RefKind::Object, RefKind::StackObject];
                self.expect(object, &named, "condition object")?;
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
            Cond::AsCast { index } => {
                self.out.as_cast.insert(*index);
                Ok(())
            }
            Cond::DeclaredAttackers { .. } => {
                self.reads_declaration = true;
                Ok(())
            }
            Cond::CurrentPhase { .. } | Cond::DayNight { .. } => Ok(()),
            Cond::ChoseWord { of, .. } => {
                self.expect(of, &[RefKind::Word], "chosen word").map(|_| ())
            }
        }
    }

    fn asks(&self, condition: &Cond) -> Result<(), KirError> {
        let read = Read::Question(Members::NONE);
        asked(&Counting { walk: self, read }, condition)
    }

    /// CR 608.2c: "otherwise" is a "not": its half needs a sure answer,
    /// unless it does nothing without the thing asked about.
    pub(super) fn otherwise(&self, condition: &Cond, half: &Node) -> Result<(), KirError> {
        if let Cond::Satisfies { object, .. } = condition
            && acts_only_on(half, object)
        {
            return Ok(());
        }
        let read = Read::Question(Members::NONE);
        denied(&Counting { walk: self, read }, condition)
    }

    /// CR 608.2h, 608.2k: whether the source's last known facts are kept for
    /// this step: those of a permanent whose own ability resolves. A delayed
    /// or reflexive ability's are not.
    fn keeps_source(&self) -> bool {
        matches!(self.env.context, Context::Triggered | Context::Activated)
            && self.env.source_zone == FunctioningZone::Battlefield
            && !self.nested_trigger
    }

    /// CR 608.2h: whether `object` is what `is` describes, as it is now or
    /// as it last was. An illegal target answers nothing, and what depends
    /// on it doesn't happen (CR 608.2b).
    pub(super) fn is_thing(&self, object: &Ref, is: &Pred) -> Result<Answer, KirError> {
        let battlefield = self.env.source_zone == FunctioningZone::Battlefield;
        let here = match object {
            Ref::Source if self.keeps_source() => FoundOn::PERMANENT,
            // CR 108.4, 701.54e: you control it, and it is what an effect
            // made it, only while it is there; so no last facts are asked.
            Ref::Source
                if battlefield
                    && is.0.iter().all(|atom| match atom {
                        Atom::Marked { .. } => true,
                        Atom::ControlledBy { player } => player.is_you(),
                        _ => false,
                    }) =>
            {
                FoundOn::PERMANENT
            }
            // CR 603.12, 406.3a: nothing is known of a hidden one.
            Ref::EventObject { role } => (self.env.event)
                .and_then(|event| event_object(event, *role))
                .unwrap_or(FoundOn::CARD),
            // CR 301.5, 303.4, 608.2h: the source permanent's host as it is.
            Ref::AttachedTo if battlefield => FoundOn::PERMANENT,
            // A player who may be a target instead is no thing to ask about.
            Ref::Target { slot, .. }
                if !matches!(
                    self.target(*slot)?.route(),
                    None | Some(TargetRoute::Entity | TargetRoute::Player)
                ) =>
            {
                match self.permanent_target(*slot)? {
                    true => FoundOn::PERMANENT,
                    false if self.target(*slot)?.stack().is_some() => FoundOn::SPELL,
                    false => FoundOn::CARD,
                }
            }
            // CR 608.2c: the one object an enclosing choice took.
            Ref::BoundVar { id } if self.single_vars.contains(id) => {
                FoundOn::PERMANENT.or(FoundOn::CARD)
            }
            // CR 601.2h, 701.21a: a sacrifice took a permanent as it was.
            Ref::Past {
                of: Past::Cost { .. },
                role: StepRole::Objects,
                side: Some(Side::Was),
            } if is.0.iter().all(|a| matches!(a, Atom::Marked { .. })) => FoundOn::PERMANENT,
            // CR 608.2h: a cost or an earlier step may have acted on either.
            Ref::Past {
                role: StepRole::Objects,
                ..
            } => FoundOn::PERMANENT.or(FoundOn::CARD),
            _ => return unaudited("resolving condition object"),
        };
        described(&Reading::of(self, here), is)?;
        // CR 608.2b,h: an action depending on an absent target or host
        // gets no answer, including under negation. A step may have done
        // nothing, but a saved single permanent has a known appearance.
        let kept = self.earlier_permanent(object)
            || *object == Ref::AttachedTo
                && self.keeps_source()
                && is.0.iter().all(|a| matches!(a, Atom::History { .. }));
        Ok(Answer::sure(
            kept || !matches!(
                object,
                Ref::AttachedTo
                    | Ref::Past {
                        of: Past::Step { .. },
                        ..
                    }
            ),
        ))
    }

    /// CR 102.1: whether a player is one of these. A player who may be
    /// missing makes the answer missing.
    pub(super) fn membership(
        &self,
        player: &PlayerExpr,
        players: &PlayerExpr,
    ) -> Result<Answer, KirError> {
        fn always_present(walk: &Walk<'_, '_>, player: &PlayerExpr) -> bool {
            match player {
                PlayerExpr::Is {
                    who: Ref::Controller { .. } | Ref::BoundVar { .. },
                }
                | PlayerExpr::EachPlayer => true,
                PlayerExpr::Is {
                    who:
                        Ref::Past {
                            of: Past::Step { id },
                            role: StepRole::Player,
                            ..
                        },
                } => {
                    walk.direct_sequence_member
                        && walk.player_group.is_none()
                        && walk.producer(*id).is_some_and(|step| step.settled_players)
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
                // CR 608.2b,h: the same proof covers the last controller
                // of a required target even after this effect moved it.
                PlayerExpr::ControllerOf {
                    object:
                        Ref::Target {
                            slot: 0,
                            member: None,
                        },
                } => matches!(self.env.targets, [target] if target.number.is_one()
                    && target.records_controller()),
                PlayerExpr::Is {
                    who: Ref::Target { slot: 0, .. },
                } => matches!(self.env.targets, [target] if target.number.is_one()
                    && target.is_player()),
                PlayerExpr::Is {
                    who:
                        Ref::EventPlayer {
                            role: EventPlayerRole::Other,
                        },
                } => self.supplies_event_player(players),
                _ => false,
            };
        let sure = known_exclusion
            || (active || always_present(self, player)) && always_present(self, players);
        if !active {
            self.names(player)?;
        }
        self.names(players)?;
        Ok(Answer::sure(sure))
    }

    /// CR 118.12: an earlier step that records its decision (`core`
    /// `kir::control`, `decide`).
    pub(super) fn decision(&self, of: Past) -> Result<bool, KirError> {
        match of {
            Past::Step { id } => self.kept_decision(id),
            _ => scope("only a step records a decision"),
        }
    }

    /// CR 603.4, 603.7: a delayed or reflexive ability has its own event.
    pub(super) fn whole_declaration(&self) -> bool {
        self.env.context == Context::Triggered
            && !self.nested_trigger
            && (self.env.event).is_some_and(EventPattern::is_whole_declaration)
    }
}

/// Whether `half` puts counters on `object` and does nothing else.
fn acts_only_on(half: &Node, object: &Ref) -> bool {
    let only = SetExpr::One { object: *object };
    matches!(half.verb(), Some(Verb::PutCounters { parts })
        if parts.iter().all(|part| part.on == only && part.amount.as_fixed().is_some()))
}
