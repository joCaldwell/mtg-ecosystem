//! CR 106.1, 106.4, 106.7: what one instruction adds. Every printed form is a
//! choice between lists of [`ManaOutput`], read as the instruction is applied.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use crate::{
    Color, is_false,
    kir::{self, PickedValue},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The most ways to make its mana that a production offers as whole bundles.
pub const MAX_MANA_BUNDLES: usize = 128;

/// CR 106.1a, 605.3b: the player who gets the mana chooses one of `options`
/// and gets everything it lists.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ManaProduction {
    pub options: Vec<Vec<ManaOutput>>,
    /// CR 614.15, 605.3b: a self-replacement changes the production before
    /// any mana is added. For CR 106.7 the same selection ignores costs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instead: Option<Box<ManaInstead>>,
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ManaInstead {
    pub condition: kir::Cond,
    pub production: ManaProduction,
}

/// `amount` mana of `colors`, read once as it is added (CR 608.2h). An
/// amount below zero is zero (CR 107.1b).
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ManaOutput {
    pub colors: ManaColors,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub amount: kir::Amount,
    pub split: ManaSplit,
}

fn one() -> kir::Amount {
    kir::Amount::fixed(1)
}

fn is_one(amount: &kir::Amount) -> bool {
    *amount == one()
}

/// How an amount is shared among an output's colors (CR 106.1a).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ManaSplit {
    /// The amount of every color or symbol listed.
    Each,
    /// The amount of one color.
    One,
    /// A color for each mana.
    Combination,
    /// A color for each mana, no two alike.
    Different,
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "from", rename_all = "snake_case", deny_unknown_fields)]
pub enum ManaColors {
    /// The printed symbols, repeats included.
    Listed { colors: Vec<Color> },
    /// CR 903.4: the colors in the recipient's commanders' identity.
    Commander {},
    /// CR 607.2d: the color the source keeps as the answer `of`. An ability
    /// read from its source has it bound ([`ManaProduction::bind_color`]).
    Chosen { of: kir::Ref },
    /// CR 106.1b, 106.12a, 605.4a: the types actually added by the
    /// production that triggered this ability.
    Produced {},
    /// CR 106.7: the types the lands of a set could produce. `colors_only`
    /// reads "any color" and excludes colorless.
    CouldProduce {
        lands: kir::SetExpr,
        #[serde(default, skip_serializing_if = "is_false")]
        colors_only: bool,
    },
    /// CR 105.2: the colors of the objects of a set, once each.
    Among { set: kir::SetExpr },
}

impl ManaColors {
    pub fn listed(&self) -> Option<&[Color]> {
        match self {
            Self::Listed { colors } => Some(colors),
            _ => None,
        }
    }
}

impl ManaOutput {
    pub fn listed(colors: impl Into<Vec<Color>>, amount: kir::Amount, split: ManaSplit) -> Self {
        Self {
            colors: ManaColors::Listed {
                colors: colors.into(),
            },
            amount,
            split,
        }
    }

    /// Whether its amount is what the activation's cost removed (CR 602.2b).
    pub fn reads_cost(&self) -> bool {
        matches!(
            self.amount,
            kir::Amount::Var {
                of: kir::Ref::Past {
                    of: kir::Past::Cost { .. },
                    role: kir::StepRole::Amount,
                    ..
                }
            }
        )
    }
}

/// Whether `amount` measures the permanent the activation's cost took.
fn measures_paid(amount: &kir::Amount) -> bool {
    match amount {
        kir::Amount::StatOf { object, .. } => matches!(
            object,
            kir::Ref::Past {
                of: kir::Past::Cost { .. },
                ..
            }
        ),
        kir::Amount::Times { of, .. } => measures_paid(of),
        kir::Amount::Sum { terms } => terms.iter().any(measures_paid),
        _ => false,
    }
}

impl ManaProduction {
    /// Whether how much it adds depends on what the cost will sacrifice.
    pub fn reads_paid_object(&self) -> bool {
        self.outputs().any(|output| measures_paid(&output.amount))
    }

    pub const COLORS: [Color; 5] = [Color::W, Color::U, Color::B, Color::R, Color::G];

    pub fn of(outputs: impl Into<Vec<ManaOutput>>) -> Self {
        Self {
            options: vec![outputs.into()],
            instead: None,
        }
    }

    /// These symbols.
    pub fn fixed(symbols: impl Into<Vec<Color>>) -> Self {
        Self::repeated(symbols, one())
    }

    /// These symbols, `amount` times.
    pub fn repeated(symbols: impl Into<Vec<Color>>, amount: kir::Amount) -> Self {
        Self::of([ManaOutput::listed(symbols, amount, ManaSplit::Each)])
    }

    /// `amount` mana of one of these colors.
    pub fn one_of(colors: impl Into<Vec<Color>>, amount: kir::Amount) -> Self {
        Self::of([ManaOutput::listed(colors, amount, ManaSplit::One)])
    }

    pub fn any_color() -> Self {
        Self::one_of(Self::COLORS, one())
    }

    /// The symbols it always adds, when nothing about them is read or chosen.
    pub fn symbols(&self) -> Option<&[Color]> {
        match (self.options.as_slice(), &self.instead) {
            ([outputs], None) => match outputs.as_slice() {
                [output] if output.split == ManaSplit::Each && is_one(&output.amount) => {
                    output.colors.listed()
                }
                _ => None,
            },
            _ => None,
        }
    }

    /// Itself, and what it is replaced by.
    pub fn branches(&self) -> impl Iterator<Item = &Self> {
        std::iter::successors(Some(self), |branch| {
            (branch.instead.as_ref()).map(|instead| &instead.production)
        })
    }

    /// Every output of every branch.
    pub fn outputs(&self) -> impl Iterator<Item = &ManaOutput> {
        self.branches()
            .flat_map(|branch| branch.options.iter().flatten())
    }

    pub fn conditions(&self) -> impl Iterator<Item = &kir::Cond> {
        self.branches()
            .filter_map(|branch| Some(&branch.instead.as_ref()?.condition))
    }

    /// Whether some output's colors are what lands could produce (CR 106.7).
    pub fn reads_lands(&self) -> bool {
        self.outputs()
            .any(|output| matches!(output.colors, ManaColors::CouldProduce { .. }))
    }

    /// Whether some output's colors are those of a set of objects.
    pub fn reads_colors(&self) -> bool {
        self.outputs()
            .any(|output| matches!(output.colors, ManaColors::Among { .. }))
    }

    /// The one output whose amount is what the activation's cost removed: how
    /// its paid counters become mana (CR 107.3a, 602.2b).
    pub fn paid_output(&self) -> Option<&ManaOutput> {
        self.outputs().find(|output| output.reads_cost())
    }

    /// Whether the production reads the source's entry color (CR 607.2d)
    /// and so needs [`Self::bind_color`] before use.
    pub fn reads_chosen_color(&self) -> bool {
        self.chosen_colors().next().is_some()
    }

    /// The answers its colors come from.
    pub fn chosen_colors(&self) -> impl Iterator<Item = &kir::Ref> {
        self.outputs().filter_map(|output| match &output.colors {
            ManaColors::Chosen { of } => Some(of),
            _ => None,
        })
    }

    /// Whether some amount counts objects with a value the source chose.
    pub fn counts_chosen(&self) -> bool {
        !self.counted_answers().is_empty()
    }

    /// The answers the filters of its amounts read, each with its kind.
    pub fn counted_answers(&self) -> Vec<(kir::Ref, kir::ValueKind)> {
        let mut read = vec![];
        for output in self.outputs() {
            if let kir::Amount::Count {
                set: kir::SetExpr::Matching { filter, .. },
            } = &output.amount
            {
                filter.answers_read(&mut read);
            }
        }
        read
    }

    /// CR 106.5: with no color chosen, that output has none and adds nothing.
    pub fn bind_color(&self, kept: impl Fn(u32) -> Option<PickedValue>) -> Self {
        let mut bound = self.clone();
        let mut branch = Some(&mut bound);
        while let Some(production) = branch {
            for output in production.options.iter_mut().flatten() {
                if let ManaColors::Chosen { of } = &output.colors {
                    let chosen = of.answer_link().and_then(&kept);
                    output.colors = ManaColors::Listed {
                        colors: chosen.and_then(|value| value.color()).into_iter().collect(),
                    };
                    output.split = ManaSplit::Each;
                }
            }
            branch = (production.instead.as_mut()).map(|instead| &mut instead.production);
        }
        bound
    }
}
