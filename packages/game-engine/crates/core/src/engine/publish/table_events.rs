//! One host advance's animation facts. Only a successful transaction can
//! project its private suffix, against the two handle maps at that boundary.
use crate::engine::*;
use VisibleTableEvent as Event;
use mtg_contracts::kir::EventAct;

mod facts;
mod library;

pub struct TableEvents {
    pub(in crate::engine) pending: Vec<Queued>,
    pub(in crate::engine) published: Seats<Vec<Event>>,
    /// CR 110.2: control changes core made since the last settled batch:
    /// object, previous and new controller. Never saved.
    pub(in crate::engine) controls: Vec<(ObjectId, PlayerId, PlayerId)>,
    /// CR 723.3c: creator, exile copy and prepared permanent, pending settlement.
    pub(in crate::engine) prepare_copies: Vec<(PlayerId, ObjectId, ObjectId)>,
    /// CR 401.4, 701.20e: who puts each of these cards somewhere, while the
    /// move that does is committed. Never saved.
    pub(in crate::engine) movers: Vec<(ObjectId, PlayerId)>,
    /// Batches being applied; never saved.
    open: u32,
}

/// A beat with the cause of the batch it settled in. A beat pushed outside
/// [`TableEvents::settled`] has none: its event stands on its own.
pub(in crate::engine) struct Queued {
    cause: Option<Arc<Settled>>,
    beat: Beat,
}

/// A batch's cause and, for mana made while a resolving object asks for a
/// payment, that object (CR 605.3a, 608.2g). Never saved.
struct Settled {
    cause: BatchCause,
    paid_for: Option<StackId>,
}

pub(in crate::engine) enum Exit {
    Resolved,
    Countered(StackId),
    Fizzled,
    Removed,
    Withdrawn,
}

pub(in crate::engine) enum Beat {
    PrivateOrder(Vec<Queued>),
    EffectStarted,
    /// CR 500.1: a turn's owner, number and round, and whether it is an extra
    /// turn.
    TurnBegan(PlayerId, u64, u64, bool),
    Skipped(turns::SkippedPart),
    Schedule(PlayerId, VisibleScheduleChange),
    Push(StackId),
    Resolving(StackId, Vec<PlayerId>),
    OptionalAnswered(
        PlayerId,
        bool,
        StackId,
        (Option<String>, Option<Quantity>),
        Option<PlayerId>,
    ),
    Depart(StackId, Exit, Option<Zone>, Option<ObjectId>),
    /// The seats shown the card as it moved and that card, whether it was
    /// sacrificed, the library place it went to when proven and who moved it.
    Move(
        Zone,
        Zone,
        ObjectId,
        ObjectId,
        Option<ZoneRedirect>,
        (Seats<bool>, ObjectId),
        bool,
        (Option<library::Place>, Option<PlayerId>),
    ),
    /// CR 701.6a: a stack object that can't be countered, and what tried.
    CounterFailed(StackId, StackId),
    /// CR 701.3a: a permanent and what it became attached to.
    Attached(ObjectId, AttachmentHost),
    /// CR 104.2b: the winner, and the winning effect's source with its zone.
    Won(PlayerId, Option<(ObjectId, Zone)>, Option<String>),
    /// CR 401.4: owner, end, count, each seat's already shown names, whether
    /// the owner's are in the order they chose, and who put them there.
    Placed(
        PlayerId,
        LibraryEnd,
        u32,
        Box<Seats<Vec<String>>>,
        bool,
        Option<PlayerId>,
    ),
    Shuffled(PlayerId),
    /// CR 701.26: one occurrence's permanents and their new status.
    Tap(Vec<ObjectId>, bool),
    /// CR 502.3: what the active player chose not to untap.
    KeptTapped(PlayerId, Vec<ObjectId>),
    Token(PlayerId, ObjectId),
    PrepareCopy(PlayerId, ObjectId, ObjectId),
    /// Who gave which mark to whom, or took it from them.
    Marked(PlayerId, AttachmentHost, Mark, bool),
    /// CR 702.170c.
    Plotted(PlayerId, ObjectId),
    Counters(CounterChange),
    Damage(Box<ActualDamage>, DamageKind),
    /// CR 615.1a: one hit's summed prevented amount, to that recipient.
    Prevented(Box<ActualDamage>, DamageKind),
    /// CR 701.8, 614.8: a permanent kept from destruction, and what kept it.
    Kept(ObjectId, Undestroyed),
    /// CR 110.2: object, previous and new controller.
    Control(ObjectId, PlayerId, PlayerId),
    /// CR 708.8, 701.27a.
    Face(ObjectId, mtg_view::VisibleFaceChange),
    /// CR 732.1.
    Ventured(PlayerId, mtg_contracts::dungeons::Dungeon),
    CompletedDungeon(PlayerId, mtg_contracts::dungeons::DungeonName),
    DayNight(mtg_contracts::kir::DayNight),
    Phased(Vec<ObjectId>, bool),
    /// CR 707.2: a resolved copy effect's recipient and the values it took.
    BecameCopy(ObjectId, CopiedValues),
    Draw(PlayerId),
    /// A life change, and whether an effect set the total (CR 119.5).
    Life(LifeChange, bool),
    /// CR 106.4: recipient, the adding ability's or spell's controller, its
    /// source with the zone it was in, and the mana by color.
    Mana(
        PlayerId,
        PlayerId,
        (ObjectId, Option<Zone>),
        Vec<VisibleAddedMana>,
    ),
    Reveal(Reveal),
    /// CR 701.23a.
    Searched(PlayerId, Vec<Zone>),
    /// CR 701.1: who completed the action, the objects it names and its number.
    Did(
        PlayerId,
        EventAct,
        Vec<ObjectId>,
        Option<u32>,
        Option<Box<Seats<Option<publish::StoredObjectHandle>>>>,
    ),
    PilesSeparated(PlayerId, kir::Shown, Vec<VisiblePile>),
    PileChosen(PlayerId, u8),
    /// Whether in secret, who chose, and what.
    ChoicesMade(bool, Vec<RevealedChoice>),
    /// The declaration, and the mana and life it cost.
    Attacks(
        Vec<(ObjectId, PlayerId, Option<ObjectId>)>,
        Option<VisibleDeclarationCost>,
    ),
    Blocks(Vec<(ObjectId, ObjectId)>, Option<VisibleDeclarationCost>),
    /// CR 800.4a: a player's owned objects outside the stack leave the game
    /// together, with the count of those that were on the battlefield.
    Left(PlayerId, Vec<(ObjectId, Zone)>, u32),
}

pub(in crate::engine) struct Reveal {
    audience: kir::Shown,
    player: PlayerId,
    from: Zone,
    cards: Vec<String>,
    source: Option<ObjectId>,
}

/// CR 119.5, 701.12a: commit the gains and losses that take players to a set
/// total, and mark each one that did exactly that. A replaced change, or any
/// other in the same batch, stays a gain or loss.
pub(in crate::engine) fn commit_set_life(
    txn: &mut RulesTxn,
    cause: BatchCause,
    group: EventGroup,
) -> Result<CommittedBatch, String> {
    let Some(from) = txn.table_events.as_ref().map(|e| e.pending.len()) else {
        return txn.commit_batch(cause, group);
    };
    let proposed = match &group {
        EventGroup::Occurrence { proposed } => std::slice::from_ref(proposed),
        EventGroup::Simultaneous { occurrences } => occurrences,
        _ => &[],
    };
    let mut set = Vec::new();
    for event in proposed {
        let (player, amount, gain) = match event {
            ProposedEvent::GainLife { player, amount } => (*player, amount, true),
            ProposedEvent::LoseLife { player, amount } => (*player, amount, false),
            _ => continue,
        };
        let previous = txn.state.rules.players[usize::from(player.0)].life.clone();
        let mut total = previous.clone();
        if gain {
            total.add(amount);
        } else {
            total.subtract(amount);
        }
        set.push((player, previous, total));
    }
    let batch = txn.commit_batch(cause, group)?;
    for queued in txn
        .table_events
        .iter_mut()
        .flat_map(|e| &mut e.pending[from..])
    {
        if let Beat::Life(life, mark) = &mut queued.beat {
            *mark = set.iter().any(|(player, previous, total)| {
                (life.player, &life.previous, &life.current) == (*player, previous, total)
            });
        }
    }
    Ok(batch)
}

/// CR 701.20a, 701.20e, 708.9: queue one reveal action of `player`'s
/// `cards` from `from`, in rules order, for the seats `audience` names. The
/// only constructor of [`Beat::Reveal`]; knowledge writes stay with callers.
pub(in crate::engine) fn push_reveal(
    txn: &mut RulesTxn,
    audience: kir::Shown,
    player: PlayerId,
    from: Zone,
    cards: &[ObjectId],
    source: Option<ObjectId>,
) -> Result<(), String> {
    if txn.table_events.is_none() || cards.is_empty() || audience == kir::Shown::Nobody {
        return Ok(());
    }
    let cards = cards
        .iter()
        .map(|id| Ok(txn.card_definition(id.card)?.oracle_id.clone()))
        .collect::<Result<_, String>>()?;
    if let Some(events) = &mut txn.table_events {
        events.push(Beat::Reveal(Reveal {
            audience,
            player,
            from,
            cards,
            source,
        }));
    }
    Ok(())
}

/// CR 701.23a: that `player` searches these zones is no secret.
pub(in crate::engine) fn push_search(
    txn: &mut RulesTxn,
    player: PlayerId,
    owners: &[PlayerId],
    zones: &[mtg_contracts::kir::SearchZone],
) {
    use mtg_contracts::kir::SearchZone;
    let zone = |owner, zone: &SearchZone| match zone {
        SearchZone::Library => Zone::Library { owner },
        SearchZone::Hand => Zone::Hand { owner },
        SearchZone::Graveyard => Zone::Graveyard { owner },
    };
    if let Some(events) = &mut txn.table_events {
        let searched = owners
            .iter()
            .flat_map(|&owner| zones.iter().map(move |z| zone(owner, z)));
        events.push(Beat::Searched(player, searched.collect()));
    }
}

/// CR 700.3a,c,d: keep each pile in look order, including an empty pile.
pub(in crate::engine) fn push_piles(
    txn: &mut RulesTxn,
    player: PlayerId,
    audience: kir::Shown,
    offered: &[ObjectId],
    chosen: &[ObjectId],
) -> Result<(), String> {
    if txn.table_events.is_none() {
        return Ok(());
    }
    let mut piles = vec![
        VisiblePile {
            count: 0,
            cards: Vec::new()
        };
        2
    ];
    for id in offered {
        let pile = &mut piles[usize::from(!chosen.contains(id))];
        // The decision already bounded the offered count to u32.
        pile.count += 1;
        pile.cards
            .push(txn.card_definition(id.card)?.oracle_id.clone());
    }
    if let Some(events) = &mut txn.table_events {
        events.push(Beat::PilesSeparated(player, audience, piles));
    }
    Ok(())
}

/// Tells every seat what players chose; objects show for themselves.
pub(in crate::engine) fn choices_made(
    txn: &mut RulesTxn,
    secretly: bool,
    answers: &[kir::ChoiceAnswer],
) {
    let choices = kept::choices_shown(answers);
    if let Some(events) = &mut txn.table_events
        && !choices.is_empty()
    {
        events.push(Beat::ChoicesMade(secretly, choices));
    }
}

impl TableEvents {
    pub(in crate::engine) fn new(seating: Seating) -> Self {
        Self {
            pending: vec![],
            published: seating.seats(|_| vec![]),
            controls: vec![],
            prepare_copies: vec![],
            movers: vec![],
            open: 0,
        }
    }

    pub(in crate::engine) fn push(&mut self, beat: Beat) {
        self.pending.push(Queued { cause: None, beat });
    }

    pub(in crate::engine) fn settled(
        &mut self,
        before: &RulesTxn,
        cause: &BatchCause,
        occurrences: &[OccurrenceResult],
        actuals: &[Vec<Actual>],
    ) {
        // CR 605.3a, 608.2g: mana made for a resolving object's payment,
        // read from the payment its mana ability resumes.
        let paid_for = matches!(
            cause,
            BatchCause::ManaActivation { .. } | BatchCause::TriggeredMana { .. }
        )
        .then(|| {
            frame::retained_effect_frame(&before.state.rules.frames, &before.state.rules.frame)
        })
        .and_then(|frame| match frame {
            Frame::Paying { payment } => match payment.for_ {
                PayFor::Step { stack, .. } => Some(stack),
                _ => None,
            },
            _ => None,
        });
        let mover = |object| {
            self.movers
                .iter()
                .find(|row| row.0 == object)
                .map(|row| row.1)
        };
        let batch = Arc::new(Settled {
            cause: cause.clone(),
            paid_for,
        });
        let mut push = |beat| {
            let cause = Some(Arc::clone(&batch));
            self.pending.push(Queued { cause, beat });
        };
        // CR 701.6a-b. Prevention leaves the target in place. Abilities
        // have a stack receipt but no movement facet.
        // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
        for occurrence in occurrences {
            if let ProposedEvent::CounterStackObject {
                target, countering, ..
            } = occurrence.proposed
                && occurrence.actual.stack.is_some()
            {
                if occurrence.actual.prevented {
                    push(Beat::CounterFailed(target, countering));
                    continue;
                }
                let movement = occurrence.actual.movement.as_ref();
                push(Beat::Depart(
                    target,
                    Exit::Countered(countering),
                    movement.map(|m| m.destination),
                    movement.map(|m| m.successor),
                ));
                self.settle_batch_controls(&batch, cause);
                return;
            }
        }
        // CR 508.1, 509.1: a declaration is its own event, before any
        // trigger it causes. Blocking by effect is not a declaration.
        for occurrence in occurrences {
            let paid = || facts::declaration_cost(before);
            if !occurrence.actual.attacks.is_empty() {
                push(Beat::Attacks(occurrence.actual.attacks.clone(), paid()));
            }
            if !occurrence.declared_blocks().is_empty() {
                push(Beat::Blocks(occurrence.declared_blocks().to_vec(), paid()));
            }
        }
        let spell = |object| {
            before
                .state
                .rules
                .stack
                .iter()
                .find(|s| s.kind.is_spell() && s.source == Some(object))
        };
        // CR 701.20a, 701.20e: an inspection shows a card until its body is
        // done, but never into a library. CR 708.9: every seat sees a face-down
        // permanent as it leaves, a library included; CR 401.4 hides only the
        // order, which `PrivateOrder` keeps.
        let shown = |m: &MoveOutcome| {
            let library = matches!(m.destination, Zone::Library { .. });
            let revealed = m.from == Zone::Battlefield && before.is_face_down(m.previous);
            before
                .seating()
                .seats(|seat| revealed || (!library && before.inspection_visible(seat, m.previous)))
        };
        // CR 800.4a: one departure is one event, before its stack objects
        // leave and before anything exiled after it.
        if let BatchCause::Departure { player } = cause {
            let members: Vec<_> = actuals
                .iter()
                .flatten()
                .flat_map(|actual| &actual.facets)
                .filter_map(|facet| match facet {
                    Facet::LeftGame { object, from, .. } if *from != Zone::Stack => {
                        Some((*object, *from))
                    }
                    _ => None,
                })
                .collect();
            if !members.is_empty() {
                let permanents = members
                    .iter()
                    .filter(|(_, from)| *from == Zone::Battlefield)
                    .count() as u32;
                push(Beat::Left(*player, members, permanents));
            }
        }
        for (facts, occurrence) in occurrences.iter().zip(actuals) {
            // CR 702.26b-c, 502.1: a status change in place, phasing out
            // before phasing in; 702.26g attachments are already members.
            let phased_in = facts.actual.turn.as_ref().map(|t| &t.phased_in);
            let phased_out: Vec<_> = facts.actual.phased.iter().map(|&(id, _)| id).collect();
            for (ids, out) in [(Some(&phased_out), true), (phased_in, false)] {
                if let Some(ids) = ids.filter(|ids| !ids.is_empty()) {
                    push(Beat::Phased(ids.clone(), out));
                }
            }
            // CR 702.140c: the spell becomes part of the creature.
            if let ProposedEvent::Mutate {
                object, spell: id, ..
            } = facts.proposed
                && let Some(entry) = spell(id)
            {
                let battlefield = Some(Zone::Battlefield);
                push(Beat::Depart(
                    entry.id,
                    Exit::Resolved,
                    battlefield,
                    Some(object),
                ));
            }
            // No facet records a created effect; this one changes what the
            // object is (CR 707.2).
            if let ProposedEvent::CreateEffect { effect } = &facts.proposed {
                if let ResolvedEffectKind::Copy { targets, values } = &effect.kind {
                    for target in targets {
                        push(Beat::BecameCopy(*target, values.clone()));
                    }
                } else if matches!(cause, BatchCause::Instruction { .. }) {
                    push(Beat::EffectStarted);
                }
            }
            match facts.proposed {
                ProposedEvent::Venture {
                    player,
                    destination,
                } => push(Beat::Ventured(player, destination)),
                ProposedEvent::CompleteDungeon { player, dungeon } => {
                    push(Beat::CompletedDungeon(player, dungeon))
                }
                ProposedEvent::Mark { holder, mark, by } => {
                    push(Beat::Marked(by, holder, mark, false))
                }
                ProposedEvent::Unmark { holder, mark, by } => {
                    push(Beat::Marked(by, holder, mark, true))
                }
                // A warped card's exile is told already.
                ProposedEvent::MarkExiled {
                    object,
                    designation: mtg_contracts::ExileDesignation::Plotted,
                    by,
                } => push(Beat::Plotted(by, object)),
                _ => {}
            }
            if let ProposedEvent::SetDayNight { to } = facts.proposed {
                push(Beat::DayNight(to));
            }
            if let ProposedEvent::ChangeFace { object, change, .. } = facts.proposed {
                push(Beat::Face(
                    object,
                    match change {
                        FaceChange::TurnUp => mtg_view::VisibleFaceChange::TurnedFaceUp,
                        FaceChange::TurnDown { .. } => mtg_view::VisibleFaceChange::TurnedFaceDown,
                        FaceChange::OtherPrintedFace => mtg_view::VisibleFaceChange::Transformed,
                    },
                ));
            }
            for beat in facts::beats(facts)
                .into_iter()
                .chain(library::beats(before, cause, facts, occurrence, mover))
            {
                push(beat);
            }
            // CR 120.4b-c: damage is dealt before it is processed into its
            // results (counters, life loss, lifelink) in the same occurrence.
            for actual in occurrence {
                if let Some(Facet::Damage { hit, kind, .. }) = actual.facet(FacetKind::Damage) {
                    push(Beat::Damage(hit.clone(), *kind));
                }
            }
            for actual in occurrence {
                if let Some(Facet::Draw {
                    player,
                    status: DrawStatus::Completed,
                }) = actual.facet(FacetKind::Draw)
                {
                    push(Beat::Draw(*player));
                    continue;
                }
                // CR 701.21a: the sacrifice and its move share one member.
                let sacrificed = matches!(
                    actual.facet(FacetKind::ZoneAction),
                    Some(Facet::ZoneAction(ZoneAction::Sacrifice { .. }))
                );
                for facet in &actual.facets {
                    let beat = match facet {
                        Facet::LeftGame {
                            from: Zone::Stack,
                            object,
                            ..
                        } => {
                            let Some(entry) = spell(*object) else {
                                continue;
                            };
                            Beat::Depart(entry.id, Exit::Removed, None, None)
                        }
                        Facet::Moved { change: m, .. } if m.from == Zone::Stack => {
                            let Some(entry) = spell(m.previous) else {
                                continue;
                            };
                            let outcome = match cause {
                                BatchCause::SpellCompletion { resolved: true, .. } => {
                                    Exit::Resolved
                                }
                                // CR 608.2b. A failed intervening condition applies only to abilities.
                                BatchCause::SpellCompletion {
                                    resolved: false, ..
                                } => Exit::Fizzled,
                                BatchCause::Instruction { stack_id, .. }
                                    if *stack_id == entry.id =>
                                {
                                    Exit::Resolved
                                }
                                _ => Exit::Removed,
                            };
                            Beat::Depart(entry.id, outcome, Some(m.destination), Some(m.successor))
                        }
                        // A cast from a hand or library links through its Pushed alone. One
                        // from a public zone (CR 400.2), face-down exile included, also
                        // publishes its move so every seat links the exiled card to the spell.
                        // CR 731.3: each card of a merged permanent moves from it.
                        // They were public, and CR 708.9 reveals a face-down one.
                        Facet::Moved { change: m, .. } if !m.components.is_empty() => {
                            let mut parts: Vec<_> = m.components.iter().collect();
                            // CR 731.3a: never the order chosen in a library.
                            if (parts.iter())
                                .any(|part| matches!(part.destination, Zone::Library { .. }))
                            {
                                parts.sort_by_key(|part| part.previous.card);
                            }
                            for part in parts {
                                let whole = part.destination == m.destination;
                                push(Beat::Move(
                                    m.from,
                                    part.destination,
                                    m.previous,
                                    part.successor,
                                    m.redirect.clone().filter(|_| whole),
                                    (before.seating().seats(|_| true), part.previous),
                                    sacrificed,
                                    (
                                        library::place(before, &facts.proposed, m)
                                            .filter(|_| whole),
                                        mover(m.previous),
                                    ),
                                ));
                            }
                            continue;
                        }
                        Facet::Moved { change: m, .. }
                            if m.destination != Zone::Stack
                                || !matches!(m.from, Zone::Hand { .. } | Zone::Library { .. }) =>
                        {
                            Beat::Move(
                                m.from,
                                m.destination,
                                m.previous,
                                m.successor,
                                m.redirect.clone(),
                                (shown(m), m.previous),
                                sacrificed,
                                (
                                    library::place(before, &facts.proposed, m),
                                    mover(m.previous),
                                ),
                            )
                        }
                        Facet::Entered {
                            object,
                            attached_to: Some(host),
                            ..
                        } => Beat::Attached(*object, *host),
                        Facet::Created { creator, .. } => {
                            let Some(id) = actual.entrant() else { continue };
                            Beat::Token(*creator, id)
                        }
                        Facet::Counters(c) if c.previous != c.current => Beat::Counters(c.clone()),
                        Facet::Life(l) if l.previous != l.current => Beat::Life(l.clone(), false),
                        Facet::ManaProduced {
                            recipient,
                            production,
                        } => {
                            let beat = facts::mana(before, cause, *recipient, production);
                            let Some(beat) = beat else { continue };
                            beat
                        }
                        // CR 701.17c: a milled card is found in the public zone
                        // it reached, which a replacement may have changed.
                        Facet::Mill { player, count } if *count > 0 => {
                            let milled = occurrence
                                .iter()
                                .filter_map(Actual::zone_change)
                                .filter(|m| m.from == Zone::Library { owner: *player })
                                .filter(|m| {
                                    !matches!(
                                        m.destination,
                                        Zone::Hand { .. } | Zone::Library { .. }
                                    )
                                })
                                .map(|m| m.successor)
                                .collect();
                            let count = *count as u32;
                            Beat::Did(*player, EventAct::Mills, milled, Some(count), None)
                        }
                        Facet::Did {
                            player,
                            action,
                            completion,
                        } => {
                            if action.row().told.is_none() {
                                continue;
                            }
                            // CR 701.22a, 701.22d: fewer than instructed when
                            // the library ran out.
                            let looked = (facts.actual.library.as_ref())
                                .filter(|_| *action == EventAct::Scries)
                                .map(|seen| (seen.top.len() + seen.bottom.len()) as u32);
                            // CR 701.50b, 707.10: read the resolving entry, including
                            // a copy, before it leaves the stack. Never retain handles.
                            let (named, receipt) = match completion.as_deref() {
                                Some(CompletedAction::Object { binding, .. }) => {
                                    let id = binding.participant.object;
                                    let row =
                                        before.entry(binding.origin.stack).ok().and_then(|entry| {
                                            entry
                                                .declaration
                                                .convoked_by
                                                .iter()
                                                .find(|row| row.object == id)
                                        });
                                    (Some(id), row.map(|row| Box::new(row.handles.clone())))
                                }
                                Some(CompletedAction::Paid { object, .. }) => {
                                    (Some(object.object), None)
                                }
                                Some(CompletedAction::Player { chosen, .. }) => (*chosen, None),
                                None => (None, None),
                            };
                            let named = named.into_iter().collect();
                            Beat::Did(*player, *action, named, looked, receipt)
                        }
                        _ => continue,
                    };
                    push(beat);
                }
            }
        }
        self.settle_batch_controls(&batch, cause);
    }

    /// CR 701.20a, 701.23: every seat was shown these cards by the search that
    /// has just put them where they are.
    pub(in crate::engine) fn name_moved(&mut self, cards: &[ObjectId]) {
        fn queued(rows: &mut [Queued], cards: &[ObjectId]) {
            for row in rows {
                match &mut row.beat {
                    Beat::PrivateOrder(group) => queued(group, cards),
                    Beat::Move(_, _, _, next, _, (shown, _), ..) if cards.contains(next) => {
                        shown.iter_mut().for_each(|seat| *seat = true);
                    }
                    _ => {}
                }
            }
        }
        queued(&mut self.pending, cards);
    }

    // CR 401.4, 402.3. A random bottom order is an ordered batch with one
    // settlement per card. Hide the order across those settlements as well
    // as within simultaneous groups. Separate instructions keep their order.
    pub(in crate::engine) fn finish_batch(&mut self, start: usize, group: &EventGroup) {
        // A simultaneous search result can be one child of an ordered
        // group that also shuffles the library.
        fn has_simultaneous(group: &EventGroup) -> bool {
            match group {
                EventGroup::Occurrence { .. } => false,
                EventGroup::Ordered { children } => children.iter().any(has_simultaneous),
                EventGroup::Simultaneous { .. } => true,
            }
        }
        library::unproven_after_shuffle(&mut self.pending[start..]);
        let private = |queued: &Queued| match &queued.beat {
            Beat::Move(_, Zone::Library { .. }, ..) => true,
            Beat::Move(Zone::Hand { .. } | Zone::Library { .. }, ..)
            | Beat::Move(_, Zone::Hand { .. }, ..) => has_simultaneous(group),
            _ => false,
        };
        if self.pending.len() > start + 1 && self.pending[start..].iter().any(private) {
            let group = self.pending.split_off(start);
            self.push(Beat::PrivateOrder(group));
        }
    }

    pub(in crate::engine) fn project(&mut self, before: &RulesTxn, after: &RulesTxn) {
        self.settle_controls();
        self.settle_survivors(after);
        let mut marked = self.published.map_ref(|_| None);
        for queued in self.pending.drain(..) {
            for (seat, (events, marked)) in self.published.iter_mut().zip(&mut marked).enumerate() {
                let viewer = PlayerId(seat as u8);
                if let Beat::PrivateOrder(group) = &queued.beat {
                    // CR 402.3. Use each viewer's already allocated handles, including
                    // ties and face-down arrivals. Never echo library or search order.
                    let mut rows: Vec<_> = group.iter().collect();
                    rows.sort_by_key(|row| match &row.beat {
                        Beat::Move(_, Zone::Library { .. }, id, ..) => {
                            before.object_handle_id(viewer, *id).ok()
                        }
                        Beat::Move(_, _, previous, next, ..) => after
                            .object_handle_id(viewer, *next)
                            .ok()
                            .or_else(|| before.object_handle_id(viewer, *previous).ok()),
                        Beat::Counters(CounterChange {
                            holder: CounterHolder::Object { object: id, .. },
                            ..
                        }) => after.object_handle_id(viewer, *id).ok(),
                        _ => None,
                    });
                    // Cards this seat has no handle for but was shown come first,
                    // by name.
                    rows.sort_by_cached_key(|row| match row.beat {
                        Beat::Move(_, _, previous, next, _, (shown, card), ..)
                            if shown[seat]
                                && after.object_handle_id(viewer, next).is_err()
                                && before.object_handle_id(viewer, previous).is_err() =>
                        {
                            after
                                .visible_ability_oracle_id(card)
                                .ok()
                                .map_or_else(String::new, str::to_owned)
                        }
                        _ => "~".into(),
                    });
                    // CR 701.17a, 701.24a: keyword actions and shuffles go last,
                    // after every move. The sort is stable.
                    rows.sort_by_key(|row| matches!(row.beat, Beat::Did(..) | Beat::Shuffled(_)));
                    for row in rows {
                        row.publish(before, after, viewer, events, marked);
                    }
                } else {
                    queued.publish(before, after, viewer, events, marked);
                }
            }
        }
    }
}

impl Queued {
    /// Append what `seat` sees of this beat. `marked` is the seat's last marker
    /// in this projection. Ordinary results are filtered first, so a seat that sees
    /// nothing is never told that something hidden happened.
    fn publish(
        &self,
        before: &RulesTxn,
        after: &RulesTxn,
        seat: PlayerId,
        events: &mut Vec<Event>,
        marked: &mut Option<VisibleBatchCause>,
    ) {
        let project = |settled: &Settled| {
            visible_cause(&settled.cause, settled.paid_for, |id| {
                let old = before.stack_handle_for(seat, id);
                old.or_else(|_| after.stack_handle_for(seat, id)).ok()
            })
        };
        // CR 611.2: every seat already sees every live effect. Only its
        // start can stand alone, never a hidden step of resolution. A reveal
        // can separate this effect from a previous result of the same cause.
        if matches!(self.beat, Beat::EffectStarted) {
            if let Some(cause @ VisibleBatchCause::Resolution { .. }) =
                self.cause.as_deref().map(project)
            {
                if !matches!(events.last(), Some(Event::Batch { cause: last }) if *last == cause) {
                    events.push(Event::Batch {
                        cause: cause.clone(),
                    });
                }
                *marked = Some(cause);
            }
            return;
        }
        let Some(event) = self.beat.visible(before, after, seat) else {
            return;
        };
        if let Some(cause) = &self.cause
            && !matches!(event, Event::Departed { .. })
        {
            let cause = project(cause);
            if marked.as_ref() != Some(&cause) {
                *marked = Some(cause.clone());
                events.push(Event::Batch { cause });
            }
        }
        if let Event::Drawn { player, .. } = &event
            && let Some(Event::Drawn {
                player: last,
                count,
            }) = events.last_mut()
            && player == last
        {
            count.add(&Quantity::from(1));
        } else {
            events.push(event);
        }
    }
}

/// The published cause of a batch. `stack` finds the seat's handle for a stack
/// object; a cause without one is `Other`, never a missing or wrong link.
fn visible_cause(
    cause: &BatchCause,
    paid_for: Option<StackId>,
    stack: impl Fn(StackId) -> Option<StackHandle>,
) -> VisibleBatchCause {
    use VisibleBatchCause as Cause;
    match *cause {
        BatchCause::ManaActivation { .. } | BatchCause::TriggeredMana { .. }
            if let Some(stack_id) = paid_for =>
        {
            stack(stack_id).map_or(Cause::Other, |stack| Cause::Resolution { stack })
        }
        BatchCause::Instruction { stack_id, .. }
        | BatchCause::InstructionDraw { stack_id, .. }
        | BatchCause::SpellCompletion { stack_id, .. } => {
            stack(stack_id).map_or(Cause::Other, |stack| Cause::Resolution { stack })
        }
        BatchCause::Payment { stack_id, .. } | BatchCause::AbilityActivation { stack_id, .. } => {
            stack(stack_id).map_or(Cause::Other, |stack| Cause::Cost { stack })
        }
        BatchCause::Combat => Cause::Combat,
        BatchCause::StateBased | BatchCause::DeathtouchCheck | BatchCause::CommanderReturn => {
            Cause::StateBased
        }
        BatchCause::UntapStep
        | BatchCause::DrawStep { .. }
        | BatchCause::PrecombatMainLore
        | BatchCause::Cleanup
        | BatchCause::TurnProgression => Cause::Turn,
        BatchCause::Setup
        | BatchCause::LinkedReturn
        | BatchCause::LandPlay { .. }
        | BatchCause::ManaActivation { .. }
        | BatchCause::TriggeredMana { .. }
        | BatchCause::Casting { .. }
        | BatchCause::CastReversal { .. }
        | BatchCause::Departure { .. }
        | BatchCause::SpecialAction { .. }
        | BatchCause::ControlReconciliation
        | BatchCause::RevealAsDrawn { .. }
        | BatchCause::DayNight
        | BatchCause::Fixture => Cause::Other,
    }
}

/// CR 400.2: permanents by the handles this seat has now or had, in handle
/// order; a face-down one stays unnamed and one without a handle drops.
fn permanents(
    before: &RulesTxn,
    after: &RulesTxn,
    seat: PlayerId,
    ids: &[ObjectId],
) -> Option<Vec<ObjectHandle>> {
    let mut objects: Vec<_> = ids
        .iter()
        .filter_map(|&id| {
            let new = after.object_handle_id(seat, id);
            new.or_else(|_| before.object_handle_id(seat, id)).ok()
        })
        .collect();
    objects.sort();
    (!objects.is_empty()).then(|| objects.into_iter().map(ObjectHandle::from).collect())
}

impl Beat {
    fn visible(&self, before: &RulesTxn, after: &RulesTxn, seat: PlayerId) -> Option<Event> {
        let old = |id| before.handle_for(seat, id).ok();
        let new = |id| after.handle_for(seat, id).ok();
        let stack = |id| before.stack_handle_for(seat, id).ok();
        // A hand handle is present only while this viewer can see the card.
        // Never link a move to a transient search or look into a library.
        let hidden = |zone| matches!(zone, Zone::Library { .. });
        Some(match *self {
            Self::PrivateOrder(_) | Self::EffectStarted => return None,
            Self::TurnBegan(player, number, round, extra) => Event::TurnBegan {
                player,
                number,
                round,
                extra,
            },
            Self::Skipped(turns::SkippedPart {
                player,
                what,
                source,
            }) => {
                let named = source
                    .and_then(|id| facts::source_names(before, after, seat, id, Zone::Battlefield));
                let (source, oracle_id) = named.unzip();
                Event::Skipped {
                    player,
                    what,
                    source,
                    oracle_id: oracle_id.flatten(),
                }
            }
            Self::Schedule(player, ref change) => Event::ScheduleChanged {
                player,
                change: change.clone(),
            },
            Self::Ventured(player, destination) => Event::Ventured {
                player,
                destination,
            },
            Self::CompletedDungeon(player, dungeon) => Event::CompletedDungeon { player, dungeon },
            Self::DayNight(to) => Event::DayNightChanged { to },
            Self::Push(id) => {
                let handle = after.stack_handle_for(seat, id).ok()?;
                let entry = after.entry(id).ok()?;
                let (spell, ability, triggered, copy) =
                    super::visibility::stack_identity(after, seat, entry).ok()?;
                Event::Pushed {
                    handle,
                    controller: entry.controller,
                    spell,
                    ability: ability.map(Box::new),
                    triggered: triggered.map(Box::new),
                    event_reads: super::visibility::event_reads(after, seat, entry),
                    copy,
                }
            }
            Self::Resolving(id, ref passed) => Event::Resolving {
                handle: stack(id)?,
                passed: passed.clone(),
            },
            Self::OptionalAnswered(player, accepted, id, (ref answer, ref number), only) => {
                if only.is_some_and(|viewer| viewer != seat) {
                    return None;
                }
                Event::OptionalAnswered {
                    answer: answer.clone(),
                    player,
                    accepted,
                    number: number.clone(),
                    source: stack(id),
                }
            }
            Self::Depart(id, ref exit, destination, next) => Event::Departed {
                handle: stack(id)?,
                outcome: match exit {
                    Exit::Resolved => VisibleStackOutcome::Resolved,
                    Exit::Countered(by) => VisibleStackOutcome::Countered { by: stack(*by)? },
                    Exit::Fizzled => VisibleStackOutcome::Fizzled,
                    Exit::Removed => VisibleStackOutcome::Removed,
                    Exit::Withdrawn => VisibleStackOutcome::Withdrawn,
                },
                destination,
                successor: next
                    .filter(|_| !destination.is_some_and(hidden))
                    .and_then(new),
            },
            Self::CounterFailed(id, by) => Event::CounterFailed {
                handle: stack(id)?,
                by: stack(by)?,
            },
            Self::Attached(id, host) => Event::Attached {
                object: new(id).or_else(|| old(id))?,
                to: match host {
                    AttachmentHost::Player { player } => PlayerTargetEntity::Player { player },
                    AttachmentHost::Object(object) => PlayerTargetEntity::Object {
                        object: new(object).or_else(|| old(object))?,
                    },
                },
            },
            Self::Won(player, source, ref oracle_id) => Event::GameWon {
                player,
                source: source
                    .and_then(|(id, zone)| facts::source_names(before, after, seat, id, zone))
                    .map(|(handle, _)| handle),
                oracle_id: oracle_id.clone(),
            },
            Self::Move(
                from,
                to,
                prev,
                next,
                ref redirect,
                (shown, card),
                sacrificed,
                (place, actor),
            ) => {
                let previous = old(prev).filter(|_| !hidden(from));
                let successor = new(next).filter(|_| !hidden(to));
                // The card that moved, read where it has left, so a face-down
                // permanent names its card and a plain token none.
                let oracle_id = shown[seat.0 as usize]
                    .then(|| after.visible_ability_oracle_id(card).ok())
                    .flatten()
                    .filter(|oracle| !oracle.is_empty())
                    .map(str::to_owned);
                if previous.is_none() && successor.is_none() && oracle_id.is_none() {
                    return None;
                }
                let (position, depth) = match place {
                    Some(library::Place::End(end)) => (Some(end), None),
                    Some(library::Place::Nth(depth)) => (None, Some(depth)),
                    None => (None, None),
                };
                Event::Moved {
                    from,
                    to,
                    previous,
                    successor,
                    oracle_id,
                    sacrificed,
                    replaced: redirect.as_ref().map(|r| VisibleMoveReplacement {
                        proposed: r.proposed_destination,
                        by: r
                            .applied
                            .iter()
                            .map(|key| move_reason(before, after, seat, key))
                            .collect(),
                    }),
                    position,
                    depth,
                    actor: actor.filter(|&actor| {
                        [from, to]
                            .into_iter()
                            .any(|zone| matches!(zone, Zone::Library { owner } if owner != actor))
                    }),
                }
            }
            Self::Placed(owner, end, count, ref names, ordered, actor) => Event::LibraryPlaced {
                owner,
                end,
                count,
                cards: names[seat.0 as usize].clone(),
                ordered: ordered && seat == owner,
                actor: actor.filter(|&actor| actor != owner),
            },
            Self::Shuffled(player) => Event::Shuffled { player },
            Self::Tap(ref ids, tapped) => Event::TapChanged {
                objects: permanents(before, after, seat, ids)?,
                tapped,
            },
            Self::KeptTapped(player, ref ids) => Event::KeptTapped {
                player,
                objects: permanents(before, after, seat, ids)?,
            },
            // CR 708.2: face-down values, its own or copied, have no name.
            Self::Token(creator, id) => Event::TokenCreated {
                creator,
                object: new(id)?,
                name: (after.copiable_definition(id).ok())
                    .map(|values| values.name.clone())
                    .filter(|name| !name.is_empty()),
            },
            Self::PrepareCopy(creator, id, source) => Event::PrepareCopyCreated {
                creator,
                object: new(id)?,
                source: new(source)?,
            },
            Self::Marked(player, holder, mark, lost) => Event::Marked {
                lost,
                player,
                holder: match holder {
                    AttachmentHost::Player { player } => PlayerTargetEntity::Player { player },
                    AttachmentHost::Object(object) => PlayerTargetEntity::Object {
                        object: new(object).or_else(|| old(object))?,
                    },
                },
                mark,
            },
            Self::Plotted(player, id) => Event::Plotted {
                player,
                object: new(id).or_else(|| old(id))?,
            },
            Self::Counters(ref c) => Event::CountersChanged {
                holder: match c.holder {
                    CounterHolder::Player { player } => PlayerTargetEntity::Player { player },
                    CounterHolder::Object { object, .. } => PlayerTargetEntity::Object {
                        object: new(object).or_else(|| old(object))?,
                    },
                },
                counter: c.counter.name(),
                previous: c.previous.clone(),
                current: c.current.clone(),
            },
            // CR 120.4b, 400.2: a source is named only from a public zone, by
            // the handle the seat has now or had before. Its card is read from
            // the state that gave the handle, never for a face-down one (708.2).
            Self::Damage(ref hit, kind) => {
                let (source, oracle_id, recipient) = facts::hit_names(before, after, seat, hit)?;
                Event::DamageDealt {
                    source,
                    oracle_id,
                    controller: hit.controller,
                    recipient,
                    amount: hit.amount.clone(),
                    combat: kind == DamageKind::Combat,
                }
            }
            Self::Prevented(ref hit, kind) => {
                let (source, oracle_id, recipient) = facts::hit_names(before, after, seat, hit)?;
                Event::DamagePrevented {
                    source,
                    oracle_id,
                    controller: hit.controller,
                    recipient,
                    amount: hit.amount.clone(),
                    combat: kind == DamageKind::Combat,
                }
            }
            Self::Kept(object, by) => return facts::kept(before, after, seat, object, by),
            // CR 110.2, 400.2: by the handle this seat has now or had; one
            // without a handle drops.
            Self::Control(object, previous, controller) => Event::ControlChanged {
                object: new(object).or_else(|| old(object))?,
                previous,
                controller,
            },
            Self::Face(object, change) => Event::FaceChanged {
                object: new(object).or_else(|| old(object))?,
                change,
            },
            // CR 400.2: phasing happens on the battlefield, so every seat
            // reads it; a member with no handle is dropped.
            Self::Phased(ref ids, out) => {
                let objects: Vec<_> = ids
                    .iter()
                    .filter_map(|&id| new(id).or_else(|| old(id)))
                    .collect();
                match (objects.is_empty(), out) {
                    (true, _) => return None,
                    (false, true) => Event::PhasedOut { objects },
                    (false, false) => Event::PhasedIn { objects },
                }
            }
            Self::BecameCopy(id, ref values) => Event::BecameCopy {
                object: new(id).or_else(|| old(id))?,
                copied_oracle_id: after.copied_name(seat, id, values).ok()?,
            },
            Self::Draw(player) => Event::Drawn {
                player,
                count: 1.into(),
            },
            Self::Life(ref l, set) => Event::LifeChanged {
                player: l.player,
                previous: l.previous.clone(),
                current: l.current.clone(),
                set,
            },
            Self::Mana(player, controller, (id, zone), ref mana) => {
                let named =
                    zone.and_then(|zone| facts::source_names(before, after, seat, id, zone));
                let (source, oracle_id) = named.unzip();
                Event::ManaAdded {
                    player,
                    controller,
                    source,
                    oracle_id: oracle_id.flatten(),
                    mana: mana.clone(),
                }
            }
            // A row missing any handle is dropped whole; an empty event is not
            // sent. The planeswalker follows view.combat's filter.
            Self::Attacks(ref rows, ref paid) => {
                let removed = |attacker| {
                    after
                        .state
                        .rules
                        .combat
                        .iter()
                        .any(|a| a.attacker == attacker && a.defender_removed)
                };
                let attacks: Vec<_> = rows
                    .iter()
                    .filter_map(|&(attacker, defender, walker)| {
                        let shown = walker.filter(|&w| {
                            !removed(attacker) && after.is_battlefield_planeswalker(w)
                        });
                        Some(VisibleAttack {
                            attacker: new(attacker).or_else(|| old(attacker))?,
                            defender,
                            planeswalker: match shown {
                                Some(w) => Some(new(w).or_else(|| old(w))?),
                                None => None,
                            },
                        })
                    })
                    .collect();
                if attacks.is_empty() {
                    return None;
                }
                Event::AttackersDeclared {
                    attacks,
                    paid: paid.clone(),
                }
            }
            Self::Blocks(ref rows, ref paid) => {
                let blocks: Vec<_> = rows
                    .iter()
                    .filter_map(|&(blocker, attacker)| {
                        Some(VisibleBlock {
                            blocker: new(blocker).or_else(|| old(blocker))?,
                            attacker: new(attacker).or_else(|| old(attacker))?,
                        })
                    })
                    .collect();
                if blocks.is_empty() {
                    return None;
                }
                Event::BlockersDeclared {
                    blocks,
                    paid: paid.clone(),
                }
            }
            Self::PilesSeparated(player, audience, ref piles) => {
                let shown = audience == kir::Shown::All || audience == kir::Shown::Only(seat);
                let piles = piles
                    .iter()
                    .map(|pile| VisiblePile {
                        count: pile.count,
                        cards: if shown {
                            pile.cards.clone()
                        } else {
                            Vec::new()
                        },
                    })
                    .collect();
                Event::PilesSeparated { player, piles }
            }
            Self::PileChosen(player, pile) => Event::PileChosen { player, pile },
            Self::ChoicesMade(secretly, ref choices) => Event::ChoicesMade {
                secretly,
                choices: choices.clone(),
            },
            Self::Reveal(ref r) => {
                match r.audience {
                    kir::Shown::Nobody | kir::Shown::Own => return None,
                    // CR 701.20e: that a player looks is no secret; what they see is.
                    kir::Shown::Only(viewer) if viewer != seat => {
                        return Some(Event::LookedAt {
                            viewer,
                            player: r.player,
                            from: r.from,
                        });
                    }
                    kir::Shown::Only(_) | kir::Shown::All => {}
                }
                // A source is named by its handle outside a hidden zone: its
                // current object after the advance, else the object as it
                // stood before it. Never a hand or library handle.
                let public = |txn: &RulesTxn, id| {
                    txn.zone(id).is_some_and(|zone| {
                        !matches!(zone, Zone::Hand { .. } | Zone::Library { .. })
                    })
                };
                let source = r.source.and_then(|src| match after.object_id(src.card) {
                    Some(cur) if public(after, cur) => new(cur),
                    _ if public(before, src) => old(src),
                    _ => None,
                });
                Event::Revealed {
                    player: r.player,
                    from: r.from,
                    cards: r.cards.clone(),
                    source,
                    looked: matches!(r.audience, kir::Shown::Only(_)),
                }
            }
            Self::Searched(player, ref zones) => Event::Searched {
                player,
                zones: zones.clone(),
            },
            // CR 701.17a: in this seat's handle order, never the library's.
            Self::Did(player, act, ref ids, count, ref receipt) => {
                let mut objects: Vec<_> = ids
                    .iter()
                    .filter_map(|&id| {
                        let new = after.object_handle_id(seat, id);
                        new.or_else(|_| before.object_handle_id(seat, id))
                            .ok()
                            .or_else(|| receipt.as_ref()?[seat.0 as usize].as_ref())
                    })
                    .collect();
                objects.sort();
                Event::Did {
                    player,
                    act,
                    words: act.row().told.unwrap_or_default().into(),
                    count,
                    objects: objects.into_iter().map(ObjectHandle::from).collect(),
                }
            }
            // CR 402.3, 708.9: in this seat's handle order, never the rules
            // order (decklist position would tell face-down cards apart), and
            // never a library card or a hand card this seat could not see.
            Self::Left(player, ref members, permanents) => {
                let mut objects: Vec<_> = members
                    .iter()
                    .filter(|(_, from)| !hidden(*from))
                    .filter_map(|&(id, _)| {
                        Some((before.object_handle_id(seat, id).ok().cloned()?, old(id)?))
                    })
                    .collect();
                objects.sort_by(|a, b| a.0.cmp(&b.0));
                Event::PlayerLeft {
                    player,
                    objects: objects.into_iter().map(|(_, handle)| handle).collect(),
                    permanents,
                }
            }
        })
    }
}

/// CR 122.1h, 903.9b name their rule. An effect's source goes
/// through the decision wording's mapping and the viewer's handles.
fn move_reason(
    before: &RulesTxn,
    after: &RulesTxn,
    seat: PlayerId,
    key: &ReplacementKey,
) -> VisibleMoveReason {
    let effect = match *key {
        ReplacementKey::Rule { rule } => match rule {
            MoveRule::Finality => return VisibleMoveReason::Finality,
            MoveRule::Commander => return VisibleMoveReason::Commander,
            MoveRule::StackDeparture { .. }
            | MoveRule::Buyback { .. }
            | MoveRule::Inset { .. }
            | MoveRule::Rebound { .. } => None,
        },
        ReplacementKey::Effect { effect } => Some(effect),
    };
    VisibleMoveReason::Effect {
        source: effect.and_then(|effect| {
            after
                .effect_source_handle(seat, &effect)
                .or_else(|| before.effect_source_handle(seat, &effect))
        }),
    }
}
