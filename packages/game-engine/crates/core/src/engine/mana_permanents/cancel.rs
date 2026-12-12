//! CR 734.1-2: a player announcing or paying for a spell or ability, or
//! activating a mana ability, may stop; the action is reversed with each
//! mana ability they can reverse, and they keep priority.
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
    // Resolution, ward, attack and special-action payments are not
    // announcements; a cast during resolution resumes that resolution.
    Ok(match mana_root(txn)? {
        Frame::Priority => !matches!(txn.state.rules.frame, Frame::Priority),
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
