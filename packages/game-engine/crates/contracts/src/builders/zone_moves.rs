//! Off-battlefield self-moving ability checks (CR 113.6m, 400.7).
use crate::{
    ActivatedAbility, FunctioningZone, Instruction, TriggerCondition, TriggeredAbility, kir,
};

impl ActivatedAbility {
    /// CR 113.6m, 400.7: a graveyard or hand ability whose
    /// effect moves this card out of that zone, optionally ("you may"), and
    /// reads nothing of it afterward but the object it became, in lasting
    /// effects and a delayed exile (CR 702.84a's unearth). From a graveyard, its cost may also be
    /// energy, or permanents its owner chooses beside any mana (CR 601.2h).
    /// The card stays in its zone until the ability resolves.
    pub fn moves_own_zone_card(&self) -> bool {
        matches!(
            self.functioning_zone,
            FunctioningZone::Graveyard | FunctioningZone::Hand
        ) && (self.cost.mana_only().is_some()
            || self.functioning_zone == FunctioningZone::Graveyard
                && (self.cost.0.len() == 1 && self.cost.energy().is_some()
                    || self.cost.takes_chosen_permanents()))
            && self.modal.is_none()
            && self.program.targets.is_empty()
            && match self.program.instructions.as_slice() {
                [Instruction::Kernel { node, .. }] => moves_own_card(node),
                [
                    range @ ..,
                    Instruction::Kernel {
                        node: kir::Node::Delayed { take, .. },
                        ..
                    },
                ] => range
                    .first()
                    .is_some_and(|Instruction::Kernel { node, source_block }| {
                        moves_source(node)
                            && matches!(take.as_slice(), [take]
                                if take.kept().map(|(_, of)| of) == node.kept())
                            && node.kept().is_some()
                            && Instruction::captures_battlefield_move(range, *source_block)
                    }),
                _ => false,
            }
    }
}

impl TriggeredAbility {
    /// CR 113.6m, 603.3a, 400.7: a trigger whose effect only moves this card
    /// out of its graveyard, optionally after a mana payment or a discard,
    /// functions from that graveyard unless its event put the card there or
    /// reads it leaving the battlefield. CR 603.10a: another object's death
    /// looks back to a card already in the graveyard. Its condition reads
    /// nothing of the card.
    pub fn moves_own_graveyard_card(&self) -> bool {
        let TriggerCondition::Event {
            pattern,
            intervening_if,
            match_if,
            ..
        } = &self.condition
        else {
            return false;
        };
        self.functioning_zone == FunctioningZone::Graveyard
            && pattern.functioning_zone() == Some(FunctioningZone::Battlefield)
            && (!pattern.looks_back()
                || matches!(pattern, kir::EventPattern::Dies { object }
                    if kir::excludes_source(object)))
            && intervening_if
                .as_ref()
                .is_none_or(kir::source_free_condition)
            && match_if.is_none()
            && self.chapter.is_none()
            && self.modal.is_none()
            && self.program.targets.is_empty()
            && match self.program.instructions.as_slice() {
                [Instruction::Kernel { node, .. }] => {
                    moves_own_card(node)
                        || matches!(node, kir::Node::IfPays {
                            payment: kir::ResolutionCost::Mana { .. }, node, ..
                        } if moves_source(node))
                }
                [
                    Instruction::Kernel { node: discard, .. },
                    Instruction::Kernel { node: moved, .. },
                ] => discard_moves_source(discard, moved),
                _ => false,
            }
    }
}

/// CR 118.12, 608.2c: "you may discard ... If you do, [move this card]".
fn discard_moves_source(discard: &kir::Node, moved: &kir::Node) -> bool {
    let kir::Node::If {
        condition:
            kir::Cond::Past {
                of: kir::Past::Kept { id },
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
    moves_source(node) || matches!(node, kir::Node::Optional { node, .. } if moves_source(node))
}

/// Moves this ability's own card, or offers to cast it (CR 608.2g).
fn moves_source(node: &kir::Node) -> bool {
    matches!(
        node.verb(),
        Some(
            kir::Verb::Move {
                what: kir::SetExpr::One {
                    object: kir::Ref::Source
                },
                ..
            } | kir::Verb::Play {
                what: kir::SetExpr::One {
                    object: kir::Ref::Source
                },
                ..
            }
        )
    )
}
