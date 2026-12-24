use super::*;

/// CR 122.1: a static ability counts the counters its controller has, or
/// those the controller's opponents have among them.
pub(super) fn counted_players(player: &PlayerExpr) -> bool {
    let you = PlayerExpr::static_controller();
    *player == you || *player == PlayerExpr::opponents_of(you)
}

/// CR 301.5, 303.4: a battlefield count whose filter names one top-level
/// attachment host, the source or what the source is attached to ("each
/// Aura attached to it"), without that atom; `None` for any other set.
/// Attachment is public battlefield state, not a characteristic, so the
/// host adds no layer read to the count.
pub(super) fn attachment_count(set: &SetExpr) -> Option<SetExpr> {
    let SetExpr::Matching {
        zone: ZoneExpr::Battlefield,
        filter,
    } = set
    else {
        return None;
    };
    let host = |atom: &Atom| {
        matches!(
            atom,
            Atom::AttachedTo {
                host: Ref::Source | Ref::AttachedTo
            }
        )
    };
    (filter.0.iter().filter(|atom| host(atom)).count() == 1).then(|| {
        SetExpr::battlefield(Pred(
            filter
                .0
                .iter()
                .filter(|atom| !host(atom))
                .cloned()
                .collect(),
        ))
    })
}

pub(super) fn condition_supported(condition: &Cond, moment: Moment) -> bool {
    check_cond(CondSite::Static { moment }, condition).is_ok()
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
    /// CR 604.3, 613.4a: power or toughness its card defines.
    Define,
    /// CR 613.4c: a change to power or toughness, for the member bound as
    /// this.
    Modify(Option<u32>),
}

/// A number a static ability reads: where, when and for what.
#[derive(Clone, Copy)]
pub(in crate::kir) struct Counting<'a> {
    pub site: Site<'a>,
    pub read: Read<'a>,
}

impl<'a> Counting<'a> {
    pub fn cost() -> Self {
        Self {
            site: Site::permanents(Moment::Now),
            read: Read::Cost,
        }
    }

    /// CR 604.3, 613.4: read as its layer begins.
    fn layered(read: Read<'a>, layer: Layer, chooser: Option<&'a crate::Definition>) -> Self {
        Self {
            site: Site {
                chooser,
                ..Site::permanents(Moment::Below(layer))
            },
            read,
        }
    }

    pub fn defining(source: Option<&'a crate::Definition>) -> Self {
        Self::layered(Read::Define, Layer::PowerToughnessSet, source)
    }

    pub fn modifying(source: Option<&'a crate::Definition>, member: Option<u32>) -> Self {
        Self::layered(Read::Modify(member), Layer::PowerToughnessModify, source)
    }

    pub fn supplies(&self, amount: &Amount) -> bool {
        numbered(self, amount).is_ok()
    }

    /// CR 400.2: how many things a public set has.
    fn size(&self, set: &SetExpr) -> bool {
        match self.read {
            Read::Condition => self.site.counts(set),
            Read::Cost => self.site.counts(set) || all_hands(set),
            // CR 400.7: a card entering from the graveyard isn't the entrant,
            // so "other" there can't leave it out.
            Read::Entry(_) => {
                matches!(set, SetExpr::Matching { .. })
                    && (self.site.counts(set) || all_hands(set))
                    && !graveyard_other(set)
            }
            Read::Define | Read::Modify(_) => attachment_count(set)
                .map_or_else(|| self.site.counts(set), |set| self.site.counts(&set)),
        }
    }

    /// CR 208.1, 202.3, 205.2a: one number over the things of a public set.
    fn over(&self, set: &SetExpr, fact: OfThings) -> bool {
        // CR 607.2a, 613.8a: an exiled card's stats wait for no layer.
        if let (SetExpr::LinkedExile { filter }, OfThings::Total(_), Read::Modify(_)) =
            (set, fact, self.read)
        {
            return filter.is_empty();
        }
        let SetExpr::Matching { zone, .. } = set else {
            return false;
        };
        let board = *zone == ZoneExpr::Battlefield;
        let known = match (self.read, fact) {
            (Read::Define | Read::Modify(_), OfThings::Distinct(what)) => {
                what != DistinctCharacteristic::Power
            }
            (Read::Define | Read::Modify(_), OfThings::Greatest(stat)) => stat == Stat::ManaValue,
            (
                Read::Condition | Read::Cost,
                OfThings::Distinct(DistinctCharacteristic::CardType),
            ) => {
                matches!(zone, ZoneExpr::Graveyard { .. })
            }
            (Read::Cost, OfThings::Distinct(what)) => {
                board && what != DistinctCharacteristic::Power
            }
            (Read::Cost | Read::Entry(_), OfThings::Total(Stat::ManaValue)) => true,
            (Read::Cost | Read::Entry(_), OfThings::Total(_)) => board,
            (Read::Cost | Read::Entry(_), OfThings::Greatest(stat)) => {
                board && stat != Stat::ManaValue
            }
            _ => false,
        };
        known && !zone.hidden() && self.site.counts(set)
    }

    fn of_thing(&self, object: &Ref, fact: OfThing<'_>) -> bool {
        let member = match self.read {
            Read::Modify(member) => member,
            _ => None,
        };
        let member = matches!(object, Ref::BoundVar { id } if Some(*id) == member);
        match fact {
            // CR 122.1: counters of one kind are public. A count of all kinds
            // is rejected first by `counts_all_counter_kinds`.
            OfThing::Counters(kind) => {
                (member
                    || *object == Ref::Source
                        && matches!(self.read, Read::Condition | Read::Cost | Read::Modify(_)))
                    && kind.is_some_and(|kind| *kind != CounterKind::Loyalty)
            }
            // CR 202.3b: settled before any effect in layer 7.
            OfThing::Stat(stat) => member && stat == Stat::ManaValue,
            OfThing::Blockers | OfThing::Merged | OfThing::Upkeeps(_) => false,
        }
    }

    fn of_player(&self, who: &PlayerExpr, fact: OfPlayer<'_>) -> bool {
        let you = *who == PlayerExpr::static_controller();
        let entry = matches!(self.read, Read::Entry(_));
        match fact {
            // CR 119.1: your life total is public.
            OfPlayer::Life => you && matches!(self.read, Read::Condition | Read::Define),
            OfPlayer::Counters => !entry && counted_players(who),
            // CR 700.5.
            OfPlayer::Devotion(colors) => {
                you && !entry && !colors.is_empty() && colors.iter().all(|c| *c != Color::C)
            }
            OfPlayer::CommanderColors => false,
            OfPlayer::Number => {
                who.is_opponents_of_you() && matches!(self.read, Read::Cost | Read::Modify(_))
            }
        }
    }

    fn past(&self, query: &HistoryQuery) -> bool {
        let once = query.command_zone_casts() || query.read_once();
        match self.read {
            Read::Condition => query.static_read(),
            Read::Cost => once,
            // CR 105.1, 400.7d, 903.8: what was spent on the entrant's cast.
            Read::Entry(_) => {
                query.cast_number() && query.named_cast().is_none() || query.entry_damage() || once
            }
            Read::Define => false,
            Read::Modify(_) => query.static_read() && !query.counts_arrivals(),
        }
    }
}

impl Knows for Counting<'_> {
    fn here(&self) -> FoundOn {
        self.site.here()
    }
    fn fixed(&self, value: &Quantity) -> Result<(), KirError> {
        read(match self.read {
            Read::Condition | Read::Cost => true,
            Read::Entry(_) => value.is_positive(),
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
            Ask::Held(Held::Number(_) | Held::Votes | Held::Share | Held::Targets) => false,
        })
    }
    fn works_out(&self, math: Math<'_>) -> Result<(), KirError> {
        read(match (self.read, math) {
            // CR 613.4c: "-1/-1 for each" is a change of its own.
            (Read::Modify(_), Math::Times(factor)) => !factor.is_zero(),
            (Read::Define | Read::Entry(_), Math::Times(factor)) => factor.is_positive(),
            (Read::Define | Read::Modify(_), Math::Sum(terms)) => terms >= 2,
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

pub(in crate::kir) fn member_mana_value(affects: &Scope, amount: &Amount) -> bool {
    let member = affects.member();
    matches!(amount, Amount::StatOf { object: Ref::BoundVar { id }, stat: Stat::ManaValue }
        if Some(*id) == member)
}
