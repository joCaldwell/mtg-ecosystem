//! What a host sends to start a game from a board, and every reason to
//! refuse one. The whole shape is here, including what no loader takes yet.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use crate::engine::*;
use mtg_contracts::card_names::CardNameFilter;
use mtg_contracts::kir::PlayerCounters;
use mtg_view::VisibleAnswer;
use schemars::JsonSchema;

/// The client's own id for a card or permanent; a refusal repeats it.
#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(transparent)]
pub struct BoardHandle(pub String);

/// CR 607.2a, 610.3, 702.95. The host names the other endpoint once.
/// For an exile result, duration is proved from the host's text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BoardLinkKind {
    Encoded,
    Exiled,
    Paired,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BoardLink {
    pub kind: BoardLinkKind,
    pub other: BoardHandle,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BoardStart {
    /// The players still in the game, and nobody else.
    pub seats: Seats<BoardPlayer>,
    pub active: PlayerId,
    /// One or more, from any count: rules only compare turn numbers.
    pub turn: u64,
    /// The turns of the player who began this one, this turn included.
    pub round: u64,
    pub step: TurnStep,
    /// By the active player, this turn.
    pub lands_played: u32,
    /// CR 732.1: neither when absent.
    pub day_night: Option<mtg_contracts::kir::DayNight>,
    /// Oldest first (CR 613.7).
    pub battlefield: Vec<BoardPermanent>,
    /// Facts of the whole board; a player's or a card's are on its own row.
    pub unexplained: Vec<UnexplainedFact>,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BoardPlayer {
    pub life: Quantity,
    /// CR 103.4.
    pub starting_life: Quantity,
    /// CR 122.1.
    pub counters: PlayerCounters,
    pub mana: BTreeMap<Color, Quantity>,
    pub marks: Marks,
    pub ring_temptations: Quantity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dungeon: Option<mtg_contracts::dungeons::Dungeon>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub completed: std::collections::BTreeMap<mtg_contracts::dungeons::DungeonName, u32>,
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

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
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
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BoardCard {
    pub handle: BoardHandle,
    pub oracle_id: String,
    pub counters: Vec<(String, Quantity)>,
    pub exiled: Option<BoardExile>,
    pub unexplained: Vec<UnexplainedFact>,
}

#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum BoardExile {
    FaceUp,
    /// CR 716.3d.
    OnAdventure {
        /// Who cast the Adventure and may play the card; `None`: its owner.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        by: Option<PlayerId>,
    },
    Foretold {
        this_turn: bool,
    },
    /// CR 702.170a.
    Plotted {
        this_turn: bool,
    },
    /// CR 702.185b.
    Warped {
        this_turn: bool,
    },
    FaceDown,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BoardPermanent {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dealt_damage: bool,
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
    pub marks: Marks,
    /// Those the sender does not know it has.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unknown_marks: Vec<MarkName>,
    pub back_face: bool,
    pub face_down: Option<BoardFaceDown>,
    /// CR 702.26g: what is attached to it phases out with it, marked or not.
    pub phased_out: bool,
    /// CR 614.12a: what was chosen as it entered: one answer to each choice,
    /// in print order, from those [`BoardRefusalCode::RemembersChoice`] asks for.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub remembered: Vec<VisibleAnswer>,
    /// CR 607.5a: it was never asked, as a card turned face up isn't, so an
    /// ability that reads the choice does nothing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub nothing_chosen: bool,
    /// CR 611.2b, 702.84a: no effect its own abilities made, unearth's
    /// included, is still going on, for all of its cards.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_effect_running: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<BoardLink>,
    /// CR 607.2a, 610.3: an explicit answer when it remembers no cards in
    /// exile. Pairing and encoding say nothing about this choice.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub nothing_exiled: bool,
    /// CR 731.2: the cards and tokens under this one, topmost first. This
    /// row is the top one, with everything the one permanent has.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub merged: Vec<BoardComponent>,
    pub unexplained: Vec<UnexplainedFact>,
}

/// A card or token a permanent's topmost one covers.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BoardComponent {
    pub handle: BoardHandle,
    pub kind: BoardPermanentKind,
    pub owner: PlayerId,
    pub back_face: bool,
    pub face_down: Option<BoardFaceDown>,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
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

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum BoardCopyOf {
    Card { oracle_id: String },
    Token(Box<BoardToken>),
}

/// A token's own facts, never who made it.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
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

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BoardHost {
    Permanent(BoardHandle),
    Player(PlayerId),
}

#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BoardFaceDown {
    Morph,
    Manifest,
    Disguise,
    Cloak,
    Unknown,
}

/// Something the sender's table shows that has no field here.
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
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
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BoardRefusal {
    pub at: BoardSubject,
    pub code: BoardRefusalCode,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BoardSubject {
    Card(BoardHandle),
    Player(PlayerId),
    Board,
}

/// The answers one choice made as a permanent entered can have.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "ask", rename_all = "snake_case", deny_unknown_fields)]
pub enum BoardAsk {
    /// One of these, in the order a game offers them.
    Listed { answers: Vec<VisibleAnswer> },
    /// CR 201.4: the name of any card that fits.
    CardName { filter: CardNameFilter },
    /// From `minimum` to `maximum`, or to any number without one.
    Number {
        minimum: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        maximum: Option<u32>,
    },
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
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
    /// CR 607.2d: not every choice made as it entered was given. `asks` has
    /// what each one asks for, in print order; it is empty when some answer
    /// can't load, such as a chosen player.
    RemembersChoice {
        asks: Vec<BoardAsk>,
    },
    RemembersPaidCost,
    /// CR 607.2a, 610.3: `links` does not say what it exiled. `ask` is
    /// every card it could name, or `None` when no answer can load.
    RemembersExiledCard {
        ask: Option<Vec<BoardHandle>>,
    },
    RemembersX,
    RemembersEffect,
    CopyNotLoaded,
    /// CR 702.140a: no game merges this card with the others it is with:
    /// all but one were mutating spells with that one's owner.
    CannotMerge,
    TokenNotLoaded,
    TokenSizeUnknown,
    TooManyTokens,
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

/// A running game as a board to start from, and all that board can't hold.
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BoardExport {
    pub board: BoardStart,
    /// The game's own seat of each player on the board: who isn't here has
    /// left the game.
    pub seats: Vec<PlayerId>,
    pub dropped: Vec<BoardDrop>,
}

#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BoardDrop {
    pub at: BoardSubject,
    /// The Oracle ID of the card that caused it.
    pub source: Option<String>,
    pub kind: DropKind,
}

#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DropKind {
    /// Ends at a stated time.
    TemporaryEffect,
    /// Lasts "as long as" something holds, or has no end and no card here
    /// that keeps it.
    LastingEffect,
    DelayedTrigger,
    PlayPermission,
    LinkedExile,
    /// A choice no board can give, such as a player.
    RememberedChoice,
    /// What was paid for it, or its X.
    RememberedPayment,
    FaceDownExile,
    FaceDownKind,
    /// It is not quite what it copies, or stops being a copy.
    CopiedValues,
    Emblem,
    AddedPhase,
    /// The turns after this one don't just go around the table.
    TurnOrder,
    /// Mana with a limit on its use, or that a step's end doesn't empty.
    ManaRule,
    /// CR 613.7: its keywords or granted abilities depend on when a keyword
    /// counter was put on it, or when a card that grants them from a
    /// graveyard went there.
    AbilityOrder,
    /// CR 702.26: it phases in at another time than a game started from the
    /// board gives it, or never.
    PhaseIn,
    /// An ability of it that works once, or once a turn, was used.
    UsedThisTurn,
}

/// Why a game can't be turned into a board now.
#[mtg_de::via_value]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum NotNow {
    NotMainPhase,
    StackNotEmpty,
    /// Something is waiting to be decided or to happen, not just a player to
    /// act.
    Deciding,
    /// CR 800.4j: the turn goes on without its player.
    ActivePlayerLeft,
    GameOver,
}
