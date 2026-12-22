//! CR 734.1-2: a player announcing or paying for a spell or ability, taking
//! a special action, paying a declaration's or a resolution's cost, or
//! activating a mana ability, may stop; the action is reversed with each
//! mana ability they can reverse.
use super::*;

impl RulesTxn {
    /// Whether the decision on the current frame offers `Answer::Cancel`.
    #[inline]
    pub(in crate::engine) fn cancellable(&self) -> Result<bool, String> {
        cancellable(self)
    }

    #[inline]
    pub(in crate::engine) fn cancel_payment(&mut self) -> Result<(), String> {
        cancel_payment(self)
    }

    /// Whether the decision on the current frame offers `Answer::Back`.
    #[inline]
    pub(in crate::engine) fn backable(&self) -> Result<bool, String> {
        backable(self)
    }

    #[inline]
    pub(in crate::engine) fn back_to_hybrid(&mut self) -> Result<(), String> {
        back_to_hybrid(self)
    }
}

/// CR 601.2b: the decision right after a spell or ability's hybrid
/// announcement, before any target, mana or payment: announcing again
/// changes nothing already done.
fn backable(txn: &RulesTxn) -> Result<bool, String> {
    let cast = match &txn.state.rules.frame {
        Frame::Targets { cast }
        | Frame::EntityTargets { cast }
        | Frame::StackTargets { cast }
        | Frame::PlayerTargets { cast } => cast,
        Frame::Mana { cast }
            if cast.mana_activations.is_empty()
                && cast.spending.is_none()
                && cast.spending_restricted.is_empty()
                && cast.delve.is_none()
                && cast.tap_payment.is_none()
                && cast.sacrifices.is_empty() =>
        {
            cast
        }
        _ => return Ok(false),
    };
    let entry = txn.top()?;
    Ok(cast.stack_id == entry.id
        && cast.resume.is_none()
        && entry.payment.paid.is_none()
        && !entry.declaration.hybrid.is_empty()
        && txn.bound_target_count(entry) == 0
        && txn.cancellable()?)
}

fn back_to_hybrid(txn: &mut RulesTxn) -> Result<(), String> {
    txn.rules_mut().pending = None;
    let cast = txn
        .state
        .rules
        .frame
        .announcement()
        .ok_or("no announcement to return to")?
        .clone();
    let entry = txn.rules_mut().stack.last_mut().ok_or("missing entry")?;
    // Both kinds lock after their announcement (CR 601.2f, 602.2b).
    entry.declaration.hybrid.clear();
    entry.payment.lock = None;
    if entry.kind.is_spell() {
        entry.payment.total = zero_mana_cost();
    }
    txn.continue_announcement(cast)?;
    Ok(txn.stabilize()?)
}

/// The frame below the mana-ability activations on top.
fn mana_root(txn: &RulesTxn) -> Result<&Frame, String> {
    let mut frame = &txn.state.rules.frame;
    loop {
        frame = match frame {
            Frame::ManaSourceChoice { resume, .. } => txn.saved_frame(*resume)?,
            Frame::ManaAbility { activation } => txn.saved_frame(activation.resume)?,
            _ => return Ok(frame),
        };
    }
}

fn cancellable(txn: &RulesTxn) -> Result<bool, String> {
    // A kept cost (life, riders) is paid: the ability must produce its mana.
    if let Frame::ManaAbility { activation } = &txn.state.rules.frame
        && activation.paid.as_ref().is_some_and(|paid| paid.kept)
    {
        return Ok(false);
    }
    // A cast during resolution resumes that resolution. A special action
    // and a declaration's costs abandon to where they began; a declinable
    // resolution payment, once started, abandons as a decline.
    Ok(match mana_root(txn)? {
        Frame::Priority => !matches!(txn.state.rules.frame, Frame::Priority),
        Frame::SpecialAction { .. } | Frame::DeclarationPayment { .. } => true,
        Frame::ResolutionPayment { payment, .. } => txn.resolution_payment_cancellable(payment)?,
        root => root
            .announcement()
            .is_some_and(|cast| cast.resume.is_none()),
    })
}

fn cancel_payment(txn: &mut RulesTxn) -> Result<(), String> {
    txn.rules_mut().pending = None;
    if let Frame::ManaSourceChoice { resume, .. } = &txn.state.rules.frame {
        txn.rules_mut().frame = txn.saved_frame(*resume)?.clone();
    }
    // Inner activations are newer than the outer ones they pay for.
    let mut receipts = Vec::new();
    let mut player = None;
    while let Frame::ManaAbility { activation } = &txn.state.rules.frame {
        let mut a = ManaActivation::clone(activation);
        if let Some(mut receipt) = a.paid.take() {
            receipt.retain_pending(&txn.state.rules.pending_triggers);
            a.receipts.push(*receipt);
        }
        a.receipts.append(&mut receipts);
        receipts = a.receipts;
        player = Some(a.player);
        txn.rules_mut().frame = txn.saved_frame(a.resume)?.clone();
    }
    // Each root's own abandon path reverses its payment, oldest receipts first.
    match txn.working_frame() {
        Frame::SpecialAction { mut payment } => {
            payment.receipts.append(&mut receipts);
            return txn.abandon_special_action(&payment);
        }
        Frame::DeclarationPayment { mut payment } => {
            payment.receipts.append(&mut receipts);
            return txn.abandon_declaration_payment(&payment, true);
        }
        Frame::ResolutionPayment { mut payment, .. } => {
            payment.receipts.append(&mut receipts);
            return txn.abandon_resolution_payment(&payment, true, true);
        }
        _ => {}
    }
    if let Some(cast) = txn.state.rules.frame.announcement() {
        let mut cast = cast.clone();
        cast.mana_activations.append(&mut receipts);
        txn.reverse_cast(cast, "cancelled", true)?;
    } else if let Some(player) = player
        && !txn.undo_mana_receipts(player, &receipts)?.is_empty()
    {
        // CR 117.4: a kept mana activation interrupts the pass round.
        txn.rules_mut().passes.clear();
    }
    Ok(txn.stabilize()?)
}
