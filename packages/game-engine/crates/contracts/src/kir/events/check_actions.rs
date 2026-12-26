//! Admission checks for counter, targeting, tap, status, mana-spent, and keyword-action events.
use crate::KeywordAbility;
use crate::kir::{KirError, Pred};

use super::check::{ObjectReads, check_event_object, event_players};
use super::{ActionSubject, EventGroupBy, EventPattern, KeywordAction, MarkIs, TargetingKind};

pub(super) fn check_shape(
    pattern: &EventPattern,
    depth: usize,
    group: Option<EventGroupBy>,
) -> Result<(), KirError> {
    match pattern {
        // CR 607.2d: the becomes-target matcher reads no linked answer, so
        // a chosen value there would match nothing.
        EventPattern::BecomesTarget { object, .. } if object.reads_kept_answer() => {
            return Err(KirError::Unaudited(
                "linked choice in a becomes-target pattern".into(),
            ));
        }
        EventPattern::BecomesTarget {
            player,
            object,
            kind,
            spell,
            ..
        } if player.is_some() && !object.is_empty()
            || player.as_ref().is_some_and(|who| !event_players(who))
            || !spell.is_empty() && *kind != TargetingKind::Spell =>
        {
            return Err(KirError::Scope("what becomes a target".into()));
        }
        EventPattern::BecomesTarget { spell, .. } if !spell.is_empty() => {
            check_event_object(spell, false, ObjectReads::default())?;
        }
        EventPattern::Expends { amount: 0, .. } => {
            return Err(KirError::Scope("an amount of 0 expended".into()));
        }
        EventPattern::CountersChanged {
            counter,
            removed,
            by,
            occurs,
            ..
        } => {
            use crate::kir::{CounterOccurrence as Occurs, CounterPick as Pick};
            let read = match (counter, occurs) {
                (Pick::Named(_), Occurs::Reaching(count)) => *count > 0 && by.is_none(),
                (Pick::Named(_) | Pick::Any, Occurs::Each) => !removed && depth == 0,
                (Pick::Named(_), Occurs::Together) => !removed || by.is_none(),
                (Pick::Any, Occurs::Together) => !removed,
                _ => false,
            };
            if !read || !counter.valid() {
                return Err(KirError::Unaudited("watched counters".into()));
            }
        }
        // Spending a unit names an independent ability slot (CR 106.6).
        event if event.taps_for_mana() && depth > 0 => {
            return Err(KirError::Scope(
                "tap for mana requires its own event".into(),
            ));
        }
        EventPattern::ManaSpent { .. } | EventPattern::LinkedStaticApplied { .. }
            if depth > 0 || group.is_some() =>
        {
            return Err(KirError::Scope(
                "event requires its own ability slot".into(),
            ));
        }
        _ => {}
    }
    if let EventPattern::MarkGained {
        subject, name, is, ..
    } = pattern
        && (matches!(subject, ActionSubject::Player(_)) != name.of_player()
            || !MarkIs::fits(is.as_ref(), *name))
    {
        return Err(KirError::Scope("a mark its holder can't gain".into()));
    }
    if let EventPattern::KeywordAction { subject, action } = pattern
        && (matches!(subject, ActionSubject::Object(_)) != action.has_participant()
            || matches!(
                action,
                KeywordAction::ManifestDread | KeywordAction::Exploit
            ))
    {
        return Err(KirError::Scope("keyword action subject".into()));
    }
    Ok(())
}

pub(super) fn check_tap_and_status(
    pattern: &EventPattern,
    object: &Pred,
    attachment: bool,
) -> Result<(), KirError> {
    if let EventPattern::BecomesTapped {
        payment: Some(payment),
        activator,
        untapped,
        ..
    } = pattern
    {
        if *untapped
            || activator.is_some()
            || !matches!(
                payment.keyword,
                KeywordAbility::Crew | KeywordAbility::Saddle
            )
        {
            return Err(KirError::Unaudited("tap payment".into()));
        }
        check_event_object(&payment.source, attachment, ObjectReads::default())?;
    }
    // CR 106.12a: only a tap pays a mana ability's cost.
    if matches!(
        pattern,
        EventPattern::BecomesTapped {
            activator: Some(_),
            untapped: true,
            ..
        }
    ) {
        return Err(KirError::Unaudited("untapped mana producer".into()));
    }
    if matches!(
        pattern,
        EventPattern::BecomesTapped {
            activator: None,
            produced: Some(_),
            ..
        }
    ) {
        return Err(KirError::Scope("mana type of a tap for no mana".into()));
    }
    if let EventPattern::BecomesStatus { status, .. } = pattern
        && !status.watched_by_others()
        && *object != Pred::source()
    {
        return Err(KirError::Unaudited("source status transition".into()));
    }
    Ok(())
}
