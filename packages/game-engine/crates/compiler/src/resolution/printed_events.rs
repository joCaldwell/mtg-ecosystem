//! What a printed trigger's events are. The account names an event's object
//! only by its place in the event ([`kir::EventObjectRole`]); words such as
//! "that spell" also ask what happened to it.
use mtg_contracts::kir;

use super::AbilityPaths;
use crate::ast::{self, Trigger as T};

/// Whether each event `trigger` names is so (CR 603.2c).
fn every(trigger: &ast::Trigger, so: fn(&ast::Trigger) -> bool) -> bool {
    match trigger {
        T::AnyOf(any) => any.events.iter().all(|event| every(event, so)),
        T::EventGated(gated) => every(&gated.event, so),
        event => so(event),
    }
}

/// CR 601.2, 707.10: a spell is put onto the stack.
pub(crate) fn of_spell(trigger: &ast::Trigger) -> bool {
    every(trigger, |event| matches!(event, T::Cast(_) | T::Copy(_)))
}

pub(crate) fn enters(trigger: &ast::Trigger) -> bool {
    every(trigger, |event| matches!(event, T::Enters(_)))
}

/// CR 700.4.
pub(crate) fn dies(trigger: &ast::Trigger) -> bool {
    every(trigger, |event| match event {
        T::Dies(_) => true,
        T::PutIntoGraveyard(put) => matches!(
            *put.from,
            ast::TriggerPutIntoGraveyardFrom::Zone(ast::Zone::Battlefield)
        ),
        _ => false,
    })
}

/// CR 603.6c: a permanent leaves the battlefield, by dying or otherwise.
pub(crate) fn leaves(trigger: &ast::Trigger) -> bool {
    every(trigger, |event| match event {
        T::Leaves(_) => true,
        T::PutIntoZone(put) => crate::compose::leaves_to(put),
        event => dies(event),
    })
}

/// CR 603.10a: the permanent is gone, sacrificed ones too.
pub(crate) fn departs(trigger: &ast::Trigger) -> bool {
    every(trigger, |event| {
        matches!(event, T::Sacrifices(_) | T::Exploits(_)) || leaves(event)
    })
}

/// CR 508.1m, 509.3c, 509.3g: a creature attacks, blocked or not.
pub(crate) fn attacks(trigger: &ast::Trigger) -> bool {
    every(trigger, |event| {
        matches!(
            event,
            T::Attacks(_)
                | T::PlayerAttacks(_)
                | T::BecomesBlocked(_)
                | T::AttacksAndIsntBlocked(_)
        )
    })
}

/// CR 509.3b, 509.3d: one creature and another it blocks or is blocked by.
pub(crate) fn meets(trigger: &ast::Trigger) -> bool {
    every(trigger, |event| {
        matches!(event, T::Blocks(_) | T::BecomesBlocked(_))
    })
}

impl<'a> AbilityPaths<'a> {
    /// The trigger whose text the node at `path` is in: the innermost one.
    pub(crate) fn event_of(&self, path: &str) -> Option<&'a ast::Trigger> {
        let mut around = path;
        while let Some((outer, _)) = around.rsplit_once('/') {
            if let Some(trigger) = self.trigger(&format!("{outer}/trigger")) {
                return Some(trigger);
            }
            around = outer;
        }
        None
    }

    /// Whether `role` at `path` is the thing an event of this sort happened to.
    pub(crate) fn happened_to(
        &self,
        path: &str,
        role: kir::EventObjectRole,
        sort: fn(&ast::Trigger) -> bool,
    ) -> bool {
        role == kir::EventObjectRole::Subject && self.event_of(path).is_some_and(sort)
    }
}
