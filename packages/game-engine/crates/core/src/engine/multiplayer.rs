use super::*;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlayerLastKnown {
    pub life: Quantity,
    #[serde(default, skip_serializing_if = "ManaUnits::is_empty")]
    pub mana: ManaUnits,
    pub(in crate::engine) hand_count: u32,
    pub(in crate::engine) library_count: u32,
    pub(in crate::engine) graveyard: Vec<ObjectBefore>,
    /// Public mana symbols grouped by the colors each symbol contributes to.
    pub(super) devotion: Vec<(u8, u32)>,
    /// CR 104.3: why the player lost.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) lost: Option<PlayerLossReason>,
    /// CR 104.3e: the card whose effect it was, where one names it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) lost_to_oracle_id: Option<String>,
}
impl PlayerLastKnown {
    /// CR 800.4i: `row`'s last known information, for a seat with no cards.
    pub(super) fn without_cards(row: &Player) -> Self {
        Self {
            life: row.life.clone(),
            mana: row.mana.clone(),
            hand_count: 0,
            library_count: 0,
            graveyard: vec![],
            devotion: vec![],
            lost: None,
            lost_to_oracle_id: None,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExternalInput {
    pub after_decisions: u64,
    pub boundary: u64,
    pub player: PlayerId,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReplayJournal {
    /// The game's room at the end; a replay has it from the start.
    pub room: u32,
    pub decisions: Vec<AcceptedInput>,
    pub concessions: Vec<ExternalInput>,
}

/// CR 903.10a: this much combat damage from one commander loses the game.
const LETHAL_COMMANDER_DAMAGE: i64 = 21;

testkit_fields! {
    #[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    pub struct CommanderLedger {
        pub(super) records: BTreeMap<CardId, CommanderHistory>,
    }
}
impl CommanderLedger {
    // CR 903.3, 903.8, 903.10a: physical designation, per-caster command
    // casts, and per-recipient damage from the same physical commander.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    pub(super) fn new() -> Self {
        Self::default()
    }
    pub fn history(&self, card: CardId) -> Option<&CommanderHistory> {
        self.records.get(&card)
    }
    /// CR 903.3, 903.3d: whose commander a spell cast as `card` is. A cast
    /// copy of a card (CR 707.12) has its own identity and is none.
    pub(super) fn owner(&self, card: CardId) -> Option<PlayerId> {
        self.history(card).map(|history| history.owner)
    }
    pub(super) fn casts_from_command(&self, caster: PlayerId) -> Quantity {
        self.records
            .values()
            .filter_map(|history| history.command_casts.get(&caster))
            .fold(Quantity::zero(), |mut total, count| {
                total.add(count);
                total
            })
    }
    /// CR 903.8: every cast of `card` from the command zone this game.
    pub(super) fn casts_of(&self, card: CardId) -> Quantity {
        self.records
            .get(&card)
            .into_iter()
            .flat_map(|history| history.command_casts.values())
            .fold(Quantity::zero(), |mut total, count| {
                total.add(count);
                total
            })
    }
    pub fn tax(&self, card: CardId, caster: PlayerId) -> Result<Quantity, String> {
        let h = self
            .records
            .get(&card)
            .ok_or("physical card is not designated")?;
        let mut amount = h.command_casts.get(&caster).cloned().unwrap_or_default();
        let prior = amount.clone();
        amount.add(&prior);
        Ok(amount)
    }
    // Only completed casting calls this hook; reversal never advances tax.
    pub(crate) fn record_cast(
        &mut self,
        card: CardId,
        caster: PlayerId,
        from: Zone,
    ) -> Result<(), String> {
        let Some(h) = self.records.get_mut(&card) else {
            return Ok(());
        };
        if let Zone::Command { owner } = from {
            if caster != h.owner || owner != h.owner {
                return Err("unsupported command-zone casting permission".into());
            }
            h.command_casts
                .entry(caster)
                .or_default()
                .add(&Quantity::from(1));
        }
        Ok(())
    }
    // Only the typed actual combat-damage path records production history.
    // The boolean also lets private domain tests prove noncombat exclusion.
    pub(crate) fn record_damage(
        &mut self,
        card: CardId,
        recipient: PlayerId,
        combat: bool,
        actual: &Quantity,
    ) -> Result<(), String> {
        if actual.is_negative() {
            return Err("invalid actual damage fact".into());
        }
        if *actual == Quantity::zero() {
            return Ok(());
        }
        if combat && let Some(h) = self.records.get_mut(&card) {
            h.combat_damage.entry(recipient).or_default().add(actual);
        }
        Ok(())
    }
    pub fn combat_loss_candidates(&self) -> Vec<PlayerId> {
        self.records
            .values()
            .flat_map(|h| {
                h.combat_damage
                    .iter()
                    .filter(|(_, n)| **n >= Quantity::from(LETHAL_COMMANDER_DAMAGE))
                    .map(|(p, _)| *p)
            })
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }
    pub fn has_lethal_commander_damage(&self, player: PlayerId) -> bool {
        self.lethal_to(player).next().is_some()
    }
    /// The commanders that dealt `player` lethal commander damage.
    pub(super) fn lethal_to(&self, player: PlayerId) -> impl Iterator<Item = CardId> {
        let threshold = Quantity::from(LETHAL_COMMANDER_DAMAGE);
        (self.records.iter())
            .filter(move |(_, h)| {
                h.combat_damage
                    .get(&player)
                    .is_some_and(|n| *n >= threshold)
            })
            .map(|(card, _)| *card)
    }
}

impl RulesTxn {
    #[inline]
    pub(super) fn initialize_commanders(&mut self) -> Result<(), String> {
        initialize_commanders(self)
    }

    #[inline]
    pub fn commander_ledger(&self) -> &CommanderLedger {
        commander_ledger(self)
    }

    #[inline]
    pub fn live_players(&self) -> Vec<PlayerId> {
        live_players(self)
    }

    #[inline]
    pub fn active_player(&self) -> Option<PlayerId> {
        active_player(self)
    }

    #[inline]
    pub fn turn_owner(&self) -> PlayerId {
        turn_owner(self)
    }

    #[inline]
    pub fn replay_journal(&self) -> ReplayJournal {
        replay_journal(self)
    }

    #[inline]
    pub(crate) fn is_live(&self, player: PlayerId) -> bool {
        is_live(self, player)
    }

    /// CR 800.4a: whether a player has left this game.
    #[inline]
    pub(crate) fn someone_left(&self) -> bool {
        someone_left(self)
    }

    #[inline]
    pub(super) fn next_live(&self, after: PlayerId) -> Option<PlayerId> {
        next_live(self, after)
    }

    #[inline]
    pub(super) fn all_live_passed(&self) -> bool {
        all_live_passed(self)
    }

    #[inline]
    pub(super) fn begin_resolution(&mut self) -> Result<(), String> {
        begin_resolution(self)
    }
}

/// Deck construction (CR 903.3, 702.124) is admission's: a planeswalker or a
/// Background may be a commander here.
fn initialize_commanders(txn: &mut RulesTxn) -> Result<(), String> {
    for card in txn.prepared.config.commanders.clone() {
        let d = txn.card_definition(card)?;
        let history = CommanderHistory {
            owner: txn.state.rules.cards[&card].owner,
            color_identity: d.characteristics.color_identity.clone(),
            command_casts: BTreeMap::new(),
            combat_damage: BTreeMap::new(),
        };
        txn.rules_mut().commanders.records.insert(card, history);
    }
    Ok(())
}
fn commander_ledger(txn: &RulesTxn) -> &CommanderLedger {
    &txn.state.rules.commanders
}
fn live_players(txn: &RulesTxn) -> Vec<PlayerId> {
    (txn.seating().all()).filter(|p| txn.is_live(*p)).collect()
}
fn active_player(txn: &RulesTxn) -> Option<PlayerId> {
    txn.state.rules.active
}
fn turn_owner(txn: &RulesTxn) -> PlayerId {
    txn.state.rules.turn_owner
}
fn replay_journal(txn: &RulesTxn) -> ReplayJournal {
    ReplayJournal {
        room: txn.state.rules.room,
        decisions: txn.state.audit.journal.iter().cloned().collect(),
        concessions: txn.state.audit.external_inputs.iter().cloned().collect(),
    }
}
fn is_live(txn: &RulesTxn, player: PlayerId) -> bool {
    txn.state
        .rules
        .players
        .get(player.0 as usize)
        .is_some_and(|p| p.status == PlayerStatus::Live)
        && !txn.state.rules.losing_players.contains(&player)
}
fn someone_left(txn: &RulesTxn) -> bool {
    !txn.seating().all().all(|player| txn.is_live(player))
}
fn next_live(txn: &RulesTxn, after: PlayerId) -> Option<PlayerId> {
    (txn.seating().after(after))
        .chain([after])
        .find(|p| txn.is_live(*p))
}
fn all_live_passed(txn: &RulesTxn) -> bool {
    txn.live_players()
        .iter()
        .all(|p| txn.state.rules.passes.contains(p))
}
fn begin_resolution(txn: &mut RulesTxn) -> Result<(), String> {
    if let Some(events) = &mut txn.table_events
        && let Some(top) = txn.state.rules.stack.last()
    {
        events.push(publish::table_events::Beat::Resolving(
            top.id,
            txn.state.rules.passes.to_vec(),
        ));
    }
    txn.rules_mut().passes.clear();
    if txn.state.rules.stack.is_empty() {
        txn.rules_mut().frame = Frame::Transition;
        return Ok(());
    }
    let stack = txn.top()?.clone();
    let condition_check = txn.check_resolution_condition(&stack)?;
    let legal_targets = txn.target_legality(&stack)?;
    let frame = Resolving {
        procedure: None,
        entrant_draw: None,
        target_facts: txn.capture_target_facts(&stack, &legal_targets)?,
        condition_check,
        stack_id: stack.id,
        cursor: 0,
        legal_targets,
        outcomes: vec![],
        kept: kir::KeptSteps::default(),
    };
    // CR 603.4, 608.2b: removed from the stack without resolving.
    let resolves = !frame.all_targets_illegal()
        && (frame.condition_check.as_ref()).is_none_or(|check| check.passed);
    txn.rules_mut().frame = Frame::Resolve { frame };
    if resolves {
        txn.count_ability_use(stack.id, mtg_contracts::kir::UseMade::Resolved)?;
    }
    Ok(())
}

impl Game {
    /// Queued at an explicit boundary; advance applies it at the next
    /// question, after an answer already accepted from another player.
    /// CR 104.3a, 800.4a/j. Pinned official rules:
    /// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    pub fn concede(&mut self, player: PlayerId) -> Result<(), String> {
        if !self.is_live(player)
            || self.state.rules.pending_concessions.contains(&player)
            || matches!(
                self.state.rules.frame,
                Frame::Finished { .. } | Frame::Draw | Frame::Fault { .. }
            )
            || self
                .live_players()
                .len()
                .saturating_sub(self.state.rules.pending_concessions.len())
                <= 1
        {
            return Err("concession is stale or game has already ended".into());
        }
        let revision = self
            .state
            .rules
            .revision
            .checked_add(1)
            .ok_or("revision resource limit")?;
        self.commit_concession(player, revision)?;
        Ok(())
    }
}
impl RulesTxn {
    #[inline]
    fn reverse_departure_cast(&mut self, cast: Casting) -> Result<(), String> {
        reverse_departure_cast(self, cast)
    }

    #[inline]
    fn refresh_controllers(&mut self, departing: PlayerId) -> Result<(), String> {
        refresh_controllers(self, departing)
    }

    #[inline]
    pub(super) fn player_hand_count(&self, player: PlayerId) -> usize {
        player_hand_count(self, player)
    }

    /// CR 401.3: how many cards a player's library has, or had as they left.
    pub(super) fn player_library_count(&self, player: PlayerId) -> usize {
        let last = &self.state.rules.players[player.0 as usize].last_known;
        let library = self.state.rules.libraries.get(&player);
        last.as_ref().map_or_else(
            || library.map_or(0, Vec::len),
            |last| last.library_count as usize,
        )
    }

    /// CR 800.4i: capture information immediately before the player leaves.
    /// CR 402.3, 404.2: a hand contributes only its size; graveyards are public.
    /// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    #[inline]
    fn capture_player_departure(
        &self,
        player: PlayerId,
        lost: PlayerLossReason,
    ) -> Result<PlayerLastKnown, String> {
        capture_player_departure(self, player, lost)
    }

    #[inline]
    fn begin_departure(&mut self, player: PlayerId, last: PlayerLastKnown) -> Result<(), String> {
        begin_departure(self, player, last)
    }

    #[inline]
    pub(super) fn departs_next(&self) -> Result<Option<PlayerId>, String> {
        departs_next(self)
    }

    #[inline]
    pub(crate) fn apply_departure(&mut self, player: PlayerId) -> Result<(), String> {
        apply_departure(self, player)
    }

    #[inline]
    fn finish_departure(&mut self, player: PlayerId) -> Result<(), String> {
        finish_departure(self, player)
    }

    /// CR 104.5/800.4a: derive departures from actual loss occurrences. Only
    /// the players marked by the completed batch may leave for these losses.
    #[inline]
    pub(crate) fn finish_committed_player_losses(
        &mut self,
        batch: &CommittedBatch,
    ) -> Result<bool, String> {
        finish_committed_player_losses(self, batch)
    }

    #[inline]
    pub(super) fn apply_simultaneous_losses(
        &mut self,
        losses: &[(PlayerId, PlayerLossReason)],
        source: Option<&str>,
    ) -> Result<(), String> {
        apply_simultaneous_losses(self, losses, source)
    }
}

fn reverse_departure_cast(txn: &mut RulesTxn, cast: Casting) -> Result<(), String> {
    txn.reverse_cast(cast, "departure made casting targets illegal", true)
}
fn refresh_controllers(txn: &mut RulesTxn, departing: PlayerId) -> Result<(), String> {
    // All losing owners' objects are already absent at this existing
    // refresh point. Reuse the event-boundary layer-2 derivation without
    // touching departure/frame recursion or treating ownership as control.
    let _ = departing;
    txn.reconcile_controllers()
}
fn player_hand_count(txn: &RulesTxn, player: PlayerId) -> usize {
    txn.state.rules.players[player.0 as usize]
        .last_known
        .as_ref()
        .map_or_else(
            || {
                txn.state
                    .rules
                    .objects
                    .values()
                    // CR 108.2: a token is no card.
                    .filter(|o| {
                        o.zone == (Zone::Hand { owner: player })
                            && !txn.state.rules.tokens.contains_key(&o.id.card)
                    })
                    .count()
            },
            |last| last.hand_count as usize,
        )
}
fn capture_player_departure(
    txn: &RulesTxn,
    player: PlayerId,
    lost: PlayerLossReason,
) -> Result<PlayerLastKnown, String> {
    let row = txn
        .state
        .rules
        .players
        .get(player.0 as usize)
        .filter(|row| row.status == PlayerStatus::Live)
        .ok_or("duplicate departure")?;
    let mut graveyard = Vec::new();
    let mut devotion = BTreeMap::new();
    for object in txn.state.rules.objects.values() {
        if object.zone == (Zone::Graveyard { owner: player })
            && !txn.state.rules.tokens.contains_key(&object.id.card)
        {
            graveyard.push(txn.object_before(object.id)?);
        }
        if object.present_on_battlefield() && object.controller == player {
            let definition = txn.copiable_definition(object.id)?;
            for mask in definition
                .characteristics
                .devotion_symbol_masks()
                .filter(|mask| *mask != 0)
            {
                *devotion.entry(mask).or_insert(0) += 1;
            }
        }
    }
    Ok(PlayerLastKnown {
        life: row.life.clone(),
        mana: row.mana.clone(),
        hand_count: u32::try_from(txn.player_hand_count(player))
            .map_err(|_| "hand count exceeds object limit")?,
        library_count: u32::try_from(txn.player_library_count(player))
            .map_err(|_| "library count exceeds object limit")?,
        graveyard,
        devotion: devotion.into_iter().collect(),
        lost: Some(lost),
        lost_to_oracle_id: None,
    })
}
fn begin_departure(
    txn: &mut RulesTxn,
    player: PlayerId,
    last: PlayerLastKnown,
) -> Result<(), String> {
    txn.rules_mut().players[player.0 as usize].last_known = Some(last);
    txn.rules_mut().players[player.0 as usize].status = PlayerStatus::Left;
    // Also a player who lost to the answer their concession waited for.
    txn.rules_mut().pending_concessions.retain(|p| *p != player);
    txn.rules_mut().players[player.0 as usize].dungeon = None;
    // CR 800.4a: the leaving player's emblems leave the game too.
    txn.rules_mut()
        .emblems
        .retain(|emblem| emblem.owner != player);
    txn.record_event(Event::PlayerDeparted { player })?;
    // Owned objects leave, not a graveyard move and not an SBA (800.4a).
    let removed = txn
        .state
        .rules
        .objects
        .values()
        .filter(|o| txn.state.rules.cards[&o.id.card].owner == player)
        .map(|o| o.id)
        .collect::<Vec<_>>();
    // CR 708.9: a departing player's face-down spells and permanents are
    // revealed to all players as they leave, each named by every viewer's
    // own handle for it, in that viewer's handle order. A merged permanent
    // reveals each of its face-down cards (CR 731.2e).
    let revealed: Vec<(ObjectId, Vec<ObjectId>)> = removed
        .iter()
        .copied()
        .filter_map(|o| {
            let parts: Vec<_> = match txn.current(o) {
                Ok(row) if !row.merged.is_empty() => (row.components().iter().copied())
                    .filter(|part| row.hides(*part))
                    .collect(),
                _ if txn.is_face_down(o) => vec![o],
                _ => vec![],
            };
            (!parts.is_empty()).then_some((o, parts))
        })
        .collect();
    if !revealed.is_empty() {
        for viewer in 0..txn.state.knowledge.visibility.len() {
            let viewer = PlayerId(viewer as u8);
            let mut rows = revealed
                .iter()
                .flat_map(|(o, parts)| parts.iter().map(move |part| (o, part)))
                .map(|(o, part)| {
                    (
                        txn.object_handle_id(viewer, *o).ok().cloned(),
                        RevealedFaceDown {
                            handle: txn.handle_for(viewer, *o).ok(),
                            owner: player,
                            oracle_id: txn.state.rules.cards[&part.card].oracle_id.clone(),
                        },
                    )
                })
                .collect::<Vec<_>>();
            rows.sort_by(|a, b| a.0.cmp(&b.0));
            txn.state.knowledge.visibility[viewer.0 as usize]
                .revealed_face_down
                .extend(rows.into_iter().map(|(_, row)| row));
        }
    }
    if !removed.is_empty() {
        txn.commit_batch(
            BatchCause::Departure { player },
            EventGroup::Simultaneous {
                occurrences: removed
                    .iter()
                    .map(|object| ProposedEvent::LeaveGame {
                        object: *object,
                        departing_owner: player,
                    })
                    .collect(),
            },
        )?;
    }
    Ok(())
}
/// The player whose concession the next rule step applies. CR 104.3a: an answer
/// accepted from another player came first, so the rules follow it, up to the
/// next question, before anyone leaves. A resolution never loses an object
/// between checking it and using it. CR 104.2a: concessions that leave one
/// player end the game at once.
fn departs_next(txn: &RulesTxn) -> Result<Option<PlayerId>, String> {
    let rules = &txn.state.rules;
    let Some(&player) = rules.pending_concessions.first() else {
        return Ok(None);
    };
    let leaves = match &rules.pending {
        _ if txn.live_players().len() <= rules.pending_concessions.len() + 1 => true,
        Some(input) => input.player == player,
        None => {
            matches!(rules.frame, Frame::Priority)
                || (txn.frame_decision()?).is_some_and(|asked| txn.is_live(asked.player))
        }
    };
    Ok(leaves.then_some(player))
}
fn apply_departure(txn: &mut RulesTxn, player: PlayerId) -> Result<(), String> {
    // CR 104.2a, 104.3a: process game-ending concessions together before
    // any one of them can detach the announcement another would inspect.
    if txn.finish_if_ended()? {
        return Ok(());
    }
    // CR 104.3a: outside a loss wave, a player leaves only by conceding.
    let last = txn.capture_player_departure(player, PlayerLossReason::Conceded)?;
    txn.begin_departure(player, last)?;
    txn.finish_departure(player)
}
fn finish_departure(txn: &mut RulesTxn, player: PlayerId) -> Result<(), String> {
    let bodies = replacement::body::set_aside(txn)?;
    txn.refresh_controllers(player)?;
    marks::pass_on(txn, player)?;
    marks::grant_automatic(txn)?;
    txn.refresh_action_choice()?;
    // A departure can remove a legend or change a controller while choices
    // are pending. Recompute the entire SBA wave; no stale keep survives.
    if let Frame::LegendRule { resume, .. } = &txn.state.rules.frame {
        let resume = txn.saved_frame(*resume)?.clone();
        txn.rules_mut().pending = None;
        txn.rules_mut().frame = resume;
    }
    txn.abandon_reveal_as_drawn(player)?;
    // CR 502.3: a departure can remove a candidate or end a limit's
    // source; the untap step builds its set again. Nothing has untapped.
    if matches!(txn.state.rules.frame, Frame::UntapStep { .. }) {
        txn.rules_mut().pending = None;
        txn.rules_mut().frame = Frame::EnterStep;
    }
    // CR 800.4a: a surviving owner's spell cast by the departing
    // player has no remaining controller. Its card goes to public exile.
    let foreign_spells = txn
        .state
        .rules
        .stack
        .iter()
        .filter(|s| s.kind.is_spell() && s.controller == player)
        .filter_map(|s| s.source)
        .filter(|source| txn.current(*source).is_ok())
        .collect::<Vec<_>>();
    if !foreign_spells.is_empty() {
        txn.commit_batch(
            BatchCause::Departure { player },
            EventGroup::Simultaneous {
                occurrences: foreign_spells
                    .into_iter()
                    .map(|object| ProposedEvent::Move {
                        object,
                        destination: Zone::Exile,
                    })
                    .collect(),
            },
        )?;
    }
    let lost_stack = txn
        .state
        .rules
        .stack
        .iter()
        .filter(|s| {
            if s.kind.is_spell() {
                s.source.is_none_or(|source| txn.current(source).is_err())
            } else {
                !txn.is_live(s.controller)
            }
        })
        .map(|s| s.id)
        .collect::<Vec<_>>();
    // CR 608.2m: a started invocation keeps resolving after its entry
    // leaves the stack. Each lost entry stays owned by the detached table
    // until the step commits, and after that only while a frame resumes it.
    for id in &lost_stack {
        if let Some(index) = txn.state.rules.stack.iter().position(|s| s.id == *id) {
            // Spell departures are recorded by their movement or leave-game facet.
            if let Some(events) = &mut txn.table_events
                && !txn.state.rules.stack[index].kind.is_spell()
            {
                use publish::table_events::{Beat, Exit};
                events.push(Beat::Depart(*id, Exit::Removed, None, None));
            }
            txn.unstack(index)?;
        }
    }
    txn.remove_departed_resolution_casts(&lost_stack);
    txn.revalidate_trigger_departure()?;
    for stack_id in &lost_stack {
        txn.record_event(Event::StackRemovedForDeparture {
            stack_id: *stack_id,
            player,
        })?;
    }
    if txn.state.rules.active == Some(player) {
        txn.rules_mut().active = None;
    }
    if txn.state.rules.priority == player {
        if let Some(next) = txn.next_live(player) {
            txn.rules_mut().priority = next;
        } else if !txn.state.rules.simultaneous_losses {
            return Err("no remaining player".into());
        }
    }
    if txn
        .state
        .rules
        .pending
        .as_ref()
        .is_some_and(|p| p.player == player)
    {
        txn.rules_mut().pending = None;
    }
    // A departing seat cannot resume its unfinished shuffle or random
    // selection. Other players continue at their own event positions.
    if let Some(state) = &mut txn.rules_mut().match_state
        && state
            .random
            .open
            .is_some_and(|p| (p.stream >> 48) as u8 == player.0)
    {
        state.random.open = None;
    }
    if matches!(txn.state.rules.frame, Frame::Setup) {
        txn.revalidate_setup_departure()?;
    }
    let live = txn.live_players();
    txn.rules_mut().passes.retain(|p| live.contains(p));
    if !txn.state.rules.simultaneous_losses && txn.finish_if_ended()? {
        return Ok(());
    }
    let resolves = bodies.is_empty() && txn.state.rules.replacement_bodies.is_empty();
    revalidate_departed_work(txn, player, &lost_stack, resolves)?;

    if !txn.state.rules.simultaneous_losses {
        txn.revalidate_combat_departure()?;
    }
    txn.stabilize()?;
    // The bodies go back on the work they interrupted, the first started
    // first, each once its own work holds without the player.
    for body in bodies {
        if !replacement::body::put_back(txn, body)? {
            break;
        }
        let left = |input: &PendingInput| input.player == player;
        if txn.state.rules.pending.as_ref().is_some_and(left) {
            txn.rules_mut().pending = None;
        }
        txn.refresh_action_choice()?;
        txn.abandon_reveal_as_drawn(player)?;
        txn.remove_departed_resolution_casts(&lost_stack);
        revalidate_departed_work(txn, player, &lost_stack, false)?;
    }
    Ok(())
}
/// CR 800.4a: takes a replacement question off the payment that asks it, which
/// has its input back as it was before the question.
fn part_payment_question(txn: &mut RulesTxn) -> Result<Option<replacement::PendingOrder>, String> {
    let Frame::ReplacementOrder { order } = &txn.state.rules.frame else {
        return Ok(None);
    };
    let below = txn.saved_frame(order.resume)?;
    let pays = matches!(
        below,
        Frame::ManaAbility { .. } | Frame::ManaSourceChoice { .. } | Frame::Paying { .. }
    ) || below.announcement().is_some();
    if !pays {
        return Ok(None);
    }
    let (order, below) = ((**order).clone(), below.clone());
    let rules = txn.rules_mut();
    rules.frame = below;
    rules.pending = order.input().cloned();
    txn.retire_returned_frames()?;
    Ok(Some(order))
}
/// CR 800.4a: brings the installed work to what remains without `player`.
/// Once every live player has passed, `resolves` starts the next resolution;
/// that waits while a replacement's body has yet to finish.
fn revalidate_departed_work(
    txn: &mut RulesTxn,
    player: PlayerId,
    lost_stack: &[StackId],
    resolves: bool,
) -> Result<(), String> {
    // The payment an unfinished event interrupted ends without that event.
    if let Some(above) = txn.part_interrupting_event()? {
        revalidate_departed_work(txn, player, lost_stack, false)?;
        txn.rejoin_interrupting_event(above)?;
    }
    // A payment that a departure changed ends or asks again as its own. One it
    // left alone keeps its question and the answers that still hold.
    if let Some(mut order) = part_payment_question(txn)? {
        let before = (
            txn.state.rules.frame.clone(),
            txn.state.rules.pending.clone(),
        );
        revalidate_departed_work(txn, player, lost_stack, resolves)?;
        let rules = &txn.state.rules;
        if (&rules.frame, &rules.pending) == (&before.0, &before.1) {
            txn.rules_mut().pending = None;
            order.resume = txn.save_frame(before.0);
            txn.rules_mut().frame = Frame::ReplacementOrder {
                order: Box::new(order),
            };
            txn.revalidate_replacement_departure()?;
        }
        return Ok(());
    }
    txn.revalidate_pending_batch()?;
    txn.revalidate_mana_departure()?;
    // CR 608.2g/m: discard an unfinished announcement whose source left.
    // When it came from a resolving instruction, resume that instruction.
    if let Some(cast) = txn.state.rules.frame.announcement()
        && lost_stack.contains(&cast.stack_id)
    {
        let cast = cast.clone();
        if let Some(resume) = cast.resume {
            txn.resume_resolution_cast(resume, casting::ResolutionCastEnd::Departed)?;
        } else {
            txn.rules_mut().pending = None;
            txn.rules_mut().frame = Frame::Priority;
            // Legal casting-time mana activations interrupt the old pass
            // round even when the unfinished spell leaves (CR 117.4).
            txn.rules_mut().passes = if cast.mana_activations.is_empty() {
                cast.prior_passes
                    .into_iter()
                    .filter(|p| txn.is_live(*p))
                    .collect()
            } else {
                SeatList::new()
            };
        }
    }
    if let Some(cast) = txn.state.rules.frame.announcement().cloned() {
        // CR601.2e/601.6 (also602.2b): proposal legality precedes
        // costs. Bound targets may become illegal during payment; keep
        // their identities and recheck them at resolution under608.2b.
        let proposing = matches!(
            txn.state.rules.frame,
            Frame::ChooseModes { .. }
                | Frame::AdditionalCosts { .. }
                | Frame::HybridCost { .. }
                | Frame::AnnounceX { .. }
                | Frame::AnnounceCounterRemoval { .. }
                | Frame::Divide { .. }
                | Frame::Targets { .. }
        );
        let targets_bad = match txn.state.rules.stack.last() {
            Some(top) if proposing => {
                (txn.target_legality(top)?.iter().flatten()).any(|legal| !legal)
            }
            _ => false,
        };
        let pending_bad = proposing
            && txn
                .state
                .rules
                .pending
                .as_ref()
                .is_some_and(|p| txn.validate_pending(p).is_err());
        let no_domain = proposing && !txn.top_has_required_targets()?;
        let source_bad = cast.origin == AnnouncementOrigin::Activated
            && match txn.top()?.source {
                Some(source) => txn
                    .stack_source_terms_check(txn.top()?, txn.top()?.controller, source)?
                    .is_err(),
                None => false,
            }
            && txn.current(txn.top()?.source_id()?).is_err();
        // CR 601.2e/601.6: proposal legality is checked before the
        // mana/payment stages (601.2f-h). A prohibition that appears
        // during those later stages cannot undo the legal proposal.
        // CR 800.4a: a departure can change who a rule's players are.
        let cast_prohibited =
            proposing && txn.top()?.kind.is_spell() && !proposals::still_castable(txn, txn.top()?)?;
        let lost = if targets_bad || pending_bad || no_domain || source_bad || cast_prohibited {
            Some(cast)
        } else {
            optional_costs::revise_after_departure(txn, cast)?
        };
        if let Some(cast) = lost {
            txn.reverse_departure_cast(cast)?;
        }
    }
    payments::revise_taps_after_departure(txn)?;
    txn.revalidate_chosen_cost_departure()?;
    txn.revalidate_payment_order_departure()?;
    // A departure can invalidate a pending mode, priority cast or mana
    // activation before its rule step. Keep the input journal, discard
    // only the stale proposal, and leave valid pending actions intact.
    if matches!(
        txn.state.rules.frame,
        Frame::Priority
            | Frame::Paying { .. }
            | Frame::Mana { .. }
            | Frame::ChosenObjectCost { .. }
            | Frame::Payment { order: Some(_), .. }
            | Frame::SpendMana { .. }
            | Frame::ManaAbility { .. }
            | Frame::ManaSourceChoice { .. }
    ) && txn
        .state
        .rules
        .pending
        .as_ref()
        .is_some_and(|p| txn.validate_pending(p).is_err())
    {
        txn.rules_mut().pending = None;
    }
    // Drain boundary-ordered concessions before ordinary rules work:
    // later departures may finish the game or change target legality.
    if resolves
        && matches!(txn.state.rules.frame, Frame::Priority)
        && txn.state.rules.pending.is_none()
        && txn.state.rules.pending_concessions.is_empty()
        && txn.all_live_passed()
    {
        txn.begin_resolution()?;
    }
    txn.revalidate_random_choice_departure(player)?;
    txn.revalidate_commander_departure()?;
    txn.revalidate_actions_departure()?;
    txn.revalidate_replacement_departure()?;
    Ok(())
}
fn finish_committed_player_losses(
    txn: &mut RulesTxn,
    batch: &CommittedBatch,
) -> Result<bool, String> {
    let losses: Vec<_> = batch.player_losses().collect();
    if !(losses.iter().map(|(player, _)| player)).eq(&txn.state.rules.losing_players) {
        return Err("committed losses disagree with pending departures".into());
    }
    if losses.is_empty() {
        return Ok(false);
    }
    // CR 104.3e: named before anyone leaves, while its source is still known.
    let source = match batch.cause {
        BatchCause::Instruction { stack_id, .. } => {
            publish::visibility::stack_card(txn, txn.entry(stack_id)?)?
        }
        _ => None,
    };
    txn.apply_simultaneous_losses(&losses, source.as_deref())?;
    txn.finish_if_ended()
}
fn apply_simultaneous_losses(
    txn: &mut RulesTxn,
    losses: &[(PlayerId, PlayerLossReason)],
    source: Option<&str>,
) -> Result<(), String> {
    txn.rules_mut().simultaneous_losses = true;
    txn.rules_mut().losing_players = losses.iter().map(|(player, _)| *player).collect();
    // 800.4a: every losing owner's objects leave before control grants end.
    // Frozen doomed membership prevents temporary control by another loser.
    let last_known = losses
        .iter()
        .map(|&(player, lost)| {
            Ok(PlayerLastKnown {
                lost_to_oracle_id: (source.filter(|_| lost == PlayerLossReason::Effect))
                    .map(str::to_owned),
                ..txn.capture_player_departure(player, lost)?
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    for (&(player, _), last) in losses.iter().zip(last_known) {
        txn.begin_departure(player, last)?;
    }
    for &(player, _) in losses {
        txn.finish_departure(player)?;
    }
    txn.rules_mut().simultaneous_losses = false;
    txn.rules_mut().losing_players.clear();
    Ok(())
}

impl Game {
    pub(crate) fn replay_to(
        prepared: Prepared,
        journal: &ReplayJournal,
        boundary: Option<u64>,
        mode: TraceMode,
    ) -> Result<Self, String> {
        let mut game = Self::with_trace(prepared, mode);
        game.extend_replay(journal, boundary)?;
        Ok(game)
    }
    #[cfg(any(test, feature = "testkit"))]
    pub(crate) fn replay_to_verified(
        prepared: Prepared,
        journal: &ReplayJournal,
        boundary: Option<u64>,
        mode: TraceMode,
    ) -> Result<Self, String> {
        let mut game = Self::for_verified_replay(prepared, mode);
        game.extend_replay(journal, boundary)?;
        Ok(game)
    }
    fn advance_replay(&mut self, mut remaining: u64) -> Advance {
        loop {
            let before = self.rule_boundary();
            let result = self.advance(Budget::new(remaining));
            remaining -= self.rule_boundary() - before;
            self.drain_trace(&mut |_| {});
            if remaining == 0 || !matches!(result, Advance::Suspended { .. }) {
                return result;
            }
        }
    }

    // Extend only a proved prefix. Accepted-but-pending inputs and queued
    // concessions belong to that prefix even when the rule boundary is unchanged.
    pub(super) fn extend_replay(
        &mut self,
        journal: &ReplayJournal,
        boundary: Option<u64>,
    ) -> Result<(), String> {
        if !self.state.audit.journal.is_prefix_of(&journal.decisions)
            || !self
                .state
                .audit
                .external_inputs
                .is_prefix_of(&journal.concessions)
            || boundary.is_some_and(|limit| limit < self.state.rules.rule_steps)
        {
            return Err("snapshot does not extend the verified replay prefix".into());
        }
        let game = self;
        game.replay_in_room(journal.room)?;
        let mut external = game.state.audit.external_inputs.len();
        for index in game.state.audit.journal.len()..=journal.decisions.len() {
            while external < journal.concessions.len()
                && journal.concessions[external].after_decisions == index as u64
            {
                let input = &journal.concessions[external];
                if boundary.is_some_and(|limit| input.boundary > limit) {
                    return Err("external input exceeds snapshot boundary".into());
                }
                let remaining = input
                    .boundary
                    .checked_sub(game.state.rules.rule_steps)
                    .ok_or("external input boundaries are not ordered")?;
                if remaining > 0 {
                    let _ = game.advance_replay(remaining);
                }
                if game.state.rules.rule_steps != input.boundary {
                    return Err("external boundary is unreachable".into());
                }
                game.concede(input.player)?;
                if game.state.audit.external_inputs.last() != Some(input) {
                    return Err("external ordering mismatch".into());
                }
                external += 1;
            }
            if let Some(input) = journal.decisions.get(index) {
                let budget = match boundary {
                    Some(limit) => limit
                        .checked_sub(game.state.rules.rule_steps)
                        .ok_or("snapshot boundary mismatch")?,
                    None => u64::MAX,
                };
                let Advance::AwaitingDecision(request) = game.advance_replay(budget) else {
                    return Err("replay decision is unreachable".into());
                };
                if request.player != input.player || request.id != input.decision_id {
                    return Err("replay decision mismatch".into());
                }
                game.respond(input.player, input.decision_id, input.answer.clone())?;
            }
        }
        if external != journal.concessions.len() {
            return Err("external input count/order mismatch".into());
        }
        let budget = match boundary {
            Some(limit) => limit
                .checked_sub(game.state.rules.rule_steps)
                .ok_or("snapshot boundary mismatch")?,
            None => u64::MAX,
        };
        let outcome = game.advance_replay(budget);
        if boundary.is_none()
            && let Advance::Fault(reason) = outcome
        {
            return Err(reason);
        }
        Ok(())
    }
}
