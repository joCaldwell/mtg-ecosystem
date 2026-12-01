//! CR 118.3, 601.2f–h, 602.2b, 605.3: terms of a cost.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt

use super::{
    CardKind, Color, FunctioningZone, ManaCost, Quantity, RemoveCounterCost, SacrificeFilter,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// CR 118.1, 701.9, 701.13, 701.21, 701.26. Discard takes an owned hand
/// card, exile takes an owned graveyard card, and tap and sacrifice take a
/// controlled battlefield permanent. Written tap also requires it untapped.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ChosenCostAction {
    Discard,
    ExileFromGraveyard,
    Sacrifice,
    Tap,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChosenObjectCost<F = SacrificeFilter> {
    pub action: ChosenCostAction,
    pub filter: F,
    #[schemars(range(min = 1))]
    pub count: u32,
    /// CR 702.122a: if set, choose any positive number with this total power.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minimum_power: Option<u32>,
    /// CR 109.1: "another" excludes the paying ability's source.
    pub another: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "subject", rename_all = "snake_case", deny_unknown_fields)]
pub enum ObjectCost<F = SacrificeFilter> {
    /// Only the exact incarnation whose ability is being activated.
    Source {
        action: ChosenCostAction,
    },
    Chosen(ChosenObjectCost<F>),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "term", rename_all = "snake_case", deny_unknown_fields)]
pub enum CostTerm<M = ManaCost, A = Quantity, F = SacrificeFilter> {
    /// CR 601.2b,f: the printed base, before announcements and cost changes.
    Mana {
        cost: M,
    },
    /// CR 107.5, 302.6: a tap symbol uses its own activation permission.
    TapSource,
    Object {
        cost: ObjectCost<F>,
    },
    /// CR 119.4: a life payment, settled as loss of life.
    PayLife {
        amount: A,
    },
    /// CR 122.1: remove a positive fixed quantity from the source.
    RemoveSourceCounters {
        cost: RemoveCounterCost,
    },
    /// CR 606.4: add or remove the printed loyalty from the source.
    Loyalty {
        change: Quantity,
    },
}

impl<M, A, F> CostTerm<M, A, F> {
    pub fn chosen_object(&self) -> Option<&ChosenObjectCost<F>> {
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
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(transparent)]
pub struct ActivationCost(pub Vec<CostTerm>);

impl ActivationCost {
    pub fn mana_only(&self) -> Option<&ManaCost> {
        match self.0.as_slice() {
            [CostTerm::Mana { cost }] => Some(cost),
            _ => None,
        }
    }

    /// A finite activation has at most one term for each payment slot.
    /// CR 601.2h: a source and a selected cohort have separate subject slots.
    pub(crate) fn validate_terms(&self, zone: FunctioningZone, immediate: bool) -> bool {
        if self.0.is_empty() {
            return false;
        }
        let battlefield = zone == FunctioningZone::Battlefield;
        let mut seen = [false; 7];
        for term in &self.0 {
            let (slot, valid) = match term {
                CostTerm::Mana { cost } => (
                    0,
                    !cost.generic.is_negative() && !cost.colored.contains(&Color::C),
                ),
                CostTerm::TapSource => (1, battlefield),
                CostTerm::Object {
                    cost: ObjectCost::Source { action },
                } => (
                    2,
                    match action {
                        ChosenCostAction::Discard => zone == FunctioningZone::Hand,
                        ChosenCostAction::ExileFromGraveyard => zone == FunctioningZone::Graveyard,
                        ChosenCostAction::Sacrifice => battlefield,
                        ChosenCostAction::Tap => false,
                    },
                ),
                CostTerm::Object {
                    cost: ObjectCost::Chosen(cost),
                } => (3, battlefield && cost.valid()),
                CostTerm::PayLife { amount } => (4, *amount > Quantity::zero()),
                CostTerm::RemoveSourceCounters { cost } => (5, battlefield && cost.valid()),
                CostTerm::Loyalty { .. } => (6, battlefield && !immediate && self.0.len() == 1),
            };
            if !valid || std::mem::replace(&mut seen[slot], true) {
                return false;
            }
        }
        // The current selection frames bind one cohort. If one cost also
        // consumes its source, a chosen permanent may not consume it too.
        !self.chosen().is_some_and(|cost| {
            cost.action == ChosenCostAction::Sacrifice
                && self.has_source_object_cost(ChosenCostAction::Sacrifice)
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

    pub fn chosen(&self) -> Option<&ChosenObjectCost> {
        self.0.iter().find_map(CostTerm::chosen_object)
    }

    pub fn life(&self) -> Option<&Quantity> {
        self.0.iter().find_map(CostTerm::life)
    }

    pub fn removed_counters(&self) -> Option<&RemoveCounterCost> {
        self.0.iter().find_map(|term| match term {
            CostTerm::RemoveSourceCounters { cost } => Some(cost),
            _ => None,
        })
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

impl ChosenObjectCost {
    pub(crate) fn valid(&self) -> bool {
        use ChosenCostAction::{Discard, ExileFromGraveyard, Sacrifice, Tap};
        let f = &self.filter;
        if self.count == 0 || self.another && self.action == Discard {
            return false;
        }
        if self.action == Sacrifice {
            return self.minimum_power.is_none() && sacrifice_filter(f);
        }
        f.token.is_none()
            && f.colors.is_empty()
            && self.minimum_power.is_none_or(|n| {
                n > 0
                    && self.count == 1
                    && self.action == Tap
                    && self.another
                    && f.types == [CardKind::Creature]
                    && f.subtypes.is_empty()
            })
            && match (f.types.as_slice(), f.subtypes.as_slice()) {
                ([], []) => true,
                ([CardKind::Instant | CardKind::Sorcery], []) => self.action != Tap,
                ([_], []) => true,
                ([], [name]) => {
                    self.action != Discard
                        && !name.is_empty()
                        && name.chars().all(|c| c.is_ascii_alphabetic() || c == '-')
                }
                ([CardKind::Artifact, CardKind::Creature], []) => self.action == Tap,
                _ => false,
            }
            && (self.action != ExileFromGraveyard || self.minimum_power.is_none())
    }
}

/// CR 701.21a: the runtime offers every controlled permanent whose derived
/// types include one of `types` and whose subtypes include every listed
/// subtype. The row admits one or more distinct permanent types, or exactly
/// one subtype.
pub(crate) fn sacrifice_filter(f: &SacrificeFilter) -> bool {
    let types_ok = f.types.iter().all(|k| {
        matches!(
            k,
            CardKind::Creature | CardKind::Artifact | CardKind::Enchantment | CardKind::Land
        )
    }) && f
        .types
        .iter()
        .enumerate()
        .all(|(n, k)| !f.types[..n].contains(k));
    let subtype_ok =
        |s: &String| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphabetic() || c == '-');
    // CR 105.1-105.2: at most one color, never colorless. No printed
    // sacrifice cost conjoins colors ("a black and red creature"), so more
    // than one is rejected rather than given an unwitnessed reading.
    let colors_ok = f.colors.len() <= 1 && f.colors.iter().all(|c| *c != Color::C);
    types_ok
        && colors_ok
        && match f.subtypes.as_slice() {
            // CR 110.1: "a permanent" names any controlled permanent.
            [] => true,
            // A subtype alone or with the type it belongs to ("a Cleric
            // creature"); a subtype conjoined with a union is not printed.
            [subtype] => f.types.len() <= 1 && subtype_ok(subtype),
            _ => false,
        }
}
