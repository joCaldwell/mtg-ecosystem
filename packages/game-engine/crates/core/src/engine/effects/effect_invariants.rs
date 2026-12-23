use super::*;
use crate::engine::kir::NamedStep;
use mtg_contracts::kir::{
    ChoiceDomain, ColorsValue, CombatSays, Fixed, Lasting, Lasts, PlayerExpr, ReplacedEvent,
    ReplacementUses, Stat, SubtypesValue, ValueDomain,
};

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
        if !txn.state.rules.timestamps.contains(e.timestamp)
            || e.id.0 >= txn.state.rules.next_effect_id
            || e.origin.controller.0 >= 4
            || if e.extends_beyond_creation_turn() {
                e.duration.turn == 0 || e.duration.turn > txn.state.rules.turn.number
            } else {
                e.duration.turn != txn.state.rules.turn.number
            }
            || e.origin.source_handles.len() != 4
            || !txn.state.rules.cards.contains_key(&e.origin.source.card)
        {
            return Err("effect state identity invariant".into());
        }
        if e.origin.stack_id.0 >= txn.state.rules.next_stack_id
            // CR 113.7a: the saved key names a printed face, and a copy
            // exception's ability is saved as the printed one it is.
            || txn.face_definition(e.origin.source_key).is_err()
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
            || known.is_some_and(|facts| facts.object != e.origin.source)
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
                && match (node, &e.kind) {
                    (
                        Node::Do(Verb::InstallReplacement { replacement, until }),
                        ResolvedEffectKind::Replacement {
                            replacement: saved,
                            bound,
                            remaining,
                        },
                    ) => {
                        once && e.duration.until == *until
                            && if replacement.each_destroyed().is_some() {
                                **saved == replacement.for_recipient()
                            } else {
                                **saved == *replacement
                            }
                            && match (&saved.uses, remaining) {
                                (ReplacementUses::Amount { amount }, Some(left)) => {
                                    *left > Quantity::zero() && left <= amount
                                }
                                (ReplacementUses::Each | ReplacementUses::Next, None) => true,
                                _ => false,
                            }
                            && valid_bindings(txn, e, &saved.event, &saved.named(), bound)
                    }
                    (
                        Node::Do(verb @ Verb::Move { .. }),
                        ResolvedEffectKind::Continuous { targets, .. },
                    ) => path.is_empty() && valid_entry_effect(txn, e, verb, targets),
                    // CR 701.12a-b: the two permanents, each for the other's
                    // controller; a player who has left is still named.
                    (
                        Node::Do(Verb::ExchangeControl { what }),
                        ResolvedEffectKind::Continuous {
                            targets,
                            changes: saved,
                            announced_x: None,
                        },
                    ) => {
                        once && e.duration.until == Until::Indefinite
                            && targets.len() == 2
                            && (!what.parts().contains(&SetExpr::source())
                                || targets.contains(&e.origin.source))
                            && txn.valid_set_effect_targets(e, targets)
                            && matches!(saved.as_slice(),
                                [ResolvedChange::Exchange { controllers }]
                                    if matches!(controllers.as_slice(),
                                        [a, b] if a != b && a.0 < 4 && b.0 < 4))
                    }
                    // CR 701.12g: the one value the exchange names is set.
                    (
                        Node::Do(Verb::ExchangeLife { object, stat, .. }),
                        ResolvedEffectKind::Continuous {
                            targets,
                            changes: saved,
                            announced_x: None,
                        },
                    ) => {
                        use mtg_contracts::kir::Stat;
                        once && e.duration.until == Until::Indefinite
                            && matches!(
                                (stat, saved.as_slice()),
                                (
                                    Stat::Power,
                                    [ResolvedChange::SetPowerToughness {
                                        power: Some(_),
                                        toughness: None
                                    }]
                                ) | (
                                    Stat::Toughness,
                                    [ResolvedChange::SetPowerToughness {
                                        power: None,
                                        toughness: Some(_)
                                    }]
                                )
                            )
                            && txn.valid_continuous_capture(
                                e,
                                program,
                                &SetExpr::One { object: *object },
                                targets,
                            )
                    }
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
                    ) => {
                        let on_battlefield = |object: &ObjectId| {
                            txn.current(*object)
                                .is_ok_and(|o| o.zone == Zone::Battlefield)
                        };
                        // A step performed once, read as at top level.
                        let direct = once
                            && *until == e.duration.until
                            && txn.valid_resolved_changes(
                                e,
                                changes,
                                (root, path),
                                saved,
                                announced_x.as_ref(),
                            )
                            && txn.valid_continuous_capture(e, program, what, targets)
                            && match what {
                                SetExpr::Past {
                                    of: Past::Kept { id },
                                    reached: Some(ZoneExpr::Battlefield),
                                    ..
                                } => battlefield_capture(txn, e, program, *id, targets),
                                _ => true,
                            }
                            && (!changes
                                .iter()
                                .any(|c| matches!(c, Change::Controller { .. }))
                                || targets.iter().any(on_battlefield));
                        // CR 400.7, 611.2c: a nested step on the exact
                        // successors a bound pool names, or on the battlefield
                        // set a sequence's first member captures, or on that
                        // set read by a later member (CR 608.2c).
                        let pooled = !path.is_empty()
                            && announced_x.is_none()
                            && matches!(
                                what,
                                SetExpr::Pool {
                                    pool: Ref::BoundVar { .. }
                                } | SetExpr::Matching {
                                    zone: ZoneExpr::Battlefield,
                                    ..
                                } | SetExpr::Past { reached: None, .. }
                            )
                            && *until == e.duration.until
                            && txn.valid_resolved_changes(e, changes, (root, path), saved, None)
                            && txn.valid_continuous_capture(e, program, what, targets);
                        let admitted = until.admits(&Lasts::Changes { what, changes });
                        admitted && (direct || pooled)
                    }
                    // CR 400.7: a permitted card that has since left exile is
                    // a new object; the record stays and no longer applies.
                    (
                        Node::Do(Verb::GrantPlay {
                            what,
                            action,
                            cost,
                            spend,
                            until,
                        }),
                        ResolvedEffectKind::PlayPermission {
                            objects,
                            action: granted,
                            ..
                        },
                    ) => {
                        action == granted
                            && *until == e.duration.until
                            && txn.valid_play_scope(
                                what,
                                e.origin.controller,
                                &e.kind,
                                cost.as_ref(),
                                *spend,
                                false,
                            )
                            && objects.len() <= txn.event_group_limit()
                            && (cost.is_none() || e.target_handles.len() == objects.len() * 4)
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
                    // CR 608.2h: the players read at resolution, in seat
                    // order; one who has since left stays named.
                    (
                        Node::Do(Verb::InstallRule { rule, until }),
                        saved @ (ResolvedEffectKind::PlayerRestriction { players, .. }
                        | ResolvedEffectKind::PlayerKeywords { players, .. }
                        | ResolvedEffectKind::MaximumHandSize { players, .. }),
                    ) => {
                        use mtg_contracts::kir::InstallableRule;
                        let same = match (rule, saved) {
                            (
                                InstallableRule::Player(r),
                                ResolvedEffectKind::PlayerRestriction { action, .. },
                            ) => &r.action == action,
                            (
                                InstallableRule::PlayerKeywords { keywords, .. },
                                ResolvedEffectKind::PlayerKeywords {
                                    keywords: saved, ..
                                },
                            ) => keywords == saved,
                            (
                                InstallableRule::MaximumHandSize { change, .. },
                                ResolvedEffectKind::MaximumHandSize { change: saved, .. },
                            ) => change == saved,
                            _ => false,
                        };
                        let mut seats = txn.state.rules.original_seating.iter();
                        once && *until == e.duration.until
                            && until.admits(&Lasts::Rule(rule))
                            && same
                            && !players.is_empty()
                            && players
                                .iter()
                                .all(|player| seats.any(|seat| seat == player))
                            && e.target_handles.is_empty()
                    }
                    (
                        Node::Do(Verb::InstallRule {
                            rule:
                                rule @ mtg_contracts::kir::InstallableRule::DamageCantBePrevented {
                                    event,
                                },
                            until,
                        }),
                        ResolvedEffectKind::DamageCantBePrevented { kind },
                    ) => {
                        once && *until == e.duration.until
                            && until.admits(&Lasts::Rule(rule))
                            && *kind == event.kind
                            && e.target_handles.is_empty()
                    }
                    // CR 113.10, 611.2a, 611.2f: one caster named as the
                    // rule was installed (who may since have left), the
                    // node's own scope and gift, and a spending spell only
                    // for a `next` rule: an id already issued whose cast,
                    // or announcement still on the stack, is the caster's.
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
                    ) => {
                        once && *until == e.duration.until
                            && until.admits(&Lasts::Rule(rule))
                            && node_rule.admitted()
                            && node_rule.spells == *spells
                            && node_rule.from == *from
                            && node_rule.next == *next
                            && match (&node_rule.gives, gives) {
                                // CR 113.10a: the saved step is this
                                // instruction on the effect's face.
                                (
                                    mtg_contracts::kir::SpellRuleGift::Trigger { .. },
                                    SpellGift::Trigger { step },
                                ) => txn.face_definition(e.origin.face_key()).is_ok_and(|face| {
                                    matches!(
                                        face.grant_steps().get(*step as usize),
                                        Some((_, Verb::InstallRule {
                                            rule: mtg_contracts::kir::InstallableRule::SpellRule(own),
                                            ..
                                        })) if own == node_rule
                                    )
                                }),
                                (
                                    mtg_contracts::kir::SpellRuleGift::CantBeCountered,
                                    SpellGift::CantBeCountered,
                                ) => true,
                                (
                                    mtg_contracts::kir::SpellRuleGift::TapPayment { keyword },
                                    SpellGift::TapPayment { keyword: saved },
                                ) => keyword == saved,
                                (
                                    mtg_contracts::kir::SpellRuleGift::AsThoughFlash,
                                    SpellGift::AsThoughFlash,
                                ) => true,
                                (
                                    mtg_contracts::kir::SpellRuleGift::Cost { change, multiplier },
                                    SpellGift::Cost { change: saved, times },
                                ) => {
                                    change == saved
                                        && multiplier.is_some() == times.is_some()
                                        && times.as_ref().is_none_or(|n| !n.is_negative())
                                }
                                _ => false,
                            }
                            && txn.state.rules.original_seating.contains(caster)
                            && e.target_handles.is_empty()
                            && spent_by
                                // CR 800.4a: an unfinished cast leaves no record
                                // once its caster has left.
                                .is_none_or(|id| {
                                    *next
                                        && spent_by_caster(txn, id).map_or_else(
                                            || !txn.is_live(*caster),
                                            |by| by == *caster,
                                        )
                                })
                    }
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
                            && e.target_handles.len() == 4
                            && txn.state.rules.cards.contains_key(&target.card)
                    }
                    // CR 707.2, 613.2a, 400.7: a copy effect on the one
                    // incarnation it captured, dropped as that one leaves;
                    // its saved values name a printed face (CR 707.2b).
                    (
                        Node::Do(Verb::Continuous(Lasting {
                            hold: Fixed { what, until },
                            changes,
                        })),
                        ResolvedEffectKind::Copy { target, values },
                    ) => {
                        once && *until == e.duration.until
                            && until.admits(&Lasts::Changes { what, changes })
                            && matches!(changes.as_slice(), [Change::Copy { .. }])
                            && txn.valid_continuous_capture(
                                e,
                                program,
                                what,
                                std::slice::from_ref(target),
                            )
                            && txn
                                .current(*target)
                                .is_ok_and(|o| o.zone == Zone::Battlefield)
                            && values.valid(txn)
                    }
                    (
                        Node::Do(Verb::InstallRule {
                            rule:
                                rule @ mtg_contracts::kir::InstallableRule::CantBeReplaced { event },
                            until,
                        }),
                        ResolvedEffectKind::CantBeReplaced {
                            event: saved,
                            bound,
                        },
                    ) => {
                        once && *until == e.duration.until
                            && until.admits(&Lasts::Rule(rule))
                            && event == saved
                            && valid_bindings(txn, e, event, &event.named(), bound)
                    }
                    // CR 502.3, 400.7: a skip of the incarnation bound as it
                    // was installed; it is dropped as that one leaves. Phasing
                    // out is not leaving (CR 702.26d), so the skip stays.
                    (
                        Node::Do(Verb::InstallRule {
                            rule: rule @ mtg_contracts::kir::InstallableRule::UntapSkip { next, .. },
                            until,
                        }),
                        ResolvedEffectKind::UntapSkip {
                            target,
                            next: saved,
                        },
                    ) => {
                        once && *until == e.duration.until
                            && until.admits(&Lasts::Rule(rule))
                            && next == saved
                            && e.target_handles.len() == 4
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
                    ) => {
                        use CombatScope as S;
                        once && *until == e.duration.until
                            && until.admits(&Lasts::Combat(affects.hold()))
                            && combat_rules_bound(txn, e, rules, saved_rules)
                            && match (affects, saved_scope) {
                                (
                                    S::Target {
                                        target:
                                            SetExpr::Past {
                                                of: Past::Kept { id },
                                                ..
                                            },
                                    },
                                    S::Target { target },
                                ) => {
                                    e.target_handles.len() == 4
                                        && txn.state.rules.cards.contains_key(&target.card)
                                        && acted_on_by_step(txn, e, program, *id, &[*target])
                                        && !restricted_twice(txn, e)
                                }
                                // CR 608.2c-d, 611.2c: one member of a choice's
                                // pool; the instruction restricts each once.
                                (
                                    S::Target {
                                        target:
                                            SetExpr::Pool {
                                                pool: Ref::BoundVar { .. },
                                            },
                                    },
                                    S::Target { target },
                                ) => {
                                    e.target_handles.len() == 4
                                        && txn.state.rules.cards.contains_key(&target.card)
                                        && !restricted_twice(txn, e)
                                }
                                // CR 608.2b: one announced member, or one
                                // legal member of an announced group or of a
                                // variable occurrence's sole slot (CR 601.2c).
                                (
                                    S::Target {
                                        target:
                                            SetExpr::One {
                                                object:
                                                    Ref::Target { .. }
                                                    | Ref::AttachedTo
                                                    | Ref::EventObject { .. },
                                            },
                                    },
                                    S::Target { target },
                                ) => {
                                    e.target_handles.len() == 4
                                        && txn.state.rules.cards.contains_key(&target.card)
                                }
                                (
                                    S::Target {
                                        target: SetExpr::Targets { slots },
                                    },
                                    S::Target { target },
                                ) => {
                                    (slots.len() >= 2 || variable_occurrence(txn, e, slots))
                                        && e.target_handles.len() == 4
                                        && txn.state.rules.cards.contains_key(&target.card)
                                }
                                // CR 611.2c: the ability's own source.
                                (
                                    S::Target {
                                        target:
                                            SetExpr::One {
                                                object: Ref::Source,
                                            },
                                    },
                                    S::Target { target },
                                ) => {
                                    *target == e.origin.source
                                        && e.target_handles.len() == 4
                                        && txn.state.rules.cards.contains_key(&target.card)
                                }
                                (
                                    S::Matching { filter, of, except },
                                    S::Matching {
                                        filter: saved,
                                        of: player,
                                        except: other,
                                    },
                                ) => {
                                    filter == saved
                                        && e.target_handles.is_empty()
                                        && of.is_some() == player.is_some()
                                        && player.is_none_or(|player| {
                                            txn.state.rules.original_seating.contains(&player)
                                        })
                                        && other.is_none_or(|other| {
                                            except.is_some()
                                                && txn.state.rules.cards.contains_key(&other.card)
                                        })
                                }
                                _ => false,
                            }
                    }
                    _ => false,
                };
        }
        if !bound {
            return Err("effect definition/provenance invariant".into());
        }
    }

    Ok(())
}

/// CR 601.2a, 601.2i: the player who cast, or is still announcing, the
/// spell `id` names. `None` for an id not yet issued or never a spell.
fn spent_by_caster(txn: &RulesTxn, id: StackId) -> Option<PlayerId> {
    if id.0 >= txn.state.rules.next_stack_id {
        return None;
    }
    let cast = history_query::HistoryId::Cast(id);
    txn.state
        .rules
        .history
        .records
        .iter()
        .rev()
        .find(|record| record.id == cast)
        .map(|record| record.player)
        .or_else(|| {
            txn.state
                .rules
                .stack
                .iter()
                .find(|entry| entry.id == id && entry.kind.is_spell())
                .map(|entry| entry.controller)
        })
}

/// CR 400.7, 608.2h: each name of an installed replacement effect is bound
/// to what the instruction could name, with 4 handles for each object.
fn valid_bindings(
    txn: &RulesTxn,
    effect: &ResolvedEffect,
    event: &ReplacedEvent,
    named: &[Ref],
    bound: &replacement::Bindings,
) -> bool {
    // These bind permanents, and a permanent that left is still authentic.
    let departs = matches!(
        event,
        ReplacedEvent::Destroy { .. } | ReplacedEvent::Move { .. }
    );
    bound.cover(named)
        && effect.target_handles.len() == bound.objects().len() * 4
        && bound.iter().all(|binding| match &binding.to {
            // CR 609.7a: the source a player chose, or what an earlier
            // instruction affected.
            replacement::Bound::Objects { objects } if !departs => {
                matches!(binding.of, Ref::BoundVar { .. } | Ref::Past { .. })
                    && !objects.is_empty()
                    && objects
                        .iter()
                        .all(|id| txn.state.rules.cards.contains_key(&id.card))
            }
            replacement::Bound::Objects { objects } => {
                matches!(binding.of, Ref::Past { .. })
                    && !objects.is_empty()
                    && valid_set_effect_targets(txn, effect, objects)
                    && objects
                        .iter()
                        .enumerate()
                        .all(|(i, id)| valid_move_incarnation(txn, effect, *id, i))
            }
            replacement::Bound::One {
                entity: TargetEntity::Player { player },
            } => match binding.of {
                Ref::Controller { .. } => *player == effect.origin.controller,
                _ => txn.state.rules.original_seating.contains(player),
            },
            replacement::Bound::One {
                entity: TargetEntity::Object { object },
            } => {
                if matches!(binding.of, Ref::Past { .. } | Ref::Controller { .. })
                    || binding.of == Ref::Source && *object != effect.origin.source
                {
                    return false;
                }
                match event {
                    _ if !departs => txn.state.rules.cards.contains_key(&object.card),
                    // A regeneration shield ends as its permanent leaves.
                    ReplacedEvent::Destroy { .. } => {
                        txn.zone(*object) == Some(Zone::Battlefield)
                            && valid_move_incarnation(txn, effect, *object, 0)
                    }
                    _ => match binding.of {
                        Ref::Target { slot } => {
                            valid_move_replacement_target(txn, effect, *object, slot)
                        }
                        _ => valid_move_incarnation(txn, effect, *object, 0),
                    },
                }
            }
        })
}

fn valid_move_replacement_target(
    txn: &RulesTxn,
    effect: &ResolvedEffect,
    target: ObjectId,
    slot: u32,
) -> bool {
    let announced = txn
        .entry(effect.origin.stack_id)
        .map(|entry| txn.bound_object_target(entry, slot as usize) == Some(&target));
    announced.unwrap_or(true) && valid_move_incarnation(txn, effect, target, 0)
}

fn valid_move_incarnation(
    txn: &RulesTxn,
    effect: &ResolvedEffect,
    target: ObjectId,
    index: usize,
) -> bool {
    if txn
        .current(target)
        .is_ok_and(|object| object.zone == Zone::Battlefield)
    {
        return (0..4).all(|viewer| {
            txn.object_handle_id(PlayerId(viewer), target)
                == Ok(&effect.target_handles[index * 4 + viewer as usize])
        });
    }
    // CR 800.4a: what left with its owner made no move.
    if (txn.state.rules.cards.get(&target.card)).is_some_and(|card| !txn.is_live(card.owner)) {
        return true;
    }
    // CR 400.7: the alias persists when its incarnation leaves. The journal
    // replays the installation to authenticate all four retired aliases.
    txn.state.rules.history.records.iter().any(|record| {
        matches!(&record.fact, history_query::HistoryFact::Moved {
            from: Some(Zone::Battlefield), appearance, ..
        } if appearance.object == Some(target))
            && record.turn >= effect.duration.turn
    })
}

fn validate_durations(txn: &RulesTxn) -> Result<(), String> {
    let rules = &txn.state.rules;
    let holds = |effect: &ResolvedEffect| match &effect.duration.until {
        Until::AsLongAs { cond } => txn
            .evaluate_condition(&CondCtx::duration(effect), cond)
            .map(Some),
        _ => Ok(None),
    };
    // CR 500.5a, 511.2: an effect "until end of combat" exists only inside
    // the combat phase that made it; the checker admits it only from a
    // program that runs there, and the phase's end removes it.
    let in_combat = rules.turn.step.phase() == Phase::Combat;
    for effect in rules.effects.iter().chain(&rules.pending_effects) {
        if effect.duration.until == Until::EndOfCombat && !in_combat {
            return Err("end of combat duration invariant".into());
        }
    }
    for effect in &rules.effects {
        let ended = effect.duration.until == Until::DuringNextTurn
            && (effect.next_turn_of() != Some(rules.turn_owner)
                || effect.duration.turn >= rules.turn.number);
        if ended || holds(effect)? == Some(false) {
            return Err("ended duration invariant".into());
        }
    }
    if rules.pending_effects.is_empty() {
        return Ok(());
    }
    // CR 611.2b: a pending effect waits only inside the resolution that
    // created it; `finish_spell` discards any whose bound never held. One
    // "during a player's next turn" outlives it.
    let resolving = |id| rules.resumes(id);
    let mut ids: BTreeSet<_> = rules.effects.iter().map(|effect| effect.id).collect();
    if !rules
        .pending_effects
        .windows(2)
        .all(|rows| rows[0].id < rows[1].id)
    {
        return Err("pending effect order invariant".into());
    }
    for effect in &rules.pending_effects {
        let waits = match effect.duration.until {
            Until::DuringNextTurn => effect.next_turn_of().is_some(),
            _ => resolving(effect.origin.stack_id) && holds(effect)? == Some(false),
        };
        if !waits || !ids.insert(effect.id) {
            return Err("pending duration invariant".into());
        }
    }
    Ok(())
}

fn valid_resolved_changes(
    txn: &RulesTxn,
    effect: &ResolvedEffect,
    changes: &[Change],
    scope: (&Node, &[u32]),
    saved: &[ResolvedChange],
    announced_x: Option<&Quantity>,
) -> bool {
    // CR 608.2d: the domain of the decided choice above the step that
    // binds `var`.
    let domain = |var: u32| {
        let (root, path) = scope;
        (0..path.len()).find_map(|depth| match root.at(&path[..depth])? {
            Node::Choose {
                var: bound,
                chooser: mtg_contracts::kir::ChoiceBy::Decision { .. },
                domain: ChoiceDomain::Value { kind },
                ..
            } if *bound == var => Some(kind),
            _ => None,
        })
    };
    let color_bounds = |var: u32| match domain(var) {
        Some(ValueDomain::Colors { minimum, maximum }) => Some((*minimum, *maximum)),
        _ => None,
    };
    // The value `amount` reads with `x` as the announced X, when it
    // reads nothing else.
    fn derived(amount: &Amount, x: Option<&Quantity>) -> Option<Quantity> {
        match amount {
            Amount::Fixed { value } => Some(value.clone()),
            Amount::Var {
                of: Ref::AnnouncedX,
            } => x.cloned(),
            Amount::Times { factor, of } => {
                let mut value = derived(of, x)?;
                value.multiply(factor);
                Some(value)
            }
            Amount::Sum { terms } => terms.iter().try_fold(Quantity::zero(), |mut sum, term| {
                sum.add(&derived(term, x)?);
                Some(sum)
            }),
            _ => None,
        }
    }
    let delta = |amount: &Amount, value: &Quantity| match derived(amount, announced_x) {
        Some(expected) => expected == *value,
        None => {
            if amount.sign_split().0 {
                *value <= Quantity::zero()
            } else {
                !value.is_negative()
            }
        }
    };
    let ResolvedEffectKind::Continuous { targets, .. } = &effect.kind else {
        return false;
    };
    // CR 611.2c, 613.4c: one delta per captured member. A delta read from
    // each member's own stat keeps its sign (CR 107.1b, 701.10b); any other
    // delta is read once, so every member holds the same value.
    let pump = |amount: &Amount, axis, values: Vec<&Quantity>| {
        amount.is_recipient_signed_stat(axis)
            || (values.windows(2).all(|pair| pair[0] == pair[1])
                && values.first().is_some_and(|value| delta(amount, value)))
    };
    let base = |amount: &Option<Amount>, value: &Option<Quantity>| match (amount, value) {
        (None, None) => true,
        // CR 107.1b, 613.4b: a set base stat keeps its sign.
        (Some(amount), Some(value)) => {
            derived(amount, announced_x).is_none_or(|expected| expected == *value)
        }
        _ => false,
    };
    changes.len() == saved.len()
        && changes.iter().any(RulesTxn::reads_announced_x)
            == announced_x.is_some_and(|x| !x.is_negative())
        && changes
            .iter()
            .zip(saved)
            .all(|(change, saved)| match (change, saved) {
                (
                    Change::PowerToughness { power, toughness },
                    ResolvedChange::PowerToughness { deltas },
                ) => {
                    deltas.len() == targets.len()
                        && pump(
                            power,
                            Stat::Power,
                            deltas.iter().map(|d| &d.power).collect(),
                        )
                        && pump(
                            toughness,
                            Stat::Toughness,
                            deltas.iter().map(|d| &d.toughness).collect(),
                        )
                }
                (
                    Change::SetPowerToughness { power, toughness },
                    ResolvedChange::SetPowerToughness {
                        power: p,
                        toughness: t,
                    },
                ) => base(power, p) && base(toughness, t) && (power != toughness || p == t),
                // CR 108.3: each member still here returns to its live
                // owner; a member whose owner left the game left with it
                // (CR 800.4a).
                (
                    Change::Controller {
                        player:
                            PlayerExpr::OwnerOf {
                                object: Ref::Recipient,
                            },
                    },
                    ResolvedChange::Owners,
                ) => targets.iter().all(|object| {
                    txn.state
                        .rules
                        .objects
                        .get(&object.card)
                        .is_none_or(|current| current.id != *object)
                        || txn
                            .state
                            .rules
                            .cards
                            .get(&object.card)
                            .is_some_and(|card| txn.is_live(card.owner))
                }),
                (
                    Change::Controller { player },
                    ResolvedChange::Controller { player: recipient },
                ) => {
                    txn.is_live(*recipient)
                        && match player {
                            PlayerExpr::Is {
                                who: Ref::Controller { .. },
                            } => *recipient == effect.origin.controller,
                            // CR 608.2h: replay fixes any other player read once.
                            _ => true,
                        }
                }
                (
                    Change::Colors {
                        op,
                        colors: ColorsValue::Chosen { var },
                    },
                    ResolvedChange::Colors { op: saved, colors },
                ) if op == saved => color_bounds(*var).is_some_and(|(minimum, maximum)| {
                    mtg_contracts::kir::colors_within(colors, minimum, maximum)
                }),
                // CR 608.2d, 105.4: the saved keywords name the chosen colours.
                (
                    Change::ColorProtection {
                        colors: ColorsValue::Chosen { var },
                    },
                    ResolvedChange::AddKeywords { keywords },
                ) => keywords
                    .iter()
                    .map(|k| k.fixed_protection_color())
                    .collect::<Option<Vec<_>>>()
                    .is_some_and(|colors| {
                        color_bounds(*var).is_some_and(|(minimum, maximum)| {
                            mtg_contracts::kir::colors_within(&colors, minimum, maximum)
                        })
                    }),
                // CR 608.2d: the saved subtype is one the choice offered.
                (
                    Change::Subtypes {
                        op,
                        family,
                        subtypes: SubtypesValue::Chosen { var },
                    },
                    ResolvedChange::Types {
                        types:
                            Change::Subtypes {
                                op: saved,
                                family: saved_family,
                                subtypes: SubtypesValue::Listed { subtypes },
                            },
                    },
                ) => {
                    (op, family) == (saved, saved_family)
                        && matches!(subtypes.as_slice(), [subtype] if match domain(*var) {
                            Some(ValueDomain::CreatureType) => {
                                mtg_contracts::kir::is_creature_subtype(subtype)
                            }
                            Some(ValueDomain::BasicLandType) => {
                                mtg_contracts::kir::is_basic_land_type(subtype)
                            }
                            _ => false,
                        })
                }
                // CR 113.10a, 611.2c: the saved step is this instruction
                // on the effect's face.
                (Change::GrantAbility { .. }, ResolvedChange::GrantAbility { step }) => txn
                    .face_definition(effect.origin.face_key())
                    .is_ok_and(|face| {
                        matches!(
                            face.grant_steps().get(*step as usize),
                            Some((_, Verb::Continuous(Lasting { changes: own, .. }))) if own == changes
                        )
                    }),
                (change, saved) => RulesTxn::fixed_resolved_change(change, targets.len())
                    .is_ok_and(|c| c.as_ref() == Some(saved)),
            })
}

fn valid_set_effect_targets(txn: &RulesTxn, effect: &ResolvedEffect, targets: &[ObjectId]) -> bool {
    effect.target_handles.len() == targets.len() * 4
        && targets.len() <= txn.event_group_limit()
        && targets.iter().collect::<BTreeSet<_>>().len() == targets.len()
        && targets
            .iter()
            .all(|object| txn.state.rules.cards.contains_key(&object.card))
}

/// CR 601.2c: `Targets{[0]}` read at the effect's own kernel instruction of
/// a program with a variable target count, whose sole slot holds every
/// announced member.
fn variable_occurrence(txn: &RulesTxn, effect: &ResolvedEffect, slots: &[u32]) -> bool {
    slots == [0]
        && txn.origin_programs(&effect.origin).is_ok_and(|programs| {
            programs.iter().any(|program| {
                program.variable_target_count().is_some()
                    && matches!(
                        program.instructions.get(effect.origin.cursor as usize),
                        Some(Instruction::Kernel { source_block, .. })
                            if *source_block == effect.origin.source_block
                    )
            })
        })
}

/// CR 111.1, 611.2c: the `step` before the effect's own created the
/// original incarnation `target`, even after that token left.
fn created_by_step(
    txn: &RulesTxn,
    effect: &ResolvedEffect,
    step: &NamedStep,
    target: ObjectId,
) -> bool {
    let origin = &effect.origin;
    target.incarnation == 0
        && (txn.state.rules.tokens.get(&target.card))
            .and_then(|token| token.origin.as_ref())
            .is_some_and(|created| {
                created.stack_id == origin.stack_id
                    && created.key == origin.source_key
                    && (created.instruction, &created.path) == (step.cursor, &step.path)
            })
}

/// CR 107.3a, 608.2h: `rule` with the {X} it prices at fixed as `saved` has it.
fn fixed_price(mut rule: LiveRule, saved: &LiveRule) -> LiveRule {
    if let (
        CombatRule::Declare {
            says: CombatSays::Price {
                mana, multiplier, ..
            },
            ..
        },
        CombatRule::Declare {
            says: CombatSays::Price { mana: paid, .. },
            ..
        },
    ) = (&mut rule, saved)
        && multiplier.is_some()
        && paid.generic > Quantity::zero()
    {
        *multiplier = None;
        mana.generic = paid.generic.clone();
    }
    rule
}

/// Whether `saved` are the printed combat rules with each player and
/// permanent they name bound: "you" to the effect's controller, any other to
/// one the match has. A rule whose player or permanent was gone is not saved
/// (CR 608.2h).
fn combat_rules_bound(
    txn: &RulesTxn,
    effect: &ResolvedEffect,
    printed: &[CombatRule],
    saved: &[LiveRule],
) -> bool {
    let rules = &txn.state.rules;
    let mut saved = saved.iter().peekable();
    for printed in printed {
        let bound = saved.peek().is_some_and(|saved| {
            let mut named = saved.players();
            let bound = printed.bind(
                |who| {
                    let said = named.next().ok_or(())?;
                    BoundPlayer::bind(who, |one| match (one, said) {
                        (
                            PlayerExpr::Is {
                                who: Ref::Controller { .. },
                            },
                            _,
                        ) => Ok(effect.origin.controller),
                        (_, BoundPlayer::Is(player) | BoundPlayer::AllBut(player))
                            if rules.original_seating.contains(player) =>
                        {
                            Ok(*player)
                        }
                        _ => Err(()),
                    })
                },
                |_| {
                    let object = saved.object().ok_or(())?;
                    let known = rules.cards.contains_key(&object.card);
                    known.then_some(*object).ok_or(())
                },
            );
            bound.is_ok_and(|bound| fixed_price(bound, saved) == **saved)
        });
        let names_another =
            printed.object().is_some() || printed.players().any(|who| !who.all_but().0.is_you());
        if bound {
            saved.next();
        } else if !names_another && printed.multiplier().is_none() {
            return false;
        }
    }
    saved.next().is_none()
}

/// CR 608.2c, 611.2c: whether the instruction that made `effect` also made
/// another one on the same objects, though it acts on each member once.
fn restricted_twice(txn: &RulesTxn, effect: &ResolvedEffect) -> bool {
    let rules = &txn.state.rules;
    rules
        .effects
        .iter()
        .chain(&rules.pending_effects)
        .any(|other| {
            other.id != effect.id
                && other.origin.stack_id == effect.origin.stack_id
                && other.origin.cursor == effect.origin.cursor
                && other.origin.path == effect.origin.path
                && other.kind == effect.kind
        })
}

/// CR 608.2c, 611.2c: an effect over the set the earlier step `id` acted on.
/// Its tokens and its own effect outlast the resolution and are compared; an
/// action that leaves neither (counters, a tap) is proved by its shape.
fn acted_on_by_step(
    txn: &RulesTxn,
    effect: &ResolvedEffect,
    program: &SpellProgram,
    id: u32,
    targets: &[ObjectId],
) -> bool {
    match NamedStep::find(program, effect.origin.cursor, id).and_then(NamedStep::producer) {
        Some((Verb::Continuous { .. }, step)) => captured_by_step(txn, effect, &step, targets),
        Some((Verb::CreateTokens { .. }, step)) => {
            (targets.iter()).all(|&target| created_by_step(txn, effect, &step, target))
        }
        Some(_) => true,
        None => false,
    }
}

/// CR 608.2c, 611.2c: the effect of the earlier `step` came first, lasts as
/// long and holds every target: a step between them may have removed some
/// objects, never added one.
fn captured_by_step(
    txn: &RulesTxn,
    effect: &ResolvedEffect,
    step: &NamedStep,
    targets: &[ObjectId],
) -> bool {
    let rules = &txn.state.rules;
    // CR 800.4a: that effect ends before this one when it gave control to a
    // player who left, or when none of its permanents remains. Accepted-input
    // replay proves the set then.
    if !txn.is_live(effect.origin.controller)
        || !targets
            .iter()
            .any(|&target| txn.is_battlefield_object(target))
    {
        return true;
    }
    rules
        .effects
        .iter()
        .chain(&rules.pending_effects)
        .any(|producer| {
            producer.id < effect.id
                && producer.origin.stack_id == effect.origin.stack_id
                && (producer.origin.cursor, &producer.origin.path) == (step.cursor, &step.path)
                && producer.duration.until == effect.duration.until
                && matches!(&producer.kind, ResolvedEffectKind::Continuous { targets: captured, .. }
                    if targets.iter().all(|target| captured.contains(target)))
        })
}

/// CR 400.7j, 611.2c: reconstruct what the producing step `id` put onto the
/// battlefield, never today's set.
fn battlefield_capture(
    txn: &RulesTxn,
    effect: &ResolvedEffect,
    program: &SpellProgram,
    id: u32,
    targets: &[ObjectId],
) -> bool {
    let origin = &effect.origin;
    let Some(step) = NamedStep::find(program, origin.cursor, id) else {
        return false;
    };
    let supply = step.supply(program);
    let Some((producer, NamedStep { cursor, path, .. })) = step.producer() else {
        return false;
    };
    if !(program.instructions.get(cursor as usize))
        .is_some_and(|Instruction::Kernel { node, .. }| node.performed_once_at(&path).is_some())
    {
        return false;
    }
    if let Verb::CreateTokens { parts, .. } = producer {
        return resolution_triggers::created_members_match(
            txn,
            &tokens::TokenOrigin {
                stack_id: origin.stack_id,
                key: origin.source_key,
                instruction: cursor,
                path,
            },
            origin.source,
            origin.controller,
            parts,
            targets,
        );
    }
    // CR 400.7j, 608.2f: each card the step put onto the battlefield is one
    // confirmed arrival of that one move.
    supply.is_some_and(|supply| supply.enters() && (!supply.one || targets.len() == 1))
        && targets
            .iter()
            .all(|t| confirmed_arrival(txn, effect, producer, std::slice::from_ref(t)))
}

/// CR 611.2e, 400.7: the change belongs only to the successor.
/// An older incarnation's retired handles are authenticated by replay.
fn valid_entry_effect(
    txn: &RulesTxn,
    effect: &ResolvedEffect,
    verb: &Verb,
    targets: &[ObjectId],
) -> bool {
    let ([id], Some(changes)) = (targets, verb.entry_changes()) else {
        return false;
    };
    effect.duration.until == Until::Indefinite
        && txn.valid_set_effect_targets(effect, targets)
        && confirmed_arrival(txn, effect, verb, targets)
        && characteristics::entry_kind(changes, *id).as_ref() == Ok(&effect.kind)
        && txn.state.rules.objects.get(&id.card).map_or_else(
            || txn.is_rowless(*id),
            |o| {
                o.id.incarnation > id.incarnation
                    || (o.id == *id
                        && o.zone == Zone::Battlefield
                        && (0..4).all(|v| {
                            txn.object_handle_id(PlayerId(v), *id)
                                == Ok(&effect.target_handles[v as usize])
                        }))
            },
        )
}

/// CR 400.7: check the exact arrival whether the Move itself or a
/// following instruction applies the effect.
fn confirmed_arrival(
    txn: &RulesTxn,
    effect: &ResolvedEffect,
    producer: &Verb,
    targets: &[ObjectId],
) -> bool {
    let [successor] = targets else { return false };
    if successor.incarnation == 0 {
        return false;
    }
    let rules = &txn.state.rules;
    let owner = rules.cards[&successor.card].owner;
    // History rotates after the previous turn. Replay or the committed
    // snapshot digest binds older arrivals to their original invocation.
    let turn = effect.duration.turn;
    turn < rules.turn.number.saturating_sub(1)
        || rules
            .history
            .confirms_entry(turn, producer, owner, *successor, None)
}

fn valid_continuous_capture(
    txn: &RulesTxn,
    effect: &ResolvedEffect,
    program: &SpellProgram,
    what: &SetExpr,
    targets: &[ObjectId],
) -> bool {
    let exiled = matches!(
        what,
        SetExpr::Past {
            reached: Some(ZoneExpr::Exile),
            ..
        }
    );
    !targets.is_empty()
        && txn.valid_set_effect_targets(effect, targets)
        && targets.iter().all(|id| {
            txn.state.rules.objects.get(&id.card).map_or_else(
                || txn.is_rowless(*id),
                |current| {
                    id.incarnation < current.id.incarnation
                        || (current.id == *id
                            && if exiled {
                                current.zone == Zone::Exile && current.exiled_face_down.is_none()
                            } else {
                                matches!(current.zone, Zone::Battlefield | Zone::Stack)
                            })
                },
            )
        })
        && match what {
            SetExpr::One {
                object: Ref::Source,
            } => targets == [effect.origin.source],
            // CR 603.2, 608.2c: the one object a trigger's event
            // names ("whenever a creature attacks, it gets ...").
            SetExpr::One {
                object: Ref::Target { .. } | Ref::EventObject { .. } | Ref::AttachedTo,
            }
            | SetExpr::Past {
                reached: Some(ZoneExpr::Stack),
                ..
            } => {
                // CR 400.7a: a spell's change carried to its permanent.
                targets.len() == 1
                    || matches!(targets, [spell, permanent]
                        if spell.card == permanent.card && spell.incarnation < permanent.incarnation)
            }
            // CR 603.7c, 611.2c: a delayed trigger's effect on the one object
            // it took, no step of its own. Replay proves its exact identity.
            SetExpr::Past {
                of: Past::Kept { id },
                reached: None,
                ..
            } if NamedStep::find(program, effect.origin.cursor, *id).is_none() => {
                // CR 400.7a: what a play permission gives the spell follows it
                // to the permanent it becomes.
                targets.len() == 1
                    || effect.origin.permission.is_some()
                        && matches!(targets, [spell, permanent]
                            if spell.card == permanent.card
                                && spell.incarnation < permanent.incarnation)
            }
            SetExpr::Past { .. } if exiled => true,
            SetExpr::Past {
                reached: Some(ZoneExpr::Battlefield),
                ..
            } => {
                targets.windows(2).all(|pair| pair[0] < pair[1])
                    && targets.iter().enumerate().all(|(index, &id)| {
                        // Retired handles are authenticated by replay. An
                        // active handle belongs to this exact incarnation.
                        txn.current(id).is_err()
                            || (txn.zone(id) == Some(Zone::Battlefield)
                                && valid_move_incarnation(txn, effect, id, index))
                    })
            }
            // CR 115.3, 608.2b: distinct members of the announced group, at
            // most one per slot, or any number from a variable occurrence's
            // sole slot (CR 601.2c).
            SetExpr::EventMembers { .. } => {
                targets.len() <= txn.event_group_limit()
                    && targets
                        .iter()
                        .enumerate()
                        .all(|(i, t)| !targets[..i].contains(t))
            }
            SetExpr::Targets { slots } => {
                (targets.len() <= slots.len() || variable_occurrence(txn, effect, slots))
                    && targets
                        .iter()
                        .enumerate()
                        .all(|(i, t)| !targets[..i].contains(t))
            }
            SetExpr::Pool {
                pool: Ref::BoundVar { .. },
            } => targets.windows(2).all(|pair| pair[0] < pair[1]),
            SetExpr::Matching {
                zone: ZoneExpr::Battlefield,
                ..
            } => targets.windows(2).all(|w| w[0].card < w[1].card),
            SetExpr::Past {
                of: Past::Kept { id },
                reached: None,
                ..
            } => {
                targets.windows(2).all(|pair| pair[0] < pair[1])
                    && acted_on_by_step(txn, effect, program, *id, targets)
            }
            _ => false,
        }
}
