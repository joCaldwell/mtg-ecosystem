//! CR 611.2a-c: rules a resolving instruction installs for a duration
//! (`Verb::InstallRule`). A player rule's player and action come from the
//! mapping its static form uses (`rules::statics::restricted_action`), so
//! a printed rule means the same thing on a permanent and in a resolving
//! instruction.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use crate::rules::statics::restricted_action;
use kir::{DamageEvent, InstallableRule, PlayerRestriction, Until};

/// CR 611.2a, 514.2: "this turn". Other durations reject by name.
fn until(effect: &str, duration: &Option<Box<ast::Duration>>) -> Result<Until, Failure> {
    match required(effect, duration)? {
        ast::Duration::EndOfTurn(_) | ast::Duration::ThisTurn(_) => Ok(Until::EndOfTurn),
        other => Err(operand("duration", variant(other))),
    }
}

/// CR 101.2, 611.2c: "[players] can't [action] this turn". The players
/// are fixed as the rule is installed.
pub(super) fn player_rule(
    cx: &mut StepCx<'_>,
    e: &ast::EffectPlayerRule,
) -> Result<Instruction, Failure> {
    uncounted(cx)?;
    let until = until("player-rule", &e.duration)?;
    let (who, action) = restricted_action(&e.rule).map_err(|code| step("player-rule", &code))?;
    let player = pilot_player(cx, who)?;
    Ok(cx.act(Verb::InstallRule {
        rule: InstallableRule::Player(PlayerRestriction { player, action }),
        until,
    }))
}

/// CR 615.12: "damage can't be prevented this turn". A qualified damage
/// event and every other prohibition reject by name.
pub(super) fn prohibit(
    cx: &mut StepCx<'_>,
    e: &ast::EffectProhibit,
) -> Result<Instruction, Failure> {
    uncounted(cx)?;
    let until = until("prohibit", &e.duration)?;
    let rule = match &*e.prohibition {
        ast::GameProhibition::PreventDamage(x) => {
            if x.when.is_some() || x.by.is_some() || x.to.is_some() {
                return Err(step("prohibit", "prevent-damage:qualified"));
            }
            InstallableRule::DamageCantBePrevented {
                event: DamageEvent {
                    kind: prevention::damage_kind(x.kind),
                    by: None,
                    to: None,
                    involving: None,
                },
            }
        }
        // CR 101.2: who can't cast or play is a player rule this verb
        // does not install.
        ast::GameProhibition::Variant0(x) => return Err(step("prohibit", x.prohibition.as_str())),
        other => return Err(step("prohibit", &variant(other))),
    };
    Ok(cx.act(Verb::InstallRule { rule, until }))
}
