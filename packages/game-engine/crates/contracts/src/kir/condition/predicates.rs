//! Object satisfaction (`Satisfies`) and derived-facts, card, and permanent predicate admission.
use crate::kir::{
    Amount, Atom, Cmp, CounterKind, EventObjectRole, EventPattern, KirError, ObjectDesignation,
    PlayerExpr, Pred, Ref, SetExpr, Stat, ZoneExpr,
};
use crate::{KeywordAbility, Quantity};

use super::{Checker, CondSite, designation_domain, require, trigger_source, unread};

impl Checker<'_> {
    /// Whether the read can be absent, or why the site can't read it.
    pub(super) fn satisfies(&self, object: &Ref, filter: &Pred) -> Result<bool, KirError> {
        require(!filter.0.is_empty(), "satisfies")?;
        match (self.site, object) {
            // CR 717.2a: the bar and its grant read only the source's level.
            (CondSite::Static | CondSite::Activation { source: true }, Ref::Source)
                if matches!(
                    filter.0.as_slice(),
                    [Atom::ClassLevel {
                        cmp: Cmp::Exactly | Cmp::AtLeast,
                        level: 1..
                    }]
                ) =>
            {
                Ok(false)
            }
            // CR 701.37b, 110.5: a persistent marker or the tap status,
            // independent of continuous layers.
            (CondSite::Static, Ref::Source)
                if filter.0.iter().all(|atom| {
                    matches!(
                        atom,
                        Atom::Designated {
                            designation: ObjectDesignation::Monstrous
                        } | Atom::Tapped
                            | Atom::Untapped
                    )
                }) =>
            {
                Ok(false)
            }
            // CR 506.4, 110.5, 208.1: the source's own facts. At a trigger's
            // match the source may have left the battlefield.
            // CR 702.62b: and its own counters of one kind, read live in
            // the zone it functions in ("if this card is suspended").
            (CondSite::Trigger { pattern }, Ref::Source) => {
                trigger_source(pattern)?;
                require(
                    facts_beside_counters(filter, |counter, value| {
                        counter.is_some() && !value.is_negative()
                    }),
                    "source_filter",
                )?;
                Ok(true)
            }
            // CR 603.4, 608.2h: an event object every branch binds on the
            // battlefield, measured as it is now or as it last existed at
            // both checks, against fixed or source-stat bounds.
            (CondSite::Trigger { pattern }, Ref::EventObject { role })
                if pattern.supplies_battlefield_object(*role) =>
            {
                require(
                    facts_pred(filter, 0, Subject::EventObject),
                    "event_object_filter",
                )?;
                Ok(true)
            }
            // CR 603.10a, 400.7: every branch must bind the same public
            // departure role. Only characteristics kept for that appearance
            // are readable, at collection and again at resolution (CR 603.4).
            (CondSite::Trigger { pattern }, Ref::EventObject { role }) => {
                departure_role(pattern, *role)?;
                require(
                    facts_pred(filter, 0, Subject::Departure),
                    "departure_filter",
                )?;
                Ok(true)
            }
            // CR 611.2b, 400.7: the effect's source incarnation; absent
            // once it is gone.
            (CondSite::Duration { source: true, .. }, Ref::Source) => {
                require(facts_pred(filter, 0, Subject::Source), "source_filter")?;
                Ok(true)
            }
            // CR 611.2b, 400.7a: "until you lose control of it": the one
            // captured recipient, the spell and then the permanent it became.
            // CR 122.1: its counters are read too ("as long as it has a vow
            // counter on it").
            (CondSite::Duration { single: true, .. }, Ref::Recipient) => {
                require(
                    facts_beside_counters(filter, crate::kir::pred::counter_test_valid),
                    "recipient_filter",
                )?;
                Ok(true)
            }
            (
                CondSite::Activation { source: true } | CondSite::Rule { source: true },
                Ref::Source,
            ) => {
                require(
                    facts_beside_counters(filter, super::pred::counter_test_valid),
                    "source_filter",
                )?;
                Ok(false)
            }
            // CR 608.2b, 608.2h: an object the resolving frame bound; read
            // as unsatisfied, never absent, once it is gone.
            (CondSite::Resolution { scope }, object) => {
                scope.object(object, filter)?;
                Ok(false)
            }
            _ => Err(unread("satisfies")),
        }
    }
}

pub(super) fn departure_role(
    pattern: &EventPattern,
    role: EventObjectRole,
) -> Result<(), KirError> {
    require(
        (matches!(
            role,
            EventObjectRole::Died | EventObjectRole::LeftBattlefield
        ) && pattern.supplies_object(role))
            || pattern.may_supply_object(role),
        "departure_role",
    )
}

/// CR 107.1b, 208.3: a fixed value, or the source's power or toughness
/// (signed or not), or a sum of those.
pub(super) fn source_bound(value: &Amount, depth: usize) -> bool {
    match value {
        Amount::Fixed { .. } => true,
        Amount::StatOf {
            object: Ref::Source,
            stat,
        }
        | Amount::SignedStatOf {
            object: Ref::Source,
            stat,
        } => matches!(stat, Stat::Power | Stat::Toughness),
        Amount::Sum { terms } => {
            depth == 0 && (2..=4).contains(&terms.len()) && terms.iter().all(|t| source_bound(t, 1))
        }
        _ => false,
    }
}

pub(super) fn collect_controllers<'p>(filter: &'p Pred, out: &mut Vec<&'p PlayerExpr>) {
    for atom in &filter.0 {
        if let Atom::ControlledBy { player } = atom {
            out.push(player);
        }
    }
}

/// CR 301.5a, 303.4b: strip the one top-level attachment relation
/// answered by the static source. Only battlefield rules read its host.
pub(super) fn attachment_condition(set: &SetExpr, site: CondSite<'_>) -> Option<SetExpr> {
    let SetExpr::Matching {
        zone: ZoneExpr::Battlefield,
        filter,
    } = set
    else {
        return None;
    };
    let host = |atom: &Atom| {
        matches!(atom, Atom::AttachedTo { host: Ref::Source })
            || matches!(
                (site, atom),
                (
                    CondSite::Rule { source: true },
                    Atom::Is {
                        object: Ref::AttachedTo
                    }
                )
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

/// Where a facts predicate is read: over each permanent of a battlefield
/// count, of a duration's battlefield set, or over the source alone.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Subject {
    Board,
    DurationBoard {
        source: bool,
        single: bool,
    },
    Source,
    Departure,
    /// A live event object, which may also be bounded by the source's stats.
    EventObject,
}

/// CR 301.5, 303.4b, 611.2c: an attachment atom names a host only at the
/// top level of a duration's battlefield set, where that host is the
/// effect's captured recipient, or of a static's battlefield Exists, where
/// it is the source ([`attachment_condition`] strips that one before this).
pub(super) fn attachment_hosts(filter: &Pred, subject: Subject) -> Result<(), KirError> {
    fn nested(filter: &Pred) -> bool {
        filter.0.iter().any(|atom| match atom {
            Atom::AttachedTo { .. } => true,
            Atom::AnyOf { alternatives } => alternatives.iter().any(nested),
            _ => false,
        })
    }
    for atom in &filter.0 {
        match atom {
            Atom::AttachedTo { host } => match (subject, host) {
                (Subject::DurationBoard { single: true, .. }, Ref::Recipient) => {}
                (Subject::DurationBoard { .. }, _) => return Err(unread("attached_to:host")),
                _ => return Err(unread("attached_to:site")),
            },
            Atom::AnyOf { alternatives } if alternatives.iter().any(nested) => {
                return Err(unread("attached_to:site"));
            }
            _ => {}
        }
    }
    Ok(())
}

/// One object's own facts, and tests of its counters that `counters` admits.
fn facts_beside_counters(
    filter: &Pred,
    counters: impl Fn(Option<&CounterKind>, &Quantity) -> bool,
) -> bool {
    let is_counters = |atom: &&Atom| matches!(atom, Atom::Counters { counter, value, .. } if counters(counter.as_ref(), value));
    let rest: Vec<Atom> = (filter.0.iter())
        .filter(|atom| !is_counters(atom))
        .cloned()
        .collect();
    rest.is_empty() || facts_pred(&Pred(rest), 0, Subject::Source)
}

/// CR 613: the atoms the derived-facts reader answers for a permanent. In
/// a count, a top-level controller is any one bound player and only
/// "another" names the source; nested controllers and the source's own
/// facts read only "you", an opponent or any player.
pub(super) fn facts_pred(filter: &Pred, depth: usize, subject: Subject) -> bool {
    filter.0.len() <= 16
        && filter.0.iter().all(|atom| match atom {
            Atom::ClassLevel { .. } => false,
            Atom::Type { .. }
            | Atom::NotType { .. }
            | Atom::Legendary
            | Atom::NotLegendary
            | Atom::Basic
            | Atom::NotBasic
            | Atom::Snow
            | Atom::ManaCostX {}
            | Atom::Color { .. }
            | Atom::NotColor { .. } => true,
            Atom::AnyType { kinds } => !kinds.is_empty(),
            Atom::Subtype { subtype } | Atom::NotSubtype { subtype } => {
                crate::cast_subtype::subtype_spelling(subtype)
            }
            Atom::Power { value, .. } | Atom::Toughness { value, .. }
                if subject == Subject::EventObject =>
            {
                source_bound(value, 0)
            }
            // Bound by `Checker::board`.
            Atom::Power { value, .. }
            | Atom::Toughness { value, .. }
            | Atom::ManaValue { value, .. } => {
                value.as_fixed().is_some()
                    || (subject == Subject::Board && value.greatest_stat().is_some())
            }
            Atom::AnyOf { alternatives } => {
                depth < 8
                    && alternatives.len() >= 2
                    && alternatives
                        .iter()
                        .all(|p| !p.0.is_empty() && facts_pred(p, depth + 1, subject))
            }
            // CR 109.5, 400.7: "other than this": identity against the
            // trigger's source incarnation.
            Atom::IsNot {
                object: Ref::Source,
            } if matches!(subject, Subject::Departure | Subject::EventObject) => true,
            Atom::FaceUp | Atom::FaceDown => matches!(subject, Subject::Board | Subject::Departure),
            // CR 603.10a, 608.2h: only a departure retains the last-known
            // keywords in ObjectBefore for both intervening-if reads.
            _ if subject == Subject::EventObject
                || (subject == Subject::Departure
                    && !matches!(atom, Atom::Keyword { .. } | Atom::NotKeyword { .. })) =>
            {
                false
            }
            atom if atom.unreadable_attack() => false,
            Atom::Designated { .. }
            | Atom::Tapped
            | Atom::Untapped
            | Atom::Attacking { .. }
            | Atom::Unblocked
            | Atom::Blocking
            | Atom::Token
            | Atom::NotToken
            | Atom::Keyword { .. }
            | Atom::NotKeyword { .. } => true,
            // CR 201.2: the copiable names (CR 707.2), on the board only.
            // A source or bound object read here may be gone (CR 608.2h),
            // and its last-known facts carry no names, so "named" there
            // rejects rather than reading unsatisfied.
            Atom::Named { .. } | Atom::NotNamed { .. } => subject != Subject::Source,
            // Bound by `Checker::board`.
            Atom::ControlledBy { .. } if depth == 0 && subject != Subject::Source => true,
            Atom::ControlledBy { player } => player.is_you() || designation_domain(player),
            // CR 903.3, 903.3d: "your commander", or "a commander" of any
            // player.
            Atom::CommanderOf { player } => player.is_you() || designation_domain(player),
            // "another": a count never names the source itself, which
            // `Cond::Satisfies` reads. Another object is bound by
            // `Checker::board`.
            Atom::IsNot { object } => {
                subject != Subject::Source
                    && (*object == Ref::Source || (depth == 0 && subject == Subject::Board))
            }
            // CR 611.2b, 400.7: a duration's set may be the source
            // incarnation itself, "for as long as this remains on the
            // battlefield".
            Atom::Is { object } => {
                matches!(subject, Subject::DurationBoard { source: true, .. })
                    && *object == Ref::Source
            }
            // Bound by `attachment_hosts`.
            Atom::AttachedTo { .. } => {
                depth == 0 && matches!(subject, Subject::DurationBoard { .. })
            }
            Atom::OwnedBy { .. }
            | Atom::SharesValue { .. }
            | Atom::Counters { .. }
            | Atom::Equipped
            | Atom::Modified
            | Atom::SourceChosenColor {}
            | Atom::SourceChosenCreatureType {}
            | Atom::ChosenValue { .. }
            | Atom::History { .. } => false,
        })
}

/// CR 608.2h: the atoms the facts reader answers for one object a resolving
/// frame bound, as it is now or as it last existed; a controller reads only
/// "you", an opponent or any player, as for the source. Last-known facts do
/// not record combat (CR 506.4), so a combat status rejects.
pub(crate) fn object_facts_pred(filter: &Pred) -> bool {
    fn combat(filter: &Pred) -> bool {
        filter.0.iter().any(|atom| match atom {
            Atom::Attacking { .. } | Atom::Unblocked | Atom::Blocking => true,
            Atom::AnyOf { alternatives } => alternatives.iter().any(combat),
            _ => false,
        })
    }
    !filter.0.is_empty() && !combat(filter) && facts_pred(filter, 0, Subject::Source)
}

/// CR 404.2: a graveyard card's types and subtypes.
pub(super) fn card_pred(filter: &Pred) -> bool {
    filter.0.iter().all(|atom| match atom {
        Atom::Type { .. }
        | Atom::NotType { .. }
        | Atom::AnyType { .. }
        | Atom::Subtype { .. }
        | Atom::Legendary
        | Atom::NotLegendary
        // CR 201.2: a graveyard card's names (CR 709.4a, 712.6a).
        | Atom::Named { .. }
        | Atom::NotNamed { .. } => true,
        Atom::AnyOf { alternatives } => {
            alternatives.len() >= 2 && alternatives.iter().all(|p| !p.0.is_empty() && card_pred(p))
        }
        _ => false,
    })
}

/// The characteristic and status atoms the activation measures read with
/// fully derived facts (CR 613).
pub(super) fn permanent_atom(atom: &Atom) -> bool {
    match atom {
        Atom::Type { .. }
        | Atom::NotType { .. }
        | Atom::AnyType { .. }
        | Atom::Subtype { .. }
        | Atom::NotSubtype { .. }
        | Atom::Legendary
        | Atom::NotLegendary
        | Atom::Basic
        | Atom::NotBasic
        | Atom::Snow
        | Atom::ManaCostX {}
        | Atom::Named { .. }
        | Atom::NotNamed { .. }
        | Atom::Color { .. }
        | Atom::NotColor { .. }
        | Atom::Token
        | Atom::NotToken
        | Atom::Designated { .. }
        | Atom::Tapped
        | Atom::Untapped
        | Atom::FaceUp
        | Atom::FaceDown
        | Atom::Keyword {
            keyword: KeywordAbility::Flying,
        } => true,
        Atom::Power { value, .. } | Atom::Toughness { value, .. } => {
            value.as_fixed().is_some_and(|v| !v.is_negative())
        }
        Atom::AnyOf { alternatives } => {
            alternatives.len() >= 2
                && alternatives
                    .iter()
                    .all(|p| !p.0.is_empty() && p.0.iter().all(permanent_atom))
        }
        _ => false,
    }
}
