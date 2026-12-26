//! CR 109.2, 608.2h: the one check of a description, wherever a card has one.
//! Each [`Atom`] says where its fact exists ([`Atom::found_on`]) and when it
//! is settled ([`Atom::needs`]); each place that asks says what it knows
//! ([`Knows`]). A card compiles when each term it uses meets its place, and
//! the engine reads by the same rows.
use super::history::Recall;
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

/// CR 102.1: the players "a player who" names around a question, one at a
/// time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Members([Option<u32>; 4]);

impl Members {
    pub const NONE: Self = Self([None; 4]);

    /// With one more; `None` for a name in use, or too deep.
    pub fn with(mut self, var: u32) -> Option<Self> {
        if self.has(var) {
            return None;
        }
        *self.0.iter_mut().find(|place| place.is_none())? = Some(var);
        Some(self)
    }
    pub fn has(&self, var: u32) -> bool {
        self.0.contains(&Some(var))
    }
    pub fn names(&self, player: &PlayerExpr) -> bool {
        matches!(player, PlayerExpr::Is { who: Ref::BoundVar { id } } if self.has(*id))
    }
}

/// What a place that asks a description knows besides the thing it asks about.
/// Each answer is no unless the place says otherwise.
pub(crate) trait Knows {
    /// Where the thing may be: a fact must exist in each such place.
    fn here(&self) -> FoundOn;
    /// CR 603.2: a recorded discard knows the card's keyword abilities.
    fn recorded_keywords(&self) -> bool {
        false
    }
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
    /// The same place inside "a player who", with that player bound as `var`.
    fn binding(&self, _var: u32) -> Option<Self>
    where
        Self: Sized,
    {
        None
    }
    /// Whether something the number asks about may be missing.
    fn may_lack(&self, _ask: Ask<'_>) -> bool {
        false
    }
    /// CR 603.4, 608.2c: what a condition asks besides a number.
    fn states(&self, _fact: Fact<'_>) -> Result<Answer, KirError> {
        Err(KirError::Unaudited("condition:condition".into()))
    }
    /// CR 717.2a: whether the thing's level is told here.
    fn level(&self) -> bool {
        false
    }
    /// CR 607.2d, 608.2c-d: a value chosen earlier.
    fn answer(&self, _what: ValueKind, _of: &Ref) -> bool {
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
    /// CR 113.7: what the source of an ability is.
    fn from(&self, _source: &Pred) -> bool {
        false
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
        if let Atom::Not { is } = atom {
            // A missing choice or number answers no, which a denial would
            // make a yes.
            let missing = is.reads_answer() || is.computed_bounds().next().is_some();
            return match is.is_empty() || missing {
                true => unread("negation"),
                false => terms(site, is, true),
            };
        }
        if !atom.found_on().covers(site.here()) {
            return unread("fact its place lacks");
        }
        if !site.moment().supplies(atom.needs().settled) {
            return unread("fact a later layer changes");
        }
        // An effect gives these to a card as leave to cast or use it, which a
        // reader of what the card has doesn't ask.
        let given = matches!(atom, Atom::Keyword { keyword } if site.here().card && !site.recorded_keywords() && keyword.given_to_cards());
        if atom.unreadable_attack() || given || site.closed(atom, part) {
            return unread("closed term");
        }
        let known = match atom {
            Atom::AnyType { kinds } => !kinds.is_empty(),
            Atom::Subtype { subtype } => !subtype.is_empty(),
            Atom::ControlledBy { player } => site.player(player),
            Atom::OwnedBy { player } | Atom::CommanderOf { player } => site.owner(player),
            Atom::Power { value, .. }
            | Atom::Toughness { value, .. }
            | Atom::ManaValue { value, .. } => {
                value.as_fixed().is_some()
                    || value.described_stat().is_some()
                    || site.number(value)
                    || (atom.answer_read()).is_some_and(|(of, what)| site.answer(what, &of))
            }
            Atom::Parity {
                is: Parity::Chosen { of },
                ..
            } => site.answer(ValueKind::Parity, of),
            Atom::Counters { counter, value, .. } => counter_test_valid(counter.as_ref(), value),
            Atom::Is { object } => site.object(object, Compared::Same),
            Atom::IsNot { object } => site.object(object, Compared::Other),
            Atom::Related {kind:crate::kir::LinkKind::Paired,ends:crate::kir::Ends::Both,source:None} => site.here().permanent,
            atom if let Some((_, other)) = atom.relation() => site.object(other, Compared::Related),
            Atom::SharesValue {
                characteristic,
                set,
            } => site.shares(*characteristic, set),
            Atom::Chosen { what, of, .. } => site.answer(*what, of),
            Atom::History { query, value, .. } if !value.is_negative() => {
                return site.history(query);
            }
            // Its host's own facts, read with nothing of the asker's.
            Atom::Attached { to } if !to.is_empty() => {
                return described(&Plain::within(&ZoneExpr::Battlefield), to);
            }
            Atom::Targets { things, .. } if !things.is_empty() => return site.targets(things),
            Atom::Marked {
                name: MarkName::Level,
                is:
                    Some(MarkIs::Number {
                        cmp: Cmp::Exactly | Cmp::AtLeast,
                        number: 1..,
                    }),
            } => site.level(),
            Atom::From { source } => site.from(source),
            Atom::Marked {
                name: MarkName::Level,
                ..
            }
            | Atom::Attached { .. }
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

/// CR 400.7, 608.2i: what the thing described did.
pub(crate) fn candidate_history(query: &HistoryQuery) -> Result<(), KirError> {
    match query.event.binds_candidate() {
        true => query.read_by(&Recall {
            candidate: true,
            source: true,
            ..Recall::default()
        }),
        false => unread("history"),
    }
}

impl Pred {
    /// Whether `test` holds of an object this names, besides the one it is
    /// asked of.
    pub fn any_object(&self, test: &impl Fn(&Ref) -> bool) -> bool {
        self.0.iter().any(|atom| match atom {
            Atom::Is { object } | Atom::IsNot { object } => test(object),
            Atom::SharesValue {
                set: SetExpr::One { object },
                ..
            } => test(object),
            Atom::SharesValue {
                set:
                    SetExpr::Matching { filter, .. }
                    | SetExpr::Past {
                        of: Past::Linked { .. },
                        filter,
                        ..
                    },
                ..
            } => filter.any_object(test),
            Atom::Power { value, .. }
            | Atom::Toughness { value, .. }
            | Atom::ManaValue { value, .. } => value.any_ask(|ask| ask.names_missing(test)),
            Atom::AnyOf { alternatives } => alternatives.iter().any(|is| is.any_object(test)),
            Atom::Not { is } | Atom::Attached { to: is } => is.any_object(test),
            atom => atom.relation().is_some_and(|(_, other)| test(other)),
        })
    }
}

impl Ask<'_> {
    /// Whether `test` holds of an object this names.
    pub(crate) fn names_missing(self, test: &impl Fn(&Ref) -> bool) -> bool {
        match self {
            Self::Things { set, .. } => set.parts().iter().any(|part| match part {
                SetExpr::One { object } => test(object),
                SetExpr::Matching { filter, .. }
                | SetExpr::Past {
                    of: Past::Linked { .. },
                    filter,
                    ..
                } => filter.any_object(test),
                _ => false,
            }),
            // CR 702.30a: its controller may no longer be that player.
            Self::Thing {
                fact: OfThing::Upkeeps(_),
                ..
            } => true,
            Self::Thing { object, .. } => test(object),
            Self::Player { .. } | Self::Past { .. } | Self::Held(_) => false,
        }
    }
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
    // Printed characteristics alone say no keyword.
    fn closed(&self, atom: &Atom, _part: bool) -> bool {
        !self.players && matches!(atom, Atom::Keyword { .. })
    }
}
