//! How a match starts: a deck for each player, or a board set up by hand. Every saved
//! start (registry, lifecycle, worker bootstrap) is this one type.
use mtg_contracts::{Catalog, format::FormatId};
use mtg_core::{
    BOARD_PROFILE, BoardCopyOf, BoardHandle, BoardHost, BoardPermanentKind, BoardStart, CardId,
    DeckEntry, Decklist, HOSTED_DYNAMIC_PROFILE, MatchConfig, PlayerId, Prepared,
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};

/// A request that carries decks, or none. Six decks of 100 different cards,
/// each with a look, are about 105 KiB.
pub const MAX_REQUEST_BYTES: usize = 128 * 1024;
/// A request that carries a board. The largest legal board is 600 cards and
/// 256 tokens: a permanent with every field and full handles is about 700
/// bytes, a token's own facts about 600 more and its makers 620, and a look
/// with its handle about 130, so under 1.2 MiB in all. The site also takes no
/// larger body than 1.5 MiB.
pub const MAX_BOARD_REQUEST_BYTES: usize = 1_248 * 1024;
/// A saved start: a board's omitted optional fields are written out as null.
pub const MAX_START_BYTES: usize = 1536 * 1024;
/// Handles are the sender's text. Rows over the legal count still get their
/// refusals, up to this many.
const MAX_HANDLE_BYTES: usize = 64;
const MAX_BOARD_ROWS: usize = 1_024;
/// Makers, and keywords, of one token. Each maker's whole text is searched for
/// the token, and each keyword is looked for in the token's text.
const MAX_TOKEN_NAMES: usize = 16;

const MAX_LOOK_BYTES: usize = 64;

/// By seat and Oracle ID, what each copy looks like: any short text the
/// product chose, or none. Empty, or one row for each deck. A seat gets the
/// looks of the cards it sees.
pub type DeckLooks = Vec<BTreeMap<String, Vec<Option<String>>>>;
/// The same for a board, by the handle of a card.
pub type BoardLooks = BTreeMap<BoardHandle, String>;
/// A match's looks by physical card. Beside the game and never in it.
pub type CardLooks = Arc<BTreeMap<CardId, String>>;

pub(crate) fn no_looks(looks: &DeckLooks) -> bool {
    looks.iter().all(BTreeMap::is_empty)
}

/// Neither Debug nor logged: it holds the seed and every hidden card.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum MatchStart {
    Decks {
        config: MatchConfig,
        #[serde(default, skip_serializing_if = "no_looks")]
        looks: DeckLooks,
    },
    Board {
        board: Box<BoardStart>,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        looks: BoardLooks,
        seed: [u8; 32],
    },
}
impl From<MatchConfig> for MatchStart {
    fn from(config: MatchConfig) -> Self {
        Self::Decks {
            config,
            looks: Default::default(),
        }
    }
}
impl MatchStart {
    /// Admits the start with exactly its own cards. A refused board's reasons
    /// name its cards, so they stay out of the error.
    pub fn prepare(&self, catalog: Catalog) -> Result<Prepared, String> {
        match self {
            Self::Decks { config, .. } => Prepared::admit_pod(catalog, config.clone())
                .map(|prepared| prepared.with_card_names(crate::bulk::card_names))
                .map_err(|e| format!("match admission: {e:?}")),
            Self::Board { board, seed, .. } => {
                if !bounded(board) {
                    return Err("board exceeds bound".into());
                }
                Prepared::admit_board(
                    catalog,
                    (**board).clone(),
                    *seed,
                    Some(crate::bulk::card_names),
                )
                .map_err(|_| "board is not admitted".into())
            }
        }
    }
    /// Whether every look is short and belongs to a card of this start.
    pub fn check_looks(&self) -> Result<(), String> {
        let short = |look: &String| (1..=MAX_LOOK_BYTES).contains(&look.len());
        let fit = match self {
            Self::Decks { config, looks } => {
                let one_each = looks.is_empty() || looks.len() == config.decks.len();
                one_each
                    && config.decks.iter().zip(looks).all(|(deck, looks)| {
                        looks.iter().all(|(oracle_id, copies)| {
                            let row = deck.cards.iter().find(|row| row.oracle_id == *oracle_id);
                            row.is_some_and(|row| copies.len() <= row.count as usize)
                                && copies.iter().flatten().all(short)
                        })
                    })
            }
            Self::Board { board, looks, .. } => looks.iter().all(|(handle, look)| {
                short(look) && board.owned_cards().any(|(_, card, _)| card == handle)
            }),
        };
        fit.then_some(())
            .ok_or_else(|| "looks do not fit the start's cards".into())
    }
    /// Each look at the physical card that `prepared`, made from this start,
    /// gave it. Which of a card's equal copies gets which look is arbitrary.
    pub fn looks(&self, prepared: &Prepared) -> CardLooks {
        let cards = match self {
            Self::Decks { config, looks } => (config.decks.seating().all())
                .zip(looks)
                .flat_map(|(seat, looks)| {
                    looks.iter().flat_map(move |(oracle_id, copies)| {
                        let cards = prepared.copies_of(seat, oracle_id);
                        cards
                            .zip(copies)
                            .filter_map(|(card, look)| Some((card, look.clone()?)))
                    })
                })
                .collect(),
            Self::Board { looks, .. } => looks
                .iter()
                .filter_map(|(handle, look)| Some((prepared.board_card(handle)?, look.clone())))
                .collect(),
        };
        Arc::new(cards)
    }
    pub fn profile(&self) -> &str {
        match self {
            Self::Decks { config, .. } => &config.profile,
            Self::Board { .. } => BOARD_PROFILE,
        }
    }
    /// A board plays any card the dynamic profile does, under its policy.
    pub fn policy_digest(&self) -> Result<String, String> {
        match self {
            Self::Decks { config, .. } => mtg_core::policy_digest(&config.profile, config.format),
            // A board names its own life and commanders: no format's row reaches it.
            Self::Board { .. } => {
                mtg_core::policy_digest(HOSTED_DYNAMIC_PROFILE, FormatId::of_fixed_profiles())
            }
        }
    }
    /// Its catalog is a projection of the shipped bulk catalog.
    pub fn is_projected(&self) -> bool {
        match self {
            Self::Decks { config, .. } => config.profile == HOSTED_DYNAMIC_PROFILE,
            Self::Board { .. } => true,
        }
    }
    /// `drawn`: the starting player came from the seed too, and may differ.
    pub fn same_but_seed(&self, other: &Self, drawn: bool) -> bool {
        match (self, other) {
            (
                Self::Decks { config, looks },
                Self::Decks {
                    config: b,
                    looks: others,
                },
            ) => {
                let same = MatchConfig {
                    seed: b.seed,
                    starting_player: if drawn {
                        b.starting_player
                    } else {
                        config.starting_player
                    },
                    ..config.clone()
                };
                same == *b && looks == others
            }
            (
                Self::Board { board, looks, .. },
                Self::Board {
                    board: b,
                    looks: others,
                    ..
                },
            ) => board == b && looks == others,
            _ => false,
        }
    }
    pub fn starting_player(&self) -> PlayerId {
        match self {
            Self::Decks { config, .. } => config.starting_player,
            Self::Board { board, .. } => board.active,
        }
    }
    /// The open decklists: a board's are each seat's own cards, without where
    /// any of them is.
    pub fn decks(&self) -> mtg_core::Seats<Decklist> {
        match self {
            Self::Decks { config, .. } => config.decks.clone(),
            Self::Board { board, .. } => board.seats.seating().seats(|seat| {
                let owned = || {
                    board
                        .owned_cards()
                        .filter(move |(owner, ..)| *owner == seat)
                };
                let mut counts = BTreeMap::new();
                for (_, _, oracle_id) in owned() {
                    *counts.entry(oracle_id).or_insert(0) += 1;
                }
                let commanders = &board.seats[seat].commanders;
                let commander = |handle: &BoardHandle| commanders.iter().any(|c| c.card == *handle);
                Decklist {
                    commanders: owned()
                        .filter(|(_, handle, _)| commander(handle))
                        .map(|(_, _, oracle_id)| oracle_id.into())
                        .collect(),
                    cards: counts
                        .into_iter()
                        .map(|(oracle_id, count)| DeckEntry {
                            oracle_id: oracle_id.into(),
                            count,
                        })
                        .collect(),
                }
            }),
        }
    }
}

/// Whether a board's handles, rows and token lists are few and short enough to
/// look at.
pub fn bounded(board: &BoardStart) -> bool {
    let covered = || board.battlefield.iter().flat_map(|p| &p.merged);
    let exiled = || {
        board
            .battlefield
            .iter()
            .filter_map(|p| p.exiled_with.as_ref())
    };
    let mut rows = board.battlefield.len() + covered().count() + exiled().flatten().count();
    let mut handles: Vec<_> = board.battlefield.iter().map(|p| &p.handle).collect();
    handles.extend(covered().map(|part| &part.handle));
    handles.extend(exiled().flatten());
    handles.extend(
        board
            .battlefield
            .iter()
            .filter_map(|p| match &p.attached_to {
                Some(BoardHost::Permanent(host)) => Some(host),
                _ => None,
            }),
    );
    for player in &board.seats {
        handles.extend(player.commanders.iter().map(|c| &c.card));
        for list in [
            &player.hand,
            &player.library,
            &player.graveyard,
            &player.exile,
            &player.command,
        ] {
            rows += list.len();
            handles.extend(list.iter().map(|card| &card.handle));
        }
    }
    let kinds = board.battlefield.iter().map(|p| &p.kind);
    let mut kinds = kinds.chain(covered().map(|part| &part.kind));
    let tokens_fit = kinds.all(|kind| match kind {
        BoardPermanentKind::Token(token)
        | BoardPermanentKind::Copy {
            of: BoardCopyOf::Token(token),
            ..
        } => {
            let keywords = token.keywords.as_ref().map_or(0, Vec::len);
            token.makers.len().max(keywords) <= MAX_TOKEN_NAMES
        }
        _ => true,
    });
    tokens_fit && rows <= MAX_BOARD_ROWS && handles.iter().all(|h| h.0.len() <= MAX_HANDLE_BYTES)
}
