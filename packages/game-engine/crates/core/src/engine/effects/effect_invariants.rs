use super::*;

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
    /// keeps its sign, and replay authenticates its value.
    #[inline]
    pub(super) fn valid_resolved_changes(
        &self,
        effect: &ResolvedEffect,
        changes: &[Change],
        saved: &[ResolvedChange],
        announced_x: Option<&Quantity>,
    ) -> bool {
        valid_resolved_changes(self, effect, changes, saved, announced_x)
    }

    /// Structural validation for a captured set. Replay authenticates the
    /// exact membership at resolution (CR 611.2c).
    #[inline]
    pub(super) fn valid_set_effect_targets(
        &self,
        effect: &ResolvedEffect,
        targets: &[ObjectId],
        admissible: impl Fn(&Characteristics) -> bool,
    ) -> bool {
        valid_set_effect_targets(self, effect, targets, admissible)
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

    // CR 110.4: a permanent capture admits printed permanent types only.
    #[inline]
    pub(super) fn valid_permanent_capture(
        &self,
        effect: &ResolvedEffect,
        targets: &[ObjectId],
    ) -> bool {
        valid_permanent_capture(self, effect, targets)
    }

    #[inline]
    pub(super) fn valid_modify_capture(
        &self,
        effect: &ResolvedEffect,
        what: &SetExpr,
        targets: &[ObjectId],
    ) -> bool {
        valid_modify_capture(self, effect, what, targets)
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
                // CR 712.18: only a transforming card's program can come
                // from a face other than the one its incarnation has.
                || (e.origin.source_face != e.origin.source.face
                    && !txn.definition(e.origin.source.card)?.transforms())
        {
            return Err("effect origin stack identity invariant".into());
        }
        // CR 113.7a, 113.10a: exactly a granted ability's effect names its
        // grant, the same grant its activated identity names, read from a
        // face of the grantor (CR 712.18).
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
                || (granted.face != granted.grant.grantor.face
                    && !txn.definition(granted.grant.grantor.card)?.transforms())
            {
                return Err("effect origin grant invariant".into());
            }
        } else if granted_activation.is_some() {
            return Err("effect origin grant invariant".into());
        }

        let programs = txn.origin_programs(&e.origin)?;
        let instructions = programs
            .iter()
            .filter_map(|p| p.instructions.get(e.origin.cursor as usize));
        let mut bound = false;
        for instruction in instructions {
            bound |= match (instruction, &e.kind) {
                (
                    kernel!(InstallReplacement { rule: mtg_contracts::kir::ReplacementRule::Destruction { what }, until: Until::EndOfTurn } @ source_block),
                    ResolvedEffectKind::RegenerationShield { target },
                ) => {
                    *source_block == e.origin.source_block
                        && e.duration.until == Until::EndOfTurn
                        && txn
                            .current(*target)
                            .is_ok_and(|o| o.zone == Zone::Battlefield)
                        && e.target_handles.len() == 4
                        && (0..4).all(|viewer| {
                            txn.object_handle_id(PlayerId(viewer), *target)
                                .is_ok_and(|handle| *handle == e.target_handles[viewer as usize])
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
                    kernel!(Continuous { what, changes, until } @ source_block),
                    ResolvedEffectKind::Continuous {
                        targets,
                        changes: saved,
                        announced_x,
                    },
                ) => {
                    *source_block == e.origin.source_block
                        && *until == e.duration.until
                        && txn.valid_resolved_changes(e, changes, saved, announced_x.as_ref())
                        && if changes
                            .iter()
                            .any(|c| matches!(c, Change::PowerToughness { .. }))
                        {
                            txn.valid_modify_capture(e, what, targets)
                        } else {
                            txn.valid_continuous_capture(e, what, targets)
                        }
                        && (!changes
                            .iter()
                            .any(|c| matches!(c, Change::Controller { .. }))
                            || targets.iter().any(|&object| {
                                txn.current(object)
                                    .is_ok_and(|o| o.zone == Zone::Battlefield)
                            }))
                }
                // CR 608.2c: one member of a per-player control change
                // ("each player gains control of all creatures they
                // own") gives that live player the cards they own.
                (
                    Instruction::Kernel {
                        node:
                            Node::ForEach {
                                var,
                                over: mtg_contracts::kir::Domain::Players { .. },
                                body,
                            },
                        source_block,
                    },
                    ResolvedEffectKind::Continuous {
                        targets,
                        changes: saved,
                        announced_x: None,
                    },
                ) => {
                    let duration = &e.duration.until;
                    let owner = PlayerExpr::Is {
                        who: Ref::BoundVar { id: *var },
                    };
                    matches!(&**body, Node::Do(Verb::Continuous {
                                what: what @ SetExpr::Matching { filter, .. },
                                changes,
                                until,
                            }) if until == duration
                                && matches!(changes.as_slice(), [Change::Controller { player }] if *player == owner)
                                && filter.0.contains(&Atom::OwnedBy { player: owner.clone() })
                                && txn.valid_continuous_capture(e, what, targets))
                        && *source_block == e.origin.source_block
                        && matches!(saved.as_slice(), [ResolvedChange::Controller { player: recipient }]
                        if txn.is_live(*recipient)
                            && targets.iter().all(|object| {
                                txn.state
                                    .rules
                                    .cards
                                    .get(&object.card)
                                    .is_some_and(|card| card.owner == *recipient)
                            }))
                        && targets.iter().any(|&object| {
                            txn.current(object)
                                .is_ok_and(|o| o.zone == Zone::Battlefield)
                        })
                }
                // CR 400.7: a permitted card that has since left exile is
                // a new object; the record stays and no longer applies.
                (
                    Instruction::Kernel { node, source_block },
                    ResolvedEffectKind::PlayPermission {
                        zone,
                        objects,
                        filter,
                        action: granted,
                    },
                ) => {
                    *source_block == e.origin.source_block
                        && local_node(node, &|node| {
                            matches!(node, Node::Do(Verb::GrantPlay { what, action, until })
                                    if action == granted && *until == e.duration.until
                                        && txn.valid_play_scope(what, e.origin.controller, *zone, objects, filter.as_ref(), false))
                        })
                        && objects.len() <= txn.event_group_limit()
                        && objects.windows(2).all(|pair| pair[0] < pair[1])
                }
                (
                    kernel!(AdditionalLandPlays { amount, .. } @ source_block),
                    ResolvedEffectKind::AdditionalLandPlays { count },
                ) => {
                    *source_block == e.origin.source_block
                        && e.duration.until == Until::EndOfTurn
                        && amount.as_fixed() == Some(count)
                        && *count > Quantity::zero()
                        && e.target_handles.is_empty()
                }
                // CR 400.7, 611.2c: a step inside an evaluated program
                // on the exact successors a bound pool names, or on the
                // battlefield set a sequence's first member captures,
                // or on that set read by a later member (CR 608.2c).
                (
                    Instruction::Kernel { node, source_block },
                    ResolvedEffectKind::Continuous {
                        targets,
                        changes: saved,
                        announced_x: None,
                    },
                ) if node.verb().is_none() => {
                    *source_block == e.origin.source_block
                        && local_node(node, &|node| {
                            matches!(node, Node::Do(Verb::Continuous {
                                what: what @ (SetExpr::Pool { pool: Ref::BoundVar { .. } }
                                    | SetExpr::Matching { zone: ZoneExpr::Battlefield, .. }
                                    | SetExpr::Pool { pool: Ref::StepResult { step: 0, role: StepRole::Objects } }),
                                changes,
                                until,
                            }) if *until == e.duration.until
                                && txn.valid_resolved_changes(e, changes, saved, None)
                                && if changes
                                    .iter()
                                    .any(|c| matches!(c, Change::PowerToughness { .. }))
                                {
                                    txn.valid_modify_capture(e, what, targets)
                                } else {
                                    txn.valid_continuous_capture(e, what, targets)
                                })
                        })
                }
                (
                    kernel!(InstallReplacement { rule: mtg_contracts::kir::ReplacementRule::Damage { prevention }, until: Until::EndOfTurn } @ source_block),
                    kind @ ResolvedEffectKind::PreventDamage {
                        kind: saved_kind,
                        to,
                        by,
                        remaining,
                    },
                ) => {
                    use mtg_contracts::kir::{PreventionShield, PreventionSources};
                    let known =
                        |object: &ObjectId| txn.state.rules.cards.contains_key(&object.card);
                    *source_block == e.origin.source_block
                        && e.duration.until == Until::EndOfTurn
                        && *saved_kind == prevention.kind
                        && to.is_some() == prevention.to.is_some()
                        && match to {
                            Some(TargetEntity::Player { player }) => player.0 < 4,
                            Some(TargetEntity::Object { object }) => known(object),
                            None => true,
                        }
                        && match (&prevention.by, by) {
                            (None, None) => true,
                            (
                                Some(PreventionSources::One { .. }),
                                Some(damage_rules::PreventedSources::One { object }),
                            ) => known(object),
                            (
                                Some(PreventionSources::Matching { filter }),
                                Some(damage_rules::PreventedSources::Matching { filter: saved }),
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
                (
                    kernel!(RestrictCombat { affects, restriction, .. } @ source_block),
                    ResolvedEffectKind::CombatProhibition {
                        affects: saved_scope,
                        restriction: saved_restriction,
                    },
                ) => {
                    use CombatProhibitionScope as S;
                    *source_block == e.origin.source_block
                        && e.duration.until == Until::EndOfTurn
                        && restriction == saved_restriction
                        && match (affects, saved_scope) {
                            (
                                S::Target {
                                    target: Ref::Target { .. } | Ref::AttachedTo,
                                },
                                S::Target { target },
                            ) => {
                                e.target_handles.len() == 4
                                    && txn.state.rules.cards.contains_key(&target.card)
                            }
                            // CR 611.2c: the ability's own source.
                            (
                                S::Target {
                                    target: Ref::Source,
                                },
                                S::Target { target },
                            ) => {
                                *target == e.origin.source
                                    && e.target_handles.len() == 4
                                    && txn.state.rules.cards.contains_key(&target.card)
                            }
                            (S::Creatures {}, S::Creatures {})
                            | (S::CreaturesWithoutFlying {}, S::CreaturesWithoutFlying {}) => {
                                e.target_handles.is_empty()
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

fn validate_durations(txn: &RulesTxn) -> Result<(), String> {
    let rules = &txn.state.rules;
    let holds = |effect: &ResolvedEffect| match &effect.duration.until {
        Until::AsLongAs { cond } => txn
            .evaluate_condition(
                &CondCtx::Effect {
                    source: effect.origin.source,
                    controller: effect.origin.controller,
                },
                cond,
            )
            .map(Some),
        _ => Ok(None),
    };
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
    saved: &[ResolvedChange],
    announced_x: Option<&Quantity>,
) -> bool {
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
    let base = |amount: &Option<Amount>, value: &Option<Quantity>| match (amount, value) {
        (None, None) => true,
        (Some(amount), Some(value)) => match derived(amount, announced_x) {
            Some(expected) => expected == *value,
            None => !value.is_negative(),
        },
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
                    ResolvedChange::PowerToughness {
                        power: p,
                        toughness: t,
                    },
                ) => delta(power, p) && delta(toughness, t),
                (
                    Change::SetPowerToughness { power, toughness },
                    ResolvedChange::SetPowerToughness {
                        power: p,
                        toughness: t,
                    },
                ) => base(power, p) && base(toughness, t) && (power != toughness || p == t),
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
                (change, saved) => {
                    RulesTxn::fixed_resolved_change(change).is_ok_and(|c| c.as_ref() == Some(saved))
                }
            })
}

fn valid_set_effect_targets(
    txn: &RulesTxn,
    effect: &ResolvedEffect,
    targets: &[ObjectId],
    admissible: impl Fn(&Characteristics) -> bool,
) -> bool {
    effect.target_handles.len() == targets.len() * 4
        && targets.len() <= txn.event_group_limit()
        && targets.iter().collect::<BTreeSet<_>>().len() == targets.len()
        && targets.iter().all(|object| {
            txn.state.rules.cards.contains_key(&object.card)
                && txn
                    .copiable_definition(object)
                    .is_ok_and(|definition| admissible(&definition.characteristics))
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

fn valid_permanent_capture(txn: &RulesTxn, effect: &ResolvedEffect, targets: &[ObjectId]) -> bool {
    txn.valid_set_effect_targets(effect, targets, |printed| {
        matches!(
            printed.kind,
            CardKind::Creature
                | CardKind::Artifact
                | CardKind::Enchantment
                | CardKind::Land
                | CardKind::Planeswalker
        )
    })
}

fn valid_modify_capture(
    txn: &RulesTxn,
    effect: &ResolvedEffect,
    what: &SetExpr,
    targets: &[ObjectId],
) -> bool {
    txn.valid_continuous_capture(effect, what, targets)
            // CR 608.2b, 611.2c: the checker admits creature targets and
            // matching creature sets for these modifications. The source,
            // the event object and the last-known host can be noncreatures
            // at capture (CR 208.3a, 608.2h, 704.5m). Replay proves the
            // exact recipient and its legality at resolution.
            && (!matches!(
                what,
                SetExpr::One { object: Ref::Target { .. } }
                    | SetExpr::Targets { .. }
                    | SetExpr::Matching { .. }
            ) || targets.iter().all(|object| {
                txn.object_creature_possible(*object).unwrap_or(false)
            }))
}

fn valid_continuous_capture(
    txn: &RulesTxn,
    effect: &ResolvedEffect,
    what: &SetExpr,
    targets: &[ObjectId],
) -> bool {
    !targets.is_empty()
        && txn.valid_permanent_capture(effect, targets)
        && targets.iter().all(|id| {
            txn.state.rules.objects.get(&id.card).map_or_else(
                || {
                    txn.state.rules.tokens.contains_key(&id.card)
                        || !txn.is_live(txn.state.rules.cards[&id.card].owner)
                },
                |current| {
                    id.incarnation < current.id.incarnation
                        || (current.id == *id && current.zone == Zone::Battlefield)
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
            } => targets.len() == 1,
            // CR 115.3, 608.2b: distinct members of the announced group,
            // at most one per slot.
            SetExpr::Targets { slots } => {
                targets.len() <= slots.len()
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
                        step: 0,
                        role: StepRole::Objects,
                    },
            } => {
                targets.windows(2).all(|pair| pair[0] < pair[1])
                    && txn.captured_by_sibling(effect, targets)
            }
            _ => false,
        }
}
