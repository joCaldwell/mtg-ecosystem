//! A running game as a board it could have started from, and by type every
//! fact that board can't hold.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::BoardSubject as At;
use super::*;
use crate::engine::tokens::{IdentityForm, TokenTemplate};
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
    let board = export.board(active)?;
    let dropped = export.dropped;
    Ok(Ok(BoardExport { board, dropped }))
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
        && rules.pending_effects.is_empty()
        && rules.pending_concessions.is_empty()
        && rules.linked_returns.is_empty()
        && rules.detached.is_empty();
    settled.then_some(active).ok_or(NotNow::Deciding)
}

/// CR 731.2: the card a permanent is listed as, the top one of a merged one.
fn listed(object: &Object) -> ObjectId {
    object.merged.first().copied().unwrap_or(object.id)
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
    let cards = objects.filter(|object| !prepare_copy(txn, object));
    cards
        .map(|object| {
            let card = listed(object).card;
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
    /// By [`listed`] card.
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
        let handle = self.handles.get(&listed(object).card);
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
            timestamps: _,
            next_stack_id: _,
            next_batch_id: _,
            next_event_sequence: _,
        } = &*txn.state.rules;
        let ColdRules {
            mana_ability_uses,
            activation_uses,
            trigger_uses,
            action_uses,
            play_permission_uses,
            emblems,
            effects,
            monarch,
            // By `player`.
            citys_blessing: _,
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
            pending_effects: _,
            pending_triggers: _,
            pending_concessions: _,
            linked_returns: _,
            detached: _,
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
            // The opening procedure's record, public records, fixed seats.
            match_state: _,
            random_outcomes: _,
            votes: _,
            original_seating: _,
            // Counters that only number what comes next.
            next_effect_id: _,
            next_damage_transaction_id: _,
            next_random_outcome: _,
            next_vote: _,
            next_trigger_id: _,
        } = &**cold;
        let TurnState {
            number,
            step,
            lands_played,
            schedule,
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
        self.phase_in(&permanents)?;
        let mut seats = [const { BoardSeat::Unused }; 4];
        for (seat, (player, facts)) in (0..4).map(PlayerId).zip(seats.iter_mut().zip(&**players)) {
            if txn.is_live(seat) {
                *player = BoardSeat::Playing(Box::new(self.player(seat, facts)?));
            }
        }

        for effect in &**effects {
            self.effect(effect)?;
        }
        self.delayed_triggers()?;
        self.linked_exile()?;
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
        let mana = mana_ability_uses.iter().filter(|u| u.turn == *number);
        used.extend(mana.map(|used| used.source));
        used.extend(activation_uses.iter().map(|used| used.source));
        used.extend(trigger_uses.iter().map(|used| used.source));
        used.extend(action_uses.iter().map(|used| used.source));
        used.extend(play_permission_uses.iter().flatten().filter_map(|used| {
            // The others count uses of a permission dropped by its own kind.
            used.static_source()
        }));
        for id in used {
            if let Some(at) = self.row(id) {
                let source = self.oracle_id(id.card)?;
                self.drop_fact(at, source, DropKind::UsedThisTurn);
            }
        }
        for _ in 0..added_phases(*step, schedule) {
            self.drop_fact(At::Board, None, DropKind::AddedPhase);
        }
        Ok(BoardStart {
            seats,
            active,
            turn: *number,
            step: *step,
            lands_played: *lands_played,
            monarch: *monarch,
            battlefield,
            unexplained: vec![],
        })
    }

    fn player(&mut self, seat: PlayerId, facts: &Player) -> Result<BoardPlayer, String> {
        let txn = self.txn;
        let Player {
            temptations,
            poison_counters,
            energy_counters,
            life,
            mana,
            kept_mana,
            restricted_mana,
            // `ready` tells what it is compared with (CR 702.30a).
            upkeeps: _,
            // The check before priority reads it (CR 704.5b).
            failed_draw: _,
            // Live, by the caller.
            status: _,
            last_known: _,
        } = facts;
        for _ in 0..restricted_mana.len() + kept_mana.len() {
            self.drop_fact(At::Player(seat), None, DropKind::ManaRule);
        }
        let mut mana = mana.clone();
        mana.retain(|_, amount| *amount > Quantity::zero());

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
            let Some(handle) = self.handles.get(card) else {
                let source = self.oracle_id(*card)?;
                self.drop_fact(At::Player(seat), source, DropKind::CommanderRecord);
                continue;
            };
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
            poison: poison_counters.clone(),
            energy: energy_counters.clone(),
            mana,
            citys_blessing: rules.citys_blessing.contains(&seat),
            ring_temptations: temptations.clone(),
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
        let turn = rules.turn.number;
        let exiled = (object.zone == Zone::Exile).then(|| match &object.exile_permission {
            Some(ExilePermission {
                player,
                designation: ExileDesignation::Foretold,
                after_turn,
                action: _,
            }) if *player == identity.owner => BoardExile::Foretold {
                this_turn: *after_turn == Some(turn),
            },
            _ if object.exiled_face_down.is_some() => BoardExile::FaceDown,
            Some(ExilePermission {
                player,
                designation: ExileDesignation::Adventure,
                ..
            }) if self.txn.is_live(*player) => BoardExile::OnAdventure { by: Some(*player) },
            _ => BoardExile::FaceUp,
        });
        if exiled == Some(BoardExile::FaceDown) {
            let mut links = self.txn.exile_links();
            let link = links.find(|(_, exiled)| *exiled == object.id);
            let source = match link {
                Some((source, _)) => self.oracle_id(source.card)?,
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
            entry_selection,
            phased_out,
            attached_to,
            battlefield_entry_turn,
            transforms,
            face_down,
            merged,
            marked_damage,
            exile_on_leave,
            entry_haste,
            attack_ready,
            id,
            controller,
            default_controller,
            designations,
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
            // The haste it dates is `entry_haste`, dropped by kind.
            battlefield_entry_timestamp: _,
            // `attack_ready` tells it (CR 702.30a).
            control_upkeeps: _,
            // With the other uses this turn.
            loyalty_used_turn: _,
            // `RememberedPayment` stands for it.
            completion_costs: _,
            // By `effective_copy` and `inexact_copy`.
            copy: _,
            copy_ends: _,
            // The check before priority reads it (CR 704.5h).
            deathtouch_damage: _,
            // Only a card in exile has them.
            exiled_face_down: _,
            exile_permission: _,
            zone: _,
        } = object;
        let mtg_view::ObjectDesignations {
            class_level,
            monstrous,
            prepared,
            ring_bearer,
            goaders,
            unlocked,
        } = designations;

        let top = listed(object);
        let handle = self.handles.get(&top.card).ok_or("no permanent handle")?;
        let handle = handle.clone();
        let at = At::Card(handle.clone());
        let own_id = self.oracle_id(top.card)?;
        for component in merged.iter().filter(|component| **component != top) {
            let source = self.oracle_id(component.card)?;
            self.drop_fact(at.clone(), source, DropKind::MergedCards);
        }

        // As if face up: a face-down permanent is still a card or a copy.
        let copied = without_merging(object, txn.effective_copy(object), top);
        let values = txn.copiable_values(copiable_identity::CopiableView::Fact {
            source: top,
            transforms: if top.card == id.card { *transforms } else { 0 },
            face_down: None,
            copy: copied,
            lock: Some(rooms::LockState::of(designations)),
        })?;
        let kind = self.kind(top, copied, &values)?;
        if let Some(source) = self.inexact_copy(object, copied, &values, &kind)? {
            let source = source.or_else(|| own_id.clone());
            self.drop_fact(at.clone(), source, DropKind::CopiedValues);
        }

        let down = face_down.is_some();
        let shown = match down {
            true => face_down::face_down_definition(),
            false => values.current()?,
        };
        let back_face = !down && values.key().is_ok_and(|key| key.face() == CardFace::Back);
        let entered = inspect::entered_face(values.definition, shown, back_face, down);
        let ask = entered.entry_choice();
        let options = ask.and_then(ChoiceAsk::of);
        let remembered = entry_selection
            .clone()
            .filter(|answer| options.is_some_and(|ask| ask.admits(answer)));
        if entry_selection.is_some() && remembered.is_none() {
            self.drop_fact(at.clone(), own_id.clone(), DropKind::RememberedChoice);
        }
        let paid =
            |fact: &RememberedFact| matches!(fact, RememberedFact::PaidCost | RememberedFact::X);
        if inspect::lasting_faces(values.definition, shown, down)
            .iter()
            .any(|face| face.remembered_facts().iter().any(paid))
        {
            self.drop_fact(at.clone(), own_id.clone(), DropKind::RememberedPayment);
        }

        if let Some(FaceDown::Listed(_)) = face_down {
            self.drop_fact(at.clone(), None, DropKind::FaceDownKind);
        }
        if *exile_on_leave || *entry_haste {
            self.drop_fact(at.clone(), own_id.clone(), DropKind::LastingEffect);
        }
        let owner = txn.state.rules.cards.get(&top.card);
        let owner = owner.ok_or("permanent has no owner")?.owner;
        // Phased out, it keeps a controller nothing explains until it phases in
        // (CR 702.26d); loaded, for good.
        let kept = phased_out.is_some() && *controller != owner;
        if (*default_controller != owner || kept) && self.returns_elsewhere(object, owner)? {
            self.drop_fact(at, own_id, DropKind::LastingEffect);
        }
        // CR 800.4m: it lasts until that player's turn would have begun.
        if goaders.iter().any(|goader| !txn.is_live(*goader)) {
            self.drop_fact(At::Card(handle.clone()), None, DropKind::TemporaryEffect);
        }
        let attached_to = match attached_to {
            Some(_) if txn.lost_host(object) => None,
            None => None,
            Some(AttachmentHost::Player { player }) => Some(BoardHost::Player(*player)),
            Some(AttachmentHost::Object(host)) => match self.row(*host) {
                Some(At::Card(host)) => Some(BoardHost::Permanent(host)),
                _ => return Err("an attachment's host is not present".into()),
            },
        };
        Ok(BoardPermanent {
            handle,
            kind,
            owner,
            controller: *controller,
            entered_this_turn: *battlefield_entry_turn == Some(turn),
            ready: *attack_ready,
            tapped: *tapped,
            damage: marked_damage.clone(),
            counters: counters(object),
            attached_to,
            class_level: *class_level,
            unlocked: unlocked.iter().map(|&half| half.into()).collect(),
            prepared: *prepared,
            monstrous: Some(*monstrous),
            goaded_by: goaders
                .iter()
                .copied()
                .filter(|goader| txn.is_live(*goader))
                .collect(),
            back_face,
            face_down: face_down.map(|down| match down {
                FaceDown::Cast => BoardFaceDown::Morph,
                FaceDown::Disguised => BoardFaceDown::Disguise,
                FaceDown::Cloaked => BoardFaceDown::Cloak,
                FaceDown::Manifested => BoardFaceDown::Manifest,
                FaceDown::Listed(_) => BoardFaceDown::Unknown,
            }),
            phased_out: phased_out.is_some(),
            ring_bearer: *ring_bearer,
            remembered,
            nothing_chosen: ask.is_some() && entry_selection.is_none(),
            unexplained: vec![],
        })
    }

    /// CR 707.2: a card, a token with its own values, or a copy of either.
    fn kind(
        &self,
        top: ObjectId,
        copied: Option<&CopiedValues>,
        values: &copiable_identity::CopiableValues<'_, '_>,
    ) -> Result<BoardPermanentKind, String> {
        let rules = &self.txn.state.rules;
        let printed = |card: CardId| match rules.tokens.contains_key(&card) {
            true => None,
            false => rules.cards.get(&card).map(|card| card.oracle_id.clone()),
        };
        let own = printed(top.card);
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
                BoardCopyOf::Token(Box::new(token_facts(values, maker)?))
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

    /// Whether `object` is not just what `kind` says or stops being it, with
    /// what caused that, if it isn't the object itself.
    fn inexact_copy(
        &self,
        object: &Object,
        copied: Option<&CopiedValues>,
        values: &copiable_identity::CopiableValues<'_, '_>,
        kind: &BoardPermanentKind,
    ) -> Result<Option<Option<String>>, String> {
        let rules = &self.txn.state.rules;
        let ending = rules.effects.iter().find(|effect| {
            matches!(effect.kind, ResolvedEffectKind::Copy { target, .. } if target == object.id)
                && effect.duration.until != Until::Indefinite
        });
        if let Some(effect) = ending {
            return self.key_id(effect.origin.face_key()).map(Some);
        }
        let merged = |copy: &CopiedValues| matches!(copy, CopiedValues::Merged { .. });
        let own_token = rules.tokens.get(&listed(object).card);
        let origin = values
            .card
            .and_then(|card| Some((card, rules.tokens.get(&card)?)));
        // CR 707.3: what the token it copies, or is, was made from.
        let made_from = match origin.map(|(_, token)| &token.spec) {
            Some(TokenTemplate::TokenCopy { original_copy, .. }) => original_copy.as_ref(),
            _ => None,
        };
        let mut inexact = object.copy_ends.is_some()
            || copied.is_some_and(|copy| {
                !copy.gained().is_empty() || object.merged.is_empty() && merged(copy)
            })
            || made_from.is_some_and(|copy| !copy.gained().is_empty() || merged(copy));
        // A token's own row gives the facts its exceptions changed.
        if matches!(kind, BoardPermanentKind::Copy { .. }) {
            inexact |= copied.is_some_and(|copy| !copy.shown_changes().is_empty());
            if let Some((card, token)) = origin {
                let changes = crate::engine::tokens::token_copy_exceptions(self.txn, card, token)?;
                inexact |= !changes.is_empty();
            }
        }
        if !inexact {
            return Ok(None);
        }
        let maker = own_token.and_then(|token| token.origin.as_ref());
        maker.map_or(Ok(Some(None)), |origin| self.key_id(origin.key).map(Some))
    }

    /// CR 613.1b: whether a permanent that entered under neither its owner's
    /// control nor, by a static ability, its present controller's would go
    /// to another player once loaded. A resolved control change is dropped
    /// by its own kind.
    fn returns_elsewhere(&self, object: &Object, owner: PlayerId) -> Result<bool, String> {
        let taken = self.txn.state.rules.effects.iter().any(|effect| {
            let change = effect.kind.control_change();
            change.is_some_and(|(objects, _)| objects.contains(&object.id))
        });
        if taken || object.controller == owner || object.default_controller != object.controller {
            return Ok(!taken);
        }
        let mut loaded = self.txn.fork();
        let rules = loaded.rules_mut();
        rules.effects.clear();
        if let Some(object) = rules.objects.get_mut(&object.id.card) {
            object.default_controller = owner;
        }
        let kept = loaded.derived_controllers()?;
        Ok(kept.get(&object.id) == Some(&object.controller))
    }

    /// CR 613.7: loading gives a keyword counter its permanent's time, and a
    /// card that grants from a graveyard one before every permanent's.
    fn ability_order(&mut self, permanents: &[&Object]) -> Result<(), String> {
        let is_keyword = |stack: &CounterStack| matches!(stack.kind, CounterKind::Keyword { .. });
        let grants = |object: &Object| {
            object.keyword_timestamp.is_some() && matches!(object.zone, Zone::Graveyard { .. })
        };
        let mut objects = self.txn.state.rules.objects.values();
        if !objects.any(|object| grants(object) || object.counters.iter().any(is_keyword)) {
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

    /// CR 702.26a, 702.26g, 702.26n: what phases in with another player's
    /// untap step once loaded, or never does here.
    fn phase_in(&mut self, permanents: &[&Object]) -> Result<(), String> {
        let phased = permanents.iter().filter(|o| o.phased_out.is_some());
        let phased: Vec<_> = phased.map(|object| object.id).collect();
        if phased.is_empty() {
            return Ok(());
        }
        let txn = self.txn;
        let mut loaded = txn.fork();
        for object in loaded.rules_mut().objects.values_mut() {
            if txn.lost_host(object) {
                object.attached_to = None;
            }
            object.phased_out = None;
        }
        let loaded = loaded.phase_out_members(&phased)?;
        let loaded: BTreeMap<_, _> = loaded.into_iter().collect();
        let here = |id: ObjectId| Ok(txn.current(id)?.phased_out);
        for id in phased {
            let then = self.phases_in_with(id, |id| Ok(loaded.get(&id).copied()))?;
            if let (true, Some(at)) = (self.phases_in_with(id, here)? != then, self.row(id)) {
                self.drop_fact(at, None, DropKind::PhaseIn);
            }
        }
        Ok(())
    }

    /// Whose untap step `id` phases in with, by each phased-out permanent's
    /// `status`. A departed player's is the next player's.
    fn phases_in_with(
        &self,
        mut id: ObjectId,
        status: impl Fn(ObjectId) -> Result<Option<PhaseReturn>, String>,
    ) -> Result<Option<PlayerId>, String> {
        loop {
            match status(id)?.ok_or("a phased-out permanent has no status")? {
                PhaseReturn::Indirect { attached_to } => id = attached_to,
                PhaseReturn::Stranded => return Ok(None),
                PhaseReturn::Direct {
                    controller_at_phase_out: player,
                } => {
                    return Ok(match self.txn.is_live(player) {
                        true => Some(player),
                        false => self.txn.next_live(player),
                    });
                }
            }
        }
    }

    fn effect(&mut self, effect: &ResolvedEffect) -> Result<(), String> {
        let kind = match (&effect.kind, &effect.duration.until) {
            // By `inexact_copy`.
            (ResolvedEffectKind::Copy { .. }, _) => return Ok(()),
            // CR 611.2f: it has given what it gives.
            (
                ResolvedEffectKind::SpellRule {
                    spent_by: Some(_), ..
                },
                _,
            ) => return Ok(()),
            (ResolvedEffectKind::PlayPermission { .. }, _) => DropKind::PlayPermission,
            (_, Until::AsLongAs { .. } | Until::Indefinite) => DropKind::LastingEffect,
            _ => DropKind::TemporaryEffect,
        };
        let source = self.key_id(effect.origin.face_key())?;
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
        match (effect.kind.bound_objects(), &effect.kind) {
            // It names no card, only which ones may be played.
            (EffectObjects::Each([]), Kind::PlayPermission { .. }) => {
                players(&[effect.origin.controller])
            }
            (EffectObjects::Each(objects), _) => {
                objects.iter().filter_map(|id| self.row(*id)).collect()
            }
            (EffectObjects::One(object), _) => self.row(object).into_iter().collect(),
            (EffectObjects::None, kind) => match kind {
                Kind::PlayerRestriction { players: named, .. }
                | Kind::PlayerKeywords { players: named, .. }
                | Kind::MaximumHandSize { players: named, .. } => players(named),
                Kind::SpellRule { caster, .. } => players(&[*caster]),
                Kind::AdditionalLandPlays { .. } => players(&[effect.origin.controller]),
                Kind::PreventDamage { to: Some(to), .. } => {
                    let rows = to.iter().map(|entity| match entity {
                        TargetEntity::Player { player } => self.player_row(*player),
                        TargetEntity::Object { object } => self.row(*object),
                    });
                    rows.flatten().collect()
                }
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

    fn linked_exile(&mut self) -> Result<(), String> {
        let txn = self.txn;
        for (source, exiled) in txn.exile_links() {
            if let Some(at) = self.row(exiled) {
                let source = self.oracle_id(source.card)?;
                self.drop_fact(at, source, DropKind::LinkedExile);
            }
        }
        Ok(())
    }
}

/// CR 731.2a: what the top card of a merged permanent is a copy of. Merging
/// by itself copies nothing.
fn without_merging<'a>(
    object: &Object,
    mut copy: Option<&'a CopiedValues>,
    top: ObjectId,
) -> Option<&'a CopiedValues> {
    if object.merged.is_empty() {
        return copy;
    }
    while let Some(CopiedValues::Merged {
        host,
        component,
        over,
        gained,
        changes,
        ..
    }) = copy
        && gained.is_empty()
        && changes.is_empty()
        && (!over || component.card() == top.card)
    {
        copy = host.as_deref().filter(|_| !over);
    }
    copy
}

fn counters(object: &Object) -> Vec<(String, Quantity)> {
    let kinds = object.counter_kinds();
    kinds
        .map(|kind| (counter_name(&kind), object.counter_count(&kind)))
        .collect()
}

fn token_facts(
    values: &copiable_identity::CopiableValues<'_, '_>,
    maker: Option<String>,
) -> Result<BoardToken, String> {
    let face = values.current()?;
    let is = values.characteristics()?;
    let keywords: Vec<_> = (values.keywords()?.iter())
        .map(|keyword| mtg_view::keyword_wire(*keyword).replace('_', " "))
        .collect();
    let line = keywords.join(", ");
    let only_keywords = !is.all_creature_types
        && PrintedAbilities::of_keywords(face.keywords.clone()).matches(face);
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
fn added_phases(step: TurnStep, schedule: &PhaseSchedule) -> usize {
    let after = |phase: Phase| {
        std::iter::successors(Some(phase), |phase| Some(phase.printed_successor()))
            .skip(1)
            .take_while(|phase| *phase != Phase::Beginning)
    };
    let printed = schedule.begun.iter().rev().find(|entry| !entry.added);
    let mut lost = schedule.to_come.clone();
    lost.extend(printed.into_iter().flat_map(|entry| after(entry.phase)));
    for phase in after(step.phase()) {
        if let Some(index) = lost.iter().position(|left| *left == phase) {
            lost.remove(index);
        }
    }
    lost.len()
}
