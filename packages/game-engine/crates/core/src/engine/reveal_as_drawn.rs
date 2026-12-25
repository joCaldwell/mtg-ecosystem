//! CR 702.94a: a card its owner may reveal as they draw it, when it is the
//! first card they drew this turn. The offer suspends the draw that drew it;
//! an accepted reveal is the event its linked trigger waits for (CR 603.11,
//! 607.2a). Until then the offer and the card are its owner's alone.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::history_query::HistoryFact;
use super::*;
use mtg_contracts::kir::{StaticEffect, StaticRule};

impl RulesTxn {
    /// CR 702.94a: offer the reveal that `actual`'s drawn card allows, and
    /// continue `resume` once it is answered. Without an offer, `resume` is
    /// returned for the caller to continue.
    #[inline]
    pub(in crate::engine) fn offer_reveal_as_drawn(
        &mut self,
        actual: &Actual,
        resume: Frame,
    ) -> Result<Option<Frame>, String> {
        offer(self, actual, resume)
    }

    #[inline]
    pub(in crate::engine) fn reveal_as_drawn_request(
        &self,
    ) -> Result<Option<Decision<Rules>>, String> {
        request(self)
    }

    #[inline]
    pub(in crate::engine) fn reveal_as_drawn_step(&mut self, frame: Frame) -> Result<(), String> {
        step(self, frame)
    }

    /// CR 800.4a: a departed player reveals nothing; the draw continues.
    #[inline]
    pub(in crate::engine) fn abandon_reveal_as_drawn(
        &mut self,
        player: PlayerId,
    ) -> Result<(), String> {
        abandon(self, player)
    }
}

fn abandon(txn: &mut RulesTxn, player: PlayerId) -> Result<(), String> {
    match txn.state.rules.frame {
        Frame::RevealAsDrawn {
            player: asked,
            resume,
            ..
        } if asked == player => {
            txn.rules_mut().pending = None;
            continue_draw(txn, resume)
        }
        _ => Ok(()),
    }
}

fn offer(txn: &mut RulesTxn, actual: &Actual, resume: Frame) -> Result<Option<Frame>, String> {
    let Some(&Facet::Draw {
        player,
        status: DrawStatus::Completed,
    }) = actual.facet(FacetKind::Draw)
    else {
        return Ok(Some(resume));
    };
    let object = actual
        .zone_change()
        .ok_or("missing completed draw movement")?
        .successor;
    let Some(ability) = reveal_ability(txn, object)? else {
        return Ok(Some(resume));
    };
    // CR 702.94a: this draw is the player's only one this turn.
    let turn = txn.state.rules.turn.number;
    let draws = (txn.state.rules.history.records.iter().rev())
        .take_while(|row| row.turn == turn)
        .filter(|row| row.player == player && matches!(row.fact, HistoryFact::Drew {}))
        .count();
    if draws != 1 || txn.zone(object) != Some(Zone::Hand { owner: player }) {
        return Ok(Some(resume));
    }
    let resume = txn.save_frame(resume);
    txn.rules_mut().frame = Frame::RevealAsDrawn {
        player,
        object,
        batch: actual.id.occurrence.batch,
        ability,
        resume,
    };
    Ok(None)
}

/// The card's own reveal-as-drawn static, which functions in hand.
fn reveal_ability(txn: &RulesTxn, object: ObjectId) -> Result<Option<u32>, String> {
    let definition = txn.copiable_definition(object)?;
    let Some(index) = definition.static_abilities.iter().position(|a| {
        a.functioning_zone == FunctioningZone::Hand
            && matches!(
                a.effect,
                StaticEffect::Rule {
                    rule: StaticRule::RevealAsDrawn,
                    condition: None,
                }
            )
    }) else {
        return Ok(None);
    };
    u32::try_from(index)
        .map(Some)
        .map_err(|_| "static ability index limit".into())
}

fn request(txn: &RulesTxn) -> Result<Option<Decision<Rules>>, String> {
    let Frame::RevealAsDrawn { player, object, .. } = txn.state.rules.frame else {
        return Ok(None);
    };
    Ok(Some(txn.optional_effect_decision(player, Some(object))))
}

fn step(txn: &mut RulesTxn, frame: Frame) -> Result<(), String> {
    let Frame::RevealAsDrawn {
        player,
        object,
        ability,
        resume,
        ..
    } = frame
    else {
        return Err("missing reveal offer".into());
    };
    let input = txn
        .rules_mut()
        .pending
        .take()
        .ok_or("missing reveal answer")?;
    if input.player != player {
        return Err("reveal answer actor invariant".into());
    }
    // CR 701.20a: the revealed card is shown to every player.
    if input.flag(Flag::Accept)? {
        txn.commit(
            ProposedEvent::RevealFromHand {
                player,
                objects: vec![object],
                source: Some(object),
            },
            BatchCause::RevealAsDrawn {
                player,
                object,
                ability,
            },
        )?;
    }
    continue_draw(txn, resume)
}

/// CR 121.2: the rest of the draw that drew the card.
fn continue_draw(txn: &mut RulesTxn, resume: FrameLink) -> Result<(), String> {
    match txn.saved_frame(resume)?.clone() {
        Frame::Kernel { task } => txn.advance_draws(*task),
        Frame::TurnDraw { player, remaining } => txn.turn_draw_step(player, remaining),
        _ => Err("invalid reveal resume".into()),
    }
}
