//! CR 118.3, 601.2f-h, 602.2b, 605.3: what the actions of a cost say, as it
//! is written and once its numbers are locked.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::{Act, Cost, CostCardZone, CostN, CostTerm, CostX, ManaPrice, On, Part, Things};
use crate::kir::{
    Acting, Amount, Ask, Atom, CounterKind, CounterPick, FoundOn, Held, KirError, Knows, Math,
    OfPlayer, PlayerCounterKind, Pred, Ref, Stat, numbered,
};
use crate::{ColorHybridSymbol, FunctioningZone, HybridPayment, ManaCost, Quantity, SpendOnly};
use crate::{Compared, Together, x_part};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::ops::{Deref, DerefMut};

/// The actions of one cost, in printed order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct Terms<A = Amount>(pub Vec<CostTerm<A>>);

/// CR 601.2f: a term being paid.
pub type LockedTerm = CostTerm<Quantity>;

/// CR 601.2f, 608.2h: a cost with its numbers read.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LockedCost {
    /// Without the hybrid symbols still to be announced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mana: Option<ManaCost>,
    #[serde(default, skip_serializing_if = "Terms::none")]
    pub terms: Terms<Quantity>,
}

impl<A> Default for Terms<A> {
    fn default() -> Self {
        Self(vec![])
    }
}

impl<A> Deref for Terms<A> {
    type Target = Vec<CostTerm<A>>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<'a, A> IntoIterator for &'a Terms<A> {
    type Item = &'a CostTerm<A>;
    type IntoIter = std::slice::Iter<'a, CostTerm<A>>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

impl<A> DerefMut for Terms<A> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl<A> From<Vec<CostTerm<A>>> for Terms<A> {
    fn from(terms: Vec<CostTerm<A>>) -> Self {
        Self(terms)
    }
}

impl<A> FromIterator<CostTerm<A>> for Terms<A> {
    fn from_iter<T: IntoIterator<Item = CostTerm<A>>>(terms: T) -> Self {
        Self(terms.into_iter().collect())
    }
}

/// What a cost's filter says of its source, that it is it or another, and of
/// anything else.
pub fn split_source(filter: &Pred) -> (Option<bool>, Pred) {
    let source = |atom: &Atom| match atom {
        Atom::Is {
            object: Ref::Source,
        } => Some(true),
        Atom::IsNot {
            object: Ref::Source,
        } => Some(false),
        _ => None,
    };
    let rest = (filter.0.iter()).filter(|atom| source(atom).is_none());
    (
        filter.0.iter().find_map(source),
        Pred(rest.cloned().collect()),
    )
}

/// CR 119.4: a number a cost asks for, printed or computed.
pub trait CostNumber: Clone + PartialEq {
    /// The number, when no game state decides it.
    fn known(&self) -> Option<&Quantity>;
    /// Whether an activation may ask for this much life.
    fn admitted(&self) -> bool;
}

impl CostNumber for Quantity {
    fn known(&self) -> Option<&Quantity> {
        Some(self)
    }
    fn admitted(&self) -> bool {
        self.is_positive()
    }
}

impl CostNumber for Amount {
    fn known(&self) -> Option<&Quantity> {
        self.as_fixed()
    }
    fn admitted(&self) -> bool {
        match self {
            Amount::Fixed { value } => value.is_positive(),
            amount => life_price(amount).is_ok(),
        }
    }
}

/// CR 119.4, 601.2f, 602.2b: the life an activation's cost can ask for, fixed
/// as its total locks.
struct LifePrice;

fn refused(what: &str) -> Result<(), KirError> {
    Err(KirError::Unaudited(what.into()))
}

impl Knows for LifePrice {
    fn here(&self) -> FoundOn {
        FoundOn::PERMANENT
    }
    fn measures(&self, ask: Ask<'_>) -> Result<(), KirError> {
        match ask {
            // CR 119.1, 903.4f: your life, or your commanders' colors.
            Ask::Player {
                who,
                fact: OfPlayer::Life | OfPlayer::CommanderColors,
            } => match who.is_you() {
                true => Ok(()),
                false => refused("other_player"),
            },
            Ask::Held(Held::Number(_)) => refused("x"),
            _ => refused("amount"),
        }
    }
    /// CR 107.1a.
    fn works_out(&self, math: Math<'_>) -> Result<(), KirError> {
        match math {
            Math::Fraction => Ok(()),
            Math::Sum(_) => refused("sum"),
            Math::Times(_) | Math::GreaterOf(_) | Math::Difference | Math::Among(_) => {
                refused("amount")
            }
        }
    }
}

pub fn life_price(amount: &Amount) -> Result<(), String> {
    numbered(&LifePrice, amount).map_err(|refused| match refused {
        KirError::Unaudited(what) => what,
        other => other.to_string(),
    })
}

impl<A> CostN<A> {
    pub fn map<B>(&self, read: impl FnOnce(&A) -> B) -> CostN<B> {
        match self {
            Self::Is(amount) => CostN::Is(read(amount)),
            Self::X => CostN::X,
            Self::Any => CostN::Any,
            Self::UpTo(most) => CostN::UpTo(*most),
            Self::All => CostN::All,
        }
    }
}

impl<A: CostNumber> CostN<A> {
    /// The number printed or locked.
    pub fn fixed(&self) -> Option<&Quantity> {
        match self {
            Self::Is(amount) => amount.known(),
            Self::X | Self::Any | Self::UpTo(_) | Self::All => None,
        }
    }

    /// CR 107.1c: the least a number picked as the cost is announced can be.
    pub fn least(&self) -> Quantity {
        match self {
            Self::Any => Quantity::from(1),
            _ => self.fixed().cloned().unwrap_or_else(Quantity::zero),
        }
    }
}

impl<A: CostNumber> std::fmt::Display for CostN<A> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match (self, self.fixed()) {
            (_, Some(n)) => n.fmt(f),
            (Self::X, _) => f.write_str("X"),
            (Self::Any, _) => f.write_str("one or more"),
            (Self::UpTo(most), _) => write!(f, "up to {most}"),
            (Self::All, _) => f.write_str("all"),
            (Self::Is(_), None) => f.write_str("some"),
        }
    }
}

impl CostN {
    pub fn of(n: impl Into<Quantity>) -> Self {
        Self::Is(Amount::fixed(n))
    }

    /// The number read as it is asked for.
    pub fn amount(&self) -> Option<&Amount> {
        match self {
            Self::Is(amount) => Some(amount),
            Self::X | Self::Any | Self::UpTo(_) | Self::All => None,
        }
    }
}

impl<A> CostTerm<A> {
    /// CR 107.3a, 606.4: "[-X]", "Pay X {E}" or "Remove X charge counters".
    pub fn announces_counter_x(&self) -> bool {
        matches!(
            self,
            Self::Loyalty { n: CostN::X, .. }
                | Self::Player { n: CostN::X, .. }
                | Self::Counters {
                    put: false,
                    on: On::The(_) | On::Among(_),
                    n: CostN::X,
                    ..
                }
        )
    }

    pub fn things(&self) -> Option<&Things> {
        match self {
            Self::Things(things) => Some(things),
            _ => None,
        }
    }

    pub fn life(&self) -> Option<&CostN<A>> {
        match self {
            Self::Life(n) => Some(n),
            _ => None,
        }
    }

    /// CR 601.2h: the filter of a counter cost whose permanents are chosen.
    pub fn counters_on_chosen(&self) -> Option<&Pred> {
        match self {
            Self::Counters {
                on: On::One(filter) | On::Among(filter),
                ..
            } => Some(filter),
            _ => None,
        }
    }

    /// Counters that come off chosen permanents.
    pub fn takes_counters(&self) -> bool {
        matches!(self, Self::Counters { put: false, .. }) && self.counters_on_chosen().is_some()
    }

    /// Counters that only the source can give: nobody is asked for it.
    pub fn counters_on_source(&self) -> bool {
        (self.counters_on_chosen()).is_some_and(|filter| split_source(filter).0 == Some(true))
    }

    /// Counters put on a permanent the payer chooses.
    pub fn places_on_one(&self) -> bool {
        matches!(self, Self::Counters { put: true, .. }) && self.counters_on_chosen().is_some()
    }

    /// How much of it the cost asks for, of what isn't a thing.
    pub fn number(&self) -> Option<&CostN<A>> {
        match self {
            Self::Life(n)
            | Self::Player { n, .. }
            | Self::Loyalty { n, .. }
            | Self::Counters { n, .. }
            | Self::Top { n, .. } => Some(n),
            Self::Tap | Self::The { .. } | Self::Things(_) | Self::RevealChoice { .. } => None,
        }
    }

    /// The same term with its number read by `read`.
    pub fn map<B>(&self, read: impl FnOnce(&A) -> B) -> CostTerm<B> {
        self.numbered(|n| n.map(read))
    }

    /// The same term asking for the number `read` makes of its own.
    pub fn numbered<B>(&self, read: impl FnOnce(&CostN<A>) -> CostN<B>) -> CostTerm<B> {
        match self {
            Self::Tap => CostTerm::Tap,
            Self::Life(n) => CostTerm::Life(read(n)),
            Self::Player { kind, n } => CostTerm::Player {
                kind: *kind,
                n: read(n),
            },
            Self::Loyalty { up, n } => CostTerm::Loyalty {
                up: *up,
                n: read(n),
            },
            Self::Counters { put, on, kind, n } => CostTerm::Counters {
                put: *put,
                on: on.clone(),
                kind: kind.clone(),
                n: read(n),
            },
            Self::The { act, what } => CostTerm::The {
                act: *act,
                what: *what,
            },
            Self::Things(things) => CostTerm::Things(things.clone()),
            Self::Top { exile, n } => CostTerm::Top {
                exile: *exile,
                n: read(n),
            },
            Self::RevealChoice { link } => CostTerm::RevealChoice { link: *link },
        }
    }
}

impl CostTerm {
    /// CR 601.2f, 107.3a: the term with its X locked to the announced value.
    /// `None` when that asks for nothing. Before the announcement a life X
    /// counts as 0, its least value; an unannounced X of things is an error.
    pub fn locked(&self, x: Option<&Quantity>) -> Result<Option<LockedTerm>, String> {
        if let Some(CostN::Is(amount)) = self.number()
            && amount.as_fixed().is_none()
        {
            return Err("computed cost not locked".into());
        }
        let term = self.map(|amount| amount.as_fixed().cloned().unwrap_or_default());
        Ok(match term {
            CostTerm::Life(CostN::X) => {
                Some(CostTerm::Life(CostN::Is(x.cloned().unwrap_or_default())))
            }
            CostTerm::Loyalty { up, n: CostN::X } => Some(CostTerm::Loyalty {
                up,
                n: CostN::Is(x.cloned().unwrap_or_default()),
            }),
            CostTerm::Player { kind, n: CostN::X } => {
                x.filter(|x| x.is_positive()).map(|x| CostTerm::Player {
                    kind,
                    n: CostN::Is(x.clone()),
                })
            }
            // CR 118.5: none are taken at X = 0.
            CostTerm::Counters {
                put,
                on: on @ On::Among(_),
                kind,
                n: CostN::X,
            } => x.filter(|x| x.is_positive()).map(|x| CostTerm::Counters {
                put,
                on,
                kind,
                n: CostN::Is(x.clone()),
            }),
            CostTerm::Things(things) => things.locked(x)?.map(CostTerm::Things),
            term => Some(term),
        })
    }

    /// CR 107.3a: the payer announces this term's X.
    pub fn announces_x(&self) -> bool {
        matches!(self.life(), Some(CostN::X))
            || self.announces_counter_x()
            || self.things().is_some_and(Things::announces_x)
    }
}

impl LockedTerm {
    /// CR 601.2f, 601.2h: one term paying this one `times` over; none when
    /// it cannot be paid that often at once.
    pub fn times(&self, times: u32) -> Option<Self> {
        let mut term = self.clone();
        match &mut term {
            _ if times == 1 => {}
            Self::Life(CostN::Is(amount)) => amount.multiply(&Quantity::from(i64::from(times))),
            Self::Things(things) => {
                let n = things.count()?.checked_mul(times)?;
                things.n = CostN::of(i64::from(n));
            }
            _ => return None,
        }
        Some(term)
    }

    /// The term as a card states it.
    pub fn written(&self) -> CostTerm {
        self.map(|n| Amount::fixed(n.clone()))
    }
}

/// CR 109.1: "another".
const NOT_SOURCE: Atom = Atom::IsNot {
    object: Ref::Source,
};

impl Part {
    pub fn excludes_source(&self) -> bool {
        self.filter.0.contains(&NOT_SOURCE)
    }

    /// What it says besides "another".
    pub fn kind(&self) -> Pred {
        split_source(&self.filter).1
    }
}

impl Things {
    /// `count` things that fit `filter`, from where `act` finds them; an
    /// exile says its own zone ([`Self::from`]).
    pub fn new(act: Act, filter: Pred, count: u32) -> Self {
        Self {
            act,
            n: CostN::of(i64::from(count)),
            random: false,
            any_of: vec![Part {
                filter,
                zone: match act {
                    Act::Discard | Act::Reveal => CostCardZone::Hand,
                    _ => CostCardZone::Battlefield,
                },
            }],
            together: None,
        }
    }

    /// CR 702.122a: "Tap any number of other untapped creatures you control
    /// with total power N or greater".
    pub fn crewed_by(power: u32) -> Self {
        Self::teamwork(power).other_than_source()
    }

    /// CR 702.194a: "tap any number of creatures you control with total power
    /// N or more".
    pub fn teamwork(power: u32) -> Self {
        Self::new(Act::Tap, Pred::creatures(), 1).reaching(Stat::Power, power)
    }

    /// CR 701.59a: "exile any number of cards from your graveyard with total
    /// mana value N or greater".
    pub fn evidence(mana_value: u32) -> Self {
        Self::new(Act::Exile, Pred::default(), 1)
            .from(CostCardZone::Graveyard)
            .reaching(Stat::ManaValue, mana_value)
    }

    pub fn reaching(self, stat: Stat, least: u32) -> Self {
        Self {
            n: CostN::Any,
            together: Some(Together::TotalAtLeast {
                stat,
                amount: Amount::fixed(i64::from(least)),
            }),
            ..self
        }
    }

    /// CR 701.4a: `count` of a quality, as a hand card and as a permanent.
    pub fn beheld(card: Pred, permanent: Pred, count: u32) -> Self {
        let mut things = Self::new(Act::Behold, permanent, count);
        things.any_of.push(Part {
            filter: card,
            zone: CostCardZone::Hand,
        });
        things
    }

    pub fn from(mut self, zone: CostCardZone) -> Self {
        self.any_of.iter_mut().for_each(|part| part.zone = zone);
        self
    }

    /// CR 109.1: other than the source.
    pub fn other_than_source(mut self) -> Self {
        for part in self
            .any_of
            .iter_mut()
            .filter(|part| !part.excludes_source())
        {
            part.filter.0.push(NOT_SOURCE);
        }
        self
    }

    /// CR 303.4, 301.5: the one object its words name, so that nobody
    /// chooses it: what its source is attached to.
    pub fn named(object: Ref, act: Act) -> Self {
        Self::new(act, Pred(vec![Atom::Is { object }]), 1)
    }

    pub fn names_one(&self) -> bool {
        self.single()
            && (self.filter())
                .is_some_and(|filter| matches!(filter.0.as_slice(), [Atom::Is { .. }]))
    }

    pub fn number(self, n: CostN) -> Self {
        Self { n, ..self }
    }

    /// CR 601.2f, 107.3a: with its X locked to the announced value; none
    /// when X is 0 (no action). An unannounced X is an error.
    pub fn locked(self, x: Option<&Quantity>) -> Result<Option<Self>, String> {
        if !self.announces_x() {
            return Ok(Some(self));
        }
        let x = x.ok_or("chosen-object X not announced")?;
        x.to_u32().ok_or("chosen-object X out of range")?;
        Ok((!x.is_zero()).then(|| self.number(CostN::of(x.clone()))))
    }

    /// CR 107.3a: the count is the X announced with the cost.
    pub fn announces_x(&self) -> bool {
        matches!(self.n, CostN::X)
    }

    /// CR 601.2h: it takes every object that matches, asking nobody.
    pub fn takes_all(&self) -> bool {
        matches!(self.n, CostN::All)
    }

    /// CR 601.2h: later reservations express counts only. A weighted cost
    /// must precede other choices that can consume its pool.
    pub(crate) fn totals_first<'a>(costs: impl Iterator<Item = &'a Self>) -> bool {
        let mut graveyard = false;
        let mut tapping = false;
        for cost in costs {
            if let Some((stat, _)) = cost.total()
                && (stat == Stat::ManaValue && graveyard || stat == Stat::Power && tapping)
            {
                return false;
            }
            graveyard |= cost.any_of.iter().any(|part| {
                matches!(
                    part.zone,
                    CostCardZone::Graveyard
                        | CostCardZone::AnyGraveyard
                        | CostCardZone::BattlefieldOrGraveyard
                )
            });
            tapping |= cost.act == Act::Tap;
        }
        true
    }

    /// CR 701.59a, 702.122a: "any number with total [stat] N or greater".
    pub fn total(&self) -> Option<(Stat, u32)> {
        match &self.together {
            Some(Together::TotalAtLeast { stat, amount }) => {
                Some((*stat, amount.as_fixed().and_then(Quantity::to_u32)?))
            }
            _ => None,
        }
    }

    /// "That share a color", "with different names": how its members compare.
    pub fn compared(&self) -> Option<&Together> {
        (self.together.as_ref()).filter(|together| {
            matches!(
                together,
                Together::Same { with: None, .. } | Together::Different { .. }
            )
        })
    }

    /// CR 107.1c: how many objects there are is picked as the cost is
    /// announced, with nothing else to tell.
    pub fn picked_count(&self) -> bool {
        matches!(self.n, CostN::Any | CostN::UpTo(_)) && self.together.is_none()
    }

    /// Some candidates are hidden hand cards (CR 402.3).
    pub fn takes_hand_cards(&self) -> bool {
        self.any_of
            .iter()
            .any(|part| part.zone == CostCardZone::Hand)
    }

    /// Each is a permanent.
    pub fn takes_permanents(&self) -> bool {
        self.only_from(CostCardZone::Battlefield)
    }

    /// Whether it takes them from this zone alone.
    pub fn only_from(&self, zone: CostCardZone) -> bool {
        self.any_of.iter().all(|part| part.zone == zone)
    }

    /// CR 109.1: it can't take the source.
    pub fn excludes_source(&self) -> bool {
        self.any_of.iter().all(Part::excludes_source)
    }

    /// CR 118.10: whether a chosen one leaves the zone its source is in.
    pub(crate) fn empties(&self, zone: FunctioningZone) -> bool {
        use CostCardZone::{AnyGraveyard, Battlefield, BattlefieldOrGraveyard, Graveyard, Hand};
        self.act.gives_up()
            && !self.takes_all()
            && self.any_of.iter().any(|part| match zone {
                FunctioningZone::Battlefield => {
                    matches!(part.zone, Battlefield | BattlefieldOrGraveyard)
                }
                FunctioningZone::Graveyard => {
                    matches!(part.zone, Graveyard | AnyGraveyard | BattlefieldOrGraveyard)
                }
                FunctioningZone::Hand => part.zone == Hand,
                _ => false,
            })
    }

    /// No part says anything about the things.
    pub fn any_kind(&self) -> bool {
        self.any_of.iter().any(|part| part.kind().is_empty())
    }

    /// The one filter of a cost that names one kind of thing.
    pub fn filter(&self) -> Option<&Pred> {
        match self.any_of.as_slice() {
            [part] => Some(&part.filter),
            _ => None,
        }
    }

    pub fn filters(&self) -> impl Iterator<Item = &Pred> {
        self.any_of.iter().map(|part| &part.filter)
    }

    /// CR 601.2h: whether `act` beside this cost could change which objects
    /// there are to take, so that their order decides them.
    pub(crate) fn all_disturbed_by(&self, act: Act) -> bool {
        self.takes_all()
            && match act {
                Act::Return => true,
                Act::Sacrifice | Act::Exile => self.act == Act::Sacrifice,
                Act::Discard => self.act == Act::Discard,
                Act::Behold | Act::Exert | Act::Reveal | Act::Tap | Act::Unattach | Act::Untap => {
                    false
                }
            }
    }

    /// The printed or locked count; none for an unlocked one.
    pub fn count(&self) -> Option<u32> {
        self.n.fixed()?.to_u32()
    }

    /// CR 118.8, 702.122a. A variable cohort never names one paid object.
    pub fn single(&self) -> bool {
        self.together.is_none() && self.count() == Some(1)
    }

    /// CR 601.2h: the count a payment completes; an X not yet locked is an
    /// error.
    pub fn locked_count(&self) -> Result<u32, String> {
        (self.count()).ok_or_else(|| "chosen-object X not locked".into())
    }

    /// CR 107.3a: the count, one not announced yet at its least legal value.
    /// "All" of nothing is still paid.
    pub fn least_count(&self) -> usize {
        self.n.least().to_u32().unwrap_or(0) as usize
    }

    /// CR 118.3, 601.2h: its act can take such things from where they are,
    /// and the payment can tell that they are what is described.
    fn takes(&self) -> bool {
        self.takes_each()
            && match (&self.together, self.any_of.as_slice()) {
                (None, _) => true,
                (Some(_), [part]) if matches!(self.n, CostN::Any) => {
                    match (self.act, self.total()) {
                        (Act::Tap, Some((Stat::Power, 1..))) => part.kind() == Pred::creatures(),
                        (Act::Sacrifice, Some((Stat::Power, 1..))) => true,
                        (Act::Exile, Some((Stat::ManaValue, 1..))) => {
                            part.zone == CostCardZone::Graveyard && part.filter.is_empty()
                        }
                        _ => false,
                    }
                }
                _ => false,
            }
    }

    /// [`Self::takes`], whatever they must be together.
    fn takes_each(&self) -> bool {
        use CostCardZone::{Battlefield, Hand};
        let reaches = |zone| match self.act {
            Act::Discard | Act::Reveal => zone == Hand,
            Act::Return | Act::Sacrifice | Act::Tap | Act::Untap => zone == Battlefield,
            Act::Exile => self.only_from(zone),
            Act::Behold => matches!(zone, Battlefield | Hand),
            Act::Exert | Act::Unattach => false,
        };
        !self.any_of.is_empty()
            && (!self.random || self.act == Act::Discard)
            && self.any_of.iter().all(|part| {
                reaches(part.zone)
                    && Acting::Payment {
                        battlefield: part.zone == Battlefield,
                    }
                    .reads(&part.filter)
            })
    }

    /// CR 118.3: "two cards that share a color": a stated number whose
    /// members are compared with each other.
    pub(crate) fn valid_compared(&self) -> bool {
        self.takes_each()
            && !self.random
            && matches!(self.count(), Some(2..))
            && match self.compared() {
                Some(Together::Same { by, .. } | Together::Different { by }) => {
                    *by != Compared::LandType
                }
                _ => false,
            }
    }

    /// A stated number of them, or as many as reach a total.
    pub(crate) fn valid(&self) -> bool {
        self.takes() && (self.together.is_some() || matches!(self.count(), Some(1..)))
    }

    /// One whose number may be announced or picked too.
    pub(crate) fn valid_counting_x(&self) -> bool {
        self.valid() || self.takes() && matches!(self.n, CostN::X | CostN::Any | CostN::UpTo(_))
    }

    /// CR 601.2h: a cost taking every matching card or permanent.
    pub(crate) fn valid_taking_all(&self) -> bool {
        self.takes_all()
            && matches!(self.act, Act::Discard | Act::Exile | Act::Sacrifice)
            && !self.random
            && !self.excludes_source()
            && self.together.is_none()
            && self.takes()
    }
}

impl<A> Terms<A> {
    pub fn none(&self) -> bool {
        self.0.is_empty()
    }

    pub fn taps_source(&self) -> bool {
        self.iter().any(|term| matches!(term, CostTerm::Tap))
    }

    /// CR 605.1a: a card leaves a library.
    pub fn mills(&self) -> bool {
        self.iter().any(|term| matches!(term, CostTerm::Top { .. }))
    }

    /// The source is what this act takes.
    pub fn source_act(&self, act: Act) -> bool {
        self.source_acts().any(|own| own == act)
    }

    pub(super) fn source_acts(&self) -> impl Iterator<Item = Act> {
        self.iter().filter_map(|term| match term {
            CostTerm::The {
                act,
                what: Ref::Source,
            } => Some(*act),
            _ => None,
        })
    }

    /// CR 601.2h: paying it moves the source to another zone.
    pub fn moves_source(&self) -> bool {
        self.source_acts().any(Act::gives_up)
    }

    /// CR 118.10, 601.2h: its source is in `zone` and pays with itself once,
    /// so nothing chosen beside it that leaves that zone is the source.
    pub fn apart_from_source(mut self, zone: FunctioningZone) -> Self {
        if self.moves_source() {
            for term in self.0.iter_mut() {
                if let CostTerm::Things(things) = term
                    && things.empties(zone)
                {
                    *things = things.clone().other_than_source();
                }
            }
        }
        self
    }

    /// The secret choosing abilities whose answers paying this shows.
    pub fn revealed_choices(&self) -> impl Iterator<Item = u32> {
        self.iter().filter_map(|term| match term {
            CostTerm::RevealChoice { link } => Some(*link),
            _ => None,
        })
    }

    pub fn things(&self) -> Option<&Things> {
        self.all_things().next()
    }

    pub fn all_things(&self) -> impl Iterator<Item = &Things> {
        self.iter().filter_map(CostTerm::things)
    }

    /// CR 107.3a, 602.2b: a term that counts chosen things or counters asks
    /// for the announced X.
    pub fn announces_x(&self) -> bool {
        (self.iter()).any(|term| {
            term.announces_counter_x() || term.things().is_some_and(Things::announces_x)
        })
    }

    /// CR 606.1: the cost is a loyalty symbol.
    pub fn is_loyalty(&self) -> bool {
        (self.iter()).any(|term| matches!(term, CostTerm::Loyalty { .. }))
    }

    pub fn life(&self) -> Option<&CostN<A>> {
        self.iter().find_map(CostTerm::life)
    }

    /// The counters of one kind removed from the source, and how many.
    pub fn removed_counters(&self) -> Option<(&CounterKind, &CostN<A>)> {
        self.iter().find_map(|term| match term {
            CostTerm::Counters {
                put: false,
                on: On::The(Ref::Source),
                kind: CounterPick::Named(kind),
                n,
            } => Some((kind, n)),
            _ => None,
        })
    }

    /// CR 107.1c, 601.2b: [`Self::removed_counters`] of a number the payer
    /// says, or of all there are.
    pub fn picked_removal(&self) -> Option<(&CounterKind, &CostN<A>)> {
        (self.removed_counters()).filter(|(_, n)| matches!(n, CostN::X | CostN::Any | CostN::All))
    }

    pub(crate) fn can_order(&self) -> bool {
        self.len() > 1
    }
}

impl<A: CostNumber> Terms<A> {
    pub fn energy(&self) -> Option<&Quantity> {
        self.iter().find_map(|term| match term {
            CostTerm::Player {
                kind: PlayerCounterKind::Energy,
                n,
            } => n.fixed(),
            _ => None,
        })
    }

    /// CR 606.4: what the loyalty symbol adds.
    pub fn loyalty(&self) -> Option<Quantity> {
        self.iter().find_map(CostTerm::loyalty)
    }

    /// A chosen removal may spend counters on the source itself. Do not
    /// admit a second term that can change that same balance (CR 601.2h).
    pub(crate) fn competing_counter_cost(&self) -> Option<&'static str> {
        if !self.iter().any(CostTerm::takes_counters) {
            return None;
        }
        self.iter().find_map(|term| match term {
            CostTerm::Counters {
                on: On::The(_),
                put: false,
                ..
            } => Some("remove_chosen_and_source_counters"),
            CostTerm::Loyalty { .. } => Some("remove_chosen_counters_and_loyalty"),
            CostTerm::Counters { on: On::The(_), .. } => {
                Some("remove_chosen_and_place_source_counters")
            }
            _ => None,
        })
    }
}

impl<A: CostNumber> CostTerm<A> {
    pub fn loyalty(&self) -> Option<Quantity> {
        let Self::Loyalty { up, n } = self else {
            return None;
        };
        let mut change = Quantity::zero();
        match up {
            true => change.add(n.fixed()?),
            false => change.subtract(n.fixed()?),
        }
        Some(change)
    }
}

impl Terms {
    /// The terms with the numbers they have before anything is announced.
    pub fn fixed(&self) -> Terms<Quantity> {
        self.at_x(None)
    }

    /// CR 107.3a: the terms at the announced `x`; one of X things that isn't
    /// announced yet is left out.
    pub fn at_x(&self, x: Option<&Quantity>) -> Terms<Quantity> {
        (self.iter())
            .filter_map(|term| term.locked(x).ok().flatten())
            .collect()
    }

    /// CR 601.2f: the computed life amount, fixed as the total cost locks.
    pub fn computed_life(&self) -> Option<&Amount> {
        (self.life()?.amount()).filter(|amount| amount.as_fixed().is_none())
    }

    /// CR 601.2f, 602.2b: the terms being paid. A printed life number pays
    /// itself; a computed one pays `life`, the number locked with the total
    /// cost, and is no action at 0 (CR 119.4b). An unlocked one is an error.
    pub fn locked(
        &self,
        life: Option<&Quantity>,
        x: Option<&Quantity>,
    ) -> Result<Terms<Quantity>, String> {
        let mut terms = Terms::default();
        for term in self.iter() {
            let term = match term.life().and_then(CostN::amount) {
                Some(amount) => {
                    let paid = match amount.as_fixed() {
                        Some(paid) => paid,
                        None => life.ok_or("computed life cost not locked")?,
                    };
                    (!paid.is_zero()).then(|| CostTerm::Life(CostN::Is(paid.clone())))
                }
                None => term.locked(x)?,
            };
            terms.extend(term);
        }
        Ok(terms)
    }
}

impl Cost {
    pub fn mana(mana: impl Into<ManaPrice>) -> Self {
        Self {
            mana: Some(mana.into()),
            ..Self::default()
        }
    }

    pub fn of(mana: Option<ManaPrice>, terms: impl Into<Terms>) -> Self {
        let terms = terms.into();
        let x = (mana.iter().any(|mana| mana.xs > 0) || terms.iter().any(CostTerm::announces_x))
            .then_some(CostX::Chosen {
                least: None,
                most: None,
            });
        Self { mana, terms, x }
    }

    /// Its mana without hybrid symbols and {X}.
    pub fn base(&self) -> Option<&ManaCost> {
        self.mana.as_ref().map(|mana| &mana.base)
    }

    pub fn base_mana(&self) -> ManaCost {
        self.base().cloned().unwrap_or_default()
    }

    pub fn hybrid(&self) -> &[ColorHybridSymbol] {
        self.mana.as_ref().map_or(&[], |mana| &mana.hybrid)
    }

    /// CR 107.3a: how many {X} its mana has.
    pub fn xs(&self) -> u8 {
        self.mana.as_ref().map_or(0, |mana| mana.xs)
    }

    /// Nothing but its source's tap, life and its source's sacrifice.
    pub fn tap_life_sacrifice(&self) -> bool {
        let terms = &self.terms;
        self.mana.is_none()
            && terms.len() == 3
            && terms.taps_source()
            && terms.life().is_some()
            && terms.source_act(Act::Sacrifice)
    }

    /// CR 601.2b: its mana has a symbol the payer chooses a value for.
    pub fn announces_mana(&self) -> bool {
        self.xs() > 0 || !self.hybrid().is_empty()
    }

    /// CR 106.6, 107.3f: it has an {X}. "Any amount of mana" has none.
    pub fn prints_x(&self) -> bool {
        self.xs() > 0 && !matches!(self.x, Some(CostX::Chosen { least: Some(_), .. }))
    }

    /// CR 107.3a, 602.2b: paying it announces an X, for {X} mana or a number
    /// of chosen things.
    pub fn announces_x(&self) -> bool {
        self.xs() > 0 || self.terms.announces_x()
    }

    /// CR 118.9: its mana is the mana cost of what is cast.
    pub fn own_mana(&self) -> bool {
        self.mana.as_ref().is_some_and(|mana| mana.own)
    }

    pub fn by_tapping(&self) -> bool {
        self.mana.as_ref().is_some_and(|mana| mana.by_tapping)
    }

    /// The printed mana, when it is all the cost has.
    pub fn mana_only(&self) -> Option<&ManaCost> {
        self.base().filter(|_| self.terms.is_empty())
    }

    /// CR 107.3a, 107.4e-f, 601.2f, 602.2b: the total mana cost of paying
    /// it: its fixed mana, each announced hybrid color (a 2-life Phyrexian
    /// payment adds none) and its announced X.
    pub fn announced_mana(&self, hybrid: &[HybridPayment], x: Option<&Quantity>) -> ManaCost {
        let mut total = self.base_mana();
        for payment in hybrid {
            payment.add_to(&mut total);
        }
        let only = self.mana.as_ref().and_then(|mana| mana.x_from.as_ref());
        SpendOnly::add_x(only, &mut total, x_part(self.xs(), x));
        total
    }

    /// CR 602.2b: what its terms allow beside its mana.
    pub(crate) fn valid_activation(&self, zone: FunctioningZone, immediate: bool) -> bool {
        self.base().is_none_or(ManaCost::is_valid)
            && (self.mana.is_some() || !self.terms.is_empty())
            && super::activation::valid_terms(&self.terms, self.mana.is_some(), zone, immediate)
    }
}
