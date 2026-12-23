use crate::{
    CardKind, Chooser, Color, EvaluationStage, Quantity, is_false, kir, power_filtered_removal,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// CR 112.1, 113.1c, 115.1: the sorts of objects that may be targets on the
/// stack. An activated mana ability never becomes a stack object (CR 605.3b).
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum StackTargetClass {
    Spell,
    ActivatedAbility,
    TriggeredAbility,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum TargetDomain {
    PlayerGraveyardCards {
        owner_slot: u32,
        maximum: u8,
    },
    BattlefieldPermanent,
    ControlledBattlefieldPermanent,
    OwnGraveyardCreatureCard,
    OwnGraveyardCard,
    /// CR 404.1: a card in any graveyard, or only an opponent's.
    GraveyardCard {
        opponents_only: bool,
    },
    OpponentPlayer,
    Stack {
        classes: Vec<StackTargetClass>,
        /// A restriction on the spell alternative (CR 115.1, 202.3).
        /// Ability alternatives have no spell characteristics.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        predicate: Option<kir::Pred>,
        /// CR 115.7a: exact number of targets announced by the spell.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target_count: Option<u32>,
    },
    /// CR 109.2–b, 115.2b: one spell on the stack or one permanent
    /// on the battlefield. A TargetSpec filter describes the permanent arm.
    StackOrBattlefield,
    /// CR 115.4: creatures, players, planeswalkers and battles. The closed
    /// scenario admits creature, player and planeswalker inhabitants.
    AnyDamageTarget,
    PlayerOrPlaneswalker,
    AnyPlayer,
}

impl TargetDomain {
    pub fn is_player(&self) -> bool {
        matches!(self, Self::AnyPlayer | Self::OpponentPlayer)
    }

    pub fn is_battlefield_permanent(&self) -> bool {
        matches!(
            self,
            Self::BattlefieldPermanent | Self::ControlledBattlefieldPermanent
        )
    }

    /// CR 601.2c: how a per-player pick limits this domain to its own
    /// player: the cards in that player's graveyard, or the permanents they
    /// control.
    pub fn pick_atom(&self) -> kir::Atom {
        let player = kir::PlayerExpr::Is {
            who: kir::Ref::PickPlayer,
        };
        match self {
            Self::GraveyardCard { .. } => kir::Atom::OwnedBy { player },
            _ => kir::Atom::ControlledBy { player },
        }
    }

    pub fn stack_spells() -> Self {
        Self::Stack {
            classes: vec![StackTargetClass::Spell],
            predicate: None,
            target_count: None,
        }
    }

    pub fn stack_abilities() -> Self {
        Self::Stack {
            classes: vec![
                StackTargetClass::ActivatedAbility,
                StackTargetClass::TriggeredAbility,
            ],
            predicate: None,
            target_count: None,
        }
    }

    /// Cards in graveyards (CR 404).
    pub fn is_graveyard(&self) -> bool {
        self.is_own_graveyard() || matches!(self, Self::GraveyardCard { .. })
    }

    /// Cards in the graveyard of the player who announces the target.
    pub fn is_own_graveyard(&self) -> bool {
        matches!(
            self,
            Self::OwnGraveyardCard | Self::OwnGraveyardCreatureCard
        )
    }

    pub fn stack_allows(&self, class: StackTargetClass) -> bool {
        matches!(self, Self::Stack { classes, .. } if classes.contains(&class))
    }

    /// CR 608.2h: a target whose current or last-known controller the
    /// resolving frame records: a battlefield permanent, or a spell or
    /// ability on the stack. A stack-or-battlefield target records none.
    pub fn records_controller(&self) -> bool {
        self.is_battlefield_permanent() || matches!(self, Self::Stack { .. })
    }
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TargetSpec {
    pub slot: u32,
    /// CR 700.2c-d: in a modal selection, the position among its announced
    /// modes of the one this slot belongs to, each repeat its own position.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<u8>,
    pub selection_id: String,
    pub chooser: Chooser,
    pub stage: EvaluationStage,
    pub domain: TargetDomain,
    /// How many objects or players this one use of "target" announces.
    #[serde(default, skip_serializing_if = "TargetNumber::is_one")]
    pub number: TargetNumber,
    /// Earlier groups that "other" requires to name distinct objects (CR 115.3).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub distinct_from: Vec<u32>,
    /// What the members of this group must satisfy as a whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub together: Option<Together>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<PermanentFilter>,
}

/// CR 601.2c, 608.2b: a condition on the members of one target group as a
/// whole. One member or none always satisfies a comparison between members.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "rule", rename_all = "snake_case", deny_unknown_fields)]
pub enum Together {
    /// "From a single graveyard" (CR 404.1: the owner's), "controlled by the
    /// same player".
    Same { by: Compared },
    /// "With different names", "controlled by different players".
    Different { by: Compared },
    /// "With total mana value 8 or less".
    TotalAtMost {
        stat: kir::Stat,
        amount: kir::Amount,
    },
}

/// What two members of a group are compared by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Compared {
    Owner,
    Controller,
    Name,
    Power,
    ManaValue,
}

/// CR 115.3, 601.2c: how many distinct members a target group announces. A
/// computed number is read once, as the targets are announced, and reads only
/// what exists then ([`kir::Amount::announcement_readable`]).
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TargetNumber {
    /// "Up to" and "any number of" announce as few as none (CR 115.6).
    pub min: kir::Amount,
    /// `None` for "any number of" and "one or more".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<kir::Amount>,
    /// "For each opponent, up to one target ...": the number applies to each
    /// player of this set, fixed at announcement, in turn order from the
    /// controller. Each pick's description reads its own player as
    /// [`kir::Ref::PickPlayer`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub each: Option<kir::PlayerExpr>,
}

impl Default for TargetNumber {
    fn default() -> Self {
        Self::exactly(1)
    }
}

impl TargetNumber {
    pub fn exactly(count: u32) -> Self {
        Self::between(count, count)
    }
    pub fn up_to(count: u32) -> Self {
        Self::between(0, count)
    }
    pub fn between(min: u32, max: u32) -> Self {
        Self {
            min: kir::Amount::fixed(i64::from(min)),
            max: Some(kir::Amount::fixed(i64::from(max))),
            each: None,
        }
    }
    /// "Any number of" (`min` 0) and "one or more" (`min` 1).
    pub fn at_least(min: u32) -> Self {
        Self {
            min: kir::Amount::fixed(i64::from(min)),
            max: None,
            each: None,
        }
    }
    /// "Up to X", or exactly X, where X is `count`.
    pub fn computed(count: kir::Amount, optional: bool) -> Self {
        Self {
            min: if optional {
                kir::Amount::fixed(0)
            } else {
                count.clone()
            },
            max: Some(count),
            each: None,
        }
    }
    /// One pick for each of `players`, which may be left out.
    pub fn one_for_each(players: kir::PlayerExpr) -> Self {
        Self {
            each: Some(players),
            ..Self::up_to(1)
        }
    }

    pub fn is_one(&self) -> bool {
        self.fixed() == Some((1, 1))
    }
    /// The printed numbers of a group without a computed or open bound.
    pub fn fixed(&self) -> Option<(u32, u32)> {
        if self.each.is_some() {
            return None;
        }
        let number = |amount: &kir::Amount| amount.as_fixed()?.to_u32();
        Some((number(&self.min)?, number(self.max.as_ref()?)?))
    }
    /// The group may be left empty (CR 115.6).
    pub fn is_optional(&self) -> bool {
        self.min.as_fixed().is_some_and(Quantity::is_zero)
    }
    /// The group can hold more than one pick, so a step that means one of
    /// them says which.
    pub fn is_several(&self) -> bool {
        self.fixed().is_none_or(|(_, max)| max > 1)
    }
    /// The number the announcement computes, neither printed nor X.
    pub fn computed_count(&self) -> Option<&kir::Amount> {
        self.max
            .as_ref()
            .filter(|max| max.as_fixed().is_none() && !max.is_announced_x())
    }
    /// The number of picks is X.
    pub fn is_x(&self) -> bool {
        self.max.as_ref().is_some_and(kir::Amount::is_announced_x)
    }
    /// CR 601.2c: the fewest and most picks this form ever announces with the
    /// announced X, for each player of its set. A computed number is not
    /// computed again: `None` of its most, and at least what no payment
    /// announces. `None` when an X it needs is unannounced; an X past `u32`
    /// saturates, a negative X reads zero (CR 107.1b).
    pub fn form_bounds(&self, x: Option<&Quantity>) -> Option<(u32, Option<u32>)> {
        let read = |amount: &kir::Amount| {
            if let Some(fixed) = amount.as_fixed() {
                return Some(Some(fixed.to_u32()?));
            }
            if amount.is_announced_x() {
                let x = x?;
                let most = if x.is_negative() { 0 } else { u32::MAX };
                return Some(Some(x.to_u32().unwrap_or(most)));
            }
            Some(None)
        };
        let least = match read(&self.min)? {
            Some(least) => least,
            None => self.min.per_payment().map_or(0, |count| count.base),
        };
        Some((
            least,
            match &self.max {
                Some(max) => read(max)?,
                None => None,
            },
        ))
    }
}

impl TargetSpec {
    /// CR 109.2a, 608.2b: the slot must name a creature card in a graveyard.
    pub fn graveyard_creature(&self) -> bool {
        self.domain == TargetDomain::OwnGraveyardCreatureCard
            || (matches!(
                self.domain,
                TargetDomain::GraveyardCard { .. } | TargetDomain::OwnGraveyardCard
            ) && self
                .filter
                .as_ref()
                .is_some_and(PermanentFilter::requires_creature))
    }

    /// CR 702.5a: the target of an Aura spell, which is also its enchant
    /// ability; `None` enchants whatever the domain holds.
    pub fn enchant(domain: TargetDomain, filter: Option<PermanentFilter>) -> Self {
        Self {
            slot: 0,
            selection_id: "attachment-host".into(),
            chooser: Chooser::Controller,
            stage: EvaluationStage::Announcement,
            domain,
            number: TargetNumber::default(),
            distinct_from: vec![],
            together: None,
            filter,
            mode: None,
        }
    }

    /// CR 702.103b: "enchant creature", which a bestowed spell gains.
    pub fn enchant_creature() -> Self {
        let creature = PermanentFilter {
            types: vec![CardKind::Creature],
            non_types: vec![],
            non_colors: vec![],
            opponent: false,
            tapped: false,
            power: None,
            predicate: None,
        };
        Self::enchant(TargetDomain::BattlefieldPermanent, Some(creature))
    }

    /// CR 702.5a, 303.4a/c/e: an Aura's enchant restriction. A player, or
    /// permanent criteria the game decides exactly from a permanent's
    /// current characteristics and controller each time it checks them,
    /// with the Aura's controller as "you": card types, supertypes, colors
    /// and subtypes, their negations and one-term alternatives. Status,
    /// stats and history are not restrictions an attachment keeps.
    pub fn is_enchant_restriction(&self) -> bool {
        fn kind(kind: &CardKind) -> bool {
            !matches!(kind, CardKind::Instant | CardKind::Sorcery)
        }
        fn term(atom: &kir::Atom) -> bool {
            match atom {
                kir::Atom::Type { kind: k } => kind(k),
                kir::Atom::Legendary
                | kir::Atom::NotLegendary
                | kir::Atom::Basic
                | kir::Atom::NotBasic
                | kir::Atom::Color { .. }
                | kir::Atom::Subtype { .. }
                | kir::Atom::NotSubtype { .. } => true,
                _ => false,
            }
        }
        let permanent = |f: &PermanentFilter, controlled: bool| {
            f.types.iter().all(kind)
                && f.non_types.iter().all(kind)
                && !(controlled && f.opponent)
                && !f.tapped
                && f.power.is_none()
                && f.predicate.iter().flat_map(|p| &p.0).all(|atom| match atom {
                    kir::Atom::AnyOf { alternatives } => {
                        alternatives.len() > 1
                            && alternatives
                                .iter()
                                .all(|alternative| matches!(alternative.0.as_slice(), [one] if term(one)))
                    }
                    atom => term(atom),
                })
        };
        match (&self.domain, &self.filter) {
            (TargetDomain::AnyPlayer, None) => true,
            (TargetDomain::BattlefieldPermanent, Some(filter)) => permanent(filter, false),
            (TargetDomain::ControlledBattlefieldPermanent, Some(filter)) => permanent(filter, true),
            _ => false,
        }
    }
}

/// Finite CR 115 filters; an empty type set means any permanent. Types are
/// alternatives; exclusions, controller and tapped restrictions are intersections.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PermanentFilter {
    pub types: Vec<CardKind>,
    pub non_types: Vec<CardKind>,
    pub non_colors: Vec<Color>,
    pub opponent: bool,
    /// Require the current battlefield incarnation to be tapped (CR 110.5,
    /// 601.2c, 608.2b). False imposes no tap-status restriction.
    #[serde(default, skip_serializing_if = "is_false")]
    pub tapped: bool,
    /// Derived creature power at target selection and resolution (CR 601.2c, 608.2b).
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "power_filtered_removal::deserialize_power"
    )]
    #[schemars(with = "CreaturePowerFilter")]
    pub power: Option<CreaturePowerFilter>,
    /// Additional fixed characteristic tests at announcement and resolution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub predicate: Option<kir::Pred>,
}

impl PermanentFilter {
    /// The explicit type alternatives must require a creature (CR 601.2c).
    /// A subtype alone may also name a kindred permanent (CR 308.2).
    pub fn requires_creature(&self) -> bool {
        self.types == [CardKind::Creature]
    }

    /// CR 301.7: every permanent the filter admits is a Vehicle.
    pub(crate) fn requires_vehicle(&self) -> bool {
        self.predicate
            .iter()
            .flat_map(|p| &p.0)
            .any(|atom| matches!(atom, kir::Atom::Subtype { subtype } if subtype == "Vehicle"))
    }

    pub(crate) fn is_unqualified_creature(&self) -> bool {
        self.requires_creature()
            && self.non_types.is_empty()
            && self.non_colors.is_empty()
            && !self.opponent
            && !self.tapped
            && self.power.is_none()
            && self.predicate.is_none()
    }
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "comparison", rename_all = "snake_case", deny_unknown_fields)]
pub enum CreaturePowerFilter {
    AtLeast { value: Quantity },
    AtMost { value: Quantity },
}
