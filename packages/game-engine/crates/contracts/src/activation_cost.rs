//! CR 118.3, 601.2f–h, 602.2b, 605.3: terms of a cost.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt

use super::{FunctioningZone, ManaCost, Quantity, RemoveCounterCost};
use crate::kir::{Amount, CounterKind, PlayerCounterKind, Pred, cost_characteristic_predicate};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;

/// CR 118.1, 701.9, 701.13, 701.20, 701.21, 701.26. Discard and reveal take
/// an owned hand card and chosen exile takes an owned hand or graveyard card. Return,
/// tap and sacrifice take a controlled battlefield permanent; return puts it
/// into its owner's hand (CR 400.3). Written tap also requires it untapped.
/// A revealed card stays in its zone (CR 701.20b) and stays revealed until
/// the spell or ability leaves the stack (CR 701.20a).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum ChosenCostAction {
    Discard,
    Exile { from: CostCardZone },
    Reveal,
    ReturnToHand,
    Sacrifice,
    Tap,
}

/// CR 602.2b, 701.13a: battlefield exile alone takes the controlled source only.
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

impl ChosenCostAction {
    pub const EXILE_FROM_BATTLEFIELD: Self = Self::Exile {
        from: CostCardZone::Battlefield,
    };

    pub const EXILE_FROM_EITHER: Self = Self::Exile {
        from: CostCardZone::BattlefieldOrGraveyard,
    };

    pub const EXILE_FROM_GRAVEYARD: Self = Self::Exile {
        from: CostCardZone::Graveyard,
    };

    /// The candidates are hidden hand cards (CR 402.3).
    pub fn takes_hand_cards(self) -> bool {
        matches!(
            self,
            Self::Discard
                | Self::Reveal
                | Self::Exile {
                    from: CostCardZone::Hand
                }
        )
    }

    /// The candidates are controlled battlefield permanents.
    pub fn takes_permanents(self) -> bool {
        matches!(self, Self::ReturnToHand | Self::Sacrifice | Self::Tap)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChosenObjectCost {
    pub action: ChosenCostAction,
    pub filter: Pred,
    /// CR 107.3a, 601.2b, 602.2b: a printed count, or the one announced with
    /// the cost.
    pub count: CostQuantity,
    /// CR 601.2h, 701.9b: the game picks the objects, after every cost that
    /// isn't random is paid.
    #[serde(default, skip_serializing_if = "crate::is_false")]
    pub random: bool,
    /// CR 702.122a: if set, choose any positive number with this total power.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minimum_power: Option<u32>,
    /// CR 109.1: "another" excludes the paying ability's source.
    pub another: bool,
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "subject", rename_all = "snake_case", deny_unknown_fields)]
pub enum ObjectCost {
    /// Only the exact incarnation whose ability is being activated.
    Source {
        action: ChosenCostAction,
    },
    Chosen(ChosenObjectCost),
}

/// CR 118.1, 601.2h: counters go on the bound battlefield incarnation.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "subject", rename_all = "snake_case", deny_unknown_fields)]
pub enum CounterPlacementSubject {
    Source,
    Chosen { filter: Pred },
}

/// CR 107.3a, 601.2f: a spell's cost amount, printed or as its caster
/// announced. It locks to a `Quantity` when the total cost locks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CostQuantity {
    Fixed(Quantity),
    X,
    /// CR 107.1c, 601.2b: "any number", as many objects as are picked while
    /// the spell is announced: at least one, since choosing none is not
    /// choosing the cost.
    AnyNumber,
    /// CR 107.1c, 601.2b: "up to" this many, picked while the spell is
    /// announced; none pays nothing.
    UpTo(u32),
    /// CR 118.3, 601.2h: "all", or "your hand": every object that matches as
    /// the cost is paid and pays no other part of it. Nobody picks them, and
    /// having none still pays it.
    All,
}

impl CostQuantity {
    pub fn fixed(n: u32) -> Self {
        Self::Fixed(Quantity::from(i64::from(n)))
    }
}

/// A required additional cost of a spell (CR 601.2f).
pub type SpellCostTerm = CostTerm<ManaCost, CostQuantity>;

impl CostTerm {
    /// CR 601.2f, 601.2h: one term paying this one `times` over; none when
    /// it cannot be paid that often at once.
    pub fn times(&self, times: u32) -> Option<Self> {
        let mut term = self.clone();
        match &mut term {
            _ if times == 1 => {}
            Self::Mana { cost } => {
                cost.generic.multiply(&Quantity::from(i64::from(times)));
                cost.colored = cost.colored.repeat(times as usize);
            }
            Self::PayLife { amount } => amount.multiply(&Quantity::from(i64::from(times))),
            Self::Object {
                cost: ObjectCost::Chosen(cost),
            } => cost.count = CostQuantity::fixed(cost.fixed_count()?.checked_mul(times)?),
            _ => return None,
        }
        Some(term)
    }
}

impl SpellCostTerm {
    /// CR 601.2f: the term with its amount locked to the announced X. Before
    /// the announcement, X counts as 0, its least legal value (CR 107.3a).
    /// An object X locks to the announced X and drops at 0; unannounced, it
    /// is an error.
    pub fn locked(&self, x: Option<&Quantity>) -> Result<Option<CostTerm>, String> {
        let term = self.map_life(|amount| match amount {
            CostQuantity::Fixed(n) => n.clone(),
            CostQuantity::X
            | CostQuantity::AnyNumber
            | CostQuantity::UpTo(_)
            | CostQuantity::All => x.cloned().unwrap_or_else(Quantity::zero),
        });
        match term {
            CostTerm::Object {
                cost: ObjectCost::Chosen(cost),
            } => Ok(cost.locked(x)?.map(|cost| CostTerm::Object {
                cost: ObjectCost::Chosen(cost),
            })),
            term => Ok(Some(term)),
        }
    }

    /// CR 107.3a: the caster announces this term's X.
    pub fn announces_x(&self) -> bool {
        matches!(self.life(), Some(CostQuantity::X))
            || self
                .chosen_object()
                .is_some_and(ChosenObjectCost::announces_x)
    }
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "term", rename_all = "snake_case", deny_unknown_fields)]
pub enum CostTerm<M = ManaCost, A = Quantity> {
    /// CR 601.2b,f: the printed base, before announcements and cost changes.
    Mana {
        cost: M,
    },
    /// CR 107.5, 302.6: a tap symbol uses its own activation permission.
    TapSource,
    Object {
        cost: ObjectCost,
    },
    /// CR 119.4: a life payment, settled as loss of life.
    PayLife {
        amount: A,
    },
    /// CR 107.14, 118.3. A fixed debit from the payer.
    RemovePlayerCounters {
        counter: PlayerCounterKind,
        amount: Quantity,
    },
    /// CR 107.1c, 122.1: remove a fixed or announced quantity from the source.
    RemoveSourceCounters {
        cost: RemoveCounterCost,
    },
    /// CR 118.11, 122.6: propose a positive placement, subject to replacement.
    PlaceCounters {
        subject: CounterPlacementSubject,
        counter: CounterKind,
        amount: Quantity,
    },
    /// CR 118.3, 601.2h, 602.2b: remove counters from one permanent you
    /// control, chosen as the cost is paid. No kind: one counter of any
    /// kind on it, which the payer chooses.
    RemoveChosenCounters {
        filter: Pred,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        counter: Option<CounterKind>,
        amount: Quantity,
    },
    /// CR 606.4: add or remove the printed loyalty from the source.
    Loyalty {
        change: Quantity,
    },
}

impl<M: Clone, A> CostTerm<M, A> {
    /// The same term with its life amount mapped by `life`.
    pub fn map_life<B>(&self, life: impl FnOnce(&A) -> B) -> CostTerm<M, B> {
        match self {
            Self::PayLife { amount } => CostTerm::PayLife {
                amount: life(amount),
            },
            Self::RemovePlayerCounters { counter, amount } => CostTerm::RemovePlayerCounters {
                counter: *counter,
                amount: amount.clone(),
            },
            Self::Mana { cost } => CostTerm::Mana { cost: cost.clone() },
            Self::TapSource => CostTerm::TapSource,
            Self::Object { cost } => CostTerm::Object { cost: cost.clone() },
            Self::RemoveSourceCounters { cost } => {
                CostTerm::RemoveSourceCounters { cost: cost.clone() }
            }
            Self::PlaceCounters {
                subject,
                counter,
                amount,
            } => CostTerm::PlaceCounters {
                subject: subject.clone(),
                counter: counter.clone(),
                amount: amount.clone(),
            },
            Self::RemoveChosenCounters {
                filter,
                counter,
                amount,
            } => CostTerm::RemoveChosenCounters {
                filter: filter.clone(),
                counter: counter.clone(),
                amount: amount.clone(),
            },
            Self::Loyalty { change } => CostTerm::Loyalty {
                change: change.clone(),
            },
        }
    }
}

impl<M, A> CostTerm<M, A> {
    pub fn chosen_object(&self) -> Option<&ChosenObjectCost> {
        match self {
            Self::Object {
                cost: ObjectCost::Chosen(cost),
            } => Some(cost),
            _ => None,
        }
    }

    pub fn life(&self) -> Option<&A> {
        match self {
            Self::PayLife { amount } => Some(amount),
            _ => None,
        }
    }

    /// CR 601.2h: the filter of a counter cost whose permanent is chosen.
    pub fn chosen_counter_subject(&self) -> Option<&Pred> {
        match self {
            Self::RemoveChosenCounters { filter, .. } => Some(filter),
            _ => self.chosen_counter_placement().map(|(filter, ..)| filter),
        }
    }

    pub fn chosen_counter_placement(&self) -> Option<(&Pred, &CounterKind, &Quantity)> {
        match self {
            Self::PlaceCounters {
                subject: CounterPlacementSubject::Chosen { filter },
                counter,
                amount,
            } => Some((filter, counter, amount)),
            _ => None,
        }
    }
}

/// CR 118.3, 602.2b: an activation's printed terms. A stack ability's life
/// amount is an [`Amount`] fixed as its total cost locks (CR 601.2f); a
/// mana ability and every cost being paid hold a [`Quantity`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct ActivationCost<A = Quantity>(pub Vec<CostTerm<ManaCost, A>>);

impl<A> Default for ActivationCost<A> {
    fn default() -> Self {
        Self(vec![])
    }
}

/// CR 119.4: a printed life amount. A fixed one must be positive; a
/// computed [`Amount`] is admitted only by [`computed_life_cost`].
pub trait LifeAmount: Clone + PartialEq {
    fn admitted(&self) -> bool;
}

impl LifeAmount for Quantity {
    fn admitted(&self) -> bool {
        *self > Quantity::zero()
    }
}

impl LifeAmount for Amount {
    fn admitted(&self) -> bool {
        match self {
            Amount::Fixed { value } => *value > Quantity::zero(),
            amount => computed_life_cost(amount).is_ok(),
        }
    }
}

/// CR 119.4, 601.2f, 602.2b: the computed life an activation's cost admits,
/// fixed as its total locks: half your own life with its printed rounding
/// (CR 107.1a), or the number of colors in your commanders' color identity
/// (CR 903.4f). The error names the refused amount.
pub fn computed_life_cost(amount: &Amount) -> Result<(), &'static str> {
    match amount {
        Amount::Fraction { of, divisor: 2, .. } => match &**of {
            Amount::LifeOf { player } if player.is_you() => Ok(()),
            Amount::LifeOf { .. } => Err("half_other_life"),
            _ => Err("half_of"),
        },
        Amount::CommanderIdentityColors { player } if player.is_you() => Ok(()),
        Amount::CommanderIdentityColors { .. } => Err("other_commander_identity"),
        Amount::Var { .. } => Err("x"),
        Amount::LifeOf { .. } => Err("life_total"),
        Amount::Sum { .. } => Err("sum"),
        _ => Err("amount"),
    }
}

impl<A: LifeAmount> ActivationCost<A> {
    pub fn mana_only(&self) -> Option<&ManaCost> {
        match self.0.as_slice() {
            [CostTerm::Mana { cost }] => Some(cost),
            _ => None,
        }
    }

    /// CR 601.2h: one chosen cost paid with permanents, beside any mana.
    pub(crate) fn takes_chosen_permanents(&self) -> bool {
        let chosen = self
            .0
            .iter()
            .filter(|term| !matches!(term, CostTerm::Mana { .. }));
        matches!(chosen.collect::<Vec<_>>()[..], [CostTerm::Object {
            cost: ObjectCost::Chosen(cost),
        }] if cost.action.takes_permanents())
    }

    /// A chosen removal may spend counters on the source itself. Do not
    /// admit a second term that can change that same balance (CR 601.2h).
    pub(crate) fn competing_counter_cost(&self) -> Option<&'static str> {
        if !self
            .0
            .iter()
            .any(|term| matches!(term, CostTerm::RemoveChosenCounters { .. }))
        {
            return None;
        }
        self.0.iter().find_map(|term| match term {
            CostTerm::RemoveSourceCounters { .. } => Some("remove_chosen_and_source_counters"),
            CostTerm::Loyalty { .. } => Some("remove_chosen_counters_and_loyalty"),
            CostTerm::PlaceCounters {
                subject: CounterPlacementSubject::Source,
                ..
            } => Some("remove_chosen_and_place_source_counters"),
            _ => None,
        })
    }

    /// A finite activation has at most one term for each payment slot.
    /// CR 601.2h: a source and a selected cohort have separate subject slots.
    pub(crate) fn validate_terms(&self, zone: FunctioningZone, immediate: bool) -> bool {
        if self.0.is_empty() || self.competing_counter_cost().is_some() {
            return false;
        }
        let battlefield = zone == FunctioningZone::Battlefield;
        let mut seen = [false; 9];
        for term in &self.0 {
            let (slot, valid) = match term {
                CostTerm::Mana { cost } => (0, !cost.generic.is_negative()),
                CostTerm::TapSource => (1, battlefield),
                CostTerm::Object {
                    cost: ObjectCost::Source { action },
                } => (
                    2,
                    match *action {
                        ChosenCostAction::Discard => zone == FunctioningZone::Hand,
                        ChosenCostAction::Exile {
                            from: CostCardZone::Graveyard,
                        } => zone == FunctioningZone::Graveyard,
                        ChosenCostAction::EXILE_FROM_BATTLEFIELD => {
                            let [prefix @ .., last] = self.0.as_slice() else {
                                return false;
                            };
                            let paid_first = match prefix {
                                []
                                | [CostTerm::Mana { .. }]
                                | [CostTerm::TapSource]
                                | [CostTerm::Mana { .. }, CostTerm::TapSource] => true,
                                // CR 702.167a: craft.
                                [
                                    CostTerm::Mana { .. },
                                    CostTerm::Object {
                                        cost: ObjectCost::Chosen(cost),
                                    },
                                ] => {
                                    cost.another
                                        && cost.action == ChosenCostAction::EXILE_FROM_EITHER
                                }
                                _ => false,
                            };
                            battlefield && !immediate && last == term && paid_first
                        }
                        ChosenCostAction::Sacrifice | ChosenCostAction::ReturnToHand => battlefield,
                        // CR 602.2a, 701.20a: a hand card reveals itself.
                        ChosenCostAction::Reveal => zone == FunctioningZone::Hand,
                        ChosenCostAction::Exile {
                            from: CostCardZone::BattlefieldOrGraveyard | CostCardZone::Hand,
                        }
                        | ChosenCostAction::Tap => false,
                    },
                ),
                // CR 602.2b, 601.2h: a hand or graveyard source pays with
                // objects it doesn't share a zone with (CR 702.49a).
                CostTerm::Object {
                    cost: ObjectCost::Chosen(cost),
                } => (
                    3,
                    // CR 601.2b, 602.2b: only an activation announces X.
                    (if immediate {
                        cost.valid() && !cost.random
                    } else {
                        cost.valid_counting_x() && !cost.picked_count()
                            || cost.valid_taking_all() && battlefield
                    }) && (battlefield
                        || matches!(zone, FunctioningZone::Hand | FunctioningZone::Graveyard)
                            && cost.action.takes_permanents()
                        || zone == FunctioningZone::Graveyard
                            && cost.action == ChosenCostAction::Discard),
                ),
                CostTerm::RemovePlayerCounters { counter, amount } => (
                    8,
                    (battlefield
                        || zone == FunctioningZone::Graveyard && !immediate && self.0.len() == 1)
                        && *counter == PlayerCounterKind::Energy
                        && *amount > Quantity::zero()
                        && (!immediate || self.taps_source())
                        && self.0.iter().all(|t| {
                            matches!(
                                t,
                                CostTerm::Mana { .. }
                                    | CostTerm::TapSource
                                    | CostTerm::RemovePlayerCounters { .. }
                            ) || !immediate
                                && matches!(
                                    t,
                                    CostTerm::Object {
                                        cost: ObjectCost::Source {
                                            action: ChosenCostAction::Sacrifice
                                        }
                                    }
                                )
                        }),
                ),
                CostTerm::PayLife { amount } => (4, amount.admitted()),
                CostTerm::RemoveSourceCounters { cost } => (
                    5,
                    battlefield
                        && cost.valid()
                        // CR 601.2b, 601.2g-h: an announced count is paid
                        // beside the source's tap or a mana cost.
                        && (!immediate
                            || cost.amount.fixed().is_some()
                            || self.0.len() == 2 && (self.taps_source() || self.mana().is_some())),
                ),
                CostTerm::Loyalty { .. } => (6, battlefield && !immediate && self.0.len() == 1),
                CostTerm::RemoveChosenCounters {
                    filter,
                    counter,
                    amount,
                } => (
                    3,
                    battlefield
                        && !immediate
                        && cost_characteristic_predicate(filter, true)
                        && match counter {
                            Some(counter) => counter.admitted() && *amount > Quantity::zero(),
                            None => *amount == Quantity::from(1),
                        },
                ),
                CostTerm::PlaceCounters {
                    subject,
                    counter,
                    amount,
                } => {
                    let (slot, valid_subject) = match subject {
                        CounterPlacementSubject::Source => (7, true),
                        CounterPlacementSubject::Chosen { filter } => {
                            (3, cost_characteristic_predicate(filter, true))
                        }
                    };
                    (
                        slot,
                        battlefield
                            && !immediate
                            && valid_subject
                            && counter.admitted()
                            && *amount > Quantity::zero(),
                    )
                }
            };
            if !valid || std::mem::replace(&mut seen[slot], true) {
                return false;
            }
        }
        // CR 601.2h: the source's own departure can't also be one of "all".
        let source_moves = self.0.iter().filter_map(|term| match term {
            CostTerm::Object {
                cost: ObjectCost::Source { action },
            } => Some(*action),
            _ => None,
        });
        if (self.chosen())
            .is_some_and(|cost| { source_moves }.any(|action| cost.all_disturbed_by(action)))
        {
            return false;
        }
        // CR 601.2h, 701.21a: the source is sacrificed once, so a chosen
        // sacrifice beside its own takes only other permanents.
        !self.chosen().is_some_and(|cost| {
            cost.action == ChosenCostAction::Sacrifice
                && self.has_source_object_cost(ChosenCostAction::Sacrifice)
                && (immediate || !cost.another)
        })
    }

    pub fn mana(&self) -> Option<&ManaCost> {
        self.0.iter().find_map(|term| match term {
            CostTerm::Mana { cost } => Some(cost),
            _ => None,
        })
    }

    pub fn fixed_mana(&self) -> ManaCost {
        self.mana().cloned().unwrap_or_else(|| ManaCost {
            generic: Quantity::zero(),
            colored: vec![],
        })
    }

    pub fn taps_source(&self) -> bool {
        self.0.contains(&CostTerm::TapSource)
    }

    pub fn has_source_object_cost(&self, action: ChosenCostAction) -> bool {
        self.0.contains(&CostTerm::Object {
            cost: ObjectCost::Source { action },
        })
    }

    /// CR 113.7a: whether paying it exiles the ability's own source.
    pub fn exiles_source(&self) -> bool {
        self.0.iter().any(|term| {
            matches!(
                term,
                CostTerm::Object {
                    cost: ObjectCost::Source {
                        action: ChosenCostAction::Exile { .. }
                    }
                }
            )
        })
    }

    /// The battlefield payment required by the ordinary immediate mana path.
    /// CR 605.1a, 701.21a: the ability can pay with its source or with the
    /// permitted permanent named by a chosen cost.
    pub fn has_mana_object_payment(&self) -> bool {
        self.taps_source()
            || self.has_source_object_cost(ChosenCostAction::Sacrifice)
            || self.chosen().is_some_and(|cost| {
                cost.action == ChosenCostAction::Tap
                    || (cost.action == ChosenCostAction::Sacrifice && cost.fixed_count() == Some(1))
            })
    }

    pub fn chosen(&self) -> Option<&ChosenObjectCost> {
        self.0.iter().find_map(CostTerm::chosen_object)
    }

    /// CR 107.3a, 602.2b: a chosen-object term counts the announced X.
    pub fn announces_x(&self) -> bool {
        self.chosen().is_some_and(ChosenObjectCost::announces_x)
    }

    /// CR 601.2f, 602.2b: the terms with an object X locked to the announced
    /// X; a term locked to 0 is no action.
    pub fn locked(&self, x: Option<&Quantity>) -> Result<Cow<'_, Self>, String> {
        if !self.announces_x() {
            return Ok(Cow::Borrowed(self));
        }
        let mut terms = Vec::with_capacity(self.0.len());
        for term in &self.0 {
            match term {
                CostTerm::Object {
                    cost: ObjectCost::Chosen(cost),
                } => terms.extend(cost.locked(x)?.map(|cost| CostTerm::Object {
                    cost: ObjectCost::Chosen(cost),
                })),
                term => terms.push(term.clone()),
            }
        }
        Ok(Cow::Owned(Self(terms)))
    }

    pub fn life(&self) -> Option<&A> {
        self.0.iter().find_map(CostTerm::life)
    }

    pub fn energy(&self) -> Option<&Quantity> {
        self.0.iter().find_map(|term| match term {
            CostTerm::RemovePlayerCounters {
                counter: PlayerCounterKind::Energy,
                amount,
            } => Some(amount),
            _ => None,
        })
    }

    pub fn removed_counters(&self) -> Option<&RemoveCounterCost> {
        self.0.iter().find_map(|term| match term {
            CostTerm::RemoveSourceCounters { cost } => Some(cost),
            _ => None,
        })
    }

    pub fn chosen_counter_removal(&self) -> Option<&RemoveCounterCost> {
        self.removed_counters()
            .filter(|cost| cost.amount.fixed().is_none())
    }

    pub(crate) fn can_order(&self) -> bool {
        self.0.len() - usize::from(self.mana().is_some()) > 1
    }

    pub fn tap_life_sacrifice(&self) -> bool {
        self.0.len() == 3
            && self.taps_source()
            && self.life().is_some()
            && self.has_source_object_cost(ChosenCostAction::Sacrifice)
    }

    pub fn loyalty(&self) -> Option<&Quantity> {
        self.0.iter().find_map(|term| match term {
            CostTerm::Loyalty { change } => Some(change),
            _ => None,
        })
    }
}

impl ActivationCost<Amount> {
    /// CR 601.2f: the computed life amount, fixed as the total cost locks.
    pub fn computed_life(&self) -> Option<&Amount> {
        self.life().filter(|amount| amount.as_fixed().is_none())
    }

    /// CR 601.2f, 602.2b: the terms being paid. A printed life number pays
    /// itself; a computed one pays `life`, the number locked with the total
    /// cost, and is no action at 0 (CR 119.4b). An unlocked one is an error.
    pub fn resolved(
        &self,
        life: Option<&Quantity>,
        x: Option<&Quantity>,
    ) -> Result<ActivationCost, String> {
        let mut terms = Vec::with_capacity(self.0.len());
        for term in &self.0 {
            let paid = match term.life() {
                Some(Amount::Fixed { value }) => Some(value.clone()),
                Some(_) => Some(life.ok_or("computed life cost not locked")?.clone()),
                None => None,
            };
            if paid.as_ref().is_some_and(|n| *n == Quantity::zero()) {
                continue;
            }
            terms.push(term.map_life(|_| paid.unwrap_or_else(Quantity::zero)));
        }
        ActivationCost(terms).locked(x).map(Cow::into_owned)
    }
}

impl ChosenObjectCost {
    /// CR 118.8, 702.122a. A variable cohort never names one paid object.
    pub fn single_object(&self) -> bool {
        self.minimum_power.is_none() && self.fixed_count() == Some(1)
    }

    /// CR 107.3a: the count is the X announced with the cost.
    pub fn announces_x(&self) -> bool {
        matches!(self.count, CostQuantity::X)
    }

    /// CR 107.1c: how many objects there are is picked as the cost is
    /// announced.
    pub fn picked_count(&self) -> bool {
        matches!(self.count, CostQuantity::AnyNumber | CostQuantity::UpTo(_))
    }

    /// The printed or locked count; none for an unlocked one.
    pub fn fixed_count(&self) -> Option<u32> {
        match &self.count {
            CostQuantity::Fixed(n) => n.to_u32(),
            CostQuantity::X
            | CostQuantity::AnyNumber
            | CostQuantity::UpTo(_)
            | CostQuantity::All => None,
        }
    }

    /// CR 601.2h: it takes every object that matches, asking nobody.
    pub fn takes_all(&self) -> bool {
        matches!(self.count, CostQuantity::All)
    }

    /// CR 601.2f, 107.3a: the term with its X locked to the announced value;
    /// none when X is 0 (no action). An unannounced X is an error.
    pub fn locked(&self, x: Option<&Quantity>) -> Result<Option<Self>, String> {
        if !self.announces_x() {
            return Ok(Some(self.clone()));
        }
        let x = x.ok_or("chosen-object X not announced")?;
        let x = x.to_u32().ok_or("chosen-object X out of range")?;
        Ok((x > 0).then(|| Self {
            count: CostQuantity::fixed(x),
            ..self.clone()
        }))
    }

    /// CR 601.2h: the count a payment completes; an X not yet locked is an
    /// error.
    pub fn locked_count(&self) -> Result<u32, String> {
        self.fixed_count()
            .ok_or_else(|| "chosen-object X not locked".into())
    }

    /// CR 107.3a: the count, one not announced yet at its least legal value.
    /// "All" of nothing is still paid.
    pub fn least_count(&self) -> usize {
        match self.count {
            CostQuantity::AnyNumber => 1,
            _ => self.fixed_count().unwrap_or(0) as usize,
        }
    }

    /// A term with an announced count is judged as the same term counting one
    /// object (CR 601.2b, 602.2b).
    pub(crate) fn valid_counting_x(&self) -> bool {
        if self.takes_all() {
            // Only `valid_taking_all` admits it.
            false
        } else if self.fixed_count().is_none() {
            Self {
                count: CostQuantity::fixed(1),
                ..self.clone()
            }
            .valid()
        } else {
            self.valid()
        }
    }

    /// CR 601.2h: a cost taking every matching hand card or permanent.
    pub(crate) fn valid_taking_all(&self) -> bool {
        use ChosenCostAction::{Discard, Sacrifice};
        let one = Self {
            count: CostQuantity::fixed(1),
            ..self.clone()
        };
        self.takes_all()
            && matches!(self.action, Discard | Sacrifice)
            && !self.random
            && !self.another
            && self.minimum_power.is_none()
            && one.valid()
    }

    /// CR 601.2h: whether paying `action` beside this cost could change
    /// which objects there are to take, so that their order decides them.
    pub(crate) fn all_disturbed_by(&self, action: ChosenCostAction) -> bool {
        use ChosenCostAction::{Discard, Exile, ReturnToHand, Reveal, Sacrifice, Tap};
        self.takes_all()
            && match action {
                ReturnToHand => true,
                Sacrifice | Exile { .. } => self.action == Sacrifice,
                Discard => self.action == Discard,
                Reveal | Tap => false,
            }
    }

    pub(crate) fn valid(&self) -> bool {
        use ChosenCostAction::Tap;
        if self.action == ChosenCostAction::EXILE_FROM_BATTLEFIELD
            || !matches!(self.fixed_count(), Some(1..))
            || self.another && self.action.takes_hand_cards()
            || self.random && self.action != ChosenCostAction::Discard
        {
            return false;
        }
        if let Some(power) = self.minimum_power {
            return power > 0
                && self.fixed_count() == Some(1)
                && self.action == Tap
                && self.another
                && self.filter == Pred::creatures();
        }
        cost_characteristic_predicate(&self.filter, self.action.takes_permanents())
    }
}
