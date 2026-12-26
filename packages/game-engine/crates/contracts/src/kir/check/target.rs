//! What a target's printed description may test (CR 601.2c, 608.2b).
use super::*;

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
                let domain = match who {
                    PlayerExpr::Where {
                        players,
                        var,
                        condition,
                    } => {
                        let Some(member) = Asker::GAME.binding(*var) else {
                            return unaudited("target candidate");
                        };
                        asked(&member, condition)?;
                        players.as_ref()
                    }
                    _ => who,
                };
                if !(*domain == PlayerExpr::EachPlayer || domain.is_opponents_of_you()) {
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
                    ZoneExpr::Graveyards | ZoneExpr::Exile => true,
                    ZoneExpr::Graveyard { of } => of.is_you() || of.is_opponents_of_you(),
                    _ => false,
                };
                if !named {
                    return unaudited("nonpublic target domain");
                }
                described(&Aimed(self, FoundOn::CARD), &kind.is)
            }
        }
    }

    fn stack(&self, holds: &StackPlace, is: &Pred) -> Result<(), KirError> {
        if !(holds.spells || holds.abilities()) || holds.chosen.is_some_and(|count| count != 1) {
            return unaudited("stack target description");
        }
        described(&OnStack(self, holds), is)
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

    /// The one player `who` names as the targets are chosen, not you.
    pub(in crate::kir) fn names_one(&self, who: &PlayerExpr) -> bool {
        self.names(who) && !everyone(who)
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
}

/// CR 601.2c, 603.3d, 608.2b: target bounds are read twice. The
/// declaration supplies X, the trigger supplies frozen event facts and
/// the public board is queried anew at each check.
impl Knows for TargetSite<'_> {
    fn here(&self) -> FoundOn {
        FoundOn::PERMANENT
    }
    fn measures(&self, ask: Ask<'_>) -> Result<(), KirError> {
        match ask {
            Ask::Held(Held::Number(Ref::AnnouncedX))
            | Ask::Thing {
                object: Ref::Source,
                fact: OfThing::Stat(_),
            } => Ok(()),
            Ask::Thing {
                object: Ref::Source,
                fact: OfThing::Counters(kind),
            } if kind.counts() => Ok(()),
            Ask::Thing {
                object: Ref::EventObject { role },
                fact: OfThing::Stat(stat),
            } => {
                if self.event.is_some_and(|event| match role {
                    // CR 202.3e, 707.10: each cast or copy records the
                    // spell's mana value; the other events that name one don't.
                    EventObjectRole::Subject if event.names_spell(*role) => {
                        stat == Stat::ManaValue && event.all(|one| one.act.of_spell())
                    }
                    _ => event.supplies_object(*role),
                }) {
                    Ok(())
                } else {
                    unaudited("target comparison event object")
                }
            }
            Ask::Held(Held::Number(Ref::EventAmount)) => match self.event {
                Some(event) if event.supplies_amount(EventAmountRole::Occurrence) => Ok(()),
                _ => unaudited("target comparison event amount"),
            },
            Ask::Past { query } if query.window == HistoryWindow::CommittedCast => match self.event
            {
                Some(event)
                    if event.enters()
                        && (query.entry_cast()
                            || *event == EventPattern::self_enters() && query.cast_number()) =>
                {
                    Asker::trigger(event).measures(ask)
                }
                _ => unaudited("target comparison cast evidence"),
            },
            _ => Asker::GAME.measures(ask),
        }
    }
    fn works_out(&self, math: Math<'_>) -> Result<(), KirError> {
        Asker::GAME.works_out(math)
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
        value.candidate_bound().is_some() || numbered(self.0, value).is_ok()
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
                        && event.all(|one| one.act == EventAct::Dies)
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
}

/// CR 112.1, 113.1c: a spell has the characteristics it is cast with; an
/// ability has none, only a controller, targets and a source.
struct OnStack<'s>(&'s TargetSite<'s>, &'s StackPlace);

impl Knows for OnStack<'_> {
    fn here(&self) -> FoundOn {
        FoundOn {
            spell: self.1.spells,
            ability: self.1.abilities(),
            ..FoundOn::NOWHERE
        }
    }
    fn player(&self, player: &PlayerExpr) -> bool {
        self.0.names(player)
    }
    fn number(&self, value: &Amount) -> bool {
        value.candidate_bound().is_some() || numbered(self.0, value).is_ok()
    }
    fn targets(&self, things: &[TargetKind]) -> Result<(), KirError> {
        self.0.targeted(things)
    }
    // Read of a source that may be gone (CR 113.7a).
    fn from(&self, source: &Pred) -> bool {
        source.characteristics_only()
    }
    fn closed(&self, atom: &Atom, _part: bool) -> bool {
        match atom {
            Atom::ControlledBy { .. } | Atom::Targets { .. } | Atom::From { .. } => false,
            Atom::Power { value, .. }
            | Atom::Toughness { value, .. }
            | Atom::ManaValue { value, .. } => !self.number(value),
            atom => !atom.is_characteristic(),
        }
    }
}
