//! What a target's printed description may test (CR 601.2c, 608.2b).
use super::*;
use crate::kir::places::FoundOn;

/// Whose stats a target comparison may read besides X and fixed offsets.
#[derive(Clone, Copy, Default)]
pub(super) struct BoundReads {
    /// The source's stat, current or last known (CR 113.7a).
    pub source: bool,
    /// The triggering spell's mana value, its X included (CR 202.3e).
    pub cast_spell: bool,
}

/// CR 107.3a, 601.2c, 608.2b, 701.23a: whether a comparison reads only X,
/// fixed offsets and what `reads` allows.
pub(super) fn target_bound(value: &Amount, reads: BoundReads) -> bool {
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
        Amount::Sum { terms } => terms.iter().all(|term| target_bound(term, reads)),
        Amount::Difference {
            minuend,
            subtrahend,
        } => target_bound(minuend, reads) && target_bound(subtrahend, reads),
        _ => value.is_announced_x(),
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
    /// CR 607.2d: the source's "as this enters, choose a creature type"
    /// answer is linked to the ability.
    pub linked_type: bool,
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
            Place::Battlefield => self.object(&kind.is, |found| found.permanent),
            Place::Cards { zone } => {
                let named = match zone {
                    ZoneExpr::Graveyards => true,
                    ZoneExpr::Graveyard { of } => of.is_you() || of.is_opponents_of_you(),
                    _ => false,
                };
                if !named {
                    return unaudited("target card zone");
                }
                self.object(&kind.is, |found| found.card)
            }
        }
    }

    /// CR 109.5: an ability is described only by who controls it.
    fn stack(&self, holds: &StackPlace, is: &Pred) -> Result<(), KirError> {
        let named = holds.spells || holds.abilities();
        let read = |atom: &Atom| match atom {
            Atom::ControlledBy { player } => player.is_you(),
            _ if !holds.spells => false,
            atom => cast_spell_filter_admitted(&Pred(vec![atom.clone()])),
        };
        if named && holds.chosen.is_none_or(|count| count == 1) && is.0.iter().all(read) {
            Ok(())
        } else {
            unaudited("stack target description")
        }
    }

    /// One conjunct about a permanent.
    pub(super) fn permanent(&self, atom: &Atom) -> Result<(), KirError> {
        self.object(&Pred(vec![atom.clone()]), |found| found.permanent)
    }

    fn object(&self, is: &Pred, here: fn(FoundOn) -> bool) -> Result<(), KirError> {
        is.0.iter().try_for_each(|atom| {
            if let Atom::AnyOf { alternatives } = atom {
                if alternatives.len() < 2 || alternatives.iter().any(Pred::is_empty) {
                    return unaudited("target alternatives");
                }
                return alternatives.iter().try_for_each(|is| self.object(is, here));
            }
            if !here(atom.found_on()) {
                return unaudited("a target fact its place lacks");
            }
            self.binds(atom, here(FoundOn::CARD))
        })
    }

    /// Whether the players, objects and values `atom` compares the thing with
    /// are known when a target is chosen; `card` for one in a graveyard.
    fn binds(&self, atom: &Atom, card: bool) -> Result<(), KirError> {
        let known = match atom {
            atom if atom.unreadable_attack() => return kind("unreadable attack defender test"),
            Atom::OwnedBy { player } | Atom::ControlledBy { player } => self.player(player),
            Atom::CommanderOf { player } => *player == PlayerExpr::EachPlayer,
            Atom::Power { value, .. }
            | Atom::Toughness { value, .. }
            | Atom::ManaValue { value, .. } => target_bound(value, self.stats()),
            Atom::IsNot { object } => match object {
                Ref::Source => true,
                Ref::AttachedTo => !card,
                // CR 400.7e, 603.3d: only a death supplies the graveyard
                // incarnation to exclude when announcing a target.
                Ref::EventObject { role } => self.event.is_some_and(|event| {
                    if card {
                        *role == EventObjectRole::ZoneChangeSuccessor
                            && event.supplies_object(EventObjectRole::Died)
                    } else {
                        event.supplies_battlefield_object(*role)
                    }
                }),
                _ => false,
            },
            Atom::Counters { counter, value, .. } => counter_test_valid(counter.as_ref(), value),
            Atom::History { query, value, .. } => {
                if card || value.is_negative() || !query.event.binds_candidate() {
                    return unaudited("target history");
                }
                return query.check_at(super::HistoryReader::Candidate);
            }
            Atom::SourceChosenCreatureType {} => self.linked_type,
            // Asked of a card by no printed target the game reads.
            Atom::Keyword { .. } | Atom::NotKeyword { .. } => !card,
            Atom::SourceChosenColor {}
            | Atom::ChosenValue { .. }
            | Atom::SharesValue { .. }
            | Atom::ClassLevel { .. }
            | Atom::AttachedTo { .. }
            | Atom::Is { .. } => false,
            _ => true,
        };
        if known {
            Ok(())
        } else {
            unaudited("a target comparison nothing supplies")
        }
    }

    /// CR 109.5, 601.2c, 603.3d: you, your opponents, the player the
    /// trigger's event froze or the one a per-player pick is for.
    fn player(&self, player: &PlayerExpr) -> bool {
        match player {
            PlayerExpr::Is {
                who: Ref::PickPlayer,
            } => self.per_player,
            PlayerExpr::Is {
                who: Ref::EventPlayer { role },
            } => self.event.is_some_and(|event| event_supplies(event, *role)),
            player => {
                player.is_you() || player.is_opponents_of_you() || *player == PlayerExpr::EachPlayer
            }
        }
    }

    fn stats(&self) -> BoundReads {
        // CR 202.3e, 707.10: each cast or copy records the spell's mana
        // value; the other events that name a spell do not.
        let cast_spell = self.event.is_some_and(|event| {
            event
                .alternatives()
                .all(|e| matches!(e, EventPattern::Cast { .. } | EventPattern::Copy { .. }))
        });
        BoundReads {
            source: true,
            cast_spell,
        }
    }
}
