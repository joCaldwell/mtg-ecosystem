//! CR 103.6: an action a card lets its owner take with it from their opening
//! hand once the mulligans are done. The static names the card and its owner
//! and lowers into `Definition::opening_hand_action`, never into a static
//! ability: it functions only in that pregame window.
//!
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::StaticEffect;

fn refuse(code: &str) -> Failure {
    unsupported("static", format!("static:opening-hand:{code}"))
}

/// CR 103.6a: "If this card is in your opening hand, you may begin the game
/// with it on the battlefield." Only the card itself, from its owner's hand.
pub(super) fn begin(
    begin: &ast::StaticEffectBeginOnBattlefield,
    definition: &Definition,
) -> Result<OpeningHandAction, Failure> {
    let ast::StaticEffectBeginOnBattlefield {
        r#static: ast::LitOpeningHandAction::OpeningHandAction,
        what,
        who,
    } = begin;
    if !matches!(**what, ast::StaticEffectCastRestrictionWhat::This(_)) {
        return Err(refuse("what"));
    }
    if !matches!(**who, ast::PlayerRef::You(_)) {
        return Err(refuse("who"));
    }
    if definition.opening_hand_action.is_some() {
        return Err(refuse("second-action"));
    }
    Ok(OpeningHandAction::BeginOnBattlefield)
}

/// CR 614.12: an entry that asks its controller a choice cannot be answered
/// before the first turn. Checked once every block lowered.
pub(super) fn entry_admitted(definition: &Definition) -> Result<(), Failure> {
    if definition.opening_hand_action.is_none() {
        return Ok(());
    }
    let asks = definition.static_abilities.iter().any(|ability| {
        matches!(
            ability.effect,
            StaticEffect::ChooseOnEntry { .. }
                | StaticEffect::PayLifeOrEnterTapped { .. }
                | StaticEffect::RevealOrEnterTapped { .. }
        )
    });
    if asks {
        return Err(refuse("entry-choice"));
    }
    Ok(())
}
