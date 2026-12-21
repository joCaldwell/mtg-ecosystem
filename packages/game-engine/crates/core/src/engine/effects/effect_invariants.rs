use super::*;
use mtg_contracts::kir::{self, ChoiceDomain, ColorsValue, Stat, ValueDomain};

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

    /// CR 608.2c, 611.2c: a later sequence member's effect over the set
    /// the sequence's first member captured. That member's effect came
    /// first from the same resolution and instruction, lasts as long and
    /// holds every target: a member between them may have removed some
    /// objects, never added one.
    #[inline]
    pub(super) fn captured_by_sibling(
        &self,
        effect: &ResolvedEffect,
        targets: &[ObjectId],
    ) -> bool {
        captured_by_sibling(self, effect, targets)
    }

    #[inline]
    pub(super) fn valid_continuous_capture(
        &self,
        effect: &ResolvedEffect,
        what: &SetExpr,
        targets: &[ObjectId],
    ) -> bool {
        valid_continuous_capture(self, effect, what, targets)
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
            || matches!(
                e.origin.activated_ability,
                Some(ActivatedAbilityIdentity::Gained { .. })
            )
        {
            return Err("effect origin stack identity invariant".into());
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

        prevention_fits_its_view(&e.kind)?;

        let programs = txn.origin_programs(&e.origin)?;
        let instructions = programs
            .iter()
            .filter_map(|p| p.instructions.get(e.origin.cursor as usize));
        let path = e.origin.path.as_slice();
        let mut bound = false;
        for Instruction::Kernel {
            node: root,
            source_block,
        } in instructions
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
                        Node::Do(Verb::InstallReplacement {
                            rule: mtg_contracts::kir::ReplacementRule::Destruction { what },
                            until: Until::EndOfTurn,
                        }),
                        ResolvedEffectKind::RegenerationShield { target },
                    ) => {
                        once && e.duration.until == Until::EndOfTurn
                            && txn
                                .current(*target)
                                .is_ok_and(|o| o.zone == Zone::Battlefield)
                            && e.target_handles.len() == 4
                            && (0..4).all(|viewer| {
                                txn.object_handle_id(PlayerId(viewer), *target).is_ok_and(
                                    |handle| *handle == e.target_handles[viewer as usize],
                                )
                            })
                            && match what {
                                SetExpr::One {
                                    object: Ref::Source,
                                } => *target == e.origin.source,
                                // CR 301.5f, 608.2h: the source's host, or its
                                // last known host, at resolution.
                                SetExpr::One {
                                    object: Ref::Target { .. } | Ref::AttachedTo,
                                } => true,
                                _ => false,
                            }
                    }
                    (
                        Node::Do(Verb::InstallReplacement {
                            rule:
                                rule @ mtg_contracts::kir::ReplacementRule::Move {
                                    from,
                                    to,
                                    instead,
                                    ..
                                },
                            until: Until::EndOfTurn,
                        }),
                        ResolvedEffectKind::MoveReplacement {
                            affects,
                            from: saved_from,
                            to: saved_to,
                            instead: saved_instead,
                        },
                    ) => {
                        once && e.duration.until == Until::EndOfTurn
                            && from == saved_from
                            && to == saved_to
                            && instead == saved_instead
                            && match (rule.battlefield_exile_subject(), affects) {
                                (
                                    Some(MoveSubject::Target { target: slot }),
                                    MoveSubject::Target { target },
                                ) => valid_move_replacement_target(txn, e, *target, slot),
                                (
                                    Some(MoveSubject::Matching { filter }),
                                    MoveSubject::Matching { filter: saved },
                                ) => &filter == saved && e.target_handles.is_empty(),
                                (
                                    Some(MoveSubject::Captured { filter, .. }),
                                    MoveSubject::Captured {
                                        objects,
                                        filter: saved,
                                    },
                                ) => {
                                    &filter == saved
                                        && !objects.is_empty()
                                        && valid_set_effect_targets(txn, e, objects)
                                        && objects
                                            .iter()
                                            .enumerate()
                                            .all(|(i, id)| valid_move_incarnation(txn, e, *id, i))
                                }
                                _ => false,
                            }
                    }
                    (
                        Node::Do(verb @ Verb::Move { .. }),
                        ResolvedEffectKind::Continuous { targets, .. },
                    ) => path.is_empty() && valid_entry_effect(txn, e, verb, targets),
                    (
                        Node::Do(Verb::Continuous {
                            what,
                            changes,
                            until,
                        }),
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
                            && txn.valid_continuous_capture(e, what, targets)
                            && match what {
                                SetExpr::LiveResult {
                                    step,
                                    zone: kir::ResultZone::Battlefield,
                                    ..
                                } => battlefield_capture(txn, e, root, *step, targets),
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
                                } | SetExpr::Pool {
                                    pool: Ref::StepResult {
                                        step: 0,
                                        role: StepRole::Objects
                                    }
                                }
                            )
                            && *until == e.duration.until
                            && txn.valid_resolved_changes(e, changes, (root, path), saved, None)
                            && txn.valid_continuous_capture(e, what, targets);
                        // CR 611.2a-b: the kind admits the stored duration.
                        let admitted = mtg_contracts::kir::ContinuousKind::duration_refusal(
                            what, changes, until,
                        )
                        .is_none();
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
                    (
                        Node::Do(Verb::InstallReplacement {
                            rule: mtg_contracts::kir::ReplacementRule::Damage { prevention },
                            until: Until::EndOfTurn,
                        }),
                        kind @ ResolvedEffectKind::PreventDamage {
                            kind: saved_kind,
                            to,
                            by,
                            remaining,
                            after,
                        },
                    ) => {
                        use mtg_contracts::kir::{
                            DamageTo, PlayerExpr, PreventionShield, PreventionSources,
                        };
                        let known =
                            |object: &ObjectId| txn.state.rules.cards.contains_key(&object.card);
                        once && e.duration.until == Until::EndOfTurn
                            && *saved_kind == prevention.kind
                            && *after == prevention.after
                            && match (&prevention.to, to.as_deref()) {
                                (Some(DamageTo::Attacked { .. }), _) => false,
                                (None, None) => true,
                                (Some(DamageTo::Ref { who: Ref::Target { .. } }), Some([entity])) => {
                                    match entity {
                                        TargetEntity::Player { player } => {
                                            txn.state.rules.original_seating.contains(player)
                                        }
                                        TargetEntity::Object { object } => known(object),
                                    }
                                }
                                (Some(DamageTo::Ref { who: Ref::Controller { .. } }), Some(seats)) => {
                                    seats == [TargetEntity::Player { player: e.origin.controller }]
                                }
                                (Some(DamageTo::Players { players: PlayerExpr::EachPlayer }), Some(seats)) => {
                                    seats.windows(2).all(|pair| pair[0] < pair[1])
                                        && seats.iter().all(|entity| matches!(entity,
                                            TargetEntity::Player { player }
                                                if txn.state.rules.original_seating.contains(player)))
                                        && txn.live_players().into_iter().all(|player|
                                            seats.contains(&TargetEntity::Player { player }))
                                }
                                _ => false,
                            }
                            && match (&prevention.by, by) {
                                (None, None) => true,
                                (
                                    Some(PreventionSources::One { .. }),
                                    Some(damage_rules::PreventedSources::One { object }),
                                ) => known(object),
                                (
                                    Some(PreventionSources::Matching { filter }),
                                    Some(damage_rules::PreventedSources::Matching {
                                        filter: saved,
                                    }),
                                ) => filter == saved,
                                _ => false,
                            }
                            && match (&prevention.shield, remaining) {
                                (PreventionShield::All, None) => true,
                                (PreventionShield::Next { amount }, Some(left)) => {
                                    *left > Quantity::zero() && left <= amount
                                }
                                _ => false,
                            }
                            && e.target_handles.len()
                                == if RulesTxn::prevention_object(kind).is_some() {
                                    4
                                } else {
                                    0
                                }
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
                            && rule.admits_until(until)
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
                            && rule.admits_until(until)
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
                            && rule.admits_until(until)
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
                                _ => false,
                            }
                            && txn.state.rules.original_seating.contains(caster)
                            && e.target_handles.is_empty()
                            && spent_by
                                .is_none_or(|id| *next && spent_by_caster(txn, id) == Some(*caster))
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
                            && rule.admits_until(until)
                            && abilities == saved
                            && e.target_handles.len() == 4
                            && txn.state.rules.cards.contains_key(&target.card)
                    }
                    // CR 707.2, 613.2a, 400.7: a copy effect on the one
                    // incarnation it captured, dropped as that one leaves;
                    // its saved values name a printed face (CR 707.2b).
                    (
                        Node::Do(
                            verb @ Verb::Continuous {
                                what,
                                changes,
                                until,
                            },
                        ),
                        ResolvedEffectKind::Copy { target, values },
                    ) => {
                        once && *until == e.duration.until
                            && verb.continuous_admits_until() == Some(true)
                            && matches!(changes.as_slice(), [Change::Copy { .. }])
                            && txn.valid_continuous_capture(e, what, std::slice::from_ref(target))
                            && txn
                                .current(*target)
                                .is_ok_and(|o| o.zone == Zone::Battlefield)
                            && values.valid(txn)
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
                            && rule.admits_until(until)
                            && next == saved
                            && e.target_handles.len() == 4
                            && txn
                                .current(*target)
                                .is_ok_and(|o| o.zone == Zone::Battlefield)
                    }
                    (
                        Node::Do(Verb::RestrictCombat {
                            affects,
                            restriction,
                            until,
                        }),
                        ResolvedEffectKind::CombatProhibition {
                            affects: saved_scope,
                            restriction: saved_restriction,
                        },
                    ) => {
                        use CombatProhibitionScope as S;
                        once && *until == e.duration.until
                            && affects.admits_until(until)
                            && match saved_restriction {
                                mtg_contracts::kir::CombatRequirement::AttackPlayer { player } => {
                                    *player != e.origin.controller
                                        && txn.state.rules.original_seating.contains(player)
                                        && restriction.resolve(Some(*player)).as_ref()
                                            == Some(saved_restriction)
                                }
                                // CR 109.5: "you" is the effect's controller.
                                mtg_contracts::kir::CombatRequirement::CantAttackPlayer {
                                    player,
                                    ..
                                } => {
                                    *player == e.origin.controller
                                        && restriction.resolve(Some(*player)).as_ref()
                                            == Some(saved_restriction)
                                }
                                _ => restriction.resolve(None).as_ref() == Some(saved_restriction),
                            }
                            && match (affects, saved_scope) {
                                (
                                    S::Target {
                                        target:
                                            SetExpr::Pool {
                                                pool: Ref::StepResult { step, .. },
                                            },
                                    },
                                    S::Target { target },
                                ) => {
                                    e.target_handles.len() == 4
                                        && created_by_sibling(txn, e, *step, *target)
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
                                                object: Ref::Target { .. } | Ref::AttachedTo,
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
                                (S::Matching { filter }, S::Matching { filter: saved }) => {
                                    filter == saved && e.target_handles.is_empty()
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

/// The whole precondition of a prevention shield's view (`projection.rs`)
/// and of its saved handles: a `to` of two or more entities holds only
/// players (`to_players`), and the row names at most one object across `to`
/// and `by` (`to_object` or `by_object`), the one object whose 4 handles
/// `prevention_object` captures. It holds for every row, independently of
/// the provenance match below; the checker admits no other shape
/// (`kir::check::modify`, `audit_resolved_prevention`).
///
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

/// A PR that admits a multi-object, mixed or recipient-plus-named-source
/// shield replaces this check and owes, together: saved handles for each
/// object (4 per object, in announced order), the view's object list, and
/// real-card witnesses.
pub(super) fn prevention_fits_its_view(kind: &ResolvedEffectKind) -> Result<(), String> {
    let ResolvedEffectKind::PreventDamage { to, by, .. } = kind else {
        return Ok(());
    };
    let to = to.as_deref().unwrap_or_default();
    let to_objects = to
        .iter()
        .filter(|entity| matches!(entity, TargetEntity::Object { .. }))
        .count();
    let by_object = matches!(by, Some(damage_rules::PreventedSources::One { .. }));
    if (to.len() > 1 && to_objects > 0) || to_objects + usize::from(by_object) > 1 {
        return Err("prevention shield invariant: the view sends to_players, \
                    to_object and by_object, and 4 handles capture one object"
            .into());
    }
    Ok(())
}

fn valid_move_replacement_target(
    txn: &RulesTxn,
    effect: &ResolvedEffect,
    target: ObjectId,
    slot: u32,
) -> bool {
    let origin = &effect.origin;
    if origin.granted.is_some()
        || origin.activated_ability.is_some()
        || effect.target_handles.len() != 4
        || txn.entry(origin.stack_id).is_ok_and(|entry| {
            !entry.kind.is_spell() || txn.bound_object_target(entry, slot as usize) != Some(&target)
        })
    {
        return false;
    }
    valid_move_incarnation(txn, effect, target, 0)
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
    // CR 400.7: the alias persists when its incarnation leaves. The journal
    // replays the installation to authenticate all four retired aliases.
    txn.state.rules.history.records.iter().any(|record| {
        matches!(&record.fact, history_query::HistoryFact::Moved {
            from: Some(Zone::Battlefield), appearance, ..
        } if appearance.object == Some(target))
            && record.turn == effect.duration.turn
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
        if holds(effect)? == Some(false) {
            return Err("ended duration invariant".into());
        }
    }
    if rules.pending_effects.is_empty() {
        return Ok(());
    }
    // CR 611.2b: a pending effect waits only inside the resolution that
    // created it; `finish_spell` discards any whose bound never held.
    let resolving = |id| rules.frame.holds(&rules.frames, id);
    let mut ids: BTreeSet<_> = rules.effects.iter().map(|effect| effect.id).collect();
    if !rules
        .pending_effects
        .windows(2)
        .all(|rows| rows[0].id < rows[1].id)
    {
        return Err("pending effect order invariant".into());
    }
    for effect in &rules.pending_effects {
        if !resolving(effect.origin.stack_id)
            || holds(effect)? != Some(false)
            || !ids.insert(effect.id)
        {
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
    // CR 105.4, 608.2d: the bounds of the decided colour choice above the
    // step that binds `var`.
    let color_bounds = |var: u32| {
        let (root, path) = scope;
        (0..path.len()).find_map(|depth| match root.at(&path[..depth])? {
            Node::Choose {
                var: bound,
                chooser: mtg_contracts::kir::ChoiceBy::Decision { .. },
                domain:
                    ChoiceDomain::Value {
                        kind: ValueDomain::Colors { minimum, maximum },
                    },
                ..
            } if *bound == var => Some((*minimum, *maximum)),
            _ => None,
        })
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
                            PlayerExpr::Is {
                                who: Ref::Target { .. },
                            } => true,
                            _ => false,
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
                // CR 113.10a, 611.2c: the saved step is this instruction
                // on the effect's face.
                (Change::GrantAbility { .. }, ResolvedChange::GrantAbility { step }) => txn
                    .face_definition(effect.origin.face_key())
                    .is_ok_and(|face| {
                        matches!(
                            face.grant_steps().get(*step as usize),
                            Some((_, Verb::Continuous { changes: own, .. })) if own == changes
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

/// CR 111.1, 611.2c: both effects name original incarnations created by
/// the same instruction's earlier sibling, even after those tokens left.
fn created_by_sibling(
    txn: &RulesTxn,
    effect: &ResolvedEffect,
    step: u32,
    target: ObjectId,
) -> bool {
    let origin = &effect.origin;
    target.incarnation == 0 && txn.state.rules.tokens.get(&target.card)
        .and_then(|token| token.origin.as_ref())
        .is_some_and(|created| created.stack_id == origin.stack_id
            && created.key == origin.source_key
            && created.instruction == origin.cursor
            && matches!((origin.path.split_last(), created.path.split_last()),
                (Some((later, a)), Some((earlier, b))) if a == b && *earlier == step && earlier < later))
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

fn captured_by_sibling(txn: &RulesTxn, effect: &ResolvedEffect, targets: &[ObjectId]) -> bool {
    let rules = &txn.state.rules;
    rules
        .effects
        .iter()
        .chain(&rules.pending_effects)
        .any(|producer| {
            producer.id < effect.id
                && producer.origin.stack_id == effect.origin.stack_id
                && producer.origin.cursor == effect.origin.cursor
                && producer.origin.source_block == effect.origin.source_block
                && producer.duration.until == effect.duration.until
                && matches!(&producer.kind, ResolvedEffectKind::Continuous { targets: captured, .. }
                    if targets.iter().all(|target| captured.contains(target)))
        })
}

/// CR 400.7j, 611.2c: reconstruct the producing sibling, never today's
/// set. A guarded action's child is part of its durable address.
fn battlefield_capture(
    txn: &RulesTxn,
    effect: &ResolvedEffect,
    root: &Node,
    step: u32,
    targets: &[ObjectId],
) -> bool {
    let origin = &effect.origin;
    let mut path = origin.path.clone();
    let nodes = loop {
        let Some(reader) = path.pop() else {
            return false;
        };
        match root.performed_once_at(&path) {
            Some(Node::Seq(nodes)) if step < reader => break nodes,
            Some(
                Node::If { .. }
                | Node::Optional { .. }
                | Node::IfPays { .. }
                | Node::UnlessPays { .. },
            ) => {}
            _ => return false,
        }
    };
    let Some((producer, child)) = nodes.get(step as usize).and_then(kir::step_producer_verb) else {
        return false;
    };
    path.push(step);
    path.extend(child);
    let mass_return = kir::mass_return(producer);
    if !(mass_return || kir::battlefield_producer(producer, &nodes[..step as usize]))
        || root.performed_once_at(&path).is_none()
    {
        return false;
    }
    if let Verb::CreateTokens { parts, .. } = producer {
        return resolution_triggers::created_members_match(
            txn,
            &tokens::TokenOrigin {
                stack_id: origin.stack_id,
                key: origin.source_key,
                instruction: origin.cursor,
                path,
            },
            origin.source,
            origin.controller,
            parts,
            targets,
        );
    }
    // CR 400.7j, 608.2f: each card a mass return put onto the
    // battlefield is one confirmed arrival of that one move.
    if mass_return {
        return targets
            .iter()
            .all(|t| confirmed_arrival(txn, effect, producer, std::slice::from_ref(t)));
    }
    confirmed_arrival(txn, effect, producer, targets)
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
    what: &SetExpr,
    targets: &[ObjectId],
) -> bool {
    let exiled = matches!(
        what,
        SetExpr::LiveResult {
            zone: mtg_contracts::kir::ResultZone::Exile,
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
            | SetExpr::LiveResult {
                zone: mtg_contracts::kir::ResultZone::Stack,
                ..
            } => {
                // CR 400.7a: a spell's change carried to its permanent.
                targets.len() == 1
                    || matches!(targets, [spell, permanent]
                        if spell.card == permanent.card && spell.incarnation < permanent.incarnation)
            }
            // CR 603.7c, 611.2c: the admitted delayed continuous effect
            // captures one event object. Replay proves its exact identity.
            SetExpr::Captured {} => targets.len() == 1,
            SetExpr::LiveResult { .. } if exiled => true,
            SetExpr::LiveResult {
                zone: kir::ResultZone::Battlefield,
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
            SetExpr::Pool {
                pool:
                    Ref::StepResult {
                        step,
                        role: StepRole::Objects,
                    },
            } => {
                targets.windows(2).all(|pair| pair[0] < pair[1])
                    && ((*step == 0 && txn.captured_by_sibling(effect, targets))
                        || targets
                            .iter()
                            .all(|&target| created_by_sibling(txn, effect, *step, target)))
            }
            _ => false,
        }
}
