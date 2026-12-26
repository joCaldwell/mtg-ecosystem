//! Amounts: fixed, referenced and computed quantities (CR 107.1-107.3).
use super::*;

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "amount", rename_all = "snake_case", deny_unknown_fields)]
pub enum Amount {
    /// CR 400.7d, 607.2i: payments of this source's linked repeatable costs.
    CostPayments {
        options: Vec<CastOptionKey>,
    },
    /// CR 702.140d: how many mutating creature spells merged with this
    /// source, last known once it leaves.
    Mutations {},
    History {
        query: Box<HistoryQuery>,
    },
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
    /// relative player set as the cost locks or the verb reads it.
    CountPlayers {
        players: PlayerExpr,
    },
    /// A characteristic of one object, using last known information if it
    /// has left (CR 608.2h). The read keeps its sign; the consuming effect
    /// uses zero for a negative result unless it sets a power or toughness
    /// or compares (CR 107.1b).
    StatOf {
        object: Ref,
        stat: Stat,
    },
    /// CR 608.2h: the greatest value of `of` over the members of `over`,
    /// each bound in turn as `BoundVar { id: var }`; zero when `over` is
    /// empty. "The greatest power among creatures you control" reads a
    /// stat of each object; "the greatest number of cards a player
    /// discarded this way" counts per player.
    Greatest {
        var: u32,
        over: Domain,
        of: Box<Amount>,
    },
    /// CR 701.39a: the least value of `of` over the members of `over`,
    /// each bound in turn as `BoundVar { id: var }`; the twin of
    /// [`Self::Greatest`]. Zero when `over` is empty: a reader is sound only
    /// where nothing acts on that zero, as when a choice compares against the
    /// least over the same set it chooses from (an empty set offers nothing).
    Least {
        var: u32,
        over: Domain,
        of: Box<Amount>,
    },
    /// CR 608.2h: "N for each [filter]": `factor` times a resolution count.
    Times {
        factor: Quantity,
        of: Box<Amount>,
    },
    /// CR 701.38a-b: how many ballots of the vote bound as `var` named its
    /// word at index `word` ("for each sprout vote"); "gets more votes"
    /// compares two of these. Read only inside the vote's body.
    Votes {
        var: u32,
        word: u32,
    },
    /// CR 602.2, 608.2, 707.10: how often this very ability was activated or
    /// has resolved this turn, the use that asks included.
    AbilityUses {
        made: UseMade,
    },
    /// CR 608.2d: the share the resolution division bound as `var` gave
    /// the counter recipient being placed on (or moved to). Read only as
    /// a per-recipient counter amount inside that division's body.
    Share {
        var: u32,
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
    /// CR 700.8a-c: how many creatures are in `player`'s party: at most one
    /// each of Cleric, Rogue, Warrior and Wizard.
    Party {
        player: PlayerExpr,
    },
    /// CR 103.4: the life total one player began the game with.
    StartingLife {
        player: PlayerExpr,
    },
    /// CR 201.2a, 205.3m: the most objects of a set that all have one value
    /// of a characteristic in common; one without a value has none in common.
    MostAlike {
        set: SetExpr,
        sharing: SharedCharacteristic,
    },
    /// CR 903.4f, 702.124c: the number of colors in the color identity of
    /// `player`'s commanders, partners counted together. Undefined, and a
    /// cost that reads it unpayable, if that player has no commander.
    CommanderIdentityColors {
        player: PlayerExpr,
    },
    /// CR 122.1, 608.2h: how many counters of the picked kind are on the
    /// objects of a set together: a named or chosen one, or any of them. One
    /// object is read as it last was if it has left. Only
    /// AddExistingCounters reads each kind on its own.
    CountersOn {
        on: SetExpr,
        counter: CounterPick,
    },
    /// CR 122.1, 608.2h: how many counters of the named kind (or of all
    /// kinds) one player has.
    PlayerCounters {
        player: PlayerExpr,
        counter: Option<PlayerCounterKind>,
    },
    /// CR 702.179f: the number of a player's mark, or of none.
    PlayerMark {
        player: PlayerExpr,
        name: MarkName,
    },
    /// CR 509.1g, 702.23a: the number of creatures blocking `object` as the
    /// verb is performed, less `beyond`, never below zero.
    BlockersOf {
        object: Ref,
        beyond: u32,
    },
    /// CR 107.1, 208.2a: the sum of two or more numbers.
    Sum {
        terms: Vec<Amount>,
    },
    /// CR 107.1: the greatest of two or more numbers ("A or B, whichever is
    /// greater").
    GreaterOf {
        terms: Vec<Amount>,
    },
    /// CR 107.1b: `minuend` minus `subtrahend`. The difference stays signed
    /// until the verb that reads it applies its own quantity rule.
    Difference {
        minuend: Box<Amount>,
        subtrahend: Box<Amount>,
    },
    /// CR 107.1a: a half or a third of a number (`divisor` 2 or 3), rounded
    /// down or up as printed.
    Fraction {
        of: Box<Amount>,
        divisor: u8,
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
    /// CR 105.1, 107.1b, 205.2a, 205.3i, 613.4: how many different values
    /// of a characteristic the objects of a set have among them. The static
    /// and condition sites admit the characteristics their readers can see.
    Distinct {
        set: SetExpr,
        characteristic: DistinctCharacteristic,
    },
}

/// Which end of a set's values an [`Amount::Greatest`] or [`Amount::Least`]
/// reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Extremum {
    Greatest,
    Least,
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
    Power,
    /// CR 201.2b: the most of them no two of which share a name.
    Name,
    ManaValue,
    /// CR 122.1: the kinds of counters on them.
    CounterKind,
    CreatureType,
}

/// A number fixed by how often the costs `options` were paid.
#[derive(Clone, Copy, Debug)]
pub struct PerPayment<'a> {
    /// The number with no payment.
    pub base: u32,
    /// What each payment adds.
    pub each: u32,
    pub options: &'a [CastOptionKey],
}

/// CR 607.2i, 702.33c-d: `options` name costs of a card with these cast
/// options that can be paid more than once between them.
pub(crate) fn counts_repeatable(own: &[CastOption], options: &[CastOptionKey]) -> bool {
    let own = |key: &CastOptionKey| key.of(own);
    options.iter().all(|key| own(key).is_some())
        && (options.len() > 1 || options.iter().filter_map(own).any(CastOption::repeats))
}

impl Amount {
    /// CR 205.2a, 404.2: the card types among the cards in all graveyards,
    /// or in the graveyard of the ability's controller. Both are public.
    pub fn counts_graveyard_types(&self) -> bool {
        matches!(self, Self::Distinct {
            characteristic: DistinctCharacteristic::CardType,
            set: SetExpr::Matching { zone, filter },
        } if filter.0.is_empty()
            && match zone {
                ZoneExpr::Graveyards => true,
                ZoneExpr::Graveyard { of } => of.is_you(),
                _ => false,
            })
    }

    /// The numbers this one is worked out from; none for a leaf.
    pub fn parts(&self) -> impl Iterator<Item = &Amount> {
        let (list, one, other): (&[Amount], _, _) = match self {
            Self::Sum { terms } | Self::GreaterOf { terms } => (terms, None, None),
            Self::Times { of, .. }
            | Self::Fraction { of, .. }
            | Self::Greatest { of, .. }
            | Self::Least { of, .. } => (&[], Some(&**of), None),
            Self::Difference {
                minuend,
                subtrahend,
            } => (&[], Some(&**minuend), Some(&**subtrahend)),
            _ => (&[], None, None),
        };
        list.iter().chain(one).chain(other)
    }

    /// CR 107.1c: "any number of" what `from` is: all there are. Of a hidden
    /// zone it counts every card, which is public (CR 402.3).
    pub fn counts_all_of(&self, from: &SetExpr) -> bool {
        let Self::Count { set } = self else {
            return false;
        };
        set == from
            || matches!((set, from), (
                SetExpr::Matching { zone, filter },
                SetExpr::Matching { zone: of, .. },
            ) if zone == of && zone.hidden() && filter.is_empty())
    }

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
    /// CR 608.2h: the greatest `stat` among the objects of `set`.
    pub fn greatest_stat_of(var: u32, set: SetExpr, stat: Stat) -> Self {
        Self::extremum_stat_of(Extremum::Greatest, var, set, stat)
    }

    /// CR 608.2h: the greatest or least `stat` among the objects of `set`.
    pub fn extremum_stat_of(end: Extremum, var: u32, set: SetExpr, stat: Stat) -> Self {
        let over = Domain::Objects { set };
        let of = Box::new(Self::StatOf {
            object: Ref::BoundVar { id: var },
            stat,
        });
        match end {
            Extremum::Greatest => Self::Greatest { var, over, of },
            Extremum::Least => Self::Least { var, over, of },
        }
    }

    /// The set and stat of a [`Self::Greatest`] that reads one stat of each
    /// object of a set.
    pub fn greatest_stat(&self) -> Option<(&SetExpr, Stat)> {
        match self.extremum_stat() {
            Some((Extremum::Greatest, set, stat)) => Some((set, stat)),
            _ => None,
        }
    }

    /// Which extreme, the set and the stat of a [`Self::Greatest`] or
    /// [`Self::Least`] that reads one stat of each object of a set.
    pub fn extremum_stat(&self) -> Option<(Extremum, &SetExpr, Stat)> {
        let (extremum, var, set, of) = match self {
            Self::Greatest {
                var,
                over: Domain::Objects { set },
                of,
            } => (Extremum::Greatest, var, set, of),
            Self::Least {
                var,
                over: Domain::Objects { set },
                of,
            } => (Extremum::Least, var, set, of),
            _ => return None,
        };
        match &**of {
            Self::StatOf {
                object: Ref::BoundVar { id },
                stat,
            } if id == var => Some((extremum, set, *stat)),
            _ => None,
        }
    }

    /// CR 107.3: the value announced for X.
    pub fn announced_x() -> Self {
        Self::Var {
            of: Ref::AnnouncedX,
        }
    }
    /// CR 601.2b-c, 702.33c: a number fixed by how often one cost was paid
    /// ("one, plus one for each time this spell was kicked"). `None` for any
    /// other number.
    pub fn per_payment(&self) -> Option<PerPayment<'_>> {
        let (base, each, options) = self.linear_payments()?;
        Some(PerPayment {
            base,
            each,
            options: options?,
        })
    }

    fn linear_payments(&self) -> Option<(u32, u32, Option<&[CastOptionKey]>)> {
        match self {
            Self::Fixed { value } => Some((value.to_u32()?, 0, None)),
            Self::CostPayments { options } => Some((0, 1, Some(options))),
            Self::Times { factor, of } => {
                let factor = factor.to_u32()?;
                let (base, each, options) = of.linear_payments()?;
                Some((
                    base.checked_mul(factor)?,
                    each.checked_mul(factor)?,
                    options,
                ))
            }
            Self::Sum { terms } => terms.iter().try_fold((0u32, 0u32, None), |sum, term| {
                let (base, each, options) = term.linear_payments()?;
                let one = sum.2.is_none() || options.is_none() || sum.2 == options;
                one.then_some((
                    sum.0.checked_add(base)?,
                    sum.1.checked_add(each)?,
                    sum.2.or(options),
                ))
            }),
            _ => None,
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
    /// Whether this number reads `object`'s stat, through sums and
    /// differences.
    pub fn reads_stat_of(&self, object: &Ref) -> bool {
        match self {
            Self::StatOf { object: of, .. } => of == object,
            Self::Sum { terms } => terms.iter().any(|term| term.reads_stat_of(object)),
            Self::Difference {
                minuend,
                subtrahend,
            } => minuend.reads_stat_of(object) || subtrahend.reads_stat_of(object),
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
    /// The negative of `of` ("-X/-0", "-1/-1 for each ...").
    pub fn negated(of: Self) -> Self {
        Self::Times {
            factor: Quantity::from(-1),
            of: Box::new(of),
        }
    }
    /// CR 122.1: how many `kind` counters `object` has.
    pub fn counters_on(object: Ref, kind: CounterKind) -> Self {
        Self::CountersOn {
            on: SetExpr::One { object },
            counter: CounterPick::Named(kind),
        }
    }
    /// CR 122.8, 701.10e: as many of each kind as `object` has.
    pub fn each_kind_on(object: Ref) -> Self {
        Self::CountersOn {
            on: SetExpr::One { object },
            counter: CounterPick::Each,
        }
    }
    /// CR 122.8, 701.10e: the object whose own number of each kind is the
    /// amount inside AddExistingCounters.
    pub fn kinds_held_by(&self) -> Option<&Ref> {
        match self {
            Self::CountersOn {
                on: SetExpr::One { object },
                counter: CounterPick::Each,
            } => Some(object),
            _ => None,
        }
    }
    /// CR 122.8: [`Self::kinds_held_by`] another object than the recipient.
    pub fn kinds_given_by(&self) -> Option<&Ref> {
        self.kinds_held_by().filter(|held| **held != Ref::Recipient)
    }
    /// "Its power" in "toughness greater than its power": the described
    /// thing's own power or toughness, and what is added to it.
    pub fn described_stat(&self) -> Option<(Stat, Quantity)> {
        match self {
            Self::StatOf {
                object: Ref::Described,
                stat: stat @ (Stat::Power | Stat::Toughness),
            } => Some((*stat, Quantity::zero())),
            Self::Sum { terms } => match terms.as_slice() {
                [of, more] => Some((of.described_stat()?.0, more.as_fixed()?.clone())),
                _ => None,
            },
            Self::Difference {
                minuend,
                subtrahend,
            } => {
                let mut less = Quantity::zero();
                less.subtract(subtrahend.as_fixed()?);
                Some((minuend.described_stat()?.0, less))
            }
            _ => None,
        }
    }
    /// CR 601.2d: the target group whose picks each read their announced share.
    pub fn divided_share(&self) -> Option<u32> {
        match self {
            Self::Var {
                of: Ref::DividedShare { slot },
            } => Some(*slot),
            _ => None,
        }
    }
    /// An amount read once for each placement recipient: the number of these
    /// counters already on it (CR 701.10e), another number of its own, or its
    /// divided share (CR 601.2d, 608.2d).
    pub fn reads_per_recipient(&self) -> bool {
        matches!(self, Self::Share { .. })
            || self.divided_share().is_some()
            || self.reads_recipient()
    }
    /// CR 608.2f, h: a number read once for each thing an instruction acts
    /// on, before the first of them changes ("equal to that creature's
    /// toughness").
    pub fn reads_recipient(&self) -> bool {
        self.as_fixed().is_none() && crate::kir::check::reads_recipient(self)
    }
    /// CR 107.1b: `value` as a change adds it. A count below 0 is 0, whether
    /// the change adds it or takes it away.
    pub fn as_change(&self, value: Quantity) -> Quantity {
        match self {
            Self::Fixed { .. } => value,
            Self::Times { factor, .. } if factor.is_negative() => value.min(Quantity::zero()),
            _ => value.max(Quantity::zero()),
        }
    }
    /// CR 107.1b: scale a fixed signed change by a nonnegative count.
    pub fn scaled_change(&self, by: &Quantity) -> Self {
        if *by == Quantity::zero() {
            return Self::fixed(0);
        }
        let factor = if by.is_negative() {
            let mut abs = Quantity::zero();
            abs.subtract(by);
            abs
        } else {
            by.clone()
        };
        let magnitude = if factor == Quantity::from(1) {
            self.clone()
        } else {
            Self::Times {
                factor,
                of: Box::new(self.clone()),
            }
        };
        if by.is_negative() {
            Self::negated(magnitude)
        } else {
            magnitude
        }
    }
    /// The magnitude of a signed delta and whether it is negated.
    pub fn sign_split(&self) -> (bool, &Self) {
        match self {
            Self::Times { factor, of } if *factor == Quantity::from(-1) => (true, of),
            _ => (false, self),
        }
    }
}

/// CR 602.2, 608.2: what counts as one use of an ability. A copy resolves
/// but wasn't activated (CR 707.10).
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum UseMade {
    Activated,
    Resolved,
}
