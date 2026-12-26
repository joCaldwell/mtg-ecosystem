use super::*;

pub(in crate::kir) fn condition_supported(condition: &Cond, moment: Moment) -> bool {
    Counting::condition(Site::permanents(moment)).asks(condition)
}

/// CR 614.12: whether an entry can ask it of what is there before it.
pub(super) fn entry_condition(condition: &Cond) -> bool {
    Counting::condition(Site {
        entering: true,
        ..Site::permanents(Moment::Now)
    })
    .asks(condition)
}

/// CR 400.7, 614.12: an entrant counted from a graveyard is still its
/// former card there, a different object from the prospective permanent, so
/// "other" cannot exclude it. No printed entry count says "other ... card in
/// a graveyard"; such a count is rejected rather than counting the entrant.
pub(super) fn graveyard_other(set: &SetExpr) -> bool {
    matches!(
        set,
        SetExpr::Matching { zone: ZoneExpr::Graveyards | ZoneExpr::Graveyard { .. }, filter }
            if filter.0.iter().any(|atom| matches!(atom, Atom::IsNot { .. }))
    )
}

/// What a static ability reads a number for.
#[derive(Clone, Copy)]
pub(in crate::kir) enum Read<'a> {
    /// CR 611.3a: an "as long as".
    Condition,
    /// CR 601.2f: a cost change, as the total cost is determined.
    Cost,
    /// CR 614.12: how many counters a permanent enters with, read as it
    /// enters, with the cast options of its card.
    Entry(&'a [crate::CastOption]),
    /// CR 614.12: how many counters a permanent gives another that enters,
    /// read of the giver as it stands.
    Give,
    /// CR 604.3, 613.4a: power or toughness its card defines.
    Define,
    /// CR 613.4b: a live base, before modifiers or counters apply.
    Set(Option<u32>),
    /// CR 613.4c: a change to power or toughness, for the member bound as
    /// this.
    Modify(Option<u32>),
}

/// A number a static ability reads: where, when and for what.
#[derive(Clone, Copy)]
pub(in crate::kir) struct Counting<'a> {
    pub site: Site,
    pub read: Read<'a>,
}

impl<'a> Counting<'a> {
    /// CR 611.3a, 614.12: an "as long as", or an entry's "if".
    fn condition(site: Site) -> Self {
        Self {
            site,
            read: Read::Condition,
        }
    }

    fn asks(&self, condition: &Cond) -> bool {
        asked(self, condition).is_ok()
    }

    pub fn cost() -> Self {
        Self {
            site: Site::permanents(Moment::Now),
            read: Read::Cost,
        }
    }

    /// CR 604.3, 613.4: read as its layer begins.
    fn layered(read: Read<'a>, layer: Layer, source: Option<&crate::Definition>) -> Self {
        Self {
            site: Site {
                links: source.map(Links::of).unwrap_or_default(),
                ..Site::permanents(Moment::Below(layer))
            },
            read,
        }
    }

    pub fn defining(source: Option<&crate::Definition>) -> Self {
        Self::layered(Read::Define, Layer::PowerToughnessSet, source)
    }

    pub fn setting(source: Option<&crate::Definition>, member: Option<u32>) -> Self {
        let mut read = Self::layered(Read::Set(member), Layer::PowerToughnessSet, source);
        read.site.changing = Some(member);
        read
    }

    pub fn modifying(source: Option<&crate::Definition>, member: Option<u32>) -> Self {
        let mut read = Self::layered(Read::Modify(member), Layer::PowerToughnessModify, source);
        read.site.changing = Some(member);
        read
    }

    pub fn supplies(&self, amount: &Amount) -> bool {
        numbered(self, amount).is_ok()
    }

    /// CR 400.2: how many things a public set has.
    fn size(&self, set: &SetExpr) -> bool {
        if let SetExpr::Union { parts } = set {
            return parts.iter().all(|set| self.size(set));
        }
        // CR 401.3, 702.52a: the size is public. No card identity is read.
        if let SetExpr::Matching {
            zone: ZoneExpr::Library { of },
            filter,
        } = set
        {
            return matches!(self.read, Read::Condition)
                && (*of == PlayerExpr::static_controller() || self.site.members.names(of))
                && filter.is_empty();
        }
        let counted = || {
            // CR 303.4: identity needs no layer. A described host uses
            // only public type and control after both have settled.
            let SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                filter,
            } = set
            else {
                return self.site.counts(set);
            };
            if !filter
                .0
                .iter()
                .any(|a| matches!(a, Atom::AttachedTo { .. } | Atom::Attached { .. }))
            {
                return self.site.counts(set);
            }
            let (hosts, rest): (Vec<_>, Vec<_>) =
                filter.0.iter().cloned().partition(|atom| {
                    matches!(atom, Atom::AttachedTo { .. } | Atom::Attached { .. })
                });
            let host_ok = match hosts.as_slice() {
                [
                    Atom::AttachedTo {
                        host: Ref::Source | Ref::AttachedTo,
                    },
                ] => true,
                [Atom::Attached { to }] => {
                    !to.is_empty()
                        && self.site.moment.supplies(Some(Layer::Type))
                        && to.0.iter().all(|atom| {
                            matches!(
                                atom,
                                Atom::Type {
                                    kind: CardKind::Creature
                                } | Atom::ControlledBy { .. }
                            )
                        })
                        && self.site.answers(to)
                }
                _ => false,
            };
            host_ok && self.site.answers(&Pred(rest))
        };
        match self.read {
            // CR 400.7: a card entering from the graveyard isn't the entrant,
            // so "other" there can't leave it out.
            Read::Entry(_) | Read::Give => {
                matches!(set, SetExpr::Matching { .. })
                    && (self.site.counts(set) || all_hands(set))
                    && !graveyard_other(set)
            }
            Read::Cost => counted() || all_hands(set),
            Read::Condition if self.site.entering => {
                (self.site.counts(set) || all_hands(set)) && !graveyard_other(set)
            }
            Read::Condition | Read::Define | Read::Set(_) | Read::Modify(_) => counted(),
        }
    }

    /// CR 208.1, 202.3, 205.2a: one number over the things of a public set.
    fn over(&self, set: &SetExpr, fact: OfThings<'_>) -> bool {
        if let SetExpr::Union { parts } = set {
            return parts.iter().all(|set| self.over(set, fact));
        }
        // CR 607.2a, 613.8a: an exiled card's stats wait for no layer.
        if let (
            SetExpr::Past {
                of: Past::Linked { .. },
                filter,
                ..
            },
            OfThings::Total(_),
            Read::Modify(_),
        ) = (set, fact, self.read)
        {
            return filter.is_empty();
        }
        if matches!(
            set,
            SetExpr::One {
                object: Ref::Source | Ref::AttachedTo
            }
        ) && matches!(fact, OfThings::Distinct(DistinctCharacteristic::Color))
        {
            return matches!(self.read, Read::Modify(_))
                || matches!(
                    (self.read, set),
                    (
                        Read::Define,
                        SetExpr::One {
                            object: Ref::Source
                        }
                    )
                );
        }
        let SetExpr::Matching { zone, .. } = set else {
            return false;
        };
        let board = *zone == ZoneExpr::Battlefield;
        let known = match (self.read, fact) {
            (
                Read::Condition | Read::Cost | Read::Define | Read::Set(_) | Read::Modify(_),
                OfThings::Distinct(what),
            ) => {
                let needs = what.needs();
                !needs.stats && self.site.moment.supplies(needs.settled)
            }
            (Read::Define | Read::Set(_) | Read::Modify(_), OfThings::Greatest(stat)) => {
                stat == Stat::ManaValue
                    || !board
                        && stat == Stat::Power
                        && matches!(self.read, Read::Modify(_))
                        && matches!(
                            zone,
                            ZoneExpr::Graveyards | ZoneExpr::Graveyard { .. } | ZoneExpr::Exile
                        )
            }
            (Read::Define | Read::Set(_) | Read::Modify(_), OfThings::Total(Stat::ManaValue)) => {
                true
            }
            // CR 122.1: counters are public and wait for no layer.
            (_, OfThings::Counters(kind)) => board && kind.counts(),
            (Read::Condition, OfThings::Alike(_)) => board,
            (Read::Cost | Read::Entry(_) | Read::Give, OfThings::Total(Stat::ManaValue)) => true,
            (Read::Cost | Read::Entry(_) | Read::Give, OfThings::Total(_)) => board,
            (Read::Cost, OfThings::Greatest(Stat::ManaValue)) => true,
            (Read::Cost | Read::Entry(_) | Read::Give, OfThings::Greatest(stat)) => {
                board && stat != Stat::ManaValue
            }
            _ => false,
        };
        known && !zone.hidden() && self.site.counts(set)
    }

    fn of_thing(&self, object: &Ref, fact: OfThing<'_>) -> bool {
        let member = match self.read {
            Read::Set(member) | Read::Modify(member) => member,
            _ => None,
        };
        let member = matches!(object, Ref::BoundVar { id } if Some(*id) == member);
        match fact {
            // CR 122.1: every kind is public, independent of layer 7.
            OfThing::Counters(kind) => {
                kind.counts() && (member || *object == Ref::Source && !self.site.entering)
            }
            // CR 202.3b: settled before any effect in layer 7.
            OfThing::Stat(stat) => match self.read {
                Read::Give => *object == Ref::Source,
                Read::Cost => *object == Ref::Source && stat == Stat::Power,
                Read::Define | Read::Set(_) | Read::Modify(_) => {
                    (member
                        || *object == Ref::Source
                        || matches!(self.read, Read::Modify(_) | Read::Set(_))
                            && *object == Ref::AttachedTo)
                        && stat == Stat::ManaValue
                }
                _ => false,
            },
            OfThing::Blockers | OfThing::Merged | OfThing::Upkeeps(_) => false,
        }
    }

    fn of_player(&self, who: &PlayerExpr, fact: OfPlayer<'_>) -> bool {
        let you = *who == PlayerExpr::static_controller() || self.site.members.names(who);
        let entry = matches!(self.read, Read::Entry(_));
        match fact {
            // CR 119.1: your life total is public.
            OfPlayer::Life | OfPlayer::StartingLife => {
                you && matches!(
                    self.read,
                    Read::Condition
                        | Read::Cost
                        | Read::Define
                        | Read::Set(_)
                        | Read::Modify(_)
                        | Read::Entry(_)
                        | Read::Give
                )
            }
            OfPlayer::Counters => {
                !entry && (you || *who == PlayerExpr::opponents_of(PlayerExpr::static_controller()))
            }
            // CR 700.5.
            OfPlayer::Devotion(colors) => {
                you && !entry && !colors.is_empty() && colors.iter().all(|c| *c != Color::C)
            }
            // CR 700.8.
            OfPlayer::Party => you && !entry && self.site.moment.supplies(Some(Layer::Type)),
            OfPlayer::CommanderColors => false,
            OfPlayer::Number => {
                (who.is_opponents_of_you() || *who == PlayerExpr::EachPlayer)
                    && matches!(
                        self.read,
                        Read::Condition | Read::Cost | Read::Give | Read::Modify(_)
                    )
            }
        }
    }

    /// CR 608.2i, 611.3a: what the game keeps of the past, read as often as
    /// the ability is.
    fn past(&self, query: &HistoryQuery) -> bool {
        let entry = matches!(self.read, Read::Entry(_));
        query
            .read_by(&Recall {
                source: true,
                paid: matches!(self.read, Read::Condition) && !self.site.entering,
                // CR 105.1, 400.7d: what was spent on the entrant's cast.
                entering: entry,
                sampled: true,
                members: self.site.members,
                ..Recall::default()
            })
            .is_ok()
    }

    /// CR 604.1, 611.3a: the source itself, or what it is attached to (CR
    /// 301.5, 303.4), is what is described.
    fn is(&self, object: &Ref, is: &Pred) -> bool {
        let own = *object == Ref::Source;
        let site = Site { own, ..self.site };
        !site.entering && (own || *object == Ref::AttachedTo) && site.answers(is)
    }
}

impl Knows for Counting<'_> {
    fn here(&self) -> FoundOn {
        self.site.here()
    }
    fn fixed(&self, value: &Quantity) -> Result<(), KirError> {
        read(match self.read {
            Read::Condition | Read::Cost | Read::Set(_) => true,
            Read::Entry(_) | Read::Give => value.is_positive(),
            Read::Define | Read::Modify(_) => !value.is_negative(),
        })
    }
    fn measures(&self, ask: Ask<'_>) -> Result<(), KirError> {
        read(match ask {
            Ask::Things {
                set,
                fact: OfThings::Number,
            } => self.size(set),
            Ask::Things { set, fact } => self.over(set, fact),
            Ask::Thing { object, fact } => self.of_thing(object, fact),
            Ask::Player { who, fact } => self.of_player(who, fact),
            Ask::Past { query } => self.past(query),
            Ask::Held(Held::Payments(options)) => {
                matches!(self.read, Read::Entry(own) if counts_repeatable(own, options))
            }
            // CR 702.155b: "the chosen number of lore counters".
            Ask::Held(Held::Number(Ref::AnnouncedX)) => matches!(self.read, Read::Entry(_)),
            Ask::Held(Held::Number(of)) if matches!(self.read, Read::Entry(_)) => {
                self.site.links.answers(of, ValueKind::Number)
            }
            Ask::Held(Held::Number(_) | Held::Votes | Held::Uses(_) | Held::Share) => false,
        })
    }
    fn binding(&self, var: u32) -> Option<Self> {
        let members = self.site.members.with(var)?;
        let site = Site {
            members,
            ..self.site
        };
        Some(Self { site, ..*self })
    }
    fn may_lack(&self, ask: Ask<'_>) -> bool {
        ask.names_missing(&|object| *object == Ref::AttachedTo)
    }
    fn states(&self, fact: Fact<'_>) -> Result<Answer, KirError> {
        let bound = |players| player_is_bound(players) || self.site.members.names(players);
        read(match fact {
            Fact::Is { object, is } => self.is(object, is),
            Fact::Among { player, players } => *player == PlayerExpr::active() && bound(players),
            Fact::Marked { players } => bound(players),
            Fact::DayNight => true,
            Fact::Word { of } => !self.site.entering && of.answer_link().is_some(),
            Fact::AsCast | Fact::Decision { .. } | Fact::Attackers { .. } | Fact::Phase { .. } => {
                false
            }
        })?;
        Ok(Answer::sure(
            !matches!(fact, Fact::Is { object, .. } if *object == Ref::AttachedTo),
        ))
    }
    fn works_out(&self, math: Math<'_>) -> Result<(), KirError> {
        read(match (self.read, math) {
            (_, Math::Among(players)) => player_is_bound(players),
            // CR 613.4c: "-1/-1 for each" is a change of its own.
            (Read::Set(_) | Read::Modify(_), Math::Times(factor)) => !factor.is_zero(),
            (Read::Define | Read::Entry(_) | Read::Give, Math::Times(factor)) => {
                factor.is_positive()
            }
            (
                Read::Condition
                | Read::Cost
                | Read::Define
                | Read::Set(_)
                | Read::Modify(_)
                | Read::Entry(_)
                | Read::Give,
                Math::Sum(n),
            ) => n >= 2,
            (Read::Cost, Math::Difference) => true,
            (Read::Condition | Read::Set(_), Math::Fraction | Math::Difference) => true,
            _ => false,
        })
    }
}

fn read(known: bool) -> Result<(), KirError> {
    match known {
        true => Ok(()),
        false => Err(KirError::Unaudited("static number".into())),
    }
}

/// CR 604.3, 613.4: whether a static of `source` can define power or toughness
/// as `amount`, or change them by it.
#[doc(hidden)]
pub fn size_reads(amount: &Amount, source: Option<&crate::Definition>, defines: bool) -> bool {
    match defines {
        true => Counting::defining(source),
        false => Counting::modifying(source, None),
    }
    .supplies(amount)
}
