//! Restore and provenance invariants for active and pending resolved effects.
//!
//! Modules:
//! - `continuous`: continuous, copy, exchange, and entry-effect invariants and captures.
//! - `lasting`: lasting installed rules, play permissions, combat rules, and effect durations.
//! - `replacement`: installed replacement effects and their object/player bindings.
use super::*;
use mtg_contracts::kir::{Fixed, Lasting, Lasts};

mod continuous;
mod lasting;
mod replacement;

use continuous::{valid_continuous_capture, valid_resolved_changes};
use lasting::validate_durations;

impl RulesTxn {
    #[inline]
    pub(crate) fn validate_effect_state(&self) -> Result<(), String> {
        validate_effect_state(self)
    }

    /// CR 611.2b: a started "as long as" effect's bound holds, since the end
    /// pass runs after every event batch. A pending one exists only during
    /// the resolution that created it, with its bound false, and every
    /// effect ID is unique across both lists.
    #[inline]
    pub(super) fn validate_durations(&self) -> Result<(), String> {
        validate_durations(self)
    }

    /// CR 608.2h, 611.2c-d: each saved change is its KIR change with every
    /// amount read once. A fixed or X amount is re-derived exactly; a count
    /// keeps its sign, and replay authenticates its value. A colour list
    /// saved from a decided colour choice above the step (`root` at `path`)
    /// fits that choice's bounds (CR 105.4, 608.2d).
    #[inline]
    pub(super) fn valid_resolved_changes(
        &self,
        effect: &ResolvedEffect,
        changes: &[Change],
        scope: (&Node, &[u32]),
        saved: &[ResolvedChange],
        announced_x: Option<&Quantity>,
    ) -> bool {
        valid_resolved_changes(self, effect, changes, scope, saved, announced_x)
    }

    /// Structural validation for a captured set. Replay authenticates the
    /// exact membership at resolution (CR 611.2c). Every member was a
    /// permanent as it was captured, which a permanent is by being on the
    /// battlefield, whatever its types (CR 110.1, 110.4c), so no face of a
    /// member is read: the caller checks where each one is now.
    #[inline]
    pub(super) fn valid_set_effect_targets(
        &self,
        effect: &ResolvedEffect,
        targets: &[ObjectId],
    ) -> bool {
        valid_set_effect_targets(self, effect, targets)
    }

    #[inline]
    pub(super) fn valid_continuous_capture(
        &self,
        effect: &ResolvedEffect,
        program: &SpellProgram,
        what: &SetExpr,
        targets: &[ObjectId],
    ) -> bool {
        valid_continuous_capture(self, effect, program, what, targets)
    }
}

fn validate_effect_origin(txn: &RulesTxn, e: &ResolvedEffect) -> Result<(), String> {
    if !txn.state.rules.timestamps.contains(e.timestamp)
        || e.id.0 >= txn.state.rules.next_effect_id
        || !txn.seating().has(e.origin.controller)
        || if e.lasts().outlasts_its_turn() {
            e.duration.turn == 0 || e.duration.turn > txn.state.rules.turn.number
        } else {
            e.duration.turn != txn.state.rules.turn.number
        }
        || !txn.handles_fit(
            &e.origin.source_handles,
            usize::from(e.origin.source.is_some()),
        )
        || e.origin
            .source
            .is_some_and(|o| !txn.state.rules.cards.contains_key(&o.card))
    {
        return Err("effect state identity invariant".into());
    }
    if e.origin.stack_id.0 >= txn.state.rules.next_stack_id
        // CR 113.7a: the saved key names a printed face, and a copy
        // exception's ability is saved as the printed one it is.
        || match e.origin.source_key{
            crate::engine::emblems::ProgramKey::Face(key)=>e.origin.source.is_none()||txn.face_definition(key).is_err(),
            crate::engine::emblems::ProgramKey::Emblem{grant,index}=> e.origin.source.is_some() || e.origin.face.is_some() || e.origin.granted.is_some() || e.origin.permission.is_some() || e.origin.own_key.is_some() || e.origin.activated_ability.is_some() || txn.emblem_trigger(grant,index).is_err(),
        }
        || (e.origin.own_key).is_some_and(|key| txn.face_definition(key).is_err())
        || matches!(
            e.origin.activated_ability,
            Some(ActivatedAbilityIdentity::Gained { .. })
        )
    {
        return Err("effect origin stack identity invariant".into());
    }
    let known = e.origin.source_facts.as_deref();
    if known.is_some() != e.kind.body().is_some()
        || known.is_some_and(|facts| Some(facts.object) != e.origin.source)
    {
        return Err("effect origin source facts invariant".into());
    }
    if let Some(facts) = known {
        txn.validate_fact_identity(facts)?;
    }
    // CR 113.7a, 113.10a: exactly a granted ability's effect names its
    // grant, the same grant its activated identity names, read from a
    // face of the grantor (CR 712.15).
    let granted_activation = match e.origin.activated_ability {
        Some(ActivatedAbilityIdentity::Granted { grant }) => Some(grant),
        _ => None,
    };
    if let Some(granted) = e.origin.granted {
        if granted_activation.is_some_and(|grant| grant != granted.grant)
            || matches!(
                e.origin.activated_ability,
                Some(ActivatedAbilityIdentity::Printed { .. })
            )
            || txn.face_definition(granted.key).is_err()
        {
            return Err("effect origin grant invariant".into());
        }
    } else if granted_activation.is_some() {
        return Err("effect origin grant invariant".into());
    }
    if e.origin.permission.is_some()
        && (e.origin.activated_ability.is_some()
            || e.origin.granted.is_some()
            || e.origin.face.is_some())
    {
        return Err("effect origin permission invariant".into());
    }
    Ok(())
}

fn validate_effect_node_match(
    txn: &RulesTxn,
    e: &ResolvedEffect,
    program: &SpellProgram,
    root: &Node,
    path: &[u32],
    node: &Node,
    once: bool,
) -> bool {
    match (node, &e.kind) {
        (
            Node::Do(Verb::InstallReplacement { replacement, until }),
            ResolvedEffectKind::Replacement {
                replacement: saved,
                bound,
                remaining,
            },
        ) => replacement::validate_replacement_effect(
            txn,
            e,
            once,
            replacement,
            until,
            saved,
            bound,
            remaining.as_ref(),
        ),
        (Node::Do(verb @ Verb::Move { .. }), ResolvedEffectKind::Continuous { targets, .. }) => {
            continuous::valid_entry_effect(txn, e, verb, targets)
        }
        (
            Node::Do(Verb::ExchangeControl { what }),
            ResolvedEffectKind::Continuous {
                targets,
                changes: saved,
                announced_x: None,
            },
        ) => continuous::validate_exchange_control(txn, e, once, what, targets, saved),
        (
            Node::Do(Verb::ExchangeLife { object, stat, .. }),
            ResolvedEffectKind::Continuous {
                targets,
                changes: saved,
                announced_x: None,
            },
        ) => continuous::validate_exchange_life(
            txn, e, program, once, *object, *stat, targets, saved,
        ),
        (
            Node::Do(Verb::Continuous(Lasting {
                hold: Fixed { what, until },
                changes,
            })),
            ResolvedEffectKind::Continuous {
                targets,
                changes: saved,
                announced_x,
            },
        ) => continuous::validate_continuous_effect(
            txn,
            e,
            program,
            root,
            path,
            once,
            what,
            until,
            changes,
            targets,
            saved,
            announced_x.as_ref(),
        ),
        // CR 400.7: a permitted card that has since left exile is
        // a new object; the record stays and no longer applies.
        (
            Node::Do(Verb::Permit {
                permit: printed,
                until,
            }),
            ResolvedEffectKind::Permit {
                permit,
                players,
                objects,
                of,
                used,
                over: _,
            },
        ) => {
            *until == e.duration.until
                && of.is_some() == permit.names_zone_owner().is_some()
                && of.is_none_or(|of| txn.seating().has(of))
                && (used.is_empty()
                    || (permit.uses.as_ref()).is_some_and(|uses| {
                        cast_uses::allows(uses, used)
                            && used.iter().all(|types| types.is_empty() != uses.each_type)
                    }))
                && txn.valid_lasting_permit(
                    printed,
                    e.origin.controller,
                    (permit, players, objects),
                    false,
                )
                && objects.len() <= txn.event_group_limit()
                && (permit.price.is_none() || txn.handles_fit(&e.target_handles, objects.len()))
        }
        (
            Node::Do(Verb::AdditionalLandPlays { amount, .. }),
            ResolvedEffectKind::AdditionalLandPlays { count },
        ) => {
            once && e.duration.until == Until::EndOfTurn
                && amount.as_fixed() == Some(count)
                && *count > Quantity::zero()
                && e.target_handles.is_empty()
        }
        (
            Node::Do(Verb::InstallRule { rule, until }),
            saved @ (ResolvedEffectKind::PlayerRestriction { players, .. }
            | ResolvedEffectKind::PlayerKeywords { players, .. }
            | ResolvedEffectKind::MaximumHandSize { players, .. }),
        ) => lasting::validate_player_rule(txn, e, once, rule, until, saved, players),
        (
            Node::Do(Verb::InstallRule {
                rule: rule @ mtg_contracts::kir::InstallableRule::DamageCantBePrevented { event },
                until,
            }),
            ResolvedEffectKind::DamageCantBePrevented { kind },
        ) => {
            once && *until == e.duration.until
                && until.admits(&Lasts::Rule(rule))
                && *kind == event.kind
                && e.target_handles.is_empty()
        }
        (
            Node::Do(Verb::InstallRule {
                rule: rule @ mtg_contracts::kir::InstallableRule::SpellRule(node_rule),
                until,
            }),
            ResolvedEffectKind::SpellRule {
                caster,
                spells,
                from,
                next,
                gives,
                spent_by,
            },
        ) => lasting::validate_spell_rule(
            txn, e, once, rule, node_rule, until, *caster, spells, *from, *next, gives, *spent_by,
        ),
        // CR 602.5, 701.35a, 400.7: a ban on the announced
        // incarnation, read at resolution.
        (
            Node::Do(Verb::InstallRule {
                rule:
                    rule @ mtg_contracts::kir::InstallableRule::Activation(
                        mtg_contracts::kir::ActivationProhibition {
                            affects: Ref::Target { .. },
                            abilities,
                        },
                    ),
                until,
            }),
            ResolvedEffectKind::ActivationProhibition {
                target,
                abilities: saved,
            },
        ) => {
            once && *until == e.duration.until
                && until.admits(&Lasts::Rule(rule))
                && abilities == saved
                && txn.handles_fit(&e.target_handles, 1)
                && txn.state.rules.cards.contains_key(&target.card)
        }
        (
            Node::Do(Verb::Continuous(Lasting {
                hold: Fixed { what, until },
                changes,
            })),
            ResolvedEffectKind::Copy { targets, values },
        ) => continuous::validate_copy_effect(
            txn, e, program, once, what, until, changes, targets, values,
        ),
        (
            Node::Do(Verb::InstallRule {
                rule: rule @ mtg_contracts::kir::InstallableRule::CantBeReplaced { event },
                until,
            }),
            ResolvedEffectKind::CantBeReplaced {
                event: saved,
                bound,
            },
        ) => replacement::validate_cant_be_replaced(txn, e, once, rule, event, until, saved, bound),
        // CR 502.3, 400.7: a skip of the incarnation bound as it
        // was installed; it is dropped as that one leaves. Phasing
        // out is not leaving (CR 702.26d), so the skip stays.
        (
            Node::Do(Verb::InstallRule {
                rule: rule @ mtg_contracts::kir::InstallableRule::UntapSkip { next, yours, .. },
                until,
            }),
            ResolvedEffectKind::UntapSkip {
                target,
                next: saved,
                of,
            },
        ) => {
            once && *until == e.duration.until
                && until.admits(&Lasts::Rule(rule))
                && next == saved
                && *of == yours.then_some(e.origin.controller)
                && txn.handles_fit(&e.target_handles, 1)
                && txn
                    .current(*target)
                    .is_ok_and(|o| o.zone == Zone::Battlefield)
        }
        (
            Node::Do(Verb::SetCombatRules {
                affects,
                rules,
                until,
            }),
            ResolvedEffectKind::Combat {
                affects: saved_scope,
                rules: saved_rules,
            },
        ) => lasting::validate_combat_effect(
            txn,
            e,
            program,
            once,
            affects,
            rules,
            until,
            saved_scope,
            saved_rules,
        ),
        _ => false,
    }
}

fn validate_effect_state(txn: &RulesTxn) -> Result<(), String> {
    let rules = &txn.state.rules;
    if rules.effects.len() + rules.pending_effects.len() > txn.effect_limit() {
        return Err("effect capacity".into());
    }
    txn.validate_durations()?;
    // Members of one simultaneous occurrence share a rules timestamp.
    // Effect IDs still order the records and are unique within the cohort.
    if !txn
        .state
        .rules
        .effects
        .windows(2)
        .all(|rows| rows[0].id < rows[1].id && rows[0].timestamp <= rows[1].timestamp)
    {
        return Err("effect creation order invariant".into());
    }
    for e in rules.effects.iter().chain(&rules.pending_effects) {
        validate_effect_origin(txn, e)?;

        let programs = txn.origin_programs(&e.origin)?;
        let instructions = programs
            .iter()
            .filter_map(|p| Some((*p, p.instructions.get(e.origin.cursor as usize)?)));
        let path = e.origin.path.as_slice();
        let mut bound = false;
        for (
            program,
            Instruction::Kernel {
                node: root,
                source_block,
            },
        ) in instructions
        {
            // CR 611.2: the step that created the effect, at its recorded
            // address. A durable result outside the bound-pool and
            // per-player cases below is admitted only where each node above
            // it performs it at most once (`kir::check`).
            let Some(node) = root.at(path) else {
                continue;
            };
            // `once` also holds under a root player-distributing `ForEach`
            // (performed once across its members); replay of the accepted
            // inputs fixes which member made it.
            let once = root.performed_once_at(path).is_some();
            bound |= *source_block == e.origin.source_block
                && matches!(node, Node::Do(verb) if e.kind.produced_by(verb))
                && validate_effect_node_match(txn, e, program, root, path, node, once);
        }
        if !bound {
            return Err("effect definition/provenance invariant".into());
        }
    }

    Ok(())
}

fn valid_set_effect_targets(txn: &RulesTxn, effect: &ResolvedEffect, targets: &[ObjectId]) -> bool {
    txn.handles_fit(&effect.target_handles, targets.len())
        && targets.len() <= txn.event_group_limit()
        && targets.iter().collect::<BTreeSet<_>>().len() == targets.len()
        && targets
            .iter()
            .all(|object| txn.state.rules.cards.contains_key(&object.card))
}

/// CR 601.2c: whether one of `slots`, read at the effect's own kernel
/// instruction, may hold several targets.
fn names_several(txn: &RulesTxn, effect: &ResolvedEffect, slots: &[u32]) -> bool {
    txn.origin_programs(&effect.origin).is_ok_and(|programs| {
        programs.iter().any(|program| {
            (slots
                .iter()
                .filter_map(|slot| program.targets.get(*slot as usize)))
            .any(|spec| spec.number.is_several())
                && matches!(
                    program.instructions.get(effect.origin.cursor as usize),
                    Some(Instruction::Kernel { source_block, .. })
                        if *source_block == effect.origin.source_block
                )
        })
    })
}
