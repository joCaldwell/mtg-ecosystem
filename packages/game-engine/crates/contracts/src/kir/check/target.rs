//! What a target's printed description may test (CR 601.2c, 608.2b).
use super::*;

/// CR 107.3a, 601.2c, 608.2b, 701.23a: a comparison may use X and
/// fixed offsets. A battlefield target may also read the source's stat
/// (current or last known, CR 113.7a).
pub(super) fn target_bound(value: &Amount, source: bool) -> bool {
    match value {
        Amount::Fixed { .. } => true,
        Amount::StatOf {
            object: Ref::Source,
            ..
        } => source,
        Amount::Sum { terms } => terms.iter().all(|term| target_bound(term, source)),
        Amount::Difference {
            minuend,
            subtrahend,
        } => target_bound(minuend, source) && target_bound(subtrahend, source),
        _ => value.is_announced_x(),
    }
}

fn target_stat_bound(atom: &Atom) -> bool {
    matches!(
        atom,
        Atom::Power { value, .. } | Atom::Toughness { value, .. } | Atom::ManaValue { value, .. }
            if target_bound(value, true)
    )
}

pub(in crate::kir) fn audit_target_predicate(
    filter: &Pred,
    graveyard: bool,
    event: Option<&TriggerCondition>,
    per_player: bool,
) -> Result<(), KirError> {
    if filter.0.is_empty() {
        return unaudited("empty target predicate");
    }
    if graveyard {
        for atom in &filter.0 {
            // CR 400.7e, 603.3d: only a death supplies the graveyard
            // incarnation to exclude when announcing a target.
            if let Atom::IsNot {
                object:
                    Ref::EventObject {
                        role: EventObjectRole::ZoneChangeSuccessor,
                    },
            } = atom
                && event.is_some_and(|e| e.pattern().supplies_object(EventObjectRole::Died))
            {
                continue;
            }
            if !matches!(atom, Atom::ManaValue { cmp: Cmp::AtMost, value } if value.is_announced_x())
            {
                Walk::library_card_filter(&Pred(vec![atom.clone()]))?;
            }
        }
        return Ok(());
    }
    filter.0.iter().try_for_each(|atom| match atom {
        // CR 601.2c: a per-player pick's slot names the player it is for;
        // the program's per-player count binds it.
        Atom::ControlledBy {
            player: PlayerExpr::Is {
                who: Ref::PickPlayer,
            },
        } if per_player => Ok(()),
        _ => battlefield_target_atom(atom, true, event),
    })
}

/// The evergreen keywords a battlefield target filter may test.
const TARGET_FILTER_KEYWORDS: [KeywordAbility; 17] = [
    KeywordAbility::Defender,
    KeywordAbility::Flying,
    KeywordAbility::Reach,
    KeywordAbility::Vigilance,
    KeywordAbility::Haste,
    KeywordAbility::Lifelink,
    KeywordAbility::Deathtouch,
    KeywordAbility::Indestructible,
    KeywordAbility::Trample,
    KeywordAbility::FirstStrike,
    KeywordAbility::DoubleStrike,
    KeywordAbility::Menace,
    KeywordAbility::Plainswalk,
    KeywordAbility::Islandwalk,
    KeywordAbility::Swampwalk,
    KeywordAbility::Mountainwalk,
    KeywordAbility::Forestwalk,
];

/// Whether a live permanent target may test this keyword.
pub fn target_filter_keyword(keyword: KeywordAbility) -> bool {
    TARGET_FILTER_KEYWORDS.contains(&keyword)
}

/// CR 601.2c, 608.2b: a battlefield target's characteristic, status and
/// keyword terms, evaluated on the permanent's current derived facts at
/// announcement and again at resolution (CR 110.5, 506.4, 509.1g,
/// 613.1d-f). Stat bounds are [`target_bound`]s. "Another" (`IsNot` the source) is a
/// top-level conjunct. Controller terms use the target domain, except a
/// player the trigger's `event` supplies.
pub(super) fn battlefield_target_atom(
    atom: &Atom,
    top: bool,
    event: Option<&TriggerCondition>,
) -> Result<(), KirError> {
    match atom {
        atom if atom.unreadable_attack() => kind("unreadable attack defender test"),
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
        // CR 201.2, 708.2a: names, read on the permanent's copiable values.
        | Atom::Named { .. }
        | Atom::NotNamed { .. }
        | Atom::Color { .. }
        | Atom::NotColor { .. }
        | Atom::Designated {..} | Atom::Tapped
        | Atom::Untapped
        | Atom::Attacking { .. } | Atom::Unblocked
        | Atom::Blocking
        | Atom::Token
        | Atom::NotToken
        // CR 700.9: counters and attachments, read as the permanent is now.
        | Atom::Modified => Ok(()),
        Atom::Keyword { keyword } | Atom::NotKeyword { keyword }
            if target_filter_keyword(*keyword) =>
        {
            Ok(())
        }
        atom if target_stat_bound(atom) => Ok(()),
        // CR 601.2c: another object's stat (a target, a step's result or
        // an event's object) is not read when targets are chosen.
        Atom::Power { .. } | Atom::Toughness { .. } | Atom::ManaValue { .. } => {
            unaudited("target compared object")
        }
        Atom::IsNot {
            object: Ref::Source,
        } if top => Ok(()),
        // CR 603.3d, 608.2b: the trigger's binding freezes the player, so
        // announcement and the resolution recheck read the same one.
        Atom::ControlledBy {
            player:
                PlayerExpr::Is {
                    who: Ref::EventPlayer { role },
                },
        } if top && event.is_some_and(|event| event_supplies(event, *role)) => Ok(()),
        Atom::Counters { counter, value, .. }
            if counter_test_valid(counter.as_ref(), value) =>
        {
            Ok(())
        }
        Atom::History { query, value, .. } if !value.is_negative() && query.event.binds_candidate() => {
            query.check_at(super::HistoryReader::Candidate)
        }
        Atom::AnyOf { alternatives }
            if alternatives.len() >= 2 && alternatives.iter().all(|a| !a.0.is_empty()) =>
        {
            alternatives
                .iter()
                .flat_map(|alternative| &alternative.0)
                .try_for_each(|atom| battlefield_target_atom(atom, false, None))
        }
        _ => unaudited("battlefield target predicate atom"),
    }
}
