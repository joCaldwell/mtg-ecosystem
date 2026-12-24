//! Predicate, zone and set-filter auditing for KIR nodes.
use super::*;

/// CR 107.3, 608.2h: a number `measured_filter` reads as a set is
/// measured: fixed, X, a count ("where X is the number of ..."; `pred`
/// audits its set), the source's counters, or a stat of the source, a
/// target or the event's object, combined by sums and differences.
pub(super) fn measured_value(value: &Amount) -> bool {
    match value {
        Amount::Fixed { .. } => true,
        value if value.is_announced_x() => true,
        Amount::Count { .. } => true,
        Amount::CountersOn {
            object: Ref::Source,
            counter,
        } => counter.as_ref().is_none_or(CounterKind::admitted),
        Amount::StatOf { object, .. } => matches!(
            object,
            Ref::Source | Ref::Target { .. } | Ref::EventObject { .. }
        ),
        Amount::Sum { terms } => terms.iter().all(measured_value),
        Amount::Difference {
            minuend,
            subtrahend,
        } => measured_value(minuend) && measured_value(subtrahend),
        _ => false,
    }
}

/// CR 400.7: a member's own move this turn on `route`. Entries are read in
/// battlefield sets; departures only where a graveyard move hands each
/// member to the reader as the candidate (`graveyard_card_filter`), since
/// a graveyard count or permission reads History as Unknown.
pub(super) fn candidate_move(atom: &Atom, route: CandidateRoute) -> bool {
    matches!(atom, Atom::History { query, value, .. }
        if !value.is_negative() && query.event.candidate_route() == Some(route))
}

pub(super) fn candidate_move_check(atom: &Atom) -> Result<(), KirError> {
    match atom {
        Atom::History { query, .. } => query.check_at(super::super::HistoryReader::Candidate),
        _ => Ok(()),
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
        // CR 702.78a: read as the colors the spell has once it is proposed.
        atom if atom.shares_source_color() => battlefield,
        // CR 506.4, 509.1h: a permanent's combat status, read live as the
        // cost is paid (CR 702.49a). The paid record reads no defender test.
        Atom::Attacking { defender: None } | Atom::Unblocked => battlefield,
        Atom::Attacking { defender: Some(_) } => false,
        // No cost reads a name; a chosen-cost reader would need the hidden
        // card's names, so the card audit's admission does not carry over.
        Atom::Named { .. } | Atom::NotNamed { .. } => false,
        // The card audit already admits exactly the printed characteristic
        // reads, including fixed comparisons, at a hidden-card site.
        _ => Walk::library_card_atom(atom, false).is_ok(),
    })
}

/// True when a target predicate excludes the targeting source ("another").
pub fn excludes_source(filter: &Pred) -> bool {
    filter.0.contains(&Atom::IsNot {
        object: Ref::Source,
    })
}

/// CR 205, 208, 202.3: a hidden card's printed characteristics, as the
/// core evaluates them for a card in a library or hand.
pub(in crate::kir) fn hidden_card_filter(filter: &Pred) -> bool {
    Walk::library_card_filter(filter).is_ok()
}

/// Whether a filter reads its source object: names it, compares with its
/// power or toughness, or reads the choice it made on entry. Emblems and
/// resolved rules without a card source cannot evaluate these atoms, even
/// inside alternatives.
pub(in crate::kir) fn names_object(filter: &Pred) -> bool {
    filter.0.iter().any(|atom| match atom {
        Atom::Is { .. }
        | Atom::IsNot { .. }
        | Atom::SourceChosenColor {}
        | Atom::SourceChosenCreatureType {}
        | Atom::Power {
            value:
                Amount::SignedStatOf {
                    object: Ref::Source,
                    ..
                },
            ..
        }
        | Atom::Toughness {
            value:
                Amount::SignedStatOf {
                    object: Ref::Source,
                    ..
                },
            ..
        } => true,
        Atom::AnyOf { alternatives } => alternatives.iter().any(names_object),
        _ => false,
    })
}

/// Which players a set filter's `ControlledBy` may name beyond you, your
/// opponents and a bound player.
#[derive(Clone, Copy)]
pub(super) enum Controllers<'w, 'a, 'e> {
    Plain,
    /// A resolving board set (CR 608.2b,h).
    Resolving(&'w Walk<'a, 'e>),
    /// A set the evaluator reads (`evaluated_singleton`).
    Evaluated,
}

/// The one rule for a set filter's `ControlledBy` (CR 109.5): you or your
/// opponents; a player an enclosing choice for each player binds
/// (CR 101.4); on a resolving board set, the event's player or an
/// announced player target (CR 608.2b,h); on an evaluated set, any player
/// expression that denotes one player when read.
fn set_controller(
    player: &PlayerExpr,
    bound: &[(u32, RefKind)],
    controllers: Controllers<'_, '_, '_>,
) -> Result<(), KirError> {
    let admitted = player.is_you()
        || player.is_opponents_of_you()
        || matches!(player, PlayerExpr::Is { who: Ref::BoundVar { id } } if bound_player(bound, *id))
        || match controllers {
            Controllers::Plain => false,
            Controllers::Resolving(walk) => {
                walk.you_or_chosen_opponent(player)
                    || walk.supplies_event_player(player)
                    || (walk.player_target(player))
                        .is_ok_and(|target| target.is_some_and(TargetSpec::is_player))
            }
            Controllers::Evaluated => Walk::evaluated_singleton(player),
        };
    if admitted {
        Ok(())
    } else {
        unaudited("set controller")
    }
}

/// A predicate without its top-level attachment hosts, which
/// [`Walk::set`] checks name one object.
pub(super) fn without_attachment_host(filter: &Pred) -> Pred {
    Pred(
        filter
            .0
            .iter()
            .filter(|atom| !matches!(atom, Atom::AttachedTo { .. }))
            .cloned()
            .collect(),
    )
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
                | Atom::Legendary
                | Atom::NotLegendary
                | Atom::Basic
                | Atom::NotBasic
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
                | Atom::Blocking
                | Atom::Token
                | Atom::NotToken
                | Atom::Keyword { .. }
                | Atom::NotKeyword { .. }
                | Atom::Counters { .. }
                | Atom::Equipped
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
                Atom::ControlledBy { player } | Atom::OwnedBy { player } => self.player(player)?,
                // CR 105.2, 608.2h: a filter compares each candidate with
                // its value; no candidate reader counts colours, so a colour
                // count there is refused rather than read as zero.
                Atom::Power { value, .. }
                | Atom::Toughness { value, .. }
                | Atom::ManaValue { value, .. } => {
                    if counts_distinct(value) {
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
                // CR 611.2b: a host is read only by an "as long as" bound.
                Atom::AttachedTo { .. } => return unaudited("attachment host in resolving set"),
                Atom::SharesValue {
                    set: SetExpr::One { object },
                    ..
                } => {
                    self.expect(object, &[RefKind::Object], "shared characteristic")?;
                }
                Atom::SharesValue { .. } => return unaudited("characteristic comparison set"),
                // CR 115.9, 113.7a: asked of spells and abilities alone.
                Atom::Targets { .. } | Atom::From { .. } => {
                    return unaudited("a spell's or ability's term in a resolving set");
                }
                Atom::CommanderOf { .. } => {
                    return unaudited("commander designation outside a trigger predicate");
                }
                Atom::SourceChosenColor {} | Atom::SourceChosenCreatureType {} => {
                    return unaudited("linked static choice in resolving set");
                }
                // CR 608.2c-d: a value chosen by an enclosing choice.
                Atom::ChosenValue { var, .. } => {
                    if !self
                        .bound
                        .iter()
                        .rev()
                        .find(|(id, _)| id == var)
                        .is_some_and(|(_, kind)| *kind == RefKind::ChosenValue)
                    {
                        return scope("chosen value outside its choice");
                    }
                }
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
            ZoneExpr::Graveyard { of } | ZoneExpr::Hand { of } | ZoneExpr::Library { of } => {
                self.player(of)
            }
            ZoneExpr::Anywhere
            | ZoneExpr::Battlefield
            | ZoneExpr::Graveyards
            | ZoneExpr::Exile
            | ZoneExpr::Stack => Ok(()),
            // CR 109.2a: only a static continuous scope names it (`Scope::zone`).
            ZoneExpr::NotBattlefield => unaudited("a set outside the battlefield"),
        }
    }

    /// CR 608.2c, 608.2h: a battlefield set reads each history atom per
    /// member as the instruction is performed, given the member's
    /// controller or, for a declaration, the member itself (CR 400.7).
    /// Returns the rest of the filter for the verb's ordinary audit.
    pub(super) fn battlefield_set_history(&self, filter: &Pred) -> Result<Pred, KirError> {
        let mut ordinary = Pred::default();
        for atom in &filter.0 {
            let Atom::History { query, value, .. } = atom else {
                ordinary.0.push(atom.clone());
                continue;
            };
            if value.is_negative() {
                return unaudited("history requires a nonnegative threshold");
            }
            if query.event.binds_candidate() {
                query.check_at(super::super::HistoryReader::Candidate)?;
            } else if query.player == HistoryPlayer::CandidateController {
                self.history_query(query, true)?;
            } else {
                return unaudited("history requires a candidate or its controller");
            }
        }
        Ok(ordinary)
    }

    /// CR 301.5a, 608.2h: only a count of current battlefield members can
    /// test equipped. Check every other term under its usual reader.
    pub(super) fn battlefield_count_terms(filter: &Pred) -> std::borrow::Cow<'_, Pred> {
        let mut terms = std::borrow::Cow::Borrowed(filter);
        if filter.0.contains(&Atom::Equipped) {
            terms.to_mut().0.retain(|atom| *atom != Atom::Equipped);
        }
        terms
    }

    /// CR 608.2b,h: resolving board sets can read an announced player or
    /// the event's player before applying the ordinary battlefield predicate.
    pub(super) fn resolving_board_filter(
        &self,
        filter: &Pred,
        measured: bool,
        bound: &[(u32, RefKind)],
    ) -> Result<(), KirError> {
        let rest = self.without_source_exclusion(filter)?;
        Self::audit_set_filter(
            &ZoneExpr::Battlefield,
            &rest,
            measured,
            bound,
            Controllers::Resolving(self),
        )
    }

    /// The atoms the core can evaluate for a set in this zone (CR 608.2h).
    pub(super) fn audited_filter(zone: &ZoneExpr, filter: &Pred) -> Result<(), KirError> {
        Self::audit_set_filter(zone, filter, false, &[], Controllers::Plain)
    }

    /// [`Self::audited_filter`], also reading the variables enclosing
    /// `ForEach` nodes bind.
    pub(super) fn bound_filter(&self, zone: &ZoneExpr, filter: &Pred) -> Result<(), KirError> {
        Self::audit_set_filter(zone, filter, false, &self.bound, Controllers::Plain)
    }

    /// CR 109.1, 201.5: a permanent's own ability may exclude its exact
    /// source from a resolving board set ("all other creatures") as one
    /// top-level conjunct. The kernel set evaluator removes that object
    /// before reading the rest, which is audited as an ordinary set filter.
    /// A spell's source is never on the battlefield and its "other" names
    /// an antecedent, so a spell never carries the exclusion.
    /// CR 301.5, 303.4, 608.2c: a battlefield set's "attached to it",
    /// read against the one object the host names as the set is read
    /// (core `evaluated_set`). Only destruction and movement admit it;
    /// every other audit still rejects the atom.
    pub(super) fn without_attachment_host(&self, filter: &Pred) -> Pred {
        without_attachment_host(filter)
    }

    pub(super) fn without_source_exclusion(&self, filter: &Pred) -> Result<Pred, KirError> {
        let other = Atom::IsNot {
            object: Ref::Source,
        };
        let rest = Pred(filter.0.iter().filter(|a| **a != other).cloned().collect());
        if rest.0.len() + 1 < filter.0.len()
            || (rest.0.len() < filter.0.len() && self.env.context == Context::Spell)
        {
            return unaudited("set source exclusion");
        }
        Ok(rest)
    }

    /// `controllers` reaches only the filter's own top-level atoms: a nested
    /// extremum set or `AnyOf` alternative is audited with
    /// [`Controllers::Plain`], because the resolving frame and the evaluator
    /// supply their players only to the set they read.
    pub(super) fn audit_set_filter(
        zone: &ZoneExpr,
        filter: &Pred,
        measured: bool,
        bound: &[(u32, RefKind)],
        controllers: Controllers<'_, '_, '_>,
    ) -> Result<(), KirError> {
        for atom in &filter.0 {
            match atom {
                Atom::ClassLevel { .. } => return kind("level outside source condition"),
                atom if atom.unreadable_attack() => {
                    return kind("unreadable attack defender test");
                }
                // CR 110.5d, 506.3–4, 109.4: graveyard cards have no
                // permanent status, combat participation, or controller.
                Atom::Counters { counter, value, .. }
                    if matches!(zone, ZoneExpr::Exile | ZoneExpr::Battlefield)
                        && counter_test_valid(counter.as_ref(), value) => {}
                Atom::Designated { .. }
                | Atom::Tapped
                | Atom::Untapped | Atom::FaceUp | Atom::FaceDown
                | Atom::Attacking { .. }
                | Atom::Unblocked
                | Atom::Blocking
                | Atom::Counters { .. }
                | Atom::Modified
                | Atom::ControlledBy { .. }
                    if *zone != ZoneExpr::Battlefield =>
                {
                    return unaudited("battlefield predicate outside the battlefield");
                }
                Atom::Type { .. }
                | Atom::NotType { .. }
                | Atom::AnyType { .. }
                | Atom::Subtype { .. }
                | Atom::NotSubtype { .. }
                | Atom::Legendary
                | Atom::NotLegendary
                | Atom::Basic
                | Atom::NotBasic
                | Atom::ManaCostX {}
                // CR 201.2: names are copiable values, read in any zone.
                | Atom::Named { .. }
                | Atom::NotNamed { .. }
                | Atom::Color { .. }
                | Atom::NotColor { .. }
                // CR 205.2a, 205.3: the chosen type is a characteristic,
                // read in any zone; `pred` proves its choice encloses it.
                | Atom::ChosenValue { .. }
                | Atom::Designated { .. }
                | Atom::Tapped
                | Atom::Untapped | Atom::FaceUp | Atom::FaceDown
                | Atom::Attacking { .. }
                | Atom::Unblocked
                // CR 111.6: tokenhood is identity. Graveyard card sets
                // already exclude tokens regardless of this predicate.
                | Atom::Token
                | Atom::NotToken
                | Atom::Keyword { .. }
                | Atom::NotKeyword { .. } => {}
                Atom::ControlledBy { player } => set_controller(player, bound, controllers)?,
                Atom::OwnedBy { player } if player.is_you() => {}
                // CR 608.2c: the player an enclosing per-player step binds.
                Atom::OwnedBy {
                    player:
                        PlayerExpr::Is {
                            who: Ref::BoundVar { id },
                        },
                } if bound_player(bound, *id) => {}
                Atom::Modified => {}
                Atom::Counters { .. } => return unaudited("set counter comparison"),
                Atom::History { .. }
                    if *zone == ZoneExpr::Battlefield
                        && candidate_move(atom, CandidateRoute::Entry) =>
                {
                    candidate_move_check(atom)?;
                }
                // CR 608.2h: a battlefield set the step reads as it is
                // performed measures X or an object the site names first.
                Atom::Power { value, .. }
                | Atom::Toughness { value, .. }
                | Atom::ManaValue { value, .. } => {
                    let measured = measured && *zone == ZoneExpr::Battlefield;
                    // CR 608.2h, 701.39a: the greatest or least stat among a
                    // battlefield set, measured once before this set is read;
                    // its own set is an unmeasured battlefield read.
                    if let Some((
                        _,
                        SetExpr::Matching {
                            zone: inner @ ZoneExpr::Battlefield,
                            filter: extreme,
                        },
                        _,
                    )) = value.extremum_stat()
                        && measured
                    {
                        Self::audit_set_filter(inner, extreme, false, bound, Controllers::Plain)?;
                    } else if value.as_fixed().is_none() && !(measured && measured_value(value)) {
                        return unaudited("computed set comparison");
                    }
                }
                // CR 608.2c: "the rest" excludes what an enclosing object
                // choice took (core `pool_exclusions`), read at top level.
                Atom::IsNot {
                    object: Ref::BoundVar { id },
                } if *zone == ZoneExpr::Battlefield
                    && bound
                        .iter()
                        .any(|(var, kind)| var == id && *kind == RefKind::Pool) => {}
                // CR 608.2c: "all other" excludes the antecedent a spell
                // names: an announced target, the trigger event's object or
                // the permanent the source is attached to (core `kernel_set`)
                // or an earlier step's recorded objects (core
                // `pool_exclusions`).
                Atom::IsNot {
                    object: Ref::Target { .. } | Ref::EventObject { .. } | Ref::AttachedTo,
                } if *zone == ZoneExpr::Battlefield => {}
                Atom::IsNot {
                    object:
                        Ref::Past {
                            of: Past::Kept { .. },
                            role: StepRole::Objects,
                            ..
                        },
                } if *zone == ZoneExpr::Battlefield => {}
                Atom::AnyOf { alternatives } => {
                    if alternatives.iter().any(|alternative| {
                        alternative.0.iter().any(|atom| {
                            matches!(
                                atom,
                                Atom::IsNot {
                                    object: Ref::BoundVar { .. }
                                }
                            )
                        })
                    }) {
                        return unaudited("set filter atom");
                    }
                    alternatives.iter().try_for_each(|alternative| {
                        Self::audit_set_filter(
                            zone,
                            alternative,
                            measured,
                            bound,
                            Controllers::Plain,
                        )
                    })?;
                }
                Atom::Equipped
                | Atom::Blocking
                | Atom::CommanderOf { .. }
                | Atom::SharesValue { .. }
                | Atom::OwnedBy { .. }
                | Atom::IsNot { .. }
                | Atom::Is { .. }
                | Atom::AttachedTo { .. }
                | Atom::History { .. }
                | Atom::Targets { .. }
                | Atom::From { .. }
                | Atom::SourceChosenColor {}
                | Atom::SourceChosenCreatureType {} => {
                    return unaudited("set filter atom");
                }
            }
        }
        Ok(())
    }
}
