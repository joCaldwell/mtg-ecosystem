//! A running game as a board it could have started from, and by type every
//! fact that board can't hold.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::BoardSubject as At;
use super::*;
use crate::engine::tokens::{
    IdentityForm, TokenIdentity, TokenTemplate, shown_copy_exceptions, token_copy_definition,
};
use copiable_identity::ValuesKey;
use mtg_contracts::kir::Until;
use mtg_contracts::{PrintedAbilities, RememberedFact};

/// `txn` as a board, in a main phase with an empty stack while a player has
/// priority. It shows every hidden zone, so only the host may ask, and it
/// changes nothing.
///
/// Two things have neither a field nor a [`DropKind`]: what happened earlier
/// this turn and last turn, with who has passed priority, and what each seat
/// has seen of hidden cards. A game that stopped on a fault is
/// [`NotNow::Deciding`]. An invalid state is the outer error.
pub fn export_board(txn: &RulesTxn) -> Result<Result<BoardExport, NotNow>, String> {
    let active = match ready(txn) {
        Ok(active) => active,
        Err(why) => return Ok(Err(why)),
    };
    let mut export = Export {
        txn,
        handles: handles(txn),
        dropped: vec![],
    };
    let mut board = export.board(active)?;
    let mut dropped = export.dropped;
    let seats = txn.live_players();
    renumber(&mut board, &mut dropped, &seats)?;
    Ok(Ok(BoardExport {
        board,
        seats,
        dropped,
    }))
}

/// Names every player on the board by their place among `seats`, the game's
/// seats it kept.
fn renumber(
    board: &mut BoardStart,
    dropped: &mut [BoardDrop],
    seats: &[PlayerId],
) -> Result<(), String> {
    let place = |seat: PlayerId| {
        let place = seats.iter().position(|kept| *kept == seat);
        let place = place.ok_or("the board names a player who left")?;
        Ok::<_, String>(PlayerId(place as u8))
    };
    let here = |seat: &mut PlayerId| place(*seat).map(|new| *seat = new);
    let BoardStart {
        seats: players,
        active,
        turn: _,
        round: _,
        step: _,
        lands_played: _,
        day_night: _,
        battlefield,
        unexplained: _,
    } = board;
    here(active)?;
    for BoardPlayer {
        life: _,
        starting_life: _,
        counters: _,
        mana: _,
        marks: _,
        ring_temptations: _,
        dungeon: _,
        completed: _,
        commanders,
        hand,
        library,
        graveyard,
        exile,
        command,
        unexplained: _,
    } in players
    {
        for commander in commanders {
            let damage = std::mem::take(&mut commander.damage).into_iter();
            let damage = damage.map(|(hit, amount)| Ok((place(hit)?, amount)));
            commander.damage = damage.collect::<Result<_, String>>()?;
        }
        for card in [hand, library, graveyard, exile, command]
            .into_iter()
            .flatten()
        {
            if let Some(BoardExile::OnAdventure { by: Some(by) }) = &mut card.exiled {
                here(by)?;
            }
        }
    }
    for permanent in battlefield {
        here(&mut permanent.owner)?;
        here(&mut permanent.controller)?;
        let marks = permanent.marks.iter().map(|mark| {
            let mut mark = *mark;
            mark.by.iter_mut().try_for_each(here)?;
            Ok(mark)
        });
        permanent.marks = marks.collect::<Result<_, String>>()?;
        if let Some(BoardHost::Player(player)) = &mut permanent.attached_to {
            here(player)?;
        }
        for answer in &mut permanent.remembered {
            if let VisibleAnswer::Player { player } = answer {
                here(player)?;
            }
        }
        let under = permanent.merged.iter_mut();
        under.map(|part| &mut part.owner).try_for_each(here)?;
    }
    for drop in dropped {
        if let At::Player(player) = &mut drop.at {
            here(player)?;
        }
    }
    Ok(())
}

/// Whether [`export_board`] would give a board now, or its reason not to: a
/// few field reads.
pub fn board_ready(txn: &RulesTxn) -> Result<(), NotNow> {
    ready(txn).map(|_| ())
}

/// The active player, once nothing is left to happen but a player's action.
fn ready(txn: &RulesTxn) -> Result<PlayerId, NotNow> {
    let rules = &txn.state.rules;
    if matches!(rules.frame, Frame::Finished { .. } | Frame::Draw) {
        return Err(NotNow::GameOver);
    }
    let active = rules.active.ok_or(NotNow::ActivePlayerLeft)?;
    if !txn.is_live(active) {
        return Err(NotNow::ActivePlayerLeft);
    }
    let main = [Phase::PrecombatMain, Phase::PostcombatMain];
    if !main.contains(&rules.turn.step.phase()) {
        return Err(NotNow::NotMainPhase);
    }
    if !rules.stack.is_empty() {
        return Err(NotNow::StackNotEmpty);
    }
    let settled = matches!(rules.frame, Frame::Priority)
        && rules.frames.is_empty()
        && rules.pending.is_none()
        && rules.pending_triggers.is_empty()
        && !(rules.pending_effects.iter())
            .any(|e| matches!(e.duration.until, Until::AsLongAs { .. }))
        && rules.pending_concessions.is_empty()
        && rules.linked_returns.is_empty()
        && rules.detached.is_empty()
        && rules.interrupted.is_empty();
    settled.then_some(active).ok_or(NotNow::Deciding)
}

/// CR 723.3c: a prepared permanent's copy, which `prepared` stands for.
fn prepare_copy(txn: &RulesTxn, object: &Object) -> bool {
    let token = txn.state.rules.tokens.get(&object.id.card);
    object.zone != Zone::Battlefield
        && token.is_some_and(|token| token.form() == IdentityForm::PrepareCopy)
}

/// A handle for each card and token: the one it started with, or a new one.
fn handles(txn: &RulesTxn) -> BTreeMap<CardId, BoardHandle> {
    let started = txn.prepared.loaded_board().map(|loaded| &loaded.cards);
    let taken: BTreeSet<_> = started.into_iter().flat_map(BTreeMap::keys).collect();
    let started = started.into_iter().flatten();
    let old: BTreeMap<_, _> = started.map(|(handle, card)| (*card, handle)).collect();
    let objects = txn.state.rules.objects.values();
    let objects = objects.filter(|object| !prepare_copy(txn, object));
    let cards = objects.flat_map(Object::components).map(|id| id.card);
    cards
        .map(|card| {
            let handle = old.get(&card).map(|handle| (*handle).clone());
            let handle = handle.unwrap_or_else(|| {
                let mut new = BoardHandle(format!("c{}", card.0));
                while taken.contains(&new) {
                    new.0.push('+');
                }
                new
            });
            (card, handle)
        })
        .collect()
}

struct Export<'t> {
    txn: &'t RulesTxn,
    handles: BTreeMap<CardId, BoardHandle>,
    dropped: Vec<BoardDrop>,
}

impl Export<'_> {
    fn drop_fact(&mut self, at: At, source: Option<String>, kind: DropKind) {
        self.dropped.push(BoardDrop { at, source, kind });
    }

    /// The board row of `id`, if that incarnation is still present.
    fn row(&self, id: ObjectId) -> Option<At> {
        let object = self.txn.state.rules.objects.get(&id.card)?;
        let present = object.id.incarnation == id.incarnation;
        let handle = self.handles.get(&object.top().card);
        Some(At::Card(handle.filter(|_| present)?.clone()))
    }

    fn player_row(&self, player: PlayerId) -> Option<At> {
        self.txn.is_live(player).then_some(At::Player(player))
    }

    /// The Oracle ID of `card`, of what a token copies, or of its maker.
    fn oracle_id(&self, card: CardId) -> Result<Option<String>, String> {
        let token = self.txn.state.rules.tokens.get(&card);
        match token.filter(|token| token.spec.copied_oracle_id().is_none()) {
            Some(token) => self.txn.token_creator_oracle_id(token),
            None => self.key_id(ValuesKey::printed(card, CardFace::Front)),
        }
    }

    fn key_id(&self, key: ValuesKey) -> Result<Option<String>, String> {
        self.txn.key_oracle_id(key)
    }

    fn board(&mut self, active: PlayerId) -> Result<BoardStart, String> {
        let txn = self.txn;
        let RulesTables {
            players,
            // Every card and token: `permanent` and `cards`.
            objects,
            turn,
            cold,
            // Read by `ready`, or empty once it passes.
            active: _,
            stack: _,
            frame: _,
            frames: _,
            pending: _,
            // The active player's own turn (CR 800.4j); who acts and has
            // passed is history.
            turn_owner: _,
            priority: _,
            passes: _,
            history: _,
            // Counters that only number what comes next.
            retained_auxiliary_charge: _,
            revision: _,
            rule_steps: _,
            room: _,
            timestamps: _,
            next_stack_id: _,
            next_batch_id: _,
            next_event_sequence: _,
        } = &*txn.state.rules;
        let ColdRules {
            turn_order,
            activation_uses,
            trigger_uses,
            action_uses,
            ability_uses,
            cast_uses,
            emblems,
            effects,
            pending_effects,
            day_night,
            // The next turn that begins sets it before anything reads it.
            previous_turn_owner: _,
            // By `player`.
            libraries: _,
            graveyards: _,
            commanders: _,
            // By `kind`, `delayed_triggers` and `linked_exile`.
            tokens: _,
            cards: _,
            resolution_triggers: _,
            linked_exile: _,
            // Read by `ready`, or empty once it passes.
            typed_fault: _,
            pending_triggers: _,
            pending_concessions: _,
            linked_returns: _,
            detached: _,
            replacement_bodies: _,
            interrupted: _,
            // The state-based check before priority clears these (CR 704.3).
            simultaneous_losses: _,
            losing_players: _,
            commander_returns: _,
            // Empty outside combat and cleanup.
            combat: _,
            combat_declared: _,
            combat_entrants: _,
            combat_defenders: _,
            assign_as_unblocked: _,
            damage_choices: _,
            defender_damage_choices: _,
            first_strike_participants: _,
            blocking_creatures: _,
            cleanup_repeat: _,
            // What pooled mana's rule names; that mana is dropped by kind.
            departed_facts: _,
            // The opening procedure's record, public records.
            match_state: _,
            random_outcomes: _,
            votes: _,
            // Counters that only number what comes next.
            next_effect_id: _,
            next_damage_transaction_id: _,
            next_random_outcome: _,
            next_vote: _,
            next_trigger_id: _,
        } = &**cold;
        let TurnState {
            number,
            round,
            step,
            lands_played,
            schedule,
            // Only its own delayed triggers read which extra turn it is.
            extra: _,
            // Nobody has priority while the turn is ending.
            ending: _,
            // A loaded board's turn starts with nothing skipped.
            skipped: _,
        } = &**turn;

        let mut permanents: Vec<_> = objects
            .values()
            .filter(|object| object.zone == Zone::Battlefield)
            .collect();
        permanents.sort_by_key(|object| (object.keyword_timestamp, object.keyword_rank));
        let battlefield = permanents
            .iter()
            .map(|object| self.permanent(object))
            .collect::<Result<Vec<_>, _>>()?;
        self.ability_order(&permanents)?;
        self.held(&permanents)?;
        let mut seats = vec![];
        for seat in txn.live_players() {
            seats.push(self.player(seat, &players[usize::from(seat.0)])?);
        }

        // A pending effect starts in a later turn (CR 611.2a).
        for effect in effects.iter().chain(&**pending_effects) {
            self.effect(effect)?;
        }
        self.delayed_triggers()?;
        self.linked_exile(&battlefield)?;
        for emblem in emblems {
            // CR 701.54c: `ring_temptations` stands for The Ring.
            if let (Some(face), Some(at)) = (emblem.source.face(), self.player_row(emblem.owner)) {
                let source = self.key_id(face)?;
                self.drop_fact(at, source, DropKind::Emblem);
            }
        }
        let mut used: BTreeSet<ObjectId> = (permanents.iter())
            .filter(|object| object.loyalty_used_turn == Some(*number))
            .map(|object| object.id)
            .collect();
        used.extend(activation_uses.iter().map(|used| used.source));
        used.extend(trigger_uses.iter().map(|used| used.source));
        used.extend(action_uses.iter().map(|used| used.source));
        used.extend(ability_uses.iter().map(|used| used.source));
        used.extend((cast_uses.iter().flatten()).filter_map(|used| used.limited.source.object()));
        for id in used {
            if let Some(at) = self.row(id) {
                let source = self.oracle_id(id.card)?;
                self.drop_fact(at, source, DropKind::UsedThisTurn);
            }
        }
        for _ in 0..lost_phases(*step, schedule) {
            self.drop_fact(At::Board, None, DropKind::AddedPhase);
        }
        if !turn_order.is_plain(active) {
            self.drop_fact(At::Board, None, DropKind::TurnOrder);
        }
        Ok(BoardStart {
            seats: Seats::from_vec(seats)?,
            active,
            turn: *number,
            round: *round,
            step: *step,
            lands_played: *lands_played,
            day_night: *day_night,
            battlefield,
            unexplained: vec![],
        })
    }

    fn player(&mut self, seat: PlayerId, facts: &Player) -> Result<BoardPlayer, String> {
        let txn = self.txn;
        let Player {
            marks,
            temptations,
            dungeon,
            completed,
            counters,
            life,
            mana,
            // `ready` tells what it is compared with (CR 702.30a).
            steps: _,
            speed_rose,
            // The check before priority reads it (CR 704.5b).
            failed_draw: _,
            // Live, by the caller.
            status: _,
            last_known: _,
        } = facts;
        for unit in mana {
            if unit.kind.rule.is_some() || !unit.kind.until.is_step() {
                self.drop_fact(At::Player(seat), None, DropKind::ManaRule);
            }
        }
        let mana = mana.only(|kind| kind.rule.is_none()).by_color();
        if *speed_rose == Some(txn.state.rules.turn.number) {
            self.drop_fact(At::Player(seat), None, DropKind::UsedThisTurn);
        }

        let rules = &txn.state.rules;
        let mut commanders = vec![];
        for (card, history) in &rules.commanders.records {
            let CommanderHistory {
                owner,
                // The card's own.
                color_identity: _,
                command_casts,
                combat_damage,
            } = history;
            if *owner != seat {
                continue;
            }
            let handle = self.handles.get(card).ok_or("commander has no handle")?;
            let mut damage = combat_damage.clone();
            damage.retain(|hit, amount| txn.is_live(*hit) && *amount > Quantity::zero());
            commanders.push(BoardCommander {
                card: handle.clone(),
                // CR 903.8: only its owner casts it from there.
                casts: command_casts.get(&seat).cloned().unwrap_or_default(),
                damage,
            });
        }
        let library = rules.libraries.get(&seat).into_iter().flatten();
        let library: Vec<_> = library.copied().collect();
        let graveyard = &rules.graveyards[usize::from(seat.0)];
        let graveyard: Vec<_> = graveyard.iter().map(|id| id.card).collect();
        let owned = |zone: Zone| -> Vec<CardId> {
            let objects = rules.objects.values().filter(|object| {
                let owner = rules.cards.get(&object.id.card).map(|card| card.owner);
                object.zone == zone && owner == Some(seat) && !prepare_copy(txn, object)
            });
            objects.map(|object| object.id.card).collect()
        };
        Ok(BoardPlayer {
            life: life.clone(),
            starting_life: txn.prepared.config.initial_life(seat),
            counters: counters.clone(),
            mana,
            marks: marks.clone(),
            ring_temptations: temptations.clone(),
            dungeon: *dungeon,
            completed: completed.clone(),
            commanders,
            hand: self.cards(owned(Zone::Hand { owner: seat }))?,
            library: self.cards(library)?,
            graveyard: self.cards(graveyard)?,
            exile: self.cards(owned(Zone::Exile))?,
            command: self.cards(owned(Zone::Command { owner: seat }))?,
            unexplained: vec![],
        })
    }

    fn cards(&mut self, cards: Vec<CardId>) -> Result<Vec<BoardCard>, String> {
        cards.into_iter().map(|card| self.card(card)).collect()
    }

    /// A card outside the battlefield. CR 400.7: it has no other status than
    /// its counters and how it was exiled; `permanent` names every field.
    fn card(&mut self, card: CardId) -> Result<BoardCard, String> {
        let rules = &self.txn.state.rules;
        let object = rules.objects.get(&card).ok_or("listed card is missing")?;
        let identity = rules.cards.get(&card).ok_or("card has no identity")?;
        let handle = self.handles.get(&card).ok_or("card has no handle")?.clone();
        let exiled = exile_status(self.txn, object, identity.owner);
        if exiled == Some(BoardExile::FaceDown) {
            let mut links = self.txn.exile_links();
            let link = links.find(|(_, exiled, _)| *exiled == object.id);
            let source = match link {
                Some((source, ..)) => self.oracle_id(source.card)?,
                None => None,
            };
            self.drop_fact(At::Card(handle.clone()), source, DropKind::FaceDownExile);
        }
        Ok(BoardCard {
            handle,
            oracle_id: identity.oracle_id.clone(),
            counters: counters(object),
            exiled,
            unexplained: vec![],
        })
    }

    fn permanent(&mut self, object: &Object) -> Result<BoardPermanent, String> {
        let txn = self.txn;
        let turn = txn.state.rules.turn.number;
        let Object {
            choices,
            phased_out,
            attached_to,
            battlefield_entry_turn,
            transforms,
            marked_damage,
            entered_with,
            attack_ready,
            id,
            controller,
            // By `held`.
            default_controller: _,
            marks,
            tapped,
            // By `counters`.
            plus_one_counters: _,
            loyalty_counters: _,
            counters: _,
            // The board's order; an attachment's time is its permanent's
            // (CR 613.7e).
            keyword_timestamp: _,
            keyword_rank: _,
            attachment_timestamp: _,
            // By `ability_order`.
            suspected_at: _,
            // What it dates is `entered_with`, dropped by kind.
            battlefield_entry_timestamp: _,
            // `attack_ready` tells it (CR 702.30a).
            control_upkeeps: _,
            // With the other uses this turn.
            loyalty_used_turn: _,
            // `RememberedPayment` stands for it.
            completion_costs: _,
            // `attached_to` tells it (CR 702.103f).
            bestowed: _,
            reconfigured: _,
            // By `component_face_down` and `components`.
            face_down: _,
            merged: _,
            // By `effective_copy` and `inexact_values`.
            copy: _,
            copy_ends: _,
            // The check before priority reads it (CR 704.5h).
            dealt_damage,
            deathtouch_damage: _,
            // Only a card in exile has them.
            exiled_face_down: _,
            exile_permission: _,
            zone: _,
        } = object;
        let top = object.top();
        let row = self.handles.get(&top.card).ok_or("no permanent handle")?;
        let at = At::Card(row.clone());
        let own_id = self.oracle_id(top.card)?;
        let copy = txn.effective_copy(object);
        let face_down = object.component_face_down();
        let mut inexact = self.inexact_values(object, copy)?;
        let mut asks = None;
        let mut entered: Vec<u32> = vec![];
        let mut memory = inspect::ExileMemory::default();
        let mut keeps_effect = false;
        let mut parts = vec![];
        let mut shown = vec![];
        for &part in object.components() {
            let first = part == *id;
            let handle = self.handles.get(&part.card).ok_or("no component handle")?;
            let handle = handle.clone();
            let part_id = self.oracle_id(part.card)?;
            // As if face up: a face-down permanent is still a card or a copy.
            let copied = copy_of(object, copy, part);
            let values = txn.copiable_values(copiable_identity::CopiableView::Fact {
                source: part,
                transforms: if first { *transforms } else { 0 },
                face_down: None,
                copy: copied,
                lock: Some(rooms::LockState::of(marks)),
            })?;
            let kind = self.kind(part, copied, &values)?;
            if inexact.is_none() {
                inexact = self.inexact_copy(part, copied, &values, &kind)?;
            }

            let face_down = face_down.filter(|_| first);
            let down = face_down.is_some();
            let back_face = !down && values.key().is_ok_and(|key| key.face() == CardFace::Back);
            // The row's text is the named card's, which a copy of a merged
            // permanent has more than (CR 702.140e, 731.2a).
            let named = named_definition(txn, &kind)?;
            let root = named.unwrap_or(values.definition);
            let face = match named {
                _ if down => crate::query::face_down_definition(),
                Some(_) => (root.back_face.as_deref())
                    .filter(|_| back_face)
                    .unwrap_or(root),
                None => values.current()?,
            };
            let copying = kind.copying().is_some();
            let card = inspect::Shown::of(root, face, copying, back_face, down);
            if first {
                asks = Some(card.entered);
                entered = card.entered.entry_choices().map(|c| c.link).collect();
            }
            let paid = |fact: &RememberedFact| {
                matches!(fact, RememberedFact::PaidCost | RememberedFact::X)
            };
            card.lasting.iter().for_each(|face| memory.read(face));
            let facts = card.lasting.iter().flat_map(|face| face.remembered_facts());
            let facts: BTreeSet<_> = facts.collect();
            keeps_effect |= facts.contains(&RememberedFact::Effect);
            shown.push(card);
            if facts.iter().any(paid) {
                let at = At::Card(handle.clone());
                self.drop_fact(at, part_id, DropKind::RememberedPayment);
            }
            if let Some(FaceDown::Turned | FaceDown::Listed(_)) = face_down {
                self.drop_fact(At::Card(handle.clone()), None, DropKind::FaceDownKind);
            }
            let owner = txn.state.rules.cards.get(&part.card);
            parts.push(BoardComponent {
                handle,
                kind,
                owner: owner.ok_or("permanent has no owner")?.owner,
                back_face,
                face_down: face_down.map(|down| match down {
                    FaceDown::Cast => BoardFaceDown::Morph,
                    FaceDown::Disguised => BoardFaceDown::Disguise,
                    FaceDown::Cloaked => BoardFaceDown::Cloak,
                    FaceDown::Manifested => BoardFaceDown::Manifest,
                    FaceDown::Turned | FaceDown::Listed(_) => BoardFaceDown::Unknown,
                }),
            });
        }
        // A copy's row can say only what its named card allows.
        let is_copy = |part: &BoardComponent| matches!(part.kind, BoardPermanentKind::Copy { .. });
        let copies = face_down.is_none() && parts.iter().any(is_copy);
        let mut inexact_mark = false;
        let kept_marks: Marks = (marks.iter().copied())
            .filter(|mark| {
                if mark.name == MarkName::Prepared
                    && phased_out.is_none()
                    && !self.has_prepare_copy(*id)
                {
                    return false;
                }
                let withheld = copies && !inspect::allowed(&shown, mark);
                inexact_mark |= withheld;
                // CR 800.4m: one a departed player gave lasts until their
                // turn would have begun.
                !withheld && mark.by.is_none_or(|giver| txn.is_live(giver))
            })
            .collect();
        // CR 702.103b: a bestowed Aura can be a copy of what never attaches.
        let not_attached = attached_to.is_some() && copies && !shown[0].face.attaches();
        if inexact_mark || not_attached {
            inexact = inexact.or(Some(None));
        }
        if let Some(source) = inexact {
            let source = source.or_else(|| own_id.clone());
            self.drop_fact(at.clone(), source, DropKind::CopiedValues);
        }
        let kept = txn.kept(object);
        let answers: Option<Vec<_>> = (entered.iter()).map(|&link| kept.shown(link)).collect();
        // The table of every name is read only for a name.
        let named = |answer: &VisibleAnswer| matches!(answer, VisibleAnswer::CardName { .. });
        let names = match answers.iter().flatten().any(named) {
            true => txn.nameable()?,
            false => Nameable {
                every: None,
                own: &txn.prepared.catalog,
            },
        };
        let remembered = answers
            .filter(|answers| asks.is_some_and(|face| kept::answers_all(face, answers, &names)))
            .unwrap_or_default();
        if choices.len() > remembered.len() {
            self.drop_fact(at.clone(), own_id.clone(), DropKind::RememberedChoice);
        }
        if !entered_with.is_empty() {
            self.drop_fact(at.clone(), own_id.clone(), DropKind::LastingEffect);
        }
        if marks
            .iter()
            .any(|mark| mark.by.is_some_and(|giver| !txn.is_live(giver)))
        {
            self.drop_fact(at, None, DropKind::TemporaryEffect);
        }
        let attached_to = match attached_to {
            Some(_) if not_attached || txn.lost_host(object) => None,
            None => None,
            Some(AttachmentHost::Player { player }) => Some(BoardHost::Player(*player)),
            Some(AttachmentHost::Object(host)) => match self.row(*host) {
                Some(At::Card(host)) => Some(BoardHost::Permanent(host)),
                _ => return Err("an attachment's host is not present".into()),
            },
        };
        let mut links = (memory.kind())
            .map(|until_leaves| self.exile_results(*id, &memory, until_leaves))
            .transpose()?
            .unwrap_or_default();
        let nothing_exiled = memory.kind().is_some() && links.is_empty();
        if let Some(partner) = self.txn.partner(*id)
            && id.card < partner.card
            && let Some(At::Card(other)) = self.row(partner)
        {
            links.push(BoardLink {
                kind: BoardLinkKind::Paired,
                other,
            });
        }
        for row in &self.txn.state.rules.linked_exile {
            if let linked_returns::LinkRow::On {
                kind: mtg_contracts::kir::LinkKind::Encoded,
                host,
                card,
                ..
            } = row
                && self
                    .txn
                    .linked_permanent(*host)
                    .is_some_and(|o| o.id == *id)
                && let Some(At::Card(other)) = self.row(*card)
            {
                links.push(BoardLink {
                    kind: BoardLinkKind::Encoded,
                    other,
                });
            }
        }
        let merged = parts.split_off(1);
        let BoardComponent {
            handle,
            kind,
            owner,
            back_face,
            face_down,
        } = parts.remove(0);
        Ok(BoardPermanent {
            handle,
            kind,
            owner,
            controller: *controller,
            entered_this_turn: *battlefield_entry_turn == Some(turn),
            ready: *attack_ready,
            tapped: *tapped,
            damage: marked_damage.clone(),
            dealt_damage: *dealt_damage,
            counters: counters(object),
            attached_to,
            marks: kept_marks,
            unknown_marks: vec![],
            back_face,
            face_down,
            phased_out: phased_out.is_some(),
            remembered,
            nothing_chosen: !entered.is_empty() && choices.is_empty(),
            // One that is running is dropped by its own kind.
            no_effect_running: keeps_effect,
            links,
            nothing_exiled,
            merged,
            unexplained: vec![],
        })
    }

    /// CR 607.2a, 610.3: the cards a board can say `source` exiled.
    fn exile_results(
        &self,
        source: ObjectId,
        memory: &inspect::ExileMemory,
        until_leaves: bool,
    ) -> Result<Vec<BoardLink>, String> {
        let txn = self.txn;
        let mut named = vec![];
        for (by, exiled, until) in txn.exile_links() {
            let its_own = by.card == source.card && by.incarnation == source.incarnation;
            if !its_own || until != until_leaves {
                continue;
            }
            let card = txn.state.rules.cards.get(&exiled.card);
            let owner = card.ok_or("exiled card has no identity")?.owner;
            let status = exile_status(txn, txn.current(exiled)?, owner);
            if memory.names(status, Some(txn.physical_definition(exiled.card)?))
                && let Some(At::Card(handle)) = self.row(exiled)
            {
                named.push(BoardLink {
                    kind: BoardLinkKind::Exiled,
                    other: handle,
                });
            }
        }
        Ok(named)
    }

    /// CR 723.3a, 723.3c: whether `source`'s mark still keeps a copy in
    /// exile. A merged permanent that phased in has the mark alone, which
    /// does nothing and which it can't be given again.
    fn has_prepare_copy(&self, source: ObjectId) -> bool {
        let rules = &self.txn.state.rules;
        rules.objects.values().any(|object| {
            let token = rules.tokens.get(&object.id.card);
            object.zone == Zone::Exile
                && token.and_then(TokenIdentity::prepare_source) == Some(source)
        })
    }

    /// CR 707.2: a card, a token with its own values, or a copy of either.
    fn kind(
        &self,
        part: ObjectId,
        copied: Option<&CopiedValues>,
        values: &copiable_identity::CopiableValues<'_, '_>,
    ) -> Result<BoardPermanentKind, String> {
        let rules = &self.txn.state.rules;
        let printed = |card: CardId| match rules.tokens.contains_key(&card) {
            true => None,
            false => rules.cards.get(&card).map(|card| card.oracle_id.clone()),
        };
        let own = printed(part.card);
        let origin = values.card.and_then(|card| rules.tokens.get(&card));
        let copied_id = match origin {
            Some(token) => token.spec.copied_oracle_id().map(str::to_owned),
            None => values.card.and_then(printed),
        };
        // CR 708.2: a copy of a face-down object has no name and no maker.
        let nameless = values.card.is_none() || values.current()?.name.is_empty();
        let of = match copied_id {
            Some(oracle_id) => BoardCopyOf::Card { oracle_id },
            None => {
                let maker = match origin.filter(|_| !nameless) {
                    Some(token) => self.txn.token_creator_oracle_id(token)?,
                    None => None,
                };
                // A copying card's text says what its exceptions changed.
                let mut values = *values;
                // CR 712.2: a double-faced token is told by its front face,
                // beside which face is up.
                if values.definition.transforms() {
                    values.face = CardFace::Front;
                }
                if own.is_some() {
                    values.changes = &[];
                }
                BoardCopyOf::Token(Box::new(token_facts(&values, maker)?))
            }
        };
        Ok(match (of, own) {
            (BoardCopyOf::Card { oracle_id }, Some(_)) if copied.is_none() => {
                BoardPermanentKind::Card { oracle_id }
            }
            (BoardCopyOf::Token(token), None) if !nameless => BoardPermanentKind::Token(token),
            (of, card) => BoardPermanentKind::Copy { of, card },
        })
    }

    /// Whether `object`'s values, as `copy` gives them, are not just its
    /// cards' own or stop being them, with what caused that, if it isn't the
    /// object itself.
    fn inexact_values(
        &self,
        object: &Object,
        mut copy: Option<&CopiedValues>,
    ) -> Result<Option<Option<String>>, String> {
        let rules = &self.txn.state.rules;
        let ending = rules.effects.iter().find(|effect| {
            matches!(&effect.kind, ResolvedEffectKind::Copy { targets, .. } if targets.contains(&object.id))
                && effect.duration.until != Until::Indefinite
        });
        if let Some(effect) = ending {
            return self
                .key_id(effect.origin.face_key().ok_or("missing copy face")?)
                .map(Some);
        }
        let mut inexact = object.copy_ends.is_some();
        for _ in 1..object.components().len() {
            // CR 613.7: a later copy effect took a merge's place.
            let Some(CopiedValues::Merged {
                host,
                gained,
                changes,
                ..
            }) = copy
            else {
                return Ok(Some(None));
            };
            copy = host.as_deref();
            inexact |= !gained.is_empty() || !changes.is_empty();
        }
        // CR 707.2: the first card entered as a copy.
        inexact |= !object.merged.is_empty() && copy.is_some();
        Ok(inexact.then_some(None))
    }

    /// Whether `part` is not just what `kind` says it is, with what caused
    /// that, if it isn't the part itself.
    fn inexact_copy(
        &self,
        part: ObjectId,
        copied: Option<&CopiedValues>,
        values: &copiable_identity::CopiableValues<'_, '_>,
        kind: &BoardPermanentKind,
    ) -> Result<Option<Option<String>>, String> {
        let rules = &self.txn.state.rules;
        let merged = |copy: &CopiedValues| matches!(copy, CopiedValues::Merged { .. });
        let own_token = rules.tokens.get(&part.card);
        let origin = values
            .card
            .and_then(|card| Some((card, rules.tokens.get(&card)?)));
        // CR 707.3: what the token it copies, or is, was made from.
        let made_from = match origin.map(|(_, token)| &token.spec) {
            Some(TokenTemplate::TokenCopy { original_copy, .. }) => original_copy.as_ref(),
            _ => None,
        };
        // CR 707.9a-b: what a copying card's own text adds is given with it.
        let given = match kind.copying() {
            Some(_) => copied_by(self.txn, part.card, ValuesKey::of_card(part))?,
            None => CopiedValues::plain(ValuesKey::of_card(part)),
        };
        let mut inexact = copied
            .is_some_and(|copy| copy.gained() != given.gained() || merged(copy))
            || made_from.is_some_and(|copy| !copy.gained().is_empty() || merged(copy));
        // A token's own row gives the facts its exceptions changed.
        if matches!(kind, BoardPermanentKind::Copy { .. }) {
            inexact |= copied.is_some_and(|copy| copy.changes() != given.changes());
            if let Some((card, _)) = origin {
                inexact |= !shown_copy_exceptions(self.txn, card, None, None)?.is_empty();
            }
        }
        // CR 707.8a: a board's token copy has every face of the card, which
        // a copy of a card that was itself a copy doesn't. CR 707.8: a card
        // that copied such a token has a face the token had alone.
        if let BoardPermanentKind::Copy { card, .. } = kind
            && let Some(printed) = named_definition(self.txn, kind)?
        {
            let (own, printed) = match card {
                None => (values.changed_definition(), Some(printed)),
                Some(_) => {
                    let face = values.key().ok().map(ValuesKey::face);
                    let printed = face.and_then(|face| printed.face(face));
                    (values.definition.clone(), printed)
                }
            };
            let own = token_copy_definition(&own, part.card);
            let same = |printed| own == token_copy_definition(printed, part.card);
            inexact |= !printed.is_some_and(same);
        }
        if !inexact {
            return Ok(None);
        }
        let maker = own_token.and_then(|token| token.origin.as_ref());
        maker
            .and_then(|o| o.key.face())
            .map_or(Ok(Some(None)), |key| self.key_id(key).map(Some))
    }

    /// CR 613.7: loading gives a keyword counter and what being suspected
    /// brings their permanent's time, and a
    /// card that grants from a graveyard one before every permanent's.
    fn ability_order(&mut self, permanents: &[&Object]) -> Result<(), String> {
        let is_keyword = |stack: &CounterStack| matches!(stack.kind, CounterKind::Keyword { .. });
        let grants = |object: &Object| {
            object.keyword_timestamp.is_some() && ability_layers::public_zone(object.zone).is_some()
        };
        let mut objects = self.txn.state.rules.objects.values();
        if !objects.any(|object| {
            grants(object)
                || object.suspected_at.is_some()
                || object.counters.iter().any(is_keyword)
        }) {
            return Ok(());
        }
        // The effects are dropped by their own kinds.
        let mut now = self.txn.fork();
        now.rules_mut().effects.clear();
        let mut loaded = now.fork();
        for object in loaded.rules_mut().objects.values_mut() {
            if grants(object) {
                // Times start at 1.
                object.keyword_timestamp = Some(0);
            }
            if let Some(time) = object.keyword_timestamp {
                object.suspected_at = object.suspected_at.map(|_| time);
                let counters = object.counters.iter_mut();
                counters
                    .filter(|stack| is_keyword(stack))
                    .for_each(|stack| stack.timestamp = time);
            }
        }
        for object in permanents {
            let keywords = |txn: &RulesTxn| -> Result<BTreeSet<_>, String> {
                Ok(txn.current_keywords(object.id)?.into_iter().collect())
            };
            let granted = now.granted_abilities(object.id, None)?;
            let then = loaded.granted_abilities(object.id, None)?;
            let same = granted.len() == then.len()
                && granted.iter().all(|ability| then.contains(ability))
                && keywords(&now)? == keywords(&loaded)?;
            if let (false, Some(at)) = (same, self.row(object.id)) {
                self.drop_fact(at, None, DropKind::AbilityOrder);
            }
        }
        Ok(())
    }

    /// CR 613.1b, 702.26: what would go to another player once loaded when
    /// nothing else holds it, or phase in at another time. A resolved control
    /// change is dropped by its own kind.
    fn held(&mut self, permanents: &[&Object]) -> Result<(), String> {
        let txn = self.txn;
        let rules = &txn.state.rules;
        let held = permanents.iter().map(|object| load::Held {
            id: object.id,
            owner: rules.cards[&object.id.card].owner,
            controller: object.controller,
            phased_out: object.phased_out.is_some(),
        });
        let held: Vec<_> = held.collect();
        let mut loaded = txn.fork();
        let state = loaded.rules_mut();
        state.effects.clear();
        for object in state.objects.values_mut() {
            if txn.lost_host(object) {
                object.attached_to = None;
                object.bestowed = false;
                object.reconfigured = false;
            }
        }
        load::load_held(&mut loaded, &held)?;
        for object in permanents {
            let Some(at) = self.row(object.id) else {
                continue;
            };
            let taken = rules.effects.iter().any(|effect| {
                let change = effect.kind.control_change();
                change.is_some_and(|change| change.targets.contains(&object.id))
            });
            let then = loaded.current(object.id)?.default_controller;
            if !taken && object.default_controller != then {
                let source = self.oracle_id(object.top().card)?;
                self.drop_fact(at.clone(), source, DropKind::LastingEffect);
            }
            if phases_in_with(txn, object.id)? != phases_in_with(&loaded, object.id)? {
                self.drop_fact(at, None, DropKind::PhaseIn);
            }
        }
        Ok(())
    }

    fn effect(&mut self, effect: &ResolvedEffect) -> Result<(), String> {
        let kind = match (&effect.kind, &effect.duration.until) {
            // By `inexact_copy`.
            (ResolvedEffectKind::Copy { .. }, _) => return Ok(()),
            // CR 611.2f: it has given what it gives.
            (
                ResolvedEffectKind::Rule {
                    spent_by: Some(_), ..
                },
                _,
            ) => return Ok(()),
            (ResolvedEffectKind::Permit { .. }, _) => DropKind::PlayPermission,
            (_, Until::AsLongAs { .. } | Until::Indefinite) => DropKind::LastingEffect,
            _ => DropKind::TemporaryEffect,
        };
        let source = effect
            .origin
            .face_key()
            .map(|key| self.key_id(key))
            .transpose()?
            .flatten();
        for at in self.affected(effect) {
            self.drop_fact(at, source.clone(), kind);
        }
        Ok(())
    }

    /// The objects an effect names, else its players, else the board.
    fn affected(&self, effect: &ResolvedEffect) -> Vec<At> {
        use ResolvedEffectKind as Kind;
        let players = |players: &[PlayerId]| -> Vec<At> {
            let rows = players.iter().map(|player| self.player_row(*player));
            rows.flatten().collect()
        };
        match (&*effect.kind.bound_objects(), &effect.kind) {
            // It names no card, only which ones may be played.
            ([], Kind::Permit { players: named, .. }) => players(named),
            (objects, Kind::Continuous { .. }) => {
                objects.iter().filter_map(|id| self.row(*id)).collect()
            }
            (objects @ [_, ..], _) => objects.iter().filter_map(|id| self.row(*id)).collect(),
            ([], kind) => match kind {
                Kind::Rule { bound, .. } if !bound.players.is_empty() => players(&bound.players),
                Kind::Replacement {
                    replacement, bound, ..
                } => match replacement.event.players().next() {
                    Some(who) => players(&effects::display::affected_players(
                        self.txn,
                        effect.origin.controller,
                        bound,
                        who,
                    )),
                    None => vec![At::Board],
                },
                _ => vec![At::Board],
            },
        }
    }

    fn delayed_triggers(&mut self) -> Result<(), String> {
        for key in self.txn.pending_delayed_triggers() {
            let (controller, _, _, _, captured) = self.txn.delayed_trigger_row(key)?;
            // The Ring's have no card.
            let source = match self.txn.resolution_trigger_key(key) {
                Ok(key) => self.key_id(key)?,
                Err(_) => None,
            };
            let mut rows: Vec<_> = captured.iter().filter_map(|id| self.row(*id)).collect();
            if rows.is_empty() {
                rows.extend(self.player_row(controller));
            }
            for at in rows {
                self.drop_fact(at, source.clone(), DropKind::DelayedTrigger);
            }
        }
        Ok(())
    }

    /// The links no permanent's `links` gives.
    fn linked_exile(&mut self, battlefield: &[BoardPermanent]) -> Result<(), String> {
        let txn = self.txn;
        let named: BTreeSet<_> = battlefield
            .iter()
            .flat_map(|p| &p.links)
            .map(|l| &l.other)
            .collect();
        for (source, exiled, _) in txn.exile_links() {
            if let Some(at) = self.row(exiled)
                && !matches!(&at, At::Card(card) if named.contains(card))
            {
                let source = self.oracle_id(source.card)?;
                self.drop_fact(at, source, DropKind::LinkedExile);
            }
        }
        Ok(())
    }
}

/// The definition of the card a row of `kind` names: its own, or the one it
/// copies.
fn named_definition<'t>(
    txn: &'t RulesTxn,
    kind: &BoardPermanentKind,
) -> Result<Option<&'t Definition>, String> {
    let (BoardPermanentKind::Card { oracle_id }
    | BoardPermanentKind::Copy {
        of: BoardCopyOf::Card { oracle_id },
        ..
    }) = kind
    else {
        return Ok(None);
    };
    let named = txn.prepared.catalog.definition_by_oracle_id(oracle_id);
    named
        .map(Some)
        .ok_or_else(|| "a copied card is not in the catalog".into())
}

/// How a card of `owner` is in exile, if it is.
fn exile_status(txn: &RulesTxn, object: &Object, owner: PlayerId) -> Option<BoardExile> {
    let turn = txn.state.rules.turn.number;
    (object.zone == Zone::Exile).then(|| match &object.exile_permission {
        Some(ExilePermission {
            player,
            designation: ExileDesignation::Foretold,
            after_turn,
            action: _,
        }) if *player == owner => BoardExile::Foretold {
            this_turn: *after_turn == Some(turn),
        },
        Some(ExilePermission {
            player,
            designation: ExileDesignation::Plotted,
            after_turn,
            action: _,
        }) if *player == owner => BoardExile::Plotted {
            this_turn: *after_turn == Some(turn),
        },
        Some(ExilePermission {
            player,
            designation: ExileDesignation::Warped,
            after_turn,
            action: _,
        }) if *player == owner => BoardExile::Warped {
            this_turn: *after_turn == Some(turn),
        },
        _ if object.exiled_face_down.is_some() => BoardExile::FaceDown,
        Some(ExilePermission {
            player,
            designation: ExileDesignation::Adventure,
            ..
        }) if txn.is_live(*player) => BoardExile::OnAdventure { by: Some(*player) },
        _ => BoardExile::FaceUp,
    })
}

/// CR 702.26a, 702.26g, 702.26n: whose untap step a phased-out permanent phases
/// in with, if any. A departed player's is the next player's after them, and
/// one that is due is the next to come.
fn phases_in_with(txn: &RulesTxn, mut id: ObjectId) -> Result<Option<PlayerId>, String> {
    while let Some(PhaseReturn::Indirect { attached_to }) = txn.current(id)?.phased_out {
        id = attached_to;
    }
    Ok(match txn.current(id)?.phased_out {
        Some(PhaseReturn::Direct { due: true, .. }) => txn.next_live(txn.state.rules.turn_owner),
        Some(PhaseReturn::Direct {
            controller_at_phase_out: player,
            ..
        }) if !txn.is_live(player) => txn.next_live(player),
        Some(PhaseReturn::Direct {
            controller_at_phase_out,
            ..
        }) => Some(controller_at_phase_out),
        _ => None,
    })
}

/// CR 731.2a: what `part` of `object`, whose values `copy` gives, is a copy
/// of. Merging by itself copies nothing.
fn copy_of<'a>(
    object: &Object,
    mut copy: Option<&'a CopiedValues>,
    part: ObjectId,
) -> Option<&'a CopiedValues> {
    for _ in 1..object.components().len() {
        match copy {
            Some(CopiedValues::Merged { component, .. }) if component.card() == part.card => {
                return None;
            }
            Some(CopiedValues::Merged { host, .. }) => copy = host.as_deref(),
            // CR 613.7: a later copy effect, which the top card shows.
            _ => return copy.filter(|_| part == object.top()),
        }
    }
    copy
}

fn counters(object: &Object) -> Vec<(String, Quantity)> {
    let kinds = object.counter_kinds();
    kinds
        .map(|kind| (kind.name(), object.counter_count(&kind)))
        .collect()
}

fn token_facts(
    values: &copiable_identity::CopiableValues<'_, '_>,
    maker: Option<String>,
) -> Result<BoardToken, String> {
    let face = values.current()?;
    let is = values.characteristics()?;
    let keywords: Vec<_> = (values.keywords()?.iter())
        .filter_map(mtg_view::VisibleKeyword::shown)
        .map(|keyword| keyword.text)
        .collect();
    let line = keywords.join(", ");
    let only_keywords = !is.all_creature_types
        && PrintedAbilities::of_keywords(face.keywords.iter().map(|k| k.name)).matches(face);
    let text = match &face.source_labels {
        _ if only_keywords => Some(line),
        Some(labels) => Some(format!("{line}\n{}", labels.text).trim().to_owned()),
        None => None,
    };
    let kinds = [is.kind].into_iter().chain(is.additional_types.clone());
    Ok(BoardToken {
        name: face.name.clone(),
        legendary: is.legendary,
        snow: is.snow,
        types: kinds.collect(),
        subtypes: is.subtypes.clone(),
        colors: is.colors.clone(),
        power: is.power.clone(),
        toughness: is.toughness.clone(),
        keywords: Some(keywords),
        text,
        makers: maker.into_iter().collect(),
    })
}

/// CR 500.8: how many phases are still to come this turn that a game started
/// from `step` won't have.
fn lost_phases(step: TurnStep, schedule: &PhaseSchedule) -> usize {
    let mut lost = schedule.to_come.clone();
    for kept in PhaseSchedule::printed_at(step).to_come {
        if let Some(index) = lost.iter().position(|left| left.phase == kept.phase) {
            lost.remove(index);
        }
    }
    lost.len()
}
