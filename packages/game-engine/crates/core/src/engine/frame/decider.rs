//! Who decides at the suspended frame.
//!
//! Exactly one player can owe a decision, and the frame alone selects the
//! one request generator that can produce it. Each viewer's decision token is
//! keyed by the revision and the numeric kind returned here; the kinds are
//! part of each viewer's stored knowledge and never change meaning.
use super::*;

/// The player who owes the pending decision and the kind of its token key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decider {
    pub player: PlayerId,
    pub reason: Reason<Rules>,
}

impl Frame {
    /// The decider at this frame for `game`, whose suspended frame it is.
    /// Every variant is named: a new frame must say who decides at it.
    pub fn decider(&self, game: &RulesTxn) -> Result<Option<Decider>, RuleError> {
        if game.state.rules.pending.is_some() || !game.state.rules.pending_concessions.is_empty() {
            return Ok(None);
        }
        // Priority is frequent and has no conditional chooser. Publishing its
        // token precedes enumerating actions against the committed visible rows.
        if matches!(self, Frame::Priority) {
            return Ok(Some(Decider {
                player: game.state.rules.priority,
                reason: Reason::Priority,
            }));
        }
        if matches!(self, Frame::TriggerOrder { .. }) {
            return Ok(game.trigger_order_player().map(|player| Decider {
                player,
                reason: Reason::OrderTriggers,
            }));
        }
        Ok(game.frame_decision()?.map(|decision| Decider {
            player: decision.player,
            reason: decision.reason,
        }))
    }

    /// CR 101.4, 608.2d: whether other seats are told this frame awaits its
    /// decider. Every variant is named, so a frame whose existence is hidden
    /// must say so here.
    pub fn announces_decider(&self) -> bool {
        match self {
            // CR 702.94a: the offer exists only when the drawn card has miracle.
            Frame::RevealAsDrawn { .. } => false,
            // CR 117.1: the view's `priority` names this player.
            Frame::Priority => false,
            Frame::BattlefieldEntry { .. }
            | Frame::LinkedReturn { .. }
            | Frame::ReplacementOrder { .. }
            | Frame::Kernel { .. }
            | Frame::SettleBatch { .. }
            | Frame::ManaSourceChoice { .. }
            | Frame::LegendRule { .. }
            | Frame::AdditionalCosts { .. }
            | Frame::ChooseModes { .. }
            | Frame::AnnounceX { .. }
            | Frame::AnnounceCounterRemoval { .. }
            | Frame::HybridCost { .. }
            | Frame::SacrificeCost { .. }
            | Frame::ChosenObjectCost { .. }
            | Frame::ResolutionPayment { .. }
            | Frame::SpecialAction { .. }
            | Frame::DeclarationPayment { .. }
            | Frame::ManaAbility { .. }
            | Frame::ManaTrigger { .. }
            | Frame::Setup
            | Frame::CounterPlacement { .. }
            | Frame::TriggerOrder { .. }
            | Frame::TriggerTargets { .. }
            | Frame::TriggerDivide { .. }
            | Frame::EntityTargets { .. }
            | Frame::Divide { .. }
            | Frame::StackTargets { .. }
            | Frame::PlayerTargets { .. }
            | Frame::SpendMana { .. }
            | Frame::ResolutionChoice { .. }
            | Frame::CommanderReturn { .. }
            | Frame::Attackers
            | Frame::Blockers { .. }
            | Frame::Damage
            | Frame::DamageChoice { .. }
            | Frame::Discard { .. }
            | Frame::CleanupClear
            | Frame::Stabilize { .. }
            | Frame::Draw
            | Frame::TurnDraw { .. }
            | Frame::UntapStep { .. }
            | Frame::Transition
            | Frame::EnterStep
            | Frame::Targets { .. }
            | Frame::Mana { .. }
            | Frame::Payment { .. }
            | Frame::Resolve { .. }
            | Frame::Fault { .. }
            | Frame::Finished { .. } => true,
        }
    }

    /// CR 601.2g-h, 602.2b, 605.3a, 118.12: whether the decision at this
    /// frame is part of paying a cost. Read from the frame kind and stage
    /// only, never its staged payment or picks. A mana ability pays for the
    /// frame it resumes, so one activated at priority pays nothing. Every
    /// variant is named.
    pub fn pays_cost(&self, frames: &[Frame]) -> bool {
        match self {
            Frame::ManaAbility { .. }
            | Frame::ManaSourceChoice { .. }
            | Frame::ManaTrigger { .. } => self
                .parent()
                .and_then(|link| frames.get(link.0))
                .is_some_and(|resumed| resumed.pays_cost(frames)),
            // CR 118.12: an "unless pays" offer is answered by paying.
            Frame::Kernel { task } => task.asks_payment(),
            Frame::ResolutionPayment { .. }
            | Frame::Mana { .. }
            | Frame::SpendMana { .. }
            | Frame::Payment { .. }
            | Frame::SacrificeCost { .. }
            | Frame::ChosenObjectCost { .. }
            | Frame::SpecialAction { .. }
            | Frame::DeclarationPayment { .. } => true,
            // CR 601.2b: announcing a cost is not paying it.
            Frame::AdditionalCosts { .. }
            | Frame::ChooseModes { .. }
            | Frame::AnnounceX { .. }
            | Frame::AnnounceCounterRemoval { .. }
            | Frame::HybridCost { .. }
            | Frame::BattlefieldEntry { .. }
            | Frame::LinkedReturn { .. }
            | Frame::ReplacementOrder { .. }
            | Frame::SettleBatch { .. }
            | Frame::LegendRule { .. }
            | Frame::RevealAsDrawn { .. }
            | Frame::Setup
            | Frame::CounterPlacement { .. }
            | Frame::TriggerOrder { .. }
            | Frame::TriggerTargets { .. }
            | Frame::TriggerDivide { .. }
            | Frame::EntityTargets { .. }
            | Frame::Divide { .. }
            | Frame::StackTargets { .. }
            | Frame::PlayerTargets { .. }
            | Frame::ResolutionChoice { .. }
            | Frame::CommanderReturn { .. }
            | Frame::Attackers
            | Frame::Blockers { .. }
            | Frame::Damage
            | Frame::DamageChoice { .. }
            | Frame::Discard { .. }
            | Frame::CleanupClear
            | Frame::Stabilize { .. }
            | Frame::Draw
            | Frame::TurnDraw { .. }
            | Frame::UntapStep { .. }
            | Frame::Priority
            | Frame::Transition
            | Frame::EnterStep
            | Frame::Targets { .. }
            | Frame::Resolve { .. }
            | Frame::Fault { .. }
            | Frame::Finished { .. } => false,
        }
    }
}
