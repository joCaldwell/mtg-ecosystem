//! CR 106.6: the production rule remains with a mana unit until spent or lost.
//! Purchase predicates cover spells, activated abilities and resolution
//! payments (CR 601.2h, 602.2b, 608.2d). They share the KIR characteristic
//! atoms and linked creature-type choice (CR 205, 607.2d). A spend effect
//! can prohibit countering the paid spell (CR 101.2, 701.6), or carry the
//! delayed trigger its mana ability created (CR 106.6, 603.7a, 603.7e), or
//! make the permanent the paid spell becomes enter with additional counters
//! (CR 106.6, 614.1c).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use crate::kir::{Amount, Atom, CounterKind, CreatureType, HistoryQuery, Pred};
use std::collections::BTreeMap;

/// CR 106.6: permissions form a disjunction over purchases. A spend effect
/// applies to the paid spell only when this exact unit pays part of its cost.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ManaUnitRule {
    pub permit: Vec<ManaSpendPermit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_spend: Option<ManaSpendEffect>,
}

/// CR 601.2h, 602.2b, 608.2d: purchases whose cost a mana unit can pay.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "purchase", rename_all = "snake_case", deny_unknown_fields)]
pub enum ManaSpendPermit {
    Spell {
        filter: Pred,
    },
    Activation {
        source: Pred,
        battlefield: bool,
    },
    Resolution {},
    /// CR 106.6, 107.3: any cost whose symbols include {X}, whatever it
    /// pays for.
    CostContainsX {},
}

/// CR 106.6, 101.2: an effect on the spell the unit was spent to cast.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "effect", rename_all = "snake_case", deny_unknown_fields)]
pub enum ManaSpendEffect {
    CannotBeCountered {
        spell: Pred,
    },
    /// CR 106.6, 603.7a: the one-unit mana ability created a delayed
    /// triggered ability, "when that mana is spent …". `ability` indexes the
    /// producing face's triggered abilities; that ability's
    /// [`crate::kir::EventPattern::ManaSpent`] states the purchase. `origin` is the
    /// producing object, bound as the mana is added: the trigger's source
    /// (CR 603.7e).
    Trigger {
        ability: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        origin: Option<ManaOrigin>,
    },
    /// CR 106.6, 614.1c, 614.12: the permanent the paid spell becomes enters
    /// with `amount` additional counters of `kind`, once per unit spent
    /// (CR 106.6a). `amount` stays unevaluated until that permanent enters
    /// and is read with it as Source; see [`ManaUnitRule::entry_amount`].
    /// `spell` alone may name "your commander" (`CommanderOf`, CR 903.3d),
    /// tested on the spell's card.
    EntryCounters {
        spell: Pred,
        kind: CounterKind,
        amount: Amount,
    },
}

/// CR 603.7e: the object whose mana ability produced a unit.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct ManaOrigin {
    pub card: u32,
    pub incarnation: u32,
    #[serde(default, skip_serializing_if = "CardFace::is_front")]
    pub face: CardFace,
}

impl ManaUnitRule {
    pub fn new(mut permit: Vec<ManaSpendPermit>, mut on_spend: Option<ManaSpendEffect>) -> Self {
        for purchase in &mut permit {
            match purchase {
                ManaSpendPermit::Spell { filter } => normalize(filter),
                ManaSpendPermit::Activation { source, .. } => normalize(source),
                ManaSpendPermit::Resolution {} | ManaSpendPermit::CostContainsX {} => (),
            }
        }
        if let Some(
            ManaSpendEffect::CannotBeCountered { spell }
            | ManaSpendEffect::EntryCounters { spell, .. },
        ) = &mut on_spend
        {
            normalize(spell);
        }
        permit.sort_unstable();
        permit.dedup();
        Self { permit, on_spend }
    }

    pub fn valid_production(&self) -> bool {
        self.valid(true)
    }

    pub fn valid_bucket(&self) -> bool {
        self.valid(false)
    }

    fn valid(&self, linked: bool) -> bool {
        // A compiled rule names no producer; a pooled unit names its own.
        let origin = match &self.on_spend {
            Some(ManaSpendEffect::Trigger { origin, .. }) => origin.is_some() != linked,
            _ => true,
        };
        let entry = match &self.on_spend {
            Some(ManaSpendEffect::EntryCounters { spell, amount, .. }) => {
                valid_predicate_at(spell, linked, true) && Self::entry_amount(amount)
            }
            _ => true,
        };
        origin
            && entry
            && !self.permit.is_empty()
            && self.permit.windows(2).all(|pair| pair[0] < pair[1])
            && self.predicates().all(|pred| valid_predicate(pred, linked))
    }

    /// CR 106.6, 903.8: the amounts an entry-counter rider carries: a fixed
    /// positive count, or how many times the entering permanent's card has
    /// been cast from the command zone this game.
    pub fn entry_amount(amount: &Amount) -> bool {
        match amount {
            Amount::Fixed { value } => *value > Quantity::zero(),
            Amount::History { query } => **query == HistoryQuery::source_command_casts(),
            _ => false,
        }
    }

    /// CR 106.6, 106.6a, 903.3d: the counters this unit adds to the spell it
    /// pays for. `commander` says whether that spell is a commander its
    /// caster owns.
    pub fn entry_counters(
        &self,
        facts: &Characteristics,
        commander: bool,
    ) -> Option<(&CounterKind, &Amount)> {
        match &self.on_spend {
            Some(ManaSpendEffect::EntryCounters {
                spell,
                kind,
                amount,
            }) if self.permits_spell(facts) && matches_spell(spell, facts, commander) => {
                Some((kind, amount))
            }
            _ => None,
        }
    }

    fn predicates(&self) -> impl Iterator<Item = &Pred> {
        self.permit
            .iter()
            .filter_map(|purchase| match purchase {
                ManaSpendPermit::Spell { filter } => Some(filter),
                ManaSpendPermit::Activation { source, .. } => Some(source),
                ManaSpendPermit::Resolution {} | ManaSpendPermit::CostContainsX {} => None,
            })
            .chain(self.on_spend.iter().filter_map(|effect| match effect {
                ManaSpendEffect::CannotBeCountered { spell } => Some(spell),
                ManaSpendEffect::Trigger { .. } | ManaSpendEffect::EntryCounters { .. } => None,
            }))
    }

    pub fn reads_creature_type_choice(&self) -> bool {
        self.predicates().any(reads_choice)
    }

    /// CR 607.2d, 106.6: the producing source's choice travels with the mana.
    pub fn bind_creature_type(mut self, kind: Option<CreatureType>) -> Self {
        if !self.reads_creature_type_choice() {
            return self;
        }
        for purchase in &mut self.permit {
            match purchase {
                ManaSpendPermit::Spell { filter } => bind_choice(filter, kind),
                ManaSpendPermit::Activation { source, .. } => bind_choice(source, kind),
                ManaSpendPermit::Resolution {} | ManaSpendPermit::CostContainsX {} => (),
            }
        }
        if let Some(
            ManaSpendEffect::CannotBeCountered { spell }
            | ManaSpendEffect::EntryCounters { spell, .. },
        ) = &mut self.on_spend
        {
            bind_choice(spell, kind);
        }
        Self::new(self.permit, self.on_spend)
    }

    /// CR 603.7e: the unit's delayed trigger names the object that added it.
    pub fn bind_origin(mut self, producer: ManaOrigin) -> Self {
        if let Some(ManaSpendEffect::Trigger { origin, .. }) = &mut self.on_spend {
            *origin = Some(producer);
        }
        self
    }

    /// CR 603.7a: the delayed trigger each spent unit of this rule carries.
    pub fn spend_trigger(&self) -> Option<(u32, ManaOrigin)> {
        match &self.on_spend {
            Some(ManaSpendEffect::Trigger {
                ability,
                origin: Some(origin),
            }) => Some((*ability, *origin)),
            _ => None,
        }
    }

    pub fn permits_spell(&self, spell: &Characteristics) -> bool {
        self.permit.iter().any(|purchase| {
            matches!(purchase, ManaSpendPermit::Spell { filter } if matches(filter, spell))
        })
    }

    pub fn permits_activation(
        &self,
        facts: Option<&Characteristics>,
        on_battlefield: bool,
    ) -> bool {
        self.permit.iter().any(|purchase| match purchase {
            ManaSpendPermit::Activation {
                source,
                battlefield,
            } => {
                (!battlefield || on_battlefield)
                    && (source.is_empty() || facts.is_some_and(|facts| matches(source, facts)))
            }
            _ => false,
        })
    }

    pub fn permits_resolution_payment(&self) -> bool {
        self.permit.contains(&ManaSpendPermit::Resolution {})
    }

    pub fn permits_cost_with_x(&self) -> bool {
        self.permit.contains(&ManaSpendPermit::CostContainsX {})
    }

    pub fn prevents_countering(&self, facts: &Characteristics) -> bool {
        self.permits_spell(facts)
            && matches!(&self.on_spend,
                Some(ManaSpendEffect::CannotBeCountered { spell }) if matches(spell, facts))
    }
}

fn matches(pred: &Pred, facts: &Characteristics) -> bool {
    pred.0.iter().all(|atom| match atom {
        Atom::AnyOf { alternatives } => alternatives.iter().any(|pred| matches(pred, facts)),
        atom => atom.matches_characteristics(facts) == Some(true),
    })
}

/// CR 903.3d: "cast your commander" tests the spell's card; every other
/// atom reads characteristics.
fn matches_spell(pred: &Pred, facts: &Characteristics, commander: bool) -> bool {
    pred.0.iter().all(|atom| match atom {
        Atom::CommanderOf { player } if player.is_you() => commander,
        Atom::AnyOf { alternatives } => alternatives
            .iter()
            .any(|pred| matches_spell(pred, facts, commander)),
        atom => atom.matches_characteristics(facts) == Some(true),
    })
}

fn normalize(pred: &mut Pred) {
    for atom in &mut pred.0 {
        match atom {
            Atom::AnyOf { alternatives } => {
                alternatives.iter_mut().for_each(normalize);
                alternatives.sort_unstable();
                alternatives.dedup();
            }
            Atom::AnyType { kinds } => {
                kinds.sort_unstable();
                kinds.dedup();
            }
            _ => (),
        }
    }
    pred.0.sort_unstable();
    pred.0.dedup();
}

fn valid_predicate(pred: &Pred, linked: bool) -> bool {
    valid_predicate_at(pred, linked, false)
}

/// `commander`: the predicate is an entry-counter rider's spell test, the
/// only one that reads designation (CR 903.3d).
fn valid_predicate_at(pred: &Pred, linked: bool, commander: bool) -> bool {
    pred.0.windows(2).all(|pair| pair[0] < pair[1])
        && pred.0.iter().all(|atom| match atom {
            Atom::AnyOf { alternatives } => {
                (!linked || !alternatives.is_empty())
                    && alternatives.windows(2).all(|pair| pair[0] < pair[1])
                    && alternatives
                        .iter()
                        .all(|pred| valid_predicate_at(pred, linked, commander))
            }
            Atom::AnyType { kinds } => {
                !kinds.is_empty() && kinds.windows(2).all(|pair| pair[0] < pair[1])
            }
            Atom::Subtype { subtype } | Atom::NotSubtype { subtype } => !subtype.is_empty(),
            Atom::Color { color } | Atom::NotColor { color } => *color != Color::C,
            Atom::Type { .. }
            | Atom::NotType { .. }
            | Atom::Legendary
            | Atom::NotLegendary
            | Atom::Basic
            | Atom::NotBasic
            | Atom::ManaCostX {} => true,
            Atom::SourceChosenCreatureType {} => linked,
            Atom::CommanderOf { player } => commander && player.is_you(),
            _ => false,
        })
}

fn reads_choice(pred: &Pred) -> bool {
    pred.0.iter().any(|atom| match atom {
        Atom::SourceChosenCreatureType {} => true,
        Atom::AnyOf { alternatives } => alternatives.iter().any(reads_choice),
        _ => false,
    })
}

fn bind_choice(pred: &mut Pred, kind: Option<CreatureType>) {
    for atom in &mut pred.0 {
        match atom {
            Atom::SourceChosenCreatureType {} => {
                *atom = match kind {
                    Some(kind) => Atom::Subtype {
                        subtype: kind.name().to_owned(),
                    },
                    None => Atom::AnyOf {
                        alternatives: vec![],
                    },
                };
            }
            Atom::AnyOf { alternatives } => {
                alternatives
                    .iter_mut()
                    .for_each(|pred| bind_choice(pred, kind));
            }
            _ => (),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RestrictedMana {
    pub restriction: ManaUnitRule,
    pub color: Color,
    pub amount: Quantity,
}

impl RestrictedMana {
    pub fn key(&self) -> (&ManaUnitRule, Color) {
        (&self.restriction, self.color)
    }
}

pub fn spend(
    cost: &ManaCost,
    available: &BTreeMap<Color, Quantity>,
) -> Option<BTreeMap<Color, Quantity>> {
    let used = payment(cost, available)?;
    Some(
        PAYMENT_ORDER
            .into_iter()
            .zip(used)
            .filter(|(_, n)| *n > Quantity::zero())
            .collect(),
    )
}

/// Generic is paid from colorless first, keeping colored mana for colored
/// costs later in the same window.
pub const PAYMENT_ORDER: [Color; 6] = [Color::C, Color::B, Color::G, Color::W, Color::U, Color::R];

pub fn payment(cost: &ManaCost, available: &BTreeMap<Color, Quantity>) -> Option<[Quantity; 6]> {
    let mut used: [Quantity; 6] = Default::default();
    let one = Quantity::from(1);
    for c in &cost.colored {
        let index = match c {
            Color::C => 0,
            Color::B => 1,
            Color::G => 2,
            Color::W => 3,
            Color::U => 4,
            Color::R => 5,
        };
        let n = &mut used[index];
        n.add(&one);
        if &*n > available.get(c)? {
            return None;
        }
    }
    let mut rest = cost.generic.clone();
    for (c, already) in PAYMENT_ORDER.into_iter().zip(&mut used) {
        if rest == Quantity::zero() {
            break;
        }
        let Some(mut n) = available.get(&c).cloned() else {
            continue;
        };
        n.subtract(already);
        let n = n.min(rest.clone());
        if n > Quantity::zero() {
            rest.subtract(&n);
            already.add(&n);
        }
    }
    (rest == Quantity::zero()).then_some(used)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spell_payment_matches_any_complete_alternative() {
        let j = |s: &str| serde_json::from_str::<Characteristics>(s).unwrap();
        let sub: ManaUnitRule = serde_json::from_str(r#"{"permit":[{"purchase":"spell","filter":[{"atom":"any_of","alternatives":[[{"atom":"subtype","subtype":"Dwarf"}],[{"atom":"subtype","subtype":"Equipment"}]]}]}]}"#).unwrap();
        let mul: ManaUnitRule = serde_json::from_str(r#"{"permit":[{"purchase":"spell","filter":[{"atom":"any_of","alternatives":[[{"atom":"color","color":"W"},{"atom":"color","color":"U"}]]}]}]}"#).unwrap();
        let sp = |k, sub, cols| {
            j(&format!(
                r#"{{"kind":"{k}","subtypes":["{sub}"],"basic":false,"legendary":false,"mana_cost":{{"generic":"0","colored":[]}},"colors":{cols},"color_identity":[]}}"#
            ))
        };
        assert!(
            sub.permits_spell(&sp("creature", "Dwarf", r#"["R"]"#))
                && sub.permits_spell(&sp("artifact", "Equipment", "[]"))
        );
        assert!(!sub.permits_spell(&sp("creature", "Elf", r#"["G"]"#)));
        assert!(
            mul.permits_spell(&sp("creature", "Elf", r#"["W","U"]"#))
                && !mul.permits_spell(&sp("creature", "Dwarf", r#"["G"]"#))
        );
    }
}
