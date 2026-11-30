//! Amounts: fixed, referenced and computed quantities (CR 107.1-107.3).
use super::*;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "amount", rename_all = "snake_case", deny_unknown_fields)]
pub enum Amount {
    Fixed {
        value: Quantity,
    },
    /// A number a reference denotes: announced X, a step result, a bound
    /// variable.
    Var {
        of: Ref,
    },
    /// CR 608.2h: the number of objects in a set as the verb is performed.
    Count {
        set: SetExpr,
    },
    /// CR 102.2-102.3, 601.2f, 608.2h: the number of live players in a
    /// relative player set as the cost locks or the verb reads it, only
    /// those that pass `such_that` when it is present ("each opponent who
    /// controls more lands than you").
    CountPlayers {
        players: PlayerExpr,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        such_that: Option<PlayerTest>,
    },
    /// CR 608.2h: the members of a public set with a type chosen in
    /// the enclosing resolution.
    CountChosenCreatureType {
        set: SetExpr,
        var: u32,
    },
    /// A characteristic of one object, using last known information if it
    /// has left (CR 608.2h).
    StatOf {
        object: Ref,
        stat: Stat,
    },
    /// CR 608.2h: the greatest `stat` among the objects of a set as the verb
    /// is performed; zero when the set is empty.
    Greatest {
        set: SetExpr,
        stat: Stat,
    },
    /// CR 608.2h: "N for each [filter]": `factor` times a resolution count.
    Times {
        factor: Quantity,
        of: Box<Amount>,
    },
    /// CR 700.5: count matching mana symbols in permanents this player controls.
    Devotion {
        player: PlayerExpr,
        colors: Vec<Color>,
    },
    /// The life total of one player.
    LifeOf {
        player: PlayerExpr,
    },
    /// CR 122.1, 608.2h: how many counters of the named kind (or of all
    /// kinds) are on one object, using last known information if it has left.
    CountersOn {
        object: Ref,
        counter: Option<CounterKind>,
    },
    /// CR 509.1g, 702.23a: the number of creatures blocking `object` as the
    /// verb is performed, less `beyond`, never below zero.
    BlockersOf {
        object: Ref,
        beyond: u32,
    },
    /// CR 702.121a, 508.1: the number of opponents of the invocation's
    /// controller that player declared a creature attacking this combat.
    /// A creature put onto the battlefield attacking never attacked
    /// (CR 508.4).
    OpponentsAttacked {},
    /// CR 202.3, 601.2i: the total mana value of the spells `caster` cast
    /// this turn other than the resolving spell.
    OtherCastsManaValue {
        caster: PlayerExpr,
    },
    /// CR 601.2i, 903.8: completed commander casts by one player from
    /// the command zone during this game.
    CommandZoneCasts {
        player: PlayerExpr,
    },
    /// CR 601.2i, 608.2h: completed casts by one player this turn.
    TurnCasts {
        player: PlayerExpr,
        /// Read the history through the triggering cast (CR 603.2).
        #[serde(default, skip_serializing_if = "super::is_false")]
        through_event: bool,
    },
    /// CR 107.1, 208.2a: the sum of two or more numbers.
    Sum {
        terms: Vec<Amount>,
    },
    /// CR 107.1b: `minuend` minus `subtrahend`. The difference stays signed
    /// until the verb that reads it applies its own quantity rule.
    Difference {
        minuend: Box<Amount>,
        subtrahend: Box<Amount>,
    },
    /// CR 107.1a: half of a number, rounded down or up as printed.
    Half {
        of: Box<Amount>,
        #[serde(default, skip_serializing_if = "super::is_false")]
        round_up: bool,
    },
    /// CR 107.1, 208.1: the sum of `stat` over the objects of a set ("the
    /// total power of creatures you control"); zero when the set is empty.
    /// Read as a cost is determined (CR 601.2f) or an intervening comparison
    /// is checked (CR 603.4).
    Total {
        set: SetExpr,
        stat: Stat,
    },
    /// CR 500, 608.2h, 702.30a: the upkeep beginnings since `player`
    /// began controlling this incarnation. Absent if that player does not
    /// control it, using last known information once it leaves.
    UpkeepsInControl {
        object: Ref,
        player: PlayerExpr,
    },
    /// CR 205.2a, 205.3i, 105.1: how many different card types, basic land
    /// types or colors the objects of a set have among them. Read only by a
    /// characteristic-defining ability (`kir::statics`).
    Distinct {
        set: SetExpr,
        characteristic: DistinctCharacteristic,
    },
}

/// The characteristic an [`Amount::Distinct`] counts the values of.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum DistinctCharacteristic {
    CardType,
    BasicLandType,
    Color,
}

/// CR 608.2h: one player's own measure compared with a number read for the
/// resolving controller. A strict comparison is the inclusive one against
/// the number plus or minus one (CR 107.1: counts are integers).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlayerTest {
    pub measure: PlayerMeasure,
    pub cmp: Cmp,
    pub value: Box<Amount>,
}

/// A number each player has of their own.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "measure", rename_all = "snake_case", deny_unknown_fields)]
pub enum PlayerMeasure {
    /// CR 109.4: the permanents the player controls that match `filter`.
    Controls { filter: Pred },
    /// CR 402.1: the number of cards in the player's hand.
    HandSize,
}

impl PlayerTest {
    /// Whether `measure` `cmp` `value` holds.
    pub fn holds(&self, measure: &Quantity, value: &Quantity) -> bool {
        match self.cmp {
            Cmp::AtLeast => measure >= value,
            Cmp::AtMost => measure <= value,
            Cmp::Exactly => measure == value,
        }
    }
}

impl Amount {
    pub fn fixed(value: impl Into<Quantity>) -> Self {
        Self::Fixed {
            value: value.into(),
        }
    }
    pub fn as_fixed(&self) -> Option<&Quantity> {
        match self {
            Self::Fixed { value } => Some(value),
            _ => None,
        }
    }
    /// The fixed draw counts covered by the original single-draw review.
    pub(crate) fn is_reviewed_fixed_draw(&self) -> bool {
        self.as_fixed()
            .is_some_and(|value| *value == Quantity::from(1) || *value == Quantity::from(2))
    }
    /// CR 107.3: the value announced for X.
    pub fn announced_x() -> Self {
        Self::Var {
            of: Ref::AnnouncedX,
        }
    }
    /// CR 608.2h: a number the game state supplies when the verb reads it.
    pub fn is_resolution_count(&self) -> bool {
        match self {
            Self::Count { .. }
            | Self::CountChosenCreatureType { .. }
            | Self::Greatest { .. }
            | Self::Devotion { .. }
            | Self::CountersOn { .. }
            | Self::BlockersOf { .. }
            | Self::OpponentsAttacked {}
            | Self::CountPlayers { .. } => true,
            Self::Times { of, .. } => of.is_resolution_count(),
            _ => false,
        }
    }
    /// The count of a hand this number reads, which a draw changes.
    pub fn counts_hand(&self) -> bool {
        match self {
            Self::Count {
                set: SetExpr::Matching { zone, .. },
            } => matches!(zone, ZoneExpr::Hand { .. }),
            Self::Times { of, .. } => of.counts_hand(),
            Self::Sum { terms } => terms.iter().any(Self::counts_hand),
            Self::Difference {
                minuend,
                subtrahend,
            } => minuend.counts_hand() || subtrahend.counts_hand(),
            _ => false,
        }
    }
    pub fn is_announced_x(&self) -> bool {
        matches!(
            self,
            Self::Var {
                of: Ref::AnnouncedX
            }
        )
    }
}
