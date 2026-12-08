//! CR 611.2a-c: a rule a resolving instruction installs (`Verb::InstallRule`)
//! becomes one resolved effect. Its players are fixed as it is installed.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::super::*;
use mtg_contracts::kir::{
    ActivationProhibition, InstallableRule, PlayerRestriction, Ref, SpellAbilityGrant, Until,
};

impl RulesTxn {
    #[inline]
    pub(in crate::engine) fn installed_rule_kind(
        &self,
        frame: &Resolving,
        task: Option<&Task>,
        rule: &InstallableRule,
    ) -> Result<Option<ResolvedEffectKind>, String> {
        installed_rule_kind(self, frame, task, rule)
    }

    #[inline]
    pub(in crate::engine) fn kernel_install_rule(
        &mut self,
        frame: Resolving,
        rule: &InstallableRule,
        until: &Until,
        source_block: u32,
    ) -> Result<(), String> {
        kernel_install_rule(self, frame, rule, until, source_block)
    }
}

/// CR 608.2h, 800.4a: a player rule affects the players its expression
/// denotes now, in seat order, among those still in the game; with none,
/// nothing is installed. A rules-changing effect is not locked to its
/// first players (CR 611.2c), so the compiler admits only sets no game
/// event can grow (`compiler/src/rules/verbs/install.rs`), where reading
/// them once equals reading them live.
fn installed_rule_kind(
    txn: &RulesTxn,
    frame: &Resolving,
    task: Option<&Task>,
    rule: &InstallableRule,
) -> Result<Option<ResolvedEffectKind>, String> {
    Ok(match rule {
        InstallableRule::Player(PlayerRestriction { player, action }) => {
            let denoted = match control::denoted_players_in_frame(txn, frame, task, player)? {
                mtg_contracts::kir::Resolved::Present(players) => players,
                mtg_contracts::kir::Resolved::Absent(_) => vec![],
            };
            let players: Vec<PlayerId> = txn
                .state
                .rules
                .original_seating
                .iter()
                .copied()
                .filter(|player| denoted.contains(player) && txn.is_live(*player))
                .collect();
            (!players.is_empty()).then_some(ResolvedEffectKind::PlayerRestriction {
                players,
                action: action.clone(),
            })
        }
        InstallableRule::DamageCantBePrevented { event } => {
            Some(ResolvedEffectKind::DamageCantBePrevented { kind: event.kind })
        }
        // CR 608.2b, 400.7, 701.35a: the saved legality is the printed
        // filter's recheck as resolution starts, and the bound incarnation
        // must still be on the battlefield; the ban then follows that
        // incarnation whoever controls it.
        InstallableRule::Activation(ActivationProhibition {
            affects: Ref::Target { slot },
            abilities,
        }) => {
            let slot = *slot as usize;
            if frame.legal_targets.get(slot) != Some(&true) {
                return Ok(None);
            }
            let object = *txn
                .bound_object_target(txn.entry(frame.stack_id)?, slot)
                .ok_or("missing activation ban target")?;
            txn.is_battlefield_object(object)
                .then_some(ResolvedEffectKind::ActivationProhibition {
                    target: object,
                    abilities: *abilities,
                })
        }
        InstallableRule::Activation(_) => return Err("unaudited activation ban scope".into()),
        // CR 608.2h, 611.2a, 800.4a: the caster is the one player the
        // expression denotes now, while still in the game. Spells already
        // cast are not the grant's (the stack ids so far are below `since`).
        InstallableRule::SpellAbility(SpellAbilityGrant {
            caster,
            spells,
            from,
            nth: None,
            ability,
        }) if spells.is_empty() => {
            let denoted = match control::denoted_players_in_frame(txn, frame, task, caster)? {
                mtg_contracts::kir::Resolved::Present(players) => players,
                mtg_contracts::kir::Resolved::Absent(_) => vec![],
            };
            match denoted.as_slice() {
                [caster] if txn.is_live(*caster) => Some(ResolvedEffectKind::SpellAbility {
                    caster: *caster,
                    from: *from,
                    ability: Box::new(ability.clone()),
                    since: StackId(txn.state.rules.next_stack_id),
                }),
                [_] | [] => None,
                _ => return Err("installed spell grant names several casters".into()),
            }
        }
        InstallableRule::SpellAbility(_) => return Err("unaudited installed spell grant".into()),
    })
}

fn kernel_install_rule(
    txn: &mut RulesTxn,
    frame: Resolving,
    rule: &InstallableRule,
    until: &Until,
    source_block: u32,
) -> Result<(), String> {
    match txn.installed_rule_kind(&frame, None, rule)? {
        Some(kind) => txn.commit_resolved_effect(frame, kind, until, source_block),
        None => txn.finish_instruction(frame, InstructionOutcome::Effect { actual: None }),
    }
}
