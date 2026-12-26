use crate::{CardKind, EvaluationStage, Quantity, kir};
use kir::{Atom, Place, PlayerExpr, Pred, StackPlace, TargetKind, ZoneExpr};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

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
    #[serde(default, skip_serializing_if = "Picker::is_you")]
    pub picker: Picker,
    pub stage: EvaluationStage,
    /// What each pick may be: a thing of any one of these kinds.
    pub things: Vec<TargetKind>,
    /// How many objects or players this one use of "target" announces.
    #[serde(default, skip_serializing_if = "TargetNumber::is_one")]
    pub number: TargetNumber,
    /// Earlier groups that "other" requires to name distinct objects (CR 115.3).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub distinct_from: Vec<u32>,
    /// What the members of this group must satisfy as a whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub together: Option<Together>,
}

/// CR 601.2c, 603.3d, 700.2a-b, 700.2e: who chooses targets or modes.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Picker {
    /// The controller of the spell or ability.
    #[default]
    You,
    /// "Of an opponent's choice": an opponent the controller decides on.
    Opponent,
    /// "Of their choice": a player known as the choice is made. Another the
    /// controller decides on, once that player has left (CR 800.4g).
    Player { who: PlayerExpr },
    /// "At random."
    Chance,
}

impl Picker {
    pub fn is_you(&self) -> bool {
        *self == Self::You
    }
    /// Each pick names the player who chose it ([`kir::Ref::PickPlayer`]).
    pub fn is_another(&self) -> bool {
        matches!(self, Self::Opponent | Self::Player { .. })
    }
}

/// CR 601.2c, 608.2b: a condition on the members of one target group as a
/// whole. One member or none always satisfies a comparison between members.
#[mtg_de::via_value(crate)]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "rule", rename_all = "snake_case", deny_unknown_fields)]
pub enum Together {
    /// "From a single graveyard" (CR 404.1: the owner's), "controlled by the
    /// same player". `with` is the target that names that player: "target
    /// cards from target player's graveyard".
    Same {
        by: Compared,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        with: Option<u32>,
    },
    /// "With different names", "controlled by different players".
    Different { by: Compared },
    /// "With total mana value 8 or less".
    TotalAtMost {
        stat: kir::Stat,
        amount: kir::Amount,
    },
    /// CR 702.122a: "with total power 4 or greater", of what a cost takes.
    TotalAtLeast {
        stat: kir::Stat,
        amount: kir::Amount,
    },
    /// "A white card, a blue card, and a black card": each one fits a
    /// description of its own.
    Each { of: Vec<kir::Pred> },
}

/// What two members of a group are compared by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Compared {
    Owner,
    Controller,
    Name,
    /// CR 205.2a: a card type.
    CardType,
    /// CR 110.4: a card type a permanent can have.
    PermanentType,
    /// CR 205.3m: a creature type.
    CreatureType,
    /// CR 205.3i: any two share one.
    LandType,
    /// CR 105.2: a color; what is colorless has none.
    Color,
    Power,
    ManaValue,
}

/// CR 115.3, 601.2c: how many distinct members a target group announces. A
/// computed number is read once, as the targets are announced, and reads only
/// what exists then ([`kir::Amount::known_at_announcement`]).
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
    /// One pick for each of `players`, or up to one where `least` is 0.
    pub fn one_for_each(players: kir::PlayerExpr, least: u32) -> Self {
        Self {
            each: Some(players),
            ..Self::between(least, 1)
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

/// How the runtime announces a target group, which decides the payment path
/// of an activated ability (CR 601.2c, 602.2b).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetRoute {
    /// Permanents and cards in graveyards.
    Object,
    /// CR 115.4: players and permanents alike.
    Entity,
    Player,
    Stack,
    StackOrBattlefield,
}

/// CR 400.7, 608.2b: public object incarnations a target may name.
/// Non-object domains have no such projection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TargetZones {
    pub battlefield: bool,
    pub graveyard: bool,
    pub exile: bool,
}

impl TargetSpec {
    /// Each pick was made for a player its description can name
    /// ([`kir::Ref::PickPlayer`]).
    pub fn names_pick_player(&self) -> bool {
        self.number.each.is_some() || self.picker.is_another()
    }

    pub fn object_zones(&self) -> Option<TargetZones> {
        let mut zones = TargetZones::default();
        for kind in &self.things {
            match kind.place {
                Place::Battlefield => zones.battlefield = true,
                Place::Cards {
                    zone: ZoneExpr::Graveyard { .. } | ZoneExpr::Graveyards,
                } => zones.graveyard = true,
                Place::Cards {
                    zone: ZoneExpr::Exile,
                } => zones.exile = true,
                _ => return None,
            }
        }
        (!self.things.is_empty()).then_some(zones)
    }

    /// `None` for a mixture of places nothing announces together.
    pub fn route(&self) -> Option<TargetRoute> {
        let (mut objects, mut cards, mut players, mut stack) = (false, false, false, false);
        for kind in &self.things {
            match kind.place {
                Place::Battlefield => objects = true,
                Place::Cards { .. } => cards = true,
                Place::Players { .. } => players = true,
                Place::Stack { .. } => stack = true,
            }
        }
        Some(match (objects, cards, players, stack) {
            (true, _, false, false) | (false, true, false, false) => TargetRoute::Object,
            (true, false, true, false) => TargetRoute::Entity,
            (false, false, true, false) => TargetRoute::Player,
            (false, false, false, true) => TargetRoute::Stack,
            (true, false, false, true) => TargetRoute::StackOrBattlefield,
            _ => return None,
        })
    }

    /// The group's one kind, when it lists no other.
    fn only(&self) -> Option<&TargetKind> {
        match self.things.as_slice() {
            [kind] => Some(kind),
            _ => None,
        }
    }

    /// CR 109.2: what a permanent of this group must be, when the group
    /// names nothing else.
    pub fn permanent(&self) -> Option<&Pred> {
        self.only()
            .filter(|kind| kind.place == Place::Battlefield)
            .map(|kind| &kind.is)
    }

    /// CR 109.2, 115.4: whether every object this group can name is a
    /// permanent; a pick may still be a player.
    pub fn on_battlefield(&self) -> bool {
        self.permanent().is_some() || self.route() == Some(TargetRoute::Entity)
    }

    /// CR 404.1: the graveyards this group's cards are in and what they must
    /// be, when the group names nothing else.
    pub fn graveyard(&self) -> Option<(&ZoneExpr, &Pred)> {
        match self.only()? {
            TargetKind {
                place: Place::Cards { zone },
                is,
            } if matches!(zone, ZoneExpr::Graveyard { .. } | ZoneExpr::Graveyards) => {
                Some((zone, is))
            }
            _ => None,
        }
    }

    /// Only cards in the graveyard of the player who announces them.
    pub fn is_own_graveyard(&self) -> bool {
        matches!(self.graveyard(), Some((ZoneExpr::Graveyard { of }, _)) if of.is_you())
    }

    /// CR 601.2c: a player whose target slot constrains this occurrence.
    pub fn related_player(&self) -> Option<u32> {
        match &self.together {
            Some(Together::Same { with, .. }) => *with,
            _ => None,
        }
    }

    /// CR 404.1: the one player announced to own every card of this group.
    pub fn owned_by(&self) -> Option<PlayerExpr> {
        match (self.graveyard()?.0, &self.together) {
            (ZoneExpr::Graveyard { of }, _) if of.is_you() => Some(of.clone()),
            (_, Some(Together::Same { with, .. })) => with.map(PlayerExpr::target),
            _ => None,
        }
    }

    /// CR 112.1, 113.1c: the sorts of objects on the stack this group names,
    /// when it names nothing else.
    pub fn stack(&self) -> Option<StackPlace> {
        let mut places = self.things.iter().map(|kind| match kind.place {
            Place::Stack { holds } => Some(holds),
            _ => None,
        });
        places
            .next()?
            .and_then(|first| places.try_fold(first, |all, one| Some(all.or(one?))))
    }

    /// CR 102.1: the players this group names, when it names nothing else.
    pub fn players(&self) -> Option<&PlayerExpr> {
        match &self.only()?.place {
            Place::Players { who } => Some(who),
            _ => None,
        }
    }

    pub fn is_player(&self) -> bool {
        self.players().is_some()
    }

    /// Every pick is a permanent and the description requires a creature.
    /// A subtype alone may also name a kindred permanent (CR 308.2).
    pub fn is_creature(&self) -> bool {
        self.permanent().is_some_and(Pred::only_creatures)
    }

    /// CR 608.2h: the resolving frame records the current or last-known
    /// controller of a pick: a permanent, or a spell or ability on the stack.
    pub fn records_controller(&self) -> bool {
        self.permanent().is_some() || self.stack().is_some()
    }

    /// CR 601.2c: how a per-player pick is limited to its own player: the
    /// cards in that player's graveyard, or the permanents they control.
    pub fn pick_atom(&self) -> Atom {
        let player = PlayerExpr::Is {
            who: kir::Ref::PickPlayer,
        };
        if self.graveyard().is_some() {
            Atom::OwnedBy { player }
        } else {
            Atom::ControlledBy { player }
        }
    }

    /// CR 109.2a, 608.2b: the slot must name a creature card in a graveyard.
    pub fn graveyard_creature(&self) -> bool {
        (self.graveyard()).is_some_and(|(_, is)| is.only_creatures())
    }

    /// CR 702.5a: the target of an Aura spell, which is also its enchant
    /// ability.
    pub fn enchant(host: TargetKind) -> Self {
        Self::new(0, "attachment-host", vec![host])
    }

    /// CR 702.103b: "enchant creature", which a bestowed spell gains.
    pub fn enchant_creature() -> Self {
        Self::enchant(TargetKind::permanent(Pred::creatures()))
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
        fn term(atom: &Atom) -> bool {
            match atom {
                Atom::Type { kind: k } => kind(k),
                Atom::Not { is } => matches!(is.0.as_slice(), [one] if term(one)),
                Atom::AnyType { kinds } => kinds.iter().all(kind),
                Atom::Supertype { .. } | Atom::Color { .. } | Atom::Subtype { .. } => true,
                _ => false,
            }
        }
        match (self.players(), self.permanent()) {
            (Some(players), _) => *players == PlayerExpr::EachPlayer,
            (_, Some(is)) => is.0.iter().all(|atom| match atom {
                Atom::ControlledBy { player } => player.is_you() || player.is_opponents_of_you(),
                Atom::AnyOf { alternatives } => {
                    alternatives.len() > 1
                        && alternatives.iter().all(
                            |alternative| matches!(alternative.0.as_slice(), [one] if term(one)),
                        )
                }
                atom => term(atom),
            }),
            _ => false,
        }
    }
}
