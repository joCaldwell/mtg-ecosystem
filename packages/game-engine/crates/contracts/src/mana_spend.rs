//! CR 106.6: the production rule remains with a mana unit until spent or lost.
//! Purchase predicates cover spells, activated abilities and resolution
//! payments (CR 601.2h, 602.2b, 608.2d). They share the KIR characteristic
//! atoms and linked creature-type choice (CR 205, 607.2d). A spend effect
//! can prohibit countering the paid spell (CR 101.2, 701.6), or carry the
//! delayed trigger its mana ability created (CR 106.6, 603.7a, 603.7e).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use crate::kir::{Atom, CreatureType, Pred};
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
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "purchase", rename_all = "snake_case", deny_unknown_fields)]
pub enum ManaSpendPermit {
    Spell { filter: Pred },
    Activation { source: Pred, battlefield: bool },
    Resolution {},
}

/// CR 106.6, 101.2: an effect on the spell the unit was spent to cast.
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
                ManaSpendPermit::Resolution {} => (),
            }
        }
        if let Some(ManaSpendEffect::CannotBeCountered { spell }) = &mut on_spend {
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
        origin
            && !self.permit.is_empty()
            && self.permit.windows(2).all(|pair| pair[0] < pair[1])
            && self.predicates().all(|pred| valid_predicate(pred, linked))
    }

    fn predicates(&self) -> impl Iterator<Item = &Pred> {
        self.permit
            .iter()
            .filter_map(|purchase| match purchase {
                ManaSpendPermit::Spell { filter } => Some(filter),
                ManaSpendPermit::Activation { source, .. } => Some(source),
                ManaSpendPermit::Resolution {} => None,
            })
            .chain(self.on_spend.iter().filter_map(|effect| match effect {
                ManaSpendEffect::CannotBeCountered { spell } => Some(spell),
                ManaSpendEffect::Trigger { .. } => None,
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
                ManaSpendPermit::Resolution {} => (),
            }
        }
        if let Some(ManaSpendEffect::CannotBeCountered { spell }) = &mut self.on_spend {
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
    pred.0.windows(2).all(|pair| pair[0] < pair[1])
        && pred.0.iter().all(|atom| match atom {
            Atom::AnyOf { alternatives } => {
                (!linked || !alternatives.is_empty())
                    && alternatives.windows(2).all(|pair| pair[0] < pair[1])
                    && alternatives
                        .iter()
                        .all(|pred| valid_predicate(pred, linked))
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
            | Atom::NotBasic => true,
            Atom::SourceChosenCreatureType {} => linked,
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

const PAYMENT_ORDER: [Color; 6] = [Color::B, Color::G, Color::W, Color::U, Color::R, Color::C];

pub fn payment(cost: &ManaCost, available: &BTreeMap<Color, Quantity>) -> Option<[Quantity; 6]> {
    let mut used: [Quantity; 6] = Default::default();
    let one = Quantity::from(1);
    for c in &cost.colored {
        let index = match c {
            Color::B => 0,
            Color::G => 1,
            Color::W => 2,
            Color::U => 3,
            Color::R => 4,
            Color::C => 5,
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
        let permit = |alternatives| {
            ManaUnitRule::new(
                vec![ManaSpendPermit::Spell {
                    filter: Pred(vec![Atom::AnyOf { alternatives }]),
                }],
                None,
            )
        };
        let subtypes = permit(
            ["Dwarf", "Equipment", "Saga"]
                .map(|subtype| {
                    Pred(vec![Atom::Subtype {
                        subtype: subtype.into(),
                    }])
                })
                .into(),
        );
        let colors = [Color::W, Color::U, Color::B, Color::R, Color::G];
        let multicolored = permit(
            colors
                .iter()
                .enumerate()
                .flat_map(|(i, &first)| {
                    colors.into_iter().skip(i + 1).map(move |second| {
                        Pred(vec![
                            Atom::Color { color: first },
                            Atom::Color { color: second },
                        ])
                    })
                })
                .collect(),
        );
        let spell = |kind, subtype: &str, colors| Characteristics {
            kind,
            additional_types: vec![],
            subtypes: vec![subtype.into()],
            all_creature_types: false,
            basic: false,
            legendary: false,
            snow: false,
            hybrid_mana: vec![],
            mana_cost: ManaCost {
                generic: Quantity::zero(),
                colored: vec![],
            },
            colors,
            color_identity: vec![],
            power: None,
            toughness: None,
            loyalty: None,
            front_face_mana_value: None,
        };
        assert!(subtypes.permits_spell(&spell(CardKind::Creature, "Dwarf", vec![Color::R])));
        assert!(subtypes.permits_spell(&spell(CardKind::Artifact, "Equipment", vec![])));
        assert!(subtypes.permits_spell(&spell(CardKind::Enchantment, "Saga", vec![Color::U])));
        assert!(!subtypes.permits_spell(&spell(CardKind::Creature, "Elf", vec![Color::G])));
        for colors in [vec![Color::W, Color::U], vec![Color::B, Color::R, Color::G]] {
            assert!(multicolored.permits_spell(&spell(CardKind::Creature, "Elf", colors)));
        }
        for colors in [vec![], vec![Color::G]] {
            assert!(!multicolored.permits_spell(&spell(CardKind::Creature, "Dwarf", colors)));
        }
    }

    #[test]
    fn spending_rules_check_and_bind_their_predicate_scope() {
        let source = Pred(vec![
            Atom::SourceChosenCreatureType {},
            Atom::Type {
                kind: CardKind::Creature,
            },
        ]);
        let rule = ManaUnitRule::new(
            vec![ManaSpendPermit::Activation {
                source,
                battlefield: false,
            }],
            None,
        );
        assert!(rule.valid_production());
        assert!(!rule.valid_bucket());
        let bound = rule
            .clone()
            .bind_creature_type(CreatureType::from_name("Elf"));
        assert!(bound.valid_bucket());
        assert!(!bound.reads_creature_type_choice());
        let unchosen = rule.bind_creature_type(None);
        assert!(unchosen.valid_bucket());
        assert!(!unchosen.valid_production());

        let private = ManaUnitRule::new(
            vec![ManaSpendPermit::Spell {
                filter: Pred(vec![Atom::Tapped]),
            }],
            None,
        );
        assert!(!private.valid_production());
        assert!(!private.valid_bucket());
    }
}
