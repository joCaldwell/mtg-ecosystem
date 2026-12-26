//! Evaluation of semantic history queries, event matchers, and turn-movement lookups.
use super::{
    HistoryAppearance, HistoryCastFacts, HistoryContext, HistoryFact, HistoryId, HistoryRecord,
    payments, times_paid,
};
#[cfg(feature = "testkit")]
use crate::engine::Game;
use crate::engine::publish::stored_history::StoredRow;
use crate::engine::{
    CardFace, Characteristics, Color, ObjectId, PaidOptions, Phase, PlayerId, Quantity, RulesTxn,
    StackInstance, StackKind, TriggerOccurrenceId, Zone, triggers,
};
use crate::query::Tri;
use mtg_contracts::ManaUnits;
use mtg_contracts::kir::{
    Atom, HistoryAggregate, HistoryCast, HistoryCombatRole, HistoryDamageRole, HistoryEvent,
    HistoryField, HistoryPhase, HistoryQuery, HistoryWindow, HistoryZone, Pred, Ref,
};
use std::collections::BTreeSet;

pub(super) fn entered_this_turn(txn: &RulesTxn, object: ObjectId) -> Result<bool, String> {
    let current = txn.current(object)?;
    Ok(current.present_on_battlefield()
        && current.battlefield_entry_turn == Some(txn.state.rules.turn.number))
}

pub(super) fn source_successor(
    txn: &RulesTxn,
    entry: &StackInstance,
) -> Result<Option<ObjectId>, String> {
    let source = entry.source_id()?;
    // CR 400.7j: the restored payment proves its cost's exile, the one move
    // to there an incarnation can make.
    if entry.kind.activated().is_some() {
        return Ok(txn.became(source));
    }
    let StackKind::Triggered {
        event: TriggerOccurrenceId::Batch(trigger),
        ..
    } = &entry.kind
    else {
        return Err("source successor outside a batch trigger".into());
    };
    let owner = txn.state.rules.cards[&source.card].owner;
    let Some(successor) = txn.graveyard(owner).iter().copied().find(|id| {
        id.card == source.card && source.incarnation.checked_add(1) == Some(id.incarnation)
    }) else {
        return Ok(None);
    };
    // The source incarnation's one move off the battlefield.
    let departure =
        txn.state
            .rules
            .history
            .records
            .iter()
            .find_map(|row| match (&row.id, &row.fact) {
                (
                    HistoryId::Actual(event),
                    HistoryFact::Moved {
                        from: Some(Zone::Battlefield),
                        to: Some(Zone::Graveyard { .. }),
                        appearance,
                        state_based,
                        ..
                    },
                ) if appearance.object.is_some_and(|prior| {
                    prior.card == source.card && prior.incarnation == source.incarnation
                }) =>
                {
                    let several = !appearance.merged.is_empty();
                    Some((event.occurrence.batch, *state_based, several))
                }
                _ => None,
            });
    Ok(match departure {
        // CR 731.3c: a merged permanent has several.
        Some((_, _, true)) => return Err("one successor of a merged permanent".into()),
        Some((batch, ..)) if batch == trigger.batch => Some(successor),
        Some((batch, true, _)) if batch > trigger.batch => Some(successor),
        _ => None,
    })
}

/// CR 702.33d: whether this cast paid one of the options asked about. A
/// keyword names options of another spell, read from the face it was cast as.
pub(super) fn cast_paid(
    txn: &RulesTxn,
    cast: &HistoryCastFacts,
    asked: &PaidOptions,
) -> Result<bool, String> {
    match asked {
        PaidOptions::Own(keys) => Ok(cast.paid_costs.iter().any(|row| row.option.is_any(keys))),
        PaidOptions::Keyword(_) if cast.paid_costs.is_empty() => Ok(false),
        PaidOptions::Keyword(keyword) => {
            let spell = cast.spell.object.ok_or("paid option of an unnamed spell")?;
            // A cast record names a card or a cast copy of one (CR 707.12), whose
            // own definition lists the options; a face-down cast pays none.
            let card = txn.physical_definition(spell.card)?;
            let face = card.face(spell.face).ok_or("missing cast face")?;
            Ok((cast.paid_costs.iter())
                .filter_map(|row| row.option.resolve(face))
                .any(|option| option.keyword == Some(*keyword)))
        }
    }
}

fn read_game_history(
    txn: &RulesTxn,
    query: &HistoryQuery,
    context: &HistoryContext<'_>,
) -> Result<Quantity, String> {
    let rules = &txn.state.rules;
    if *query == HistoryQuery::temptations() {
        return Ok(rules.players[usize::from(context.controller.0)]
            .temptations
            .clone());
    }
    // CR 903.8, 903.3d: one card's casts from the command zone, keyed
    // by card like the tax, whoever cast it.
    for (counted, object) in [
        (HistoryQuery::source_command_casts(), context.source),
        (HistoryQuery::event_command_casts(), context.event_spell),
    ] {
        if *query == counted {
            let card = object
                .ok_or("command casts read without their object")?
                .card;
            return Ok(rules.commanders.casts_of(card));
        }
    }
    if !query.command_zone_casts() {
        return Err("history game aggregate has no retained summary".into());
    }
    // CR 903.8: the game summary and the tax use the same keyed facts.
    Ok(rules.commanders.casts_from_command(context.controller))
}

pub(super) fn read_history(
    txn: &RulesTxn,
    query: &HistoryQuery,
    context: HistoryContext<'_>,
) -> Result<Quantity, String> {
    if query.event.binds_candidate() && context.candidate.is_none() {
        return Err("candidate history requires an object candidate".into());
    }
    // The checker admits a candidate move only as existence this turn.
    if let HistoryEvent::Move {
        candidate: true, ..
    } = &query.event
    {
        let candidate = context.candidate.ok_or("no candidate")?;
        let moved = match context.candidate_before {
            Some(before) => {
                before.zone == Zone::Battlefield
                    && before.battlefield_entry_turn == Some(txn.state.rules.turn.number)
            }
            None => txn.entered_this_turn(candidate)?,
        };
        return Ok(Quantity::from(i64::from(moved)));
    }
    let rules = &txn.state.rules;
    // CR 506.4, 508.4: neither a departed attacker nor an attack on
    // a planeswalker counts. A creature that entered attacking does.
    if query.aggregate == (HistoryAggregate::DistinctDefenders { current: true }) {
        let defenders = rules
            .combat
            .iter()
            .filter_map(|attack| {
                let crate::query::Attacked::Player(player) = attack.attacked() else {
                    return None;
                };
                let controller = txn.current(attack.attacker).ok()?.controller;
                context
                    .player_matches(query.player, controller)
                    .then_some(player)
            })
            .collect::<BTreeSet<_>>();
        return Ok(Quantity::from_u64(defenders.len() as u64));
    }
    // CR 305.3: only the active player can play a land.
    if query.event == (HistoryEvent::PlayLand {}) {
        let played = (rules.active).is_some_and(|one| context.player_matches(query.player, one));
        let lands = if played { rules.turn.lands_played } else { 0 };
        return Ok(Quantity::from(i64::from(lands)));
    }
    if query.window == HistoryWindow::Game {
        return read_game_history(txn, query, &context);
    }

    // CR 400.7d, 702.33d, 707.10: an entering permanent reads the
    // linked choices even for a spell copy. A copy still has no cast
    // or mana receipt. On the stack, read the copy's own choices.
    if let Some(paid) = query.paid_options()
        && *query == HistoryQuery::paid_cost(paid.clone())
        && let PaidOptions::Own(options) = paid
    {
        if let Some(entrant) = context.entrant {
            return Ok(i64::from(payments(txn, entrant, options, None)? > Quantity::zero()).into());
        }
        if let Some(entry) = context.cast.and_then(|id| txn.entry(id).ok())
            && txn.is_spell_copy(entry)
        {
            let paid = times_paid(entry.declaration.chosen(), options);
            return Ok(i64::from(paid > Quantity::zero()).into());
        }
    }

    let staged;
    let (records, turn, combat) = match query.window {
        HistoryWindow::CastInProgress => {
            let entry = context
                .staged_cast
                .ok_or("history requires an announced cast")?;
            let cast = txn.history_cast_facts(entry, ManaUnits::new(), false)?;
            staged = StoredRow::new(txn.history_record(
                HistoryId::Cast(entry.id),
                entry.controller,
                HistoryFact::Cast {
                    cast: Box::new(cast),
                },
            ));
            (std::slice::from_ref(&staged), staged.turn, None)
        }
        HistoryWindow::EventPrefix => {
            let anchor = context.event.ok_or("history requires an event position")?;
            let at = rules
                .history
                .records
                .iter()
                .rposition(|row| &row.id == anchor)
                .ok_or("history event position was not retained")?;
            (
                &rules.history.records[..=at],
                rules.history.records[at].turn,
                None,
            )
        }
        HistoryWindow::PreviousTurn => (
            &rules.history.records[..],
            rules.turn.number.saturating_sub(1),
            None,
        ),
        HistoryWindow::Combat => {
            let Some(combat) = rules.history.combat else {
                return Ok(Quantity::zero());
            };
            (&rules.history.records[..], rules.turn.number, Some(combat))
        }
        HistoryWindow::Turn | HistoryWindow::OwnLastTurn | HistoryWindow::CommittedCast => {
            (&rules.history.records[..], rules.turn.number, None)
        }
        HistoryWindow::Game => unreachable!("game summary handled above"),
    };

    let mut total = Quantity::zero();
    let mut defenders = BTreeSet::new();
    let mut participants = BTreeSet::new();
    let mut colors = BTreeSet::new();
    let mut counted = None;
    let mut spent = ManaUnits::new();
    for record in records {
        if query.window == HistoryWindow::CommittedCast {
            if !matches!(record.id, HistoryId::Cast(id) if Some(id) == context.cast) {
                continue;
            }
        } else if query.window == HistoryWindow::OwnLastTurn {
            if rules.history.last_turns.get(&record.player) != Some(&record.turn) {
                continue;
            }
        } else if record.turn != turn || combat.is_some_and(|id| record.combat != Some(id)) {
            continue;
        }
        if !context.player_matches(query.player, record.player)
            || !txn.history_matches(&query.event, record, &context)?
        {
            continue;
        }
        match &query.aggregate {
            HistoryAggregate::Exists {} => return Ok(1.into()),
            // CR 122.6: several players' one placement is a row each.
            HistoryAggregate::Count {} => {
                if counted.replace(&record.id) != Some(&record.id) {
                    total.add(&1.into());
                }
            }
            HistoryAggregate::Sum { field } => total.add(&record.field(*field)?),
            // CR 508.6, 608.2i, 800.4i: count whom the player declared
            // attacks against, including defenders who have since left.
            HistoryAggregate::DistinctDefenders { .. } => {
                if let HistoryFact::Declared {
                    defender: Some(player),
                    ..
                } = record.fact
                {
                    defenders.insert(player);
                }
            }
            // CR 400.7, 608.2i, 701.27: use the declared incarnation
            // even if it changed faces or left the battlefield.
            HistoryAggregate::DistinctParticipants {} => {
                let HistoryFact::Declared { participant, .. } = &record.fact else {
                    return Err("distinct participants read a non-declaration".into());
                };
                let object = participant.object.ok_or_else(|| {
                    format!(
                        "history declaration {:?} lacks a participant identity",
                        record.id
                    )
                })?;
                participants.insert((object.card, object.incarnation));
            }
            // CR 105.1, 105.2c: the five colours, not colorless.
            HistoryAggregate::Colors {} => {
                let HistoryFact::Cast { cast } = &record.fact else {
                    return Err("spent colours read a non-cast occurrence".into());
                };
                colors.extend(
                    (cast.spent.iter())
                        .map(|unit| unit.kind.color)
                        .filter(|color| *color != Color::C),
                );
            }
            HistoryAggregate::SameColor {} => {
                let HistoryFact::Cast { cast } = &record.fact else {
                    return Err("spent colours read a non-cast occurrence".into());
                };
                spent.add_all(&cast.spent);
            }
        }
    }
    Ok(match query.aggregate {
        HistoryAggregate::DistinctDefenders { .. } => Quantity::from_u64(defenders.len() as u64),
        HistoryAggregate::DistinctParticipants {} => Quantity::from_u64(participants.len() as u64),
        HistoryAggregate::Colors {} => Quantity::from_u64(colors.len() as u64),
        HistoryAggregate::SameColor {} => ([Color::W, Color::U, Color::B, Color::R, Color::G]
            .into_iter())
        .map(|color| spent.sum(|kind| kind.color == color))
        .max()
        .unwrap_or_default(),
        _ => total,
    })
}

// CR 701.27: transforming changes the face, not the incarnation.
fn same_incarnation(id: ObjectId) -> ObjectId {
    ObjectId {
        face: CardFace::Front,
        ..id
    }
}

fn matches_cast(
    txn: &RulesTxn,
    filter: &HistoryCast,
    record: &HistoryRecord,
    cast: &HistoryCastFacts,
    context: &HistoryContext<'_>,
    appearance_holds: &impl Fn(&Pred, &HistoryAppearance) -> bool,
) -> Result<bool, String> {
    let actor = record.player;
    let HistoryCast {
        from,
        not_from,
        spell,
        phase,
        own_turn,
        paid_cost,
        exclude_invocation,
        // The window reads that cast's record alone.
        of: _,
    } = filter;
    Ok(
        from.is_none_or(|zone| zone_matches(zone, Some(cast.from), actor))
            && not_from.is_none_or(|zone| !zone_matches(zone, Some(cast.from), actor))
            && phase.is_none_or(|phase| phase_matches(phase, cast.step.phase()))
            && (!own_turn || cast.active == actor)
            && match paid_cost {
                Some(asked) => cast_paid(txn, cast, asked)?,
                None => true,
            }
            && (!exclude_invocation
                || !matches!(record.id, HistoryId::Cast(id) if Some(id) == context.cast))
            && appearance_holds(spell, &cast.spell),
    )
}

fn matches_paired_combat_declaration(
    role: HistoryCombatRole,
    participant: &Pred,
    counterpart: &Pred,
    blocker: &HistoryAppearance,
    counterparts: &[HistoryAppearance],
    context: &HistoryContext<'_>,
    appearance_holds: &impl Fn(&Pred, &HistoryAppearance) -> bool,
) -> bool {
    // CR 400.7, 506.4, 509.1g–h: this is the committed pair.
    // The You Cannot Pass! ruling reads characteristics at declaration.
    // https://magic.wizards.com/en/news/feature/the-lord-of-the-rings-tales-of-middle-earth-release-notes
    let is_candidate = |appearance: &HistoryAppearance| {
        appearance.object.is_some()
            && appearance.object.map(same_incarnation) == context.candidate.map(same_incarnation)
            && appearance_holds(participant, appearance)
    };
    (matches!(role, HistoryCombatRole::Blocker | HistoryCombatRole::Either)
        && is_candidate(blocker)
        && counterparts
            .iter()
            .any(|attacker| appearance_holds(counterpart, attacker)))
        || (matches!(
            role,
            HistoryCombatRole::Attacker | HistoryCombatRole::Either
        ) && appearance_holds(counterpart, blocker)
            && counterparts.iter().any(is_candidate))
}

pub(super) fn history_matches(
    txn: &RulesTxn,
    event: &HistoryEvent,
    record: &HistoryRecord,
    context: &HistoryContext<'_>,
) -> Result<bool, String> {
    let actor = record.player;
    let identity = |r: &Ref| {
        (r == &Ref::Source)
            .then_some(context.source.map(same_incarnation))
            .flatten()
    };
    let characteristic = |atom: &Atom, characteristics: &Characteristics| {
        (atom.matches_characteristics(characteristics)).map_or(Tri::Unknown, Tri::from)
    };
    let holds = |filter: &Pred, object: Option<ObjectId>, characteristics: &Characteristics| {
        let object = object.map(same_incarnation);
        triggers::all_hold(filter, &|atom| {
            triggers::names(atom, object, &identity)
                .unwrap_or_else(|| characteristic(atom, characteristics))
        })
    };
    let appearance_holds = |filter: &Pred, appearance: &HistoryAppearance| {
        triggers::all_hold(filter, &|atom| match atom {
            Atom::Token => (appearance.token || txn.is_token_card(appearance.components())).into(),
            Atom::ControlledBy { .. } => (appearance.controller == context.controller).into(),
            Atom::Named { name } => appearance.names.contains(name).into(),
            Atom::Keyword { keyword } => appearance.keywords.contains(keyword).into(),
            Atom::ManaValue { cmp, value }
                if let HistoryFact::Cast { cast } = &record.fact
                    && let Some(n) = value.as_fixed() =>
            {
                crate::engine::condition::compare(&cast.mana_value, *cmp, n).into()
            }
            Atom::FaceUp => appearance.face_down.is_none().into(),
            Atom::FaceDown => appearance.face_down.is_some().into(),
            atom => triggers::names(atom, appearance.object.map(same_incarnation), &identity)
                .unwrap_or_else(|| characteristic(atom, &appearance.characteristics)),
        })
    };
    // CR 400.7: the very object, whatever it has become since.
    let is_candidate = |appearance: &HistoryAppearance| {
        appearance.object.is_some()
            && appearance.object.map(same_incarnation) == context.candidate.map(same_incarnation)
    };
    Ok(match (event, &record.fact) {
        (HistoryEvent::Cast { filter }, HistoryFact::Cast { cast }) => {
            matches_cast(txn, filter, record, cast, context, &appearance_holds)?
        }
        (HistoryEvent::Activate { from }, HistoryFact::Activated { from: actual, .. }) => {
            zone_matches(*from, Some(*actual), actor)
        }
        (
            HistoryEvent::Move {
                from,
                to,
                object,
                candidate: false,
            },
            HistoryFact::Moved {
                from: prior,
                to: current,
                appearance,
                ..
            },
        ) => {
            let reached = match (*to, *current) {
                (HistoryZone::YourHand, Some(Zone::Hand { owner }))
                | (HistoryZone::YourGraveyard, Some(Zone::Graveyard { owner })) => {
                    owner == context.controller
                }
                (to, current) => zone_matches(to, current, actor),
            };
            zone_matches(*from, *prior, actor) && reached && appearance_holds(object, appearance)
        }
        (
            HistoryEvent::EnterGraveyard {
                from,
                card,
                candidate,
            },
            HistoryFact::EnteredGraveyard {
                from: prior,
                card: facts,
            },
        ) => {
            (!candidate || is_candidate(facts))
                && zone_matches(*from, Some(*prior), actor)
                && appearance_holds(card, facts)
        }
        (HistoryEvent::LeaveGraveyard { card }, HistoryFact::LeftGraveyard { card: facts }) => {
            appearance_holds(card, facts)
        }
        (
            HistoryEvent::CombatDeclaration {
                role,
                participant,
                counterpart: Some(counterpart),
                candidate: true,
                ..
            },
            HistoryFact::Declared {
                role: HistoryCombatRole::Blocker,
                participant: blocker,
                counterparts,
                ..
            },
        ) => matches_paired_combat_declaration(
            *role,
            participant,
            counterpart,
            blocker,
            counterparts,
            context,
            &appearance_holds,
        ),
        (
            HistoryEvent::CombatDeclaration {
                role,
                participant,
                defender,
                counterpart: None,
                candidate,
            },
            HistoryFact::Declared {
                role: actual_role,
                participant: appearance,
                defender: attacked,
                ..
            },
        ) => {
            // CR 400.7: a candidate is the declared incarnation itself.
            (!candidate || is_candidate(appearance))
                && (*role == HistoryCombatRole::Either || role == actual_role)
                && defender.is_none_or(|selector| {
                    attacked.is_some_and(|player| context.player_matches(selector, player))
                })
                && appearance_holds(participant, appearance)
        }
        (
            HistoryEvent::ObjectDamage {
                candidate,
                other,
                kind,
                excess: beyond,
            },
            HistoryFact::ObjectDamaged {
                object,
                source,
                combat,
                excess,
                ..
            },
        ) => {
            let (asked, facts) = match candidate {
                HistoryDamageRole::Source => (source, object),
                HistoryDamageRole::Recipient => (object, source),
            };
            is_candidate(asked)
                && kind.admits(*combat)
                && (!beyond || excess.is_positive())
                && appearance_holds(other, facts)
        }
        (
            HistoryEvent::Damage {
                source,
                kind,
                candidate,
            },
            HistoryFact::Damaged {
                source: facts,
                combat,
                ..
            },
        ) => {
            kind.admits(*combat)
                && (!candidate || is_candidate(facts))
                // CR 702.76a, 702.173a: as it dealt the damage.
                && triggers::all_hold(source, &|atom| match atom {
                    Atom::ControlledBy { .. } => (facts.controller == context.controller).into(),
                    Atom::CommanderOf { .. } => {
                        (facts.commander || txn.commander_of(facts.components()).is_some()).into()
                    }
                    Atom::SharesValue { .. } => (context.spell)
                        .is_some_and(|spell| {
                            let mut types = triggers::CreatureTypeSet::default();
                            types.add(spell);
                            types.shared_by(&facts.characteristics)
                        })
                        .into(),
                    atom => triggers::names(atom, facts.object.map(same_incarnation), &identity)
                        .unwrap_or_else(|| characteristic(atom, &facts.characteristics)),
                })
        }
        (HistoryEvent::Life { gain }, HistoryFact::Life { gain: actual, .. }) => gain == actual,
        (HistoryEvent::Draw {}, HistoryFact::Drew {})
        | (HistoryEvent::CreateToken {}, HistoryFact::CreatedToken {}) => true,
        (
            HistoryEvent::Discard { cycled, card },
            HistoryFact::Discarded {
                cycled: actual,
                card: became,
            },
        ) => {
            (!cycled || *actual)
                && (card.is_empty()
                    || match became {
                        Some(became) if card.reads_characteristics() => {
                            let printed = txn.physical_definition(became.card)?;
                            holds(card, Some(*became), &printed.characteristics)
                        }
                        Some(became) => {
                            Some(same_incarnation(*became)) == context.source.map(same_incarnation)
                        }
                        None => false,
                    })
        }
        (HistoryEvent::Acted { act }, HistoryFact::Did { action, .. }) => act == action,
        // CR 122.1, 608.2i: the holder as it was just after the placement;
        // a player holding counters is no permanent.
        (
            HistoryEvent::CountersChanged { holder, counter },
            HistoryFact::CountersChanged {
                holder: Some(facts),
                change,
                ..
            },
        ) => {
            facts.zone == Zone::Battlefield
                && (counter.as_ref()).is_none_or(|counter| *counter == change.counter)
                && holds(holder, Some(facts.object), &facts.characteristics)
        }
        (HistoryEvent::BecomeTarget { of }, HistoryFact::Targeted { objects, spell }) => {
            of.matches(*spell)
                && context.source.is_some_and(|source| {
                    let source = same_incarnation(source);
                    objects.iter().any(|&id| same_incarnation(id) == source)
                })
        }
        // CR 701.21a, 608.2h: the permanent as it last existed on the
        // battlefield.
        (HistoryEvent::Sacrifice { object }, HistoryFact::Sacrificed { appearance }) => {
            appearance_holds(object, appearance)
        }
        _ => false,
    })
}

#[cfg(feature = "testkit")]
impl Game {
    /// A history amount as a condition `controller` controls reads it.
    pub fn read_controller_history(
        &self,
        query: &HistoryQuery,
        controller: PlayerId,
    ) -> Result<Quantity, String> {
        self.read_history(query, HistoryContext::for_controller(controller))
    }
}

impl HistoryRecord {
    fn field(&self, field: HistoryField) -> Result<Quantity, String> {
        match (field, &self.fact) {
            (
                HistoryField::Amount {},
                HistoryFact::Life { amount, .. }
                | HistoryFact::Damaged { amount, .. }
                | HistoryFact::ObjectDamaged { amount, .. },
            ) => Ok(amount.clone()),
            (HistoryField::ManaValue {}, HistoryFact::Cast { cast }) => Ok(cast.mana_value.clone()),
            (HistoryField::Power {}, HistoryFact::Declared { participant, .. }) => Ok(participant
                .characteristics
                .power
                .clone()
                .unwrap_or_default()),
            (HistoryField::ManaSpent { test }, HistoryFact::Cast { cast }) => {
                Ok(cast.spent.sum(|kind| test.admits(kind)))
            }
            _ => Err("history occurrence has no selected numeric field".into()),
        }
    }
}

pub(in crate::engine) fn zone_matches(
    zone: HistoryZone,
    actual: Option<Zone>,
    actor: PlayerId,
) -> bool {
    match (zone, actual) {
        (HistoryZone::Any, _)
        | (HistoryZone::Battlefield, Some(Zone::Battlefield))
        | (HistoryZone::Hand, Some(Zone::Hand { .. }))
        | (HistoryZone::Graveyard, Some(Zone::Graveyard { .. }))
        | (HistoryZone::Exile, Some(Zone::Exile))
        | (HistoryZone::Library, Some(Zone::Library { .. }))
        | (HistoryZone::Command, Some(Zone::Command { .. })) => true,
        (HistoryZone::OwnHand, Some(Zone::Hand { owner }))
        | (HistoryZone::OwnGraveyard, Some(Zone::Graveyard { owner })) => owner == actor,
        _ => false,
    }
}

fn phase_matches(phase: HistoryPhase, actual: Phase) -> bool {
    matches!(
        (phase, actual),
        (HistoryPhase::Beginning, Phase::Beginning)
            | (
                HistoryPhase::PrecombatMain | HistoryPhase::Main,
                Phase::PrecombatMain
            )
            | (
                HistoryPhase::PostcombatMain | HistoryPhase::Main,
                Phase::PostcombatMain
            )
            | (HistoryPhase::Combat, Phase::Combat)
            | (HistoryPhase::Ending, Phase::Ending)
    )
}
