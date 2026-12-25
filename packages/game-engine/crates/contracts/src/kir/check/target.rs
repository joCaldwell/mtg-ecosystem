//! What a target's printed description may test (CR 601.2c, 608.2b).
use super::*;

/// Whose stats a target comparison may read besides X and fixed offsets.
#[derive(Clone, Copy, Default)]
struct BoundReads<'e> {
    /// The source's stat, current or last known (CR 113.7a).
    source: bool,
    /// The trigger's event, whose objects keep their facts.
    event: Option<&'e EventPattern>,
    /// The triggering spell's mana value, its X included (CR 202.3e).
    cast_spell: bool,
    /// Public numbers of the table: a count, a life total, the source's
    /// counters.
    table: bool,
}

/// CR 107.3a, 601.2c, 608.2b, 701.23a: whether a comparison reads only X,
/// fixed offsets and what `reads` allows.
fn target_bound(value: &Amount, reads: BoundReads<'_>) -> bool {
    match value {
        Amount::Fixed { .. } => true,
        Amount::StatOf {
            object: Ref::Source,
            ..
        } => reads.source,
        Amount::StatOf {
            object:
                Ref::EventObject {
                    role: EventObjectRole::CastSpell,
                },
            stat: Stat::ManaValue,
        } => reads.cast_spell,
        // CR 603.3d, 608.2h: "with lesser power" than what the event names, as
        // it is or last was.
        Amount::StatOf {
            object: Ref::EventObject { role },
            ..
        } => reads
            .event
            .is_some_and(|event| event.supplies_object(*role)),
        Amount::Sum { terms } => terms.iter().all(|term| target_bound(term, reads)),
        Amount::Difference {
            minuend,
            subtrahend,
        } => target_bound(minuend, reads) && target_bound(subtrahend, reads),
        Amount::CountersOn {
            object: Ref::Source,
            counter,
        } => reads.table && counter.as_ref().is_none_or(CounterKind::admitted),
        value if value.is_announced_x() => true,
        // CR 603.3d, 608.2h: what the event did is settled before any target.
        Amount::Var {
            of: Ref::EventAmount,
        } => (reads.event).is_some_and(|event| event.supplies_amount(EventAmountRole::Occurrence)),
        value => reads.table && crate::kir::Asker::GAME.reads(value).is_ok(),
    }
}

/// What the ability that announces a target supplies to its description. The
/// thing described is read as it is when it is chosen and again as the
/// ability starts to resolve.
#[derive(Clone, Copy, Default)]
pub(in crate::kir) struct TargetSite<'a> {
    pub event: Option<&'a EventPattern>,
    /// The occurrence picks one target for each player of a set.
    pub per_player: bool,
    /// CR 607.2d: what the choosing abilities of its card answer with.
    pub links: Links,
}

impl TargetSite<'_> {
    /// Whether this site can say everything `kind` asks of a thing there.
    pub(in crate::kir) fn admits(&self, kind: &TargetKind) -> Result<(), KirError> {
        match &kind.place {
            Place::Players { who } => {
                if !(*who == PlayerExpr::EachPlayer || who.is_opponents_of_you()) {
                    return unaudited("target player set");
                }
                if !kind.is.is_empty() {
                    return unaudited("target player description");
                }
                Ok(())
            }
            Place::Stack { holds } => self.stack(holds, &kind.is),
            Place::Battlefield => described(&Aimed(self, FoundOn::PERMANENT), &kind.is),
            Place::Cards { zone } => {
                let named = match zone {
                    ZoneExpr::Graveyards => true,
                    ZoneExpr::Graveyard { of } => of.is_you() || of.is_opponents_of_you(),
                    _ => false,
                };
                if !named {
                    return unaudited("target card zone");
                }
                described(&Aimed(self, FoundOn::CARD), &kind.is)
            }
        }
    }

    /// CR 112.1, 113.1c: a spell has the characteristics it is cast with; an
    /// ability has none, only a controller, targets and a source.
    fn stack(&self, holds: &StackPlace, is: &Pred) -> Result<(), KirError> {
        if !(holds.spells || holds.abilities()) || holds.chosen.is_some_and(|count| count != 1) {
            return unaudited("stack target description");
        }
        is.0.iter().try_for_each(|atom| {
            let found = atom.found_on();
            let here = (!holds.spells || found.spell) && (!holds.abilities() || found.ability);
            match atom {
                Atom::AnyOf { alternatives } if !alternatives.iter().any(Pred::is_empty) => {
                    (alternatives.iter()).try_for_each(|is| self.stack(holds, is))
                }
                Atom::ControlledBy { player } if self.names(player) => Ok(()),
                Atom::Targets { things, .. } => self.targeted(things),
                // Read of a source that may be gone (CR 113.7a).
                Atom::From { source } if here && source.characteristics_only() => Ok(()),
                Atom::Power { value, .. }
                | Atom::Toughness { value, .. }
                | Atom::ManaValue { value, .. }
                    if here && target_bound(value, self.stats()) =>
                {
                    Ok(())
                }
                atom if here && cast_spell_filter_admitted(&Pred(vec![atom.clone()])) => Ok(()),
                _ => unaudited("stack target description"),
            }
        })
    }

    /// CR 115.9b: what another spell or ability targets, read as it is now.
    fn targeted(&self, things: &[TargetKind]) -> Result<(), KirError> {
        if things.is_empty() {
            return unaudited("a target of nothing");
        }
        things.iter().try_for_each(|kind| match &kind.place {
            Place::Players { who } if kind.is.is_empty() && self.names(who) => Ok(()),
            Place::Battlefield if kind.is == Pred::source() => Ok(()),
            _ => self.admits(kind),
        })
    }

    /// CR 109.5, 601.2c, 603.3d: you, your opponents, the player the
    /// trigger's event froze or the one a per-player pick is for.
    fn names(&self, player: &PlayerExpr) -> bool {
        match player {
            PlayerExpr::Is {
                who: Ref::PickPlayer,
            } => self.per_player,
            PlayerExpr::Is {
                who: Ref::EventPlayer { role },
            } => self.event.is_some_and(|event| event_supplies(event, *role)),
            // CR 113.7a, 608.2b: read from the source as it is now, or last
            // was ([`Walk::answers`]).
            player => everyone(player) || player.answer_link().is_some(),
        }
    }

    fn stats(&self) -> BoundReads<'_> {
        // CR 202.3e, 707.10: each cast or copy records the spell's mana
        // value; the other events that name a spell do not.
        let cast_spell = self.event.is_some_and(|event| {
            event
                .alternatives()
                .all(|e| matches!(e, EventPattern::Cast { .. } | EventPattern::Copy { .. }))
        });
        BoundReads {
            event: self.event,
            source: true,
            cast_spell,
            table: true,
        }
    }
}

/// A permanent or a card in a graveyard, asked about at a [`TargetSite`].
struct Aimed<'s>(&'s TargetSite<'s>, FoundOn);

impl Knows for Aimed<'_> {
    fn here(&self) -> FoundOn {
        self.1
    }
    fn player(&self, player: &PlayerExpr) -> bool {
        self.0.names(player)
    }
    fn number(&self, value: &Amount) -> bool {
        target_bound(value, self.0.stats())
    }
    fn object(&self, object: &Ref, names: Compared) -> bool {
        let card = self.1.card;
        match (names, object) {
            (Compared::Same, _) => false,
            (_, Ref::Source) => true,
            (_, Ref::AttachedTo) => !card,
            // CR 400.7e, 603.3d: only a death supplies the graveyard
            // incarnation to exclude when announcing a target.
            (_, Ref::EventObject { role }) => self.0.event.is_some_and(|event| {
                if card {
                    *role == EventObjectRole::ZoneChangeSuccessor
                        && event.supplies_object(EventObjectRole::Died)
                } else {
                    event.supplies_battlefield_object(*role)
                }
            }),
            _ => false,
        }
    }
    fn shares(&self, _: SharedCharacteristic, set: &SetExpr) -> bool {
        match set {
            SetExpr::One { object } => match object {
                Ref::Source => true,
                Ref::EventObject { role } => {
                    (self.0.event).is_some_and(|event| event.supplies_object(*role))
                }
                _ => false,
            },
            SetExpr::Matching { zone, filter } => {
                matches!(zone, ZoneExpr::Battlefield | ZoneExpr::Graveyards)
                    && described(&Aimed(self.0, FoundOn::within(zone)), filter).is_ok()
            }
            _ => false,
        }
    }
    fn answer(&self, what: ValueKind, of: &Ref) -> bool {
        self.0.links.answers(of, what)
    }
    fn history(&self, query: &HistoryQuery) -> Result<(), KirError> {
        if !query.event.binds_candidate() || self.1.card != query.event.binds_card() {
            return unaudited("target history");
        }
        crate::kir::described::candidate_history(query)
    }
    // Asked of a card by no printed target the game reads.
    fn closed(&self, atom: &Atom, _part: bool) -> bool {
        self.1.card && matches!(atom, Atom::Keyword { .. } | Atom::NotKeyword { .. })
    }
}
