//! Invariants for continuous, copy, exchange, and entry resolved effects.
use super::names_several;
use super::replacement::valid_move_incarnation;
use crate::engine::effects::characteristics;
use crate::engine::kir::NamedStep;
use crate::engine::{
    Instruction, ObjectId, Quantity, ResolvedChange, ResolvedEffect, ResolvedEffectKind, RulesTxn,
    SpellProgram, Zone, resolution_triggers, tokens,
};
use mtg_contracts::kir::{
    Amount, Change, ChoiceDomain, ColorsValue, Lasting, Lasts, Node, Past, PlayerExpr, Ref,
    SetExpr, Stat, SubtypesValue, Until, ValueDomain, Verb, ZoneExpr,
};

pub(super) fn validate_exchange_control(
    txn: &RulesTxn,
    e: &ResolvedEffect,
    once: bool,
    what: &SetExpr,
    targets: &[ObjectId],
    saved: &[ResolvedChange],
) -> bool {
    // CR 701.12a-b: the two permanents, each for the other's
    // controller; a player who has left is still named.
    once && e.duration.until == Until::Indefinite
        && targets.len() == 2
        && (!what.parts().contains(&SetExpr::source())
            || e.origin
                .source
                .is_some_and(|source| targets.contains(&source)))
        && txn.valid_set_effect_targets(e, targets)
        && matches!(
            saved,
            [ResolvedChange::Exchange { controllers }]
                if matches!(controllers.as_slice(), [a, b] if a != b && txn.seating().has(*a) && txn.seating().has(*b))
        )
}

pub(super) fn validate_exchange_life(
    txn: &RulesTxn,
    e: &ResolvedEffect,
    program: &SpellProgram,
    once: bool,
    object: Ref,
    stat: Stat,
    targets: &[ObjectId],
    saved: &[ResolvedChange],
) -> bool {
    // CR 701.12g: the one value the exchange names is set.
    once && e.duration.until == Until::Indefinite
        && matches!(
            (stat, saved),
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
        && txn.valid_continuous_capture(e, program, &SetExpr::One { object }, targets)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn validate_continuous_effect(
    txn: &RulesTxn,
    e: &ResolvedEffect,
    program: &SpellProgram,
    root: &Node,
    path: &[u32],
    once: bool,
    what: &SetExpr,
    until: &Until,
    changes: &[Change],
    targets: &[ObjectId],
    saved: &[ResolvedChange],
    announced_x: Option<&Quantity>,
) -> bool {
    let on_battlefield = |object: &ObjectId| {
        txn.current(*object)
            .is_ok_and(|o| o.zone == Zone::Battlefield)
    };
    // A step performed once, read as at top level.
    let direct = once
        && *until == e.duration.until
        && txn.valid_resolved_changes(e, changes, (root, path), saved, announced_x)
        && txn.valid_continuous_capture(e, program, what, targets)
        && match what {
            SetExpr::Past {
                of: Past::Step { id },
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
            } | SetExpr::Past {
                of: Past::Step { .. },
                reached: None,
                ..
            }
        )
        && *until == e.duration.until
        && txn.valid_resolved_changes(e, changes, (root, path), saved, None)
        && txn.valid_continuous_capture(e, program, what, targets);
    let admitted = until.admits(&Lasts::Changes { what, changes });
    admitted && (direct || pooled)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn validate_copy_effect(
    txn: &RulesTxn,
    e: &ResolvedEffect,
    program: &SpellProgram,
    once: bool,
    what: &SetExpr,
    until: &Until,
    changes: &[Change],
    targets: &[ObjectId],
    values: &crate::engine::CopiedValues,
) -> bool {
    // CR 707.2, 613.2a, 400.7: a copy effect on the
    // incarnations it captured, dropped as the last leaves;
    // its saved values name a printed face (CR 707.2b).
    once && *until == e.duration.until
        && until.admits(&Lasts::Changes { what, changes })
        && matches!(changes, [Change::Copy { .. }])
        && txn.valid_continuous_capture(e, program, what, targets)
        && targets.iter().any(|&target| {
            txn.current(target)
                .is_ok_and(|o| o.zone == Zone::Battlefield)
        })
        && values.valid(txn)
}

// The value `amount` reads with `x` as the announced X, when it
// reads nothing else.
fn derived_amount(amount: &Amount, x: Option<&Quantity>) -> Option<Quantity> {
    match amount {
        Amount::Fixed { value } => Some(value.clone()),
        Amount::Var {
            of: Ref::AnnouncedX,
        } => x.cloned(),
        Amount::Times { factor, of } => {
            let mut value = derived_amount(of, x)?;
            value.multiply(factor);
            Some(value)
        }
        Amount::Sum { terms } => terms.iter().try_fold(Quantity::zero(), |mut sum, term| {
            sum.add(&derived_amount(term, x)?);
            Some(sum)
        }),
        _ => None,
    }
}

pub(super) fn valid_resolved_changes(
    txn: &RulesTxn,
    effect: &ResolvedEffect,
    changes: &[Change],
    scope: (&Node, &[u32]),
    saved: &[ResolvedChange],
    announced_x: Option<&Quantity>,
) -> bool {
    // CR 608.2d: the domain of the decided choice above the step that
    // binds the answer.
    let domain = |of: &Ref| {
        let var = of.answer_var()?;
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
    let color_bounds = |of: &Ref| match domain(of) {
        Some(ValueDomain::Colors {
            minimum, maximum, ..
        }) => Some((*minimum, *maximum)),
        _ => None,
    };
    let delta = |amount: &Amount, value: &Quantity| {
        let raw = derived_amount(amount, announced_x).unwrap_or_else(|| value.clone());
        amount.as_change(raw) == *value
    };
    let ResolvedEffectKind::Continuous { targets, .. } = &effect.kind else {
        return false;
    };
    // CR 611.2c, 613.4c: one delta per captured member, read once, so every
    // member holds the same value unless it is a number of its own.
    let pump = |amount: &Amount, values: Vec<&Quantity>| {
        if amount.reads_recipient() {
            return values.iter().all(|value| delta(amount, value));
        }
        values.windows(2).all(|pair| pair[0] == pair[1])
            && values.first().is_some_and(|value| delta(amount, value))
    };
    let base = |amount: &Option<Amount>, value: &Option<Quantity>| match (amount, value) {
        (None, None) => true,
        // CR 107.1b, 613.4b: a set base stat keeps its sign.
        (Some(amount), Some(value)) => {
            derived_amount(amount, announced_x).is_none_or(|expected| expected == *value)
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
                        && pump(power, deltas.iter().map(|d| &d.power).collect())
                        && pump(toughness, deltas.iter().map(|d| &d.toughness).collect())
                }
                // CR 701.10b: each member's own stats, the sign kept.
                (
                    Change::MultiplyPowerToughness { .. },
                    ResolvedChange::PowerToughness { deltas },
                ) => deltas.len() == targets.len(),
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
                        colors: ColorsValue::Chosen { of },
                    },
                    ResolvedChange::Colors { op: saved, colors },
                ) if op == saved => color_bounds(of).is_some_and(|(minimum, maximum)| {
                    mtg_contracts::kir::colors_within(colors, minimum, maximum)
                }),
                (
                    Change::Protection { from: mtg_contracts::kir::ProtectionFrom::Qualities(qualities), .. },
                    ResolvedChange::Protection { qualities: saved },
                ) => {
                    qualities.len() == saved.len()
                        && qualities.iter().zip(saved).all(|(q, saved)| q.answered_as(saved))
                }
                // CR 608.2d, 105.4: the saved qualities name the chosen colors.
                (
                    Change::Protection { from: mtg_contracts::kir::ProtectionFrom::ChosenColors(of), .. },
                    ResolvedChange::Protection { qualities },
                ) => qualities
                    .iter()
                    .map(|q| mtg_contracts::kir::ProtectionFrom::keyword(q)?.fixed_protection_color())
                    .collect::<Option<Vec<_>>>()
                    .is_some_and(|colors| {
                        color_bounds(of).is_some_and(|(minimum, maximum)| {
                            mtg_contracts::kir::colors_within(&colors, minimum, maximum)
                        })
                    }),
                // CR 702.1c: the saved keywords are instances of that one.
                (
                    Change::KeywordsAmong { keyword, .. },
                    ResolvedChange::AddKeywords { keywords },
                ) => keywords.iter().all(|k| k.name.counts_as(*keyword)),
                // CR 608.2d: the saved subtype is one the choice offered.
                (
                    Change::Subtypes {
                        op,
                        family,
                        subtypes: SubtypesValue::Chosen { of },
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
                        && matches!(subtypes.as_slice(), [subtype] if match domain(of) {
                            Some(ValueDomain::CreatureType { .. }) => {
                                mtg_contracts::kir::is_creature_subtype(subtype)
                            }
                            Some(ValueDomain::LandType { among }) => {
                                among.iter().any(|kind| kind.name() == subtype)
                            }
                            _ => false,
                        })
                }
                // CR 113.10a, 611.2c: the saved step is this instruction
                // on the effect's face.
                (Change::GrantAbility { .. }, ResolvedChange::GrantAbility { step }) => effect.origin.face_key().and_then(|key|txn.face_definition(key).ok()).is_some_and(|face| {
                        matches!(
                            face.grant_steps().get(*step as usize),
                            Some((_, Verb::Continuous(Lasting { changes: own, .. }))) if own == changes
                        )
                    }),
                (change, saved) => RulesTxn::fixed_resolved_change(change, targets.len())
                    .is_ok_and(|c| c.as_ref() == Some(saved)),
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
                    && created.key
                        == origin
                            .face_key()
                            .map_or(origin.source_key, crate::engine::emblems::ProgramKey::Face)
                    && (created.instruction, &created.path) == (step.cursor, &step.path)
            })
}

/// CR 608.2c, 611.2c: an effect over the set the earlier step `id` acted on.
/// Its tokens and its own effect outlast the resolution and are compared; an
/// action that leaves neither (counters, a tap) is proved by its shape.
pub(super) fn acted_on_by_step(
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
    if let Verb::CreateTokens { .. } = producer {
        return resolution_triggers::created_members_match(
            txn,
            &tokens::TokenOrigin {
                stack_id: origin.stack_id,
                key: origin
                    .face_key()
                    .map_or(origin.source_key, crate::engine::emblems::ProgramKey::Face),
                instruction: cursor,
                path,
            },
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
pub(super) fn valid_entry_effect(
    txn: &RulesTxn,
    effect: &ResolvedEffect,
    verb: &Verb,
    targets: &[ObjectId],
) -> bool {
    let ([id], Some(changes)) = (targets, verb.entry_changes()) else {
        return false;
    };
    effect.duration.until == Until::Indefinite
        && targets
            .iter()
            .enumerate()
            .all(|(i, id)| !targets[..i].contains(id))
        && txn.valid_set_effect_targets(effect, targets)
        && confirmed_arrival(txn, effect, verb, targets)
        && characteristics::entry_kind(changes, *id).as_ref() == Ok(&effect.kind)
        && txn.state.rules.objects.get(&id.card).map_or_else(
            || txn.is_rowless(*id),
            |o| {
                o.id.incarnation > id.incarnation
                    || (o.id == *id
                        && o.zone == Zone::Battlefield
                        && txn.seating().all().all(|viewer| {
                            txn.object_handle_id(viewer, *id).ok()
                                == effect.member_handle(txn.seating(), 0, viewer)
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

pub(super) fn valid_continuous_capture(
    txn: &RulesTxn,
    effect: &ResolvedEffect,
    program: &SpellProgram,
    what: &SetExpr,
    targets: &[ObjectId],
) -> bool {
    let exiled = matches!(
        what,
        SetExpr::Past {
            of: Past::Step { .. },
            reached: Some(ZoneExpr::Exile),
            ..
        }
    );
    !targets.is_empty()
        && targets
            .iter()
            .enumerate()
            .all(|(i, id)| !targets[..i].contains(id))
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
            } => targets == effect.origin.source.as_slice(),
            // CR 603.2, 608.2c: the one object a trigger's event
            // names ("whenever a creature attacks, it gets ...").
            SetExpr::One {
                object: Ref::Target { .. } | Ref::EventObject { .. } | Ref::AttachedTo,
            }
            | SetExpr::Past {
                of: Past::Step { .. },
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
                of: Past::Step { id },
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
            SetExpr::Past {
                of: Past::Step { .. },
                ..
            } if exiled => true,
            SetExpr::Past {
                of: Past::Step { .. },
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
            SetExpr::Past {
                of: Past::Event { .. },
                ..
            } => {
                targets.len() <= txn.event_group_limit()
                    && targets
                        .iter()
                        .enumerate()
                        .all(|(i, t)| !targets[..i].contains(t))
            }
            // CR 611.2c: replay establishes the historical membership.
            // Do not test a captured filter against today's board.
            SetExpr::Union { parts } => {
                let limit = parts.iter().try_fold(0usize, |sum, part| {
                    let n = match part {
                        SetExpr::One { .. } => 1,
                        SetExpr::Targets { slots } if !names_several(txn, effect, slots) => {
                            slots.len()
                        }
                        _ => return None,
                    };
                    sum.checked_add(n)
                });
                limit.is_none_or(|max| targets.len() <= max)
                    && targets.iter().all(|id| {
                        txn.current(*id).is_err() || txn.zone(*id) == Some(Zone::Battlefield)
                    })
            }
            SetExpr::Targets { slots } => {
                (targets.len() <= slots.len() || names_several(txn, effect, slots))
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
                of: Past::Step { id },
                reached: None,
                ..
            } => {
                targets.windows(2).all(|pair| pair[0] < pair[1])
                    && acted_on_by_step(txn, effect, program, *id, targets)
            }
            _ => false,
        }
}
