//! Declining a move of an inspected card (CR 400.7, 608.2c, 701.20b).

use super::choices;
use crate::engine::{RulesTxn, kir};
use mtg_contracts::kir::{Amount, InspectSource, Node, SetExpr, Verb};

/// The next move of exactly the same revealed incarnations still applies
/// if they never left. Otherwise only an undisturbed single top card has
/// an unambiguous resting place. Never read the cards or a sibling branch.
pub(super) fn unmoved(txn: &RulesTxn, task: &kir::Task, what: &SetExpr) -> Option<&'static str> {
    let SetExpr::Revealed {
        var,
        filter,
        except: None,
    } = what
    else {
        return None;
    };
    if !filter.is_empty() {
        return None;
    }
    let (root, _) = txn.resolving_node(txn.kernel_root().ok()?).ok()?;
    if let Some((&index, parent)) = task.path().split_last()
        && let Node::Seq(steps) = root.at(parent)?
        && let Some(Node::Do(Verb::Move { what: next, to })) = steps.get(index as usize + 1)
        && next == what
    {
        return Some(choices::destination(to));
    }

    let mut node = root;
    let mut top = false;
    for &index in task.path() {
        match node {
            Node::Inspect {
                var: shown,
                source:
                    InspectSource::LibraryTop {
                        player,
                        count,
                        until: None,
                    },
                ..
            } if shown == var && !player.is_group() && *count == Amount::fixed(1) => top = true,
            // Whatever encloses the look came before it.
            _ if !top => {}
            Node::If { .. } => {}
            // CR 701.44a: counters put earlier leave the card where it is.
            Node::Seq(steps)
                if steps
                    .split_at_checked(index as usize)
                    .is_some_and(|(before, asked)| {
                        asked.len() == 1
                            && (before.iter())
                                .all(|step| matches!(step.verb(), Some(Verb::PutCounters { .. })))
                    }) => {}
            _ => return None,
        }
        node = node.child(index)?;
    }
    top.then_some("Leave it on top")
}
