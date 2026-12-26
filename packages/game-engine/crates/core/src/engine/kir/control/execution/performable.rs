//! CR 608.2d: whether something a player may do can be done at all, read
//! before anyone is asked.
//!
//! `task` is at the node asked about, as when it is performed.
//!
//! "No" only when public facts show that nothing can be done: no object to
//! act on, no counters, an empty hand. What only a hidden card would decide
//! is offered (CR 402.3), and so is whatever this can't tell: a player who
//! accepts does as much as possible (CR 609.3). `by`, a player who has to
//! pick what is possible, also knows their own hand (CR 402.3).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt

use mtg_contracts::kir::{
    Amount, ChoiceDomain, Domain, InspectSource, InspectVisibility, MarkChange, MarkHolder, Node,
    PlayerExpr, Pred, SetExpr, ValueDomain, Verb, ZoneExpr, past_reads,
};

use super::super::{Binding, Task, attach};
use super::choose::pickable;
use crate::engine::kir::exec::exchange_life;
use crate::engine::{
    EventGroup, PlayerId, ProposedEvent, Quantity, RulesTxn, counter_placement, marks,
};

impl RulesTxn {
    pub(in crate::engine::kir::control) fn performable(
        &self,
        task: &Task,
        node: &Node,
    ) -> Result<bool, String> {
        performable(self, task, node, None)
    }

    /// As `by` knows, who sees their own hand.
    pub(in crate::engine::kir::control) fn performable_by(
        &self,
        task: &Task,
        node: &Node,
        by: PlayerId,
    ) -> Result<bool, String> {
        performable(self, task, node, Some(by))
    }
}

/// Whether a member of `players` is still in the game.
fn lives(txn: &RulesTxn, task: &Task, players: &PlayerExpr) -> Result<bool, String> {
    let players = txn.control_players(task, players)?;
    Ok(players.into_iter().any(|player| txn.is_live(player)))
}

/// CR 608.2c: `step` acts on what an earlier step of `before` will have
/// made, so it is possible once that step is.
fn follows(before: &[Node], step: &Node) -> bool {
    !before.is_empty()
        && past_reads(step).is_none_or(|reads| {
            (reads.iter().filter_map(|of| of.kept_id())).any(|id| {
                (before.iter()).any(|node| node.kept() == Some(id) && !node.reads_number())
            })
        })
}

fn sequence(
    txn: &RulesTxn,
    task: &Task,
    steps: &[Node],
    by: Option<PlayerId>,
) -> Result<bool, String> {
    for (at, step) in steps.iter().enumerate() {
        // CR 118.12a: an action "unless" a player pays is that action.
        let bought = (steps.get(at + 1)).and_then(|next| step.bought(next));
        let done = match bought {
            Some((_, false, action)) => {
                performable(txn, &task.child(at as u32 + 1).child(0), action, by)?
            }
            _ if follows(&steps[..at], step) => false,
            _ => performable(txn, &task.child(at as u32), step, by)?,
        };
        if done {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The objects a choice from `set` is made among, when everyone sees them.
fn in_view(set: &SetExpr) -> Option<&SetExpr> {
    match set {
        SetExpr::Matching {
            zone:
                ZoneExpr::Battlefield
                | ZoneExpr::Graveyard { .. }
                | ZoneExpr::Graveyards
                // CR 406.3: a face-down card there fits no words that ask more
                // than whose it is.
                | ZoneExpr::Exile
                | ZoneExpr::Stack,
            ..
        }
        | SetExpr::Targets { .. } => Some(set),
        SetExpr::Matching {
            zone:
                ZoneExpr::Anywhere
                | ZoneExpr::Hand { .. }
                | ZoneExpr::Library { .. }
                | ZoneExpr::Command { .. }
                | ZoneExpr::NotBattlefield,
            ..
        }
        | SetExpr::One { .. }
        | SetExpr::Pool { .. }
        | SetExpr::TappedFor { .. }
        | SetExpr::Past { .. }
        | SetExpr::Without { .. }
        | SetExpr::DamageSources { .. }
        | SetExpr::Union { .. } => None,
    }
}

/// CR 402.3: the hand a choice from `set` is made in, and all its cards.
pub(in crate::engine::kir::control) fn whole_hand(set: &SetExpr) -> Option<(&PlayerExpr, SetExpr)> {
    let SetExpr::Matching {
        zone: zone @ ZoneExpr::Hand { of },
        ..
    } = set
    else {
        return None;
    };
    let hand = SetExpr::Matching {
        zone: zone.clone(),
        filter: Pred::default(),
    };
    Some((of, hand))
}

fn choice(
    txn: &RulesTxn,
    task: &Task,
    (node, var, domain, body): (&Node, u32, &ChoiceDomain, &Node),
    by: Option<PlayerId>,
) -> Result<bool, String> {
    if node.attachment_operands().is_some() {
        return attach::possible(txn, task, node);
    }
    // CR 701.34a: zero permanents and players is a legal choice.
    if node.proliferate_choice() {
        return Ok(true);
    }
    // CR 700.3, 701.20a: before the reveal only existence matters, never a
    // hidden characteristic. Afterwards read the public set.
    if let Some(set) = node.separated() {
        return Ok(!txn.control_objects(task, set)?.is_empty());
    }
    match domain {
        // Probe the same action with every candidate; nothing is chosen
        // before the offer is accepted.
        ChoiceDomain::Objects {
            set,
            minimum,
            maximum,
            ..
        } => {
            let least = (minimum.as_fixed().cloned()).unwrap_or_else(|| Quantity::from(1));
            if in_view(set).is_none() {
                let Some((of, hand)) = whole_hand(set) else {
                    return Ok(true);
                };
                // CR 402.3: everyone knows how many cards a hand has.
                let held = Quantity::from(txn.control_objects(task, &hand)?.len() as i64);
                let own = match by {
                    Some(by) => txn.control_players(task, of)? == [by],
                    None => false,
                };
                if held < least || !own || least == Quantity::zero() {
                    return Ok(held >= least);
                }
            }
            let pool = pickable(txn, task, node, set)?;
            if pool.is_empty() || Quantity::from(pool.len() as i64) < least {
                return Ok(false);
            }
            let possible = |picked: Vec<_>| {
                let mut child = task.child(0);
                child.bindings.insert(var, Binding::Objects(picked));
                performable(txn, &child, body, by)
            };
            // An action on one object reads that object, never several.
            if maximum.as_fixed() != Some(&Quantity::from(1)) {
                return possible(pool);
            }
            for picked in pool {
                if possible(vec![picked])? {
                    return Ok(true);
                }
            }
            Ok(false)
        }
        // CR 701.30b: with no opponent left there is no clash; the
        // instructions after the choice are done with whoever is chosen.
        ChoiceDomain::Players { players, .. } => lives(txn, task, players),
        // CR 122.5: a counter kind can be chosen only when the move it names
        // can happen with one of them.
        ChoiceDomain::Value {
            kind: ValueDomain::CounterKind { on },
        } => Ok(!task.offered_kinds(txn, on)?.is_empty()),
        ChoiceDomain::Value { .. } | ChoiceDomain::Words { .. } => Ok(true),
        ChoiceDomain::Instructions { .. } => {
            Ok(!txn.possible_options(task, domain, by)?.is_empty())
        }
        ChoiceDomain::Division { .. } => txn.division_possible(task, node),
        ChoiceDomain::Pile { set, .. } | ChoiceDomain::PerType { set, .. } => {
            Ok(!txn.control_objects(task, set)?.is_empty())
        }
    }
}

/// Whether counters come off one object, which then needs all of them.
fn takes_from_one(txn: &RulesTxn, task: &Task, from: &SetExpr) -> Result<bool, String> {
    Ok(match from {
        SetExpr::One { .. } => true,
        SetExpr::Pool { .. } => txn.control_objects(task, from)?.len() == 1,
        _ => false,
    })
}

fn performable(
    txn: &RulesTxn,
    task: &Task,
    node: &Node,
    by: Option<PlayerId>,
) -> Result<bool, String> {
    Ok(match node {
        Node::Keep { node, .. } => performable(txn, task, node, by)?,
        Node::Do(verb) => act(txn, task, node, verb)?,
        Node::Seq(steps) => sequence(txn, task, steps, by)?,
        Node::BindObjects { var, set, body } => {
            let mut child = task.child(0);
            let bound = txn.control_objects(task, set)?;
            child.bindings.insert(*var, Binding::Objects(bound));
            performable(txn, &child, body, by)?
        }
        // CR 402.3: a condition may be on a card its player looked at. Either
        // answer would tell the others what it is.
        Node::If { .. } => true,
        Node::Optional { chooser, node, .. }
        | Node::Attempt {
            actor: chooser,
            node,
        } => lives(txn, task, chooser)? && performable(txn, &task.child(0), node, by)?,
        Node::ForEach { over, .. } => match over {
            Domain::Players { players, .. } => lives(txn, task, players)?,
            Domain::Objects { set } => {
                in_view(set).is_none() || !txn.control_objects(task, set)?.is_empty()
            }
        },
        Node::Choose {
            var, domain, body, ..
        } => choice(txn, task, (node, *var, domain, body), by)?,
        Node::Inspect {
            viewer,
            source,
            visibility,
            body,
            ..
        } => match (source, visibility) {
            (
                InspectSource::LibraryTop { .. }
                | InspectSource::Hand { .. }
                | InspectSource::Outside { .. },
                _,
            ) => txn
                .inspected_cards(task, viewer, source)?
                .is_some_and(|(_, cards, _, _)| !cards.is_empty()),
            // CR 701.23a, 701.23g: a player may search an empty library.
            (InspectSource::Search { of, .. }, _) => lives(txn, task, of)?,
            // CR 701.20a: cards already looked at can be revealed when what is
            // done with them can be done.
            (InspectSource::Objects { .. }, InspectVisibility::Public) => {
                performable(txn, &task.child(0), body, by)?
            }
            (
                InspectSource::Objects { .. },
                InspectVisibility::Private | InspectVisibility::Unshown,
            ) => true,
        },
        // CR 608.2h: reading a number does nothing.
        Node::Read { .. } => false,
        // Its payer is asked for the price itself.
        Node::Pay(pay) => lives(txn, task, &pay.who)?,
        // CR 608.2c: the first pass is what is offered.
        Node::Repeat { body, .. } => performable(txn, &task.child(0), body, by)?,
        // CR 608.2b: someone or something must be there to do it. What is done
        // is the action's own, and mostly possible whatever comes of it.
        Node::Perform { .. } => {
            task.acting_player(txn)?.is_some() || task.participant(txn)?.is_some()
        }
        Node::Delayed { .. } | Node::Reflexive { .. } => true,
    })
}

/// CR 608.2b, 608.2d: whether `verb` would do anything now.
fn act(txn: &RulesTxn, task: &Task, node: &Node, verb: &Verb) -> Result<bool, String> {
    Ok(match verb {
        Verb::CopyStackObject { what, copier, .. } => {
            lives(txn, task, copier)? && txn.copy_operand_present(txn.kernel_root()?, *what)?
        }
        Verb::RetargetStackObject { what, .. } => {
            txn.copy_operand_present(txn.kernel_root()?, *what)?
        }
        // CR 122.1: a fixed removal from one object needs that many counters.
        Verb::RemoveCounters {
            from,
            counter,
            amount,
        } => {
            let removed =
                counter_placement::counter_removal(txn, task, from, counter, amount.as_ref())?;
            match (removed, amount.as_ref().and_then(Amount::as_fixed)) {
                (
                    Some(EventGroup::Occurrence {
                        proposed: ProposedEvent::RemoveCounters { counters, .. },
                    }),
                    Some(amount),
                ) if takes_from_one(txn, task, from)? => {
                    counters.iter().all(|taken| taken.amount == *amount)
                }
                (removed, _) => removed.is_some(),
            }
        }
        // The capture the effect itself makes, without installing it.
        Verb::Continuous(_) => txn.capture_effect(task, verb)?.is_some(),
        Verb::InstallRule { rule, until } => !txn
            .installed_rule_kinds(txn.kernel_root()?, Some(task), rule, until)?
            .is_empty(),
        Verb::Attach { .. } => attach::possible(txn, task, node)?,
        // CR 709.5f-g: a half that is locked, or one that isn't.
        Verb::Mark {
            change: MarkChange::Unlock(_) | MarkChange::Lock(_),
            ..
        } => !marks::proposed(txn, task, verb)?.0.is_empty(),
        // CR 701.15a: goading needs a creature still there.
        Verb::Mark {
            on: MarkHolder::Objects(on),
            ..
        }
        | Verb::MarkExiled { on, .. } => !txn.control_objects(task, on)?.is_empty(),
        Verb::TransferCounters { .. } => task.transfer_possible(txn, verb)?,
        Verb::RemovePlayerCounters {
            player,
            counter,
            amount,
        } => task
            .player_counter_removal(txn, player, *counter, amount)?
            .is_some(),
        Verb::ExchangeLife {
            player,
            object,
            stat,
        } => exchange_life::exchanged(txn, txn.kernel_root()?, player, object, *stat)?.is_some(),
        Verb::Fight { first, second } => {
            super::super::evaluated::fighters(txn, task, [first, second])?.is_some()
        }
        Verb::GiveCounters { player, .. }
        | Verb::AddMana { player, .. }
        | Verb::Mark {
            on: MarkHolder::Player(player),
            ..
        }
        | Verb::GameResult { player, .. }
        | Verb::CreateEmblem { player, .. }
        | Verb::AddTurns { player, .. }
        | Verb::LoseMana { player }
        | Verb::Skip { player, .. } => lives(txn, task, player)?,
        Verb::ReturnFromLinkedExile
        | Verb::AddPhases { .. }
        | Verb::EndTurn {}
        | Verb::Venture { .. }
        | Verb::SetDayNight { .. }
        | Verb::InstallReplacement { .. } => true,
        Verb::Draw { .. }
        | Verb::GainLife { .. }
        | Verb::LoseLife { .. }
        | Verb::SetLife { .. }
        | Verb::Damage { .. }
        | Verb::Destroy { .. }
        | Verb::Move { .. }
        | Verb::Tap { .. }
        | Verb::Untap { .. }
        | Verb::PhaseOut { .. }
        | Verb::ExchangeControl { .. }
        | Verb::ClearStatus { .. }
        | Verb::PutCounters { .. }
        | Verb::AddExistingCounters { .. }
        | Verb::CreateTokens { .. }
        | Verb::Mill { .. }
        | Verb::ExileLibraryTop { .. }
        | Verb::LetLook { .. }
        | Verb::Permit { .. }
        | Verb::CopyCard { .. }
        | Verb::Play { .. }
        | Verb::Discard { .. }
        | Verb::Sacrifice { .. }
        | Verb::Counter { .. }
        | Verb::ChangeFace { .. }
        | Verb::PartitionLibraryTop { .. }
        | Verb::Shuffle { .. } => txn.evaluated_performable(task, verb)?,
    })
}

/// CR 402.3, 701.20e: compose::inspection asks about a private match
/// regardless of the cards. Publishing either answer could distinguish a
/// miss from a decline. Follow the same nested offers as `performable`.
pub(in crate::engine::kir::control) fn offered_without_private_read(node: &Node) -> bool {
    match node.unnamed() {
        Node::If {
            otherwise: None, ..
        } => true,
        Node::Seq(steps)
        | Node::Choose {
            domain: ChoiceDomain::Instructions { options: steps, .. },
            ..
        } => steps.iter().any(offered_without_private_read),
        Node::Inspect {
            source: InspectSource::Objects { .. },
            visibility: InspectVisibility::Public,
            body,
            ..
        }
        | Node::Choose {
            domain:
                ChoiceDomain::Value {
                    kind: ValueDomain::CounterKind { .. },
                },
            body,
            ..
        } => offered_without_private_read(body),
        _ => false,
    }
}
