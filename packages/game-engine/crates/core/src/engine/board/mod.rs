//! Starting a Commander game from a board set up by hand, in a main phase
//! with an empty stack. A fact the engine can't take is refused by type,
//! never dropped, and loading records nothing as having happened.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
mod export;
mod inspect;
mod load;
mod tokens;
mod types;

use super::*;
pub use export::export_board;
pub(super) use load::load;
use mtg_contracts::bulk_catalog::{BulkArtifact, ValidatedCatalog};
use mtg_contracts::kir::CounterKind;
pub use types::*;

pub const BOARD_PROFILE: &str = "commander-board";

/// A board, the card or token each of its handles became, and its tokens
/// in the order of their ids.
pub struct LoadedBoard {
    board: BoardStart,
    cards: BTreeMap<BoardHandle, CardId>,
    tokens: Vec<tokens::LoadedToken>,
}

impl LoadedBoard {
    fn card(&self, handle: &BoardHandle) -> Result<CardId, String> {
        let card = self.cards.get(handle).copied();
        card.ok_or_else(|| "board handle names no card".into())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum BoardAdmissionError {
    Refused {
        refusals: Vec<BoardRefusal>,
    },
    /// Not valid, or not exactly [`board_catalog`]'s cards.
    InvalidCatalog {
        detail: String,
    },
    Internal {
        detail: String,
    },
}
impl std::fmt::Display for BoardAdmissionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for BoardAdmissionError {}

/// Every reason `board` can't start a game, by the cards `artifact` holds.
/// Empty: [`Prepared::admit_board`] takes it.
pub fn inspect_board(
    artifact: &BulkArtifact,
    board: &BoardStart,
) -> Result<Vec<BoardRefusal>, String> {
    let refusals = inspect::single_facts(board, &|id| compiled_definition(artifact, id));
    if !refusals.is_empty() {
        return Ok(refusals);
    }
    let projection =
        ValidatedCatalog::detached(board_catalog(artifact.catalog().catalog(), board)?)?;
    inspect::opening(&prepare(
        projection.shared_catalog(),
        projection.digest().into(),
        board.clone(),
        [0; 32],
    )?)
}

/// The part of `catalog` that `board` plays with: its cards, and the makers
/// its tokens' text comes from.
pub fn board_catalog(catalog: &Catalog, board: &BoardStart) -> Result<Catalog, String> {
    project_catalog(catalog, tokens::catalog_ids(board, &held_by(catalog)))
}

fn held_by<'c>(catalog: &'c Catalog) -> impl Fn(&str) -> Result<&'c Definition, CardGapIssue> {
    move |id| {
        catalog
            .definition_by_oracle_id(id)
            .ok_or_else(|| CardGapIssue::new(CardGapCode::ArchiveMissing))
    }
}

impl Prepared {
    pub(in crate::engine) fn loaded_board(&self) -> Option<&LoadedBoard> {
        match &self.match_source {
            Some(PreparedMatch::Board(loaded)) => Some(loaded),
            _ => None,
        }
    }

    /// A Commander game that starts from `board`. `catalog` is exactly
    /// [`board_catalog`]; `seed` runs its shuffles and random effects.
    pub fn admit_board(
        catalog: Catalog,
        board: BoardStart,
        seed: [u8; 32],
    ) -> Result<Self, BoardAdmissionError> {
        let invalid = |detail| BoardAdmissionError::InvalidCatalog { detail };
        let internal = |detail| BoardAdmissionError::Internal { detail };
        let admit = |refusals: Vec<BoardRefusal>| match refusals.is_empty() {
            true => Ok(()),
            false => Err(BoardAdmissionError::Refused { refusals }),
        };
        catalog.validate().map_err(invalid)?;
        admit(inspect::single_facts(&board, &held_by(&catalog)))?;
        let wanted = tokens::catalog_ids(&board, &held_by(&catalog));
        if (catalog.definitions.iter()).any(|d| !wanted.contains(d.oracle_id.as_str())) {
            return Err(invalid("a definition is not one of the board's".into()));
        }
        let catalog_digest = digest(&catalog).map_err(invalid)?;
        let prepared = prepare(Arc::new(catalog), catalog_digest, board, seed).map_err(internal)?;
        admit(inspect::opening(&prepared).map_err(internal)?)?;
        Ok(prepared)
    }
}

impl BoardStart {
    fn player(&self, seat: PlayerId) -> Option<&BoardPlayer> {
        match self.seats.get(usize::from(seat.0))? {
            BoardSeat::Playing(player) => Some(player),
            BoardSeat::Unused => None,
        }
    }

    fn players(&self) -> impl Iterator<Item = (PlayerId, &BoardPlayer)> {
        (0..4)
            .map(PlayerId)
            .filter_map(|seat| Some((seat, self.player(seat)?)))
    }

    /// Every card, with its owner: the battlefield, then each seat's lists.
    pub fn owned_cards(&self) -> impl Iterator<Item = (PlayerId, &BoardHandle, &str)> {
        let permanents = self.battlefield.iter().filter_map(|permanent| {
            Some((permanent.owner, &permanent.handle, permanent.kind.card()?))
        });
        permanents.chain(self.players().flat_map(|(seat, player)| {
            player
                .lists(seat)
                .into_iter()
                .flat_map(|(_, cards)| cards)
                .map(move |card| (seat, &card.handle, card.oracle_id.as_str()))
        }))
    }

    fn oracle_ids(&self) -> BTreeSet<&str> {
        self.owned_cards().map(|(_, _, id)| id).collect()
    }
}

impl BoardPlayer {
    /// Each list of cards outside the battlefield, with its zone.
    fn lists(&self, owner: PlayerId) -> [(Zone, &[BoardCard]); 5] {
        [
            (Zone::Hand { owner }, &self.hand),
            (Zone::Library { owner }, &self.library),
            (Zone::Graveyard { owner }, &self.graveyard),
            (Zone::Exile, &self.exile),
            (Zone::Command { owner }, &self.command),
        ]
    }
}

impl BoardPermanentKind {
    /// The Oracle ID of the physical card; a token has none.
    fn card(&self) -> Option<&str> {
        match self {
            Self::Card { oracle_id } => Some(oracle_id),
            Self::Copy { card, .. } => card.as_deref(),
            Self::Token(_) => None,
        }
    }
}

/// CR 702.146a, 712.9: `card` can become a permanent with its back face up.
fn enters_back_up(card: &Definition) -> bool {
    card.layout == FaceLayout::ModalDoubleFaced || card.transformed_cast_cost().is_some()
}

/// CR 122.1: the counter `name` stands for, unless it is the generic one or
/// its rules don't execute.
fn counter_kind(name: &str) -> Option<CounterKind> {
    match name {
        "generic" => None,
        "loyalty" => Some(CounterKind::Loyalty),
        name => CounterKind::printed(name),
    }
}

/// The name [`counter_kind`] reads back as `kind`.
fn counter_name(kind: &CounterKind) -> String {
    match kind {
        CounterKind::Keyword { keyword } => mtg_view::keyword_wire(*keyword),
        kind => mtg_view::counter_kind_label(kind),
    }
}

fn prepare(
    catalog: Arc<Catalog>,
    catalog_digest: String,
    board: BoardStart,
    seed: [u8; 32],
) -> Result<Prepared, String> {
    let profile_digest = digest(&(BOARD_PROFILE, &catalog_digest, &board, seed))?;
    let mut cards = card_ids(&board);
    let config = physical_config(&board, &cards, seed);
    let mut tokens = vec![];
    for (handle, card, token) in tokens::loaded(&board, &held_by(&catalog))? {
        cards.insert(handle, card);
        tokens.push(token);
    }
    let loaded = LoadedBoard {
        board,
        cards,
        tokens,
    };
    Ok(Prepared {
        config,
        match_source: Some(PreparedMatch::Board(Arc::new(loaded))),
        listings: Default::default(),
        catalog,
        catalog_digest,
        profile_digest,
        #[cfg(feature = "testkit")]
        stack_limit: None,
    })
}

/// The ids a pod's decks would get: by owner, commanders first, then by
/// Oracle ID, so that an id says nothing of where its card is.
fn card_ids(board: &BoardStart) -> BTreeMap<BoardHandle, CardId> {
    let mut owned: [Vec<_>; 4] = Default::default();
    for (owner, handle, oracle_id) in board.owned_cards() {
        let commander = board
            .player(owner)
            .is_some_and(|p| p.commanders.iter().any(|c| c.card == *handle));
        owned[usize::from(owner.0)].push((!commander, oracle_id, handle));
    }
    let mut ids = BTreeMap::new();
    for (seat, mut cards) in owned.into_iter().enumerate() {
        cards.sort_unstable();
        for (offset, (_, _, handle)) in cards.into_iter().enumerate() {
            let id = CardId((seat * capacities::OWNED_LIMIT + offset) as u32);
            ids.insert(handle.clone(), id);
        }
    }
    ids
}

/// The board's cards as a scenario lists them: the battlefield in timestamp
/// order, then each seat's lists.
fn physical_config(
    board: &BoardStart,
    ids: &BTreeMap<BoardHandle, CardId>,
    seed: [u8; 32],
) -> ScenarioConfig {
    let mut cards = Vec::with_capacity(ids.len());
    for permanent in &board.battlefield {
        if let Some(oracle_id) = permanent.kind.card() {
            cards.push(CardSetup {
                id: ids[&permanent.handle],
                oracle_id: oracle_id.into(),
                owner: permanent.owner,
                controller: permanent.controller,
                zone: Zone::Battlefield,
            });
        }
    }
    let mut initial = ScenarioInitial {
        turn_step: board.step,
        seed: Some(seed),
        ..ScenarioInitial::default()
    };
    let mut commanders = vec![];
    for (owner, player) in board.players() {
        initial.life[usize::from(owner.0)] = player.starting_life.clone();
        commanders.extend(player.commanders.iter().map(|c| ids[&c.card]));
        for (zone, list) in player.lists(owner) {
            cards.extend(list.iter().map(|card| CardSetup {
                id: ids[&card.handle],
                oracle_id: card.oracle_id.clone(),
                owner,
                controller: owner,
                zone,
            }));
        }
        let library = player.library.iter().map(|c| ids[&c.handle]).collect();
        initial.libraries.insert(owner, library);
    }
    ScenarioConfig {
        mode: Mode::CommanderMatch,
        players: 4,
        profile: BOARD_PROFILE.into(),
        commanders,
        cards,
        initial,
    }
}
