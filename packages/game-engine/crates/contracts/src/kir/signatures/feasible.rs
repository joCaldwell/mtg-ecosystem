//! Resolution feasibility (`optional_feasible`, `attempt_feasible`) and recorded decision helpers.
use crate::Quantity;
use crate::kir::{
    Amount, Change, ChangeOp, ChoiceDomain, CombatScope, Edges, Fixed, InspectSource,
    InspectVisibility, Lasting, Node, Past, SetExpr, SubtypeFamily, Verb, ZoneExpr, bound_reads,
};

use super::{Evaluated, EvaluatedVerb, kept_step};

/// CR 118.3, 608.2d, 701.26a: whether the resolving continuation decides,
/// before it offers "[a player] may [do something]", that `node` can be
/// started now. A player can't choose an impossible action, and an action
/// that can't be started records "can't" (CR 118.12). The one rule for the
/// compiler, the kernel checker and the core continuation (`performable`).
///
/// * A live player can draw from an empty library (CR 121.3), gain or lose
///   life (CR 119.3), and search, shuffle or look at a library (CR 701.23g,
///   701.24a, 701.22a). Mill needs the whole amount (CR 701.17b); discard
///   needs that many cards in hand (CR 118.3).
/// * Object verbs read their live operands: a target still legal
///   (CR 608.2b), an incarnation that still exists (CR 400.7), a permanent
///   that can change state (CR 701.26a-b, 122.1), a damage source and a
///   recipient (CR 120.1).
/// * A sacrifice (CR 701.21a): one player's, of one permanent the text
///   names, or that the player chooses from a battlefield set; as the whole
///   action, offered only while that player controls a candidate. A choice
///   whose object no later text reads is a resolution payment
///   ([`Node::Pay`]).
/// * The source transforms only if it can (CR 701.27d-g).
/// * A continuous effect on one object (the source, a target or the event's
///   object), a copy included, needs that object and a copy's original
///   (CR 608.2b, 611.2c). A set of recipients is not offered.
/// * Tokens: one player's creation, of any amount the token audit admits;
///   not offered when it would create none.
/// * Proliferate: always possible, since choosing none is legal (CR
///   701.34a).
/// * A pick from a hand or graveyard is its own question, where choosing none
///   declines; a separate yes/no would tell whether a hidden card matched
///   (CR 402.3).
/// * A later step that moves an earlier step's result is decided once that
///   step is.
pub fn optional_feasible(node: &Node) -> bool {
    match node.unnamed() {
        Node::Seq(nodes) => nodes.iter().enumerate().all(|(index, node)| {
            optional_feasible(node)
                // CR 118.12a: an action "unless" a player pays is that action.
                || (nodes.get(index + 1)).is_some_and(|next| {
                    matches!(node.bought(next), Some((_, false, body)) if optional_feasible(body))
                })
                || matches!(node.verb(), Some(Verb::Move { what, .. })
                    if what.kept_id().and_then(|id| kept_step(&nodes[..index], id))
                        .is_some_and(optional_feasible))
        }),
        // CR 700.3, 701.20a: an optional split or the reveal and
        // split together depends only on a nonempty public prefix.
        node if node.separated().is_some() => true,
        // CR 701.20a, 701.20e: a look or a reveal needs only a card to show,
        // whatever it is.
        Node::Inspect {
            source: InspectSource::LibraryTop { player, .. } | InspectSource::Hand { player },
            visibility: InspectVisibility::Public | InspectVisibility::Private,
            ..
        } => !player.is_group(),
        // CR 701.23a: a player may search an empty library.
        node if node.searches() => true,
        // CR 701.20a: revealing cards already looked at is possible
        // exactly when what is done with them is.
        Node::Inspect {
            source: InspectSource::Objects { .. },
            visibility: InspectVisibility::Public,
            body,
            ..
        } => optional_feasible(body),
        // CR 402.3: a question over a condition on privately looked-at
        // cards is asked whatever they are; the kernel offers it without
        // reading them (CR 609.3: accepting does as much as possible), so
        // only the instruction's own kind decides this.
        Node::If {
            then,
            otherwise: None,
            ..
        } => optional_feasible(then),
        // CR 608.2b/d, 611.2c: an effect on objects, a copy included. The
        // setter audit checks its changes, recipients and duration; core
        // offers it only while a recipient (and a copy's original) remains.
        // A creature-type addition alone is not offered: core gives it only
        // to a recipient that lacks one (CR 701.47a, amass).
        Node::Do(Verb::Continuous(Lasting {
            hold:
                Fixed {
                    what:
                        SetExpr::One { .. }
                        | SetExpr::Past {
                            of: Past::Step { .. },
                            ..
                        }
                        | SetExpr::Matching {
                            zone: ZoneExpr::Battlefield,
                            ..
                        },
                    ..
                },
            changes,
        })) => {
            !matches!(
                changes.as_slice(),
                [Change::Subtypes {
                    op: ChangeOp::Add,
                    family: SubtypeFamily::Creature,
                    ..
                }]
            ) && changes
                .iter()
                .all(|change| !change.grants_keywords() || !change.possible_keywords().is_empty())
        }
        // CR 608.2b/d, 611.2c: a combat rule on one creature; core offers it
        // while that creature and whoever the rule names remain.
        Node::Do(Verb::SetCombatRules {
            affects:
                CombatScope::Target {
                    target: SetExpr::One { .. },
                },
            ..
        }) => true,
        // CR 608.2d, 701.3: core tests both resolved objects together.
        node if node.attachment_operands().is_some() => true,
        // CR 608.2d: test the action with the current battlefield pool
        // before offering the optional. The accepted body chooses once.
        Node::Choose { var, body, .. } if node.fixed_battlefield_choice().is_some() => {
            matches!(body.unnamed(), Node::Do(verb) if verb.is_evaluated())
                && bound_reads(body).is_some_and(|reads| reads.contains(var))
                && optional_feasible(body)
        }
        // CR 701.34a: proliferate chooses any number, zero included.
        node if node.proliferate_choice() => true,
        // CR 701.15a: goading needs a creature still there.
        Node::Do(Verb::DesignateObjects { .. }) => true,
        // CR 106.4, 107.14: a player can always add mana or get counters.
        Node::Do(Verb::AddMana { .. }) => true,
        Node::Do(Verb::GiveCounters { player, .. }) => !player.is_group(),
        // CR 707.10: the copier is live and the copied object is present.
        Node::Do(Verb::CopyStackObject { .. }) => true,
        // CR 608.2d: removal requires the chosen object to have the counters;
        // only a counted removal from one object is optional.
        Node::Do(Verb::RemoveCounters {
            from: SetExpr::One { .. },
            counter: Some(_),
            amount: Some(_),
        }) => true,
        // CR 122.5, 608.2d: core moves a counter only when both ends are
        // live permanents and the first holds the counters.
        Node::Do(Verb::TransferCounters { .. }) => true,
        // CR 608.2d, 701.30b: you can choose an opponent while you have one.
        Node::Choose {
            domain: ChoiceDomain::Players {
                minimum, players, ..
            },
            body,
            ..
        } if minimum.as_fixed() == Some(&Quantity::from(1)) && players.is_opponents_of_you() => {
            optional_feasible(body)
        }
        // CR 608.2d: a value is chosen from a domain the checker keeps
        // nonempty, so the choice is always possible.
        Node::Choose {
            domain: ChoiceDomain::Value { .. },
            ..
        } => true,
        // CR 608.2d: core offers a division only with a candidate and a
        // positive total (and, for a move, its origin present).
        Node::Choose {
            domain: ChoiceDomain::Division { .. },
            ..
        } => true,
        // CR 608.2d: an instruction choice is possible when one of its
        // options is, so each option's possibility must be readable.
        Node::Choose {
            domain:
                ChoiceDomain::Instructions {
                    options,
                    may_be_impossible,
                },
            ..
        } => *may_be_impossible || options.iter().all(optional_feasible),
        Node::Do(verb) => optional_feasible_evaluated(verb),
        _ => false,
    }
}

fn optional_feasible_evaluated(verb: &Verb) -> bool {
    verb.evaluated().is_some_and(|(signature, operands)| {
        use EvaluatedVerb as V;
        match (signature.verb, operands) {
            // CR 608.2d: taking none is already part of that choice.
            _ if operands.up_to() => false,
            // CR 111.2: one player creates them.
            (V::CreateTokens, Evaluated::Tokens { controller, .. }) => !controller.is_group(),
            (
                V::Sacrifice,
                Evaluated::Sacrifice {
                    player,
                    count: Some(count),
                    up_to: false,
                    what:
                        SetExpr::One { .. }
                        | SetExpr::Matching {
                            zone: ZoneExpr::Battlefield,
                            ..
                        },
                },
            ) => !player.is_group() && count.as_fixed().is_some_and(|n| *n > Quantity::zero()),
            (
                V::Draw
                | V::CopyCard
                | V::GainLife
                | V::LoseLife
                | V::SetLife
                | V::Mill
                | V::Discard
                | V::Damage
                | V::PutCounters
                | V::Move
                | V::TapStatus
                | V::PhaseOut
                | V::ChangeFace
                | V::ExchangeControl
                | V::ClearStatus
                | V::Destroy
                | V::Shuffle
                | V::Counter
                | V::PartitionLibrary,
                _,
            ) => true,
            _ => false,
        }
    })
}

/// CR 609.3: a required action is impossible exactly when
/// [`optional_feasible`]'s test of `node` fails: nothing could have been
/// done in part. "Discard two cards" with one card in hand does.
pub fn attempt_feasible(node: &Node) -> bool {
    let whole = |amount: &Amount| amount.as_fixed().is_some_and(|n| *n <= Quantity::from(1));
    optional_feasible(node)
        && !node.any_along(Edges::BODIES, &mut |node| match node {
            Node::Do(Verb::Mill { amount, .. }) => !whole(amount),
            Node::Choose { .. } => (node.fixed_battlefield_choice())
                .is_some_and(|(_, minimum, _)| *minimum > Quantity::from(1)),
            Node::Do(Verb::Sacrifice { count, .. }) => !count.as_ref().is_some_and(whole),
            Node::Do(Verb::Discard { amount, .. }) => !amount.as_ref().is_some_and(whole),
            Node::Do(Verb::RemoveCounters { amount, .. }) => *amount != Some(Quantity::from(1)),
            Node::Do(Verb::TransferCounters { .. }) | Node::Seq(_) | Node::Pay(_) => true,
            _ => false,
        })
}

/// CR 118.12: a step whose decision a later sibling may read as "if you do /
/// don't / can't": one player's optional or required action or pick, or
/// a resolution payment, or an offer to play cards.
/// A choice made by each of several players is not one decision.
pub fn records_decision(node: &Node) -> bool {
    match node.unnamed() {
        // "Draw up to N" records a count, not a decision (CR 107.1c).
        Node::Optional { chooser, up_to, .. } => !chooser.is_group() && !*up_to,
        Node::Choose { .. } => node.decided_choice().is_some(),
        Node::Attempt { .. } | Node::Pay(_) => true,
        node => plays(node),
    }
}

/// CR 608.2g: an offer to play cards. "Does" is a spell cast or a land
/// played; anything else, a guard that failed among it, is "doesn't".
pub fn plays(node: &Node) -> bool {
    matches!(node.unnamed(), Node::Do(Verb::Play { .. }))
}

/// CR 118.12, 608.2c: the decision step a later sibling's "if [player]
/// does / doesn't" reads at `node`, with its address below `node`: the node
/// itself, or the one decision step an `If` without an alternative
/// performs when its condition holds ("If it's a permanent card, you may
/// put it onto the battlefield. If you do, ..."). A non-empty address
/// means a condition guards the decision; when it did not hold nothing was
/// offered, so the checker admits only a positive "does" read of such a
/// step (`condition:guarded_decision_negative`), but for one that
/// [`plays`].
pub fn decided_step(node: &Node) -> Option<(&Node, &'static [u32])> {
    match node.unnamed() {
        node if records_decision(node) => Some((node, &[])),
        Node::If {
            then,
            otherwise: None,
            ..
        } if records_decision(then) => Some((then, &[0])),
        _ => None,
    }
}
