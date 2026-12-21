//! What a host sends to start a game from a board, and every reason to
//! refuse one. The whole shape is here, including what no loader takes yet.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use crate::engine::*;
use mtg_contracts::kir::{CreatureType, EntryChoiceSpec, SplitHalf};
#[cfg(feature = "schema")]
use schemars::JsonSchema;

/// The client's own id for a card or permanent; a refusal repeats it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(transparent)]
pub struct BoardHandle(pub String);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct BoardStart {
    pub seats: [BoardSeat; 4],
    pub active: PlayerId,
    /// One or more, from any count: rules only compare turn numbers.
    pub turn: u64,
    pub step: TurnStep,
    /// By the active player, this turn.
    pub lands_played: u32,
    pub monarch: Option<PlayerId>,
    /// Oldest first (CR 613.7).
    pub battlefield: Vec<BoardPermanent>,
    /// Facts of the whole board; a player's or a card's are on its own row.
    pub unexplained: Vec<UnexplainedFact>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum BoardSeat {
    Playing(Box<BoardPlayer>),
    /// Starts as a player who has left the game (CR 800.4a).
    Unused,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct BoardPlayer {
    pub life: Quantity,
    /// CR 103.4.
    pub starting_life: Quantity,
    pub poison: Quantity,
    pub energy: Quantity,
    pub mana: BTreeMap<Color, Quantity>,
    pub citys_blessing: bool,
    pub ring_temptations: Quantity,
    /// At most two; a seat may have none.
    pub commanders: Vec<BoardCommander>,
    pub hand: Vec<BoardCard>,
    /// Top first.
    pub library: Vec<BoardCard>,
    /// Oldest first.
    pub graveyard: Vec<BoardCard>,
    pub exile: Vec<BoardCard>,
    pub command: Vec<BoardCard>,
    pub unexplained: Vec<UnexplainedFact>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct BoardCommander {
    /// The designated card, in whatever zone it is.
    pub card: BoardHandle,
    /// CR 903.8: casts from the command zone.
    pub casts: Quantity,
    /// CR 903.10a: combat damage dealt to each player.
    pub damage: BTreeMap<PlayerId, Quantity>,
}

/// A card outside the battlefield, owned by the seat that lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct BoardCard {
    pub handle: BoardHandle,
    pub oracle_id: String,
    pub counters: Vec<(String, Quantity)>,
    pub exiled: Option<BoardExile>,
    pub unexplained: Vec<UnexplainedFact>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum BoardExile {
    FaceUp,
    OnAdventure,
    Foretold { this_turn: bool },
    FaceDown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct BoardPermanent {
    pub handle: BoardHandle,
    pub kind: BoardPermanentKind,
    pub owner: PlayerId,
    pub controller: PlayerId,
    /// Under anyone's control.
    pub entered_this_turn: bool,
    /// CR 302.6: held by this controller since that player's own last turn
    /// began.
    pub ready: bool,
    pub tapped: bool,
    pub damage: Quantity,
    /// Every counter on it, loyalty included.
    pub counters: Vec<(String, Quantity)>,
    pub attached_to: Option<BoardHost>,
    pub class_level: Option<u8>,
    pub unlocked: Vec<SplitHalf>,
    pub prepared: bool,
    /// `None`: the sender does not know.
    pub monstrous: Option<bool>,
    pub goaded_by: Vec<PlayerId>,
    pub back_face: bool,
    pub face_down: Option<BoardFaceDown>,
    pub phased_out: bool,
    pub ring_bearer: bool,
    /// CR 614.12a: what was chosen as it entered, from the answers a
    /// [`ChoiceAsk`] lists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(
        feature = "schema",
        schemars(with = "Option<mtg_view::VisibleEntrySelection>")
    )]
    pub remembered: Option<EntrySelection>,
    pub unexplained: Vec<UnexplainedFact>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum BoardPermanentKind {
    Card {
        oracle_id: String,
    },
    Token(Box<BoardToken>),
    Copy {
        of: BoardCopyOf,
        /// The copying card's own Oracle ID; `None` for a token.
        card: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum BoardCopyOf {
    Card { oracle_id: String },
    Token(Box<BoardToken>),
}

/// A token's own facts, never who made it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct BoardToken {
    pub name: String,
    pub legendary: bool,
    pub snow: bool,
    pub types: Vec<CardKind>,
    pub subtypes: Vec<String>,
    pub colors: Vec<Color>,
    /// `None`: printed as * or X and not set.
    pub power: Option<Quantity>,
    pub toughness: Option<Quantity>,
    /// `None`: not listed apart from `text`.
    pub keywords: Option<Vec<String>>,
    /// `None`: it has rules text the sender can't give.
    pub text: Option<String>,
    /// Oracle IDs of cards known to make it, this board's first.
    pub makers: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum BoardHost {
    Permanent(BoardHandle),
    Player(PlayerId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum BoardFaceDown {
    Morph,
    Manifest,
    Disguise,
    Cloak,
    Unknown,
}

/// Something the sender's table shows that has no field here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum UnexplainedFact {
    PowerToughnessSet,
    Note,
    KeywordGiven,
    TopCardRevealed,
    OnStack,
    Attacking,
    Blocking,
    OpeningHand,
    Emblem,
    Companion,
    Initiative,
    Dungeon,
    DayNight,
    Experience,
    Rad,
    /// CR 731.2: cards under the one listed.
    MergedCards,
}

/// What a permanent's controller chose as it entered, with every legal
/// answer. A game offers the same ones when it enters.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(tag = "choose", rename_all = "snake_case", deny_unknown_fields)]
pub enum ChoiceAsk {
    Color {
        options: Vec<Color>,
    },
    CreatureType {
        options: Vec<CreatureType>,
    },
    /// CR 614.12c: the printed anchor words, in print order.
    Word {
        options: Vec<String>,
    },
}

impl ChoiceAsk {
    /// `None`: a player, whom only a running game can list.
    pub(in crate::engine) fn of(spec: &EntryChoiceSpec) -> Option<Self> {
        Some(match spec {
            EntryChoiceSpec::Color { .. } => Self::Color {
                options: [Color::W, Color::U, Color::B, Color::R, Color::G]
                    .into_iter()
                    .filter(|&color| spec.admits_color(color))
                    .collect(),
            },
            EntryChoiceSpec::CreatureType => Self::CreatureType {
                options: CreatureType::all().collect(),
            },
            EntryChoiceSpec::Anchor { options } => Self::Word {
                options: options.iter().map(|option| option.word.clone()).collect(),
            },
            EntryChoiceSpec::Player { .. } => return None,
        })
    }

    pub(super) fn admits(&self, answer: &EntrySelection) -> bool {
        match (self, answer) {
            (Self::Color { options }, EntrySelection::Color { color }) => options.contains(color),
            (Self::CreatureType { options }, EntrySelection::CreatureType { kind }) => {
                options.contains(kind)
            }
            (Self::Word { options }, EntrySelection::Anchor { word }) => options.contains(word),
            _ => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct BoardRefusal {
    pub at: BoardSubject,
    pub code: BoardRefusalCode,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum BoardSubject {
    Card(BoardHandle),
    Player(PlayerId),
    Board,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(JsonSchema))]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum BoardRefusalCode {
    CardNotSupported {
        issue: CardGapIssue,
    },
    ZoneNotAllowed,
    /// Over [`capacities::OWNED_LIMIT`] cards owned by one player.
    TooManyCards,
    /// A generic counter, or a rules name the engine lacks.
    CounterUnknown {
        name: String,
    },
    /// A status this card can't have, or that no loader takes yet.
    StatusNotAllowed,
    StatusUnknown,
    ControllerMismatch,
    Unexplained {
        fact: UnexplainedFact,
    },
    NotMainPhase,
    OutOfTurnRange,
    /// Exiled face down, or an Adventure card without its status.
    ExileStatusUnknown,
    FaceDownKindUnknown,
    /// CR 607.2d: no legal choice was given for it. `ask` is `None` when no
    /// answer can load, such as a chosen player.
    RemembersChoice {
        ask: Option<ChoiceAsk>,
    },
    RemembersPaidCost,
    RemembersExiledCard,
    RemembersX,
    RemembersNamedCard,
    RemembersEffect,
    CopyNotLoaded,
    TokenNotLoaded,
    TokenSizeUnknown,
    TooManyTokens,
    /// CR 104.2a: fewer than two seats play.
    NoOpponent,
    /// A seat or handle that names nothing on this board.
    BadReference,
    /// A handle or list entry used twice, or an amount out of range.
    BadValue,
    // What the first check of state-based actions would do (CR 704.3),
    // reported only when nothing above is.
    WouldDie {
        reason: CreatureLossReason,
    },
    LosesNow {
        reason: PlayerLossReason,
    },
    SameLegend {
        with: Vec<BoardHandle>,
    },
    IllegalAttachment,
    NoLoyalty,
    SagaFinished,
    CountersCancel,
}
