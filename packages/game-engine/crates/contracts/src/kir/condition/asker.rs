//! What an ability knows of the game when it asks a condition outside its own
//! resolution and outside the layers. The engine reads each through one
//! reader (`Binder`), so only what the moment has is asked here.
use crate::kir::described::{Compared, Knows, Members, candidate_history, everyone};
use crate::kir::history::Recall;
use crate::kir::{
    Amount, Answer, Ask, Atom, Cond, DistinctCharacteristic, EventAct, EventObjectRole,
    EventPattern, Fact, FoundOn, Held, HistoryQuery, KirError, Math, OfPlayer, OfThing, OfThings,
    Past, PhaseKind, PlayerExpr, Ref, SetExpr, SharedCharacteristic, Stat, ZoneExpr, asked,
    described, numbered,
};
use crate::{Color, FunctioningZone};

/// What is known of the source of the ability that asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    /// It has none, or none a card's facts can be read of.
    Unknown,
    /// It is there (CR 602.5, 604.1).
    There,
    /// CR 603.10a, 608.2h: as it is, or as it last was.
    Kept,
    /// CR 400.7, 611.2b: once it has left, nothing is known.
    WhileThere,
}

/// Who asks a condition, and what the game then knows.
#[derive(Clone, Copy, Debug)]
pub struct Asker<'a> {
    source: Source,
    /// CR 603.4: the event of the triggered ability that asks.
    event: Option<&'a EventPattern>,
    /// CR 611.2c: the one object the effect that asks is on.
    recipient: bool,
    /// CR 601.2b: a spell that is being announced asks.
    announcing: bool,
    /// The players bound around the question.
    members: Members,
}

impl<'a> Asker<'a> {
    /// The game alone: no source, no event.
    pub const GAME: Asker<'static> = Asker {
        source: Source::Unknown,
        event: None,
        recipient: false,
        announcing: false,
        members: Members::NONE,
    };
    /// CR 602.5, 604.1, 605.3a: a permanent's own ability or rule, as it is
    /// used or applied.
    pub const PERMANENT: Asker<'static> = Asker {
        source: Source::There,
        ..Self::GAME
    };
    /// CR 113.6m: a card's own rule in the public zone where it functions.
    pub const CARD: Asker<'static> = Asker {
        source: Source::WhileThere,
        ..Self::GAME
    };
    /// CR 601.2b: a spell, as its modes or an alternative cost are chosen.
    pub const ANNOUNCED: Asker<'static> = Asker {
        announcing: true,
        ..Self::GAME
    };

    /// CR 603.4: a triggered ability, as its event occurs and again as it
    /// resolves.
    pub fn trigger(event: &'a EventPattern) -> Self {
        // CR 113.7a, 601.2a: a spell's own cast trigger may outlive it, and
        // nothing keeps the facts of a spell that left.
        let source = match event.functioning_zone() {
            _ if event.casts_source() => Source::Unknown,
            Some(FunctioningZone::Battlefield) => Source::Kept,
            _ => Source::WhileThere,
        };
        Self {
            source,
            event: Some(event),
            ..Asker::GAME
        }
    }

    /// CR 611.2b: an effect that lasts "as long as", with a permanent's
    /// ability as its `source`, and at most a `single` object it is on.
    pub fn lasting(source: bool, single: bool) -> Self {
        Self {
            source: if source {
                Source::WhileThere
            } else {
                Source::Unknown
            },
            recipient: single,
            ..Asker::GAME
        }
    }

    /// Whether this can answer `cond`.
    pub fn check(&self, cond: &Cond) -> Result<(), KirError> {
        // CR 601.2c, 603.2: a targeting trigger is checked amid an
        // announcement, before the game has settled.
        if self
            .event
            .is_some_and(|event| event.any(|one| one.act == EventAct::BecomesTarget))
        {
            return Err(unread("condition at a targeting trigger"));
        }
        asked(self, cond)
    }

    /// Whether this can always answer `amount`.
    pub(crate) fn reads(&self, amount: &Amount) -> Result<(), KirError> {
        numbered(self, amount)?;
        open(
            !amount.any_ask(|ask| super::lacks(self, ask)),
            "possibly absent amount",
        )
    }

    fn event_player(&self, player: &PlayerExpr) -> bool {
        let PlayerExpr::Is {
            who: Ref::EventPlayer { role },
        } = player
        else {
            return false;
        };
        self.event
            .is_some_and(|event| event.supplies_condition_player(*role))
    }

    /// CR 608.2h: a player a number is of.
    fn one(&self, player: &PlayerExpr) -> bool {
        player.is_you()
            || *player == PlayerExpr::active()
            || self.members.names(player)
            || self.event_player(player)
    }

    /// Where `object` is as it is read, when this knows it at all.
    fn thing(&self, object: &Ref) -> Option<FoundOn> {
        let known = match object {
            Ref::Source | Ref::AttachedTo => self.source != Source::Unknown,
            Ref::Recipient => self.recipient,
            Ref::EventObject { role } => {
                return self.event.and_then(|event| event_object(event, *role));
            }
            _ => false,
        };
        known.then_some(FoundOn::PERMANENT)
    }

    /// Whether nothing may be known of `object` when it is asked about.
    fn may_miss(&self, object: &Ref) -> bool {
        match object {
            Ref::Source => self.source == Source::WhileThere,
            Ref::EventObject { role } => {
                (self.event).is_none_or(|event| !event.supplies_object(*role))
            }
            // CR 301.5, 303.4: it may be attached to nothing.
            _ => true,
        }
    }

    fn within(&self, here: FoundOn) -> Within<'_> {
        Within { asker: self, here }
    }

    /// CR 400.2, 402.3, 404.2: whether the things of `set` are public.
    fn set(&self, set: &SetExpr) -> Result<(), KirError> {
        if let SetExpr::Union { parts } = set {
            super::super::check::union_shape(parts)?;
            // CR 608.2h: summing counts requires disjoint parts. A named
            // object may also belong to another part of this union.
            if parts.iter().any(|part| matches!(part, SetExpr::One { .. })) {
                return Err(unread("set"));
            }
            return parts.iter().try_for_each(|set| self.set(set));
        }
        match set {
            SetExpr::Matching { zone, filter } => match zone {
                ZoneExpr::Battlefield | ZoneExpr::Graveyards | ZoneExpr::Exile => {}
                ZoneExpr::Graveyard { of } => open(self.player(of), "player")?,
                // CR 401.3, 402.3: how many cards are there is public, what
                // they are is not.
                ZoneExpr::Hand { of } | ZoneExpr::Library { of } => {
                    open(self.player(of), "player")?;
                    return open(filter.is_empty(), "hidden_zone");
                }
                ZoneExpr::Anywhere
                | ZoneExpr::Command { .. }
                | ZoneExpr::Stack
                | ZoneExpr::NotBattlefield => return Err(unread("set")),
            },
            // CR 406.3, 607.2a: a face-down card is counted, unseen.
            SetExpr::Past {
                of: Past::Linked { .. },
                ..
            } => open(self.source != Source::Unknown, "set")?,
            SetExpr::One { object } => return open(self.thing(object).is_some(), "set"),
            _ => return Err(unread("set")),
        }
        let (here, filter) = match set {
            SetExpr::Matching { zone, filter } => (FoundOn::within(zone), filter),
            SetExpr::Past {
                of: Past::Linked { .. },
                filter,
                ..
            } => (FoundOn::CARD, filter),
            _ => return Ok(()),
        };
        if let SetExpr::Matching {
            zone: ZoneExpr::Exile,
            ..
        } = set
            && filter.is_ref(Ref::Source)
            && self.source != Source::Unknown
        {
            let mut suspended = crate::kir::Pred::suspended();
            suspended.0.push(Atom::Is {
                object: Ref::Source,
            });
            if *filter == suspended {
                return Ok(());
            }
        }
        described(&self.within(here), filter)
    }

    fn recalls(&self) -> Recall<'a> {
        Recall {
            event: self.event,
            source: self.source != Source::Unknown,
            announced: self.announcing,
            members: self.members,
            ..Recall::default()
        }
    }
}

/// CR 603.2, 608.2h: where an event's object was as the event knew it.
pub(in crate::kir) fn event_object(event: &EventPattern, role: EventObjectRole) -> Option<FoundOn> {
    if !event.supplies_object(role) && !event.may_supply_object(role) {
        return None;
    }
    let anywhere = || FoundOn::PERMANENT.or(FoundOn::SPELL).or(FoundOn::CARD);
    Some(match role {
        // CR 400.7e: the card it became.
        EventObjectRole::ZoneChangeSuccessor => FoundOn::CARD,
        EventObjectRole::Subject if event.is(EventAct::Discards) => FoundOn::CARD,
        _ if event.names_spell(role) => FoundOn::SPELL,
        // CR 120.1: a source of damage may be any object.
        EventObjectRole::Subject
            if event.any(|one| one.act == EventAct::DealsDamage)
                && !event.all(|one| one.thing().only_creatures()) =>
        {
            anywhere()
        }
        // CR 113.6: so may the source of an ability.
        EventObjectRole::Other if event.any(|one| one.act == EventAct::Activates) => anywhere(),
        _ => FoundOn::PERMANENT,
    })
}

impl Knows for Asker<'_> {
    fn here(&self) -> FoundOn {
        FoundOn::PERMANENT
    }
    fn binding(&self, var: u32) -> Option<Self> {
        let members = self.members.with(var)?;
        Some(Self { members, ..*self })
    }
    fn player(&self, player: &PlayerExpr) -> bool {
        everyone(player)
            || self.one(player)
            || matches!(player, PlayerExpr::OpponentsOf { player } if self.one(player))
    }
    fn measures(&self, ask: Ask<'_>) -> Result<(), KirError> {
        match ask {
            Ask::Things { set, fact } => {
                self.set(set)?;
                // CR 401.3, 402.3: only how many there are is public.
                let hidden =
                    |set: &SetExpr| matches!(set, SetExpr::Matching { zone, .. } if zone.hidden());
                let any_hidden = set.parts().iter().any(hidden);
                open(fact == OfThings::Number || !any_hidden, "hidden_zone")?;
                let stat = match fact {
                    OfThings::Greatest(stat) | OfThings::Least(stat) | OfThings::Total(stat) => {
                        stat != Stat::ManaValue
                    }
                    OfThings::Distinct(what) => what == DistinctCharacteristic::Power,
                    OfThings::Number | OfThings::Alike(_) | OfThings::Counters(_) => false,
                    OfThings::Other => return Err(unread("amount")),
                };
                // CR 208.3: only a creature has power or toughness.
                let creatures = set.parts().iter().all(|set| match set {
                    SetExpr::Matching { filter, .. }
                    | SetExpr::Past {
                        of: Past::Linked { .. },
                        filter,
                        ..
                    } => filter.only_creatures(),
                    _ => true,
                });
                open(!stat || creatures, "stat_of_noncreatures")
            }
            Ask::Thing { object, fact } => {
                open(self.thing(object).is_some(), "object")?;
                match fact {
                    OfThing::Stat(_) => Ok(()),
                    OfThing::Counters(kind) => open(kind.counts(), "counter_kind"),
                    OfThing::Upkeeps(player) => open(self.one(player), "player"),
                    OfThing::Blockers | OfThing::Merged => open(*object == Ref::Source, "object"),
                }
            }
            Ask::Player { who, fact } => {
                let known = match fact {
                    OfPlayer::Life | OfPlayer::StartingLife | OfPlayer::Party => self.one(who),
                    OfPlayer::Counters | OfPlayer::Number => self.player(who),
                    OfPlayer::Devotion(colors) => {
                        self.one(who) && !colors.is_empty() && !colors.contains(&Color::C)
                    }
                    OfPlayer::CommanderColors => false,
                };
                open(known, "player")
            }
            Ask::Past { query } => query.read_by(&self.recalls()),
            Ask::Held(held) => open(
                match held {
                    // CR 107.3m: the X of the spell that became the source,
                    // zero for any other entry.
                    Held::Number(Ref::AnnouncedX) => {
                        (self.event).is_some_and(|event| event.enters_itself())
                    }
                    Held::Number(Ref::EventAmount { role }) => {
                        (self.event).is_some_and(|event| event.supplies_amount(*role))
                    }
                    Held::Number(_)
                    | Held::Votes
                    | Held::Uses(_)
                    | Held::Share
                    | Held::Payments(_) => false,
                },
                "amount",
            ),
        }
    }
    fn works_out(&self, math: Math<'_>) -> Result<(), KirError> {
        match math {
            Math::Among(players) => open(self.player(players), "player_domain"),
            Math::Times(_)
            | Math::Fraction
            | Math::Sum(_)
            | Math::GreaterOf(_)
            | Math::Difference => Ok(()),
        }
    }
    fn may_lack(&self, ask: Ask<'_>) -> bool {
        ask.names_missing(&|object| self.may_miss(object))
    }
    fn states(&self, fact: Fact<'_>) -> Result<Answer, KirError> {
        let known = match fact {
            Fact::Is { object, is } => {
                let here = self.thing(object).ok_or_else(|| unread("satisfies"))?;
                let kept = object != &Ref::Source || self.source != Source::There;
                described(&OneThing(self.within(here), object, kept), is)?;
                let missing = (self.may_miss(object)
                    && !(*object == Ref::AttachedTo
                        && self.source == Source::Kept
                        && is.0.iter().all(|atom| matches!(atom, Atom::History { .. }))))
                    || is.any_object(&|object| self.may_miss(object));
                return Ok(Answer::sure(!missing));
            }
            Fact::Among { player, players } => {
                open(self.one(player) && self.player(players), "player")?;
                return Ok(Answer::Always);
            }
            Fact::Marked { players } => {
                open(self.player(players), "designation")?;
                // CR 800.4a: an event's player can have left the game, where
                // no rule says what "isn't the monarch" means.
                return Ok(Answer::sure(!self.event_player(players)));
            }
            // CR 118.12: only a resolving instruction records decisions.
            Fact::AsCast | Fact::Decision { .. } => false,
            Fact::Attackers { defender } => {
                (self.event).is_some_and(EventPattern::is_whole_declaration)
                    && defender.filter_readable()
                    && !defender.reads_chosen()
            }
            // Only an added phase is named as a beginning phase.
            Fact::Phase { phase } => phase != PhaseKind::Beginning,
            Fact::DayNight => true,
            // CR 607.5a, 608.2h: what the source keeps, or last kept.
            Fact::Word { of } => {
                let known = match self.source {
                    Source::There | Source::Kept => true,
                    Source::WhileThere => self.event.is_some(),
                    Source::Unknown => false,
                };
                open(known && of.answer_link().is_some(), fact.name())?;
                return Ok(Answer::sure(!self.may_miss(&Ref::Source)));
            }
        };
        open(known, fact.name())?;
        Ok(Answer::Always)
    }
}

/// The members of a set, or one thing, that are `here`.
#[derive(Clone, Copy)]
struct Within<'s> {
    asker: &'s Asker<'s>,
    here: FoundOn,
}

impl Knows for Within<'_> {
    fn here(&self) -> FoundOn {
        self.here
    }
    fn player(&self, player: &PlayerExpr) -> bool {
        self.asker.player(player)
    }
    /// CR 608.2h: read once, before the set is.
    fn number(&self, value: &Amount) -> bool {
        numbered(self.asker, value).is_ok()
    }
    fn object(&self, object: &Ref, names: Compared) -> bool {
        // CR 109.1: anything is other than a source that isn't there.
        names == Compared::Other && *object == Ref::Source || self.asker.thing(object).is_some()
    }
    fn shares(&self, _what: SharedCharacteristic, set: &SetExpr) -> bool {
        self.asker.set(set).is_ok()
    }
    fn history(&self, query: &HistoryQuery) -> Result<(), KirError> {
        candidate_history(query)
    }
    // Closed: a card has counters in exile alone, and none is asked there.
    fn closed(&self, atom: &Atom, _part: bool) -> bool {
        self.here.card && matches!(atom, Atom::Counters { .. })
    }
}

/// One named thing; with the last flag, maybe as it last was.
struct OneThing<'s>(Within<'s>, &'s Ref, bool);

impl Knows for OneThing<'_> {
    fn recorded_keywords(&self) -> bool {
        matches!(
            self.1,
            Ref::EventObject {
                role: EventObjectRole::Subject | EventObjectRole::ZoneChangeSuccessor
            }
        ) && self
            .0
            .asker
            .event
            .is_some_and(|event| event.is(EventAct::Discards))
    }
    fn here(&self) -> FoundOn {
        self.0.here
    }
    fn player(&self, player: &PlayerExpr) -> bool {
        self.0.player(player)
    }
    fn number(&self, value: &Amount) -> bool {
        self.0.number(value)
    }
    fn object(&self, object: &Ref, names: Compared) -> bool {
        object != self.1 && self.0.object(object, names)
    }
    fn shares(&self, what: SharedCharacteristic, set: &SetExpr) -> bool {
        self.0.shares(what, set)
    }
    fn history(&self, query: &HistoryQuery) -> Result<(), KirError> {
        candidate_history(query)
    }
    /// CR 717.2a: a level is told of an ability's own source.
    fn level(&self) -> bool {
        *self.1 == Ref::Source
    }
    // Closed: last known information doesn't hold whether it was modified.
    fn closed(&self, atom: &Atom, part: bool) -> bool {
        self.2 && matches!(atom, Atom::Modified | Atom::Has { .. }) || self.0.closed(atom, part)
    }
}

fn unread(what: &str) -> KirError {
    super::unread(what)
}

fn open(known: bool, what: &str) -> Result<(), KirError> {
    super::require(known, what)
}
