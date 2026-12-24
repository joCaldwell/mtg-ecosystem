//! CR 109.2, 608.2h: the one check of a description, wherever a card has one.
//! Each [`Atom`] says where its fact exists ([`Atom::found_on`]) and when it
//! is settled ([`Atom::needs`]); each place that asks says what it knows
//! ([`Knows`]). A card compiles when each term it uses meets its place, and
//! the engine reads by the same rows.
use super::*;

/// How a term uses the object it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Compared {
    /// "this creature"
    Same,
    /// "another", "all other"
    Other,
    /// "attached to it", "blocking it"
    Related,
}

/// What a place that asks a description knows besides the thing it asks about.
/// Each answer is no unless the place says otherwise.
pub(crate) trait Knows {
    /// Where the thing may be: a fact must exist in each such place.
    fn here(&self) -> FoundOn;
    /// CR 613: when it is read.
    fn moment(&self) -> Moment {
        Moment::Now
    }
    /// CR 109.5: whom a controller is compared with.
    fn player(&self, player: &PlayerExpr) -> bool {
        everyone(player)
    }
    /// CR 108.3, 903.3: whom an owner is compared with.
    fn owner(&self, player: &PlayerExpr) -> bool {
        self.player(player)
    }
    /// CR 608.2h: a number, besides a printed one.
    fn number(&self, _value: &Amount) -> bool {
        false
    }
    fn object(&self, _object: &Ref, _names: Compared) -> bool {
        false
    }
    /// CR 201.2a, 105.2c, 205.3m: the objects it shares a value with.
    fn shares(&self, _what: SharedCharacteristic, _set: &SetExpr) -> bool {
        false
    }
    /// CR 608.2h: what one leaf of a number reads.
    fn measures(&self, _ask: Ask<'_>) -> Result<(), KirError> {
        unread("number")
    }
    /// CR 107.1: a printed number.
    fn fixed(&self, _value: &Quantity) -> Result<(), KirError> {
        Ok(())
    }
    /// CR 107.1: how numbers are put together.
    fn works_out(&self, _math: Math<'_>) -> Result<(), KirError> {
        Ok(())
    }
    /// CR 607.2d, 608.2c-d: a value chosen earlier.
    fn choice(&self, _atom: &Atom) -> bool {
        false
    }
    /// CR 400.7, 608.2i: what the thing itself did.
    fn history(&self, _query: &HistoryQuery) -> Result<(), KirError> {
        unread("history")
    }
    /// CR 115.9b: what it targets.
    fn targets(&self, _things: &[TargetKind]) -> Result<(), KirError> {
        unread("targets")
    }
    /// CR 607.2d: whether "none of these" may stand here, for a choice that
    /// was never made.
    fn unanswered(&self) -> bool {
        false
    }
    /// A term this place can't answer though its fact exists here; `part` in
    /// a list of alternatives.
    fn closed(&self, _atom: &Atom, _part: bool) -> bool {
        false
    }
}

fn unread(what: &str) -> Result<(), KirError> {
    Err(KirError::Unaudited(format!("a description's {what}")))
}

/// CR 109.5, 102.3: players the thing alone answers for.
pub(crate) fn everyone(player: &PlayerExpr) -> bool {
    player.is_you() || player.is_opponents_of_you() || *player == PlayerExpr::EachPlayer
}

/// Whether `site` can say everything `is` asks.
pub(crate) fn described(site: &impl Knows, is: &Pred) -> Result<(), KirError> {
    terms(site, is, false)
}

fn terms(site: &impl Knows, is: &Pred, part: bool) -> Result<(), KirError> {
    is.0.iter().try_for_each(|atom| {
        if let Atom::AnyOf { alternatives } = atom {
            if alternatives.is_empty() && !site.unanswered()
                || alternatives.iter().any(Pred::is_empty)
            {
                return unread("empty alternatives");
            }
            return alternatives.iter().try_for_each(|is| terms(site, is, true));
        }
        if !atom.found_on().covers(site.here()) {
            return unread("fact its place lacks");
        }
        if !site.moment().supplies(atom.needs().settled) {
            return unread("fact a later layer changes");
        }
        if atom.unreadable_attack() || site.closed(atom, part) {
            return unread("closed term");
        }
        let known = match atom {
            Atom::AnyType { kinds } => !kinds.is_empty(),
            Atom::Subtype { subtype } | Atom::NotSubtype { subtype } => !subtype.is_empty(),
            Atom::ControlledBy { player } => site.player(player),
            Atom::OwnedBy { player } | Atom::CommanderOf { player } => site.owner(player),
            Atom::Power { value, .. }
            | Atom::Toughness { value, .. }
            | Atom::ManaValue { value, .. } => value.as_fixed().is_some() || site.number(value),
            Atom::Counters { counter, value, .. } => counter_test_valid(counter.as_ref(), value),
            Atom::Is { object } => site.object(object, Compared::Same),
            Atom::IsNot { object } => site.object(object, Compared::Other),
            atom if let Some((_, other)) = atom.relation() => site.object(other, Compared::Related),
            Atom::SharesValue {
                characteristic,
                set,
            } => site.shares(*characteristic, set),
            Atom::SourceChosenColor {}
            | Atom::SourceChosenCreatureType {}
            | Atom::ChosenValue { .. } => site.choice(atom),
            Atom::History { query, value, .. } if !value.is_negative() => {
                return site.history(query);
            }
            Atom::Targets { things, .. } if !things.is_empty() => return site.targets(things),
            // Told of a condition's source, or of an ability on the stack.
            Atom::ClassLevel { .. }
            | Atom::From { .. }
            | Atom::Targets { .. }
            | Atom::History { .. } => false,
            _ => true,
        };
        if known {
            Ok(())
        } else {
            unread("comparison nothing supplies")
        }
    })
}

/// A place that knows the thing's own facts, and at most who the players are.
#[derive(Clone, Copy)]
pub(crate) struct Plain {
    here: FoundOn,
    players: bool,
}

impl Plain {
    /// CR 205, 208, 202.3: a card's printed characteristics.
    pub const CARD: Self = Self {
        here: FoundOn::CARD,
        players: false,
    };

    /// The members of a public zone.
    pub fn within(zone: &ZoneExpr) -> Self {
        Self {
            here: FoundOn::within(zone),
            players: true,
        }
    }
}

impl Knows for Plain {
    fn here(&self) -> FoundOn {
        self.here
    }
    fn player(&self, player: &PlayerExpr) -> bool {
        self.players && everyone(player)
    }
    // A card's keywords are read in no hidden zone.
    fn closed(&self, atom: &Atom, _part: bool) -> bool {
        !self.players && matches!(atom, Atom::Keyword { .. } | Atom::NotKeyword { .. })
    }
}
