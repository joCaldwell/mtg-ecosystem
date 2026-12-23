//! What a host sends to start a game from a board, and every reason to
//! refuse one. The whole shape is here, including what no loader takes yet.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use crate::engine::*;
use mtg_contracts::kir::{CreatureType, EntryChoiceSpec, PlayerCounters, SplitHalf};
use schemars::JsonSchema;

/// The client's own id for a card or permanent; a refusal repeats it.
#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(transparent)]
pub struct BoardHandle(pub String);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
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
    /// CR 732.1: neither when absent.
    pub day_night: Option<mtg_contracts::kir::DayNight>,
    /// Oldest first (CR 613.7).
    pub battlefield: Vec<BoardPermanent>,
    /// Facts of the whole board; a player's or a card's are on its own row.
    pub unexplained: Vec<UnexplainedFact>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BoardSeat {
    Playing(Box<BoardPlayer>),
    /// Starts as a player who has left the game (CR 800.4a).
    Unused,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BoardPlayer {
    pub life: Quantity,
    /// CR 103.4.
    pub starting_life: Quantity,
    /// CR 122.1.
    pub counters: PlayerCounters,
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BoardCard {
    pub handle: BoardHandle,
    pub oracle_id: String,
    pub counters: Vec<(String, Quantity)>,
    pub exiled: Option<BoardExile>,
    pub unexplained: Vec<UnexplainedFact>,
}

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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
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
    /// CR 702.26g: what is attached to it phases out with it, marked or not.
    pub phased_out: bool,
    pub ring_bearer: bool,
    /// CR 614.12a: what was chosen as it entered, from the answers a
    /// [`ChoiceAsk`] lists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<mtg_view::VisibleEntrySelection>")]
    pub remembered: Option<EntrySelection>,
    /// CR 607.5a: it was never asked, as a card turned face up isn't, so an
    /// ability that reads the choice does nothing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub nothing_chosen: bool,
    /// CR 611.2b, 702.84a: no effect its own abilities made, unearth's
    /// included, is still going on, for all of its cards.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_effect_running: bool,
    /// CR 607.2a, 610.3: the cards now in exile that it exiled. Empty: it
    /// exiled none. `None`: the sender does not know, or it exiles none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exiled_with: Option<Vec<BoardHandle>>,
    /// CR 731.2: the cards and tokens under this one, topmost first. This
    /// row is the top one, with everything the one permanent has.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub merged: Vec<BoardComponent>,
    pub unexplained: Vec<UnexplainedFact>,
}

/// A card or token a permanent's topmost one covers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BoardComponent {
    pub handle: BoardHandle,
    pub kind: BoardPermanentKind,
    pub owner: PlayerId,
    pub back_face: bool,
    pub face_down: Option<BoardFaceDown>,
}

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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum BoardCopyOf {
    Card { oracle_id: String },
    Token(Box<BoardToken>),
}

/// A token's own facts, never who made it.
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BoardHost {
    Permanent(BoardHandle),
    Player(PlayerId),
}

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
    Initiative,
    Dungeon,
}

/// What a permanent's controller chose as it entered, with every legal
/// answer. A game offers the same ones when it enters.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BoardRefusal {
    pub at: BoardSubject,
    pub code: BoardRefusalCode,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BoardSubject {
    Card(BoardHandle),
    Player(PlayerId),
    Board,
}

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
    /// CR 607.2d: no legal choice was given for it. `ask` is `None` when no
    /// answer can load, such as a chosen player.
    RemembersChoice {
        ask: Option<ChoiceAsk>,
    },
    RemembersPaidCost,
    /// CR 607.2a, 610.3: `exiled_with` does not say what it exiled. `ask` is
    /// every card it could name, or `None` when no answer can load.
    RemembersExiledCard {
        ask: Option<Vec<BoardHandle>>,
    },
    RemembersX,
    RemembersNamedCard,
    RemembersEffect,
    CopyNotLoaded,
    /// CR 702.140a: no game merges this card with the others it is with:
    /// all but one were mutating spells with that one's owner.
    CannotMerge,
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

/// A running game as a board to start from, and all that board can't hold.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BoardExport {
    pub board: BoardStart,
    pub dropped: Vec<BoardDrop>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BoardDrop {
    pub at: BoardSubject,
    /// The Oracle ID of the card that caused it.
    pub source: Option<String>,
    pub kind: DropKind,
}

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
    /// An ability of it that works once a turn was used this turn.
    UsedThisTurn,
}

/// Why a game can't be turned into a board now.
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
