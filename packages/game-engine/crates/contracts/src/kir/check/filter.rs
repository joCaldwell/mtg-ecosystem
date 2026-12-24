//! Predicate, zone and set-filter auditing for KIR nodes.
use super::*;
use crate::kir::described::candidate_history;

/// A set, or the cards of a hidden zone, read as a spell or ability resolves.
/// The references in its description are in scope ([`Walk::pred`]); the engine
/// reads each once, before any member, from the step being performed.
pub(super) struct Reading<'w, 'a, 'e> {
    walk: &'w Walk<'a, 'e>,
    /// Where one named thing is; `None` for the members of `zone`.
    thing: Option<FoundOn>,
    /// The public zone; `None` for cards of a hand or library, or those an
    /// earlier step left or showed.
    zone: Option<&'w ZoneExpr>,
}

impl<'w, 'a, 'e> Reading<'w, 'a, 'e> {
    /// One named thing that is, or last was, `here`.
    pub(super) fn of(walk: &'w Walk<'a, 'e>, here: FoundOn) -> Self {
        Self {
            walk,
            thing: Some(here),
            zone: None,
        }
    }

    /// CR 107.3, 608.2h: fixed, X, a count, the source's counters, a stat of
    /// an object, or the greatest or least among permanents or graveyard cards, combined by sums
    /// and differences.
    fn measures(&self, value: &Amount) -> bool {
        match value {
            Amount::Fixed { .. } => true,
            value if value.is_announced_x() => true,
            Amount::Count {
                set: SetExpr::Matching { zone, filter },
            } => match zone {
                ZoneExpr::Hand { .. } => filter.is_empty(),
                ZoneExpr::Battlefield | ZoneExpr::Graveyards | ZoneExpr::Graveyard { .. } => {
                    self.walk.reads(zone, filter).is_ok()
                }
                _ => false,
            },
            Amount::Count { .. } => true,
            Amount::CountersOn {
                object: Ref::Source,
                counter,
            } => counter.as_ref().is_none_or(CounterKind::admitted),
            Amount::StatOf { object, .. } => self.measured(object),
            Amount::Sum { terms } => terms.iter().all(|term| self.measures(term)),
            Amount::Difference {
                minuend,
                subtrahend,
            } => self.measures(minuend) && self.measures(subtrahend),
            // CR 608.2h, 701.39a: measured once before this set is read.
            value => value.extremum_stat().is_some_and(|(_, set, _)| {
                matches!(set, SetExpr::Matching {
                    zone: zone @ (ZoneExpr::Battlefield | ZoneExpr::Graveyards | ZoneExpr::Graveyard { .. }),
                    filter,
                } if self.walk.reads(zone, filter).is_ok())
            }),
        }
    }

    /// CR 608.2h: an object read as it is or as it last was.
    fn measured(&self, object: &Ref) -> bool {
        match object {
            Ref::Source | Ref::AttachedTo | Ref::EventObject { .. } | Ref::BoundVar { .. } => true,
            Ref::Target { slot, .. } => self.walk.target_has_facts(*slot),
            Ref::Past {
                role: StepRole::Objects,
                ..
            } => true,
            _ => false,
        }
    }
}

impl Knows for Reading<'_, '_, '_> {
    fn here(&self) -> FoundOn {
        let members = || self.zone.map_or(FoundOn::CARD, FoundOn::within);
        self.thing.unwrap_or_else(members)
    }
    /// CR 101.4, 109.5, 608.2b,h: any player the step names.
    fn player(&self, player: &PlayerExpr) -> bool {
        match player {
            PlayerExpr::Where { .. } | PlayerExpr::Union { .. } => false,
            PlayerExpr::OpponentsOf { player } => player.names_one(),
            player => everyone(player) || player.names_one(),
        }
    }
    fn number(&self, value: &Amount) -> bool {
        self.measures(value)
    }
    fn object(&self, object: &Ref, names: Compared) -> bool {
        match (names, object) {
            // CR 201.5: a set never names one object this way.
            (Compared::Same, _) => false,
            // CR 109.1: a spell's "other" names an antecedent, never itself.
            (Compared::Other, Ref::Source) => self.walk.env.context != Context::Spell,
            // CR 400.7, 608.2c: an announced target, the event's object, the
            // host, or what a choice or an earlier step named.
            (
                _,
                Ref::Source
                | Ref::Target { .. }
                | Ref::EventObject { .. }
                | Ref::AttachedTo
                | Ref::BoundVar { .. }
                | Ref::Past {
                    of: Past::Kept { .. },
                    role: StepRole::Objects,
                    ..
                },
            ) => true,
            _ => false,
        }
    }
    fn shares(&self, _: SharedCharacteristic, set: &SetExpr) -> bool {
        match set {
            SetExpr::One { object } => self.measured(object),
            SetExpr::Matching {
                zone:
                    zone @ (ZoneExpr::Battlefield
                    | ZoneExpr::Graveyards
                    | ZoneExpr::Graveyard { .. }
                    | ZoneExpr::Exile),
                filter,
            } => self.walk.reads(zone, filter).is_ok(),
            SetExpr::LinkedExile { filter } => self.walk.reads_cards(filter).is_ok(),
            _ => false,
        }
    }
    // [`Walk::pred`] proves the choice is linked or encloses it.
    fn answer(&self, _: ValueKind, _: &Ref) -> bool {
        true
    }
    fn history(&self, query: &HistoryQuery) -> Result<(), KirError> {
        if query.event.binds_candidate() {
            candidate_history(query)
        } else if query.player == HistoryPlayer::CandidateController
            && self.zone == Some(&ZoneExpr::Battlefield)
        {
            self.walk.history_query(query, true)
        } else {
            unaudited("history requires a candidate or its controller")
        }
    }
    // Closed: a card's keywords in a hidden zone, or as an earlier step left
    // it, and counters on a card outside exile, which can have none.
    fn closed(&self, atom: &Atom, _part: bool) -> bool {
        match atom {
            Atom::Keyword { .. } | Atom::NotKeyword { .. } => {
                self.zone.is_none() && self.thing.is_none()
            }
            Atom::Counters { .. } => {
                !matches!(self.zone, Some(ZoneExpr::Battlefield | ZoneExpr::Exile))
                    && self.thing != Some(FoundOn::PERMANENT)
            }
            // Last known information doesn't hold it.
            Atom::Modified => self.thing.is_some(),
            _ => false,
        }
    }
}

/// Characteristics available to both live and preserved chosen-cost readers.
/// Battlefield costs can also read token identity; discard and exile take cards.
pub fn cost_characteristic_predicate(filter: &Pred, battlefield: bool) -> bool {
    filter.0.iter().all(|atom| match atom {
        atom if atom.unreadable_attack() => false,
        Atom::AnyType { kinds } => !kinds.is_empty(),
        Atom::Subtype { subtype } | Atom::NotSubtype { subtype } => !subtype.is_empty(),
        Atom::AnyOf { alternatives } => {
            alternatives.len() >= 2
                && alternatives.iter().all(|alternative| {
                    !alternative.is_empty()
                        && cost_characteristic_predicate(alternative, battlefield)
                })
        }
        Atom::Token | Atom::NotToken => battlefield,
        // CR 110.5: a permanent's tapped status, read live as the cost is
        // paid and kept in its last known information.
        Atom::Tapped | Atom::Untapped | Atom::FaceUp | Atom::FaceDown => battlefield,
        // CR 113.3: a permanent's abilities, read live and kept likewise.
        Atom::Keyword { .. } | Atom::NotKeyword { .. } if battlefield => true,
        // CR 607.2d: read from the permanent whose ability it is.
        atom if atom.reads_kept() => battlefield,
        // CR 702.78a: read as the colors the spell has once it is proposed.
        atom if atom.shares_source_color() => battlefield,
        // CR 506.4, 509.1h: a permanent's combat status, read live as the
        // cost is paid (CR 702.49a). The paid record reads no defender test.
        Atom::Attacking { defender: None } | Atom::Unblocked => battlefield,
        Atom::Attacking { defender: Some(_) } => false,
        // No cost reads a name; a chosen-cost reader would need the hidden
        // card's names, so the card audit's admission does not carry over.
        Atom::Named { .. } | Atom::NotNamed { .. } => false,
        atom => described(&Plain::CARD, &Pred(vec![atom.clone()])).is_ok(),
    })
}

/// True when a target predicate excludes the targeting source ("another").
pub fn excludes_source(filter: &Pred) -> bool {
    filter.0.contains(&Atom::IsNot {
        object: Ref::Source,
    })
}

/// Whether a filter reads its source object: names it, compares with its
/// power or toughness, or reads the choice it made on entry. Emblems and
/// resolved rules without a card source cannot evaluate these atoms, even
/// inside alternatives.
pub(in crate::kir) fn names_object(filter: &Pred) -> bool {
    filter.0.iter().any(|atom| match atom {
        atom if atom.reads_kept() => true,
        Atom::Is { .. }
        | Atom::IsNot { .. }
        | Atom::Power {
            value:
                Amount::StatOf {
                    object: Ref::Source,
                    ..
                },
            ..
        }
        | Atom::Toughness {
            value:
                Amount::StatOf {
                    object: Ref::Source,
                    ..
                },
            ..
        } => true,
        Atom::AnyOf { alternatives } => alternatives.iter().any(names_object),
        _ => false,
    })
}

impl Walk<'_, '_> {
    pub(super) fn pred(&mut self, pred: &Pred) -> Result<(), KirError> {
        for atom in &pred.0 {
            match atom {
                Atom::ClassLevel { .. } => return kind("level outside source condition"),
                atom if atom.unreadable_attack() => {
                    return kind("unreadable attack defender test");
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
                | Atom::Designated { .. }
                | Atom::Tapped
                | Atom::Untapped
                | Atom::FaceUp
                | Atom::FaceDown
                | Atom::Attacking { .. }
                | Atom::Unblocked
                | Atom::Blocking { attacker: None }
                | Atom::Blocked { by: None }
                | Atom::Token
                | Atom::NotToken
                | Atom::Keyword { .. }
                | Atom::NotKeyword { .. }
                | Atom::Counters { .. }
                | Atom::Equipped
                | Atom::Enchanted
                | Atom::BackFaceUp
                | Atom::Modified => {}
                Atom::History { query, .. } => self.history_reads(query),
                Atom::AnyType { kinds } => {
                    if kinds.is_empty() {
                        return kind("empty type alternatives");
                    }
                }
                Atom::Subtype { subtype } | Atom::NotSubtype { subtype } => {
                    if subtype.is_empty() {
                        return kind("empty subtype");
                    }
                }
                Atom::ControlledBy { player }
                | Atom::OwnedBy { player }
                | Atom::CommanderOf { player } => self.player(player)?,
                // CR 105.2, 608.2h: a filter compares each candidate with
                // its value; no candidate reader counts colours, so a colour
                // count there is refused rather than read as zero.
                Atom::Power { value, .. }
                | Atom::Toughness { value, .. }
                | Atom::ManaValue { value, .. } => {
                    if let Some((of, what)) = atom.answer_read() {
                        self.expect(&of, &[RefKind::Value(what)], "chosen number")?;
                        continue;
                    }
                    if value.any_ask(|ask| {
                        matches!(
                            ask,
                            Ask::Things {
                                fact: OfThings::Distinct(_),
                                ..
                            }
                        )
                    }) {
                        return kind("distinct count inside a filter comparison");
                    }
                    self.amount(value)?
                }
                // CR 608.2c: "the rest" excludes an enclosing pick's pool;
                // the set audit admits that pool only where core reads it.
                Atom::IsNot { object } => {
                    self.expect(object, &[RefKind::Object, RefKind::Pool], "excluded object")?;
                }
                // CR 201.5: identity with a reference is an event pattern's
                // comparison; a resolving set never names one object this way.
                Atom::Is { .. } => return unaudited("identity atom outside an event pattern"),
                // CR 301.5, 303.4, 509.1g, 608.2c: "attached to it".
                Atom::AttachedTo { host: other }
                | Atom::Blocking {
                    attacker: Some(other),
                }
                | Atom::Blocked { by: Some(other) } => {
                    self.expect(other, &[RefKind::Object], "related object")?;
                }
                Atom::SharesValue {
                    set: SetExpr::One { object },
                    ..
                } => {
                    self.expect(
                        object,
                        &[RefKind::Object, RefKind::Pool],
                        "shared characteristic",
                    )?;
                }
                Atom::SharesValue { set, .. } => self.set(set)?,
                // CR 115.9, 113.7a: asked of spells and abilities alone.
                Atom::Targets { .. } | Atom::From { .. } => {
                    return unaudited("a spell's or ability's term in a resolving set");
                }
                // CR 607.2d, 608.2c-d: a value the source keeps, or an
                // enclosing choice named.
                Atom::Chosen { what, of, .. } => {
                    self.expect(of, &[RefKind::Value(*what)], "chosen value")?;
                }
                Atom::Parity {
                    is: Parity::Chosen { of },
                    ..
                } => {
                    self.expect(of, &[RefKind::Value(ValueKind::Parity)], "chosen value")?;
                }
                Atom::Parity { .. } => {}
                Atom::AnyOf { alternatives } => {
                    if alternatives.is_empty() {
                        return kind("empty predicate alternatives");
                    }
                    for alternative in alternatives {
                        self.pred(alternative)?;
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn zone(&mut self, zone: &ZoneExpr) -> Result<(), KirError> {
        match zone {
            ZoneExpr::Graveyard { of }
            | ZoneExpr::Hand { of }
            | ZoneExpr::Library { of }
            | ZoneExpr::Command { of } => self.player(of),
            ZoneExpr::Anywhere
            | ZoneExpr::Battlefield
            | ZoneExpr::Graveyards
            | ZoneExpr::Exile
            | ZoneExpr::Stack => Ok(()),
            // CR 109.2a: only a static continuous scope names it (`Scope::zone`).
            ZoneExpr::NotBattlefield => unaudited("a set outside the battlefield"),
        }
    }

    /// CR 608.2h: whether a resolving spell or ability can say of each object
    /// in `zone` what `filter` asks.
    pub(super) fn reads(&self, zone: &ZoneExpr, filter: &Pred) -> Result<(), KirError> {
        let zone = Some(zone);
        let thing = None;
        described(
            &Reading {
                walk: self,
                thing,
                zone,
            },
            filter,
        )
    }

    /// The same of a card in a hand or library, or that a step left or showed.
    pub(super) fn reads_cards(&self, filter: &Pred) -> Result<(), KirError> {
        described(
            &Reading {
                walk: self,
                thing: None,
                zone: None,
            },
            filter,
        )
    }
}
