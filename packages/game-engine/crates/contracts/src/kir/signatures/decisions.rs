//! Which steps leave a decision a later sentence reads.
use crate::kir::{Node, Verb};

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
