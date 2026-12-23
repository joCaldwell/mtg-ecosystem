//! What a target's printed description may test (CR 601.2c, 608.2b).
use super::*;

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

/// What the ability that announces a target supplies to its description.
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
    /// Whether `atom` compares a stat with a value this site can read.
    fn compares(&self, atom: &Atom) -> bool {
        // CR 202.3e, 707.10: each cast or copy records the spell's mana
        // value; the other events that name a spell do not.
        let cast_spell = self.event.is_some_and(|event| {
            event
                .alternatives()
                .all(|e| matches!(e, EventPattern::Cast { .. } | EventPattern::Copy { .. }))
        });
        let reads = BoundReads {
            source: true,
            cast_spell,
        };
        matches!(
            atom,
            Atom::Power { value, .. }
                | Atom::Toughness { value, .. }
                | Atom::ManaValue { value, .. }
                if target_bound(value, reads)
        )
    }
}

pub(in crate::kir) fn audit_target_predicate(
    filter: &Pred,
    graveyard: bool,
    site: TargetSite<'_>,
) -> Result<(), KirError> {
    if filter.0.is_empty() {
        return unaudited("empty target predicate");
    }
    filter.0.iter().try_for_each(|atom| match atom {
        Atom::SourceChosenCreatureType {} if site.linked_type => Ok(()),
        atom if site.compares(atom) => Ok(()),
        // CR 400.7e, 603.3d: only a death supplies the graveyard
        // incarnation to exclude when announcing a target.
        Atom::IsNot {
            object:
                Ref::EventObject {
                    role: EventObjectRole::ZoneChangeSuccessor,
                },
        } if graveyard
            && site
                .event
                .is_some_and(|e| e.supplies_object(EventObjectRole::Died)) =>
        {
            Ok(())
        }
        // CR 601.2c: an ability of a graveyard card that names another one
        // chooses it while its source is still there.
        Atom::IsNot {
            object: Ref::Source,
        } if graveyard => Ok(()),
        // CR 601.2c, 603.3d: the player whose graveyard it is: the one a
        // per-player pick is for, or the one the trigger's event froze.
        Atom::OwnedBy {
            player: PlayerExpr::Is { who },
        } if graveyard
            && match who {
                Ref::PickPlayer => site.per_player,
                Ref::EventPlayer { role } => {
                    site.event.is_some_and(|event| event_supplies(event, *role))
                }
                _ => false,
            } =>
        {
            Ok(())
        }
        _ if graveyard => Walk::library_card_atom(atom, false),
        // CR 108.3, 903.3d: any player's commander, and what you own.
        Atom::CommanderOf {
            player: PlayerExpr::EachPlayer,
        } => Ok(()),
        Atom::OwnedBy { player } if player.is_you() => Ok(()),
        // CR 601.2c: a per-player pick's slot names the player it is for;
        // the program's per-player count binds it.
        Atom::ControlledBy {
            player: PlayerExpr::Is {
                who: Ref::PickPlayer,
            },
        } if site.per_player => Ok(()),
        _ => battlefield_target_atom(atom, true, site.event),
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
    event: Option<&EventPattern>,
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
        | Atom::Untapped | Atom::FaceUp | Atom::FaceDown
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
        atom if TargetSite::default().compares(atom) => Ok(()),
        // CR 601.2c: another object's stat (a target, a step's result or
        // an event's object) is not read when targets are chosen.
        Atom::Power { .. } | Atom::Toughness { .. } | Atom::ManaValue { .. } => {
            unaudited("target compared object")
        }
        Atom::IsNot {
            object: Ref::Source | Ref::AttachedTo,
        } if top => Ok(()),
        Atom::IsNot {
            object: Ref::EventObject { role },
        } if top && event.is_some_and(|event| event.supplies_battlefield_object(*role)) => Ok(()),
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
