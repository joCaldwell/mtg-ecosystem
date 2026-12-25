//! CR 106.1a, 605.3b, 608.2h: a production with its colors and amounts read,
//! what its recipient chooses about it, and the mana each answer adds. The
//! rules and the planners that read a player's view share it.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::kir::Amount;
use mtg_contracts::{
    Color, MAX_MANA_BUNDLES, ManaColors, ManaOutput, ManaProduction, ManaSplit, Quantity,
};
use serde::Serialize;
use std::collections::BTreeSet;

/// Mana by color, in the order it is listed.
pub type Units = Vec<(Color, Quantity)>;

/// One [`ManaOutput`] with something to add.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManaPart {
    pub colors: Vec<Color>,
    pub amount: Quantity,
    pub split: ManaSplit,
}

/// The options that add something; none when nothing can be added.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ManaMade(pub Vec<Vec<ManaPart>>);

/// What the recipient is asked before the mana is added (CR 605.3b, 608.2d).
#[mtg_de::via_value]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "ask", rename_all = "snake_case", deny_unknown_fields)]
pub enum ManaQuestion {
    /// There is one way to add it, or none.
    Nothing { units: Units },
    /// Each answer adds this much of its own color.
    Color { choices: Units },
    /// The answers add different lists of mana.
    Bundle { bundles: Vec<Vec<Color>> },
    /// `total` mana shared among `colors`.
    Split { colors: Vec<Color>, total: Quantity },
}

fn push(units: &mut Units, color: Color, amount: &Quantity) {
    match units.iter_mut().find(|(kind, _)| *kind == color) {
        Some((_, sum)) => sum.add(amount),
        None => units.push((color, amount.clone())),
    }
}

/// `units` symbol by symbol; none past `limit` symbols.
fn symbols(units: &Units, limit: usize) -> Option<Vec<Color>> {
    let mut out = vec![];
    for (color, amount) in units {
        let amount = amount.to_usize().filter(|n| *n <= limit - out.len())?;
        out.extend(std::iter::repeat_n(*color, amount));
    }
    Some(out)
}

/// CR 106.1a: each way to pick `count` of `colors`, in color order, with or
/// without repeats; none when there are more than `limit`.
fn picks(colors: &[Color], count: usize, repeats: bool, limit: usize) -> Option<Vec<Vec<Color>>> {
    fn collect(
        colors: &[Color],
        left: usize,
        repeats: bool,
        split: &mut Vec<Color>,
        out: &mut Vec<Vec<Color>>,
        limit: usize,
    ) -> bool {
        if left == 0 {
            out.push(split.clone());
            return out.len() <= limit;
        }
        for (i, &color) in colors.iter().enumerate() {
            split.push(color);
            let rest = &colors[if repeats { i } else { i + 1 }..];
            let more = collect(rest, left - 1, repeats, split, out, limit);
            split.pop();
            if !more {
                return false;
            }
        }
        true
    }
    let mut out = vec![];
    collect(colors, count, repeats, &mut vec![], &mut out, limit).then_some(out)
}

/// `symbols` as amounts of each color.
fn units_of(symbols: &[Color]) -> Units {
    let mut units = vec![];
    symbols
        .iter()
        .for_each(|color| push(&mut units, *color, &1.into()));
    units
}

fn total(units: &Units) -> Quantity {
    let mut total = Quantity::zero();
    units.iter().for_each(|(_, amount)| total.add(amount));
    total
}

impl ManaQuestion {
    /// The amount every answer adds; none when they differ.
    pub fn amount(&self) -> Option<Quantity> {
        let same = |totals: Vec<Quantity>| {
            let first = totals.first()?.clone();
            totals.iter().all(|total| *total == first).then_some(first)
        };
        match self {
            Self::Nothing { units } => Some(total(units)),
            Self::Color { choices } => same(choices.iter().map(|(_, n)| n.clone()).collect()),
            Self::Bundle { bundles } => same(
                (bundles.iter())
                    .map(|bundle| Quantity::from(bundle.len() as i64))
                    .collect(),
            ),
            Self::Split { total, .. } => Some(total.clone()),
        }
    }

    pub fn of_color(&self, color: Color) -> Option<Units> {
        match self {
            Self::Color { choices } => {
                let choice = choices.iter().find(|(kind, _)| *kind == color)?;
                Some(vec![choice.clone()])
            }
            _ => None,
        }
    }

    /// The answer that `symbols` names, one symbol for each mana.
    pub fn named(&self, symbols: &[Color]) -> Option<Units> {
        match self {
            Self::Nothing { .. } => None,
            Self::Color { .. } => {
                let color = *symbols.first()?;
                (symbols.iter().all(|c| *c == color)).then(|| self.of_color(color))?
            }
            Self::Bundle { bundles } => {
                (bundles.iter().any(|bundle| bundle == symbols)).then(|| units_of(symbols))
            }
            Self::Split { colors, total } => (Quantity::from(symbols.len() as i64) == *total
                && symbols.iter().all(|color| colors.contains(color)))
            .then(|| units_of(symbols)),
        }
    }
}

impl ManaPart {
    /// Each way to add this part.
    fn ways(&self, limit: usize) -> Option<Vec<Units>> {
        let picked = |count: usize, repeats| {
            let picks = picks(&self.colors, count, repeats, limit)?;
            Some(
                (picks.into_iter())
                    .map(|colors| units_of(&colors))
                    .collect(),
            )
        };
        match self.split {
            ManaSplit::Each => {
                let mut units = vec![];
                for color in &self.colors {
                    push(&mut units, *color, &self.amount);
                }
                Some(vec![units])
            }
            ManaSplit::One => Some(
                (self.colors.iter())
                    .map(|color| vec![(*color, self.amount.clone())])
                    .collect(),
            ),
            ManaSplit::Combination => picked(self.amount.to_usize().filter(|n| *n <= limit)?, true),
            // CR 106.1a: there are no more colors than these to differ in.
            ManaSplit::Different => {
                let most = Quantity::from(self.colors.len() as i64);
                picked(self.amount.clone().min(most).to_usize()?, false)
            }
        }
    }

    fn total(&self) -> Quantity {
        let mut total = self.amount.clone();
        match self.split {
            ManaSplit::Each => total.multiply(&Quantity::from(self.colors.len() as i64)),
            ManaSplit::Different => {
                total = total.min(Quantity::from(self.colors.len() as i64));
            }
            ManaSplit::One | ManaSplit::Combination => {}
        }
        total
    }
}

impl ManaMade {
    /// Reads the options of one branch of a production.
    pub fn read<E>(
        branch: &ManaProduction,
        mut colors: impl FnMut(&ManaColors) -> Result<Vec<Color>, E>,
        mut amount: impl FnMut(&Amount) -> Result<Quantity, E>,
    ) -> Result<Self, E> {
        let mut part = |output: &ManaOutput| {
            let amount = match output.amount.as_fixed() {
                Some(amount) => amount.clone(),
                None => amount(&output.amount)?,
            };
            // CR 107.1b: less than none is none.
            if amount <= Quantity::zero() {
                return Ok(None);
            }
            let colors = colors(&output.colors)?;
            Ok((!colors.is_empty()).then_some(ManaPart {
                colors,
                amount,
                split: output.split,
            }))
        };
        let mut options = vec![];
        for option in &branch.options {
            let mut parts = vec![];
            for output in option {
                parts.extend(part(output)?);
            }
            if !parts.is_empty() {
                options.push(parts);
            }
        }
        Ok(Self(options))
    }

    /// Every type it can add, in the order listed.
    pub fn colors(&self) -> Vec<Color> {
        let mut seen = BTreeSet::new();
        (self.0.iter().flatten())
            .flat_map(|part| part.colors.iter().copied())
            .filter(|color| seen.insert(*color))
            .collect()
    }

    /// The most mana any option adds.
    pub fn most(&self) -> Quantity {
        let total = |parts: &Vec<ManaPart>| {
            let mut sum = Quantity::zero();
            parts.iter().for_each(|part| sum.add(&part.total()));
            sum
        };
        self.0.iter().map(total).max().unwrap_or_default()
    }

    /// The colors and count of a split no list of bundles needs to name.
    fn split(&self) -> Option<(&Vec<Color>, &Quantity)> {
        match self.0.as_slice() {
            [parts] => match parts.as_slice() {
                [part] if part.split == ManaSplit::Combination && part.colors.len() > 1 => {
                    Some((&part.colors, &part.amount))
                }
                _ => None,
            },
            _ => None,
        }
    }

    /// Each different way to add the mana, none when there are more than `limit`.
    pub fn ways(&self, limit: usize) -> Option<Vec<Units>> {
        let mut all: Vec<Units> = vec![];
        for parts in &self.0 {
            let mut ways = vec![vec![]];
            for part in parts {
                let mut longer = vec![];
                for way in &ways {
                    for more in part.ways(limit)? {
                        let mut way: Units = Units::clone(way);
                        more.iter()
                            .for_each(|(color, amount)| push(&mut way, *color, amount));
                        longer.push(way);
                    }
                }
                if longer.len() > limit {
                    return None;
                }
                ways = longer;
            }
            for way in ways {
                let same = |other: &Units| {
                    other.len() == way.len() && other.iter().all(|unit| way.contains(unit))
                };
                if !all.iter().any(same) {
                    all.push(way);
                }
            }
        }
        (all.len() <= limit).then_some(all)
    }

    pub fn question(&self) -> Result<ManaQuestion, String> {
        if let Some((colors, total)) = self.split() {
            return Ok(ManaQuestion::Split {
                colors: colors.clone(),
                total: total.clone(),
            });
        }
        let mut ways = (self.ways(MAX_MANA_BUNDLES)).ok_or("too many ways to add mana")?;
        if ways.len() < 2 {
            return Ok(ManaQuestion::Nothing {
                units: ways.pop().unwrap_or_default(),
            });
        }
        let mut seen = BTreeSet::new();
        if (ways.iter()).all(|way| way.len() == 1 && seen.insert(way[0].0)) {
            return Ok(ManaQuestion::Color {
                choices: ways.concat(),
            });
        }
        let bundle = |mut way: Units| {
            way.sort();
            symbols(&way, MAX_LISTED_MANA).ok_or("a mana bundle is too large to list")
        };
        Ok(ManaQuestion::Bundle {
            bundles: ways.into_iter().map(bundle).collect::<Result<_, _>>()?,
        })
    }

    /// Each answer's mana, symbol by symbol, in the order the question lists
    /// them, one empty list when nothing is added; none when there are more
    /// than `limit` or one is past [`MAX_LISTED_MANA`].
    pub fn outputs(&self, limit: usize) -> Option<Vec<Vec<Color>>> {
        let mut ways = self.ways(limit)?;
        if ways.is_empty() {
            ways.push(vec![]);
        }
        let bundles = ways.len() > 1 && ways.iter().any(|way| way.len() > 1);
        (ways.into_iter())
            .map(|mut way| {
                if bundles {
                    way.sort();
                }
                symbols(&way, MAX_LISTED_MANA)
            })
            .collect()
    }
}

/// The most mana that is ever listed symbol by symbol. Only for memory: no
/// board's amount may be lost to it.
pub const MAX_LISTED_MANA: usize = 4096;
