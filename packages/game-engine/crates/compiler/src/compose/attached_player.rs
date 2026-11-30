//! CR 508.3a: the player declaring attackers against the enchanted player.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

pub(crate) fn event(trigger: &ast::Trigger) -> bool {
    matches!(trigger, ast::Trigger::IsAttacked(attack)
        if matches!(attack.who.as_ref(), ast::PlayerRef::EnchantedPlayer(_))
            && trigger.first_unread_field(&["who"]).is_none())
}

/// The archived filtered player names the one declaring opponent, and its
/// "that player" names the player the Aura enchants. The step reads that
/// complete expression, never a free-standing pronoun in another trigger.
pub(crate) fn attacking_opponent(who: &ast::PlayerRef) -> bool {
    matches!(who, ast::PlayerRef::Filtered(who)
        if who.random.is_none()
            && matches!(who.base.as_ref(), ast::PlayerRef::EachOpponent(_))
            && who.filter.attacking_player.as_deref()
                .is_some_and(|p| matches!(p, ast::PlayerRef::ThatPlayer(_)))
            && serde_json::to_value(&who.filter)
                .ok().and_then(|value| value.as_object().map(|fields| fields.len())) == Some(1))
}

pub(crate) fn whole_operands(ability: &ast::Ability) -> Vec<String> {
    let ast::Ability::Triggered(ability) = ability else {
        return vec![];
    };
    if !event(&ability.trigger) {
        return vec![];
    }
    let mut whole = vec!["/trigger/who".to_owned()];
    for (sentence, body) in ability.effects.iter().enumerate() {
        for (index, step) in body.steps.iter().enumerate() {
            let who = match step {
                ast::Effect::CreateToken(token) => token.who.as_deref(),
                ast::Effect::Variant105(status)
                    if status.effect == ast::EffectVariant105Effect::Untap =>
                {
                    status.who.as_deref()
                }
                _ => None,
            };
            if who.is_some_and(attacking_opponent) {
                whole.push(format!("/effects/{sentence}/steps/{index}/who"));
                if matches!(step, ast::Effect::Variant105(_)) {
                    whole.push(format!(
                        "/effects/{sentence}/steps/{index}/what/filter/controlledBy"
                    ));
                }
            }
        }
    }
    whole
}
