//! Complete finite Commander setup. CR103.5/103.5c,103.8c,903.6-.7,
//! pinned20261106: https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
//! Each shuffle or seat-local random effect consumes its own ChaCha20 stream.
use super::*;
use mtg_contracts::kir::{SkipDuring, SkipTimes, TurnPart};
use rand_chacha::ChaCha20Rng;
use rand_core::{Rng, SeedableRng};
pub(super) const LIBRARY_SHUFFLE: u8 = 1;
pub(super) const SEAT_RANDOM: u8 = 2;
const TABLE: u8 = 3;
const ORDINAL_LIMIT: u64 = 1 << 48;
pub fn stream_id(
    seating: Seating,
    domain: u8,
    seat: PlayerId,
    ordinal: u64,
) -> Result<u64, String> {
    if ordinal >= ORDINAL_LIMIT
        || !seating.has(seat)
        || !matches!(
            (domain, seat.0),
            (LIBRARY_SHUFFLE | SEAT_RANDOM, _) | (TABLE, 0)
        )
    {
        return Err("invalid random stream domain, seat or ordinal".into());
    }
    Ok(u64::from(domain) << 56 | u64::from(seat.0) << 48 | ordinal)
}

#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpenStream {
    pub stream: u64,
    pub word: u32,
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MatchRandom {
    pub version: u32,
    pub seed: [u8; 32],
    pub seat_random: Seats<u64>,
    pub table: u64,
    pub open: Option<OpenStream>,
}
// Generic physical-card bound includes a tucked commander. Setup still checks
// its own starting library; callers never infer that as a sampler limit.
pub fn sample_shuffle_word(word: u32, upper: u32) -> Option<u32> {
    if !(2..=capacities::OWNED_LIMIT as u32).contains(&upper) {
        return None;
    }
    sample_bounded_word(word, upper)
}
/// A single trial for a nontrivial range. Reject the incomplete final interval
/// so every accepted index has the same number of preimages.
pub(super) fn sample_bounded_word(word: u32, upper: u32) -> Option<u32> {
    if upper < 2 {
        return None;
    }
    let limit = (1u64 << 32) - ((1u64 << 32) % u64::from(upper));
    (u64::from(word) < limit).then_some(word % upper)
}
impl MatchRandom {
    pub fn new(seed: [u8; 32], seating: Seating) -> Self {
        Self {
            version: 2,
            seed,
            seat_random: seating.seats(|_| 0),
            table: 0,
            open: None,
        }
    }

    pub(crate) fn word(&mut self, stream: u64) -> Result<u32, String> {
        let ordinal = stream & (ORDINAL_LIMIT - 1);
        stream_id(
            self.seat_random.seating(),
            (stream >> 56) as u8,
            PlayerId((stream >> 48) as u8),
            ordinal,
        )?;
        if self.version != 2 {
            return Err("unsupported random version".into());
        }
        let word = self
            .open
            .filter(|p| p.stream == stream)
            .map_or(0, |p| p.word);
        let next = word.checked_add(1).ok_or("random event exhausted")?;
        let mut rng = ChaCha20Rng::from_seed(self.seed);
        rng.set_stream(stream);
        rng.set_word_pos(u128::from(word));
        self.open = Some(OpenStream { stream, word: next });
        Ok(rng.next_u32())
    }
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "phase", deny_unknown_fields)]
pub enum SetupPhase {
    Shuffle {
        players: Vec<PlayerId>,
        index: u32,
        redraw: bool,
    },
    Draw {
        players: Vec<PlayerId>,
        remaining: u8,
        redraw: bool,
    },
    Declare {
        players: Vec<PlayerId>,
    },
    Return {
        players: Vec<PlayerId>,
    },
    Bottom {
        players: Vec<PlayerId>,
    },
    /// CR 103.6: after the mulligans, the starting player and then each
    /// other player in turn order may take opening-hand actions.
    OpeningActions {
        players: Vec<PlayerId>,
    },
    Finish,
}
#[mtg_de::via_value]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpeningPlayer {
    pub kept: bool,
    pub mulligans_taken: u8,
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpeningSetup {
    pub round: u8,
    pub players: Seats<OpeningPlayer>,
    pub takers: Vec<PlayerId>,
    pub phase: SetupPhase,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "SavedMatchState")]
pub struct MatchState {
    #[serde(skip_serializing_if = "no_library_shuffles")]
    pub library_shuffles: Seats<u64>,
    pub random: MatchRandom,
    pub setup: Option<OpeningSetup>,
}
/// A save leaves the shuffles out while there are none.
#[mtg_de::via_value]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedMatchState {
    library_shuffles: Option<Seats<u64>>,
    random: MatchRandom,
    setup: Option<OpeningSetup>,
}
impl From<SavedMatchState> for MatchState {
    fn from(saved: SavedMatchState) -> Self {
        let none = || saved.random.seat_random.map_ref(|_| 0);
        Self {
            library_shuffles: saved.library_shuffles.unwrap_or_else(none),
            random: saved.random,
            setup: saved.setup,
        }
    }
}
pub(super) fn no_library_shuffles(counts: &Seats<u64>) -> bool {
    counts.iter().all(|n| *n == 0)
}
fn first_shuffle_index(sizes: &Seats<u32>, players: &[PlayerId]) -> u32 {
    // Retain the existing empty-queue sentinel until normalization
    // switches to the next phase. The queue selects the actual bound.
    players
        .first()
        .and_then(|p| sizes.get(p.0 as usize))
        .map_or(98, |size| size.saturating_sub(1))
}
/// CR 103.5: a player may mulligan until their hand would have no cards.
const COUNTED_LIMIT: u8 = 7;
/// CR 103.5c, 800.6: in a multiplayer game a player's first mulligan doesn't
/// count toward the cards they put back or the mulligans they may take.
fn counted(seating: Seating, taken: u8) -> u8 {
    taken.saturating_sub(u8::from(seating.multiplayer()))
}
impl MatchState {
    fn valid_open_stream(&self, open: OpenStream) -> bool {
        let domain = (open.stream >> 56) as u8;
        let seat = PlayerId((open.stream >> 48) as u8);
        let index = usize::from(seat.0);
        // Shuffles increment on completion; seat effects reserve on entry.
        // The table domain has no producer that can leave an open cursor.
        let ordinal = match domain {
            LIBRARY_SHUFFLE => self.library_shuffles.get(index).copied(),
            SEAT_RANDOM => self
                .random
                .seat_random
                .get(index)
                .and_then(|n| n.checked_sub(1)),
            _ => None,
        };
        open.word > 0
            && ordinal
                .and_then(|n| stream_id(self.random.seat_random.seating(), domain, seat, n).ok())
                == Some(open.stream)
    }

    /// A private board's randomness for resolving effects, with no opening.
    pub(super) fn scenario(seating: Seating, seed: [u8; 32]) -> Self {
        Self {
            library_shuffles: seating.seats(|_| 0),
            random: MatchRandom::new(seed, seating),
            setup: None,
        }
    }

    pub(super) fn new(
        seating: Seating,
        seed: [u8; 32],
        starting_player: PlayerId,
        initial_library_size: u32,
    ) -> Self {
        Self {
            library_shuffles: seating.seats(|_| 0),
            random: MatchRandom::new(seed, seating),
            setup: Some(OpeningSetup {
                round: 0,
                players: seating.seats(|_| OpeningPlayer::default()),
                takers: vec![],
                phase: SetupPhase::Shuffle {
                    players: seating.from(starting_player).collect(),
                    index: initial_library_size.saturating_sub(1),
                    redraw: false,
                },
            }),
        }
    }
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum SetupAction {
    ShuffleWord {
        player: PlayerId,
        index: u32,
    },
    Draw {
        player: PlayerId,
    },
    Return {
        player: PlayerId,
    },
    Declare {
        player: PlayerId,
        take: bool,
    },
    Bottom {
        player: PlayerId,
        objects: Vec<ObjectId>,
    },
    /// CR 103.6: take `object`'s opening-hand action, or none to finish.
    OpeningAction {
        player: PlayerId,
        object: Option<ObjectId>,
    },
    Finish,
}
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "actual", rename_all = "snake_case", deny_unknown_fields)]
pub enum SetupOutcome {
    ShuffledWord {
        player: PlayerId,
        index: u32,
        word: u32,
        selected: Option<u32>,
        position: OpenStream,
    },
    Moved {
        player: PlayerId,
        moves: Vec<MoveOutcome>,
        bottom: Vec<CardId>,
    },
    Declared {
        player: PlayerId,
        take: bool,
        mulligans_taken: u8,
    },
    /// CR 103.6b: the player revealed this card from their opening hand.
    Revealed {
        player: PlayerId,
        object: ObjectId,
    },
    /// CR 103.6: the player is done taking opening-hand actions.
    OpeningActionsDone {
        player: PlayerId,
    },
    Complete {
        starting_player: PlayerId,
    },
}
impl ScenarioConfig {
    pub(super) fn owned_limit(&self) -> usize {
        capacities::OWNED_LIMIT
    }
}
impl RulesTxn {
    #[inline]
    pub(crate) fn damage_limit(&self) -> usize {
        damage_limit(self)
    }

    #[inline]
    pub(crate) fn effect_limit(&self) -> usize {
        effect_limit(self)
    }

    #[inline]
    fn opening(&self) -> Result<&OpeningSetup, String> {
        opening(self)
    }

    #[inline]
    pub(super) fn setup_automatic(&self) -> bool {
        setup_automatic(self)
    }

    #[inline]
    pub(super) fn visible_setup(&self) -> Option<VisibleSetup> {
        visible_setup(self)
    }

    #[inline]
    pub(super) fn setup_request(&self) -> Result<Option<Decision<Rules>>, String> {
        setup_request(self)
    }

    #[inline]
    fn setup_order(&self) -> Vec<PlayerId> {
        setup_order(self)
    }

    // Normalize exhausted/departed queues without inspecting hidden card identities.
    #[inline]
    fn normalize_setup(&mut self) -> Result<(), String> {
        normalize_setup(self)
    }

    #[inline]
    pub(super) fn setup_step(&mut self) -> Result<(), String> {
        setup_step(self)
    }

    #[inline]
    pub(super) fn apply_setup_action(
        &mut self,
        action: &SetupAction,
    ) -> Result<SetupOutcome, String> {
        apply_setup_action(self, action)
    }

    #[inline]
    pub(super) fn revalidate_setup_departure(&mut self) -> Result<(), String> {
        revalidate_setup_departure(self)
    }

    #[inline]
    pub(super) fn validate_match_state(&self) -> Result<(), String> {
        validate_match_state(self)
    }
}

fn damage_limit(txn: &RulesTxn) -> usize {
    capacities::PER_ROOM * txn.state.rules.room as usize
}
fn effect_limit(_txn: &RulesTxn) -> usize {
    capacities::EFFECT_LIMIT
}
fn opening(txn: &RulesTxn) -> Result<&OpeningSetup, String> {
    txn.state
        .rules
        .match_state
        .as_ref()
        .and_then(|s| s.setup.as_ref())
        .ok_or_else(|| "missing opening setup".into())
}
fn setup_automatic(txn: &RulesTxn) -> bool {
    if !matches!(txn.state.rules.frame, Frame::Setup) {
        return false;
    }
    let Ok(setup) = txn.opening() else {
        return true;
    };
    match &setup.phase {
        SetupPhase::Declare { players } => !players
            .iter()
            .any(|p| txn.is_live(*p) && !setup.players[p.0 as usize].kept),
        SetupPhase::Bottom { players } => !players.iter().any(|p| txn.is_live(*p)),
        SetupPhase::OpeningActions { players } => players.is_empty(),
        _ => true,
    }
}
/// CR 103.6: the cards in `player`'s hand whose opening-hand action they may
/// still take. A revealed card stays in hand, revealed once (CR 103.6b).
fn opening_action_cards(txn: &RulesTxn, player: PlayerId) -> Vec<ObjectId> {
    if !txn.is_live(player) {
        return vec![];
    }
    txn.action_hand(player)
        .into_iter()
        .filter(|object| {
            txn.card_definition(object.card)
                .is_ok_and(|definition| definition.opening_hand_action.is_some())
                && !txn.opening_hand_revealed(*object)
        })
        .collect()
}
fn visible_setup(txn: &RulesTxn) -> Option<VisibleSetup> {
    let s = txn.state.rules.match_state.as_ref()?.setup.as_ref()?;
    let phase = match s.phase {
        SetupPhase::Declare { .. } => VisibleSetupPhase::Declare,
        SetupPhase::Bottom { .. } => VisibleSetupPhase::Bottom,
        SetupPhase::OpeningActions { .. } => VisibleSetupPhase::OpeningActions,
        _ => return None,
    };
    Some(VisibleSetup {
        round: s.round,
        phase,
        players: s
            .players
            .iter()
            .enumerate()
            .map(|(p, s)| VisibleSetupPlayer {
                player: PlayerId(p as u8),
                kept: s.kept,
                mulligans_taken: s.mulligans_taken,
            })
            .collect(),
    })
}
fn setup_request(txn: &RulesTxn) -> Result<Option<Decision<Rules>>, String> {
    if !matches!(txn.state.rules.frame, Frame::Setup) {
        return Ok(None);
    }
    let s = txn.opening()?;
    Ok(match &s.phase {
        SetupPhase::Declare { players } => players
            .iter()
            .copied()
            .find(|p| txn.is_live(*p) && !s.players[p.0 as usize].kept)
            .map(|player| {
                let n = s.players[player.0 as usize].mulligans_taken;
                let flags = if counted(txn.seating(), n) < COUNTED_LIMIT {
                    &[Flag::Keep, Flag::Mulligan][..]
                } else {
                    &[Flag::Keep][..]
                };
                txn.pick_flags(
                    player,
                    Reason::OpeningHand {
                        mulligans_taken: n,
                        bottom_if_mulligan: counted(txn.seating(), n + 1),
                    },
                    flags,
                )
            }),
        SetupPhase::Bottom { players } => {
            players
                .iter()
                .copied()
                .find(|p| txn.is_live(*p))
                .map(|player| {
                    let count =
                        u32::from(counted(txn.seating(), s.players[player].mulligans_taken));
                    let cards = txn
                        .action_hand(player)
                        .into_iter()
                        .map(|object| Candidate::Object { object })
                        .collect();
                    txn.order(player, Reason::BottomOpening, cards, count)
                })
        }
        // CR 103.6: one card at a time, in any order, until the player
        // picks none. Every live player is asked, with no cards when they
        // hold none, so no other seat learns who holds one.
        SetupPhase::OpeningActions { players } => players.first().map(|player| {
            let candidates: Vec<_> = opening_action_cards(txn, *player)
                .into_iter()
                .map(|object| Candidate::Object { object })
                .collect();
            let max = candidates.len().min(1) as u32;
            txn.pick(*player, Reason::OpeningHandAction, candidates, 0, max)
        }),
        _ => None,
    })
}
fn setup_order(txn: &RulesTxn) -> Vec<PlayerId> {
    let (_, anchor) = txn.prepared.match_start().expect("match start");
    (txn.seating().from(anchor))
        .filter(|p| txn.is_live(*p))
        .collect()
}
fn normalize_setup(txn: &mut RulesTxn) -> Result<(), String> {
    loop {
        let mut s = txn.opening()?.clone();
        let old = s.clone();
        let live = txn.live_players();
        match &mut s.phase {
            SetupPhase::Shuffle {
                players,
                index,
                redraw,
            } => {
                let front_departed = players.first().is_some_and(|p| !live.contains(p));
                players.retain(|p| live.contains(p));
                if front_departed {
                    *index = first_shuffle_index(&txn.opening_library_sizes, players);
                }
                if players.is_empty() {
                    s.phase = SetupPhase::Draw {
                        players: if *redraw {
                            s.takers.clone()
                        } else {
                            txn.setup_order()
                        },
                        remaining: 7,
                        redraw: *redraw,
                    };
                }
            }
            SetupPhase::Draw {
                players,
                remaining,
                redraw,
            } => {
                if players.first().is_some_and(|p| !live.contains(p)) {
                    *remaining = 7;
                }
                players.retain(|p| live.contains(p));
                if players.is_empty() {
                    if *redraw {
                        s.phase = SetupPhase::Bottom {
                            players: s
                                .takers
                                .iter()
                                .copied()
                                .filter(|p| {
                                    live.contains(p)
                                        && counted(txn.seating(), s.players[*p].mulligans_taken) > 0
                                })
                                .collect(),
                        };
                    } else {
                        s.phase = SetupPhase::Declare {
                            players: txn.setup_order(),
                        };
                    }
                }
            }
            SetupPhase::Declare { players } => {
                players.retain(|p| live.contains(p) && !s.players[p.0 as usize].kept);
                if players.is_empty() {
                    s.takers.retain(|p| live.contains(p));
                    s.phase = if s.takers.is_empty() {
                        SetupPhase::OpeningActions {
                            players: txn.setup_order(),
                        }
                    } else {
                        SetupPhase::Return {
                            players: s.takers.clone(),
                        }
                    };
                }
            }
            SetupPhase::Return { players } => {
                players.retain(|p| live.contains(p));
                if players.is_empty() {
                    s.phase = SetupPhase::Shuffle {
                        players: s.takers.clone(),
                        index: first_shuffle_index(&txn.opening_library_sizes, &s.takers),
                        redraw: true,
                    };
                }
            }
            SetupPhase::Bottom { players } => {
                players.retain(|p| live.contains(p));
                if players.is_empty() {
                    s.round = s.round.checked_add(1).ok_or("opening round limit")?;
                    s.takers.clear();
                    s.phase = SetupPhase::Declare {
                        players: txn
                            .setup_order()
                            .into_iter()
                            .filter(|p| !s.players[p.0 as usize].kept)
                            .collect(),
                    };
                }
            }
            SetupPhase::OpeningActions { players } => {
                players.retain(|p| live.contains(p));
                if players.is_empty() {
                    s.phase = SetupPhase::Finish;
                }
            }
            SetupPhase::Finish => {}
        }
        txn.rules_mut()
            .match_state
            .as_mut()
            .ok_or("missing match state")?
            .setup = Some(s.clone());
        if s == old {
            return Ok(());
        }
    }
}
fn setup_step(txn: &mut RulesTxn) -> Result<(), String> {
    txn.normalize_setup()?;
    let action = match txn.opening()?.phase.clone() {
        SetupPhase::Shuffle { players, index, .. } => SetupAction::ShuffleWord {
            player: players[0],
            index,
        },
        SetupPhase::Draw { players, .. } => SetupAction::Draw { player: players[0] },
        SetupPhase::Return { players } => SetupAction::Return { player: players[0] },
        SetupPhase::OpeningActions { .. } => {
            let input = txn
                .rules_mut()
                .pending
                .take()
                .ok_or("missing opening input")?;
            let objects = input.objects()?;
            if objects.len() > 1 {
                return Err("opening-hand action takes one card".into());
            }
            SetupAction::OpeningAction {
                player: input.player,
                object: objects.first().copied(),
            }
        }
        SetupPhase::Declare { .. } | SetupPhase::Bottom { .. } => {
            let input = txn
                .rules_mut()
                .pending
                .take()
                .ok_or("missing opening input")?;

            match txn.opening()?.phase {
                SetupPhase::Declare { .. } => SetupAction::Declare {
                    player: input.player,
                    take: input.flag(Flag::Mulligan)?,
                },
                SetupPhase::Bottom { .. } => SetupAction::Bottom {
                    player: input.player,
                    objects: input.objects()?,
                },
                _ => return Err("unexpected opening phase".into()),
            }
        }
        SetupPhase::Finish => SetupAction::Finish,
    };
    txn.commit_batch(
        BatchCause::Setup,
        EventGroup::Occurrence {
            proposed: ProposedEvent::Setup { action },
        },
    )?;
    if matches!(txn.state.rules.frame, Frame::Setup) {
        txn.normalize_setup()?;
    }
    Ok(())
}
fn apply_setup_action(txn: &mut RulesTxn, action: &SetupAction) -> Result<SetupOutcome, String> {
    if !matches!(txn.state.rules.frame, Frame::Setup) {
        return Err("setup event outside setup".into());
    }
    let mut s = txn.opening()?.clone();
    let result = match (action, &mut s.phase) {
        (
            SetupAction::ShuffleWord { player, index },
            SetupPhase::Shuffle {
                players, index: i, ..
            },
        ) if players.first() == Some(player) && i == index && *index > 0 => {
            let sizes = txn.opening_library_sizes;
            let cold = &mut *txn.rules_mut().cold;
            let library = cold
                .libraries
                .get_mut(player)
                .ok_or("missing shuffle library")?;
            if library.len() != sizes[player.0 as usize] as usize
                || *index as usize >= library.len()
            {
                return Err("invalid shuffle range".into());
            }
            let state = cold.match_state.as_mut().ok_or("missing match random")?;
            let seating = state.library_shuffles.seating();
            let ordinal = &mut state.library_shuffles[*player];
            let stream = stream_id(seating, LIBRARY_SHUFFLE, *player, *ordinal)?;
            let word = state.random.word(stream)?;
            let position = OpenStream {
                stream,
                word: state.random.open.unwrap().word - 1,
            };
            let upper = *index + 1;
            let selected = sample_shuffle_word(word, upper);
            if let Some(selected) = selected {
                library.swap(*index as usize, selected as usize);
                if *i == 1 {
                    *ordinal += 1;
                    state.random.open = None;
                    players.remove(0);
                    *i = first_shuffle_index(&sizes, players);
                } else {
                    *i -= 1;
                }
            }
            SetupOutcome::ShuffledWord {
                player: *player,
                index: *index,
                word,
                selected,
                position,
            }
        }
        (
            SetupAction::Draw { player },
            SetupPhase::Draw {
                players, remaining, ..
            },
        ) if players.first() == Some(player) && *remaining > 0 => {
            let card = *txn
                .state
                .rules
                .libraries
                .get(player)
                .and_then(|l| l.first())
                .ok_or("opening draw missing card")?;
            let object = txn
                .state
                .rules
                .objects
                .get(&card)
                .ok_or("opening draw missing object")?
                .id;
            let moved = txn.apply_occurrence(&ProposedEvent::Move {
                object,
                destination: Zone::Hand { owner: *player },
            })?;
            let EventFacts {
                movement: Some(movement),
                ..
            } = moved
            else {
                return Err("opening move result".into());
            };
            *remaining -= 1;
            if *remaining == 0 {
                players.remove(0);
                *remaining = 7;
            }
            SetupOutcome::Moved {
                player: *player,
                moves: vec![movement],
                bottom: vec![],
            }
        }
        (SetupAction::Return { player }, SetupPhase::Return { players })
            if players.first() == Some(player) =>
        {
            let hand = txn
                .state
                .rules
                .objects
                .values()
                .filter(|o| o.zone == (Zone::Hand { owner: *player }))
                .map(|o| o.id)
                .collect::<Vec<_>>();
            if hand.len() > 7 {
                return Err("opening hand range".into());
            }
            txn.remember_opening_redraw(*player);
            let mut moves = vec![];
            for object in hand {
                let EventFacts {
                    movement: Some(movement),
                    ..
                } = txn.apply_occurrence(&ProposedEvent::Move {
                    object,
                    destination: Zone::Library { owner: *player },
                })?
                else {
                    return Err("opening return result".into());
                };
                moves.push(movement);
            }
            players.remove(0);
            SetupOutcome::Moved {
                player: *player,
                moves,
                bottom: vec![],
            }
        }
        (SetupAction::Declare { player, take }, SetupPhase::Declare { players })
            if players.first() == Some(player) =>
        {
            if !txn.is_live(*player)
                || s.players[player.0 as usize].kept
                || (*take
                    && counted(txn.seating(), s.players[*player].mulligans_taken) >= COUNTED_LIMIT)
            {
                return Err("invalid mulligan declaration".into());
            }
            let p = &mut s.players[player.0 as usize];
            if *take {
                p.mulligans_taken = p.mulligans_taken.checked_add(1).ok_or("mulligan count")?;
                s.takers.push(*player);
            } else {
                p.kept = true;
            }
            players.remove(0);
            SetupOutcome::Declared {
                player: *player,
                take: *take,
                mulligans_taken: p.mulligans_taken,
            }
        }
        (SetupAction::Bottom { player, objects }, SetupPhase::Bottom { players })
            if players.first() == Some(player) =>
        {
            let count = usize::from(counted(txn.seating(), s.players[*player].mulligans_taken));
            if !txn.is_live(*player)
                || count != objects.len()
                || objects.iter().collect::<BTreeSet<_>>().len() != count
                || objects.iter().any(|o| {
                    !txn.current(*o)
                        .is_ok_and(|o| o.zone == (Zone::Hand { owner: *player }))
                })
            {
                return Err("invalid opening bottom".into());
            }
            txn.remember_opening_bottom(*player, objects)?;
            let mut moves = vec![];
            for object in objects {
                let EventFacts {
                    movement: Some(movement),
                    ..
                } = txn.apply_occurrence(&ProposedEvent::Move {
                    object: *object,
                    destination: Zone::Library { owner: *player },
                })?
                else {
                    return Err("opening bottom result".into());
                };
                moves.push(movement);
            }
            players.remove(0);
            if counted(txn.seating(), s.players[*player].mulligans_taken) == COUNTED_LIMIT {
                s.players[player.0 as usize].kept = true;
            }
            SetupOutcome::Moved {
                player: *player,
                moves,
                bottom: objects.iter().map(|o| o.card).collect(),
            }
        }
        (SetupAction::OpeningAction { player, object }, SetupPhase::OpeningActions { players })
            if players.first() == Some(player) =>
        {
            let Some(object) = object else {
                players.remove(0);
                return finish_opening_action(
                    txn,
                    s,
                    SetupOutcome::OpeningActionsDone { player: *player },
                );
            };
            if !opening_action_cards(txn, *player).contains(object) {
                return Err("invalid opening-hand action".into());
            }
            let action = txn
                .card_definition(object.card)
                .map_err(|e| e.to_string())?
                .opening_hand_action
                .clone();
            match action {
                // CR 103.6a: the owner begins the game with it on the
                // battlefield, under their control.
                Some(OpeningHandAction::BeginOnBattlefield) => {
                    let EventFacts {
                        movement: Some(movement),
                        ..
                    } = txn.apply_occurrence(&ProposedEvent::Move {
                        object: *object,
                        destination: Zone::Battlefield,
                    })?
                    else {
                        return Err("opening-hand action result".into());
                    };
                    SetupOutcome::Moved {
                        player: *player,
                        moves: vec![movement],
                        bottom: vec![],
                    }
                }
                // CR 103.6b: the card stays in hand, revealed, and its
                // delayed trigger waits for the first turn.
                Some(OpeningHandAction::Reveal { .. }) => {
                    txn.reveal_opening_hand_card(*player, *object)?;
                    SetupOutcome::Revealed {
                        player: *player,
                        object: *object,
                    }
                }
                None => return Err("invalid opening-hand action".into()),
            }
        }
        (SetupAction::Finish, SetupPhase::Finish) => {
            let player = *txn
                .setup_order()
                .first()
                .ok_or("no surviving opening player")?;
            // CR 103.6a, 302.6: a permanent begun on the battlefield has been
            // under its controller's control since before the first turn
            // began, and no turn has begun yet (CR 103.8), so nothing setup
            // did happened "this turn": its entry turn is 0, before turn 1.
            txn.rules_mut().history.records.clear();
            for o in txn.rules_mut().objects.values_mut() {
                if o.zone == Zone::Battlefield {
                    o.battlefield_entry_turn = Some(0);
                    o.attack_ready |= o.controller == player;
                }
            }
            txn.rules_mut().active = Some(player);
            txn.rules_mut().turn_owner = player;
            let mut order = TurnOrder::from_seat(player);
            // CR 103.8a, 103.8c: only the first of two players goes without.
            if !txn.seating().multiplayer() {
                let once = SkipTimes::Next { count: 1 };
                order.skip(player, (TurnPart::Draw, once, SkipDuring::ThisTurn))?;
            }
            txn.rules_mut().turn_order = order;
            txn.rules_mut().priority = player;
            let (number, round) = (txn.state.rules.turn.number, 1);
            txn.rules_mut().turn = Shared::new(TurnState::new(number, round, TurnStep::Untap));
            if let Some(events) = &mut txn.table_events {
                events.push(publish::table_events::Beat::TurnBegan(
                    player, number, round, false,
                ));
            }
            txn.rules_mut().frame = Frame::EnterStep;
            txn.rules_mut()
                .match_state
                .as_mut()
                .ok_or("missing match state")?
                .setup = None;
            return Ok(SetupOutcome::Complete {
                starting_player: player,
            });
        }
        _ => return Err("setup event does not match durable phase".into()),
    };
    txn.rules_mut()
        .match_state
        .as_mut()
        .ok_or("missing match state")?
        .setup = Some(s);
    Ok(result)
}
fn finish_opening_action(
    txn: &mut RulesTxn,
    s: OpeningSetup,
    outcome: SetupOutcome,
) -> Result<SetupOutcome, String> {
    txn.rules_mut()
        .match_state
        .as_mut()
        .ok_or("missing match state")?
        .setup = Some(s);
    Ok(outcome)
}
fn revalidate_setup_departure(txn: &mut RulesTxn) -> Result<(), String> {
    txn.normalize_setup()
}
fn validate_match_state(txn: &RulesTxn) -> Result<(), String> {
    match (txn.prepared.match_start(), &txn.state.rules.match_state) {
        // A seeded private board always carries its library randomness.
        (None, None) if txn.prepared.config.initial.seed.is_some() => {
            Err("snapshot scenario seed without match randomness".into())
        }
        (None, None) => Ok(()),
        // A seeded private board can run resolving shuffles and
        // random effects. Its untouched setup and table streams stay empty.
        (None, Some(s)) => {
            if Some(s.random.seed) != txn.prepared.config.initial.seed
                || s.random.version != 2
                || s.setup.is_some()
                || s.random.table != 0
                || s.library_shuffles
                    .iter()
                    .chain(&s.random.seat_random)
                    .any(|n| *n > ORDINAL_LIMIT)
                || s.random.open.is_some_and(|p| {
                    !s.valid_open_stream(p)
                        || !txn.state.rules.levels().any(|(frame, _)| match frame {
                            Frame::Kernel { task } => task.random_stream() == Some(p.stream),
                            Frame::Payment {
                                order: Some(order), ..
                            } => order.random_stream() == Some(p.stream),
                            Frame::Paying { payment } => payment.random_stream() == Some(p.stream),
                            Frame::Fault { .. } => true,
                            _ => false,
                        })
                })
            {
                return Err("snapshot scenario random identity".into());
            }
            Ok(())
        }
        (Some((seed, _)), Some(s)) => {
            if s.random.version != 2
                || s.random.seed != seed
                || s.random.table > ORDINAL_LIMIT
                || s.library_shuffles
                    .iter()
                    .chain(&s.random.seat_random)
                    .any(|n| *n > ORDINAL_LIMIT)
                || s.random.open.is_some_and(|p| !s.valid_open_stream(p))
            {
                return Err("snapshot random identity".into());
            }
            if let Some(setup) = &s.setup {
                if !matches!(
                    txn.state.rules.frame,
                    Frame::Setup | Frame::Fault { .. } | Frame::Finished { .. }
                ) || counted(txn.seating(), setup.round) > COUNTED_LIMIT
                    || setup
                        .players
                        .iter()
                        .any(|p| counted(txn.seating(), p.mulligans_taken) > COUNTED_LIMIT)
                {
                    return Err("snapshot opening phase".into());
                }
                let queues: Vec<&[PlayerId]> = match &setup.phase {
                    SetupPhase::Shuffle { players, index, .. } => {
                        if *index == 0
                            || *index > first_shuffle_index(&txn.opening_library_sizes, players)
                        {
                            return Err("snapshot shuffle index".into());
                        }
                        vec![players]
                    }
                    SetupPhase::Draw {
                        players, remaining, ..
                    } => {
                        if *remaining == 0 || *remaining > 7 {
                            return Err("snapshot opening draw range".into());
                        }
                        vec![players]
                    }
                    SetupPhase::Declare { players }
                    | SetupPhase::Return { players }
                    | SetupPhase::Bottom { players }
                    | SetupPhase::OpeningActions { players } => vec![players],
                    SetupPhase::Finish => vec![],
                };
                for queue in queues
                    .into_iter()
                    .chain(std::iter::once(setup.takers.as_slice()))
                {
                    if queue.iter().any(|p| !txn.seating().has(*p))
                        || queue.iter().collect::<BTreeSet<_>>().len() != queue.len()
                    {
                        return Err("snapshot opening seats".into());
                    }
                }
            } else if matches!(txn.state.rules.frame, Frame::Setup) {
                return Err("snapshot missing opening state".into());
            }
            Ok(())
        }
        _ => Err("snapshot match mode mismatch".into()),
    }
}
