//! Off-battlefield self-moving ability checks (CR 113.6m, 400.7).
use crate::{
    ActivatedAbility, FunctioningZone, Instruction, TriggerCondition, TriggeredAbility, kir,
};

impl ActivatedAbility {
    /// CR 113.6m, 400.7: a graveyard or hand ability whose effect moves
    /// this card out of that zone, optionally ("you may"), and reads nothing
    /// of it there in any other step, but the object it became. A cost that
    /// takes the card itself is no such ability: the card stays in its zone
    /// until the ability resolves, unless its owner spends it as one of the
    /// objects they choose (CR 601.2h).
    pub fn moves_own_zone_card(&self) -> bool {
        matches!(
            self.functioning_zone,
            FunctioningZone::Graveyard | FunctioningZone::Hand
        ) && self.cost().terms.iter().all(|term| {
            use kir::CostTerm;
            matches!(
                term,
                CostTerm::Life(_) | CostTerm::Player { .. } | CostTerm::Things(_)
            )
        }) && self.modal.is_none()
            && moves_card(&self.program.instructions)
    }
}

/// Whether one step moves this ability's own card, and no other reads it.
fn moves_card(instructions: &[Instruction]) -> bool {
    let node = |Instruction::Kernel { node, .. }: &Instruction| moves_own_card(node);
    instructions.iter().position(node).is_some_and(|at| {
        let mut others = instructions[..at].iter().chain(&instructions[at + 1..]);
        others.all(|Instruction::Kernel { node, .. }| !kir::reads_source(node))
    })
}

impl TriggeredAbility {
    /// CR 113.6m, 603.3a, 400.7: a trigger whose effect moves this card out
    /// of its graveyard, optionally after a mana or life payment or a discard, and
    /// reads nothing of it there in any other step, functions from that
    /// graveyard unless its event put the card there or reads it leaving the
    /// battlefield. CR 603.10a: another object's death or a sacrifice looks
    /// back to a card already in the graveyard. Its condition reads nothing of
    /// the card.
    pub fn moves_own_graveyard_card(&self) -> bool {
        let TriggerCondition::Event {
            pattern,
            intervening_if,
            ..
        } = &self.condition
        else {
            return false;
        };
        self.functioning_zone == FunctioningZone::Graveyard
            && pattern.functioning_zone() == Some(FunctioningZone::Battlefield)
            && (!pattern.looks_back()
                || pattern.happening().is_some_and(|one| {
                    one.together.is_none()
                        && match one.act {
                            kir::EventAct::Dies => kir::excludes_source(one.thing()),
                            kir::EventAct::Sacrifices => *one.thing() != kir::Pred::source(),
                            _ => false,
                        }
                }))
            && (intervening_if.iter()).all(kir::source_free_condition)
            && !pattern.any(|one| one.asks().any(|cond| !kir::source_free_condition(&cond)))
            && self.chapter.is_none()
            && self.modal.is_none()
            && match self.program.instructions.as_slice() {
                [Instruction::Kernel { node, .. }] => moves_own_card(node),
                [
                    Instruction::Kernel { node: pay, .. },
                    Instruction::Kernel { node: moved, .. },
                ] if matches!(pay.bought(moved), Some((pay, true, paid))
                        if pay.price.sole().is_some_and(|cost| cost.mana.is_some()
                            || matches!(cost.terms[..], [kir::CostTerm::Life(_)]))
                            && moves_source(paid) && unpaid_moves_source(moved)) =>
                {
                    true
                }
                [
                    Instruction::Kernel { node: discard, .. },
                    Instruction::Kernel { node: moved, .. },
                ] if discard_moves_source(discard, moved) => true,
                instructions => moves_card(instructions),
            }
    }
}

/// CR 118.12: "Otherwise, [move this card]", where it is printed.
fn unpaid_moves_source(moved: &kir::Node) -> bool {
    match moved.unnamed() {
        kir::Node::If { otherwise, .. } => otherwise.as_deref().is_none_or(moves_source),
        _ => false,
    }
}

/// CR 118.12, 608.2c: "you may discard ... If you do, [move this card]".
fn discard_moves_source(discard: &kir::Node, moved: &kir::Node) -> bool {
    let kir::Node::If {
        condition:
            kir::Cond::Past {
                of: kir::Past::Step { id },
                is: kir::StepDecision::Accepted,
            },
        then,
        otherwise: None,
    } = moved
    else {
        return false;
    };
    discard.kept() == Some(*id)
        && matches!(discard.unnamed(), kir::Node::Optional { chooser, node, up_to: false }
            if chooser.is_you()
                && matches!(node.verb(), Some(kir::Verb::Discard { player, .. }) if player.is_you()))
        && moves_source(then)
}

/// CR 400.7: the move of this ability's own card, optionally ("you may").
fn moves_own_card(node: &kir::Node) -> bool {
    let first = |node: &kir::Node| match node {
        // CR 608.2c, 701.3a: "return this card ..., then attach it to".
        kir::Node::Seq(steps) => matches!(&steps[..], [moved, attached]
            if moves_source(moved) && matches!(attached.verb(), Some(kir::Verb::Attach { .. }))),
        node => moves_source(node),
    };
    first(node) || matches!(node, kir::Node::Optional { node, .. } if first(node))
}

/// Moves this ability's own card, or offers to cast it (CR 608.2g).
fn moves_source(node: &kir::Node) -> bool {
    match node.verb() {
        Some(kir::Verb::Move { what, .. }) => *what == kir::SetExpr::source(),
        Some(kir::Verb::Play { permit }) => permit.cards == kir::SetExpr::source(),
        _ => false,
    }
}
