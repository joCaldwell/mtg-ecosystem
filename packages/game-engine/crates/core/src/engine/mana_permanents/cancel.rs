//! CR 734.1-2: a player announcing or paying for a spell or ability, taking
//! a special action, paying a declaration's or a resolution's cost, or
//! activating a mana ability, may stop; the action is reversed with each
//! mana ability they can reverse.
use super::*;

impl RulesTxn {
    /// Whether the decision on the current frame offers `player`, who answers
    /// it, `Answer::Cancel`.
    #[inline]
    pub(in crate::engine) fn cancellable(&self, player: PlayerId) -> Result<bool, String> {
        cancellable(self, player)
    }

    #[inline]
    pub(in crate::engine) fn cancel_payment(&mut self) -> Result<(), String> {
        cancel_payment(self)
    }

    /// The question `Answer::Back` reopens from the decision on the current
    /// frame, if it offers one.
    #[inline]
    pub(in crate::engine) fn back_to(&self) -> Result<Option<BackTo>, String> {
        back_to(self)
    }

    #[inline]
    pub(in crate::engine) fn go_back(&mut self) -> Result<(), String> {
        go_back(self)
    }
}

/// CR 601.2b-c: before any mana or payment, asking again changes nothing
/// already done: the targets once they set the price, else the hybrid
/// announcement until a target is chosen.
fn back_to(txn: &RulesTxn) -> Result<Option<BackTo>, String> {
    let (cast, paying) = match &txn.state.rules.frame {
        Frame::Targets { cast } => (cast, false),
        Frame::Mana { cast }
            if cast.mana_activations.is_empty()
                && cast.spending.is_none()
                && cast.tap_payment.is_none() =>
        {
            (cast, true)
        }
        _ => return Ok(None),
    };
    let entry = txn.top()?;
    if cast.stack_id != entry.id
        || entry.payment.paid.is_some()
        || !txn.cancellable(entry.controller)?
    {
        return Ok(None);
    }
    if paying
        && !entry.targets.unannounced()
        && !txn.announces_no_targets()?
        && txn.targets_cut(entry)? != costs::OpenCut::None
    {
        return Ok(Some(BackTo::Targets));
    }
    let announced = !entry.declaration.hybrid.is_empty() && entry.targets.count() == 0;
    Ok(announced.then_some(BackTo::Announcement))
}

fn go_back(txn: &mut RulesTxn) -> Result<(), String> {
    let to = txn.back_to()?.ok_or("no question to return to")?;
    txn.rules_mut().pending = None;
    let cast = txn
        .state
        .rules
        .frame
        .announcement()
        .ok_or("no announcement to return to")?
        .clone();
    let entry = txn.rules_mut().stack.last_mut().ok_or("missing entry")?;
    if to == BackTo::Announcement {
        entry.declaration.hybrid.clear();
    }
    entry.targets = Default::default();
    entry.target_triggers.clear();
    // Both kinds lock after their announcement (CR 601.2f, 602.2b).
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

fn cancellable(txn: &RulesTxn, player: PlayerId) -> Result<bool, String> {
    // A kept cost (life, riders) is paid: the ability must produce its mana.
    if let Frame::ManaAbility { activation } = &txn.state.rules.frame
        && activation.paid.as_ref().is_some_and(|paid| paid.kept)
    {
        return Ok(false);
    }
    // CR 608.2g: a cast during resolution goes back to the instruction that
    // offered it. A special action and a declaration's costs abandon to where
    // they began; a declinable resolution payment, once started, abandons as
    // a decline.
    Ok(match mana_root(txn)? {
        Frame::Priority => !matches!(txn.state.rules.frame, Frame::Priority),
        Frame::Paying { payment } => payment::paying::cancellable(txn, payment)?,
        // CR 700.2e: an opponent who chooses the modes only chooses them.
        Frame::ChooseModes { .. } => txn.top()?.controller == player,
        root => root.announcement().is_some(),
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
    if let Frame::Paying { mut payment } = txn.working_frame() {
        payment.receipts.append(&mut receipts);
        return payment::paying::abandon(txn, &payment, true, true);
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
