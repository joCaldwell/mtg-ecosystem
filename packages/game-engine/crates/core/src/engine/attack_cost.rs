//! Costs to attack (CR 508.1d, 508.1f-k): a static "can't attack you unless
//! their controller pays [cost] for each creature ..." charges the attacking
//! player once per affected creature attacking a named defender.
//!
//! The declaration's total is determined from the chosen attacks and locked
//! in (CR 508.1h). The chosen creatures without vigilance are already tapped
//! (CR 508.1f), so they pay no tap cost while the player activates mana
//! abilities (CR 508.1i) and spends mana (CR 508.1j). Each chosen creature
//! still controlled by the player then becomes an attacker (CR 508.1k). A
//! declaration the player can't pay is illegal and the game returns to the
//! declaration (CR 508.1, 733.1): reversible mana activations are undone
//! when the player asks, and the player declares again.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::StaticRule;

/// One chosen attack: the creature, the defending player, and the
/// planeswalker it attacks, if any (CR 508.1b).
pub type ChosenAttack = (ObjectId, PlayerId, Option<ObjectId>);

/// The stage of paying a declaration's cost to attack.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttackPaymentStage {
    /// Mana abilities may be activated (CR 508.1i).
    Mana,
    Spend,
}

/// CR 508.1h-j: the active player's locked-in cost for `attacks`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AttackPayment {
    pub player: PlayerId,
    pub attacks: Vec<ChosenAttack>,
    pub cost: ManaCost,
    pub stage: AttackPaymentStage,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) receipts: Vec<ManaActivationUndo>,
}

/// CR 106.6, 508.1j: a cost to attack is paid by no spell or ability, so it
/// spends mana as a resolution payment does.
const ATTACK_USE: payments::ManaUse = payments::ManaUse::Resolution;

fn is_free(cost: &ManaCost) -> bool {
    cost.generic == Quantity::zero() && cost.colored.is_empty()
}

impl RulesTxn {
    /// CR 508.1h: the total cost to attack with `attacks`.
    pub(super) fn attack_cost(&self, attacks: &[ChosenAttack]) -> Result<ManaCost, String> {
        let mut total = ManaCost {
            generic: Quantity::zero(),
            colored: vec![],
        };
        for &(attacker, defender, planeswalker) in attacks {
            self.add_attack_cost(&mut total, attacker, defender, planeswalker.is_some())?;
        }
        Ok(total)
    }

    /// CR 508.1h: each live attack cost charges its mana (times its
    /// multiplier, read now) for `attacker` attacking `defender`, or a
    /// planeswalker that player controls when the rule names planeswalkers.
    fn add_attack_cost(
        &self,
        total: &mut ManaCost,
        attacker: ObjectId,
        defender: PlayerId,
        planeswalker: bool,
    ) -> Result<(), String> {
        for (source, rule) in self.static_declaration_rules()? {
            let StaticRule::AttackCost {
                affects,
                defender: who,
                planeswalkers,
                mana,
                multiplier,
            } = rule
            else {
                continue;
            };
            if (planeswalker && !planeswalkers)
                || !self.static_player(who, source.controller, defender)
                || !self.declaration_scope(affects, source, attacker)?
            {
                continue;
            }
            let mut each = mana.clone();
            if let Some(amount) = multiplier {
                let n = self
                    .cost_amount(source, amount)?
                    .ok_or("invalid attack cost multiplier")?;
                each.generic.multiply(&n);
            }
            total.generic.add(&each.generic);
            total.colored.extend(each.colored);
        }
        Ok(())
    }

    /// CR 508.1d: whether attacking `defender` (or a planeswalker it
    /// controls) with `attacker` costs nothing, so a requirement obliges it.
    pub(super) fn attack_is_free(
        &self,
        attacker: ObjectId,
        defender: PlayerId,
        planeswalker: bool,
    ) -> Result<bool, String> {
        let mut total = ManaCost {
            generic: Quantity::zero(),
            colored: vec![],
        };
        self.add_attack_cost(&mut total, attacker, defender, planeswalker)?;
        Ok(is_free(&total))
    }

    /// The chosen attacks an attack declaration's answer names.
    pub(super) fn attack_declarations(
        &self,
        input: &PendingInput,
    ) -> Result<Vec<ChosenAttack>, String> {
        input
            .declarations()?
            .into_iter()
            .map(|(subject, target)| match target {
                Candidate::Player { player } => Ok((subject, *player, None)),
                Candidate::Object { object } => {
                    Ok((subject, self.current(*object)?.controller, Some(*object)))
                }
                _ => Err("invalid combat target".to_owned()),
            })
            .collect()
    }

    /// CR 508.1h: quote the cost to attack with the declaration `answer`
    /// would make, for the player declaring attackers. The quote is the
    /// engine's own total, so a policy can decline attacks it can't pay.
    pub fn quote_attack_cost(&self, viewer: PlayerId, answer: &Answer) -> Result<ManaCost, String> {
        if !matches!(self.state.rules.frame, Frame::Attackers)
            || self.combat_decision_player() != Some(viewer)
        {
            return Err("no attack declaration to quote".into());
        }
        let decision = self
            .combat_request()?
            .ok_or("no attack declaration to quote")?;
        let input = PendingInput {
            input: AcceptedInput {
                decision_id: decision.id,
                player: viewer,
                answer: answer.clone(),
            },
            decision,
        };
        let attacks = self.attack_declarations(&input)?;
        self.validate_attacks(viewer, &attacks)?;
        self.attack_cost(&attacks)
    }

    /// CR 508.1h-k: declare `attacks`, first locking in and paying their
    /// cost when they have one.
    pub(super) fn declare_attacks(
        &mut self,
        player: PlayerId,
        attacks: Vec<ChosenAttack>,
    ) -> Result<(), String> {
        let cost = self.attack_cost(&attacks)?;
        if is_free(&cost) {
            self.commit(
                ProposedEvent::DeclareAttackers { attacks },
                BatchCause::Combat,
            )?;
            return self.grant_turn_priority();
        }
        self.rules_mut().frame = Frame::AttackPayment {
            payment: AttackPayment {
                player,
                attacks,
                cost,
                stage: AttackPaymentStage::Mana,
                receipts: vec![],
            },
        };
        Ok(())
    }

    /// CR 508.1f: a chosen attacker without vigilance is tapped while its
    /// declaration's cost is paid, so it pays no tap cost.
    pub(super) fn tapped_for_costs(&self, object: &Object) -> bool {
        object.tapped
            || matches!(&self.state.rules.frame, Frame::AttackPayment { payment }
                if payment.attacks.iter().any(|(attacker, _, _)| *attacker == object.id)
                    && !self
                        .has_keyword(object.id, KeywordAbility::Vigilance)
                        .unwrap_or(false))
    }

    pub(super) fn attack_payment_request(
        &self,
        payment: &AttackPayment,
    ) -> Result<Decision<Rules>, String> {
        self.payment_decision(
            payment.player,
            payment.cost.clone(),
            None,
            payment.stage == AttackPaymentStage::Mana,
            ATTACK_USE,
        )
    }

    /// CR 508.1, 733.1: an unpaid declaration is illegal; the game returns
    /// to the declaration. Mana activations are reversed where they can be
    /// when `undo` asks for it.
    fn abandon_attack_payment(
        &mut self,
        payment: &AttackPayment,
        undo: bool,
    ) -> Result<(), String> {
        if undo && self.is_live(payment.player) {
            self.undo_mana_receipts(payment.player, &payment.receipts)?;
        }
        self.rules_mut().frame = Frame::Attackers;
        if self.state.rules.active.is_none() {
            self.grant_turn_priority()?;
        }
        Ok(())
    }

    pub(super) fn attack_payment_step(&mut self, mut payment: AttackPayment) -> Result<(), String> {
        let input = self
            .rules_mut()
            .pending
            .take()
            .ok_or("missing attack payment input")?;
        if input.player != payment.player {
            return Err("attack payment input from another player".into());
        }
        match (&input.answer, payment.stage) {
            (
                Answer::Pay {
                    pay: PayAnswer::Activate { source },
                },
                AttackPaymentStage::Mana,
            ) => {
                let object = input.mana_source(*source)?;
                return self.begin_payment_mana(&input, object, Frame::AttackPayment { payment });
            }
            (
                Answer::Pay {
                    pay: PayAnswer::Finish { undo_on_failure },
                },
                AttackPaymentStage::Mana,
            ) => {
                if !self.can_pay_for(payment.player, &payment.cost, ATTACK_USE)? {
                    return self.abandon_attack_payment(&payment, *undo_on_failure);
                }
                payment.stage = AttackPaymentStage::Spend;
            }
            (Answer::Pay { pay }, AttackPaymentStage::Spend) => {
                let (unrestricted, restricted) =
                    pay.spending().ok_or("expected mana allocation")?;
                self.validate_spending(
                    payment.player,
                    &payment.cost,
                    ATTACK_USE,
                    unrestricted,
                    restricted,
                )?;
                // CR 508.1k: each chosen creature still controlled by the
                // player becomes an attacking creature.
                let attacks = payment
                    .attacks
                    .iter()
                    .copied()
                    .filter(|&(attacker, _, _)| {
                        self.current(attacker).is_ok_and(|o| {
                            o.present_on_battlefield() && o.controller == payment.player
                        })
                    })
                    .collect();
                self.rules_mut().frame = Frame::Attackers;
                self.commit_batch(
                    BatchCause::Combat,
                    EventGroup::Ordered {
                        children: vec![
                            EventGroup::Occurrence {
                                proposed: ProposedEvent::PayManaSelected {
                                    player: payment.player,
                                    cost: payment.cost.clone(),
                                    spending: unrestricted.clone(),
                                    restricted: restricted.to_vec(),
                                },
                            },
                            EventGroup::Occurrence {
                                proposed: ProposedEvent::DeclareAttackers { attacks },
                            },
                        ],
                    },
                )?;
                return self.grant_turn_priority();
            }
            _ => return Err("attack payment input invariant".into()),
        }
        self.rules_mut().frame = Frame::AttackPayment { payment };
        Ok(())
    }

    /// Snapshot invariant: the payment is the active player's locked-in
    /// cost for a nonempty declaration.
    pub(crate) fn validate_attack_payment(&self, payment: &AttackPayment) -> Result<(), String> {
        if payment.player.0 >= 4
            || self.state.rules.active != Some(payment.player)
            || self.state.rules.turn.step != TurnStep::DeclareAttackers
            || payment.attacks.is_empty()
            || is_free(&payment.cost)
            || payment.cost.generic.is_negative()
            || payment.receipts.iter().any(|r| r.player != payment.player)
            || (payment.stage == AttackPaymentStage::Spend
                && !self.can_pay_for(payment.player, &payment.cost, ATTACK_USE)?)
        {
            return Err("attack payment invariant".into());
        }
        self.validate_mana_receipt_conditions(&payment.receipts)
    }

    /// A departure of the attacking player during the payment (a
    /// concession) abandons the declaration (CR 800.4a).
    pub(super) fn revalidate_attack_payment_departure(&mut self) -> Result<(), String> {
        let Frame::AttackPayment { payment } = &self.state.rules.frame else {
            return Ok(());
        };
        if self.is_live(payment.player) {
            return Ok(());
        }
        let payment = payment.clone();
        self.rules_mut().pending = None;
        self.abandon_attack_payment(&payment, false)
    }
}
