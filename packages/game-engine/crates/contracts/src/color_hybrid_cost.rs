//! Ordered choices for printed two-color hybrid, monocolored hybrid and
//! single-color Phyrexian symbols.
//! CR 107.4e-f, 119.4, 202.3d/f, 601.2b and 601.2f–h.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub enum HybridPayment {
    #[serde(rename = "pay_two_life")]
    PayTwoLife,
    /// CR 107.4e: the `{2}` half of a monocolored hybrid symbol `{2/C}`.
    #[serde(rename = "pay_two_generic")]
    PayTwoGeneric,
    #[serde(untagged)]
    Mana(Color),
}

impl HybridPayment {
    pub fn color(self) -> Option<Color> {
        match self {
            Self::Mana(color) => Some(color),
            Self::PayTwoLife | Self::PayTwoGeneric => None,
        }
    }

    /// CR 601.2f: add this announced payment's mana to a total cost; a
    /// 2-life payment adds none.
    pub fn add_to(self, cost: &mut ManaCost) {
        match self {
            Self::Mana(color) => cost.colored.push(color),
            Self::PayTwoGeneric => cost.generic.add(&Quantity::from(2)),
            Self::PayTwoLife => {}
        }
    }
}

impl ColorHybridSymbol {
    /// CR 107.4f: colored mana or two life.
    pub fn is_phyrexian(&self) -> bool {
        self.colors.contains(&HybridPayment::PayTwoLife)
    }

    /// CR 202.3f-g: a hybrid symbol counts its largest component and a
    /// Phyrexian symbol counts one.
    pub fn mana_value(&self) -> Quantity {
        Quantity::from(if self.colors.contains(&HybridPayment::PayTwoGeneric) {
            2
        } else {
            1
        })
    }
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ColorHybridSymbol {
    /// Its two ways to pay, or the three of `{G/U/P}`.
    pub colors: Vec<HybridPayment>,
}

/// CR 601.2b: one announcement of a cost's hybrid and Phyrexian symbols:
/// the mana and life it adds, and a per-symbol choice that announces it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HybridOutcome {
    pub payments: Vec<HybridPayment>,
    pub cost: ManaCost,
    pub life: Quantity,
}

impl HybridOutcome {
    /// The total that announcing `payments`, one per symbol, adds.
    pub fn of(payments: Vec<HybridPayment>) -> Self {
        let mut cost = ManaCost::default();
        for payment in &payments {
            payment.add_to(&mut cost);
        }
        let lives = payments.iter().filter(|p| **p == HybridPayment::PayTwoLife);
        let life = Quantity::from(2 * lives.count() as i64);
        Self {
            payments,
            cost,
            life,
        }
    }

    /// Whether this is the announcement of `cost` and `life`, in any pip order.
    pub fn announces(&self, cost: &ManaCost, life: &Quantity) -> bool {
        let sorted = |c: &ManaCost| {
            let mut pips = c.colored.clone();
            pips.sort_unstable();
            pips
        };
        &self.life == life
            && self.cost.generic == cost.generic
            && sorted(&self.cost) == sorted(cost)
    }
}

impl ColorHybridSymbol {
    /// The most distinct announcements one cost may offer (printed costs
    /// reach 32).
    pub const MAX_OUTCOMES: usize = 64;
}

/// CR 601.2b, 107.4e-f: the distinct nonhybrid-equivalent announcements of
/// `symbols`, each printed symbol's first half first. A player announces
/// only the total, so copies of one symbol give counts, not orders, and
/// within a copy group the earlier symbols take the earlier half.
pub fn hybrid_outcomes(symbols: &[ColorHybridSymbol]) -> Result<Vec<HybridOutcome>, String> {
    let mut groups: Vec<(ColorHybridSymbol, Vec<usize>)> = vec![];
    for (index, symbol) in symbols.iter().enumerate() {
        match groups.iter_mut().find(|(s, _)| s == symbol) {
            Some((_, members)) => members.push(index),
            None => groups.push((symbol.clone(), vec![index])),
        }
    }
    // By group, the way each of its symbols is paid, never an earlier way
    // than that of the symbol before it.
    let mut ways: Vec<_> = (groups.iter())
        .map(|(_, members)| vec![0; members.len()])
        .collect();
    let mut outcomes: Vec<HybridOutcome> = vec![];
    loop {
        let mut payments = vec![HybridPayment::PayTwoLife; symbols.len()];
        for ((symbol, members), ways) in groups.iter().zip(&ways) {
            for (index, way) in members.iter().zip(ways) {
                payments[*index] = symbol.colors[*way];
            }
        }
        let outcome = HybridOutcome::of(payments);
        if outcomes
            .iter()
            .all(|o| !o.announces(&outcome.cost, &outcome.life))
        {
            outcomes.push(outcome);
        }
        if outcomes.len() > ColorHybridSymbol::MAX_OUTCOMES {
            return Err("too many hybrid announcements".into());
        }
        // The next announcement, last group fastest.
        let next = (0..groups.len()).rev().find_map(|group| {
            let last = groups[group].0.colors.len() - 1;
            let at = ways[group].iter().rposition(|way| *way < last)?;
            Some((group, at))
        });
        let Some((group, at)) = next else {
            return Ok(outcomes);
        };
        let way = ways[group][at] + 1;
        ways[group][at..].fill(way);
        ways[group + 1..].iter_mut().for_each(|ways| ways.fill(0));
    }
}

/// CR 107.4e, 601.2f, 602.2b: each all-mana announcement of `symbols` with
/// the mana cost it fixes on top of `base`, in candidate order; no symbols
/// leave `base` alone. Life and `{2}` halves are left to the seat.
pub fn mana_announcements(
    base: Option<&ManaCost>,
    symbols: &[ColorHybridSymbol],
) -> Vec<(Option<ManaCost>, Vec<HybridPayment>)> {
    let mut costs = vec![(base.cloned(), vec![])];
    for symbol in symbols {
        costs = costs
            .into_iter()
            .flat_map(|(cost, chosen)| {
                symbol.colors.iter().filter_map(move |payment| {
                    let mut cost = cost.clone().unwrap_or_default();
                    cost.colored.push(payment.color()?);
                    let mut chosen = chosen.clone();
                    chosen.push(*payment);
                    Some((Some(cost), chosen))
                })
            })
            .collect();
    }
    costs
}

pub fn color_hybrid_cost(text: &str) -> Option<(ManaCost, Vec<ColorHybridSymbol>)> {
    ordinary_cost(text).filter(|(_, hybrid)| !hybrid.is_empty())
}

pub(super) fn ordinary_cost(text: &str) -> Option<(ManaCost, Vec<ColorHybridSymbol>)> {
    fn color(symbol: &str) -> Option<Color> {
        match symbol {
            "W" => Some(Color::W),
            "U" => Some(Color::U),
            "B" => Some(Color::B),
            "R" => Some(Color::R),
            "G" => Some(Color::G),
            "C" => Some(Color::C),
            _ => None,
        }
    }
    let mut rest = text;
    let mut first = true;
    let mut base = ManaCost::default();
    let mut hybrid = vec![];
    while !rest.is_empty() {
        let (symbol, tail) = rest.strip_prefix('{')?.split_once('}')?;
        if let Some((a, b)) = symbol.split_once('/') {
            // CR 107.4e: `{2/C}` is paid with one mana of its color or {2}.
            if a == "2" {
                let b = color(b).filter(|b| *b != Color::C)?;
                hybrid.push(ColorHybridSymbol {
                    colors: vec![HybridPayment::Mana(b), HybridPayment::PayTwoGeneric],
                });
                rest = tail;
                first = false;
                continue;
            }
            let a = color(a)?;
            if a == Color::C {
                return None;
            }
            let mut colors = vec![HybridPayment::Mana(a)];
            // CR 107.4f: `{G/U/P}` is paid with either color or 2 life.
            let (b, life) = match b.split_once('/') {
                Some((b, "P")) => (Some(b), true),
                Some(_) => return None,
                None if b == "P" => (None, true),
                None => (Some(b), false),
            };
            if let Some(b) = b {
                let b = color(b).filter(|b| ![a, Color::C].contains(b))?;
                colors.push(HybridPayment::Mana(b));
            }
            if life {
                colors.push(HybridPayment::PayTwoLife);
            }
            hybrid.push(ColorHybridSymbol { colors });
        } else if let Some(c) = color(symbol) {
            base.colored.push(c);
        } else if symbol == "S" {
            base.add_part(ManaPart::snow());
        } else if first && !symbol.is_empty() && symbol.bytes().all(|b| b.is_ascii_digit()) {
            base.generic = symbol.parse().ok()?;
            if base.generic.to_string() != symbol {
                return None;
            }
        } else {
            return None;
        }
        rest = tail;
        first = false;
    }
    Some((base, hybrid))
}
