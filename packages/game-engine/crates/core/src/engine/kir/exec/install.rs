//! CR 611.2a-c: a rule a resolving instruction installs (`Verb::InstallRule`)
//! becomes one resolved effect. Its players are fixed as it is installed.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::super::*;
use mtg_contracts::kir::{InstallableRule, PlayerRestriction, Until};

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

/// CR 611.2c, 800.4a: a player rule affects the players its expression
/// denotes now, in seat order, among those still in the game; with none,
/// nothing is installed.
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
                action: *action,
            })
        }
        InstallableRule::DamageCantBePrevented { event } => {
            Some(ResolvedEffectKind::DamageCantBePrevented { kind: event.kind })
        }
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
