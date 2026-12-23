//! Control nodes: sequencing, guards, choices and repetition.
use super::*;
use crate::{CardKind, ColorHybridSymbol, CostTerm, HybridPayment, ManaCost, SpellProgram};

// ---------------------------------------------------------------------------
// Control
// ---------------------------------------------------------------------------

/// Conditions evaluated against the current invocation and its results.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "cond", rename_all = "snake_case", deny_unknown_fields)]
pub enum Cond {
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
    /// CR 102.2-102.3: some member of a player domain satisfies the
    /// condition, with `var` referring to that individual player.
    AnyPlayer {
        var: u32,
        players: PlayerExpr,
        condition: Box<Cond>,
    },
    /// CR 726.3, 702.131c, 702.195b: some player in `players` holds
    /// `designation`. A membership test over the holder set, which may be
    /// empty (CR 726.1); the reader never sees it absent.
    Designated {
        designation: PlayerDesignation,
        players: PlayerExpr,
    },
    /// CR 602.5: a measurement only an activation condition reads, compared
    /// with a fixed number ([`super::check_cond`]).
    Measured {
        measure: super::Measure,
        cmp: Cmp,
        value: Quantity,
    },
    /// CR 118.12: "If [a player] does, doesn't or can't" after an earlier
    /// named decision (an [`Node::Optional`], [`Node::IfPays`] or
    /// [`Node::UnlessPays`]) reads the decision recorded there, regardless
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
    Not {
        condition: Box<Cond>,
    },
    All {
        conditions: Vec<Cond>,
    },
}

impl Cond {
    /// Calls `visit` on this condition, then on every condition beneath it
    /// in written order, stopping at the first error.
    pub fn try_walk<'a, E>(
        &'a self,
        visit: &mut impl FnMut(&'a Self) -> Result<(), E>,
    ) -> Result<(), E> {
        visit(self)?;
        match self {
            Self::Not { condition } | Self::AnyPlayer { condition, .. } => {
                condition.try_walk(visit)
            }
            Self::All { conditions } => conditions.iter().try_for_each(|c| c.try_walk(visit)),
            Self::Compare { .. }
            | Self::Among { .. }
            | Self::Exists { .. }
            | Self::Satisfies { .. }
            | Self::Designated { .. }
            | Self::Measured { .. }
            | Self::Past { .. }
            | Self::DeclaredAttackers { .. }
            | Self::CurrentPhase { .. }
            | Self::DayNight { .. } => Ok(()),
        }
    }

    /// Whether this condition or any condition beneath it satisfies
    /// `wanted`.
    pub fn any_cond(&self, wanted: &mut impl FnMut(&Self) -> bool) -> bool {
        self.try_walk(&mut |c| if wanted(c) { Err(()) } else { Ok(()) })
            .is_err()
    }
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
    Players { players: PlayerExpr },
    Objects { set: SetExpr },
}

/// CR 118.12 and 608.2h: the mana the resolving instruction asks for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ManaRequirement {
    pub generic: Amount,
    pub colored: Vec<Color>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hybrid_mana: Vec<ColorHybridSymbol>,
    /// CR 106.6, 107.3: the printed cost has an {X}, whoever chose it and
    /// whatever it is; `generic` holds its amount.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub contains_x: bool,
}

impl ManaRequirement {
    pub fn fixed_cost(&self) -> Option<ManaCost> {
        if !self.hybrid_mana.is_empty() {
            return None;
        }
        Some(ManaCost {
            generic: self.generic.as_fixed()?.clone(),
            colored: self.colored.clone(),
        })
    }

    /// CR 107.4e: the admitted hybrid has two distinct colors.
    pub fn hybrid_choices(&self) -> Option<[HybridPayment; 2]> {
        let [symbol] = self.hybrid_mana.as_slice() else {
            return None;
        };
        let [HybridPayment::Mana(a), HybridPayment::Mana(b)] = symbol.colors else {
            return None;
        };
        (a != b && a != Color::C && b != Color::C).then_some(symbol.colors)
    }
}

impl From<ManaCost> for ManaRequirement {
    fn from(cost: ManaCost) -> Self {
        Self {
            generic: Amount::Fixed {
                value: cost.generic,
            },
            colored: cost.colored,
            hybrid_mana: vec![],
            contains_x: false,
        }
    }
}

pub type ResolutionCost = CostTerm<ManaRequirement, Amount>;

impl ResolutionCost {
    pub fn mana(cost: impl Into<ManaRequirement>) -> Self {
        Self::Mana { cost: cost.into() }
    }
}

/// Who settles a resolving [`Node::Choose`].
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "by", rename_all = "snake_case", deny_unknown_fields)]
pub enum ChoiceBy {
    /// CR 608.2d: `player` decides.
    Decision { player: PlayerExpr },
    /// CR 705.1-705.2, 706.1, 608.2d: the outcome is random. `player`
    /// performs the random action (flips the coin, rolls the die, picks at
    /// random); nobody is asked, and the result comes from the match's
    /// seeded sampler.
    Random { player: PlayerExpr },
    /// CR 701.38a, 800.4a: each player still in the game votes once, in
    /// turn order starting with `starting`. Every ballot is public as it is
    /// cast (CR 101.4b). A player who has left casts nothing and their vote
    /// is not reassigned; a ballot cast before its voter left still counts.
    Vote { starting: PlayerExpr },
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
    Each {
        member: u32,
        players: PlayerExpr,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        decider: Option<PlayerExpr>,
    },
}

impl ChoiceBy {
    pub fn decision(player: PlayerExpr) -> Self {
        Self::Decision { player }
    }

    /// The one deciding player; a random outcome, a vote and a choice for
    /// each player have none.
    pub fn decider(&self) -> Option<&PlayerExpr> {
        match self {
            Self::Decision { player } => Some(player),
            Self::Random { .. } | Self::Vote { .. } | Self::Each { .. } => None,
        }
    }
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
    /// resolving. Only an option that is possible now can be chosen; when
    /// none is, the choice does nothing. The chosen option is performed;
    /// nothing is bound, so the enclosing `Choose`'s body is empty.
    Instructions { options: Vec<Node> },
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
        among: SetExpr,
        total: Amount,
        #[serde(default, skip_serializing_if = "is_false")]
        up_to: bool,
    },
    /// CR 701.38b: one of two named words, cast as a ballot by each voter
    /// of a [`ChoiceBy::Vote`]. The tally is bound as `var` and read only
    /// through [`super::Amount::Votes`].
    Words { words: Vec<String> },
}

/// The kinds of value a resolution choice names.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "value", rename_all = "snake_case", deny_unknown_fields)]
pub enum ValueDomain {
    /// CR 122.5: existing kinds that the enclosed transfer can move.
    CounterKind,
    /// CR 205.3m: one creature type.
    CreatureType,
    /// CR 305.6: one basic land type.
    BasicLandType,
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
    /// read only through [`ColorsValue::Chosen`].
    Colors { minimum: u32, maximum: u32 },
}

impl ValueDomain {
    /// The kind a player names; a coin or a die is never named.
    pub fn kind(&self) -> Option<ValueKind> {
        match self {
            Self::CounterKind => Some(ValueKind::CounterKind),
            Self::CreatureType => Some(ValueKind::CreatureType),
            Self::BasicLandType => Some(ValueKind::BasicLandType),
            Self::CardType { .. } => Some(ValueKind::CardType),
            Self::Colors { .. } => Some(ValueKind::Colors),
            Self::Coin { .. } | Self::Die { .. } => None,
        }
    }
}

/// The kind of a chosen value, without its domain.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ValueKind {
    CounterKind,
    CreatureType,
    BasicLandType,
    CardType,
    /// CR 105.4: one or more of the five colors.
    Colors,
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

impl CardTypeName {
    /// CR 205.2a: the card types a Commander object can have, in that
    /// rule's alphabetical order.
    pub const ALL: [Self; 9] = [
        Self::Artifact,
        Self::Battle,
        Self::Creature,
        Self::Enchantment,
        Self::Instant,
        Self::Kindred,
        Self::Land,
        Self::Planeswalker,
        Self::Sorcery,
    ];
    /// CR 110.4: the permanent types.
    pub const PERMANENT: [Self; 6] = [
        Self::Artifact,
        Self::Battle,
        Self::Creature,
        Self::Enchantment,
        Self::Land,
        Self::Planeswalker,
    ];

    /// The represented card type, if any admitted object can have it.
    pub fn card_kind(self) -> Option<CardKind> {
        Some(match self {
            Self::Artifact => CardKind::Artifact,
            Self::Creature => CardKind::Creature,
            Self::Enchantment => CardKind::Enchantment,
            Self::Instant => CardKind::Instant,
            Self::Land => CardKind::Land,
            Self::Planeswalker => CardKind::Planeswalker,
            Self::Sorcery => CardKind::Sorcery,
            Self::Kindred => CardKind::Kindred,
            Self::Battle => return None,
        })
    }

    pub fn index(self) -> u8 {
        self as u8
    }

    /// The printed name (CR 205.2a).
    pub fn name(self) -> &'static str {
        match self {
            Self::Artifact => "Artifact",
            Self::Battle => "Battle",
            Self::Creature => "Creature",
            Self::Enchantment => "Enchantment",
            Self::Instant => "Instant",
            Self::Kindred => "Kindred",
            Self::Land => "Land",
            Self::Planeswalker => "Planeswalker",
            Self::Sorcery => "Sorcery",
        }
    }
}

/// A value a player chose (CR 608.2d, 614.12): what an object must have
/// to be "of the chosen type", or the colors an effect sets.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "value", rename_all = "snake_case", deny_unknown_fields)]
pub enum ChosenValue {
    CounterKind {
        counter: CounterKind,
    },
    CreatureType {
        kind: CreatureType,
    },
    BasicLandType {
        kind: crate::BasicLandType,
    },
    CardType {
        kind: CardTypeName,
    },
    /// CR 105.4: distinct colors, in the order chosen.
    Colors {
        colors: Vec<Color>,
    },
}

impl ChosenValue {
    /// CR 205.2a, 205.3: the one predicate an object "of the chosen type"
    /// satisfies, whichever carrier holds the answer. A type no admitted
    /// object has matches nothing. Chosen colors have no such reading:
    /// they are read only through [`ColorsValue::Chosen`]. `negated` is the
    /// one predicate an object "that isn't of the chosen type" satisfies.
    pub fn atom(&self, negated: bool) -> Option<Atom> {
        if let Some(subtype) = self.subtype().map(str::to_owned) {
            return Some(if negated {
                Atom::NotSubtype { subtype }
            } else {
                Atom::Subtype { subtype }
            });
        }
        Some(match (self, negated) {
            (Self::CardType { kind }, _) => match (kind.card_kind(), negated) {
                (Some(kind), false) => Atom::Type { kind },
                (Some(kind), true) => Atom::NotType { kind },
                (None, false) => Atom::AnyType { kinds: vec![] },
                // Nothing has a type no object can have, so every object
                // is not of it.
                (None, true) => Atom::AnyOf {
                    alternatives: vec![Pred::default()],
                },
            },
            _ => return None,
        })
    }

    /// CR 205.3: the subtype this names.
    pub fn subtype(&self) -> Option<&'static str> {
        match self {
            Self::CreatureType { kind } => Some(kind.name()),
            Self::BasicLandType { kind } => Some(kind.subtype()),
            _ => None,
        }
    }

    pub fn kind(&self) -> ValueKind {
        match self {
            Self::CounterKind { .. } => ValueKind::CounterKind,
            Self::CreatureType { .. } => ValueKind::CreatureType,
            Self::BasicLandType { .. } => ValueKind::BasicLandType,
            Self::CardType { .. } => ValueKind::CardType,
            Self::Colors { .. } => ValueKind::Colors,
        }
    }

    /// Whether the answer is in `domain`.
    pub fn within(&self, domain: &ValueDomain) -> bool {
        match (self, domain) {
            (Self::CounterKind { counter }, ValueDomain::CounterKind) => {
                counter.admitted() || *counter == CounterKind::Loyalty
            }
            (Self::CreatureType { .. }, ValueDomain::CreatureType)
            | (Self::BasicLandType { .. }, ValueDomain::BasicLandType) => true,
            (Self::CardType { kind }, ValueDomain::CardType { among }) => among.contains(kind),
            (Self::Colors { colors }, &ValueDomain::Colors { minimum, maximum }) => {
                colors_within(colors, minimum, maximum)
            }
            _ => false,
        }
    }
}

/// CR 105.4: `colors` are between `minimum` and `maximum` distinct colors,
/// none of them colorless.
pub fn colors_within(colors: &[Color], minimum: u32, maximum: u32) -> bool {
    let count = colors.len() as u32;
    (minimum..=maximum).contains(&count)
        && colors
            .iter()
            .enumerate()
            .all(|(i, c)| *c != Color::C && !colors[..i].contains(c))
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
    /// The whole hand of one player.
    Hand { player: PlayerExpr },
    /// Cards an enclosing inspection already bound ("reveal it").
    Objects { set: SetExpr },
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

/// CR 107.3: the X of one resolution payment, bound as `var` in the payment
/// and in the instruction it buys. `value` is read outside that binding.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PaidX {
    pub var: u32,
    pub value: PaidXValue,
}

/// Where a payment's X gets its value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum PaidXValue {
    /// CR 107.3f: nothing else defines it, so the payer chooses it as they
    /// start to pay, up to the printed `maximum`.
    Chosen {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        maximum: Option<Amount>,
    },
    /// CR 107.3c, 608.2h: the text defines it, so nobody chooses it; it is
    /// read once, as the payment is offered.
    Defined { amount: Amount },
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
    /// [`Past::Kept`]. It names a member of a sequence or an instruction of
    /// the program, adds no node address, and is unique in the program.
    Keep {
        id: u32,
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
        action: KeywordAction,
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
    /// `BoundVar { id: var }`, a value through [`Atom::ChosenValue`]). An
    /// instruction choice performs the chosen option and binds nothing.
    /// Targets never come from a choice (CR 601.2c, 115).
    Choose {
        var: u32,
        chooser: ChoiceBy,
        domain: ChoiceDomain,
        body: Box<Node>,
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
    /// CR 118.12a: perform `node` unless `payer` pays.
    UnlessPays {
        payer: PlayerExpr,
        payment: ResolutionCost,
        node: Box<Node>,
    },
    /// CR 118.12, 608.2c: perform `node` if `payer` starts to pay the cost.
    IfPays {
        payer: PlayerExpr,
        payment: ResolutionCost,
        /// A player who can pay must start payment.
        #[serde(default, skip_serializing_if = "is_false")]
        required: bool,
        /// CR 107.3: the X `payment` and `node` read.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        x: Option<PaidX>,
        node: Box<Node>,
    },
    /// CR 603.7: perform `node` when the delayed event next occurs.
    Delayed {
        event: DelayedEvent,
        /// CR 603.7c: what `program` starts with. A death watch takes the
        /// target it watches.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        take: Vec<Take>,
        program: Box<SpellProgram>,
    },
    /// CR 603.12: create a separate trigger upon performing an action.
    Reflexive {
        when: ReflexiveWhen,
        /// CR 603.7c: what `program` starts with, besides that action.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        take: Vec<Take>,
        program: Box<SpellProgram>,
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
/// reads the entry like one of its own steps', as `Past::Kept { id }`.
#[mtg_de::via_value(crate)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Take {
    pub id: u32,
    pub from: TakeFrom,
}

/// Where the creator finds what the trigger takes.
#[mtg_de::via_value(crate)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "take", rename_all = "snake_case", deny_unknown_fields)]
pub enum TakeFrom {
    /// The objects an earlier step made or moved (CR 400.7j), those of every
    /// pass of a loop (CR 111.1).
    Past { of: Past },
    /// The enclosing trigger's object in this role.
    Event { role: EventObjectRole },
    /// The creator's announced target in this slot.
    Target { slot: u32 },
    /// The object this resolving spell becomes (CR 400.7a, 608.3a).
    #[serde(deserialize_with = "no_operands")]
    Became,
}

impl Node {
    /// CR 603.7c: what the trigger this node creates takes.
    pub fn takes(&self) -> &[Take] {
        match self {
            Self::Delayed { take, .. } | Self::Reflexive { take, .. } => take,
            _ => &[],
        }
    }
}

impl Take {
    /// The entry, and the creator's name of the step that saved it.
    pub fn kept(&self) -> Option<(u32, u32)> {
        match self.from {
            TakeFrom::Past { of } => Some((self.id, of.kept_id()?)),
            _ => None,
        }
    }
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "performed", rename_all = "snake_case", deny_unknown_fields)]
pub enum ReflexiveWhen {
    /// CR 118.12, 603.12: the enclosing `IfPays` payment was made. Its
    /// decision is the event, so this is admitted only as that body.
    Paid,
    /// CR 603.12, 603.12a: the action saved as `of` was performed: its
    /// result amount is positive ([`super::performed_producer`]). A move's
    /// destination is its own verb's.
    Did { of: Past },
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

impl Edges {
    /// Every child.
    pub const ALL: Self = Self {
        options: true,
        triggers: true,
    };
    /// What this resolution performs: no trigger program.
    pub const RESOLUTION: Self = Self {
        options: true,
        triggers: false,
    };
    /// Bodies only: no instruction option and no trigger program.
    pub const BODIES: Self = Self {
        options: false,
        triggers: false,
    };
}

/// The one list of a node's children, in written order. Every recursive
/// node walk goes through it, so a new variant names its children here
/// only. `$iter` is `iter` or `iter_mut`.
macro_rules! node_children {
    ($node:expr, $edges:expr, $iter:ident, $visit:expr) => {{
        let mut visit = $visit;
        match $node {
            Node::Do(_) => {}
            Node::Seq(nodes) => {
                for node in nodes.$iter() {
                    visit(node)?;
                }
            }
            Node::If {
                then, otherwise, ..
            } => {
                visit(then)?;
                if let Some(otherwise) = otherwise {
                    visit(otherwise)?;
                }
            }
            Node::Choose { domain, body, .. } => {
                if $edges.options
                    && let ChoiceDomain::Instructions { options } = domain
                {
                    for option in options.$iter() {
                        visit(option)?;
                    }
                }
                visit(body)?;
            }
            Node::Keep { node, .. }
            | Node::Optional { node, .. }
            | Node::Attempt { node, .. }
            | Node::UnlessPays { node, .. }
            | Node::IfPays { node, .. }
            | Node::BindObjects { body: node, .. }
            | Node::ForEach { body: node, .. }
            | Node::Perform { body: node, .. }
            | Node::Inspect { body: node, .. }
            | Node::Repeat { body: node, .. } => visit(node)?,
            Node::Delayed { program, .. } | Node::Reflexive { program, .. } => {
                if $edges.triggers {
                    for crate::Instruction::Kernel { node, .. } in program.instructions.$iter() {
                        visit(node)?;
                    }
                }
            }
        }
        Ok(())
    }};
}

impl Node {
    /// The node a [`Self::Keep`] names, or this node.
    pub fn unnamed(&self) -> &Self {
        match self {
            Self::Keep { node, .. } => node,
            node => node,
        }
    }

    /// The entry this node saves ([`Self::Keep`]).
    pub fn kept(&self) -> Option<u32> {
        match self {
            Self::Keep { id, .. } => Some(*id),
            _ => None,
        }
    }

    /// Names this node `id` ([`Self::Keep`]).
    pub fn keep(self, id: u32) -> Self {
        Self::Keep {
            id,
            node: Box::new(self),
        }
    }

    /// CR 608.2c: whether a choice's instruction acts on what was not chosen
    /// ("the rest"), so that what was chosen is kept.
    pub fn keeps_chosen(&self) -> bool {
        self.rest_verb().is_some()
    }

    /// CR 608.2c: the verb of a choice's instruction that acts on the rest.
    pub fn rest_verb(&self) -> Option<&Verb> {
        let Self::Choose { var, body, .. } = self else {
            return None;
        };
        let unchosen = Atom::IsNot {
            object: Ref::BoundVar { id: *var },
        };
        body.try_walk(Edges::ALL, &mut |node| match node {
            Self::Do(
                verb @ (Verb::Destroy {
                    what: SetExpr::Matching { filter, .. },
                    ..
                }
                | Verb::Sacrifice {
                    what: SetExpr::Matching { filter, .. },
                    ..
                }
                | Verb::Move {
                    what: SetExpr::Matching { filter, .. },
                    ..
                }),
            ) if filter.0.contains(&unchosen) => Err(verb),
            _ => Ok(()),
        })
        .err()
    }

    /// CR 705.2: a called flip with no branches produces a numeric win indicator.
    pub fn called_choice(&self) -> bool {
        matches!(self.unnamed(), Self::Choose {
            chooser: ChoiceBy::Random { .. },
            domain: ChoiceDomain::Value { kind: ValueDomain::Coin { called: true } },
            body, ..
        } if matches!(body.as_ref(), Self::Seq(steps) if steps.is_empty()))
    }

    /// CR 608.2c, 705.2: each continuing pass consumed one independent win.
    /// Its zero-based terminal iteration is exactly the number of wins.
    pub fn repeated_flipper(&self) -> Option<&PlayerExpr> {
        let Self::Repeat {
            more: None,
            body,
            again:
                Cond::Compare {
                    left:
                        Amount::Var {
                            of:
                                Ref::Past {
                                    of: Past::Kept { id: read },
                                    role: StepRole::Amount,
                                    side: None,
                                },
                        },
                    cmp: Cmp::Exactly,
                    right,
                },
        } = self.unnamed()
        else {
            return None;
        };
        let Self::Seq(steps) = body.as_ref() else {
            return None;
        };
        let [Self::Keep { id, node: choice }] = steps.as_slice() else {
            return None;
        };
        match choice.as_ref() {
            Self::Choose {
                chooser: ChoiceBy::Random { player },
                ..
            } if id == read
                && right.as_fixed() == Some(&Quantity::from(1))
                && choice.called_choice() =>
            {
                Some(player)
            }
            _ => None,
        }
    }

    /// CR 608.2c, 608.2d: "each player may [act]" exposes only the players
    /// who said yes to later siblings ("for each player who does").
    pub fn projects_players(&self) -> bool {
        matches!(
            self.unnamed(),
            Self::Choose {
                chooser: ChoiceBy::Each { .. },
                domain: ChoiceDomain::Players { .. },
                ..
            }
        )
    }

    /// CR 608.2c: these control steps expose only a number to later siblings.
    pub fn projects_number(&self) -> bool {
        self.called_choice() || self.repeated_flipper().is_some()
    }

    /// CR 111.1, 603.7c: the unique creation by the controller in this
    /// action, including a single batch distributed over a player set.
    pub fn controller_creation(&self) -> Option<(&[u32], &[TokenPart])> {
        let path: &[u32] = match self.unnamed() {
            Self::Do(_) => &[],
            _ if self.distributes_selection() => &[0, 0],
            Self::ForEach {
                over: Domain::Players { .. },
                body,
                ..
            } if matches!(**body, Self::Seq(_)) => &[0, 0],
            Self::ForEach {
                var,
                over: Domain::Objects { .. },
                body,
            } if distributes_object_actions(*var, body) => &[0],
            _ if self.distributes_tokens() => &[0],
            Self::If {
                then: node,
                otherwise: None,
                ..
            }
            | Self::IfPays { node, .. }
            | Self::Optional { node, .. }
                if matches!(**node, Self::Do(_)) =>
            {
                &[0]
            }
            _ => return None,
        };
        match self.performed_once_at(path)?.verb()? {
            Verb::CreateTokens {
                controller, parts, ..
            } if controller.is_you() => Some((path, parts)),
            _ => None,
        }
    }

    /// CR 110.2a, 608.2f: the owner return, which moves every member of its
    /// set onto the battlefield in one event, each under its owner's
    /// control: its member variable and set. The one object-distributed
    /// action that may also be a step of a direct sequence (CR 608.2c).
    pub fn returned_to_owners(&self) -> Option<(u32, &SetExpr)> {
        match self.unnamed() {
            Self::ForEach {
                var,
                over: Domain::Objects { set },
                body,
            } if matches!(body.unnamed(), Self::Do(Verb::Move { .. }))
                && distributes_object_actions(*var, body) =>
            {
                Some((*var, set))
            }
            _ => None,
        }
    }

    /// The final action may create one independent resolution trigger.
    pub fn resolution_followup(&self) -> Option<(&Self, &SpellProgram)> {
        match self {
            Self::Delayed { program, .. } | Self::Reflexive { program, .. } => {
                Some((self, program))
            }
            Self::Seq(nodes) => nodes.last()?.resolution_followup(),
            Self::IfPays { .. } if let Some((_, _, trigger)) = self.reflexive_payment() => {
                trigger.resolution_followup()
            }
            _ => self.guarded_delay()?.resolution_followup(),
        }
    }

    /// CR 603.7a: the delayed trigger that is all a condition or payment
    /// guards ("If it was kicked, sacrifice it at the beginning of ...").
    pub fn guarded_delay(&self) -> Option<&Self> {
        match self.unnamed() {
            Self::If {
                then: node,
                otherwise: None,
                ..
            }
            | Self::IfPays { node, .. }
                if matches!(**node, Self::Delayed { .. }) =>
            {
                Some(node)
            }
            _ => None,
        }
    }

    /// CR 603.12: the final `IfPays` whose body is its reflexive trigger
    /// ("you may [pay]. When you do, ..."): its payer, payment and trigger.
    pub fn reflexive_payment(&self) -> Option<(&PlayerExpr, &ResolutionCost, &Self)> {
        match self {
            Self::IfPays {
                payer,
                payment,
                node,
                ..
            } if matches!(
                node.as_ref(),
                Self::Reflexive {
                    when: ReflexiveWhen::Paid,
                    ..
                }
            ) =>
            {
                Some((payer, payment, node))
            }
            Self::Seq(nodes) => nodes.last()?.reflexive_payment(),
            _ => None,
        }
    }

    /// Whether any verb of this tree, including the programs of its
    /// delayed and reflexive triggers, satisfies `wanted`.
    pub fn any_verb(&self, wanted: &mut impl FnMut(&Verb) -> bool) -> bool {
        self.any_node(&mut |node| matches!(node, Self::Do(verb) if wanted(verb)))
    }

    /// Whether this node or any node beneath it, including the programs
    /// of its delayed and reflexive triggers, satisfies `wanted`.
    pub fn any_node(&self, wanted: &mut impl FnMut(&Self) -> bool) -> bool {
        self.any_along(Edges::ALL, wanted)
    }

    /// Visits this node and every node beneath it in [`Self::any_node`]'s
    /// order, including the programs of its delayed and reflexive triggers.
    pub fn each_node<'a>(&'a self, visit: &mut impl FnMut(&'a Self)) {
        let Ok(()) = self.try_walk(Edges::ALL, &mut |node| {
            visit(node);
            Ok::<(), std::convert::Infallible>(())
        });
    }

    /// Whether this node or any node beneath it along `edges` satisfies
    /// `wanted`.
    pub fn any_along(&self, edges: Edges, wanted: &mut impl FnMut(&Self) -> bool) -> bool {
        self.try_walk(edges, &mut |node| {
            if wanted(node) { Err(()) } else { Ok(()) }
        })
        .is_err()
    }

    /// Calls `visit` on this node, then on every node beneath it along
    /// `edges`, in written order, stopping at the first error.
    pub fn try_walk<'a, E>(
        &'a self,
        edges: Edges,
        visit: &mut impl FnMut(&'a Self) -> Result<(), E>,
    ) -> Result<(), E> {
        visit(self)?;
        node_children!(self, edges, iter, |child: &'a Self| child
            .try_walk(edges, visit))
    }

    /// Calls `visit` on each child of this node along `edges`, in written
    /// order, stopping at the first error. The caller recurses.
    pub fn try_children_mut<E>(
        &mut self,
        edges: Edges,
        visit: &mut impl FnMut(&mut Self) -> Result<(), E>,
    ) -> Result<(), E> {
        node_children!(self, edges, iter_mut, |child: &mut Self| visit(child))
    }

    /// The kernel's one node address: child `index` of this node. A `Seq`
    /// member is its position; `If` is `then` at 0 and `otherwise` at 1;
    /// option `i` of an instruction choice is at `i + 1` (CR 608.2d), its
    /// (empty) body at 0; every other body is at 0. A name adds no address:
    /// the child is the named node.
    pub fn child(&self, index: u32) -> Option<&Self> {
        self.written_child(index).map(Self::unnamed)
    }

    /// [`Self::child`] as written, with its name.
    pub fn written_child(&self, index: u32) -> Option<&Self> {
        match self.unnamed() {
            Self::Seq(nodes) => nodes.get(index as usize),
            Self::If {
                then, otherwise, ..
            } => match index {
                0 => Some(then.as_ref()),
                1 => otherwise.as_deref(),
                _ => None,
            },
            Self::Choose {
                domain: ChoiceDomain::Instructions { options },
                ..
            } if index > 0 => options.get(index as usize - 1),
            Self::BindObjects { body, .. }
            | Self::ForEach { body, .. }
            | Self::Choose { body, .. }
            | Self::Perform { body, .. }
            | Self::Inspect { body, .. }
            | Self::Optional { node: body, .. }
            | Self::Attempt { node: body, .. }
            | Self::UnlessPays { node: body, .. }
            | Self::IfPays { node: body, .. }
            | Self::Repeat { body, .. }
                if index == 0 =>
            {
                Some(body.as_ref())
            }
            _ => None,
        }
    }

    /// CR 107.3f: a payment whose payer chooses its X as they start to pay.
    pub fn payer_chooses_x(&self) -> bool {
        matches!(
            self.unnamed(),
            Self::IfPays {
                x: Some(PaidX {
                    value: PaidXValue::Chosen { .. },
                    ..
                }),
                ..
            }
        )
    }

    /// CR 608.2e-f: a single token batch can follow another action in
    /// a sequence. Each player's quantity reads the same settled results.
    pub fn distributes_tokens(&self) -> bool {
        matches!(self.unnamed(), Self::ForEach { var, over: Domain::Players { .. }, body }
            if matches!(body.unnamed(), Self::Do(Verb::CreateTokens { .. }))
                && distributes_player_actions(*var, body))
    }

    /// CR 608.2d-f: a single choice binds the entire set distributed by its child.
    pub fn distributes_selection(&self) -> bool {
        matches!(self.unnamed(), Self::Choose { var, domain: ChoiceDomain::Players { .. }, body, .. }
            if body.distributes_tokens() && matches!(body.unnamed(), Self::ForEach {
                over: Domain::Players { players: PlayerExpr::Is { who: Ref::BoundVar { id } } }, ..
            } if id == var))
    }

    /// CR 608.2d, 608.2h: a choice of exactly one object for one created
    /// replacement or prevention effect, which keeps the object it chose.
    /// The body is performed once.
    pub fn installs_for_chosen_object(&self) -> bool {
        matches!(self.unnamed(), Self::Choose {
            chooser: ChoiceBy::Decision { .. },
            domain: ChoiceDomain::Objects { minimum, maximum, .. },
            body,
            ..
        } if minimum == maximum
            && minimum.as_fixed() == Some(&Quantity::from(1))
            && matches!(body.unnamed(), Self::Do(Verb::InstallReplacement { .. })))
    }

    /// The node at `path` beneath this one, by [`Node::child`].
    pub fn at(&self, path: &[u32]) -> Option<&Self> {
        path.iter()
            .try_fold(self.unnamed(), |node, &index| node.child(index))
    }

    /// The entry the node at `path` saves, when it is named.
    pub fn kept_at(&self, path: &[u32]) -> Option<u32> {
        match path.split_last() {
            None => self.kept(),
            Some((index, above)) => self.at(above)?.written_child(*index)?.kept(),
        }
    }

    /// The step this tree saves as `id`, with its address.
    pub fn find_kept(&self, id: u32) -> Option<(Vec<u32>, &Self)> {
        if self.kept() == Some(id) {
            return Some((vec![], self));
        }
        (0..)
            .map_while(|index| self.written_child(index).map(|child| (index, child)))
            .find_map(|(index, child)| {
                let (mut path, named) = child.find_kept(id)?;
                path.insert(0, index);
                Some((path, named))
            })
    }

    /// The node at `path` when every node above it performs its child at
    /// most once per performance of this root: a `Seq` member, an `If`
    /// branch, or the body of an optional or paid action. The root may
    /// also be a player- or object-distributing `ForEach`, which the kernel
    /// performs as one action across its members (CR 608.2e, 608.2h), or a coin flip's,
    /// die roll's or decided value's body, performed once (CR 705.1, 706.1,
    /// 608.2d), or the tokens or control a choice of exactly one opponent gives
    /// that player, through the choice and its `ForEach` together
    /// (CR 608.2d, 104.2a), or the effect one chosen object is saved in
    /// ([`Self::installs_for_chosen_object`]). Other iterating
    /// and choice bodies (`ForEach`, `Choose`, `Inspect`) bind per member
    /// and are not addressed here. A durable result (a token or a resolved effect)
    /// records this address as its provenance (CR 111.1, 611.2).
    pub fn performed_once_at(&self, path: &[u32]) -> Option<&Self> {
        self.performed_at(path, false)
    }

    /// CR 608.2c, 111.1: [`Self::performed_once_at`], also through a
    /// repeat's passes, when the node there creates tokens from a fixed
    /// recipe ([`Verb::fixed_token_recipe`]): every pass makes the same
    /// tokens, so the address names their recipe.
    pub fn repeated_recipe_at(&self, path: &[u32]) -> Option<&Self> {
        self.performed_at(path, true)
            .filter(|node| node.verb().is_some_and(Verb::fixed_token_recipe))
    }

    fn performed_at(&self, path: &[u32], through_repeat: bool) -> Option<&Self> {
        let root = self.unnamed();
        let mut node = root;
        let mut chosen = false;
        for (depth, &index) in path.iter().enumerate() {
            let choice = std::mem::replace(&mut chosen, node.acts_once_for_chosen_opponent());
            let once = match node {
                Self::Repeat { .. } => through_repeat,
                // CR 608.2d: one chosen opponent; the next node is its `ForEach`.
                Self::Choose { .. } if chosen => true,
                Self::ForEach { .. } if choice || node.creates_after_controller_declines() => true,
                Self::Choose { .. } if depth == 0 && root.distributes_selection() => true,
                // CR 608.2d: one selection of objects performs its body once.
                Self::Choose {
                    domain: ChoiceDomain::Objects { .. },
                    ..
                } => true,
                Self::Seq(_)
                | Self::BindObjects { .. }
                | Self::If { .. }
                | Self::Optional { .. }
                | Self::Attempt { .. }
                | Self::UnlessPays { .. }
                | Self::IfPays { .. } => true,
                // CR 705.1, 706.1: one flip or roll performs its body once;
                // CR 608.2d: so does one decided value; `index` names the one
                // option chosen between instructions.
                Self::Choose {
                    chooser: ChoiceBy::Random { .. } | ChoiceBy::Decision { .. },
                    domain: ChoiceDomain::Value { .. } | ChoiceDomain::Instructions { .. },
                    ..
                } => true,
                // CR 701.38a: one vote performs its body once; CR 101.4:
                // so do the choices made for each player.
                Self::Choose {
                    chooser: ChoiceBy::Vote { .. } | ChoiceBy::Each { .. },
                    ..
                } => true,
                Self::ForEach {
                    var,
                    over: Domain::Players { .. },
                    body,
                } => {
                    depth == 0 && distributes_player_actions(*var, body)
                        || depth == 1
                            && (matches!(root, Self::Seq(_)) || root.distributes_selection())
                            && node.distributes_tokens()
                }
                Self::ForEach {
                    var,
                    over: Domain::Objects { .. },
                    body,
                } => {
                    depth == 0 && distributes_object_actions(*var, body)
                        || depth == 1
                            && matches!(root, Self::Seq(_))
                            && node.returned_to_owners().is_some()
                }
                _ => false,
            };
            if !once {
                return None;
            }
            node = node.child(index)?;
        }
        Some(node)
    }

    /// The verb of a single-action node, whether or not it is named.
    pub fn verb(&self) -> Option<&Verb> {
        match self.unnamed() {
            Self::Do(verb) => Some(verb),
            _ => None,
        }
    }

    /// CR 115.3, 608.2b: the node acts once on every announced slot,
    /// `0..count`, as one set. A value chosen once for the whole set (CR
    /// 608.2d: "the color of your choice") may lead a uniform continuous
    /// effect over it, and a choice among the whole set may lead the move of
    /// the chosen members.
    pub fn batches_targets(&self, count: usize) -> bool {
        match self.unnamed() {
            Self::Do(verb) => verb.batches_targets(count),
            Self::Choose {
                domain: ChoiceDomain::Value { .. },
                body,
                ..
            } => matches!(body.unnamed(), Self::Do(verb)
                if verb.uniform_continuous().is_some() && verb.batches_targets(count)),
            Self::Choose {
                var,
                domain:
                    ChoiceDomain::Objects {
                        set: SetExpr::Targets { slots },
                        ..
                    },
                body,
                ..
            } => {
                slots.iter().copied().eq(0..count as u32)
                    && matches!(body.verb(), Some(Verb::Move {
                        what: SetExpr::Pool { pool: Ref::BoundVar { id } },
                        to: Destination::Battlefield { .. },
                    }) if id == var)
            }
            _ => false,
        }
    }

    /// CR 608.2b-c: the one step of a sequence that reads an announced
    /// target, whose siblings act without one. `None` when several do.
    pub fn sole_target_reader(steps: &[Self]) -> Option<&Self> {
        let mut readers = steps.iter().filter(|step| !target_slots(step).is_empty());
        readers.next().filter(|_| readers.next().is_none())
    }

    /// CR 608.2b-c: a counter placement whose every part naming `slot` puts
    /// counters on that target alone, with an amount that does not read it.
    /// Without that target those parts have no recipient and the other
    /// parts still place, so the instruction is not skipped.
    pub fn places_without_target(&self, slot: u32) -> bool {
        let Some(Verb::PutCounters { parts }) = self.verb() else {
            return false;
        };
        let reads = |part: CounterPart| {
            target_slots(&Node::Do(Verb::PutCounters { parts: vec![part] })).contains(&slot)
        };
        parts.len() > 1
            && parts.iter().all(|part| {
                !reads(part.clone())
                    || (part.on == SetExpr::target(slot)
                        && !reads(CounterPart {
                            on: SetExpr::source(),
                            ..part.clone()
                        }))
            })
    }

    /// CR 608.2b: the one announced object a target-group leaf acts on.
    /// The leaf's whole action applies to that object, so it is skipped
    /// when the object was not chosen or is an illegal target.
    pub fn group_leaf_slot(&self) -> Option<u32> {
        let one = |set: &SetExpr| match set {
            SetExpr::One {
                object: Ref::Target { slot },
            } => Some(*slot),
            _ => None,
        };
        let slot = match self.verb()? {
            Verb::Destroy { what, .. }
            | Verb::Move { what, .. }
            | Verb::Tap { what }
            | Verb::Untap { what }
            | Verb::PhaseOut { what }
            | Verb::ChangeFace { what }
            | Verb::ExchangeControl { what }
            | Verb::ClearStatus { what, .. } => one(what)?,
            verb if let Some(part) = verb.sole_counter_part() => one(&part.on)?,
            verb if let Some((what, _)) = verb.temporary_modification() => one(what)?,
            Verb::Damage {
                source: Ref::Source,
                hits,
            } => match hits.as_slice() {
                [DamageHit { to, .. }] => match to.as_slice() {
                    [
                        DamageTo::Ref {
                            who: Ref::Target { slot },
                        },
                    ] => *slot,
                    _ => return None,
                },
                _ => return None,
            },
            Verb::SetCombatRules {
                affects: CombatScope::Target { target },
                ..
            } => one(target)?,
            Verb::InstallRule {
                rule:
                    InstallableRule::Activation(ActivationProhibition {
                        affects: Ref::Target { slot },
                        ..
                    }),
                ..
            } => *slot,
            _ => return None,
        };
        (crate::kir::target_slots(self) == std::collections::BTreeSet::from([slot])).then_some(slot)
    }

    /// CR 107.1c, 608.2d: one pick of any number, tapping just that pool.
    pub fn tap_choice(&self) -> Option<&PlayerExpr> {
        let Self::Choose {
            var,
            chooser: ChoiceBy::Decision { player },
            domain:
                ChoiceDomain::Objects {
                    set,
                    minimum,
                    maximum: Amount::Count { set: counted },
                },
            body,
        } = self.unnamed()
        else {
            return None;
        };
        (minimum.as_fixed() == Some(&Quantity::zero()) && set == counted &&
            matches!(body.verb(), Some(Verb::Tap { what: SetExpr::Pool { pool: Ref::BoundVar { id } } }) if id == var)).then_some(player)
    }

    /// CR 118.12, 608.2d: one player's pick of objects, which was made if
    /// anything was picked, and what they pick from. A pick of two or more
    /// could be made in part, so it has no single answer.
    pub fn decided_choice(&self) -> Option<(&PlayerExpr, &SetExpr)> {
        match self.unnamed() {
            Self::Choose {
                chooser: ChoiceBy::Decision { player },
                domain: ChoiceDomain::Objects { set, minimum, .. },
                ..
            } if !player.is_group()
                && minimum.as_fixed().is_some_and(|n| *n <= Quantity::from(1)) =>
            {
                Some((player, set))
            }
            _ => None,
        }
    }

    /// CR 118.12, 608.2d: one player's "you may put a card from your hand"
    /// or graveyard somewhere: done if a card was picked. A hand never
    /// shows whether it held such a card (CR 402.3), so the answer is only
    /// "did" or "didn't".
    pub fn decided_search(&self) -> Option<&PlayerExpr> {
        match self.unnamed() {
            Self::Do(Verb::Search { player, search })
                if search.optional
                    && !search.from.is_library()
                    && !player.is_group()
                    && search.maximum.as_fixed() == Some(&Quantity::from(1)) =>
            {
                Some(player)
            }
            _ => None,
        }
    }

    /// CR 608.2d, 609.3: a single public selection of exactly or up to
    /// a fixed number of battlefield objects, before capping to availability.
    pub fn fixed_battlefield_choice(&self) -> Option<(&SetExpr, &Quantity, &Quantity)> {
        let Self::Choose {
            chooser: ChoiceBy::Decision { .. },
            domain:
                ChoiceDomain::Objects {
                    set:
                        set @ SetExpr::Matching {
                            zone: ZoneExpr::Battlefield,
                            ..
                        },
                    minimum,
                    maximum,
                },
            ..
        } = self.unnamed()
        else {
            return None;
        };
        Some((set, minimum.as_fixed()?, maximum.as_fixed()?))
    }

    /// CR 701.34a, 608.2d: proliferate's pick of any number of permanents,
    /// then any number of players, then their counters. Choosing none is
    /// legal, so it can always be done.
    pub fn proliferate_choice(&self) -> bool {
        let Self::Choose {
            var: objects,
            chooser: ChoiceBy::Decision { .. },
            domain: ChoiceDomain::Objects { minimum, .. },
            body,
        } = self.unnamed()
        else {
            return false;
        };
        let Self::Choose {
            var: players,
            chooser: ChoiceBy::Decision { .. },
            domain: ChoiceDomain::Players { minimum: least, .. },
            body,
        } = body.as_ref()
        else {
            return false;
        };
        let zero = Some(&Quantity::zero());
        minimum.as_fixed() == zero
            && least.as_fixed() == zero
            && matches!(body.verb(), Some(Verb::AddExistingCounters {
                on: SetExpr::Pool { pool: Ref::BoundVar { id: on } },
                players: Some(PlayerExpr::Is { who: Ref::BoundVar { id: who } }),
                ..
            }) if on == objects && who == players)
    }

    /// CR 608.2d, 701.3: the two objects of an attachment, possibly
    /// under singleton choices binding either side of that very action.
    pub fn attachment_operands(&self) -> Option<(Ref, Ref)> {
        match self.unnamed() {
            Self::Do(Verb::Attach { what, to }) => Some((*what, *to)),
            Self::Choose {
                var,
                chooser: ChoiceBy::Decision { .. },
                domain:
                    ChoiceDomain::Objects {
                        minimum, maximum, ..
                    },
                body,
            } if minimum == maximum && minimum.as_fixed() == Some(&Quantity::from(1)) => {
                let pair = body.attachment_operands()?;
                let bound = Ref::BoundVar { id: *var };
                ((pair.0 == bound) ^ (pair.1 == bound)).then_some(pair)
            }
            _ => None,
        }
    }

    /// Whether the kernel's control task performs this instruction: a
    /// control node, a named action (its entry is recorded there), or an
    /// action that reads an entry.
    pub fn uses_continuation(&self) -> bool {
        match self {
            Self::Seq(_) | Self::Keep { .. } | Self::BindObjects { .. } => true,
            Self::Optional { .. }
            | Self::Attempt { .. }
            | Self::If { .. }
            | Self::ForEach { .. }
            | Self::Choose { .. }
            | Self::Perform { .. }
            | Self::Inspect { .. }
            | Self::UnlessPays { .. }
            | Self::IfPays { .. }
            | Self::Repeat { .. } => true,
            Self::Reflexive { .. } => true,
            Self::Do(_) => reads_past(self),
            Self::Delayed { .. } => false,
        }
    }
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

/// CR 601.2b-c: the sole occurrence's cardinality at announcement. Its one
/// slot's `optional` sets the minimum (CR 115.6): an optional slot announces
/// at least none ("any number", "up to X"); a required `Any` slot at least
/// one ("one or more"), a required `X` or `Computed` slot exactly that many.
/// Read through `SpellProgram::target_count_bounds`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum VariableTargetCount {
    Any,
    X,
    /// CR 601.2c: one optional pick per player of a set fixed at
    /// announcement, in turn order from the controller; each pick's filter
    /// reads its own player as [`Ref::PickPlayer`].
    PerPlayer {
        players: PlayerExpr,
    },
    /// CR 601.2c, 107.3: a number the text defines: "up to X", where X is
    /// that number, for an optional slot; exactly that many for a required
    /// one ("another target for each time this spell was kicked"). The count
    /// is read once, as the targets are announced, and never again; it reads
    /// only what exists then ([`Amount::announcement_readable`]), and an
    /// exact one only the spell's payments ([`Amount::per_payment`]).
    Computed {
        count: Amount,
    },
}
