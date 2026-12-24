//! Admission checks for combat events (attackers, defenders, blocking pairs).
use crate::kir::{Atom, Cmp, KirError, Pred, Ref, excludes_source};

use super::check::{ObjectReads, any_atom, event_players, event_pred, mentions};
use super::{AttackPlayerTest, BlockingSubject, EventPattern};

pub(super) fn check_event(pattern: &EventPattern) -> Result<(), KirError> {
    if let Some(defender) = pattern.attack_defender() {
        if defender.player.is_none() && defender.planeswalker_controller.is_none() {
            return Err(KirError::Unaudited("empty attack defender test".into()));
        }
        if matches!(&defender.player, Some(AttackPlayerTest::Player { who }) if !event_players(who))
            || defender
                .planeswalker_controller
                .as_ref()
                .is_some_and(|who| !event_players(who))
        {
            return Err(KirError::Unaudited("attack defender selector".into()));
        }
    }
    // CR 506.6: only a player is attacked alone.
    if let EventPattern::AttacksAlone {
        defender: Some(defender),
        ..
    } = pattern
        && defender.planeswalker_controller.is_some()
    {
        return Err(KirError::Unaudited("attacks a permanent alone".into()));
    }
    if let EventPattern::Blocks {
        attackers: Some(others),
        ..
    }
    | EventPattern::BecomesBlocked {
        blockers: Some(others),
        ..
    } = pattern
    {
        if others.at_least == 0 {
            return Err(KirError::Unaudited("blocking creature count".into()));
        }
        check_counterpart(&others.creature)?;
    }
    if let EventPattern::AttackDeclaration {
        attackers,
        including,
        cmp,
        count,
        per_defender,
        defender,
        ..
    } = pattern
    {
        if *count == 0 || *cmp == Cmp::AtMost {
            return Err(KirError::Unaudited("attack declaration count".into()));
        }
        // CR 508.3a, 603.2c: the source must attack in this declaration
        // and cannot itself satisfy any part of the count of other attackers.
        if let Some(required) = including
            && (*required != Pred::source()
                || *per_defender
                || defender.is_some()
                || !excludes_source(attackers))
        {
            return Err(KirError::Unaudited("attack declaration inclusion".into()));
        }
        if *per_defender && defender.is_none() {
            return Err(KirError::Unaudited(
                "per-defender declaration without a defender test".into(),
            ));
        }
    }
    if let EventPattern::BlockingPair {
        subject,
        attacker,
        blocker,
    } = pattern
    {
        let other = match subject {
            BlockingSubject::Attacker => blocker,
            BlockingSubject::Blocker => attacker,
        };
        check_counterpart(other)?;
    }
    Ok(())
}

/// CR 509.3f: the creature on the other side of a block is read as it was
/// declared; it is never the source or its host, and has no status here.
fn check_counterpart(other: &Pred) -> Result<(), KirError> {
    event_pred(other, 0, ObjectReads::default())?;
    if mentions(other, Ref::Source)
        || mentions(other, Ref::AttachedTo)
        || any_atom(other, &|a| {
            matches!(a, Atom::Designated { .. } | Atom::Tapped | Atom::Untapped)
        })
    {
        return Err(KirError::Unaudited("blocking pair creature".into()));
    }
    Ok(())
}
