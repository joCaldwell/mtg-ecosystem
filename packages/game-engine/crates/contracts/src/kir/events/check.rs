//! Event pattern admission (`check_event`, `check_trigger_cause`),
//! shared atom/predicate checks, and branch orchestration.
use crate::kir::{
    Atom, Compared, Context, ControllerRole, FoundOn, HistoryQuery, KirError, Knows, Links, Past,
    Place, PlayerExpr, Pred, Ref, SharedCharacteristic, StepRole, TargetKind, ValueKind, ZoneExpr,
    described, described::candidate_history,
};

use super::check_actions;
use super::check_combat;
use super::check_damage;
use super::check_zones;
use super::{EventGroupBy, EventPattern, HistoryZone, KeywordAction, SetExpr};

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
        // CR 607.2d: [`check_event_players`] proves the card asks for one.
        || player.answer_link().is_some()
}

/// CR 115.9b, 601.2c: a player, or a permanent as the spell becomes cast.
fn cast_target(kind: &TargetKind) -> Result<(), KirError> {
    let named = match &kind.place {
        Place::Players { who } => kind.is.is_empty() && event_players(who),
        Place::Battlefield if kind.is == Pred::source() => true,
        Place::Battlefield => {
            told(&kind.is, ObjectReads::default())?;
            !mentions(&kind.is, Ref::Source) && !mentions(&kind.is, Ref::AttachedTo)
        }
        Place::Cards { .. } | Place::Stack { .. } => false,
    };
    if named {
        Ok(())
    } else {
        Err(KirError::Unaudited("cast target".into()))
    }
}

fn type_comparison_set(set: &SetExpr) -> bool {
    let SetExpr::Matching { zone, filter } = set else {
        return false;
    };
    match zone {
        ZoneExpr::Battlefield | ZoneExpr::Graveyards => {
            told(filter, ObjectReads::default()).is_ok()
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
    /// CR 509.1h, 510.2: the event is of a creature in combat, or of damage.
    pub(super) fighting: bool,
    /// CR 506.4, 603.10a: the event froze its part in a combat already
    /// declared.
    pub(super) fought: bool,
    /// CR 701.9a, 109.1: a card in a public zone, with its printed
    /// characteristics and mana value alone; "another" names the source.
    pub(super) printed: bool,
    /// CR 111.1, 404.1: of one that moved, also whose it is and whether it
    /// was a token.
    pub(super) moved: bool,
    /// CR 903.3: the commander designation of the physical permanent.
    pub(super) commander: bool,
    /// CR 607.2d: what the source's choosing abilities answer with.
    pub(super) links: Links,
    /// CR 400.3: a graveyard destination identifies the card's owner.
    pub(super) graveyard_owner: bool,
    /// CR 111.2: a created token's owner is the player who created it.
    pub(super) token_owner: bool,
    /// CR 108.3, 601.2c: who owns a cast spell and what it targets.
    pub(super) cast: bool,
    /// CR 106.6: the types of a set, captured as the mana was spent.
    pub(super) spent_on: bool,
    /// CR 106.12a, 607.2a: the names of the cards linked to the observer,
    /// compared with the mana's frozen producer.
    pub(super) produced: bool,
    /// CR 603.7c: the entries of one object each a created trigger took.
    pub(super) taken: &'a [u32],
}

/// CR 603.2, 603.10a: the event froze the object's own facts, so each exists
/// wherever it was; what stood around it is not kept.
impl Knows for ObjectReads<'_> {
    fn here(&self) -> FoundOn {
        FoundOn::NOWHERE
    }
    fn player(&self, player: &PlayerExpr) -> bool {
        event_players(player)
    }
    fn object(&self, object: &Ref, names: Compared) -> bool {
        match object {
            Ref::Source | Ref::AttachedTo => names != Compared::Related,
            // CR 603.7c: by identity, whatever the object is by then.
            Ref::Past {
                of: Past::Step { id },
                role: StepRole::Objects,
                side: None,
            } => names == Compared::Same && self.taken.contains(id),
            _ => false,
        }
    }
    fn shares(&self, what: SharedCharacteristic, set: &SetExpr) -> bool {
        match (what, set) {
            (SharedCharacteristic::CreatureType, set) if self.spent_on => type_comparison_set(set),
            (
                SharedCharacteristic::Name,
                SetExpr::Past {
                    of: Past::Linked { .. },
                    filter,
                    ..
                },
            ) => self.produced && filter.is_empty(),
            _ => false,
        }
    }
    fn answer(&self, what: ValueKind, of: &Ref) -> bool {
        self.links.answers(of, what)
    }
    fn history(&self, query: &HistoryQuery) -> Result<(), KirError> {
        // CR 702.33d: "a kicked spell", of whatever card.
        if self.cast
            && let Some(paid @ crate::PaidOptions::Keyword(_)) = query.paid_options()
            && *query == HistoryQuery::paid_cost(paid.clone())
        {
            return Ok(());
        }
        if !(self.permanent || self.fighting) {
            return Err(KirError::Unaudited("event object's history".into()));
        }
        candidate_history(query)
    }
    fn targets(&self, things: &[TargetKind]) -> Result<(), KirError> {
        if !self.cast {
            return Err(KirError::Unaudited("event object's targets".into()));
        }
        things.iter().try_for_each(cast_target)
    }
    fn closed(&self, atom: &Atom, part: bool) -> bool {
        let shown = match atom {
            Atom::Token | Atom::OwnedBy { .. } => self.moved,
            Atom::ManaValue { .. }
            | Atom::IsNot {
                object: Ref::Source,
            } => true,
            atom => atom.is_characteristic(),
        };
        if self.printed && !shown {
            return true;
        }
        match atom {
            Atom::OwnedBy { player } => {
                let you = *player == PlayerExpr::you(Context::Triggered);
                !((self.graveyard_owner || self.cast)
                    && (you || *player == PlayerExpr::opponents(Context::Triggered))
                    || self.token_owner && you)
            }
            Atom::CommanderOf { player } => {
                !(self.commander && (*player == PlayerExpr::EachPlayer || player.is_you()))
            }
            // Read once, beside the other terms.
            Atom::SharesValue { .. } => part,
            Atom::Subtype { subtype } => !crate::cast_subtype::subtype_spelling(subtype),
            Atom::FaceUp | Atom::FaceDown | Atom::BackFaceUp => !self.permanent,
            // The frozen facts don't keep every ability it had.
            Atom::Has { .. } => true,
            Atom::Equipped | Atom::Enchanted | Atom::Modified => !(self.permanent || self.fighting),
            // Restore asks again, when more may have happened to it.
            Atom::History { cmp, .. } => !self.cast && (part || *cmp != crate::kir::Cmp::AtLeast),
            // The frozen facts name its host and say nothing of it.
            Atom::Attached { .. } => true,
            // The frozen facts don't say whom it blocked.
            Atom::Blocking { attacker: Some(_) } | Atom::Blocked { by: Some(_) } => true,
            Atom::Attacking { .. }
            | Atom::Unblocked
            | Atom::Blocking { .. }
            | Atom::Blocked { .. } => !self.fought,
            atom => atom.reads_base() && !self.permanent,
        }
    }
}

/// What an event may read of the ability it belongs to.
#[derive(Clone, Copy, Default)]
pub(super) struct EventSource<'a> {
    pub(super) attachment: bool,
    pub(super) links: Links,
    pub(super) taken: &'a [u32],
}

/// Whether the event can tell `is` of its object, within bounds.
pub(super) fn told(is: &Pred, reads: ObjectReads<'_>) -> Result<(), KirError> {
    fn bounded(is: &Pred, depth: usize) -> bool {
        is.0.len() <= 16
            && is.0.iter().all(|atom| match atom {
                Atom::AnyOf { alternatives } => {
                    depth < 8 && alternatives.iter().all(|is| bounded(is, depth + 1))
                }
                Atom::Not { is } => depth < 8 && bounded(is, depth + 1),
                _ => true,
            })
    }
    if !bounded(is, 0) {
        return Err(KirError::Unaudited("event object predicate bound".into()));
    }
    described(&reads, is)
}

/// Whether `is` says of the source's host that the object isn't it.
fn excludes_host(is: &Pred, denied: bool) -> bool {
    let host = |object: &Ref| *object == Ref::AttachedTo;
    is.0.iter().any(|atom| match atom {
        Atom::Is { object } => denied && host(object),
        Atom::IsNot { object } => !denied && host(object),
        Atom::AnyOf { .. } | Atom::Not { .. } => {
            let denied = denied != matches!(atom, Atom::Not { .. });
            atom.parts().iter().any(|is| excludes_host(is, denied))
        }
        _ => false,
    })
}

/// Apply the same host evidence rules to the event object and the
/// ability source whose cost caused the tap (CR 301.5, 303.4, 702.122b).
pub(super) fn check_event_object(
    object: &Pred,
    attachment: bool,
    reads: ObjectReads<'_>,
) -> Result<(), KirError> {
    told(object, reads)?;
    if !attachment && mentions(object, Ref::AttachedTo) {
        return Err(KirError::Scope(
            "attached-to event object without a host".into(),
        ));
    }
    // A snapshot records no historical host, so recovery can prove
    // that an object was the host but never that it was not.
    if excludes_host(object, false) {
        return Err(KirError::Unaudited("event object excludes the host".into()));
    }
    Ok(())
}

/// CR 603.2: admit an event pattern. Its object predicate uses only the
/// facts [`ObjectReads`] has and its players are event player
/// expressions. `attachment` states whether the source is an Aura or
/// Equipment, the only sources with a host (CR 301.5, 303.4);
/// `links` what its choosing abilities answer with (CR 607.2d).
pub fn check_event(pattern: &EventPattern, attachment: bool, links: Links) -> Result<(), KirError> {
    let source = EventSource {
        attachment,
        links,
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
        ) || matches!(event, EventPattern::Cast { spell, .. } if spell.aims_at_source())
            || event.taps_for_mana()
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

/// CR 603.2, 603.2d: what a static says causes abilities to trigger, or
/// doesn't, matched as a trigger's event is, with "you" the static's
/// controller. A cause never names the static's source or host: the matcher
/// binds those to the triggering permanent.
pub fn check_trigger_cause(cause: &EventPattern) -> Result<(), KirError> {
    check_event(cause, false, Links::default())?;
    let identity = |pred: &Pred| mentions(pred, Ref::Source) || mentions(pred, Ref::AttachedTo);
    for event in cause.alternatives() {
        let reads_identity = match event {
            EventPattern::Enters { object, .. }
            | EventPattern::Dies { object }
            | EventPattern::LeavesBattlefield { object, .. }
            | EventPattern::Attacks {
                attacker: object,
                defender: None,
            } => identity(object),
            EventPattern::DealsDamage {
                source,
                permanent_recipient,
                ..
            } => identity(source) || permanent_recipient.as_ref().is_some_and(identity),
            EventPattern::IsDealtDamage { object, .. } => identity(object),
            EventPattern::Draws { .. } | EventPattern::GainsLife { .. } => false,
            EventPattern::Cast { spell, .. } => spell.reads_targets() || identity(spell),
            EventPattern::Copy { spell, .. } => identity(spell),
            _ => return Err(KirError::Unaudited("trigger cause event".into())),
        };
        if reads_identity {
            return Err(KirError::Scope("trigger cause names the source".into()));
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
            return if pattern.groups_by(*by) {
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
        | EventPattern::Discards { .. }
        | EventPattern::LeavesBattlefield { .. } => check_zones::check_shape(pattern)?,
        EventPattern::DealsDamage { .. }
        | EventPattern::DamagePrevented { .. }
        | EventPattern::Spared { .. } => check_damage::check_shape(pattern, depth, group)?,
        EventPattern::AttachmentChanges { host, .. } => {
            check_event_object(host, false, ObjectReads::default())?;
        }
        EventPattern::BecomesTarget { .. }
        | EventPattern::CountersChanged { .. }
        | EventPattern::BecomesTapped { .. }
        | EventPattern::ManaSpent { .. }
        | EventPattern::LinkedStaticApplied { .. }
        | EventPattern::MarkGained { .. }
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
        | EventPattern::LosesLife { .. }
        | EventPattern::Expends { .. }
        | EventPattern::Sacrifices { .. }
        | EventPattern::Mills { .. }
        | EventPattern::CoinFlip { .. }
        | EventPattern::Blocks { .. }
        | EventPattern::BecomesBlocked { .. }
        | EventPattern::BlockingPair { .. }
        | EventPattern::IsDealtDamage { .. }
        | EventPattern::StepBegins { .. }
        | EventPattern::DayNightChanged { .. } => {}
    }
    check_event_players(pattern, source.attachment, source.links)?;
    check_combat::check_event(pattern)?;
    check_damage::check_permanent_recipient(pattern, source)?;
    check_primary_object(pattern, source)
}

fn check_event_players(
    pattern: &EventPattern,
    attachment: bool,
    links: Links,
) -> Result<(), KirError> {
    // CR 601.2c, 603.2e: what a spell targets is matched as it is announced,
    // by readers that know no answers.
    let answerless = matches!(
        pattern,
        EventPattern::BecomesTarget { .. } | EventPattern::ManaSpent { .. }
    );
    if pattern.players_any(&|player| {
        player.answer_link().is_some() && (answerless || !links.names(player))
    }) {
        return Err(KirError::Scope(
            "a player the card has nobody choose".into(),
        ));
    }
    if (!attachment || answerless) && pattern.names_enchanted_player() {
        return Err(KirError::Scope(
            "enchanted player without an event host".into(),
        ));
    }
    // Only a step's active player is compared with the host's controller.
    let host_step = attachment
        && matches!(pattern, EventPattern::StepBegins { .. })
        && pattern.names_host_controller();
    if let Some(player) = (pattern.facts().player).filter(|p| !host_step && !event_players(p)) {
        return Err(KirError::Unaudited(format!("event player {player:?}")));
    }
    Ok(())
}

fn check_primary_object(
    pattern: &EventPattern,
    EventSource {
        attachment,
        links,
        taken,
    }: EventSource<'_>,
) -> Result<(), KirError> {
    if let Some(object) = pattern.object() {
        // CR 903.3: these event appearances prove the physical permanent
        // or cast card whose designation is read. Composite objects are not
        // admitted.
        let commander = matches!(
            pattern,
            EventPattern::Enters { .. }
                | EventPattern::Attacks { .. }
                | EventPattern::AttacksAlone { .. }
                | EventPattern::AttackDeclaration { .. }
                | EventPattern::ManaSpent { .. }
                | EventPattern::Cast { .. }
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
                        | EventPattern::AttacksAlone { .. }
                        | EventPattern::AttackDeclaration { .. }
                        | EventPattern::Blocks { .. }
                ),
                fighting: matches!(
                    pattern,
                    EventPattern::BecomesBlocked { .. }
                        | EventPattern::DealsDamage { .. }
                        | EventPattern::IsDealtDamage { .. }
                ),
                fought: matches!(
                    pattern,
                    EventPattern::Dies { .. }
                        | EventPattern::LeavesBattlefield { .. }
                        | EventPattern::Sacrifices { .. }
                        | EventPattern::BecomesTapped { .. }
                        | EventPattern::BecomesBlocked { .. }
                        | EventPattern::DealsDamage { .. }
                        | EventPattern::IsDealtDamage { .. }
                ),
                // Only "when you discard this card" and a source's own move
                // are of the source itself (CR 702.29c).
                printed: match pattern {
                    EventPattern::Discards { .. } => *object != Pred::source(),
                    EventPattern::Moves { .. } | EventPattern::Mills { .. } => {
                        !pattern.puts_source_card()
                    }
                    _ => false,
                },
                moved: matches!(pattern, EventPattern::Moves { .. }),
                commander,
                links,
                graveyard_owner: matches!(
                    pattern,
                    EventPattern::Dies { .. }
                        | EventPattern::Moves {
                            to: Some(HistoryZone::Graveyard | HistoryZone::Exile),
                            ..
                        }
                ),
                token_owner: matches!(pattern, EventPattern::Enters { created: true, .. }),
                cast: matches!(pattern, EventPattern::Cast { .. }),
                spent_on: matches!(pattern, EventPattern::ManaSpent { .. }),
                produced: matches!(
                    pattern,
                    EventPattern::BecomesTapped {
                        activator: Some(_),
                        payment: None,
                        untapped: false,
                        ..
                    }
                ),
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
        ) && object.has(&|a| {
            matches!(a, Atom::Tapped | Atom::Untapped)
                || (matches!(a, Atom::Marked { .. })
                    && !matches!(
                        pattern,
                        EventPattern::Attacks { .. }
                            | EventPattern::AttacksAlone { .. }
                            | EventPattern::AttackDeclaration { .. }
                            | EventPattern::BlockingPair { .. }
                    ))
        }) {
            return Err(KirError::Unaudited("event status atom".into()));
        }
        check_actions::check_tap_and_status(pattern, object, attachment)?;
    }
    // CR 702.110b: the one action whose sacrifice an event names.
    if let EventPattern::Sacrifices {
        during: Some(during),
        ..
    } = pattern
    {
        if during.action != KeywordAction::Exploit {
            return Err(KirError::Unaudited("a sacrifice during an action".into()));
        }
        let reads = ObjectReads {
            permanent: true,
            links,
            taken,
            ..ObjectReads::default()
        };
        check_event_object(&during.by, attachment, reads)?;
    }
    Ok(())
}

pub(super) fn mentions(pred: &Pred, object: Ref) -> bool {
    pred.has(
        &|atom| matches!(atom, Atom::Is { object: o } | Atom::IsNot { object: o } if *o == object),
    )
}
