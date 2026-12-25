//! Entry-question sequencing, move performability, and suspended-move validation.

use std::collections::BTreeSet;

use mtg_contracts::kir::{self, Destination, EntryFace, Past, Ref, Resolved, SetExpr, Verb};

use super::super::super::{Binding, Stage, Task};
use super::super::StepProgress;
use super::library::{next_library_order, validate_library_orders};
use super::origins::{
    entry_terms, linked_members, move_controller, owner_return, reads_filter, taken_past,
};
use crate::engine::{
    AttachmentHost, Candidate, Decision, ObjectId, PlayerId, Rules, RulesTxn, TargetUse, faces,
    kir::EntryQuestion,
};

impl RulesTxn {
    /// The next entry question for a suspended move (CR 303.4f, 614.12).
    #[inline]
    pub(in crate::engine::kir::control) fn move_request(
        &self,
        task: &Task,
    ) -> Result<Option<Decision<Rules>>, String> {
        move_request(self, task)
    }

    /// Whether performing the move could change a zone now (CR 608.2d).
    #[inline]
    pub(in crate::engine::kir::control) fn move_performable(
        &self,
        task: &Task,
        what: &SetExpr,
        to: &Destination,
    ) -> Result<bool, String> {
        move_performable(self, task, what, to)
    }

    /// A suspended move holds the members it read and the answers given so
    /// far, in the order the rules ask them.
    #[inline]
    pub(in crate::engine::kir::control) fn validate_moves(
        &self,
        task: &Task,
        progress: &StepProgress,
    ) -> Result<(), String> {
        validate_moves(self, task, progress)
    }
}

/// The next entry question of a battlefield move and who answers it: the
/// mover, or in an owner return each entrant's owner, owners in APNAP
/// order (CR 101.4, 110.2a). A later owner has no answer before an
/// earlier owner's last one.
#[allow(clippy::too_many_arguments)]
pub(super) fn entry_question(
    txn: &RulesTxn,
    task: &Task,
    mover: PlayerId,
    objects: &[ObjectId],
    hosts: &[(ObjectId, AttachmentHost)],
    paid: &[(ObjectId, bool)],
    revealed: &[(ObjectId, Option<ObjectId>)],
) -> Result<Option<(PlayerId, EntryQuestion)>, String> {
    let entrants = txn.present_entrants(objects);
    // CR 800.4a: what was answered for a card that left goes with it.
    let enters = |object: &ObjectId| entrants.contains(object);
    let hosts: Vec<_> = hosts.iter().filter(|(o, _)| enters(o)).copied().collect();
    let paid: Vec<_> = paid.iter().filter(|(o, _)| enters(o)).copied().collect();
    let revealed: Vec<_> = (revealed.iter().filter(|(o, _)| enters(o)).copied()).collect();
    let (node, _) = txn.node_at(task)?;
    let Some(Verb::Move { what, to }) = node.verb() else {
        return Err("entry question outside a move".into());
    };
    if owner_return(txn, task, what)?.is_none() {
        if !txn.is_live(mover) {
            return Ok(None);
        }
        return Ok(txn
            .next_entry_question(
                mover,
                &entrants,
                &hosts,
                &paid,
                &revealed,
                &entry_terms(txn, task, to, Some(mover))?,
            )?
            .map(|question| (mover, question)));
    }
    let terms = entry_terms(txn, task, to, None)?;
    let mut asked = None;
    for owner in txn.apnap_seats().collect::<Vec<_>>() {
        let owns = |object: &ObjectId| txn.state.rules.cards[&object.card].owner == owner;
        let found: Vec<_> = entrants.iter().copied().filter(owns).collect();
        let hosts: Vec<_> = hosts.iter().filter(|(o, _)| owns(o)).copied().collect();
        let paid: Vec<_> = paid.iter().filter(|(o, _)| owns(o)).copied().collect();
        let revealed: Vec<_> = revealed.iter().filter(|(o, _)| owns(o)).copied().collect();
        if asked.is_some() {
            if !hosts.is_empty() || !paid.is_empty() || !revealed.is_empty() {
                return Err("owner entry answers out of APNAP order".into());
            }
            continue;
        }
        asked = txn
            .next_entry_question(owner, &found, &hosts, &paid, &revealed, &terms)?
            .map(|question| (owner, question));
    }
    Ok(asked)
}

fn move_request(txn: &RulesTxn, task: &Task) -> Result<Option<Decision<Rules>>, String> {
    let Stage::Step(StepProgress::Moves {
        objects,
        controller,
        hosts,
        paid,
        revealed,
        orders,
    }) = &task.stage
    else {
        return Ok(None);
    };
    if controller.is_none() {
        return Ok(next_library_order(txn, task, objects, orders)?.map(
            |(_, cards, reason, orderer)| {
                let count = cards.len() as u32;
                let candidates = cards
                    .into_iter()
                    .map(|object| Candidate::Object { object })
                    .collect();
                txn.order(orderer, reason, candidates, count)
            },
        ));
    }
    let Some(mover) = *controller else {
        return Ok(None);
    };
    Ok(
        entry_question(txn, task, mover, objects, hosts, paid, revealed)?
            .map(|(player, question)| txn.entry_question_decision(player, question)),
    )
}

fn move_performable(
    txn: &RulesTxn,
    task: &Task,
    what: &SetExpr,
    to: &Destination,
) -> Result<bool, String> {
    let Resolved::Present(objects) = txn.move_members(task, what)? else {
        return Ok(false);
    };
    let Some(controller) = move_controller(txn, task, to)? else {
        return Ok(!objects.is_empty());
    };
    let Resolved::Present(player) = controller else {
        return Ok(false);
    };
    if !txn.is_live(player) {
        return Ok(false);
    }
    // CR 701.40a, 708.3: the printed face cannot restrict entry.
    if matches!(
        to,
        Destination::Battlefield {
            face: EntryFace::FaceDown(_),
            ..
        }
    ) {
        return Ok(!objects.is_empty());
    }
    let terms = entry_terms(txn, task, to, Some(player))?;
    if terms.onto.is_some() {
        return Ok(!txn.search_entrants(&objects, &[], &terms)?.is_empty());
    }
    for object in objects {
        if let Some(entrant) = faces::entrant(txn, object, terms.face)?
            && txn
                .entry_hosts(entrant, Some(player))?
                .is_none_or(|hosts| !hosts.is_empty())
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn validate_moves(txn: &RulesTxn, task: &Task, progress: &StepProgress) -> Result<(), String> {
    let StepProgress::Moves {
        objects,
        controller,
        hosts,
        paid,
        revealed,
        orders,
    } = progress
    else {
        return Err("missing move progress".into());
    };
    let (node, _) = txn.node_at(task)?;
    let Some(Verb::Move { what, to }) = node.verb() else {
        return Err("move progress outside a move".into());
    };
    let owners = owner_return(txn, task, what)?;
    let what = owners.as_ref().unwrap_or(what);
    let entry = txn.entry(txn.kernel_root()?.stack_id)?;
    let result = match what.kept_id() {
        Some(id) => txn.kept_result(task, id)?,
        None => None,
    };
    let taken = match what {
        SetExpr::Past { of, .. } => taken_past(txn, *of)?,
        _ => None,
    };
    let linked = if matches!(
        what,
        SetExpr::Past {
            of: Past::Linked { .. },
            ..
        }
    ) {
        linked_members(txn)?
    } else {
        vec![]
    };
    // Only an unfiltered hand or graveyard can suspend a shuffle. Concession
    // can remove frozen members but cannot add a card to that zone.
    if to.shuffles().is_some() {
        if !reads_filter(what) {
            return Err("unexpected shuffle progress".into());
        }
        if let Resolved::Present(current) = txn.move_members(task, what)?
            && !current
                .iter()
                .eq(objects.iter().filter(|id| txn.current(**id).is_ok()))
        {
            return Err("invalid frozen shuffle members".into());
        }
    }
    let named = |object: &ObjectId| match what {
        // CR 712.15: transforming since keeps the incarnation.
        _ if let Some(taken) = taken => taken
            .members()
            .any(|member| member.card == object.card && member.incarnation == object.incarnation),
        SetExpr::One {
            object: Ref::Source,
        } => Some(*object) == entry.source,
        SetExpr::One {
            object: Ref::Target { slot, member },
        } => {
            txn.kernel_root()
                .is_ok_and(|f| f.legal(TargetUse::of(slot, member)))
                && entry.targets.object(TargetUse::of(slot, member)) == Some(*object)
        }
        SetExpr::One {
            object: Ref::BoundVar { id },
        } => task
            .objects(*id)
            .is_some_and(|members| members[..] == [*object]),
        SetExpr::Past {
            of: Past::Step { .. },
            ..
        } => result.as_ref().is_some_and(|result| {
            result.objects.iter().any(|member| {
                member.destination.is_none() && member.prior == *object
                    || (member.arrivals()).any(|arrival| arrival.successor == *object)
            })
        }),
        what if let Some(shown) = what.shown_cards() => matches!(task.bindings.get(&shown.var),
                Some(Binding::Inspected { cards, .. }) if cards.contains(object)),
        SetExpr::Past {
            of: Past::Linked { .. },
            ..
        } => linked.contains(object),
        // CR 400.7e: the card the event object became, and only it.
        SetExpr::One {
            object:
                Ref::EventObject {
                    role: role @ kir::EventObjectRole::ZoneChangeSuccessor,
                },
        } => entry
            .kind
            .event_binding()
            .is_ok_and(|binding| binding.live_objects(txn, *role).contains(object)),
        _ => true,
    };
    if objects.is_empty()
        || objects.len() > txn.event_group_limit()
        || objects.iter().collect::<BTreeSet<_>>().len() != objects.len()
        || objects
            .iter()
            .any(|o| !txn.state.rules.cards.contains_key(&o.card) || !named(o))
    {
        return Err("invalid move progress".into());
    }
    if owners.is_some() {
        // CR 101.4: the owner asked is the APNAP-first owner still owed. CR
        // 800.4a: a departure can take that owner, or the last host for their
        // Aura, and leave a later owner first.
        let asked = match controller {
            Some(mover) => entry_question(txn, task, *mover, objects, hosts, paid, revealed)?,
            None => return Err("missing entry controller".into()),
        };
        let mut seats = txn.state.rules.original_seating.iter();
        let departed = seats.any(|&seat| !txn.is_live(seat));
        let stale = |owner| Some(owner) != *controller && !departed;
        if !orders.is_empty() || asked.is_some_and(|(owner, _)| stale(owner)) {
            return Err("invalid owner return progress".into());
        }
        return Ok(());
    }
    match (move_controller(txn, task, to)?, controller) {
        (Some(intended), Some(controller)) if orders.is_empty() => {
            if intended != Resolved::Present(*controller) {
                return Err("invalid move controller".into());
            }
            if txn.is_live(*controller) {
                let entrants = txn.present_entrants(objects);
                txn.next_entry_question(
                    *controller,
                    &entrants,
                    hosts,
                    paid,
                    revealed,
                    &entry_terms(txn, task, to, Some(*controller))?,
                )?;
            }
        }
        (Some(_), None) => {
            return Err("missing entry controller".into());
        }
        (_, None) if !hosts.is_empty() || !paid.is_empty() || !revealed.is_empty() => {
            return Err("entry questions outside a battlefield move".into());
        }
        (_, None) => validate_library_orders(txn, task, what, objects, orders)?,
        _ => return Err("entry questions outside a battlefield move".into()),
    }
    Ok(())
}
