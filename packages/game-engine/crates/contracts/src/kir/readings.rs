//! CR 613: what a description needs to know of the object it tests, and what
//! the place that asks it supplies. One row per [`Atom`] ([`Atom::needs`]),
//! one per place ([`Site`]); a card compiles when each row it uses meets its
//! place, and the engine reads by the same rows.
use super::places::FoundOn;
use super::*;

/// What one description reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Needs {
    /// CR 613.1: the last layer that can change an answer; `None` when no
    /// layer does.
    pub settled: Option<Layer>,
    /// CR 506.4: whether the object attacks or blocks.
    pub combat: bool,
    /// CR 208.1: power or toughness, its own or another's.
    pub stats: bool,
    /// Something of the game besides the object, the ability's source and
    /// host, and who the players are.
    pub board: bool,
}

impl Needs {
    pub const ALL: Self = Self {
        settled: Some(LAST),
        combat: true,
        stats: true,
        board: true,
    };

    fn settled(layer: Layer) -> Self {
        Self {
            settled: Some(layer),
            ..Self::default()
        }
    }

    pub fn and(self, other: Self) -> Self {
        Self {
            settled: self.settled.max(other.settled),
            combat: self.combat || other.combat,
            stats: self.stats || other.stats,
            board: self.board || other.board,
        }
    }

    /// Whether an answer waits for `layer`.
    pub fn waits_for(self, layer: Layer) -> bool {
        self.settled >= Some(layer)
    }
}

/// The layers after which power and toughness are final (CR 613.4).
const LAST: Layer = Layer::PowerToughnessModify;

fn names_other_players(player: &PlayerExpr) -> bool {
    match player {
        PlayerExpr::EachPlayer
        | PlayerExpr::Is {
            who:
                Ref::AttachedPlayer
                | Ref::Controller {
                    role: ControllerRole::StaticController,
                },
        }
        | PlayerExpr::ControllerOf {
            object: Ref::Source,
        }
        | PlayerExpr::OwnerOf {
            object: Ref::Source,
        } => false,
        PlayerExpr::OpponentsOf { player } => names_other_players(player),
        PlayerExpr::Union { members } => members.iter().any(names_other_players),
        _ => true,
    }
}

impl Atom {
    pub fn needs(&self) -> Needs {
        let own = |object: &Ref| matches!(object, Ref::Source | Ref::AttachedTo);
        match self {
            // CR 613.1a, 613.2: copiable values change only in layer 1.
            Self::Named { .. } | Self::NotNamed { .. } | Self::ManaCostX {} => {
                Needs::settled(Layer::Copy)
            }
            Self::ManaValue { value, .. } => Needs {
                stats: value.as_fixed().is_none(),
                board: value.as_fixed().is_none(),
                ..Needs::settled(Layer::Copy)
            },
            Self::ControlledBy { player } => Needs {
                board: names_other_players(player),
                ..Needs::settled(Layer::Control)
            },
            Self::Type { .. }
            | Self::NotType { .. }
            | Self::AnyType { .. }
            | Self::Subtype { .. }
            | Self::NotSubtype { .. }
            | Self::Supertype { .. }
            | Self::NotSupertype { .. }
            | Self::SourceChosenCreatureType {} => Needs::settled(Layer::Type),
            // CR 301.5a, 700.9: an attachment is told by its subtypes and
            // its controller.
            Self::Equipped | Self::Enchanted | Self::Modified => Needs::settled(Layer::Type),
            Self::Color { .. } | Self::NotColor { .. } | Self::SourceChosenColor {} => {
                Needs::settled(Layer::Color)
            }
            Self::Keyword { .. } | Self::NotKeyword { .. } => Needs::settled(Layer::Ability),
            // CR 208.4b: base values are final before any modification.
            Self::Power { value, base, .. } | Self::Toughness { value, base, .. } => Needs {
                stats: true,
                board: value.as_fixed().is_none(),
                ..Needs::settled(if *base {
                    Layer::PowerToughnessSet
                } else {
                    LAST
                })
            },
            // No layer changes a marker, a status, a counter or an owner.
            Self::ClassLevel { .. }
            | Self::Designated { .. }
            | Self::Tapped
            | Self::Untapped
            | Self::Token
            | Self::NotToken
            | Self::Transformed
            | Self::Counters { .. } => Needs::default(),
            Self::OwnedBy { player } | Self::CommanderOf { player } => Needs {
                board: names_other_players(player),
                ..Needs::default()
            },
            Self::FaceUp | Self::FaceDown => Needs {
                board: true,
                ..Needs::default()
            },
            Self::Attacking { defender } => Needs {
                combat: true,
                board: defender
                    .as_ref()
                    .is_some_and(|test| test.filter_reads_board()),
                ..Needs::default()
            },
            Self::Unblocked => Needs {
                combat: true,
                ..Needs::default()
            },
            Self::Blocking { attacker: other } | Self::Blocked { by: other } => Needs {
                combat: true,
                board: other.as_ref().is_some_and(|other| !own(other)),
                ..Needs::default()
            },
            Self::Is { object } | Self::IsNot { object } | Self::AttachedTo { host: object } => {
                Needs {
                    board: !own(object),
                    ..Needs::default()
                }
            }
            // What these compare with may be anything.
            Self::SharesValue { .. }
            | Self::ChosenValue { .. }
            | Self::History { .. }
            | Self::Targets { .. }
            | Self::From { .. } => Needs::ALL,
            Self::AnyOf { alternatives } => alternatives
                .iter()
                .map(Pred::needs)
                .fold(Needs::default(), Needs::and),
        }
    }
}

impl Pred {
    pub fn needs(&self) -> Needs {
        self.0
            .iter()
            .map(Atom::needs)
            .fold(Needs::default(), Needs::and)
    }
}

/// CR 613: when a description is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moment {
    /// CR 613.8: among the type changes, after those applied so far.
    InLayer4,
    /// Before a layer begins, with every earlier one done.
    Below(Layer),
    /// All layers done.
    Now,
}

impl Moment {
    /// CR 613.6: an effect finds what it affects, and whether it applies, as
    /// its first layer begins.
    pub fn of_effect(first: Layer) -> Self {
        match first {
            Layer::Type => Self::InLayer4,
            first => Self::Below(first),
        }
    }

    /// CR 613.8a: a fact of the same layer would want an order among the
    /// effects that change it; only layer 4 has one.
    fn supplies(self, settled: Option<Layer>) -> bool {
        match self {
            Self::Now => true,
            Self::Below(layer) => settled < Some(layer),
            Self::InLayer4 => settled <= Some(Layer::Type),
        }
    }
}

/// One place in a card's static abilities that asks a description.
#[derive(Clone, Copy)]
pub(in crate::kir) struct Site<'a> {
    pub moment: Moment,
    /// Where the object may be.
    pub place: FoundOn,
    /// CR 607.2d: the card whose own entry choice a description may name.
    pub chooser: Option<&'a crate::Definition>,
    /// The players bound around it, one at a time.
    pub players: &'a [u32],
    /// CR 614.12: also asked of a permanent that is about to enter, which
    /// has no status, marker or part in combat yet.
    pub entering: bool,
}

impl<'a> Site<'a> {
    pub fn permanents(moment: Moment) -> Self {
        Self {
            moment,
            place: FoundOn::PERMANENT,
            chooser: None,
            players: &[],
            entering: false,
        }
    }

    pub fn within(self, zone: &ZoneExpr) -> Self {
        let place = match zone {
            ZoneExpr::Battlefield => FoundOn::PERMANENT,
            ZoneExpr::Stack => FoundOn::SPELL,
            ZoneExpr::NotBattlefield => FoundOn::CARD.or(FoundOn::SPELL),
            _ => FoundOn::CARD,
        };
        Self { place, ..self }
    }

    fn player(&self, player: &PlayerExpr) -> bool {
        super::statics::player_is_bound(player)
            || matches!(player, PlayerExpr::Is { who: Ref::BoundVar { id } } if self.players.contains(id))
    }

    /// Whether every term of `pred` has an answer here.
    pub fn answers(&self, pred: &Pred) -> bool {
        pred.0.iter().all(|atom| self.answers_atom(atom))
    }

    fn answers_atom(&self, atom: &Atom) -> bool {
        if let Atom::AnyOf { alternatives } = atom {
            // A player bound around the description is told from the rest of
            // it, so only a term of its own names one.
            let part = Site {
                players: &[],
                ..*self
            };
            return !alternatives.is_empty() && alternatives.iter().all(|p| part.answers(p));
        }
        atom.found_on().covers(self.place)
            && self.moment.supplies(atom.needs().settled)
            && self.binds(atom)
    }

    /// Whether what `atom` compares the object with is known here.
    fn binds(&self, atom: &Atom) -> bool {
        let settled = self.moment == Moment::Now;
        match atom {
            Atom::AnyType { kinds } => !kinds.is_empty(),
            Atom::Subtype { subtype } | Atom::NotSubtype { subtype } => !subtype.is_empty(),
            Atom::ControlledBy { player } => self.player(player),
            Atom::OwnedBy { player } | Atom::CommanderOf { player } => {
                super::statics::player_is_bound(player)
            }
            Atom::ManaValue { value, .. }
            | Atom::Power { value, .. }
            | Atom::Toughness { value, .. } => value.as_fixed().is_some(),
            Atom::Counters { counter, value, .. } => counter_test_valid(counter.as_ref(), value),
            Atom::IsNot { object } => *object == Ref::Source,
            Atom::SourceChosenColor {} => self.chooser.is_some_and(|d| entry_choice(d, true)),
            Atom::SourceChosenCreatureType {} => {
                self.chooser.is_some_and(|d| entry_choice(d, false))
            }
            // CR 613.8: another permanent's controller isn't asked in layers.
            Atom::Attacking {
                defender: Some(test),
            } => {
                !self.entering
                    && if settled {
                        test.filter_readable()
                    } else {
                        !test.filter_reads_board()
                    }
            }
            Atom::Attacking { defender: None } | Atom::Unblocked => !self.entering,
            Atom::Blocking { attacker: other } | Atom::Blocked { by: other } => {
                !self.entering
                    && (other.as_ref())
                        .is_none_or(|other| matches!(other, Ref::Source | Ref::AttachedTo))
            }
            // Closed: a goaded creature is told by other static abilities,
            // which wait for these layers.
            Atom::Designated {
                designation: ObjectDesignation::Goaded,
            } => settled && !self.entering,
            // Closed: no reader here knows an unlocked door (CR 709.5c) or
            // what exiled a card.
            Atom::Designated {
                designation: ObjectDesignation::Unlocked { .. } | ObjectDesignation::Exiled { .. },
            } => false,
            Atom::Designated {
                designation:
                    ObjectDesignation::Monstrous
                    | ObjectDesignation::Prepared
                    | ObjectDesignation::RingBearer,
            }
            | Atom::Tapped
            | Atom::Untapped
            | Atom::FaceUp
            | Atom::FaceDown
            | Atom::Transformed => !self.entering,
            // CR 613.8: what is attached is told by types layer 4 settles.
            Atom::Equipped | Atom::Enchanted | Atom::Modified => {
                !self.entering && self.moment != Moment::InLayer4
            }
            Atom::Type { .. }
            | Atom::NotType { .. }
            | Atom::Supertype { .. }
            | Atom::NotSupertype { .. }
            | Atom::ManaCostX {}
            | Atom::Named { .. }
            | Atom::NotNamed { .. }
            | Atom::Color { .. }
            | Atom::NotColor { .. }
            | Atom::Keyword { .. }
            | Atom::NotKeyword { .. }
            | Atom::Token
            | Atom::NotToken => true,
            // Closed: a static ability binds none of these.
            Atom::ClassLevel { .. }
            | Atom::Is { .. }
            | Atom::SharesValue { .. }
            | Atom::ChosenValue { .. }
            | Atom::AttachedTo { .. }
            | Atom::History { .. }
            | Atom::Targets { .. }
            | Atom::From { .. }
            | Atom::AnyOf { .. } => false,
        }
    }

    /// CR 400.2, 402.3, 404.2: whether the public set `set` can be counted
    /// here: permanents, cards in graveyards, or how many cards a hand holds.
    pub fn counts(&self, set: &SetExpr) -> bool {
        let SetExpr::Matching { zone, filter } = set else {
            return *set
                == SetExpr::One {
                    object: Ref::Source,
                };
        };
        let members = self.within(zone);
        match zone {
            ZoneExpr::Battlefield | ZoneExpr::Graveyards => members.answers(filter),
            ZoneExpr::Graveyard { of } => self.player(of) && members.answers(filter),
            ZoneExpr::Hand { of } => self.player(of) && filter.is_empty(),
            ZoneExpr::Anywhere
            | ZoneExpr::Library { .. }
            | ZoneExpr::Exile
            | ZoneExpr::Stack
            | ZoneExpr::NotBattlefield => false,
        }
    }
}
