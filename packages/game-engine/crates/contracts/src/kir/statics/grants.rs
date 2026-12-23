use super::*;

/// CR 113.10a, 602.1, 613.1f: the admitted quoted activated abilities. Each
/// recipient activates its own copy from the battlefield; the holder pays
/// its costs and is the ability's source (CR 113.7, 602.2). The grant is
/// read once, as the activation is announced (CR 602.2a); from then on the
/// ability on the stack is independent of the grant (CR 113.7a), so a
/// condition that stops holding while costs are paid changes nothing, and
/// only a recipient filter that tapping could change is refused. A chosen
/// tap (CR 702.122a), sacrifice (CR 701.21a) or discard from the
/// activating player's hand (CR 701.9a) is paid from the stack entry
/// like a printed one's. Counter placement can charge the holder (CR
/// 122.1). Removing counters from the source or payer remains excluded.
pub fn granted_activated_supported(affects: &Scope, a: &crate::ActivatedAbility) -> bool {
    affects.filter().is_none_or(|filter| !untap_status(&filter))
        && a.functioning_zone == crate::FunctioningZone::Battlefield
        && a.restriction.is_none()
        && a.cost_changes.is_empty()
        && !a.announces_x()
        && a.hybrid_mana.is_empty()
        && a.modal.is_none()
        && a.cost.chosen().is_none_or(|c| {
            matches!(
                c.action,
                crate::ChosenCostAction::Tap
                    | crate::ChosenCostAction::Sacrifice
                    | crate::ChosenCostAction::Discard
            )
        })
        && a.cost.removed_counters().is_none()
        && !a
            .cost
            .0
            .iter()
            .any(|term| matches!(term, crate::CostTerm::RemovePlayerCounters { .. }))
        && !a.cost.exiles_source()
}

/// CR 607.2a, 613.1f: a static that gives the abilities of the cards exiled
/// with it. Tapping for a cost must not change who has them, and card types
/// alone name the cards, so no reader needs more than their own values.
pub(super) fn borrowed_abilities_supported(
    affects: &Scope,
    of: &SetExpr,
    definition: &crate::Definition,
) -> bool {
    affects.filter().is_none_or(|filter| !untap_status(&filter))
        && matches!(of, SetExpr::LinkedExile { filter } if filter
            .0
            .iter()
            .all(|atom| matches!(atom, Atom::Type { .. } | Atom::AnyType { .. })))
        // CR 406.3: a card exiled face down has no abilities to give.
        && !definition.face_programs().into_iter().any(|program| {
            program
                .instructions
                .iter()
                .any(|crate::Instruction::Kernel { node, .. }| {
                    node.any_verb(&mut |verb| verb.exiles_linked_face_down())
                })
        })
}

/// CR 113.6, 607.1, 607.5a: whether another object can have this activated
/// ability of a card. It works on the battlefield, is not a loyalty ability
/// (CR 606.3) and reads nothing its own card's other abilities recorded. An
/// ability that fails is not offered.
pub fn borrowed_activated_supported(a: &crate::ActivatedAbility) -> bool {
    let conditions = a
        .restriction
        .iter()
        .filter_map(|r| r.condition.as_ref())
        .chain(a.cost_changes.iter().filter_map(|c| c.condition.as_ref()));
    a.functioning_zone == crate::FunctioningZone::Battlefield
        && !a
            .cost
            .0
            .iter()
            .any(|term| matches!(term, crate::CostTerm::Loyalty { .. }))
        && !conditions.into_iter().any(reads_linked)
        && !a.programs().any(|program| {
            program.targets.iter().any(|target| {
                (target.filter.iter())
                    .filter_map(|filter| filter.predicate.as_ref())
                    .any(Pred::reads_source_type)
            }) || program
                .instructions
                .iter()
                .any(|crate::Instruction::Kernel { node, .. }| super::super::uses_links(node))
        })
}

/// [`borrowed_activated_supported`] for a mana ability (CR 605.1a). A spend
/// effect's trigger is indexed by a printed face, so it stays with its card.
pub fn borrowed_mana_supported(a: &crate::ManaAbility) -> bool {
    let replacement = match &a.production {
        crate::ManaProduction::Instead {
            condition: crate::ManaReplacementCondition::Controlled { condition },
            ..
        } => Some(condition),
        _ => None,
    };
    !a.production.reads_source_chosen()
        && !replacement
            .into_iter()
            .chain(&a.condition)
            .any(reads_linked)
        && !a.riders.iter().any(super::super::uses_links)
        && a.spend_restriction
            .as_ref()
            .is_none_or(|r| !r.reads_creature_type_choice() && r.on_spend.is_none())
}

/// CR 607.2a: a condition that asks about the cards linked to its source.
pub(in crate::kir) fn reads_linked(condition: &Cond) -> bool {
    condition.any_cond(&mut |condition| {
        matches!(
            condition,
            Cond::Exists {
                set: SetExpr::LinkedExile { .. },
            } | Cond::Compare {
                left: Amount::Count {
                    set: SetExpr::LinkedExile { .. },
                },
                ..
            }
        )
    })
}

/// CR 607.2a: a static's change that reads the cards linked to its source.
pub(in crate::kir) fn change_reads_linked(change: &Change) -> bool {
    let total = |amount: &Amount| {
        matches!(
            super::amounts::pt_operand(amount),
            Amount::Total {
                set: SetExpr::LinkedExile { .. },
                ..
            }
        )
    };
    match change {
        Change::AbilitiesOf { .. } => true,
        Change::PowerToughness { power, toughness } => total(power) || total(toughness),
        _ => false,
    }
}

/// CR 113.10a, 603.1-603.4: a granted trigger functions on the battlefield
/// and its source is the holder. A static condition gates the grant in
/// layer 6 (CR 611.3a, 613.1f), so the trigger exists only while it holds
/// as the event occurs (CR 603.2). A look-back event under a condition is
/// refused: it would need the condition read before the event (CR 603.10a).
/// A limit or
/// turn window (use rows are keyed by printed index), an intervening "if",
/// modes, a chapter, an event that reads an attachment and a trigger its
/// program creates in a shape [`granted_creator_refused`] names
/// (CR 603.7, 603.12) are not granted.
pub fn granted_triggered_supported(condition: Option<&Cond>, a: &crate::TriggeredAbility) -> bool {
    condition.is_none_or(|_| !a.condition.event().is_some_and(EventPattern::looks_back))
        && held_trigger_supported(a, crate::FunctioningZone::Battlefield)
}

/// CR 114.4: an emblem's triggered ability functions in the command zone
/// and is held as a granted one is, with the emblem as its source.
pub fn emblem_triggered_supported(a: &crate::TriggeredAbility) -> bool {
    held_trigger_supported(a, crate::FunctioningZone::Command)
        && a.condition.match_if().is_none()
        && !a.condition.event_alternatives().any(|event| {
            event.casts_source()
                || event
                    .object()
                    .is_some_and(super::super::check::names_object)
                || matches!(
                    event,
                    EventPattern::Cast {
                        targets_source: true,
                        ..
                    }
                )
                || event.discards_source()
                || event.taps_for_mana()
                || matches!(
                    event,
                    EventPattern::BecomesTarget { .. } | EventPattern::BecomesStatus { .. }
                )
        })
}

/// CR 114.4, 613.1: an emblem's static ability functions in the command
/// zone and is a continuous effect over battlefield objects it matches by
/// filter, or a player keyword. It has no host, so it never names its
/// source, and it grants no quoted ability.
pub fn emblem_static_supported(a: &crate::StaticAbility) -> bool {
    a.functioning_zone == crate::FunctioningZone::Command
        && match &a.effect {
            // Core reads these on battlefield permanents in layers 6 and
            // 7c with the owner as "you" and no card source.
            StaticEffect::Continuous {
                affects:
                    Scope::Matching {
                        zone: ZoneExpr::Battlefield,
                        filter,
                        ..
                    },
                changes,
                condition: None,
            } => {
                // CR 613.6: no card carries a layer-4 set to later layers,
                // so a type change is the effect's only layer.
                let typed = changes.iter().any(|c| c.layer() == Layer::Type);
                !super::super::check::names_object(filter)
                    && (!typed
                        || (layer4_scope(filter)
                            && changes.iter().all(|c| c.layer() == Layer::Type)))
                    && changes.iter().all(|change| match change {
                        Change::AddSupertype {
                            supertype: Supertype::Legendary,
                        } => true,
                        change if change.grants_unquoted() => true,
                        Change::PowerToughness { power, toughness } => {
                            power.as_fixed().is_some() && toughness.as_fixed().is_some()
                        }
                        _ => false,
                    })
            }
            StaticEffect::Rule {
                rule:
                    StaticRule::Combat {
                        affects:
                            Scope::Matching {
                                filter,
                                zone: ZoneExpr::Battlefield,
                                member: None,
                            },
                        rules,
                    },
                condition: None,
            } => {
                // CR 509.1b: read with the other block rules at declaration.
                declaration_pred_valid(filter)
                    && !super::super::check::names_object(filter)
                    && !rules.is_empty()
                    && rules.iter().all(|rule| {
                        matches!(
                            rule,
                            CombatRule::Declare {
                                other: CombatOther::Creatures { .. },
                                ..
                            } | CombatRule::Declare {
                                says: CombatSays::Count { .. },
                                ..
                            }
                        ) && rule.valid(
                            |_| false,
                            |_| false,
                            |f| !super::super::check::names_object(f),
                            |_| false,
                        )
                    })
            }
            StaticEffect::Rule {
                rule: StaticRule::PlayerKeywords { .. },
                condition: None,
            } => true,
            _ => false,
        }
}

/// CR 113.10a, 603.4: a held trigger lacks a printed ability index for
/// turn limits. Only grants in exile support an intervening condition.
pub(in crate::kir) fn held_trigger_supported(
    a: &crate::TriggeredAbility,
    zone: crate::FunctioningZone,
) -> bool {
    // CR 603.8: a state trigger is only ever printed.
    let Some(event) = a.condition.event() else {
        return false;
    };
    a.functioning_zone == zone
        && (!granted_program_creates_trigger(&a.program)
            || (zone == crate::FunctioningZone::Battlefield
                && !granted_creator_refused(&a.program))
            || (zone == crate::FunctioningZone::Command
                && matches!(
                    a.program.instructions.as_slice(),
                    [crate::Instruction::Kernel {
                        node: Node::Delayed { take, .. },
                        ..
                    }] if matches!(take.as_slice(), [Take {
                        from: TakeFrom::Event { role: EventObjectRole::CombatCounterpart },
                        ..
                    }])
                )
                && event.supplies_battlefield_object(EventObjectRole::CombatCounterpart)))
        && a.chapter.is_none()
        && a.modal.is_none()
        && (zone == crate::FunctioningZone::Exile || a.condition.intervening_if().is_none())
        && !a.condition.once_each_turn()
        && !a.condition.action_once_each_turn()
        && a.condition.turn().is_none()
        // CR 113.7a, 303.4: the source is the holder, never an Aura, so the
        // event must check as a non-attachment source's would.
        && super::super::events::check_event(event, false, false).is_ok()
        && !event
            .alternatives()
            .any(|event| matches!(event, super::super::EventPattern::ManaSpent { .. }))
        // CR 607.2d: the holder made no linked color choice.
        && !a.reads_source_chosen_color()
}

/// CR 603.7, 603.12: whether a program creates a delayed or reflexive
/// trigger.
pub fn granted_program_creates_trigger(program: &crate::SpellProgram) -> bool {
    program
        .instructions
        .iter()
        .any(|crate::Instruction::Kernel { node, .. }| {
            node.any_node(&mut |node| matches!(node, Node::Delayed { .. } | Node::Reflexive { .. }))
        })
}

/// CR 603.7c, 603.7e, 603.12: a trigger a granted creator cannot make. Its
/// delayed trigger takes the granted ability's source and controller and may
/// take only the tokens this program creates; a reflexive trigger, a
/// trigger inside a created trigger and every other take are refused.
pub fn granted_creator_refused(program: &crate::SpellProgram) -> bool {
    program
        .instructions
        .iter()
        .any(|crate::Instruction::Kernel { node, .. }| {
            node.any_along(Edges::RESOLUTION, &mut |node| match node {
                Node::Reflexive { .. } => true,
                Node::Delayed {
                    take,
                    program: created,
                    ..
                } => {
                    granted_program_creates_trigger(created)
                        || take.iter().any(|take| {
                            !take.kept().is_some_and(|(_, of)| {
                                program.instructions.iter().any(
                                    |crate::Instruction::Kernel { node, .. }| {
                                        node.kept() == Some(of)
                                            && node.controller_creation().is_some()
                                    },
                                )
                            })
                        })
                }
                _ => false,
            })
        })
}

/// Whether a recipient filter reads tapped status.
fn untap_status(filter: &Pred) -> bool {
    filter.0.iter().any(|atom| match atom {
        Atom::Designated { .. } | Atom::Tapped | Atom::Untapped => true,
        Atom::AnyOf { alternatives } => alternatives.iter().any(untap_status),
        _ => false,
    })
}

/// CR 113.10a, 605.1a, 613.1f: the admitted quoted mana abilities. A
/// granted ability belongs to each recipient, which pays its tap cost and
/// optional life (CR 118.3, 119.4) and adds the mana itself; "you" is the
/// player who activates it (CR 109.5). The activation must keep its
/// ability while the activation is open, so no admitted cost or condition
/// can change which objects have it: tapping cannot change a recipient
/// filter without tapped status and no condition guards the grant or the
/// granted ability. A cost that sacrifices the holder (CR 602.2, 605.3)
/// is paid by the holder, and the receipt reads the grant as it stood at
/// activation (CR 113.7a). A spend restriction rides on the produced mana
/// as on printed mana (CR 106.6). Riders, activation restrictions, mana
/// costs and other chosen costs need their own admission rows.
pub fn granted_mana_supported(
    affects: &Scope,
    condition: Option<&Cond>,
    a: &crate::ManaAbility,
) -> bool {
    let stable = affects.filter().is_none_or(|filter| !untap_status(&filter));
    stable && condition.is_none() && {
        super::super::immediate_mana_payment_supported(a)
                && a.costs.taps_source()
                && a.costs.chosen().is_none()
                && a.costs.mana().is_none()
                // CR 107.4e: hybrid symbols are mana costs too.
                && a.hybrid_mana.is_empty()
                && a.costs.removed_counters().is_none()
                && !a
                    .costs
                    .0
                    .iter()
                    .any(|term| matches!(term, crate::CostTerm::RemovePlayerCounters { .. }))
                && a.costs
                    .life()
                    .is_none_or(|life| *life >= Quantity::from(1))
                && a.restriction.is_none()
                && a.condition.is_none()
                && a.riders.is_empty()
                // CR 106.6: the holder carries no creature-type choice, and
                // a spend effect's trigger is indexed by a printed face.
                && a.spend_restriction.as_ref().is_none_or(|r| {
                    r.valid_production() && !r.reads_creature_type_choice() && r.on_spend.is_none()
                })
                && !a.production.reads_source_chosen()
                && super::super::mana_production_supported(&a.production)
    }
}

/// CR 113.6b, 611.3, 613.1f: the owner binds "you". Only read
/// battlefield facts settled before the ability layer.
pub(super) fn graveyard_grant(
    affects: &Scope,
    changes: &[Change],
    condition: Option<&Cond>,
) -> bool {
    fn guard(c: &Cond) -> bool {
        match c {
            Cond::All { conditions } => !conditions.is_empty() && conditions.iter().all(guard),
            Cond::Exists {
                set:
                    SetExpr::Matching {
                        zone: ZoneExpr::Battlefield,
                        filter,
                    },
            } => entry_pred(filter),
            _ => false,
        }
    }
    matches!(affects, Scope::Matching { zone: ZoneExpr::Battlefield, member: None, filter }
        if predicate_in_layer(filter, Layer::Ability)
            && filter.0.contains(&Atom::ControlledBy { player: PlayerExpr::static_controller() }))
        && condition.is_none_or(guard)
        && changes.iter().all(|c| {
            c.grants_unquoted()
                || matches!(
                    c,
                    Change::GrantAbility {
                        ability: GrantedAbility::Mana(_)
                    }
                )
        })
}
