//! CR 305.6, 602.2, 605.3: choose WHICH intrinsic ability before activation.
//! A paid explicit ability's later production-color choice is a separate stage.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
impl RulesTxn {
    #[inline]
    pub(super) fn intrinsic_mana_colors(&self, source: ObjectId) -> Result<Vec<Color>, String> {
        intrinsic_mana_colors(self, source)
    }

    #[inline]
    pub(super) fn intrinsic_choice_colors(
        &self,
        player: PlayerId,
        source: ObjectId,
    ) -> Result<Vec<Color>, String> {
        intrinsic_choice_colors(self, player, source)
    }

    #[inline]
    pub(super) fn validate_simple_tap_mana(
        &self,
        player: PlayerId,
        source: ObjectId,
    ) -> Result<(), String> {
        validate_simple_tap_mana(self, player, source)
    }

    #[inline]
    pub(super) fn validate_intrinsic_choice(
        &self,
        player: PlayerId,
        source: ObjectId,
        color: Color,
    ) -> Result<(), String> {
        validate_intrinsic_choice(self, player, source, color)
    }

    #[inline]
    pub(super) fn mana_resume_player(&self, resume: &Frame, player: PlayerId) -> bool {
        mana_resume_player(self, resume, player)
    }

    #[inline]
    pub(super) fn begin_intrinsic_mana(
        &mut self,
        input: &AcceptedInput,
        source: ObjectId,
        resume: Frame,
    ) -> Result<(), String> {
        begin_intrinsic_mana(self, input, source, resume)
    }
}

fn intrinsic_mana_colors(txn: &RulesTxn, source: ObjectId) -> Result<Vec<Color>, String> {
    let object = txn.current(source)?;
    if !object.present_on_battlefield() {
        return Ok(vec![]);
    }
    // CR 305.6-7: the intrinsic ability follows the current land types (layer 4);
    // only a layer-6 removal takes it away (CR 613.1f).
    let c = txn.structural_characteristics(source)?;
    if !c.has_type(CardKind::Land) || txn.intrinsic_mana_lost(source)? {
        return Ok(vec![]);
    }
    Ok(c.subtypes
        .iter()
        .filter_map(|s| basic_land_color(s))
        .collect())
}
fn intrinsic_choice_colors(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
) -> Result<Vec<Color>, String> {
    txn.validate_simple_tap_mana(player, source)?;
    // CR 305.6, 602.5: a land's intrinsic ability is an activated mana
    // ability, so a ban covering mana abilities forbids it too.
    if txn.activation_forbidden(player, source, true)? {
        return Err("a static ability prohibits activating this mana ability".into());
    }
    let colors = txn.intrinsic_mana_colors(source)?;
    if colors.is_empty() || !txn.can_reserve_intrinsic_tap(source)? {
        return Err("missing unpaid intrinsic mana colors".into());
    }
    Ok(colors)
}
fn validate_simple_tap_mana(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
) -> Result<(), String> {
    let o = txn.current(source)?;
    // CR 302.6: a creature's {T} ability needs control since its controller's turn began.
    // CR 602.2: only the controller activates; the published
    // `activation_ban` relies on it.
    if !txn.is_live(player)
        || !o.present_on_battlefield()
        || o.controller != player
        || o.tapped
        || (txn
            .structural_characteristics(source)?
            .has_type(CardKind::Creature)
            && !o.attack_ready
            && !txn.has_keyword(source, KeywordAbility::Haste)?)
    {
        return Err("invalid unpaid tap mana source".into());
    }
    Ok(())
}
fn validate_intrinsic_choice(
    txn: &RulesTxn,
    player: PlayerId,
    source: ObjectId,
    color: Color,
) -> Result<(), String> {
    if !txn
        .intrinsic_choice_colors(player, source)?
        .contains(&color)
    {
        return Err("invalid intrinsic mana color".into());
    }
    Ok(())
}
fn mana_resume_player(txn: &RulesTxn, resume: &Frame, player: PlayerId) -> bool {
    match resume {
        Frame::Priority => txn.state.rules.priority == player,
        Frame::ResolutionPayment { payment, .. } => {
            payment.stage == ResolutionPaymentStage::Mana && payment.payer == player
        }
        Frame::SpecialAction { payment } => {
            payment.stage == face_down::SpecialStage::Mana && payment.player == player
        }
        Frame::DeclarationPayment { payment } => {
            payment.stage == declaration_cost::DeclarationPaymentStage::Mana
                && payment.player == player
        }
        Frame::Mana { .. } => txn.top().is_ok_and(|s| s.controller == player),
        Frame::ManaAbility { activation } => {
            activation.player == player && activation.stage == mana_permanents::ManaStage::Payment
        }
        _ => false,
    }
}
fn begin_intrinsic_mana(
    txn: &mut RulesTxn,
    input: &AcceptedInput,
    source: ObjectId,
    resume: Frame,
) -> Result<(), String> {
    txn.validate_mana_activation(input.player, source)?;
    let colors = txn.intrinsic_choice_colors(input.player, source)?;
    if !txn.mana_resume_player(&resume, input.player) {
        return Err("invalid intrinsic mana continuation".into());
    }
    if let [color] = colors.as_slice() {
        txn.activate_selected_intrinsic_mana(input, source, *color, resume)
    } else {
        txn.rules_mut().frame = Frame::ManaSourceChoice {
            player: input.player,
            source,
            scope: ManaSourceScope::Intrinsic,
            resume: txn.save_frame(resume),
        };
        Ok(())
    }
}
