//! CR 508.3b: the player declaring attackers against the enchanted player.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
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
            && matches!(who.filter.as_ref(), ast::PlayerFilter {
                all_of: None,
                damage_history: None,
                hand_size: None,
                life_total: None,
                counter_constraints: None,
                controls: None,
                life_change: None,
                chose_option: None,
                cast_history: None,
                attack_history: None,
                other_than: None,
                other: None,
                attacking_player: Some(player),
                preceding_action: None,
                event_results: None,
                friend_or_foe: None,
                searched: None,
                voted_for: None,
                zone_change_history: None,
            } if matches!(player.as_ref(), ast::PlayerRef::ThatPlayer(_))))
}

pub(crate) fn whole_operands(ability: &ast::Ability) -> Vec<String> {
    let ast::Ability::Triggered(triggered) = ability else {
        return vec![];
    };
    if !event(&triggered.trigger) {
        return vec![];
    }
    let mut whole = vec![];
    let paths = crate::resolution::AbilityPaths::new(ability);
    for (i, sentence) in triggered.effects.iter().enumerate() {
        for j in 0..sentence.steps.len() {
            let step = format!("/effects/{i}/steps/{j}");
            let actor = format!("{step}/who");
            if paths.player(&actor).is_some_and(attacking_opponent) {
                whole.push(actor);
                let control = format!("{step}/what/filter/controlledBy");
                if matches!(paths.player(&control), Some(ast::PlayerRef::They(_))) {
                    whole.push(control);
                }
            }
        }
    }
    whole
}
