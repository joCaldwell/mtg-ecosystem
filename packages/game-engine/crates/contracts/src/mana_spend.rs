//! Restricted mana remains restricted until spent or lost (CR 106.6).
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
    CannotBeCountered { spell: Pred },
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
        !self.permit.is_empty()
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
            .chain(self.on_spend.iter().map(|effect| match effect {
                ManaSpendEffect::CannotBeCountered { spell } => spell,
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
                        subtype: kind.name().into(),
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

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum ManaSpendRestriction {
    ActivatedAbility,
    ArtifactSpellOrArtifactAbility,
    ArtifactAbility,
    ColorlessSpell,
    ColorlessEldraziSpellOrAbility,
    SpellType {
        kind: CardKind,
    },
    LegendarySpellUncounterable,
    InstantOrSorceryUncounterable,
    ColorlessSpellOrActivatedAbility,
    CreatureSpellOrBattlefieldCreatureAbility,
    SpellSubtypes {
        any_of: [ManaSpellSubtype; 3],
    },
    CreatureType {
        selection: CreatureTypeSpend,
        ability_sources: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_spend: Option<ManaSpendRider>,
    },
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ManaSpellSubtype {
    Dwarf,
    Equipment,
    Saga,
}

/// The checked link in printed abilities and the bound value in produced mana.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum CreatureTypeSpend {
    SourceChoice,
    Unchosen,
    Chosen(CreatureType),
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ManaSpendRider {
    UncounterableSpell,
}

impl ManaSpellSubtype {
    fn printed(self) -> &'static str {
        match self {
            Self::Dwarf => "Dwarf",
            Self::Equipment => "Equipment",
            Self::Saga => "Saga",
        }
    }

    fn index(self) -> u8 {
        match self {
            Self::Dwarf => 0,
            Self::Equipment => 1,
            Self::Saga => 2,
        }
    }
}

const SPELL_SUBTYPES: [ManaSpellSubtype; 3] = [
    ManaSpellSubtype::Dwarf,
    ManaSpellSubtype::Equipment,
    ManaSpellSubtype::Saga,
];

/// Only characteristics consulted by the supported spending predicates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ManaSpellTraits {
    colorless: bool,
    creature: bool,
    subtypes: u8,
    types: u8,
    eldrazi: bool,
    legendary: bool,
    creature_types: [u64; 6],
    all_creature_types: bool,
}

impl ManaSpellTraits {
    fn has_type(self, kind: CardKind) -> bool {
        self.types & (1 << kind as u8) != 0
    }

    fn has_creature_type(self, kind: CreatureType) -> bool {
        let index = usize::from(kind.index());
        self.creature
            && (self.all_creature_types
                || self.creature_types[index / 64] & (1 << (index % 64)) != 0)
    }

    pub fn from_characteristics(c: &Characteristics) -> Self {
        let mut subtypes = 0;
        for subtype in SPELL_SUBTYPES {
            if c.has_subtype(subtype.printed()) {
                subtypes |= 1 << subtype.index();
            }
        }
        let mut creature_types = [0; 6];
        for subtype in &c.subtypes {
            if let Some(kind) = CreatureType::from_name(subtype) {
                let index = usize::from(kind.index());
                creature_types[index / 64] |= 1 << (index % 64);
            }
        }
        Self {
            creature_types,
            all_creature_types: c.all_creature_types,
            colorless: c.colors.is_empty(),
            creature: c.has_type(CardKind::Creature),
            subtypes,
            types: [
                CardKind::Land,
                CardKind::Creature,
                CardKind::Instant,
                CardKind::Sorcery,
                CardKind::Enchantment,
                CardKind::Artifact,
            ]
            .into_iter()
            .filter(|kind| c.has_type(*kind))
            .fold(0, |bits, kind| bits | (1 << kind as u8)),
            eldrazi: c.has_subtype("Eldrazi"),
            legendary: c.legendary,
        }
    }
}

impl ManaSpendRestriction {
    pub fn unit_rule(self) -> ManaUnitRule {
        use ManaSpendPermit::{Activation, Resolution, Spell};
        let typed = |kind| Pred(vec![Atom::Type { kind }]);
        let subtype = |name: &str| Atom::Subtype {
            subtype: name.into(),
        };
        let colorless = || {
            Pred(
                [Color::W, Color::U, Color::B, Color::R, Color::G]
                    .map(|color| Atom::NotColor { color })
                    .into(),
            )
        };
        let both = |filter: Pred, battlefield| {
            vec![
                Spell {
                    filter: filter.clone(),
                },
                Activation {
                    source: filter,
                    battlefield,
                },
            ]
        };
        let activation = Activation {
            source: Pred::default(),
            battlefield: false,
        };
        let mut on_spend = None;
        let permit = match self {
            Self::ActivatedAbility => vec![activation],
            Self::ArtifactSpellOrArtifactAbility => both(typed(CardKind::Artifact), true),
            Self::ArtifactAbility => vec![Activation {
                source: typed(CardKind::Artifact),
                battlefield: true,
            }],
            Self::ColorlessSpell => vec![Spell {
                filter: colorless(),
            }],
            Self::ColorlessEldraziSpellOrAbility => {
                let mut filter = colorless();
                filter.0.push(subtype("Eldrazi"));
                both(filter, true)
            }
            Self::SpellType { kind } => vec![Spell {
                filter: typed(kind),
            }],
            Self::LegendarySpellUncounterable => {
                let filter = Pred(vec![Atom::Legendary]);
                on_spend = Some(ManaSpendEffect::CannotBeCountered {
                    spell: filter.clone(),
                });
                vec![Spell { filter }]
            }
            Self::InstantOrSorceryUncounterable => {
                on_spend = Some(ManaSpendEffect::CannotBeCountered {
                    spell: Pred(vec![Atom::AnyType {
                        kinds: vec![CardKind::Instant, CardKind::Sorcery],
                    }]),
                });
                vec![
                    Spell {
                        filter: Pred::default(),
                    },
                    activation,
                    Resolution {},
                ]
            }
            Self::ColorlessSpellOrActivatedAbility => vec![
                Spell {
                    filter: colorless(),
                },
                activation,
            ],
            Self::CreatureSpellOrBattlefieldCreatureAbility => {
                both(typed(CardKind::Creature), true)
            }
            Self::SpellSubtypes { any_of } => vec![Spell {
                filter: Pred(vec![Atom::AnyOf {
                    alternatives: any_of
                        .map(|kind| Pred(vec![subtype(kind.printed())]))
                        .into(),
                }]),
            }],
            Self::CreatureType {
                selection,
                ability_sources,
                on_spend: rider,
            } => {
                let mut filter = typed(CardKind::Creature);
                filter.0.push(match selection {
                    CreatureTypeSpend::SourceChoice => Atom::SourceChosenCreatureType {},
                    CreatureTypeSpend::Chosen(kind) => subtype(kind.name()),
                    CreatureTypeSpend::Unchosen => Atom::AnyOf {
                        alternatives: vec![],
                    },
                });
                if rider.is_some() {
                    on_spend = Some(ManaSpendEffect::CannotBeCountered {
                        spell: filter.clone(),
                    });
                }
                if ability_sources {
                    both(filter, false)
                } else {
                    vec![Spell { filter }]
                }
            }
        };
        ManaUnitRule::new(permit, on_spend)
    }

    pub fn is_canonical(self) -> bool {
        match self {
            Self::SpellSubtypes { any_of } => any_of == SPELL_SUBTYPES,
            Self::SpellType { kind } => matches!(
                kind,
                CardKind::Creature
                    | CardKind::Artifact
                    | CardKind::Enchantment
                    | CardKind::Instant
                    | CardKind::Sorcery
            ),
            _ => true,
        }
    }

    pub fn valid_production(self) -> bool {
        self.is_canonical()
            && (!matches!(self, Self::CreatureType { .. }) || self.reads_creature_type_choice())
    }

    pub fn valid_bucket(self) -> bool {
        self.is_canonical() && !self.reads_creature_type_choice()
    }

    pub fn reads_creature_type_choice(self) -> bool {
        matches!(
            self,
            Self::CreatureType {
                selection: CreatureTypeSpend::SourceChoice,
                ..
            }
        )
    }

    pub fn bind_creature_type(self, kind: Option<CreatureType>) -> Self {
        match self {
            Self::CreatureType {
                selection: CreatureTypeSpend::SourceChoice,
                ability_sources,
                on_spend,
            } => Self::CreatureType {
                selection: kind.map_or(CreatureTypeSpend::Unchosen, CreatureTypeSpend::Chosen),
                ability_sources,
                on_spend,
            },
            _ => self,
        }
    }

    // CR 109.2b and 106.6: this tests the spell on the stack, using subtype
    // membership. An Equipment subtype differs from the artifact card type.
    pub fn permits_spell(self, spell: ManaSpellTraits) -> bool {
        match self {
            Self::ActivatedAbility | Self::ArtifactAbility => false,
            Self::ArtifactSpellOrArtifactAbility => spell.has_type(CardKind::Artifact),
            Self::SpellType { kind } => spell.has_type(kind),
            Self::ColorlessSpell => spell.colorless,
            Self::ColorlessEldraziSpellOrAbility => spell.colorless && spell.eldrazi,
            Self::LegendarySpellUncounterable => spell.legendary,
            Self::InstantOrSorceryUncounterable => true,
            Self::ColorlessSpellOrActivatedAbility => spell.colorless,
            Self::CreatureSpellOrBattlefieldCreatureAbility => spell.creature,
            Self::CreatureType { selection, .. } => {
                matches!(selection, CreatureTypeSpend::Chosen(kind) if spell.has_creature_type(kind))
            }
            Self::SpellSubtypes { any_of } => any_of
                .into_iter()
                .any(|subtype| spell.subtypes & (1 << subtype.index()) != 0),
        }
    }

    pub fn prevents_countering(self, spell: ManaSpellTraits) -> bool {
        match self {
            Self::LegendarySpellUncounterable => spell.legendary,
            Self::CreatureType {
                on_spend: Some(ManaSpendRider::UncounterableSpell),
                ..
            } => self.permits_spell(spell),
            Self::InstantOrSorceryUncounterable => {
                spell.has_type(CardKind::Instant) || spell.has_type(CardKind::Sorcery)
            }
            _ => false,
        }
    }

    pub fn permits_activation_of(self, source: ManaSpellTraits, battlefield: bool) -> bool {
        match self {
            Self::ArtifactAbility | Self::ArtifactSpellOrArtifactAbility => {
                battlefield && source.has_type(CardKind::Artifact)
            }
            Self::ColorlessEldraziSpellOrAbility => {
                battlefield && source.colorless && source.eldrazi
            }
            // CR 106.6, 113.7: a creature source may be a creature card
            // outside the battlefield, such as one using cycling.
            Self::CreatureType {
                selection: CreatureTypeSpend::Chosen(kind),
                ability_sources: true,
                ..
            } => source.has_creature_type(kind),
            _ => self.permits_activation(battlefield && source.creature),
        }
    }

    pub fn permits_resolution_payment(self) -> bool {
        self == Self::InstantOrSorceryUncounterable
    }

    pub fn permits_activation(self, battlefield_creature: bool) -> bool {
        matches!(
            self,
            Self::ActivatedAbility
                | Self::ColorlessSpellOrActivatedAbility
                | Self::InstantOrSorceryUncounterable
        ) || battlefield_creature && self == Self::CreatureSpellOrBattlefieldCreatureAbility
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RestrictedMana {
    pub restriction: ManaSpendRestriction,
    pub color: Color,
    pub amount: Quantity,
}

impl RestrictedMana {
    pub fn key(&self) -> (ManaSpendRestriction, Color) {
        (self.restriction, self.color)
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

    #[test]
    fn spell_type_restrictions_accept_only_supported_spell_types() {
        for kind in CardKind::CARD_TYPES {
            assert_eq!(
                ManaSpendRestriction::SpellType { kind }.is_canonical(),
                !matches!(kind, CardKind::Land | CardKind::Planeswalker),
                "{kind:?}"
            );
        }
    }
}
