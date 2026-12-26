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
                }
                | Ref::Answer { .. },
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
            Self::Named { .. } | Self::ManaCostX {} => Needs::settled(Layer::Copy),
            Self::ManaValue { value, .. } => Needs {
                stats: value.as_fixed().is_none(),
                board: value.as_fixed().is_none(),
                ..Needs::settled(Layer::Copy)
            },
            Self::Parity { stat, .. } => match stat {
                Stat::ManaValue => Needs::settled(Layer::Copy),
                Stat::Power | Stat::Toughness => Needs {
                    stats: true,
                    ..Needs::settled(LAST)
                },
            },
            Self::ControlledBy { player } => Needs {
                board: names_other_players(player),
                ..Needs::settled(Layer::Control)
            },
            Self::Type { .. }
            | Self::AnyType { .. }
            | Self::Subtype { .. }
            | Self::Supertype { .. } => Needs::settled(Layer::Type),
            // CR 301.5a, 700.9: an attachment is told by its subtypes and
            // its controller.
            Self::Equipped | Self::Enchanted | Self::Modified => Needs::settled(Layer::Type),
            Self::Color { .. } => Needs::settled(Layer::Color),
            // CR 607.2d: a quality of the kind the source chose.
            Self::Chosen { what, of, .. } if of.answer_link().is_some() => match what {
                ValueKind::Colors => Needs::settled(Layer::Color),
                _ => Needs::settled(Layer::Type),
            },
            Self::Keyword { .. } | Self::Has { .. } => Needs::settled(Layer::Ability),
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
            Self::Marked { .. }
            | Self::Tapped
            | Self::DealtDamage
            | Self::Untapped
            | Self::Token
            | Self::BackFaceUp
            | Self::Layout { .. }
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
            Self::Related { .. } => Needs {
                board: true,
                ..Needs::default()
            },
            Self::Attached { to } => Needs {
                board: true,
                ..to.needs()
            },
            Self::Is { object } | Self::IsNot { object } | Self::AttachedTo { host: object } => {
                Needs {
                    board: !own(object),
                    ..Needs::default()
                }
            }
            // CR 613.4c: with one permanent, settled as the count is.
            Self::SharesValue {
                characteristic,
                set:
                    SetExpr::One {
                        object: Ref::Source | Ref::AttachedTo | Ref::BoundVar { .. },
                    },
            } => Needs {
                board: true,
                ..characteristic.needs()
            },
            Self::History { query, .. }
                if matches!(
                    query.event,
                    HistoryEvent::Move {
                        candidate: true,
                        ..
                    }
                ) =>
            {
                Needs::default()
            }
            // What these compare with may be anything.
            Self::SharesValue { .. }
            | Self::Chosen { .. }
            | Self::History { .. }
            | Self::Targets { .. }
            | Self::From { .. } => Needs::ALL,
            Self::AnyOf { .. } | Self::Not { .. } => self
                .parts()
                .iter()
                .map(Pred::needs)
                .fold(Needs::default(), Needs::and),
        }
    }
}

impl Stat {
    pub fn needs(self) -> Needs {
        match self {
            Self::Power | Self::Toughness => Needs {
                stats: true,
                ..Needs::settled(LAST)
            },
            // CR 202.3b: a copiable value.
            Self::ManaValue => Needs::settled(Layer::Copy),
        }
    }
}

impl DistinctCharacteristic {
    pub fn needs(self) -> Needs {
        match self {
            Self::Name | Self::ManaValue => Needs::settled(Layer::Copy),
            Self::CardType | Self::BasicLandType | Self::CreatureType => {
                Needs::settled(Layer::Type)
            }
            Self::Color => Needs::settled(Layer::Color),
            Self::CounterKind => Needs::default(),
            Self::Power => Stat::Power.needs(),
        }
    }
}

impl SharedCharacteristic {
    pub fn needs(self) -> Needs {
        match self {
            Self::Name => Needs::settled(Layer::Copy),
            Self::CreatureType | Self::CardType => Needs::settled(Layer::Type),
            Self::Color => Needs::settled(Layer::Color),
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
    /// CR 613.8: after every ability change that isn't given by abilities.
    AfterAbilities,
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
    /// effects that change it.
    pub(in crate::kir) fn supplies(self, settled: Option<Layer>) -> bool {
        match self {
            Self::Now => true,
            Self::Below(layer) => settled < Some(layer),
            Self::InLayer4 => settled <= Some(Layer::Type),
            Self::AfterAbilities => settled <= Some(Layer::Ability),
        }
    }
}

/// One place in a card's static abilities that asks a description.
#[derive(Clone, Copy)]
pub(in crate::kir) struct Site {
    pub moment: Moment,
    /// Where the object may be.
    pub place: FoundOn,
    /// CR 607.2d: what the choosing abilities of its card answer with.
    pub links: Links,
    /// The players bound around it, one at a time.
    pub members: Members,
    /// CR 614.12: also asked of a permanent that is about to enter, which
    /// has no status, marker or part in combat yet.
    pub entering: bool,
    /// CR 717.2a: the thing described is the ability's own source.
    pub own: bool,
    /// CR 611.3a: a count for the permanents an effect changes, which may
    /// leave out or be compared with what the source is attached to, or with
    /// the changed one, bound as this.
    pub changing: Option<Option<u32>>,
}

impl Site {
    pub fn permanents(moment: Moment) -> Self {
        Self {
            moment,
            place: FoundOn::PERMANENT,
            links: Links::default(),
            members: Members::NONE,
            entering: false,
            own: false,
            changing: None,
        }
    }

    pub fn within(self, zone: &ZoneExpr) -> Self {
        Self {
            place: FoundOn::within(zone),
            ..self
        }
    }

    /// Whether `object` is the one a counting effect changes.
    fn changed(&self, object: &Ref) -> bool {
        self.changing.is_some_and(|member| match object {
            Ref::Source | Ref::AttachedTo => true,
            Ref::BoundVar { id } => member == Some(*id),
            _ => false,
        })
    }

    /// Whether every term of `pred` has an answer here.
    pub fn answers(&self, pred: &Pred) -> bool {
        described(self, pred).is_ok()
    }

    /// CR 400.2, 402.3, 404.2: whether the public set `set` can be counted
    /// here: permanents, cards in graveyards, or how many cards a hand holds.
    pub fn counts(&self, set: &SetExpr) -> bool {
        if let SetExpr::Union { parts } = set {
            return parts.iter().all(|set| self.counts(set));
        }
        let SetExpr::Matching { zone, filter } = set else {
            return *set
                == SetExpr::One {
                    object: Ref::Source,
                };
        };
        // CR 614.12: an entrant counts what was there before it.
        let members = Self {
            entering: false,
            ..self.within(zone)
        };
        match zone {
            ZoneExpr::Battlefield | ZoneExpr::Graveyards | ZoneExpr::Exile => {
                members.answers(filter)
            }
            ZoneExpr::Graveyard { of } => {
                (self.player(of)
                    || matches!(
                        of,
                        PlayerExpr::ControllerOf {
                            object: Ref::AttachedTo
                        }
                    ))
                    && members.answers(filter)
            }
            ZoneExpr::Hand { of } => {
                (self.player(of)
                    || matches!(
                        of,
                        PlayerExpr::ControllerOf {
                            object: Ref::AttachedTo
                        }
                    ))
                    && filter.is_empty()
            }
            ZoneExpr::Anywhere
            | ZoneExpr::Library { .. }
            | ZoneExpr::Command { .. }
            | ZoneExpr::Stack
            | ZoneExpr::NotBattlefield => false,
        }
    }
}

impl Knows for Site {
    fn here(&self) -> FoundOn {
        self.place
    }
    fn moment(&self) -> Moment {
        self.moment
    }
    fn player(&self, player: &PlayerExpr) -> bool {
        self.owner(player) || self.members.names(player)
    }
    fn owner(&self, player: &PlayerExpr) -> bool {
        match player.answer_link() {
            Some(_) => self.links.names(player),
            None => super::statics::player_is_bound(player),
        }
    }
    fn object(&self, object: &Ref, names: Compared) -> bool {
        match names {
            Compared::Same => false,
            Compared::Other => *object == Ref::Source || self.changed(object),
            Compared::Related => matches!(object, Ref::Source | Ref::AttachedTo),
        }
    }
    fn shares(&self, characteristic: SharedCharacteristic, set: &SetExpr) -> bool {
        characteristic != SharedCharacteristic::Name
            && matches!(set, SetExpr::One { object } if self.changed(object))
    }
    fn history(&self, query: &HistoryQuery) -> Result<(), KirError> {
        if !self.entering
            && self.place == FoundOn::PERMANENT
            && query.window == HistoryWindow::Turn
            && matches!(
                query.event,
                HistoryEvent::Move {
                    candidate: true,
                    to: HistoryZone::Battlefield,
                    ..
                }
            )
            && query.event.sampled()
        {
            return super::described::candidate_history(query);
        }
        Err(KirError::Unaudited("static:history".into()))
    }
    fn level(&self) -> bool {
        self.own
    }
    fn answer(&self, what: ValueKind, of: &Ref) -> bool {
        self.links.answers(of, what)
    }

    fn closed(&self, atom: &Atom, part: bool) -> bool {
        let settled = self.moment == Moment::Now;
        match atom {
            // A player bound around the description is told from the rest of
            // it, so only a term of its own names one.
            Atom::ControlledBy { player } => part && self.members.names(player),
            // CR 613.8: another permanent's controller isn't asked in layers.
            Atom::Attacking {
                defender: Some(test),
            } => self.entering || !settled && test.filter_reads_board(),
            // Closed: a goaded creature is told by other static abilities,
            // which wait for these layers.
            Atom::Marked {
                name: MarkName::Goaded,
                ..
            } => !settled || self.entering,
            // Closed: no reader here knows an unlocked door (CR 709.5c) or
            // what exiled a card, a host, or the counters of a card.
            Atom::Marked {
                name: MarkName::Unlocked,
                ..
            }
            | Atom::Related { .. }
            | Atom::AttachedTo { .. }
            | Atom::Attached { .. } => true,
            // The whole count is read for the changed one, not a part of it.
            Atom::IsNot { object } if part => self.changed(object),
            Atom::SharesValue { .. } => part,
            Atom::Counters { .. } => self.place.card,
            // CR 613.8: what is attached is told by types layer 4 settles.
            Atom::Has { .. } => self.entering || self.moment == Moment::InLayer4,
            Atom::Equipped | Atom::Enchanted | Atom::Modified => {
                self.entering || self.moment == Moment::InLayer4
            }
            Atom::Attacking { .. }
            | Atom::Unblocked
            | Atom::Blocking { .. }
            | Atom::Blocked { .. }
            | Atom::Marked { .. }
            | Atom::Tapped
            | Atom::DealtDamage
            | Atom::Untapped
            | Atom::FaceUp
            | Atom::FaceDown
            | Atom::BackFaceUp => self.entering,
            _ => false,
        }
    }
}
