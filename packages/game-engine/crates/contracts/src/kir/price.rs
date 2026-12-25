//! CR 118: what something costs, one form for every place that asks for a
//! payment.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::{Amount, Cond, CounterKind, PlayerCounterKind, PlayerExpr, Pred, Ref, StepRole};
use crate::{ColorHybridSymbol, ManaCost, SpendOnly, Together};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

mod activation;
mod terms;
pub use terms::{CostNumber, LockedCost, LockedTerm, Terms, life_price, split_source};

/// CR 118.12: the payment a resolving instruction asks for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Pay {
    pub who: PlayerExpr,
    pub price: Price,
    /// A player who can pay must start to. Mana is due only from the pool:
    /// no one is made to activate a mana ability (CR 118.3c).
    #[serde(default, skip_serializing_if = "crate::is_false")]
    pub must: bool,
    /// CR 702.24a, 107.3f: how often it is paid, all or none, counted as it
    /// is offered (CR 608.2h); `X` is the payer's number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub times: Option<CostN>,
    /// CR 118.12a: "unless any player pays": the first payment is enough. Else
    /// each player of `who` is asked in turn order (CR 101.4).
    #[serde(default, skip_serializing_if = "crate::is_false")]
    pub first: bool,
}

impl Pay {
    /// CR 118.12: `who` may pay `price`.
    pub fn may(who: PlayerExpr, price: impl Into<Price>) -> Self {
        Self {
            who,
            price: price.into(),
            must: false,
            times: None,
            first: false,
        }
    }

    /// CR 107.3f: a payment whose payer chooses its X as they start to pay.
    pub fn chooses_x(&self) -> bool {
        (self.price.0.iter()).any(|cost| matches!(cost.x, Some(CostX::Chosen { .. })))
    }

    /// CR 107.3f: `who` "may pay any amount of mana": {1} as often as they
    /// like, which only its number says anything about.
    pub fn any_mana(who: PlayerExpr) -> Self {
        let one = Cost {
            mana: Some(ManaCost::new(1, vec![]).into()),
            x: Some(CostX::Chosen { most: None }),
            terms: Terms::default(),
        };
        Self {
            times: Some(CostN::X),
            ..Self::may(who, one)
        }
    }

    /// CR 101.4: every player of a group chooses whether to pay, and what
    /// with, before any of them does.
    pub fn each_decides(&self) -> bool {
        self.who.is_group() && !self.first
    }

    /// CR 118.12a: the players this payment, saved as `id`, asked who `paid`,
    /// or those who didn't.
    pub fn payers(&self, id: u32, var: u32, paid: bool) -> PlayerExpr {
        let did = Cond::Among {
            player: PlayerExpr::Is {
                who: Ref::BoundVar { id: var },
            },
            players: PlayerExpr::Is {
                who: Ref::kept(id, StepRole::Player),
            },
        };
        PlayerExpr::Where {
            players: Box::new(self.who.clone()),
            var,
            condition: Box::new(match paid {
                true => did,
                false => Cond::Not {
                    condition: Box::new(did),
                },
            }),
        }
    }

    /// CR 107.3f: a payment of "any amount of mana".
    pub fn any_amount(&self) -> bool {
        !self.must && *self == Self::any_mana(self.who.clone())
    }

    /// CR 107.3f: a payment that asks for its number alone, where zero is
    /// not to pay.
    pub fn asks_amount(&self) -> bool {
        self.times == Some(CostN::X)
    }

    /// CR 107.3: whether its entry keeps an X, or how often it was paid.
    pub fn has_number(&self) -> bool {
        self.times == Some(CostN::X) || self.price.0.iter().any(|cost| cost.x.is_some())
    }
}

/// CR 118.12b, 601.2b: exactly one of these costs is paid, in printed order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct Price(pub Vec<Cost>);

/// CR 118.1: mana and actions, all of which are paid.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Cost {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mana: Option<ManaPrice>,
    #[serde(default, skip_serializing_if = "Terms::none")]
    pub terms: Terms,
    /// CR 107.3: what gives the X its parts read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<CostX>,
}

/// CR 107.4, 118.5: the mana of a cost. {0} is a price too.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ManaPrice {
    pub base: ManaCost,
    /// CR 107.4e-f: each is announced as one of its alternatives.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hybrid: Vec<ColorHybridSymbol>,
    /// CR 107.3: how many {X} it has.
    #[serde(default, skip_serializing_if = "crate::is_zero_u8")]
    pub xs: u8,
    /// What mana may pay its {X}.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x_from: Option<SpendOnly>,
    /// CR 608.2h: generic mana the text counts ("{2} for each card").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plus: Option<Amount>,
    /// CR 701.67a-b: untapped artifacts and creatures may tap for this
    /// generic mana, and for no other.
    #[serde(default, skip_serializing_if = "crate::is_false")]
    pub by_tapping: bool,
    /// CR 118.9: "equal to its mana cost": the mana cost of what is cast, its
    /// {X} and hybrid symbols too.
    #[serde(default, skip_serializing_if = "crate::is_false")]
    pub own: bool,
}

impl ManaPrice {
    pub fn own() -> Self {
        Self {
            own: true,
            ..Self::default()
        }
    }

    /// CR 118.5: {0}, with nothing left to say.
    pub fn is_free(&self) -> bool {
        *self == Self::default()
    }
}

/// CR 107.3: who says what X is. No other part of a cost does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum CostX {
    /// CR 107.3a, 107.3f: the payer, up to the printed `most`.
    Chosen {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        most: Option<Amount>,
    },
    /// CR 107.3c, 608.2h: the text; read once, as the cost is offered.
    Is(Amount),
}

/// A number a cost asks for: [`Amount`]s as it is written, a [`Quantity`]
/// once it is locked (CR 601.2f).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CostN<A = Amount> {
    Is(A),
    /// CR 107.3a: the cost's X, zero too.
    X,
    /// CR 107.1c, 601.2b: "any number", one or more: choosing none is not
    /// choosing the cost.
    Any,
    /// CR 107.1c, 601.2b: "up to" this many; none pays nothing.
    UpTo(u32),
    /// CR 118.3, 601.2h: "all", or "your hand": every object that matches as
    /// the cost is paid and pays no other part of it. Nobody picks them, and
    /// having none still pays it.
    All,
}

/// CR 118.1: one action of a cost.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum CostTerm<A = Amount> {
    /// CR 107.5, 302.6: the tap symbol, which has its own permission.
    Tap,
    /// CR 119.4.
    Life(CostN<A>),
    /// CR 107.14: counters the payer has.
    Player {
        kind: PlayerCounterKind,
        n: CostN<A>,
    },
    /// CR 606.4: the loyalty symbol of the source.
    Loyalty {
        up: bool,
        n: CostN<A>,
    },
    /// CR 118.11, 122.1, 122.6: counters put on or removed from one
    /// permanent. No kind: the payer picks it.
    Counters {
        put: bool,
        on: On,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kind: Option<CounterKind>,
        n: CostN<A>,
    },
    /// CR 400.7: this object alone, where its ability functions.
    The {
        act: Act,
        what: Ref,
    },
    Things(Things),
    /// CR 701.17a-b: this many cards from the top of the payer's library,
    /// milled or exiled, paid after the costs that move nothing out of one
    /// (CR 601.2h).
    Top {
        exile: bool,
        n: CostN<A>,
    },
    /// "Reveal the player you chose": the source shows everyone what its
    /// secret choosing ability `link` got. Only the player who chose can.
    RevealChoice {
        link: u32,
    },
}

/// The permanent whose counters pay.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum On {
    The(Ref),
    /// One of the payer's, chosen as the cost is paid.
    One(Pred),
}

/// CR 701: what a cost does with the things it names. A tapped one must be
/// untapped, and an untapped one tapped (CR 107.6); a returned one goes to its owner's hand (CR 400.3); a revealed
/// one stays revealed until the spell or ability leaves the stack
/// (CR 701.20a).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Act {
    /// CR 701.4a: a hand card is revealed, and a permanent only chosen.
    Behold,
    Discard,
    Exert,
    Exile,
    Return,
    Reveal,
    Sacrifice,
    Tap,
    /// CR 701.3d: an attached permanent stops being attached.
    Unattach,
    Untap,
}

impl Act {
    /// It takes the thing out of the zone it is in.
    pub fn gives_up(self) -> bool {
        matches!(
            self,
            Self::Discard | Self::Exile | Self::Return | Self::Sacrifice
        )
    }
}

/// Where the payer has what a cost takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CostCardZone {
    Battlefield,
    /// CR 702.167a-b: from among permanents the payer controls and cards in
    /// their graveyard.
    BattlefieldOrGraveyard,
    Graveyard,
    Hand,
}

/// As many as `n`, each fitting one of the parts; `n` is a plain number once
/// the cost is locked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Things {
    pub act: Act,
    pub n: CostN,
    /// CR 601.2h, 701.9b: the game picks them, after every cost that isn't
    /// random is paid.
    #[serde(default, skip_serializing_if = "crate::is_false")]
    pub random: bool,
    pub any_of: Vec<Part>,
    /// What the group has to fit together.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub together: Option<Together>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Part {
    pub filter: Pred,
    pub zone: CostCardZone,
    /// CR 109.1: not the source.
    #[serde(default, skip_serializing_if = "crate::is_false")]
    pub another: bool,
}

impl Price {
    /// The cost, when it is no choice of several.
    pub fn sole(&self) -> Option<&Cost> {
        match self.0.as_slice() {
            [cost] => Some(cost),
            _ => None,
        }
    }

    /// Mana whose amount is printed, and nothing else.
    pub fn fixed_mana(&self) -> Option<&ManaCost> {
        let Cost {
            mana: Some(mana),
            terms,
            x: None,
        } = self.sole()?
        else {
            return None;
        };
        (terms.is_empty() && *mana == ManaPrice::from(mana.base.clone())).then_some(&mana.base)
    }

    /// The one action that is the whole cost.
    pub fn sole_term(&self) -> Option<&CostTerm> {
        let cost = self.sole()?;
        match cost.terms.as_slice() {
            [term] if cost.mana.is_none() => Some(term),
            _ => None,
        }
    }
}

impl Price {
    /// CR 602.1a: the cost of an activation, which has one.
    pub fn first(&self) -> &Cost {
        static NONE: Cost = Cost {
            mana: None,
            terms: Terms(vec![]),
            x: None,
        };
        self.0.first().unwrap_or(&NONE)
    }
}

impl From<Cost> for Price {
    fn from(cost: Cost) -> Self {
        Self(vec![cost])
    }
}

impl From<ManaPrice> for Price {
    fn from(mana: ManaPrice) -> Self {
        Cost {
            mana: Some(mana),
            ..Cost::default()
        }
        .into()
    }
}

impl From<ManaCost> for Price {
    fn from(mana: ManaCost) -> Self {
        ManaPrice::from(mana).into()
    }
}

impl From<CostTerm> for Price {
    fn from(term: CostTerm) -> Self {
        Cost {
            terms: Terms(vec![term]),
            ..Cost::default()
        }
        .into()
    }
}

impl From<ManaCost> for ManaPrice {
    fn from(base: ManaCost) -> Self {
        Self {
            base,
            ..Default::default()
        }
    }
}
