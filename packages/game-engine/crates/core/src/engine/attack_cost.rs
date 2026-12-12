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
//! declaration (CR 508.1, 734.1): reversible mana activations are undone
//! when the player asks, and the player declares again.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::{StaticEffect, StaticRule};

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
    pub(super) declaration_taps: Vec<ObjectId>,
    pub cost: ManaCost,
    pub stage: AttackPaymentStage,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) receipts: Vec<ManaActivationReceipt>,
}

/// CR 106.6, 508.1j: a cost to attack is paid by no spell or ability, so it
/// spends mana as a resolution payment does. The locked total keeps no
/// symbols, so mana spendable only on {X} costs is refused here even for a
/// tax printed as {X} (CR 107.3).
const ATTACK_USE: payments::ManaUse = payments::ManaUse::Resolution { x_cost: false };

fn is_free(cost: &ManaCost) -> bool {
    cost.generic == Quantity::zero() && cost.colored.is_empty()
}

impl RulesTxn {
    // CR 508.1f–i: price the declaration against its tapped state. The
    // quote applies no occurrences to the live ledger.
    #[inline]
    fn attack_cost_after_taps(
        &self,
        attacks: impl IntoIterator<Item = (ObjectId, PlayerId, bool)>,
        taps: &[ObjectId],
    ) -> Result<ManaCost, String> {
        attack_cost_after_taps(self, attacks, taps)
    }

    /// CR 508.1f, 702.20b: choose the cohort before applying any of its taps.
    #[inline]
    fn declaration_taps(
        &self,
        attackers: impl IntoIterator<Item = ObjectId>,
    ) -> Result<Vec<ObjectId>, String> {
        declaration_taps(self, attackers)
    }

    #[inline]
    fn apply_declaration_taps(&mut self, taps: &[ObjectId]) -> Result<(), String> {
        apply_declaration_taps(self, taps)
    }

    /// CR 508.1h: each live attack cost charges its mana (times its
    /// multiplier, read now) for `attacker` attacking `defender`, or a
    /// planeswalker that player controls when the rule names planeswalkers.
    #[inline]
    fn add_attack_cost(
        &self,
        total: &mut ManaCost,
        attacker: ObjectId,
        defender: PlayerId,
        planeswalker: bool,
    ) -> Result<(), String> {
        add_attack_cost(self, total, attacker, defender, planeswalker)
    }

    /// CR 508.1d: whether attacking `defender` (or a planeswalker it
    /// controls) with `attacker` costs nothing, so a requirement obliges it.
    #[inline]
    pub(super) fn attack_is_free(
        &self,
        attacker: ObjectId,
        defender: PlayerId,
        planeswalker: bool,
    ) -> Result<bool, String> {
        attack_is_free(self, attacker, defender, planeswalker)
    }

    /// The chosen attacks an attack declaration's answer names.
    #[inline]
    pub(super) fn attack_declarations(
        &self,
        input: &PendingInput,
    ) -> Result<Vec<ChosenAttack>, String> {
        attack_declarations(self, input)
    }

    /// CR 508.1h: quote the cost to attack with the declaration `answer`
    /// would make, for the player declaring attackers. The quote is the
    /// engine's own total, so a policy can decline attacks it can't pay.
    #[inline]
    pub fn quote_attack_cost(&self, viewer: PlayerId, answer: &Answer) -> Result<ManaCost, String> {
        quote_attack_cost(self, viewer, answer)
    }

    #[inline]
    fn lock_attack_cost(
        &self,
        attacks: &[ChosenAttack],
        taps: &[ObjectId],
    ) -> Result<ManaCost, String> {
        lock_attack_cost(self, attacks, taps)
    }

    /// CR 508.1h-k: declare `attacks`, first locking in and paying their
    /// cost when they have one.
    #[inline]
    pub(super) fn declare_attacks(
        &mut self,
        player: PlayerId,
        attacks: Vec<ChosenAttack>,
    ) -> Result<(), String> {
        declare_attacks(self, player, attacks)
    }

    #[inline]
    fn surviving_attacks(&self, payment: &AttackPayment) -> Result<Vec<ChosenAttack>, String> {
        surviving_attacks(self, payment)
    }

    #[inline]
    pub(super) fn confirm_attack_declaration(
        &mut self,
        attacks: &[ChosenAttack],
    ) -> Result<(), String> {
        confirm_attack_declaration(self, attacks)
    }

    #[inline]
    pub(super) fn declaration_tap_recorded(&self, object: ObjectId) -> bool {
        declaration_tap_recorded(self, object)
    }

    /// CR 734.1: an abandoned declaration undoes its own taps without
    /// creating untap occurrences. Retained mana has its own undo authority.
    #[inline]
    pub(super) fn undo_declaration_taps(&mut self) -> Result<(), String> {
        undo_declaration_taps(self)
    }

    #[inline]
    pub(super) fn attack_payment_request(
        &self,
        payment: &AttackPayment,
    ) -> Result<Decision<Rules>, String> {
        attack_payment_request(self, payment)
    }

    /// CR 508.1, 734.1: an unpaid declaration is illegal; the game returns
    /// to the declaration. Mana activations are reversed where they can be
    /// when `undo` asks for it.
    #[inline]
    fn abandon_attack_payment(
        &mut self,
        payment: &AttackPayment,
        undo: bool,
    ) -> Result<(), String> {
        abandon_attack_payment(self, payment, undo)
    }

    #[inline]
    pub(super) fn attack_payment_step(&mut self, payment: AttackPayment) -> Result<(), String> {
        attack_payment_step(self, payment)
    }

    /// Snapshot invariant: the payment is the active player's locked-in
    /// cost for a nonempty declaration.
    #[inline]
    pub(crate) fn validate_attack_payment(&self, payment: &AttackPayment) -> Result<(), String> {
        validate_attack_payment(self, payment)
    }

    /// A departure of the attacking player during the payment (a
    /// concession) abandons the declaration (CR 800.4a).
    #[inline]
    pub(super) fn revalidate_attack_payment_departure(&mut self) -> Result<(), String> {
        revalidate_attack_payment_departure(self)
    }
}

fn attack_cost_after_taps(
    txn: &RulesTxn,
    attacks: impl IntoIterator<Item = (ObjectId, PlayerId, bool)>,
    taps: &[ObjectId],
) -> Result<ManaCost, String> {
    let mut total = ManaCost {
        generic: Quantity::zero(),
        colored: vec![],
    };
    // A tap can turn on a tax's conditions or reveal a suppressed
    // ability. Only the absence of any candidate ability skips pricing.
    if !txn.indexed_battlefield_statics(None).any(|(_, _, effect)| {
        matches!(
            effect,
            StaticEffect::Rule {
                rule: StaticRule::AttackCost { .. },
                ..
            }
        )
    }) {
        return Ok(total);
    }
    let mut quote;
    let state = if taps.is_empty() {
        txn
    } else {
        quote = txn.fork();
        quote.apply_declaration_taps(taps)?;
        &quote
    };
    for (attacker, defender, planeswalker) in attacks {
        state.add_attack_cost(&mut total, attacker, defender, planeswalker)?;
    }
    Ok(total)
}
fn declaration_taps(
    txn: &RulesTxn,
    attackers: impl IntoIterator<Item = ObjectId>,
) -> Result<Vec<ObjectId>, String> {
    let mut taps = Vec::new();
    for object in attackers {
        if !txn.has_keyword(object, KeywordAbility::Vigilance)? {
            taps.push(object);
        }
    }
    Ok(taps)
}
fn apply_declaration_taps(txn: &mut RulesTxn, taps: &[ObjectId]) -> Result<(), String> {
    for &object in taps {
        txn.apply_occurrence(&ProposedEvent::Tap { object })?;
    }
    Ok(())
}
fn add_attack_cost(
    txn: &RulesTxn,
    total: &mut ManaCost,
    attacker: ObjectId,
    defender: PlayerId,
    planeswalker: bool,
) -> Result<(), String> {
    for (source, rule) in
        txn.static_declaration_rules(|r| matches!(r, StaticRule::AttackCost { .. }))?
    {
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
            || !txn.static_player(who, source.controller, defender)
            || !txn.declaration_scope(affects, source, attacker)?
        {
            continue;
        }
        let mut each = mana.clone();
        if let Some(amount) = multiplier {
            let n = txn
                .cost_amount(source, amount)?
                .ok_or("invalid attack cost multiplier")?;
            each = each.times(&n)?;
        }
        total.generic.add(&each.generic);
        total.colored.extend(each.colored);
    }
    Ok(())
}
fn attack_is_free(
    txn: &RulesTxn,
    attacker: ObjectId,
    defender: PlayerId,
    planeswalker: bool,
) -> Result<bool, String> {
    let taps = txn.declaration_taps([attacker])?;
    let cost = txn.attack_cost_after_taps([(attacker, defender, planeswalker)], &taps)?;
    Ok(is_free(&cost))
}
fn attack_declarations(txn: &RulesTxn, input: &PendingInput) -> Result<Vec<ChosenAttack>, String> {
    input
        .declarations()?
        .into_iter()
        .map(|(subject, target)| match target {
            Candidate::Player { player } => Ok((subject, *player, None)),
            Candidate::Object { object } => {
                Ok((subject, txn.current(*object)?.controller, Some(*object)))
            }
            _ => Err("invalid combat target".to_owned()),
        })
        .collect()
}
fn quote_attack_cost(
    txn: &RulesTxn,
    viewer: PlayerId,
    answer: &Answer,
) -> Result<ManaCost, String> {
    if !matches!(txn.state.rules.frame, Frame::Attackers)
        || txn.combat_decision_player() != Some(viewer)
    {
        return Err("no attack declaration to quote".into());
    }
    let decision = txn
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
    let attacks = txn.attack_declarations(&input)?;
    txn.validate_attacks(viewer, &attacks)?;
    txn.lock_attack_cost(
        &attacks,
        &txn.declaration_taps(attacks.iter().map(|a| a.0))?,
    )
}
fn lock_attack_cost(
    txn: &RulesTxn,
    attacks: &[ChosenAttack],
    taps: &[ObjectId],
) -> Result<ManaCost, String> {
    txn.attack_cost_after_taps(attacks.iter().map(|&(a, d, pw)| (a, d, pw.is_some())), taps)
}
fn declare_attacks(
    txn: &mut RulesTxn,
    player: PlayerId,
    attacks: Vec<ChosenAttack>,
) -> Result<(), String> {
    txn.validate_attacks(player, &attacks)?;
    // CR 508.1d: the complete answer already passed the attack shape's
    // exact requirement check. A cost quote can be for a partial answer.
    let declaration_taps = txn.declaration_taps(attacks.iter().map(|a| a.0))?;
    let cost = txn.lock_attack_cost(&attacks, &declaration_taps)?;
    let free = is_free(&cost);
    let immediate_attacks = free.then(|| attacks.clone());
    if !free {
        // The taps are visible to every nested mana choice and ordinary
        // tap check (CR 302.6). Publish their occurrence evidence with
        // the completed declaration, so an illegal action leaves none.
        txn.apply_declaration_taps(&declaration_taps)?;
    }
    txn.rules_mut().frame = Frame::AttackPayment {
        payment: AttackPayment {
            player,
            attacks,
            declaration_taps,
            cost,
            stage: if free {
                AttackPaymentStage::Spend
            } else {
                AttackPaymentStage::Mana
            },
            receipts: vec![],
        },
    };
    if let Some(attacks) = immediate_attacks {
        txn.commit(
            ProposedEvent::DeclareAttackers { attacks },
            BatchCause::Combat,
        )?;
        return txn.grant_turn_priority();
    }
    Ok(())
}
fn surviving_attacks(txn: &RulesTxn, payment: &AttackPayment) -> Result<Vec<ChosenAttack>, String> {
    let mut attacks = Vec::new();
    for &(attacker, defender, planeswalker) in &payment.attacks {
        // CR 508.1k and 506.4: keep chosen creatures still present and
        // controlled by the active player. Read readiness only at 508.1a.
        if txn.is_battlefield_creature(attacker)?
            && txn.current(attacker)?.controller == payment.player
        {
            attacks.push((attacker, defender, planeswalker));
        }
    }
    Ok(attacks)
}
fn confirm_attack_declaration(txn: &mut RulesTxn, attacks: &[ChosenAttack]) -> Result<(), String> {
    let Frame::AttackPayment { payment } = &txn.state.rules.frame else {
        return Err("missing locked attack declaration".into());
    };
    if payment.stage != AttackPaymentStage::Spend
        || txn.state.rules.active != Some(payment.player)
        || txn.surviving_attacks(payment)? != attacks
    {
        return Err("invalid locked attack declaration".into());
    }
    // A free declaration settles in the same step. Apply its taps in
    // the occurrence so the pre-event view keeps the original state.
    if is_free(&payment.cost) {
        txn.apply_declaration_taps(&payment.declaration_taps.clone())?;
    }
    Ok(())
}
fn declaration_tap_recorded(txn: &RulesTxn, object: ObjectId) -> bool {
    matches!(&txn.state.rules.frame, Frame::AttackPayment { payment }
            if payment.declaration_taps.contains(&object))
}
fn undo_declaration_taps(txn: &mut RulesTxn) -> Result<(), String> {
    let Frame::AttackPayment { payment } = txn.underlying_mana_frame(&txn.state.rules.frame)?
    else {
        return Ok(());
    };
    let taps = payment.declaration_taps.clone();
    for id in taps {
        if let Some(object) = txn.rules_mut().objects.get_mut(&id.card)
            && object.id == id
            && object.zone == Zone::Battlefield
        {
            object.tapped = false;
        }
    }
    Ok(())
}
fn attack_payment_request(
    txn: &RulesTxn,
    payment: &AttackPayment,
) -> Result<Decision<Rules>, String> {
    txn.payment_decision(
        payment.player,
        payment.cost.clone(),
        None,
        payment.stage == AttackPaymentStage::Mana,
        ATTACK_USE,
    )
}
fn abandon_attack_payment(
    txn: &mut RulesTxn,
    payment: &AttackPayment,
    undo: bool,
) -> Result<(), String> {
    if undo && txn.is_live(payment.player) {
        txn.undo_mana_receipts(payment.player, &payment.receipts)?;
    }
    txn.undo_declaration_taps()?;
    txn.rules_mut().frame = Frame::Attackers;
    if txn.state.rules.active.is_none() {
        txn.grant_turn_priority()?;
    }
    Ok(())
}
fn attack_payment_step(txn: &mut RulesTxn, mut payment: AttackPayment) -> Result<(), String> {
    let input = txn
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
                pay: PayAnswer::Activate { source, .. },
            },
            AttackPaymentStage::Mana,
        ) => {
            let object = input.mana_source(*source)?;
            return txn.begin_payment_mana(&input, object, Frame::AttackPayment { payment });
        }
        (
            Answer::Pay {
                pay: PayAnswer::Finish { undo_on_failure },
            },
            AttackPaymentStage::Mana,
        ) => {
            if !txn.can_pay_for(payment.player, &payment.cost, ATTACK_USE)? {
                return txn.abandon_attack_payment(&payment, *undo_on_failure);
            }
            payment.stage = AttackPaymentStage::Spend;
        }
        (Answer::Pay { pay }, AttackPaymentStage::Spend) => {
            let (unrestricted, restricted) = pay.spending().ok_or("expected mana allocation")?;
            txn.validate_spending(
                payment.player,
                &payment.cost,
                ATTACK_USE,
                unrestricted,
                restricted,
            )?;
            let attacks = txn.surviving_attacks(&payment)?;
            txn.commit_batch(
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
            return txn.grant_turn_priority();
        }
        _ => return Err("attack payment input invariant".into()),
    }
    txn.rules_mut().frame = Frame::AttackPayment { payment };
    Ok(())
}
fn validate_attack_payment(txn: &RulesTxn, payment: &AttackPayment) -> Result<(), String> {
    if payment.player.0 >= 4
        || txn.state.rules.active != Some(payment.player)
        || txn.state.rules.turn.step != TurnStep::DeclareAttackers
        || payment.attacks.is_empty()
        || is_free(&payment.cost)
        || payment.cost.generic.is_negative()
        || payment.receipts.iter().any(|r| r.player != payment.player)
        || (payment.stage == AttackPaymentStage::Spend
            && !txn.can_pay_for(payment.player, &payment.cost, ATTACK_USE)?)
    {
        return Err("attack payment invariant".into());
    }
    let mut seen = BTreeSet::new();
    let mut taps = payment.declaration_taps.iter().copied().peekable();
    for &(object, defender, _) in &payment.attacks {
        if !seen.insert(object)
            || defender == payment.player
            || !txn.state.rules.original_seating.contains(&defender)
        {
            return Err("attack payment declaration invariant".into());
        }
        if taps.next_if_eq(&object).is_some()
            && txn
                .current(object)
                .is_ok_and(|o| o.zone != Zone::Battlefield || !o.tapped)
        {
            return Err("attack payment declaration taps invariant".into());
        }
    }
    if taps.next().is_some() {
        return Err("attack payment declaration taps invariant".into());
    }
    // This proves membership and current status. Accepted-input replay
    // proves completeness, since current vigilance can have changed.
    txn.validate_mana_receipt_conditions(&payment.receipts)
}
fn revalidate_attack_payment_departure(txn: &mut RulesTxn) -> Result<(), String> {
    let Frame::AttackPayment { payment } = &txn.state.rules.frame else {
        return Ok(());
    };
    if txn.is_live(payment.player) {
        return Ok(());
    }
    let payment = payment.clone();
    txn.rules_mut().pending = None;
    txn.abandon_attack_payment(&payment, false)
}
