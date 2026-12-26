//! Which descriptions of an event an ability may print: every field against
//! its act's row ([`EventAct::row`]), and how alternatives agree.
use crate::KeywordAbility;
use crate::kir::{
    Asker, Atom, Compared, ControllerRole, FoundOn, HistoryQuery, KirError, Knows, Links, Past,
    Place, SharedCharacteristic, StepRole, TargetKind, ValueKind, described,
    described::candidate_history, excludes_source,
};

use super::super::acts::{Asks, Carries};
use super::*;

/// The player expressions an event pattern may name: "you", each opponent
/// or each player (CR 109.5, 102.3).
fn event_players(player: &PlayerExpr) -> bool {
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
struct ObjectReads<'a> {
    asks: Asks,
    /// CR 903.3: the commander designation of the physical permanent.
    commander: bool,
    /// CR 607.2d: what the source's choosing abilities answer with.
    links: Links,
    /// CR 603.7c: the entries of one object each a created trigger took.
    taken: &'a [u32],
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
            (SharedCharacteristic::CreatureType, set) if self.asks.has(Asks::SPENT_ON) => {
                type_comparison_set(set)
            }
            (
                SharedCharacteristic::Name,
                SetExpr::Past {
                    of: Past::Linked { .. },
                    filter,
                    ..
                },
            ) => self.asks.has(Asks::PRODUCER) && filter.is_empty(),
            _ => false,
        }
    }
    fn answer(&self, what: ValueKind, of: &Ref) -> bool {
        self.links.answers(of, what)
    }
    fn history(&self, query: &HistoryQuery) -> Result<(), KirError> {
        // CR 702.33d: "a kicked spell", of whatever card.
        if self.asks.has(Asks::CAST)
            && let Some(paid @ crate::PaidOptions::Keyword(_)) = query.paid_options()
            && *query == HistoryQuery::paid_cost(paid.clone())
        {
            return Ok(());
        }
        if !(self.asks.has(Asks::PERMANENT) || self.asks.has(Asks::FIGHTING)) {
            return Err(KirError::Unaudited("event object's history".into()));
        }
        candidate_history(query)
    }
    fn targets(&self, things: &[TargetKind]) -> Result<(), KirError> {
        if !self.asks.has(Asks::CAST) {
            return Err(KirError::Unaudited("event object's targets".into()));
        }
        things.iter().try_for_each(cast_target)
    }
    fn closed(&self, atom: &Atom, part: bool) -> bool {
        let shown = match atom {
            Atom::Token | Atom::OwnedBy { .. } => self.asks.has(Asks::MOVED),
            Atom::ManaValue { .. } => !self.asks.has(Asks::HIDDEN),
            Atom::IsNot {
                object: Ref::Source,
            } => true,
            atom => atom.is_characteristic() && !self.asks.has(Asks::HIDDEN),
        };
        if self.asks.has(Asks::PRINTED) && !shown {
            return true;
        }
        match atom {
            // CR 110.5d, 508.1f: a spell has no status, and an attacker is
            // tapped after the facts its attack is matched on.
            Atom::Tapped | Atom::Untapped if self.asks.has(Asks::NO_TAP) => true,
            Atom::Marked { .. } if self.asks.has(Asks::NO_MARK) => true,
            Atom::OwnedBy { player } => {
                let you = *player == PlayerExpr::you(Context::Triggered);
                !((self.asks.has(Asks::OWNER) || self.asks.has(Asks::CAST))
                    && (you || *player == PlayerExpr::opponents(Context::Triggered))
                    || self.asks.has(Asks::CREATOR) && you)
            }
            Atom::CommanderOf { player } => {
                !(self.commander && (*player == PlayerExpr::EachPlayer || player.is_you()))
            }
            // Read once, beside the other terms.
            Atom::SharesValue { .. } => part,
            Atom::Subtype { subtype } => !crate::cast_subtype::subtype_spelling(subtype),
            Atom::FaceUp | Atom::FaceDown | Atom::BackFaceUp => !self.asks.has(Asks::PERMANENT),
            // The frozen facts don't keep every ability it had.
            Atom::Has { .. } => true,
            Atom::Equipped | Atom::Enchanted | Atom::Modified => {
                !(self.asks.has(Asks::PERMANENT) || self.asks.has(Asks::FIGHTING))
            }
            // Restore asks again, when more may have happened to it.
            Atom::History { cmp, .. } => {
                !self.asks.has(Asks::CAST) && (part || *cmp != crate::kir::Cmp::AtLeast)
            }
            // The frozen facts name its host and say nothing of it.
            Atom::Attached { .. } => true,
            // The frozen facts don't say whom it blocked.
            Atom::Blocking { attacker: Some(_) } | Atom::Blocked { by: Some(_) } => true,
            Atom::Attacking { .. }
            | Atom::Unblocked
            | Atom::Blocking { .. }
            | Atom::Blocked { .. } => !self.asks.has(Asks::FOUGHT),
            atom => atom.reads_base() && !self.asks.has(Asks::PERMANENT),
        }
    }
}

/// What an event may read of the ability it belongs to.
#[derive(Clone, Copy, Default)]
struct EventSource<'a> {
    attachment: bool,
    links: Links,
    taken: &'a [u32],
}

/// Whether the event can tell `is` of its object, within bounds.
fn told(is: &Pred, reads: ObjectReads<'_>) -> Result<(), KirError> {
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
fn check_event_object(
    object: &Pred,
    reads: ObjectReads<'_>,
    attachment: bool,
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
    let free = pattern.all(|one| {
        !matches!(
            one.act,
            EventAct::StaticApplied | EventAct::BecomesTarget | EventAct::TapsForMana
        ) && !(one.act == EventAct::Casts && one.thing().aims_at_source())
            && !one.casts_source()
    });
    if !free {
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
    let leaves: Vec<_> = pattern.alternatives().collect();
    if leaves.len() > 9 {
        return Err(KirError::Unaudited("event alternative depth".into()));
    }
    let alone = leaves.len() == 1;
    for leaf in leaves {
        match leaf {
            EventPattern::Happens(one) => one.check(source, alone)?,
            EventPattern::ManaSpent { spell } => check_mana_spent(spell, source, alone)?,
            EventPattern::AnyOf { .. } => {}
        }
    }
    if !alone {
        check_alternatives(pattern)?;
    }
    if pattern.functioning_zone().is_none() {
        return Err(KirError::Scope(
            "event alternatives differ in functioning zone".into(),
        ));
    }
    Ok(())
}

/// CR 603.2c, 700.1: a group and a sibling must never claim the same actual
/// member. Entry, damage, milling, losing life and tapping have distinct
/// event kinds. Graveyard movement can overlap other zone events, so it only
/// groups with its like.
fn check_alternatives(pattern: &EventPattern) -> Result<(), KirError> {
    let overlap =
        || KirError::Scope("grouped alternatives must share a membership boundary".into());
    if pattern.together().is_some() {
        let asked = |one: &Happening| (one.act, one.much, one.when.clone(), one.rank);
        let first = pattern.happenings().next().map(asked);
        let alike = |one: &Happening| {
            Some(asked(one)) == first
                && matches!(
                    one.act,
                    EventAct::DealsDamage
                        | EventAct::Enters
                        | EventAct::PutIntoGraveyard
                        | EventAct::PutIntoExile
                )
        };
        return if pattern.all(alike) {
            Ok(())
        } else {
            Err(KirError::Scope(
                "event lacks a supported group membership".into(),
            ))
        };
    }
    let (mut entry, mut damage) = (None, None);
    for one in pattern.happenings() {
        let grouped = one.together.is_some();
        let previous = match one.act {
            EventAct::Enters | EventAct::IsCreated => &mut entry,
            EventAct::DealsDamage | EventAct::IsDealtDamage => &mut damage,
            EventAct::Mills | EventAct::LosesLife | EventAct::BecomesTapped if grouped => {
                let like = |other: &&Happening| other.act == one.act;
                if pattern.happenings().filter(like).count() > 1 {
                    return Err(overlap());
                }
                continue;
            }
            _ if grouped => return Err(overlap()),
            // CR 305.1, 603.6a: playing a land or moving a card out of a
            // graveyard can be the very same entry.
            EventAct::Plays | EventAct::LeavesGraveyard => &mut entry,
            _ => continue,
        };
        if previous
            .replace(grouped)
            .is_some_and(|prior| prior || grouped)
        {
            return Err(overlap());
        }
    }
    Ok(())
}

/// CR 106.6: spending a unit names an independent ability slot.
fn check_mana_spent(spell: &Pred, source: EventSource<'_>, alone: bool) -> Result<(), KirError> {
    if !alone {
        return Err(KirError::Scope(
            "event requires its own ability slot".into(),
        ));
    }
    if spell.has(&|atom| players_of(atom).is_some_and(|player| player.answer_link().is_some())) {
        return Err(KirError::Scope(
            "a player the card has nobody choose".into(),
        ));
    }
    check_spell_identity(spell)?;
    let asks = Asks::SPENT_ON.and(Asks::NO_TAP).and(Asks::NO_MARK);
    check_event_object(spell, source.reads(asks, true), source.attachment)
}

fn players_of(atom: &Atom) -> Option<&PlayerExpr> {
    match atom {
        Atom::ControlledBy { player } | Atom::OwnedBy { player } | Atom::CommanderOf { player } => {
            Some(player)
        }
        _ => None,
    }
}

/// CR 601.2i: a spell is never this permanent or its host.
fn check_spell_identity(spell: &Pred) -> Result<(), KirError> {
    if mentions(spell, Ref::Source) || mentions(spell, Ref::AttachedTo) {
        return Err(KirError::Unaudited("cast event identity".into()));
    }
    Ok(())
}

/// CR 603.2, 603.2d: what a static says causes abilities to trigger, or
/// doesn't, matched as a trigger's event is, with "you" the static's
/// controller. A cause never names the static's source or host: the matcher
/// binds those to the triggering permanent.
pub fn check_trigger_cause(cause: &EventPattern) -> Result<(), KirError> {
    check_event(cause, false, Links::default())?;
    let watched = |one: &Happening| {
        matches!(
            one.act,
            EventAct::Enters
                | EventAct::Dies
                | EventAct::Leaves
                | EventAct::LeavesWithoutDying
                | EventAct::DealsDamage
                | EventAct::IsDealtDamage
                | EventAct::Draws
                | EventAct::GainsLife
                | EventAct::Casts
                | EventAct::Copies
        ) || one.act == EventAct::Attacks && one.other.attacked.is_none() && one.detail.is_none()
    };
    let plain =
        |one: &Happening| one.together.is_none() && one.when.is_none() && one.rank.is_none();
    if !cause.all(|one| watched(one) && plain(one)) {
        return Err(KirError::Unaudited("trigger cause event".into()));
    }
    let named = |one: &Happening| {
        one.thing().reads_targets()
            || (one.preds())
                .any(|pred| mentions(pred, Ref::Source) || mentions(pred, Ref::AttachedTo))
    };
    if cause.any(named) {
        return Err(KirError::Scope("trigger cause names the source".into()));
    }
    Ok(())
}

impl<'a> EventSource<'a> {
    fn reads(self, asks: Asks, commander: bool) -> ObjectReads<'a> {
        ObjectReads {
            asks,
            commander,
            links: self.links,
            taken: self.taken,
        }
    }
}

impl Happening {
    /// Refuses what this act doesn't have, by the field that says it.
    fn check(&self, source: EventSource<'_>, alone: bool) -> Result<(), KirError> {
        let row = self.act.row();
        let refuse = |field: &str| Err(KirError::Unaudited(format!("trigger:{}:{field}", row.key)));
        if !row.watched {
            return refuse("not_built");
        }
        let fields = [
            ("who", row.who.admits(self.who.is_some())),
            ("what", row.what.admits(self.what.is_some())),
            ("other", row.other.admits(self.other.thing.is_some())),
            (
                "other_player",
                row.other_player.admits(self.other.player.is_some()),
            ),
            (
                "attacked",
                row.defended && self.act != EventAct::BecomesBlocked
                    || self.other.attacked.is_none(),
            ),
            ("from", self.origin()),
            ("to", row.to.admits(self.to.is_some()) && self.destination()),
            ("by", self.cause()),
            ("much", self.amount()),
            ("when", self.circumstance()),
            ("rank", self.rank.is_none() || self.ranked().is_some()),
            (
                "together",
                self.together.is_none_or(|by| self.groups_by(by)) && self.members(),
            ),
            ("detail", self.extra(row.carries)),
            // CR 603.11, 605.1b, 615.13: it shares no occurrence.
            ("alternative", alone || !self.stands_apart()),
        ];
        if let Some((field, _)) = fields.iter().find(|(_, admitted)| !admitted) {
            return refuse(field);
        }
        self.check_players(source)?;
        self.check_attack()?;
        self.check_objects(source)
    }

    /// CR 603.10a: an event that looks back is read just before it, when
    /// only the turn and its phase are sure to be the same.
    fn circumstance(&self) -> bool {
        let Some(when) = self.when.as_deref() else {
            return true;
        };
        if self.in_turn_of().is_some() {
            return true;
        }
        let phase = matches!(when, Cond::CurrentPhase { .. });
        let bare = Self {
            when: None,
            rank: None,
            ..self.clone()
        };
        (phase || !self.act.looks_back()) && Asker::trigger(&bare.into()).check(when).is_ok()
    }

    fn stands_apart(&self) -> bool {
        matches!(
            self.act,
            EventAct::StaticApplied | EventAct::TapsForMana | EventAct::DamagePrevented
        ) || self.counters().is_some_and(|(_, each)| each)
    }

    /// CR 400.2, 603.6: the zones it can say a card came from.
    fn origin(&self) -> bool {
        let row = self.act.row();
        if !row.from.admits(self.from.or(self.not_from).is_some())
            || self.from.is_some() && self.not_from.is_some()
        {
            return false;
        }
        match self.act {
            EventAct::Enters => (self.from.or(self.not_from)).is_none_or(|zone| {
                !matches!(
                    zone,
                    HistoryZone::Any | HistoryZone::Battlefield | HistoryZone::TheirHand
                ) && !mentions(self.thing(), Ref::AttachedTo)
            }),
            EventAct::LeavesGraveyard => self.from.is_some_and(HistoryZone::is_graveyard),
            EventAct::Activates => self.not_from.is_none(),
            EventAct::PutIntoExile => self.not_from.is_none() && self.thing().asks_nontoken(),
            // CR 113.6k: a card's own ability, from the graveyard it reached.
            EventAct::PutIntoGraveyard if self.puts_source_card() => {
                self.not_from.is_none() && matches!(self.from, None | Some(HistoryZone::Library))
            }
            // Without any origin even a dying token could reach a graveyard
            // (CR 111.7).
            EventAct::PutIntoGraveyard => {
                self.from != Some(HistoryZone::Battlefield)
                    && (self.not_from).is_none_or(|zone| zone == HistoryZone::Battlefield)
                    && (self.from.or(self.not_from).is_some() || self.thing().asks_nontoken())
            }
            _ => self.from != Some(HistoryZone::TheirHand),
        }
    }

    /// CR 603.6c, 700.4: a leave into exile or a hand; a death is its own act.
    fn destination(&self) -> bool {
        self.to.is_none_or(|to| match self.act {
            EventAct::PutIntoGraveyard => to.is_graveyard(),
            _ => matches!(
                to,
                HistoryZone::Exile | HistoryZone::Hand | HistoryZone::OwnHand
            ),
        })
    }

    fn cause(&self) -> bool {
        match (&self.by, self.act) {
            (None, act) => act != EventAct::BecomesTarget,
            (Some(EventCause::Controlled { by }), EventAct::Discards) => event_players(by),
            (Some(EventCause::Targeting { kind, spell }), EventAct::BecomesTarget) => {
                (spell.is_empty() || *kind == TargetingKind::Spell)
                    && self.what.is_some() != self.other.player.is_some()
                    // Its matcher reads no linked answer.
                    && !self.thing().reads_kept_answer()
            }
            // CR 702.110b: the one action whose sacrifice an event names.
            (Some(EventCause::During { act, .. }), EventAct::Sacrifices) => {
                *act == EventAct::Exploits
            }
            _ => false,
        }
    }

    fn amount(&self) -> bool {
        match (self.act, self.much) {
            (EventAct::Expends, Some(Much::Reaches { count })) => count > 0,
            // CR 508.3a, d: at least one attacker.
            (EventAct::DeclaresAttack, Some(Much::Is { cmp, count })) => {
                count > 0 && cmp != Cmp::AtMost
            }
            (EventAct::Expends | EventAct::DeclaresAttack, _) => false,
            // CR 509.3e: the creatures `other` describes.
            (
                EventAct::Blocks | EventAct::BecomesBlocked,
                Some(Much::Is {
                    cmp: Cmp::AtLeast,
                    count,
                }),
            ) => count > 0 && self.other.thing.is_some(),
            (EventAct::Blocks | EventAct::BecomesBlocked, None) => self.other.thing.is_none(),
            (EventAct::CountersPut | EventAct::CountersRemoved, Some(Much::Reaches { count })) => {
                count > 0 && self.who.is_none()
            }
            // CR 120.9.
            (
                EventAct::DealsDamage | EventAct::IsDealtDamage,
                Some(Much::Is {
                    cmp: Cmp::AtLeast,
                    count,
                }),
            ) => count > 0,
            (_, None) => true,
            _ => false,
        }
    }

    /// CR 120.1, 603.2c: a source's whole damage names no recipient.
    fn members(&self) -> bool {
        if self.act != EventAct::DealsDamage {
            return true;
        }
        let (thing, player) = (self.other.thing.is_some(), self.other.player.is_some());
        !(thing && (player || !matches!(self.together, None | Some(EventGroupBy::Event))))
            && (thing || player) == (self.together != Some(EventGroupBy::Source))
    }

    fn extra(&self, carries: Carries) -> bool {
        let Some(detail) = &self.detail else {
            return match carries {
                Carries::Nothing | Carries::Attack | Carries::Tap | Carries::Damage => true,
                Carries::Ability => true,
                Carries::Counter
                | Carries::Mark
                | Carries::Step
                | Carries::Turned
                | Carries::Link => false,
            };
        };
        match (carries, detail) {
            (Carries::Attack, Detail::Attack(attack)) => {
                let declared = self.act == EventAct::DeclaresAttack;
                *attack != AttackDetail::default()
                    && !(declared && (attack.alone || attack.outranked))
                    && (declared
                        || attack.including.is_none() && !attack.per_defender && !attack.unblocked)
            }
            (
                Carries::Tap,
                Detail::Tap {
                    produced,
                    any_ability,
                    paid,
                },
            ) => match self.act {
                EventAct::TapsForMana => paid.is_none() && (produced.is_some() || *any_ability),
                _ => {
                    produced.is_none()
                        && !any_ability
                        && matches!(paid, Some(KeywordAbility::Crew | KeywordAbility::Saddle))
                        && self.other.thing.is_some()
                }
            },
            (Carries::Damage, Detail::Damage { dealer, .. }) => {
                self.act == EventAct::DealsDamage || dealer.is_permanent()
            }
            (Carries::Counter, Detail::Counter { which, each }) => {
                let removed = self.act == EventAct::CountersRemoved;
                which.valid()
                    && !(*each && (removed || self.much.is_some()))
                    && (which.named().is_some() || !removed && self.much.is_none())
            }
            (Carries::Mark, Detail::Mark { name, is }) => {
                self.what.is_none() == name.of_player()
                    && MarkIs::fits(is.as_ref(), *name)
                    && (self.what.is_some() || self.who.is_some())
            }
            (Carries::Ability, Detail::Ability { sort }) => {
                self.act != EventAct::Discards
                    || *sort == AbilitySort::Keyword(KeywordAbility::Cycling)
            }
            (Carries::Step, Detail::Step { .. }) | (Carries::Link, Detail::Link { .. }) => true,
            (Carries::Turned, Detail::Turned { to }) => {
                matches!(to, Turned::Won | Turned::Lost) == (self.act == EventAct::FlipsCoin)
            }
            _ => false,
        }
    }

    fn check_players(&self, source: EventSource<'_>) -> Result<(), KirError> {
        // CR 601.2c, 603.2e: what a spell targets is matched as it is
        // announced, by readers that know no answers.
        let answerless = self.act == EventAct::BecomesTarget;
        let named = |test: &dyn Fn(&PlayerExpr) -> bool| {
            self.players().any(test)
                || (self.preds()).any(|pred| pred.has(&|atom| players_of(atom).is_some_and(test)))
        };
        if named(&|player| {
            player.answer_link().is_some() && (answerless || !source.links.names(player))
        }) {
            return Err(KirError::Scope(
                "a player the card has nobody choose".into(),
            ));
        }
        let enchanted = PlayerExpr::Is {
            who: Ref::AttachedPlayer,
        };
        if (!source.attachment || answerless) && named(&|player| *player == enchanted) {
            return Err(KirError::Scope(
                "enchanted player without an event host".into(),
            ));
        }
        // Only a step's active player is compared with the host's controller.
        let host = |player: &PlayerExpr| {
            source.attachment
                && self.act == EventAct::StepBegins
                && *player
                    == PlayerExpr::ControllerOf {
                        object: Ref::AttachedTo,
                    }
        };
        let players = self.who.iter().chain(&self.other.player);
        for player in players.filter(|player| !event_players(player)) {
            if !host(player) {
                return Err(KirError::Unaudited(format!("event player {player:?}")));
            }
        }
        Ok(())
    }

    fn check_attack(&self) -> Result<(), KirError> {
        let refuse = |what: &str| Err(KirError::Unaudited(what.into()));
        let attack = self.attack();
        if let Some(defender) = &self.other.attacked {
            if *defender == AttackDefenderTest::default() {
                return refuse("empty attack defender test");
            }
            let marked =
                |who: &PlayerExpr| (who.marked()).is_some_and(crate::marks::MarkName::of_player);
            if matches!(&defender.player, Some(AttackPlayerTest::Player { who }) if !event_players(who) && !marked(who))
                || (defender.planeswalker_controller.as_ref())
                    .is_some_and(|who| !event_players(who))
            {
                return refuse("attack defender selector");
            }
            // CR 702.105a: who has the most life is read as attackers are
            // declared.
            if (attack.unblocked || self.act == EventAct::AttacksUnblocked)
                && defender.player == Some(AttackPlayerTest::MostLife)
            {
                return refuse("unblocked attack defender");
            }
            // CR 506.6: only a player is attacked alone.
            if attack.alone && defender.planeswalker_controller.is_some() {
                return refuse("attacks a permanent alone");
            }
        }
        // CR 509.1, 802.4: each attacked player declares blockers apart.
        if attack.unblocked && !attack.per_defender {
            return refuse("unblocked attack declaration");
        }
        // CR 508.3a, 603.2c: the source must attack in this declaration
        // and cannot itself satisfy any part of the count of other attackers.
        if let Some(required) = &attack.including
            && (*required != Pred::source()
                || attack.per_defender
                || self.other.attacked.is_some()
                || !excludes_source(self.thing()))
        {
            return refuse("attack declaration inclusion");
        }
        if attack.per_defender && self.other.attacked.is_none() {
            return refuse("per-defender declaration without a defender test");
        }
        Ok(())
    }

    /// What its filters ask, each against what the event keeps of its thing.
    fn check_objects(&self, source: EventSource<'_>) -> Result<(), KirError> {
        let row = self.act.row();
        let attachment = source.attachment;
        if let Some(what) = &self.what {
            // CR 903.3: these event appearances prove the physical permanent
            // or cast card whose designation is read.
            let commander = row.asks.has(Asks::COMMANDER);
            let mut asks = row.asks;
            // Only "when you discard this card" and a source's own move are
            // of the source itself (CR 702.29c).
            if self.act == EventAct::Discards && *what == Pred::source() || self.puts_source_card()
            {
                asks = asks.without(Asks::PRINTED);
            }
            // CR 400.3: any graveyard names no owner, and neither does the
            // graveyard of one player.
            if self.act == EventAct::PutIntoGraveyard && self.to == Some(HistoryZone::Graveyard) {
                asks = asks.and(Asks::OWNER);
            }
            check_event_object(what, source.reads(asks, commander), attachment)?;
            if self.act.of_spell() && !self.casts_source() {
                check_spell_identity(what)?;
            }
            // The game observes a mutation only on its source.
            if self.act == EventAct::Mutates && *what != Pred::source() {
                return Err(KirError::Unaudited("source status transition".into()));
            }
        }
        if let Some(other) = &self.other.thing {
            match self.act {
                EventAct::DealsDamage => {
                    let reads = ObjectReads {
                        links: Links::default(),
                        ..source.reads(Asks::FOUGHT, attachment)
                    };
                    told(other, reads)?;
                }
                EventAct::Blocks
                | EventAct::BlocksCreature
                | EventAct::BecomesBlocked
                | EventAct::BecomesBlockedByCreature => check_counterpart(other)?,
                EventAct::Attached | EventAct::Unattached => {
                    check_event_object(other, ObjectReads::default(), false)?;
                }
                EventAct::Activates => {
                    check_event_object(other, source.reads(Asks::NO_TAP, false), attachment)?;
                }
                EventAct::DamagePrevented => {
                    return Err(KirError::Unaudited("prevented damage event".into()));
                }
                _ => check_event_object(other, ObjectReads::default(), attachment)?,
            }
        }
        // CR 615.13: a trigger reads one effect's prevention of the damage to
        // its players.
        if self.act == EventAct::DamagePrevented
            && (self.what.is_some() || self.other.player.is_none())
        {
            return Err(KirError::Unaudited("prevented damage event".into()));
        }
        match &self.by {
            Some(EventCause::Targeting { spell, .. }) if !spell.is_empty() => {
                check_event_object(spell, ObjectReads::default(), false)
            }
            Some(EventCause::During { by, .. }) => {
                check_event_object(by, source.reads(Asks::PERMANENT, false), attachment)
            }
            _ => Ok(()),
        }
    }
}

/// CR 509.3f: the creature on the other side of a block is read as it was
/// declared; it is never the source or its host, and has no status here.
fn check_counterpart(other: &Pred) -> Result<(), KirError> {
    told(other, ObjectReads::default())?;
    if mentions(other, Ref::Source)
        || mentions(other, Ref::AttachedTo)
        || other.has(&|a| matches!(a, Atom::Marked { .. } | Atom::Tapped | Atom::Untapped))
    {
        return Err(KirError::Unaudited("blocking pair creature".into()));
    }
    Ok(())
}

fn mentions(pred: &Pred, object: Ref) -> bool {
    pred.has(
        &|atom| matches!(atom, Atom::Is { object: o } | Atom::IsNot { object: o } if *o == object),
    )
}
