//! CR 109.2, 115.1: where a described thing is, and which facts it has there.
use super::*;

/// CR 109.2, 115.1: one kind of thing a target group may name: where it is,
/// and what it must be there. A group lists at most one kind for each place,
/// and for each sort of object on the stack; alternatives inside a place are
/// one [`Atom::AnyOf`].
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TargetKind {
    pub place: Place,
    #[serde(default, skip_serializing_if = "Pred::is_empty")]
    pub is: Pred,
}

#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "at", rename_all = "snake_case", deny_unknown_fields)]
pub enum Place {
    /// CR 110.1, 702.26b: phased-in permanents.
    #[serde(deserialize_with = "no_operands")]
    Battlefield,
    /// CR 404.1, 109.2a: cards in every graveyard, yours or your opponents'.
    Cards { zone: ZoneExpr },
    /// CR 112.1, 113.1c: objects on the stack.
    Stack { holds: StackPlace },
    /// CR 102.1: players.
    Players { who: PlayerExpr },
}

/// CR 112.1, 113.1c, 115.1: the sorts of objects on the stack that may be
/// named. An activated mana ability never is one (CR 605.3b).
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(deny_unknown_fields)]
pub struct StackPlace {
    #[serde(default, skip_serializing_if = "super::is_false")]
    pub spells: bool,
    #[serde(default, skip_serializing_if = "super::is_false")]
    pub activated: bool,
    #[serde(default, skip_serializing_if = "super::is_false")]
    pub triggered: bool,
    /// CR 115.9a: "with a single target": how many targets were chosen for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chosen: Option<u32>,
}

impl StackPlace {
    pub const SPELLS: Self = Self {
        spells: true,
        activated: false,
        triggered: false,
        chosen: None,
    };
    pub const ABILITIES: Self = Self {
        spells: false,
        activated: true,
        triggered: true,
        chosen: None,
    };
    pub const ALL: Self = Self {
        spells: true,
        ..Self::ABILITIES
    };

    pub fn abilities(&self) -> bool {
        self.activated || self.triggered
    }

    /// The sorts either names.
    pub fn or(self, other: Self) -> Self {
        Self {
            spells: self.spells || other.spells,
            activated: self.activated || other.activated,
            triggered: self.triggered || other.triggered,
            chosen: self.chosen.filter(|_| self.chosen == other.chosen),
        }
    }

    /// Whether some sort is named by both.
    pub fn overlaps(&self, other: &Self) -> bool {
        self.spells && other.spells
            || self.activated && other.activated
            || self.triggered && other.triggered
    }
}

impl TargetKind {
    pub fn permanent(is: Pred) -> Self {
        Self {
            place: Place::Battlefield,
            is,
        }
    }
    pub fn card(zone: ZoneExpr, is: Pred) -> Self {
        Self {
            place: Place::Cards { zone },
            is,
        }
    }
    pub fn stack(holds: StackPlace, is: Pred) -> Self {
        Self {
            place: Place::Stack { holds },
            is,
        }
    }
    pub fn player(who: PlayerExpr) -> Self {
        Self {
            place: Place::Players { who },
            is: Pred::default(),
        }
    }
    /// CR 115.4: "any target": a creature, player or planeswalker. Battle
    /// cards are not admitted.
    pub fn any_target() -> Vec<Self> {
        vec![
            Self::permanent(Pred(vec![Atom::AnyType {
                kinds: vec![CardKind::Creature, CardKind::Planeswalker],
            }])),
            Self::player(PlayerExpr::EachPlayer),
        ]
    }
    /// CR 115.4: a creature or planeswalker, whatever else it must be.
    pub fn damageable(&self) -> bool {
        self.place == Place::Battlefield && self.is.damageable()
    }
}

/// Where the fact an atom tests exists. An atom asked elsewhere has no
/// answer, so its description is refused when the card compiles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FoundOn {
    pub permanent: bool,
    pub card: bool,
    pub spell: bool,
    pub ability: bool,
}

impl FoundOn {
    pub(crate) const NOWHERE: Self = Self {
        permanent: false,
        card: false,
        spell: false,
        ability: false,
    };
    const ALL: Self = Self {
        permanent: true,
        card: true,
        spell: true,
        ability: true,
    };
    pub(crate) const CARD: Self = Self {
        permanent: false,
        spell: false,
        ..Self::CHARACTERISTIC
    };
    /// What every object but an ability has.
    const CHARACTERISTIC: Self = Self {
        ability: false,
        ..Self::ALL
    };
    /// Status, combat, counters and attachments (CR 110.5, 506.4).
    pub(crate) const PERMANENT: Self = Self {
        card: false,
        spell: false,
        ..Self::CHARACTERISTIC
    };
    pub(crate) const SPELL: Self = Self {
        spell: true,
        ..Self::NOWHERE
    };

    pub(crate) fn or(self, other: Self) -> Self {
        Self {
            permanent: self.permanent || other.permanent,
            card: self.card || other.card,
            spell: self.spell || other.spell,
            ability: self.ability || other.ability,
        }
    }

    /// Where the members of `zone` are.
    pub(crate) fn within(zone: &ZoneExpr) -> Self {
        match zone {
            ZoneExpr::Battlefield => Self::PERMANENT,
            ZoneExpr::Stack => Self::SPELL,
            ZoneExpr::NotBattlefield => Self::CARD.or(Self::SPELL),
            _ => Self::CARD,
        }
    }

    /// Whether the fact exists wherever `place` says the object may be.
    pub(crate) fn covers(self, place: Self) -> bool {
        self.or(place) == self
    }
}

impl Atom {
    pub(crate) fn found_on(&self) -> FoundOn {
        match self {
            Self::Type { .. }
            | Self::AnyType { .. }
            | Self::Subtype { .. }
            | Self::Supertype { .. }
            | Self::ManaCostX {}
            | Self::Layout { .. }
            | Self::Named { .. }
            | Self::Color { .. }
            | Self::Chosen { .. }
            | Self::SharesValue { .. }
            | Self::Keyword { .. }
            | Self::Power { .. }
            | Self::Toughness { .. }
            | Self::ManaValue { .. }
            | Self::Has { .. }
            | Self::Parity { .. }
            // CR 108.3, 903.3: about the card itself.
            | Self::OwnedBy { .. }
            | Self::CommanderOf { .. } => FoundOn::CHARACTERISTIC,
            // CR 109.4: only an object on the stack or the battlefield has one.
            Self::ControlledBy { .. } => FoundOn {
                card: false,
                ..FoundOn::ALL
            },
            // CR 607.2a: only a card is exiled with something.
            Self::Related {
                kind: crate::kir::LinkKind::Exiled,
                ..
            } => FoundOn {
                card: true,
                ..FoundOn::NOWHERE
            },
            Self::Marked { .. }
            | Self::Tapped
            | Self::Untapped
            | Self::Attacking { .. }
            | Self::Blocking { .. } | Self::Blocked { .. }
            | Self::Unblocked
            | Self::Modified
            | Self::Equipped | Self::Enchanted | Self::BackFaceUp
            | Self::Related { .. } | Self::AttachedTo { .. }
            | Self::Attached { .. } => FoundOn::PERMANENT,
            // CR 708.4: a spell may be cast face down.
            Self::FaceUp | Self::FaceDown => FoundOn {
                spell: true,
                ..FoundOn::PERMANENT
            },
            Self::Is { .. } | Self::IsNot { .. } => FoundOn::ALL,
            // CR 115.1: spells and abilities have targets, and abilities a source.
            Self::Targets { .. } => FoundOn {
                spell: true,
                ability: true,
                ..FoundOn::NOWHERE
            },
            Self::From { .. } => FoundOn {
                ability: true,
                ..FoundOn::NOWHERE
            },
            // CR 111.7, 122.1, 400.7: a token is one until it ceases to exist,
            // a card in exile can have counters, and each has its own events
            // in this game.
            Self::Token | Self::Counters { .. } | Self::History { .. } => FoundOn {
                spell: false,
                ..FoundOn::CHARACTERISTIC
            },
            Self::AnyOf { .. } | Self::Not { .. } => self
                .parts()
                .iter()
                .flat_map(|part| &part.0)
                .map(Self::found_on)
                .fold(FoundOn::ALL, |all, one| FoundOn {
                    permanent: all.permanent && one.permanent,
                    card: all.card && one.card,
                    spell: all.spell && one.spell,
                    ability: all.ability && one.ability,
                }),
        }
    }
}
