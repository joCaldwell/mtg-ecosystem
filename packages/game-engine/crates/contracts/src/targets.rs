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
    #[serde(default, skip_serializing_if = "TargetAnnouncement::is_empty")]
    pub announcement: TargetAnnouncement,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<PermanentFilter>,
}

/// Additional constraints on the choice ordered by CR 601.2c (CR 115.3).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TargetAnnouncement {
    /// "Up to one" allows the slot to be left empty (CR 601.2c).
    #[serde(default, skip_serializing_if = "is_false")]
    pub optional: bool,
    /// Earlier slots that "other" requires to name distinct objects (CR 115.3).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub distinct_from: Vec<u32>,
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
            announcement: TargetAnnouncement::default(),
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
                | kir::Atom::Snow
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

impl TargetAnnouncement {
    fn is_empty(&self) -> bool {
        self == &Self::default()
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
