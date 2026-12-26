//! Control nodes: sequencing, guards, choices and repetition.
//!
//! - `walk`: tree walking, child addressing, and continuation provenance for `Cond` and `Node`.
//! - `helpers`: helper methods and pattern queries on control nodes and choice types.
use super::*;
use crate::{ModalSpell, SpellProgram, Together, TriggeredAbility};

mod helpers;
mod search;
mod walk;

pub use helpers::{CardPick, colors_within};
pub use search::Search;

// ---------------------------------------------------------------------------
// Control
// ---------------------------------------------------------------------------

/// Conditions evaluated against the current invocation and its results.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "cond", rename_all = "snake_case", deny_unknown_fields)]
pub enum Cond {
    /// CR 601.2i, 707.10: which of the spell's cast-time tests held.
    AsCast {
        index: u8,
    },
    Compare {
        left: Amount,
        cmp: Cmp,
        right: Amount,
    },
    /// CR 102.1–3, 608.2h: whether one named player is in the denoted set.
    Among {
        player: PlayerExpr,
        players: PlayerExpr,
    },
    Exists {
        set: SetExpr,
    },
    /// CR 608.2h: the referenced object satisfies `filter`, using its last
    /// known information once it has left its zone.
    Satisfies {
        object: Ref,
        filter: Pred,
    },
    /// CR 309.7. Completions belong to a player for the whole game.
    CompletedDungeon {
        player: PlayerExpr,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<crate::dungeons::DungeonName>,
    },
    /// CR 726.3, 702.131c, 702.195b: some player in `players` holds
    /// the mark. A membership test over the holder set, which may be
    /// empty (CR 726.1); the reader never sees it absent.
    Marked {
        name: MarkName,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        is: Option<MarkIs>,
        players: PlayerExpr,
    },
    /// CR 118.12: "If [a player] does, doesn't or can't" after an earlier
    /// named decision (an [`Node::Optional`] or [`Node::Pay`]) reads the decision recorded there, regardless
    /// of what events actually occurred.
    Past {
        of: Past,
        is: StepDecision,
    },
    /// CR 508.3d, 508.6, 603.4: how many creatures of the triggering
    /// declaration match `defender` as `read` says.
    DeclaredAttackers {
        defender: super::AttackDefenderTest,
        read: AttackRead,
        cmp: Cmp,
        count: u32,
    },
    /// CR 500.1, 603.4, 608.2h: whether the current phase is of this kind
    /// and, with `ordinal`, the one of that place among those begun this turn.
    CurrentPhase {
        phase: PhaseKind,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ordinal: Option<std::num::NonZeroU32>,
    },
    /// CR 732.1: whether it is day, or night. Neither holds before the game
    /// has a designation.
    DayNight {
        is: DayNight,
    },
    /// CR 607.2m, 608.2d, 614.12c: whether `word` is the answer `of` names:
    /// "each friend", or whether the abilities an anchor word marks exist.
    ChoseWord {
        of: Ref,
        word: String,
    },
    Not {
        condition: Box<Cond>,
    },
    All {
        conditions: Vec<Cond>,
    },
}

/// Which attack a [`Cond::DeclaredAttackers`] reads of each creature.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum AttackRead {
    /// CR 508.6: whom it was declared attacking ("attacked").
    Declared,
    /// CR 506.4, 608.2h: what it is attacking now, or was as it left the
    /// battlefield ("are attacking"). Removed from combat, it attacks
    /// nothing.
    Current,
}

/// CR 118.3, 118.12: the decision a resolving optional action or cost
/// recorded. "Does" is `Accepted`; "doesn't" is anything else (for a
/// mandatory cost, the player could not start it); "can't" is `Unable`.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum StepDecision {
    /// The player chose to take the action or pay the cost and could start
    /// it (CR 118.12), whatever replacement then changed (CR 118.11).
    Accepted,
    /// The player could and chose not to.
    Declined,
    /// The player could not start it: no choice was offered (CR 118.3,
    /// 608.2d), or the player had left the game (CR 800.4a).
    Unable,
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "over", rename_all = "snake_case", deny_unknown_fields)]
pub enum Domain {
    Players {
        players: PlayerExpr,
        /// CR 101.4: "starting with you": the ability's controller is first,
        /// then turn order. Otherwise the active player is.
        #[serde(default, skip_serializing_if = "is_false")]
        from_you: bool,
    },
    Objects {
        set: SetExpr,
    },
}

impl Domain {
    /// `players`, the active player first (CR 101.4).
    pub fn players(players: PlayerExpr) -> Self {
        let from_you = false;
        Self::Players { players, from_you }
    }
}

/// Who settles a resolving [`Node::Choose`].
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "by", rename_all = "snake_case", deny_unknown_fields)]
pub enum ChoiceBy {
    /// CR 608.2d: `player` decides.
    Decision {
        player: PlayerExpr,
        /// "Secretly choose": only the player who chose knows the answer, until
        /// the cost of the ability that reads it reveals it.
        #[serde(default, skip_serializing_if = "is_false")]
        secret: bool,
    },
    /// CR 705.1-705.2, 706.1, 608.2d: the outcome is random. `player`
    /// performs the random action (flips the coin, rolls the die, picks at
    /// random); nobody is asked, and the result comes from the match's
    /// seeded sampler.
    Random { player: PlayerExpr },
    /// CR 101.4, 101.4b: one choice from `domain` for each live player of
    /// `players`, made in APNAP order (the active player first, then turn
    /// order). While a member's choice is made, `BoundVar { id: member }` is
    /// that player; it is decided by `decider`, or else by that player, who sees
    /// every earlier member's choice. The choices are bound together as
    /// `var` (CR 101.4: the actions after them happen simultaneously), and
    /// with no `decider` each member is the one who puts the counters `body`
    /// puts on the objects they chose (CR 122.6). With
    /// one `decider` for every member the order is still APNAP: each member's
    /// choice is independent and known to the one chooser, so no order a
    /// chooser could take (CR 101.4c) reaches another outcome.
    ///
    /// `start` is asked first, and the others in turn order after them. With
    /// `vote` the choices are votes (CR 701.38a): each is entered in the
    /// public record of votes as it is made. A player who has left casts
    /// nothing and their vote is not reassigned (CR 800.4a); a ballot cast
    /// before its voter left still counts. A vote for objects binds the ones
    /// with the most votes, ties included, or none when nobody voted.
    Each {
        member: u32,
        players: PlayerExpr,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        decider: Option<PlayerExpr>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        start: Option<PlayerExpr>,
        #[serde(default, skip_serializing_if = "is_false")]
        vote: bool,
        /// "Secretly chooses": nobody sees another's answer until all are
        /// given, and then everyone sees them all.
        #[serde(default, skip_serializing_if = "is_false")]
        secret: bool,
    },
}

/// CR 608.2d: what a resolving [`Node::Choose`] chooses from.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "domain", rename_all = "snake_case", deny_unknown_fields)]
pub enum ChoiceDomain {
    /// Between `minimum` and `maximum` members of `set`.
    Objects {
        set: SetExpr,
        minimum: Amount,
        maximum: Amount,
        /// What the picked objects have to have in common.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        together: Option<Together>,
    },
    /// CR 608.2d: between `minimum` and `maximum` of the live players
    /// `players` denotes, chosen together and bound as one set.
    Players {
        players: PlayerExpr,
        minimum: Amount,
        maximum: Amount,
    },
    /// One public value of a kind (CR 608.2d), not an object.
    Value { kind: ValueDomain },
    /// CR 608.2d: one of `options`, each an instruction, chosen while
    /// resolving. Only an option that is possible now can be chosen, and when
    /// none is, the choice does nothing, unless it `may_be_impossible`
    /// (CR 701.55b: as much of the chosen one is done as is possible). The
    /// chosen option is performed; nothing is bound, so the enclosing
    /// `Choose`'s body is empty.
    Instructions {
        options: Vec<Node>,
        #[serde(default, skip_serializing_if = "is_false")]
        may_be_impossible: bool,
    },
    /// CR 700.3: one of the two piles `set` was separated into: the objects
    /// the enclosing choice `first` picked, or the others. Either may be
    /// empty (CR 700.3d). The pile is bound as a set.
    Pile { set: SetExpr, first: u32 },
    /// One member of `set` with each of `types`, picked in that order
    /// (CR 101.4c); a type no member has is skipped, and a member already
    /// picked may be picked again for a later type (Tragic Arrogance and
    /// Cataclysmic Gearhulk rulings). The picked members are bound as one
    /// set.
    PerType {
        set: SetExpr,
        types: Vec<CardTypeName>,
    },
    /// CR 608.2d: divide `total` (or, when `up_to`, a chosen amount from 0
    /// to `total`) among any number of members of `among`, each chosen
    /// member receiving at least one. The chosen members are bound as one
    /// set, each with its share, read through [`super::Amount::Share`].
    Division {
        among: Divided,
        total: Amount,
        #[serde(default, skip_serializing_if = "is_false")]
        up_to: bool,
    },
    /// CR 608.2d, 701.38b: one of the named words. Each voter of a choice
    /// whose [`ChoiceBy::Each`] is a vote casts one as a ballot, and the tally
    /// is read only through [`super::Amount::Votes`]; any other answer is read
    /// by [`Cond::ChoseWord`].
    Words { words: Vec<String> },
}

/// What a resolution division gives shares to.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Divided {
    Objects(SetExpr),
    /// CR 122.1: the kinds of counter on this permanent, or the `only` one,
    /// each getting no more than there are.
    Kinds {
        of: Ref,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        only: Option<CounterKind>,
    },
}

/// The kinds of value a resolution choice names.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "value", rename_all = "snake_case", deny_unknown_fields)]
pub enum ValueDomain {
    /// CR 122.1, 122.5: a kind of counter on this permanent; under a
    /// transfer, one it can move.
    CounterKind { on: Ref },
    /// CR 205.3m: one creature type: any, or one of the types the card lists,
    /// and none of `except` ("other than Wall").
    CreatureType {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        among: Vec<CreatureType>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        except: Vec<CreatureType>,
    },
    /// CR 205.3i, 305.6: one land type among `among`: every one, the basic
    /// ones, or those the card lists.
    LandType { among: Vec<LandType> },
    /// CR 107.1: one whole number between `minimum` and `maximum`. Its binding
    /// reads as a number through [`Amount::Var`].
    Number {
        minimum: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        maximum: Option<u32>,
    },
    /// Odd or even.
    Parity,
    /// CR 205.2a: one card type among `among`; "a permanent type" is the
    /// CR 110.4 list.
    CardType { among: Vec<CardTypeName> },
    /// CR 705.1-705.2: one coin flip. A called flip is won or lost; an
    /// uncalled one ("if it comes up heads") has no winner. Its binding
    /// reads as a number through [`Amount::Var`]: 1 for a won (or heads)
    /// flip, 0 for a lost (or tails) one. Only a random chooser flips.
    Coin { called: bool },
    /// CR 706.1a: one roll of a die with `sides` equally likely outcomes,
    /// numbered 1 to `sides`. Its binding reads as a number through
    /// [`Amount::Var`]: the natural result plus any required modifier
    /// (CR 706.2). Only a random chooser rolls.
    Die {
        sides: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        modifier: Option<Amount>,
    },
    /// CR 105.4: between `minimum` and `maximum` distinct colors among the
    /// five; colorless is not a color and is never offered. Its binding is
    /// read as a set of colors by [`ColorsValue::Chosen`], and one color also
    /// as a quality ([`Atom::Chosen`]). None of `except` may be named ("a
    /// color other than green").
    Colors {
        minimum: u32,
        maximum: u32,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        except: Vec<Color>,
    },
    /// CR 201.4: the name of any card that fits, in this match or not.
    CardName {
        #[serde(default)]
        filter: crate::card_names::CardNameFilter,
    },
}

/// The kind of a chosen value, without its domain.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ValueKind {
    CounterKind,
    CreatureType,
    LandType,
    CardType,
    Number,
    Parity,
    /// CR 105.4: one or more of the five colors.
    Colors,
    /// CR 201.4.
    CardName,
    /// CR 608.2d: one instruction of a [`ChoiceDomain::Instructions`].
    Instruction,
    /// CR 701.38a-b: one voter's ballot over a [`ChoiceDomain::Words`].
    Vote,
}

/// CR 205.2a: the card types a Commander object can have, including those
/// no admitted object has (battle cards are rejected at
/// admission, so naming one matches nothing).
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum CardTypeName {
    Artifact,
    Battle,
    Creature,
    Enchantment,
    Instant,
    Kindred,
    Land,
    Planeswalker,
    Sorcery,
}

/// A value a player chose (CR 608.2d, 614.12): what an object must have
/// to be "of the chosen type", or the colors an effect sets.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "value", rename_all = "snake_case", deny_unknown_fields)]
pub enum PickedValue {
    CounterKind {
        counter: CounterKind,
    },
    CreatureType {
        kind: CreatureType,
    },
    LandType {
        kind: LandType,
    },
    CardType {
        kind: CardTypeName,
    },
    /// CR 105.4: distinct colors, in the order chosen.
    Colors {
        colors: Vec<Color>,
    },
    Number {
        number: Quantity,
    },
    Parity {
        odd: bool,
    },
    CardName {
        name: String,
    },
    /// CR 614.12c: a printed word.
    Word {
        word: String,
    },
}

/// CR 701.20a, 608.2c: reveal "until" cards matching `filter` are found;
/// the found cards are also bound as `BoundVar { id: found }`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RevealUntil {
    pub filter: Pred,
    pub found: u32,
}

/// CR 701.20a, 701.20e: the cards an [`Node::Inspect`] shows.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "from", rename_all = "snake_case", deny_unknown_fields)]
pub enum InspectSource {
    /// A library prefix of `count` cards, counted once as the inspection
    /// begins (CR 608.2h); zero or less shows nothing. With `until`, the
    /// prefix runs through the `count`th card matching its filter, or is
    /// the whole library when fewer match.
    LibraryTop {
        player: PlayerExpr,
        count: Amount,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        until: Option<RevealUntil>,
    },
    /// CR 400.11: registered cards outside the game are not a zone.
    Outside { owner: PlayerExpr },
    /// The whole hand of one player.
    Hand { player: PlayerExpr },
    /// Cards an enclosing inspection already bound ("reveal it").
    Objects { set: SetExpr },
    /// CR 701.23a: every card of these zones of the player, or of each
    /// player of a group, who then each see only their own.
    Search {
        of: PlayerExpr,
        zones: Vec<SearchZone>,
    },
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum SearchZone {
    Library,
    Hand,
    Graveyard,
}

/// CR 701.20a, 701.20e: who an [`Node::Inspect`] shows its cards to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum InspectVisibility {
    /// Revealed: every player.
    Public,
    /// Looked at: only the viewer.
    Private,
    /// CR 701.40a, 701.40e: bound without being shown to anyone, so the
    /// cards stay hidden. Only a filter-free move of the binding reads it.
    Unshown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum LinkWrite {
    Result { link: u32 },
    Join { kind: LinkKind, other: Ref },
}

impl Node {
    pub fn write(&self) -> Option<&LinkWrite> {
        if let Self::Keep { link, .. } = self {
            link.as_ref()
        } else {
            None
        }
    }

    /// CR 702.95a. The same pool is checked on triggering, on resolution
    /// and on selection. Use battlefield existence, never last known facts.
    pub fn pair_entry(another: bool) -> (EventPattern, Cond, Self) {
        let you = PlayerExpr::you(Context::Triggered);
        let creature = Atom::Type {
            kind: CardKind::Creature,
        };
        let controlled = Atom::ControlledBy {
            player: you.clone(),
        };
        let other = Atom::IsNot {
            object: Ref::Source,
        };
        let mut eligible = vec![
            creature.clone(),
            controlled.clone(),
            Atom::isnt(Atom::Related {
                kind: LinkKind::Paired,
                ends: Ends::Both,
                source: None,
            }),
        ];
        let mut this = eligible.clone();
        this.push(Atom::Is {
            object: Ref::Source,
        });
        eligible.push(other.clone());
        let event = if another {
            eligible.push(Atom::Is {
                object: Ref::EventObject {
                    role: EventObjectRole::Subject,
                },
            });
            EventAct::Enters
                .of(Pred(vec![creature, controlled, other]))
                .into()
        } else {
            EventPattern::self_enters()
        };
        let set = SetExpr::battlefield(Pred(eligible));
        let condition = Cond::All {
            conditions: vec![
                Cond::Exists {
                    set: SetExpr::battlefield(Pred(this)),
                },
                Cond::Exists { set: set.clone() },
            ],
        };
        (
            event,
            condition,
            Self::join_choice(LinkKind::Paired, you, set, Self::Seq(vec![])),
        )
    }

    /// CR 702.99a. The optional choice is the last instruction of a spell.
    pub fn encode_choice() -> Self {
        let you = PlayerExpr::you(Context::Spell);
        let set = SetExpr::battlefield(Pred(vec![
            Atom::Type {
                kind: CardKind::Creature,
            },
            Atom::ControlledBy {
                player: you.clone(),
            },
        ]));
        Self::join_choice(
            LinkKind::Encoded,
            you,
            set,
            Self::Do(Verb::Move {
                what: SetExpr::One {
                    object: Ref::Source,
                },
                to: Destination::exile(),
            }),
        )
    }

    fn join_choice(kind: LinkKind, player: PlayerExpr, set: SetExpr, body: Self) -> Self {
        Self::Keep {
            id: None,
            link: Some(LinkWrite::Join {
                kind,
                other: Ref::BoundVar { id: 0 },
            }),
            node: Box::new(Self::Choose {
                var: 0,
                chooser: ChoiceBy::decision(player),
                domain: ChoiceDomain::Objects {
                    set,
                    minimum: Amount::fixed(0),
                    maximum: Amount::fixed(1),
                    together: None,
                },
                body: Box::new(body),
                keep: None,
            }),
        }
    }
}

/// Control over verbs. A node is performed in written order (CR 608.2c).
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Node {
    Do(Verb),
    Seq(Vec<Node>),
    /// CR 608.2c: performs `node` and saves what happened as the entry
    /// `id`, which later instructions of the resolution read through
    /// [`Past::Step`]. It names a member of a sequence or an instruction of
    /// the program, adds no node address, and is unique in the program.
    Keep {
        /// The name within this resolution, if any.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<u32>,
        /// CR 607.2a: this instruction leaves a result on its source.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        link: Option<LinkWrite>,
        node: Box<Node>,
    },
    /// CR 608.2h, 400.7: snapshot the objects counted by the body's
    /// first instruction. Execute the body once, including for an empty
    /// pool. Later actions see only surviving incarnations.
    BindObjects {
        var: u32,
        set: SetExpr,
        body: Box<Node>,
    },
    /// CR 701.44, 701.50: bind the participant's controller while carrying
    /// out the body, then publish its completion even if no step succeeded.
    Perform {
        actor: u32,
        participant: Ref,
        action: EventAct,
        body: Box<Node>,
    },
    If {
        condition: Cond,
        then: Box<Node>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        otherwise: Option<Box<Node>>,
    },
    /// CR 608.2d: `chooser` decides during resolution whether to perform it.
    Optional {
        chooser: PlayerExpr,
        /// CR 107.1c, 608.2d: "may draw up to N": `chooser` names any
        /// count from 0 to the draw's fixed N instead of all or none.
        #[serde(default, skip_serializing_if = "is_false")]
        up_to: bool,
        node: Box<Node>,
    },
    /// CR 118.12, 609.3: a required action whose outcome a later step reads
    /// ("If you do / can't"). `actor` takes it if it can be started, and no
    /// one is asked: the decision is Accepted or Unable.
    Attempt {
        actor: PlayerExpr,
        node: Box<Node>,
    },
    /// Performs `body` once per member, binding `BoundVar { id: var }`.
    ForEach {
        var: u32,
        over: Domain,
        body: Box<Node>,
    },
    /// CR 608.2d: `chooser` chooses from `domain` while resolving; the
    /// answer is bound as `var` while `body` is performed (objects as
    /// `BoundVar { id: var }`, a value through [`Ref::Answer`]). An
    /// instruction choice performs the chosen option and binds nothing.
    /// Targets never come from a choice (CR 601.2c, 115).
    Choose {
        var: u32,
        chooser: ChoiceBy,
        domain: ChoiceDomain,
        body: Box<Node>,
        /// CR 607.2d: the source keeps the answer too, for the card's linked
        /// abilities to read by this link.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        keep: Option<u32>,
    },
    /// CR 701.20a-b, 701.20e: show cards in a hidden zone in place and bind
    /// them as `var` for `body`. A public inspection is a reveal, shown to
    /// every player; a private one is a look, shown only to `viewer`
    /// (CR 402.3: no other player sees a hand). The cards stay where they are
    /// and are shown only while `body` is performed (CR 701.20a).
    Inspect {
        var: u32,
        viewer: PlayerExpr,
        source: InspectSource,
        visibility: InspectVisibility,
        body: Box<Node>,
    },
    /// CR 118.12: one player is asked for a price. What they did is its
    /// entry's decision, which "if you do", "unless" and "when you do" read
    /// as the steps after it ([`Node::bought`]).
    Pay(Pay),
    /// CR 107.3i, 608.2h: reads `amount` once and does nothing else. Its
    /// entry's number is what every later step that prints it uses.
    Read {
        amount: Amount,
    },
    /// CR 603.7: create a triggered ability that waits for its event. It sits
    /// on no card, so it functions from the command zone.
    Delayed {
        ability: Box<TriggeredAbility>,
        waits: Waits,
        /// CR 603.7c: what `ability` starts with. Its event may test an
        /// object taken here.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        take: Vec<Take>,
    },
    /// CR 603.12: create a separate trigger upon performing an action.
    Reflexive {
        when: ReflexiveWhen,
        /// CR 603.7c: what `program` starts with, besides that action.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        take: Vec<Take>,
        program: Box<SpellProgram>,
        /// CR 700.2b: the modes `program` lets its controller choose among.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        modal: Option<Box<ModalSpell>>,
    },
    /// CR 608.2c: "repeat this process". Performs the sequence `body`, then
    /// reads `again` over that pass's own steps, as a condition printed
    /// after the body's last step; while it holds, performs `body` again.
    /// Each pass is a new iteration of the body's steps, so its results
    /// and decisions are its own. `more`, read once on entry, caps the
    /// repeats after the first pass: a printed count ("repeat this process
    /// once"), or N - 1 for an action performed a computed N times, where a
    /// value below zero performs no pass at all (CR 107.1b, 608.2h). Without
    /// it the checker proves every continuing pass shrinks a library
    /// ([`super::check`]); CR 104.4b: the engine never declares a draw.
    Repeat {
        body: Box<Node>,
        again: Cond,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        more: Option<Amount>,
    },
}

/// CR 603.7c: one entry a created trigger takes as it is created. Its text
/// reads the entry like one of its own steps', as `Past::Step { id }`. With
/// `is`, "when you discard one or more nonland cards this way", it takes only
/// such objects of a step, and "that many" is how many they are.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Take {
    pub id: u32,
    pub from: Past,
    #[serde(default, skip_serializing_if = "Pred::is_empty")]
    pub is: Pred,
}

/// CR 603.12, 603.12a: the step saved as `of` was performed: its result
/// amount is positive ([`super::you_did`]), or its price was paid
/// (CR 118.12). A move's destination is its own verb's. With a `filter`,
/// "When you discard a nonland card this way": one of its objects was such a
/// card.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReflexiveWhen {
    pub of: Past,
    #[serde(default, skip_serializing_if = "Pred::is_empty")]
    pub filter: Pred,
    /// CR 603.4: "When you do, if ...": what must also be so for it to
    /// trigger. Its text tests this again as it resolves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<Cond>,
}

/// The child edges of a [`Node`] a walk follows. Every walk enters each
/// `Seq` member, both `If` branches and every body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edges {
    /// The options of an instruction choice (CR 608.2d), before its body.
    pub options: bool,
    /// The programs of delayed and reflexive triggers, which are performed
    /// after this resolution (CR 603.7, 603.12).
    pub triggers: bool,
}

/// CR 601.2d, 603.3d: the program's sole target occurrence divides
/// `total` among its announced targets, at least one each, as it is put on
/// the stack; [`Ref::DividedShare`] reads each slot's share. The division is
/// not chosen again on resolution (CR 608.2d), and a copy keeps it (CR
/// 707.10, 115.7f).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Division {
    pub total: Amount,
}
