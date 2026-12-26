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
use copiable_identity::ValuesKey;
pub use export::{board_ready, export_board};
pub(super) use load::load;
use mtg_contracts::bulk_catalog::{BulkArtifact, ValidatedCatalog};
use mtg_contracts::card_names::CardNames;
use mtg_contracts::kir::{CopyChange, CounterKind, Destination, EntryFace, StaticEffect, Verb};
use mtg_view::VisibleAnswer;
use naming::{NameTable, Nameable};
pub use types::*;

pub const BOARD_PROFILE: &str = "commander-board";

/// A board, the card or token each of its handles became, and its tokens,
/// then what its copying cards are copies of, in the order of their ids.
pub struct LoadedBoard {
    board: BoardStart,
    pub(in crate::engine) cards: BTreeMap<BoardHandle, CardId>,
    /// CR 731.2c: by the handle of a permanent with others under it, the
    /// card or token that was there first, which its one object keeps.
    firsts: BTreeMap<BoardHandle, CardId>,
    tokens: Vec<tokens::LoadedToken>,
    /// Each permanent's `links`, in the order given.
    links: Vec<LoadedLink>,
}

/// CR 607.2a, 610.3: a card in exile and the permanent that exiled it.
#[derive(PartialEq, Eq)]
struct LoadedLink {
    source: CardId,
    other: CardId,
    kind: BoardLinkKind,
    until_leaves: bool,
}

impl LoadedBoard {
    fn card(&self, handle: &BoardHandle) -> Result<CardId, String> {
        let card = self.cards.get(handle).copied();
        card.ok_or_else(|| "board handle names no card".into())
    }

    /// The card or token whose object the permanent `handle` is.
    fn row(&self, handle: &BoardHandle) -> Result<CardId, String> {
        let first = self.firsts.get(handle).copied();
        first.map_or_else(|| self.card(handle), Ok)
    }

    pub(in crate::engine) fn on(
        &self,
        host: ObjectId,
        card: ObjectId,
        kind: mtg_contracts::kir::LinkKind,
    ) -> bool {
        kind == mtg_contracts::kir::LinkKind::Encoded
            && host.incarnation == 0
            && card.incarnation == 0
            && self.links.contains(&LoadedLink {
                source: host.card,
                other: card.card,
                kind: BoardLinkKind::Encoded,
                until_leaves: false,
            })
    }

    /// CR 400.7: whether the board says `source` exiled `exiled`, both still
    /// the objects it loaded, which had not moved.
    pub(in crate::engine) fn links(
        &self,
        source: ObjectId,
        exiled: ObjectId,
        until_leaves: bool,
    ) -> bool {
        source.incarnation == 0
            && exiled.incarnation == 0
            && self.links.contains(&LoadedLink {
                source: source.card,
                other: exiled.card,
                kind: BoardLinkKind::Exiled,
                until_leaves,
            })
    }
}

/// CR 731.2: one card or token of a board's permanent.
#[derive(Clone, Copy)]
struct Part<'b> {
    handle: &'b BoardHandle,
    kind: &'b BoardPermanentKind,
    owner: PlayerId,
    back_face: bool,
    face_down: Option<BoardFaceDown>,
}

impl Part<'_> {
    /// CR 702.140a: whether it could have been a mutating spell. One that
    /// has another reason to be refused counts as one.
    fn mutates(&self, lookup: &inspect::Lookup<'_>) -> bool {
        let printed = |card: &Definition| {
            let program = card.alternative().and_then(|(_, option)| option.program());
            program.is_some_and(|program| matches!(program.resolution, SpellResolution::Merge))
        };
        self.face_down.is_none()
            && match (self.kind, self.kind.token()) {
                (BoardPermanentKind::Card { oracle_id }, _) => {
                    lookup(oracle_id).map_or(true, printed)
                }
                (_, Some(BoardTokenIs::CopyOf(id))) => lookup(id).map_or(true, printed),
                (_, Some(BoardTokenIs::Described(_))) => false,
                (_, None) => true,
            }
    }
}

/// Which of a permanent's `parts` was there first, where one couldn't have
/// been a mutating spell; else the bottom one, as nothing tells them apart.
fn first_part(parts: &[Part<'_>], lookup: &inspect::Lookup<'_>) -> usize {
    let place = |wanted: &dyn Fn(&Part<'_>) -> bool| parts.iter().position(wanted);
    place(&|part| part.face_down.is_some())
        .or_else(|| place(&|part| matches!(part.kind.token(), Some(BoardTokenIs::Described(_)))))
        .or_else(|| place(&|part| !part.mutates(lookup)))
        .unwrap_or(parts.len() - 1)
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
/// Empty: [`Prepared::admit_board`] takes it with the same `names`.
pub fn inspect_board(
    artifact: &BulkArtifact,
    board: &BoardStart,
    names: Option<NameTable>,
) -> Result<Vec<BoardRefusal>, String> {
    let every = every_name(board, names)?;
    let own = (every.is_none() && names_a_card(board))
        .then(|| board_catalog(artifact.catalog().catalog(), board))
        .transpose()?;
    let names = Nameable {
        every,
        own: own.as_ref().unwrap_or(artifact.catalog().catalog()),
    };
    let refusals = inspect::single_facts(board, &|id| compiled_definition(artifact, id), &names);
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

/// The table, if `board` names a card.
fn every_name(
    board: &BoardStart,
    names: Option<NameTable>,
) -> Result<Option<&'static CardNames>, String> {
    (names.filter(|_| names_a_card(board)))
        .map(|names| names())
        .transpose()
}

fn names_a_card(board: &BoardStart) -> bool {
    let mut answers = board.battlefield.iter().flat_map(|p| &p.remembered);
    answers.any(|answer| matches!(answer, VisibleAnswer::CardName { .. }))
}

/// The part of `catalog` that `board` plays with: its cards, and those they
/// or its tokens copy or whose text makes the tokens.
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

    /// The Oracle ID of every card whose text is in the game: its cards, and
    /// those the board's tokens and cards copy. The catalog also holds the
    /// makers of the board's tokens, whose own text is in no game.
    pub(in crate::engine) fn cards_with_text(&self) -> BTreeSet<&str> {
        let loaded = self.loaded_board().into_iter();
        let copied = loaded
            .flat_map(|board| &board.tokens)
            .filter_map(|token| token.identity.spec.copied_oracle_id());
        let cards = self.config.cards.iter();
        cards
            .map(|card| card.oracle_id.as_str())
            .chain(copied)
            .collect()
    }

    /// A Commander game that starts from `board`. `catalog` is exactly
    /// [`board_catalog`]; `seed` runs its shuffles and random effects, and
    /// `names` are every card's, as in [`Prepared::with_card_names`].
    pub fn admit_board(
        catalog: Catalog,
        board: BoardStart,
        seed: [u8; 32],
        names: Option<NameTable>,
    ) -> Result<Self, BoardAdmissionError> {
        let invalid = |detail| BoardAdmissionError::InvalidCatalog { detail };
        let internal = |detail| BoardAdmissionError::Internal { detail };
        let admit = |refusals: Vec<BoardRefusal>| match refusals.is_empty() {
            true => Ok(()),
            false => Err(BoardAdmissionError::Refused { refusals }),
        };
        catalog.validate().map_err(invalid)?;
        let nameable = Nameable {
            every: every_name(&board, names).map_err(internal)?,
            own: &catalog,
        };
        admit(inspect::single_facts(&board, &held_by(&catalog), &nameable))?;
        let wanted = tokens::catalog_ids(&board, &held_by(&catalog));
        if (catalog.definitions.iter()).any(|d| !wanted.contains(d.oracle_id.as_str())) {
            return Err(invalid("a definition is not one of the board's".into()));
        }
        let catalog_digest = digest(&catalog).map_err(invalid)?;
        let mut prepared =
            prepare(Arc::new(catalog), catalog_digest, board, seed).map_err(internal)?;
        prepared.names = names;
        admit(inspect::opening(&prepared).map_err(internal)?)?;
        Ok(prepared)
    }
}

impl BoardStart {
    fn player(&self, seat: PlayerId) -> Option<&BoardPlayer> {
        self.seats.get(usize::from(seat.0))
    }

    fn players(&self) -> impl Iterator<Item = (PlayerId, &BoardPlayer)> {
        self.seats.by_seat()
    }

    /// Every card, with its owner: the battlefield, then each seat's lists.
    pub fn owned_cards(&self) -> impl Iterator<Item = (PlayerId, &BoardHandle, &str)> {
        let parts = self.battlefield.iter().flat_map(BoardPermanent::parts);
        let permanents =
            parts.filter_map(|part| Some((part.owner, part.handle, part.kind.card()?)));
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

impl BoardPermanent {
    /// CR 731.2: every card and token it is, topmost first.
    fn parts(&self) -> impl Iterator<Item = Part<'_>> {
        let top = Part {
            handle: &self.handle,
            kind: &self.kind,
            owner: self.owner,
            back_face: self.back_face,
            face_down: self.face_down,
        };
        let under = self.merged.iter().map(|part| Part {
            handle: &part.handle,
            kind: &part.kind,
            owner: part.owner,
            back_face: part.back_face,
            face_down: part.face_down,
        });
        std::iter::once(top).chain(under)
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

/// What a board's token is, or its card is a copy of: a token by its own
/// facts, or a copy of a card.
#[derive(Clone, Copy)]
enum BoardTokenIs<'b> {
    Described(&'b BoardToken),
    /// CR 707.2: by the card's Oracle ID. The card itself need not be in the game.
    CopyOf(&'b str),
}

impl BoardPermanentKind {
    /// Where its values come from, unless they are its own card's.
    fn values(&self) -> Option<BoardTokenIs<'_>> {
        match self {
            Self::Token(token)
            | Self::Copy {
                of: BoardCopyOf::Token(token),
                ..
            } => Some(BoardTokenIs::Described(token)),
            Self::Copy {
                of: BoardCopyOf::Card { oracle_id },
                ..
            } => Some(BoardTokenIs::CopyOf(oracle_id)),
            Self::Card { .. } => None,
        }
    }

    /// The token this is; `None` for a card, whatever it copies.
    fn token(&self) -> Option<BoardTokenIs<'_>> {
        self.values().filter(|_| self.card().is_none())
    }

    /// CR 707.5: what this card is a copy of; `None` for a token.
    fn copying(&self) -> Option<BoardTokenIs<'_>> {
        self.values().filter(|_| self.card().is_some())
    }

    /// The Oracle ID of the physical card; a token has none.
    fn card(&self) -> Option<&str> {
        match self {
            Self::Card { oracle_id } => Some(oracle_id),
            Self::Copy { card, .. } => card.as_deref(),
            Self::Token(_) => None,
        }
    }
}

/// CR 702.145b, 702.146a, 712.9, 712.11a: `card` can become a permanent with
/// its back face up: it is modal, has daybound, is cast transformed, or its
/// own text returns it transformed.
fn enters_back_up(card: &Definition) -> bool {
    card.layout == FaceLayout::ModalDoubleFaced
        || card.layout.prototype()
        || (card.keywords).has(mtg_contracts::KeywordAbility::Daybound)
        || card.transformed_cast().is_some()
        || inspect::lasting_faces(card, card, false)
            .into_iter()
            .any(|face| {
                inspect::face_does(face, &|verb| {
                    matches!(
                        verb,
                        Verb::Move {
                            to: Destination::Battlefield {
                                face: EntryFace::Transformed,
                                ..
                            },
                            ..
                        }
                    )
                })
            })
}

/// CR 707.5: the static ability by which `card` enters as a copy for good,
/// and its exceptions.
fn entry_copy(card: &Definition) -> Option<(usize, &[CopyChange])> {
    match battlefield_entry::own_entry_copy(card)? {
        (
            index,
            StaticEffect::EnterAsCopy {
                exceptions,
                duration: None,
                ..
            },
        ) => Some((index, exceptions)),
        _ => None,
    }
}

/// CR 707.9a-b: the values of `key` as the text of the card `copier` copies
/// them; the counters it adds and whether it enters tapped are not values.
fn copied_by(txn: &RulesTxn, copier: CardId, key: ValuesKey) -> Result<CopiedValues, String> {
    let mut values = CopiedValues::plain(key);
    if let Some((index, exceptions)) = entry_copy(txn.physical_definition(copier)?) {
        let index = u32::try_from(index).map_err(|_| "copy static index limit")?;
        let key = ValuesKey::printed(copier, CardFace::Front);
        values.except(
            exceptions,
            (key, copiable_identity::static_clause(index)),
            None,
        )?;
    }
    Ok(values)
}

/// CR 122.1: the counter `name` stands for, unless it is the generic one or
/// its rules don't execute.
fn counter_kind(name: &str) -> Option<CounterKind> {
    CounterKind::printed(name).filter(|_| name != "generic")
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
    for token in tokens::loaded(&board, &held_by(&catalog))? {
        if !token.copied {
            cards.insert(
                token.handle.clone(),
                token.identity.source.ok_or("missing board token")?.card,
            );
        }
        tokens.push(token);
    }
    let mut firsts = BTreeMap::new();
    for permanent in board.battlefield.iter().filter(|p| !p.merged.is_empty()) {
        let parts: Vec<_> = permanent.parts().collect();
        let first = parts[first_part(&parts, &held_by(&catalog))];
        firsts.insert(permanent.handle.clone(), cards[first.handle]);
    }
    let mut loaded = LoadedBoard {
        board,
        cards,
        firsts,
        tokens,
        links: vec![],
    };
    for permanent in &loaded.board.battlefield {
        for link in permanent.links.iter().flatten() {
            let (other, until_leaves) = match link.kind {
                BoardLinkKind::Exiled => (
                    loaded.card(&link.other)?,
                    inspect::exile_memory(permanent, &held_by(&catalog))
                        .kind()
                        .ok_or("unproved exile")?,
                ),
                BoardLinkKind::Encoded => (loaded.card(&link.other)?, false),
                BoardLinkKind::Paired => (loaded.row(&link.other)?, false),
            };
            loaded.links.push(LoadedLink {
                source: loaded.row(&permanent.handle)?,
                kind: link.kind,
                other,
                until_leaves,
            });
        }
    }
    Ok(Prepared {
        config,
        match_source: Some(PreparedMatch::Board(Arc::new(loaded))),
        listings: Default::default(),
        catalog,
        catalog_digest,
        profile_digest,
        names: None,
        #[cfg(feature = "testkit")]
        stack_limit: None,
    })
}

/// The ids a pod's decks would get: by owner, commanders first, then by
/// Oracle ID, so that an id says nothing of where its card is.
fn card_ids(board: &BoardStart) -> BTreeMap<BoardHandle, CardId> {
    let mut owned = board.seats.map_ref(|_| vec![]);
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
        for part in permanent.parts() {
            if let Some(oracle_id) = part.kind.card() {
                cards.push(CardSetup {
                    id: ids[part.handle],
                    oracle_id: oracle_id.into(),
                    owner: part.owner,
                    controller: permanent.controller,
                    zone: Zone::Battlefield,
                });
            }
        }
    }
    let mut initial = ScenarioInitial {
        turn_step: board.step,
        seed: Some(seed),
        ..ScenarioInitial::new(board.seats.seating())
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
    ScenarioConfig::of(
        Mode::Match,
        BOARD_PROFILE.into(),
        initial,
        commanders,
        cards,
    )
}
