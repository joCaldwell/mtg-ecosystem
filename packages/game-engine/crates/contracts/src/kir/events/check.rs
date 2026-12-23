//! Event pattern admission (`check_event`, `check_additional_trigger_cause`),
//! shared atom/predicate checks, and branch orchestration.
use crate::kir::{
    Atom, Context, ControllerRole, KirError, Past, PlayerExpr, Pred, Ref, SharedCharacteristic,
    StepRole, ZoneExpr, counter_test_valid,
};

use super::check_actions;
use super::check_combat;
use super::check_damage;
use super::check_zones;
use super::{ActionSubject, EventGroupBy, EventPattern, HistoryZone, SetExpr};

/// The player expressions an event pattern may name: "you", each opponent
/// or each player (CR 109.5, 102.3).
pub(super) fn event_players(player: &PlayerExpr) -> bool {
    *player == PlayerExpr::opponents(Context::Triggered)
        || matches!(
            player,
            PlayerExpr::Is {
                who: Ref::Controller {
                    role: ControllerRole::AbilityController
                }
            } | PlayerExpr::Is {
                who: Ref::AttachedPlayer
            } | PlayerExpr::EachPlayer
        )
}

/// The atoms an event's object predicate may use. Each one is evaluated on
/// the event's frozen or current object facts without an invocation: card
/// types, supertypes, subtypes, colors, keywords, fixed power, toughness,
/// mana value and counter comparisons, tapped status, tokens, control by an event
/// player expression, a graveyard card's or created token's owner, and
/// identity with the source, its host or an object a created trigger took.
fn event_atom(atom: &Atom, depth: usize, reads: ObjectReads<'_>) -> Result<(), KirError> {
    let ok = match atom {
        Atom::FaceUp | Atom::FaceDown => reads.permanent,
        Atom::ClassLevel { .. } => false,
        Atom::Type { .. }
        | Atom::NotType { .. }
        | Atom::Legendary
        | Atom::NotLegendary
        | Atom::Basic
        | Atom::NotBasic
        | Atom::ManaCostX {}
        | Atom::Color { .. }
        | Atom::NotColor { .. }
        | Atom::Designated { .. }
        | Atom::Tapped
        | Atom::Untapped
        | Atom::Token
        | Atom::NotToken
        | Atom::Keyword { .. }
        | Atom::NotKeyword { .. } => true,
        Atom::AnyType { kinds } => kinds.len() >= 2,
        Atom::Subtype { subtype } | Atom::NotSubtype { subtype } => {
            crate::cast_subtype::subtype_spelling(subtype)
        }
        Atom::ControlledBy { player } => event_players(player),
        Atom::OwnedBy { player } => {
            let you = *player == PlayerExpr::you(Context::Triggered);
            (reads.graveyard_owner && (you || *player == PlayerExpr::opponents(Context::Triggered)))
                || (reads.token_owner && you)
        }
        Atom::Power { value, .. }
        | Atom::Toughness { value, .. }
        | Atom::ManaValue { value, .. } => value.as_fixed().is_some(),
        Atom::Counters { counter, value, .. } => counter_test_valid(counter.as_ref(), value),
        // CR 603.7c: by identity, whatever the object is by then.
        Atom::Is {
            object:
                Ref::Past {
                    of: Past::Kept { id },
                    role: StepRole::Objects,
                    side: None,
                },
        } => reads.taken.contains(id),
        Atom::Is { object } | Atom::IsNot { object } => {
            matches!(object, Ref::Source | Ref::AttachedTo)
        }
        Atom::AnyOf { alternatives } => {
            if depth >= 8 || alternatives.is_empty() {
                false
            } else {
                for alternative in alternatives {
                    event_pred(alternative, depth + 1, reads)?;
                }
                true
            }
        }
        Atom::CommanderOf { player } => {
            reads.commander && (*player == PlayerExpr::EachPlayer || player.is_you())
        }
        // CR 607.2d: the source's linked answer, read in before matching.
        Atom::SourceChosenCreatureType {} => reads.linked_type,
        // CR 201.2: an event object's names would be read from last-known
        // information, which no name reader supplies.
        Atom::Named { .. }
        | Atom::NotNamed { .. }
        | Atom::SharesValue { .. }
        | Atom::Attacking { .. }
        | Atom::Unblocked
        | Atom::Blocking
        | Atom::Equipped
        | Atom::Modified
        | Atom::SourceChosenColor {}
        | Atom::ChosenValue { .. }
        | Atom::AttachedTo { .. }
        | Atom::History { .. } => false,
    };
    if ok {
        Ok(())
    } else {
        Err(KirError::Unaudited(format!(
            "event object atom {}",
            serde_json::to_string(atom).unwrap_or_default()
        )))
    }
}

fn type_comparison_set(set: &SetExpr) -> bool {
    let SetExpr::Matching { zone, filter } = set else {
        return false;
    };
    match zone {
        ZoneExpr::Battlefield | ZoneExpr::Graveyards => {
            event_pred(filter, 0, ObjectReads::default()).is_ok()
                && !mentions(filter, Ref::Source)
                && !mentions(filter, Ref::AttachedTo)
        }
        // Across hidden zones, only compare the public commander designation.
        ZoneExpr::Anywhere => matches!(filter.0.as_slice(),
            [Atom::CommanderOf { player }] if *player == PlayerExpr::you(Context::Triggered)),
        _ => false,
    }
}

/// What an event's object predicate may read beyond its own facts.
#[derive(Clone, Copy, Default)]
pub(super) struct ObjectReads<'a> {
    pub(super) permanent: bool,
    /// CR 903.3: the commander designation of the physical permanent.
    pub(super) commander: bool,
    /// CR 607.2d: the source's linked creature-type choice.
    pub(super) linked_type: bool,
    /// CR 400.3: a graveyard destination identifies the card's owner.
    pub(super) graveyard_owner: bool,
    /// CR 111.2: a created token's owner is the player who created it.
    pub(super) token_owner: bool,
    /// CR 603.7c: the entries of one object each a created trigger took.
    pub(super) taken: &'a [u32],
}

/// What an event may read of the ability it belongs to.
#[derive(Clone, Copy, Default)]
pub(super) struct EventSource<'a> {
    pub(super) attachment: bool,
    pub(super) linked_type: bool,
    pub(super) taken: &'a [u32],
}

pub(super) fn event_pred(
    pred: &Pred,
    depth: usize,
    reads: ObjectReads<'_>,
) -> Result<(), KirError> {
    if pred.0.len() > 16 {
        return Err(KirError::Unaudited("event object predicate bound".into()));
    }
    pred.0
        .iter()
        .try_for_each(|atom| event_atom(atom, depth, reads))
}

/// Apply the same host evidence rules to the event object and the
/// ability source whose cost caused the tap (CR 301.5, 303.4, 702.122b).
pub(super) fn check_event_object(
    object: &Pred,
    attachment: bool,
    reads: ObjectReads<'_>,
) -> Result<(), KirError> {
    event_pred(object, 0, reads)?;
    if !attachment && mentions(object, Ref::AttachedTo) {
        return Err(KirError::Scope(
            "attached-to event object without a host".into(),
        ));
    }
    // A snapshot records no historical host, so recovery can prove
    // that an object was the host but never that it was not.
    if any_atom(object, &|a| {
        matches!(
            a,
            Atom::IsNot {
                object: Ref::AttachedTo
            }
        )
    }) {
        return Err(KirError::Unaudited("event object excludes the host".into()));
    }
    Ok(())
}

/// CR 603.2: admit an event pattern. Its object predicate uses only the
/// atoms [`event_atom`] evaluates and its players are event player
/// expressions. `attachment` states whether the source is an Aura or
/// Equipment, the only sources with a host (CR 301.5, 303.4);
/// `linked_type` whether it has a linked creature-type choice (CR 607.2d).
pub fn check_event(
    pattern: &EventPattern,
    attachment: bool,
    linked_type: bool,
) -> Result<(), KirError> {
    let source = EventSource {
        attachment,
        linked_type,
        taken: &[],
    };
    check_event_of(pattern, source)
}

/// CR 603.7, 603.7c: admit the event of a created trigger, which may test
/// the one object of each entry in `taken`.
pub(in crate::kir) fn check_created_event(
    pattern: &EventPattern,
    taken: &[u32],
) -> Result<(), KirError> {
    // CR 106.6, 603.11, 605.1b: these belong to a mana unit, to a static of
    // the source and to mana abilities. A targeting event has no observer
    // that is no permanent yet.
    let bound = pattern.alternatives().any(|event| {
        matches!(
            event,
            EventPattern::ManaSpent { .. }
                | EventPattern::LinkedStaticApplied { .. }
                | EventPattern::BecomesTarget { .. }
                | EventPattern::Cast {
                    targets_source: true,
                    ..
                }
        ) || event.taps_for_mana()
            || event.casts_source()
    });
    if bound {
        return Err(KirError::Unaudited(format!(
            "created trigger event {}",
            pattern.reporting_key()
        )));
    }
    let source = EventSource {
        taken,
        ..EventSource::default()
    };
    check_event_of(pattern, source)
}

fn check_event_of(pattern: &EventPattern, source: EventSource<'_>) -> Result<(), KirError> {
    check_event_branches(pattern, source, 0, None)?;
    // CR 603.2c, 700.1: a group and a sibling must never claim the same
    // actual member. Entry and damage have distinct event kinds. Graveyard
    // movement can overlap other zone events, so keep it standalone.
    if matches!(pattern, EventPattern::AnyOf { .. }) {
        use EventPattern::*;
        let (mut entry, mut damage) = (None, None);
        let overlap =
            || KirError::Scope("grouped alternatives must share a membership boundary".into());
        for branch in pattern.alternatives() {
            // check_event_branches proves each group's members are homogeneous.
            let (member, grouped) = match branch {
                Grouped { pattern, .. } => (pattern.alternatives().next().unwrap(), true),
                event => (event, false),
            };
            let previous = match member {
                Enters { .. } => &mut entry,
                DealsDamage { .. } | IsDealtDamage { .. } => &mut damage,
                _ if grouped => return Err(overlap()),
                // CR 305.1, 603.6a: playing a land or moving a card out
                // of a graveyard can be the very same entry.
                LandPlayed { .. } | Moves { to: None, .. } => &mut entry,
                _ => continue,
            };
            if previous
                .replace(grouped)
                .is_some_and(|prior| prior || grouped)
            {
                return Err(overlap());
            }
        }
    }
    if pattern.functioning_zone().is_none() {
        return Err(KirError::Scope(
            "event alternatives differ in functioning zone".into(),
        ));
    }
    Ok(())
}

/// CR 603.2d: the event of an additional-triggers static's "If [event]
/// causes": entering, casting or copying, matched as a trigger's event is,
/// with "you" the static's controller. A cause never names the static's
/// source or host: the matcher binds those to the triggering permanent.
/// A look-back cause (CR 603.10a) is not decided here.
pub fn check_additional_trigger_cause(cause: &EventPattern) -> Result<(), KirError> {
    check_event(cause, false, false)?;
    let identity = |pred: &Pred| mentions(pred, Ref::Source) || mentions(pred, Ref::AttachedTo);
    for event in cause.alternatives() {
        let reads_identity = match event {
            EventPattern::Enters { object, .. } => identity(object),
            EventPattern::Cast {
                spell,
                targets_source,
                target,
                ..
            } => *targets_source || !target.is_empty() || identity(spell),
            EventPattern::Copy { spell, .. } => identity(spell),
            _ => {
                return Err(KirError::Unaudited(
                    "additional-triggers cause event".into(),
                ));
            }
        };
        if reads_identity {
            return Err(KirError::Scope(
                "additional-triggers cause names the source".into(),
            ));
        }
    }
    Ok(())
}

fn check_event_branches(
    pattern: &EventPattern,
    source: EventSource<'_>,
    depth: usize,
    group: Option<EventGroupBy>,
) -> Result<(), KirError> {
    match pattern {
        EventPattern::AnyOf { first, second } if depth < 8 => {
            check_event_branches(first, source, depth + 1, group)?;
            return check_event_branches(second, source, depth + 1, group);
        }
        EventPattern::AnyOf { .. } => {
            return Err(KirError::Unaudited("event alternative depth".into()));
        }
        EventPattern::Grouped { pattern, by } => {
            if group.is_some() {
                return Err(KirError::Scope("nested event membership".into()));
            }
            check_event_branches(pattern, source, depth + 1, Some(*by))?;
            let damage = pattern
                .alternatives()
                .all(|leaf| matches!(leaf, EventPattern::DealsDamage { .. }));
            let entry = *by == EventGroupBy::Event
                && pattern
                    .alternatives()
                    .all(|leaf| matches!(leaf, EventPattern::Enters { from: None, .. }));
            // CR 603.2c, 603.10a: one card filter and one observer view.
            // The leaf audit above proves the specified zone is a graveyard.
            let moved = *by == EventGroupBy::Event
                && matches!(pattern.as_ref(), EventPattern::Moves {
                    object, from, not_from: None, to,
                } if from.is_some() != to.is_some() && object.0.contains(&Atom::NotToken));
            // CR 701.9a: one player's discards.
            let discarded = *by == EventGroupBy::Event
                && matches!(pattern.as_ref(), EventPattern::Discards { player, cycled: false, .. }
                    if player.is_you());
            return if damage || entry || moved || discarded {
                Ok(())
            } else {
                Err(KirError::Scope(
                    "event lacks a supported group membership".into(),
                ))
            };
        }
        EventPattern::Enters { .. }
        | EventPattern::Cast { .. }
        | EventPattern::LandPlayed { .. }
        | EventPattern::Moves { .. }
        | EventPattern::LeavesBattlefield { .. } => check_zones::check_shape(pattern)?,
        EventPattern::DealsDamage { .. }
        | EventPattern::DamagePrevented { .. }
        | EventPattern::Spared { .. } => check_damage::check_shape(pattern, depth, group)?,
        EventPattern::BecomesTarget { .. }
        | EventPattern::CounterThreshold { .. }
        | EventPattern::CountersPlaced { .. }
        | EventPattern::BecomesTapped { .. }
        | EventPattern::ManaSpent { .. }
        | EventPattern::LinkedStaticApplied { .. }
        | EventPattern::KeywordAction { .. } => check_actions::check_shape(pattern, depth, group)?,
        EventPattern::Dies { .. }
        | EventPattern::BecomesStatus { .. }
        | EventPattern::Attacks { .. }
        | EventPattern::AttackDeclaration { .. }
        | EventPattern::AttacksAlone { .. }
        | EventPattern::AttacksWithGreaterPower { .. }
        | EventPattern::AttacksUnblocked { .. }
        | EventPattern::Copy { .. }
        | EventPattern::Activates { .. }
        | EventPattern::Draws { .. }
        | EventPattern::GainsLife { .. }
        | EventPattern::Sacrifices { .. }
        | EventPattern::Discards { .. }
        | EventPattern::Mills { .. }
        | EventPattern::CoinFlip { .. }
        | EventPattern::Blocks { .. }
        | EventPattern::BecomesBlocked { .. }
        | EventPattern::BlockingPair { .. }
        | EventPattern::IsDealtDamage { .. }
        | EventPattern::StepBegins { .. }
        | EventPattern::DayNightChanged { .. } => {}
    }
    check_event_players(pattern, source.attachment)?;
    check_combat::check_event(pattern)?;
    check_zones::check_cast_target(pattern)?;
    check_damage::check_permanent_recipient(pattern, source)?;
    check_primary_object(pattern, source)
}

fn check_event_players(pattern: &EventPattern, attachment: bool) -> Result<(), KirError> {
    if (!attachment
        || matches!(
            pattern,
            EventPattern::BecomesTarget { .. } | EventPattern::ManaSpent { .. }
        ))
        && pattern.names_enchanted_player()
    {
        return Err(KirError::Scope(
            "enchanted player without an event host".into(),
        ));
    }
    let players: &[&PlayerExpr] = match pattern {
        EventPattern::Cast { caster, .. } => &[caster],
        EventPattern::Copy { copier, .. } => &[copier],
        EventPattern::BecomesTapped {
            activator: Some(player),
            ..
        } => &[player],
        EventPattern::StepBegins { active, .. } => &[active],
        EventPattern::Draws { player, .. }
        | EventPattern::Activates { player, .. }
        | EventPattern::AttackDeclaration { player, .. }
        | EventPattern::GainsLife { player, .. }
        | EventPattern::Sacrifices { player, .. }
        | EventPattern::Discards { player, .. }
        | EventPattern::Mills { player, .. }
        | EventPattern::CoinFlip { player, .. }
        | EventPattern::KeywordAction {
            subject: ActionSubject::Player(player),
            ..
        }
        | EventPattern::LandPlayed { player, .. } => &[player],
        EventPattern::BecomesTarget { by, .. } => &[by],
        EventPattern::CountersPlaced {
            placer: Some(placer),
            ..
        } => &[placer],
        EventPattern::DealsDamage {
            recipient: Some(recipient),
            ..
        }
        | EventPattern::DamagePrevented {
            recipient: Some(recipient),
            ..
        } => &[recipient],
        _ => &[],
    };
    // Only a step's active player is compared with the host's controller.
    let host_step = attachment
        && matches!(pattern, EventPattern::StepBegins { .. })
        && pattern.names_host_controller();
    if let Some(player) = players.iter().find(|p| !host_step && !event_players(p)) {
        return Err(KirError::Unaudited(format!("event player {player:?}")));
    }
    Ok(())
}

fn check_primary_object(
    pattern: &EventPattern,
    EventSource {
        attachment,
        linked_type,
        taken,
    }: EventSource<'_>,
) -> Result<(), KirError> {
    // CR 106.6, 608.2h: a mana-spent trigger can compare the spell's
    // creature types to a set captured when the mana was spent.
    let compared;
    let object = match pattern {
        EventPattern::ManaSpent { spell } => {
            compared = Pred(
                spell
                    .0
                    .iter()
                    .filter(|atom| {
                        !matches!(atom, Atom::SharesValue { characteristic: SharedCharacteristic::CreatureType, set } if type_comparison_set(set))
                    })
                    .cloned()
                    .collect(),
            );
            Some(&compared)
        }
        // CR 106.12a, 607.2a: only the frozen mana producer can compare
        // names with the cards linked to this observer at match time.
        EventPattern::BecomesTapped {
            object,
            activator: Some(_),
            payment: None,
            untapped: false,
            produced: _,
        } => {
            compared = Pred(
                object
                    .0
                    .iter()
                    .filter(|atom| !atom.shares_linked_name())
                    .cloned()
                    .collect(),
            );
            if object.0.len() > compared.0.len() + 1 {
                return Err(KirError::Unaudited("multiple linked comparisons".into()));
            }
            Some(&compared)
        }
        _ => pattern.object(),
    };
    if let Some(object) = object {
        // CR 903.3: these event appearances prove the physical permanent
        // or cast card whose designation is read. Composite objects are not
        // admitted.
        let commander = matches!(
            pattern,
            EventPattern::Enters { .. }
                | EventPattern::Attacks { .. }
                | EventPattern::ManaSpent { .. }
        );
        check_event_object(
            object,
            attachment,
            ObjectReads {
                permanent: matches!(
                    pattern,
                    EventPattern::Enters { .. }
                        | EventPattern::Dies { .. }
                        | EventPattern::LeavesBattlefield { .. }
                        | EventPattern::Sacrifices { .. }
                        | EventPattern::BecomesTapped { .. }
                        | EventPattern::Attacks { .. }
                        | EventPattern::Blocks { .. }
                ),
                commander,
                linked_type,
                graveyard_owner: matches!(
                    pattern,
                    EventPattern::Dies { .. }
                        | EventPattern::Moves {
                            to: Some(HistoryZone::Graveyard),
                            ..
                        }
                ),
                token_owner: matches!(pattern, EventPattern::Enters { created: true, .. }),
                taken,
            },
        )?;
        check_zones::check_cast_identity(pattern, object)?;
        // CR 110.5d: a spell has no tapped status. CR 508.1f taps an
        // attacker after the facts an attack event is matched on, so a
        // status read there would not be the declared attacker's.
        if matches!(
            pattern,
            EventPattern::Cast { .. }
                | EventPattern::Copy { .. }
                | EventPattern::ManaSpent { .. }
                | EventPattern::Activates { .. }
                | EventPattern::Attacks { .. }
                | EventPattern::AttackDeclaration { .. }
                | EventPattern::AttacksAlone { .. }
                | EventPattern::AttacksWithGreaterPower { .. }
                | EventPattern::Blocks { .. }
                | EventPattern::BecomesBlocked { .. }
                | EventPattern::BlockingPair { .. }
        ) && any_atom(object, &|a| {
            matches!(a, Atom::Tapped | Atom::Untapped)
                || (matches!(a, Atom::Designated { .. })
                    && !matches!(
                        pattern,
                        EventPattern::Attacks { .. } | EventPattern::BlockingPair { .. }
                    ))
        }) {
            return Err(KirError::Unaudited("event status atom".into()));
        }
        check_zones::check_card_atoms(pattern, object)?;
        check_actions::check_tap_and_status(pattern, object, attachment)?;
    }
    Ok(())
}

/// True when some atom, at any depth of alternatives, satisfies `test`.
pub(in crate::kir) fn any_atom(pred: &Pred, test: &impl Fn(&Atom) -> bool) -> bool {
    pred.0.iter().any(|atom| {
        test(atom)
            || matches!(atom, Atom::AnyOf { alternatives }
                if alternatives.iter().any(|p| any_atom(p, test)))
    })
}

pub(super) fn links_chosen_type(pred: &Pred) -> bool {
    pred.0.iter().any(|atom| match atom {
        Atom::SourceChosenCreatureType {} => true,
        Atom::AnyOf { alternatives } => alternatives.iter().any(links_chosen_type),
        _ => false,
    })
}

pub(super) fn mentions(pred: &Pred, object: Ref) -> bool {
    any_atom(
        pred,
        &|atom| matches!(atom, Atom::Is { object: o } | Atom::IsNot { object: o } if *o == object),
    )
}
