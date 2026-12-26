//! Check an evaluated verb's slots and quantity after the shared scope and
//! sort walk; its family audits the rest.
use super::*;

impl Walk<'_, '_> {
    pub(super) fn check_signature(
        &self,
        signature: &'static VerbSignature,
        operands: Evaluated<'_>,
    ) -> Result<(), KirError> {
        for (slot, class) in operands.classes(signature) {
            slot.check_class(class)?;
        }
        if let Some(amount) = operands.amount() {
            let read = if signature.verb == EvaluatedVerb::SetLife {
                Read::SIGNED
            } else {
                Read::QUANTITY
            };
            self.counts(read, amount)?;
        }
        Ok(())
    }

    /// A player and amount evaluated verb (`Evaluated::PlayerAmount`).
    pub(super) fn audit_player_amount(
        &self,
        verb: EvaluatedVerb,
        player: &PlayerExpr,
        amount: &Amount,
    ) -> Result<Tiers, KirError> {
        self.names(player)?;
        // CR 121.2: the old lowering emitted two single draws for a fixed
        // count of two. The sequence still commits each attempt on its own.
        if let Some(fixed) = amount.as_fixed() {
            let target = self.any_player_target(player)?;
            match verb {
                EvaluatedVerb::Draw if amount.is_reviewed_fixed_draw() => {
                    if player.is_you() {
                        return Ok(Tiers::ALL);
                    }
                    if target {
                        return Ok(Tiers::HOSTING);
                    }
                }
                EvaluatedVerb::GainLife | EvaluatedVerb::LoseLife if *fixed > Quantity::zero() => {
                    if player.is_you() {
                        return Ok(Tiers::ALL);
                    }
                    if target {
                        return Ok(Tiers::ALL);
                    }
                }
                _ => {}
            }
        }
        Ok(Tiers::EXECUTES)
    }
}
