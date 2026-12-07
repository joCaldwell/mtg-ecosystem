//! The `Executes` tier of the surfaces outside resolving instructions: card shells,
//! keywords, target announcement, activation costs, trigger events, statics
//! and mana abilities. A surface executes when the runtime has its executor in
//! this context; one that does not is rejected under `cell:<surface>:<detail>`.
//! A row is the complete decision for its surface; no row inspects sibling
//! abilities, printed text, card names or profiles. Resolving operands are checked by
//! [`kir::check`].
//!
//! CR 113.1-113.3: a card's abilities are independent objects of four kinds.
//! CR 602.1-602.2: an activated ability is its cost, targets and effect.
//! CR 603.1-603.3: a triggered ability is its event, condition and effect.
//! CR 608.2: a resolving spell or ability follows its instructions in order.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use crate::*;

/// The snake-case name of a variant, for a cell code.
fn name<T: std::fmt::Debug>(value: &T) -> String {
    let debug = format!("{value:?}");
    let mut out = String::new();
    for (i, c) in debug
        .chars()
        .take_while(|c| c.is_alphanumeric())
        .enumerate()
    {
        if c.is_uppercase() && i > 0 {
            out.push('_');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

/// A surface with no executor here: `cell:<surface>:<detail>`.
fn cell<T>(surface: &str, detail: impl AsRef<str>) -> Result<T, String> {
    Err(format!("cell:{surface}:{}", detail.as_ref()))
}

const SPELL: u8 = 1;
const ACTIVATED: u8 = 2;
const TRIGGERED: u8 = 4;
/// Uses only the frozen controller, announced targets and its own operands.
const ANY: u8 = SPELL | ACTIVATED | TRIGGERED;
/// How the runtime announces a target, which decides the payment path of an
/// activated ability (CR 601.2c, 602.2b).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Route {
    Object,
    Entity,
    Player,
    Stack,
    StackOrBattlefield,
}

/// The target row: each domain's announcement route and the contexts whose
/// announcement, resolution recheck and recovery all support it
/// (CR 115.1, 603.3d, 608.2b).
fn domain(domain: &TargetDomain) -> Option<(Route, u8)> {
    Some(match domain {
        TargetDomain::BattlefieldPermanent | TargetDomain::ControlledBattlefieldPermanent => {
            (Route::Object, ANY)
        }
        TargetDomain::AnyDamageTarget => (Route::Entity, ANY),
        TargetDomain::AnyPlayer | TargetDomain::OpponentPlayer => (Route::Player, ANY),
        TargetDomain::GraveyardCard { .. }
        | TargetDomain::OwnGraveyardCreatureCard
        | TargetDomain::OwnGraveyardCard => (Route::Object, ANY),
        TargetDomain::Stack { .. } => (Route::Stack, ANY),
        TargetDomain::StackOrBattlefield => (Route::StackOrBattlefield, SPELL | TRIGGERED),
        TargetDomain::PlayerOrPlaneswalker => (Route::Entity, ANY),
        TargetDomain::PlayerGraveyardCards { .. } => return None,
    })
}

/// CR 601.2b, 601.2f-h: a spell's own additional costs: one chosen
/// sacrifice of a reviewed quality, and optional fixed mana costs with
/// distinct identities (CR 702.33a). No ability declares either.
fn spell_costs(p: &SpellProgram, context: Context) -> bool {
    let mana_ok = |m: &ManaCost| !m.generic.is_negative() && !m.colored.contains(&Color::C);
    (p.additional_costs.is_empty() && p.optional_additional_costs.is_empty())
        || (context == Context::Spell
            && matches!(p.additional_costs.as_slice(), [] | [_])
            && p.additional_costs.iter().all(|term| {
                term.chosen_object().is_some_and(|cost| {
                    cost.action == ChosenCostAction::Sacrifice
                        && cost.count == 1
                        && !cost.another
                        && cost.valid()
                })
            })
            && p.optional_additional_costs
                .iter()
                .enumerate()
                .all(|(n, c)| {
                    !c.identity.is_empty()
                        && !matches!(c.identity.as_str(), crate::EVOKE_COST | crate::DASH_COST)
                        && c.permanent_completion.is_none()
                        && mana_ok(&c.mana)
                        && (c.mana.generic > Quantity::zero() || !c.mana.colored.is_empty())
                        && !p.optional_additional_costs[..n]
                            .iter()
                            .any(|o| o.identity == c.identity)
                }))
}

/// The optional-cost identities a node reads. The engine announces all
/// program targets, so it cannot admit a target in a cost-gated branch
/// (CR 601.2c, 702.33d).
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
fn cost_conditions<'a>(node: &'a kir::Node, out: &mut Vec<&'a str>) -> Result<(), String> {
    fn cond<'a>(c: &'a kir::Cond, out: &mut Vec<&'a str>) {
        match c {
            kir::Cond::Compare { .. } => {
                if let Some(identity) =
                    kir::HistoryQuery::compared(c).and_then(|(query, _, _)| query.paid_identity())
                {
                    out.push(identity);
                }
            }
            kir::Cond::Not { condition } | kir::Cond::AnyPlayer { condition, .. } => {
                cond(condition, out)
            }
            kir::Cond::All { conditions } => conditions.iter().for_each(|c| cond(c, out)),
            kir::Cond::Exists { .. }
            | kir::Cond::Among { .. }
            | kir::Cond::Designated { .. }
            | kir::Cond::Decision { .. }
            | kir::Cond::Satisfies { .. }
            | kir::Cond::Measured { .. } => {}
        }
    }
    match node {
        kir::Node::Do(_) => Ok(()),
        kir::Node::Seq(nodes) => nodes.iter().try_for_each(|n| cost_conditions(n, out)),
        kir::Node::If {
            condition,
            then,
            otherwise,
        } => {
            let before = out.len();
            cond(condition, out);
            if out.len() != before
                && (!kir::target_slots(then).is_empty()
                    || otherwise
                        .as_ref()
                        .is_some_and(|node| !kir::target_slots(node).is_empty()))
            {
                return cell("target", "cost_conditional_announcement");
            }
            cost_conditions(then, out)?;
            if let Some(otherwise) = otherwise {
                cost_conditions(otherwise, out)?;
            }
            Ok(())
        }
        kir::Node::Optional { node, .. }
        | kir::Node::UnlessPays { node, .. }
        | kir::Node::IfPays { node, .. } => cost_conditions(node, out),
        kir::Node::Choose {
            domain: kir::ChoiceDomain::Instructions { options },
            body,
            ..
        } => {
            for option in options {
                cost_conditions(option, out)?;
            }
            cost_conditions(body, out)
        }
        kir::Node::ForEach { body, .. }
        | kir::Node::Choose { body, .. }
        | kir::Node::Inspect { body, .. } => cost_conditions(body, out),
        // Later passes run only while `again` holds, so a paid-cost read in it
        // gates the body like an If condition does.
        kir::Node::Repeat { body, again, .. } => {
            cond(again, out);
            cost_conditions(body, out)
        }
        kir::Node::Delayed { .. } | kir::Node::Reflexive { .. } => Ok(()),
    }
}

fn is_entry_effect_move(instruction: &Instruction) -> bool {
    matches!(
        instruction.verb(),
        Some(kir::Verb::Move {
            to: kir::Destination::BattlefieldWithEffects { .. },
            ..
        })
    )
}

/// CR 111.1, 701.7a: one creation, whose actual result is the created set.
fn is_controller_token_creation(instruction: &Instruction, context: Context) -> bool {
    matches!(
        instruction,
        Instruction::Kernel {
            node: kir::Node::Do(kir::Verb::CreateTokens { controller, .. }),
            ..
        } if *controller == kir::PlayerExpr::you(context)
    )
}

/// One ordinary instruction program of any context.
fn program(
    p: &SpellProgram,
    context: Context,
    source_zone: FunctioningZone,
    event: Option<&TriggerCondition>,
    announced_x: bool,
) -> Result<(), String> {
    let in_combat = event.is_some_and(TriggerCondition::only_in_combat);
    validate_program(
        p,
        context,
        source_zone,
        event,
        announced_x,
        false,
        false,
        false,
        in_combat,
    )
}

fn validate_program(
    p: &SpellProgram,
    context: Context,
    source_zone: FunctioningZone,
    event: Option<&TriggerCondition>,
    announced_x: bool,
    modal: bool,
    single_cost_object: bool,
    chosen_counter_removal: bool,
    in_combat: bool,
) -> Result<(), String> {
    if p.functioning_zone != FunctioningZone::Stack
        || p.resolution != SpellResolution::Instructions
        || p.instructions.is_empty()
        || !spell_costs(p, context)
        // CR 602.5d: only an activated ability may carry sorcery timing.
        || (context == Context::Triggered && p.timing != SpellTiming::Instant)
    {
        return cell("program", "extra_costs_or_resolution");
    }
    // CR 702.33d: a "kicked" condition reads a cost this spell declares.
    let mut paid = vec![];
    for Instruction::Kernel { node, .. } in &p.instructions {
        cost_conditions(node, &mut paid)?;
    }
    if paid.iter().any(|id| {
        !p.optional_additional_costs
            .iter()
            .any(|c| c.identity == **id)
    }) {
        return cell("program", "undeclared_cost_condition");
    }
    let bit = match context {
        Context::Spell => SPELL,
        Context::Activated => ACTIVATED,
        Context::Triggered => TRIGGERED,
    };
    if let Some(t) = p.targets.iter().find(|t| {
        domain(&t.domain).is_none_or(|(_, contexts)| contexts & bit == 0)
            || t.chooser != Chooser::Controller
            || t.stage != EvaluationStage::Announcement
    }) {
        return cell("target", format!("{}:{}", name(&t.domain), name(&context)));
    }
    if p.targets
        .iter()
        .any(TargetSpec::mana_value_at_most_announced_x)
        && !(announced_x
            && context == Context::Spell
            && p.targets.len() == 1
            && p.variable_target_count().is_none()
            && matches!(
                p.targets[0].domain,
                TargetDomain::OwnGraveyardCard | TargetDomain::OwnGraveyardCreatureCard
            ))
    {
        return cell(
            "target",
            "mana_value_requires_own_graveyard_and_announced_x",
        );
    }
    // An X-sized target group needs an announced X. For an enters trigger
    // that X is the entering spell's (CR 107.3m), read from history when the
    // trigger is put on the stack; those trigger-time reads (core
    // `api/decision/build.rs`, `divided_counters.rs`) have no admitted
    // consumer yet.
    if matches!(
        p.variable_target_count(),
        Some(kir::VariableTargetCount::ExactlyX | kir::VariableTargetCount::UpToX)
    ) && !announced_x
    {
        return cell("target", "variable_group_requires_announced_x");
    }
    validate_target_bindings(p, Some(context), modal)?;
    let env = kir::Env {
        in_combat,
        granted: false,
        context,
        source_zone,
        targets: &p.targets,
        event,
        announced_x,
        single_cost_object,
        chosen_counter_removal,
    };
    // CR 608.2c, n: the resolving spell's own shuffle completes the
    // invocation when its source leaves the stack.
    if p.instructions
        .iter()
        .enumerate()
        .any(|(index, instruction)| {
            matches!(
                instruction.verb(),
                Some(kir::Verb::Move {
                    what: kir::SetExpr::One {
                        object: kir::Ref::Source
                    },
                    to: kir::Destination::OwnerLibraryShuffled,
                })
            ) && (index + 1 != p.instructions.len()
                || p.resolution != SpellResolution::Instructions)
        })
    {
        return cell("program", "resolving_spell_shuffle_must_be_final");
    }
    let followups: Vec<_> = p
        .instructions
        .iter()
        .enumerate()
        .filter_map(|(offset, i)| match i {
            Instruction::Kernel { node, source_block } => node
                .resolution_followup()
                .map(|(followup, program)| (offset, followup, program, *source_block)),
        })
        .collect();
    if let [(offset, node, body, source_block)] = followups.as_slice() {
        // CR 400.7, 603.7c: the capture names the objects the immediately
        // preceding instruction of the same block moved to a proved zone:
        // the source an activated entry effect returned, every token a
        // creation made, or the one announced permanent exiled (CR 111.1, 614.16).
        if let kir::Node::Delayed {
            capture_from: Some(producer),
            ..
        } = node
        {
            let producer = *producer as usize;
            let exiles = matches!(
                body.instructions.as_slice(),
                [Instruction::Kernel {
                    node: kir::Node::Do(kir::Verb::Move {
                        what: kir::SetExpr::Captured {},
                        to: kir::Destination::Exile,
                    }),
                    ..
                }]
            );
            let returns = matches!(body.instructions.as_slice(),
                [Instruction::Kernel { node, .. }] if node.returns_captured_members());
            let admitted = producer.checked_add(1) == Some(*offset)
                && p.instructions.get(producer).is_some_and(|instruction| {
                    instruction.source_block() == *source_block
                        && (if returns {
                            instruction.battlefield_exile_target(&p.targets).is_some()
                        } else {
                            (is_entry_effect_move(instruction)
                                && context == Context::Activated
                                && exiles)
                                || is_controller_token_creation(instruction, context)
                        })
                });
            if !admitted {
                return cell("program", "delayed_capture_requires_preceding_move");
            }
        }
        if *offset + 1 != p.instructions.len()
            || body
                .instructions
                .iter()
                .any(|i| i.source_block() != *source_block)
        {
            return cell("program", "resolution_trigger_final_instruction_and_label");
        }
    } else if !followups.is_empty() {
        return cell("program", "multiple_resolution_triggers");
    }
    let mut used = BTreeSet::new();
    for Instruction::Kernel { node, source_block } in &p.instructions {
        used.extend(
            kir::check(node, &env)
                .map_err(|error| error.at_source_block(*source_block))?
                .target_slots,
        );
    }
    if used.len() != p.targets.len() {
        return Err("unused target occurrence".into());
    }
    Ok(())
}

fn erase_member_slot(reference: &mut kir::Ref) {
    if let kir::Ref::Target { slot } = reference {
        *slot = 0;
    }
}

/// A count over the changing board has no per-member shape (CR 608.2h).
fn normalize_group_amount(amount: &mut kir::Amount) -> bool {
    use kir::{Amount, PlayerExpr};
    match amount {
        Amount::Count { .. } | Amount::Greatest { .. } | Amount::Devotion { .. } => return false,
        // These amounts have no evaluator in a standalone group leaf.
        Amount::CountPlayers { .. }
        | Amount::History { .. }
        | Amount::Total { .. }
        | Amount::Distinct { .. }
        | Amount::UpkeepsInControl { .. }
        | Amount::Votes { .. } => return false,
        Amount::Times { of, .. } | Amount::Half { of, .. } => return normalize_group_amount(of),
        Amount::Sum { terms } => return terms.iter_mut().all(normalize_group_amount),
        Amount::Difference {
            minuend,
            subtrahend,
        } => {
            return normalize_group_amount(minuend) && normalize_group_amount(subtrahend);
        }
        Amount::Var { of: object }
        | Amount::StatOf { object, .. }
        | Amount::CountersOn { object, .. }
        | Amount::BlockersOf { object, .. } => erase_member_slot(object),
        Amount::LifeOf { player } | Amount::PlayerCounters { player, .. } => match player {
            PlayerExpr::Is { who }
            | PlayerExpr::ControllerOf { object: who }
            | PlayerExpr::OwnerOf { object: who } => erase_member_slot(who),
            PlayerExpr::OpponentsOf { .. }
            | PlayerExpr::EachPlayer
            | PlayerExpr::Union { .. }
            | PlayerExpr::Where { .. } => return false,
        },
        Amount::Fixed { .. } => {}
    }
    true
}

/// Compare independent leaves after erasing the member slot from their typed
/// operands. `group_leaf_slot` proves all target reads name that same member.
fn group_leaf_shape(node: &kir::Node, member: u32) -> Option<Verb> {
    use kir::{Change, CombatProhibitionScope, DamageTo, Destination, Ref, SetExpr};
    if node.group_leaf_slot() != Some(member) {
        return None;
    }
    let mut verb = node.verb()?.clone();
    let recipient = match &mut verb {
        Verb::Damage { hits, .. } => {
            let [kir::DamageHit { to, amount }] = hits.as_mut_slice() else {
                return None;
            };
            let [DamageTo::Ref { who }] = to.as_mut_slice() else {
                return None;
            };
            if !normalize_group_amount(amount) {
                return None;
            }
            who
        }
        Verb::RestrictCombat {
            affects: CombatProhibitionScope::Target { target },
            ..
        }
        | Verb::InstallRule {
            rule:
                kir::InstallableRule::Activation(kir::ActivationProhibition {
                    affects: target, ..
                }),
            ..
        } => target,
        Verb::PutCounters { parts } => match parts.as_mut_slice() {
            [
                kir::CounterPart {
                    on: SetExpr::One { object },
                    amount,
                    ..
                },
            ] => {
                if !normalize_group_amount(amount) {
                    return None;
                }
                object
            }
            _ => return None,
        },
        Verb::Continuous {
            what: SetExpr::One { object },
            changes,
            until: kir::Until::EndOfTurn,
        } => {
            let independent = match changes.as_mut_slice() {
                [Change::PowerToughness { power, toughness }] => {
                    normalize_group_amount(power) && normalize_group_amount(toughness)
                }
                [Change::AddKeywords { .. }] => true,
                _ => false,
            };
            if !independent {
                return None;
            }
            object
        }
        Verb::Move {
            what: SetExpr::One { object },
            to: Destination::OwnerHand | Destination::Exile,
        } => object,
        _ => return None,
    };
    *recipient = Ref::Target { slot: 0 };
    Some(verb)
}

pub(in crate::kir) fn validate_resolution_targets(p: &SpellProgram) -> Result<(), String> {
    if matches!(
        p.variable_target_count(),
        Some(kir::VariableTargetCount::ExactlyX | kir::VariableTargetCount::UpToX)
    ) || p.targets.iter().any(|t| {
        t.chooser != Chooser::Controller
            || t.stage != EvaluationStage::Announcement
            || t.mana_value_at_most_announced_x()
    }) {
        return cell("target", "resolution_trigger_announcement");
    }
    validate_target_bindings(p, None, false)
}

/// CR 608.2b, 608.2h: every player and amount slot of a life or draw
/// signature skips the verb when its operand is absent, so reading the
/// unchosen target ("gain life equal to that creature's power", "its
/// controller loses 2 life") does nothing on its own. That holds only for
/// an operand that is the target read itself. Inside a sum, difference or
/// product the other terms still have values ("gain 2 life plus that
/// creature's power" would gain 2), which skipping the whole verb would
/// lose, so such an operand rejects.
fn optional_action(node: &kir::Node) -> &kir::Node {
    match node {
        kir::Node::Optional { node, .. } => node,
        _ => node,
    }
}

fn skips_on_absent_target(node: &kir::Node) -> bool {
    let kir::Node::Do(verb) = node else {
        return false;
    };
    let mut verb = verb.clone();
    let (kir::Verb::GainLife { player, amount }
    | kir::Verb::LoseLife { player, amount }
    | kir::Verb::Draw { player, amount }) = &mut verb
    else {
        return false;
    };
    if matches!(
        amount,
        kir::Amount::StatOf {
            object: kir::Ref::Target { .. },
            ..
        }
    ) {
        *amount = kir::Amount::Fixed { value: 1.into() };
    }
    if matches!(
        player,
        kir::PlayerExpr::ControllerOf {
            object: kir::Ref::Target { .. }
        } | kir::PlayerExpr::OwnerOf {
            object: kir::Ref::Target { .. }
        }
    ) {
        *player = kir::PlayerExpr::EachPlayer;
    }
    kir::target_slots(&kir::Node::Do(verb)).is_empty()
}

/// One verb consumes the occurrence as a set. Later steps can read its
/// result. A resolution payment can guard the batch when it reads no targets.
fn batch_group_node(node: &kir::Node, count: usize) -> bool {
    match node {
        kir::Node::Do(verb) => verb.batches_targets(count),
        kir::Node::Seq(nodes) => {
            let mut consumers = nodes
                .iter()
                .filter(|child| !kir::target_slots(child).is_empty());
            consumers
                .next()
                .is_some_and(|child| batch_group_node(child, count))
                && consumers.next().is_none()
        }
        kir::Node::IfPays {
            payer,
            payment:
                kir::ResolutionCost::Object {
                    cost:
                        ObjectCost::Chosen(ChosenObjectCost {
                            action: ChosenCostAction::Sacrifice,
                            ..
                        }),
                },
            node: body,
            ..
        } if payer.is_you() => batch_group_node(body, count),
        _ => false,
    }
}

fn validate_target_bindings(
    p: &SpellProgram,
    context: Option<Context>,
    modal: bool,
) -> Result<(), String> {
    if p.targets
        .iter()
        .any(|target| target.domain == TargetDomain::StackOrBattlefield)
        && (modal
            || p.targets.len() != 1
            || p.target_group().is_some()
            || p.variable_target_count().is_some()
            || p.has_optional_targets()
            || !p.targets[0].announcement.distinct_from.is_empty())
    {
        return cell("target", "cross_zone_requires_one_required_slot");
    }
    // CR 115.1d, 601.2c, 608.2b: zero targets is a legal announcement.
    // A skipped occurrence can be read only by an independent leaf whose
    // entire action applies to that one object.
    if p.targets.iter().any(|t| t.selection_id.contains('/')) && p.target_group().is_none() {
        return cell("target", "group_identity_outside_one_group");
    }
    if p.variable_target_count().is_some() {
        let mut targeted =
            p.instructions
                .iter()
                .filter_map(|Instruction::Kernel { node, .. }| {
                    (!kir::target_slots(node).is_empty()).then_some(node)
                });
        if !matches!(p.targets.as_slice(), [spec] if matches!(
            spec.domain,
                TargetDomain::BattlefieldPermanent
                | TargetDomain::ControlledBattlefieldPermanent
        )) || p.has_optional_targets()
            || !matches!(targeted.next().and_then(kir::Node::verb), Some(verb) if verb.batches_targets(1))
            || targeted.next().is_some()
        {
            return cell("target", "variable_count_requires_one_batch_occurrence");
        }
    } else if let Some(count) = p.target_group() {
        // CR 115.3, 601.2c, 608.2b: one counted occurrence. Battlefield
        // removal and tap status change every legal member in one
        // simultaneous event (CR 603.6a, 603.10a look-back sees the whole
        // group). Order-free actions are one independent leaf per member, so
        // an unchosen or illegal member skips exactly its own leaves: P/T
        // and keyword changes, counters, combat restrictions, a spell's own
        // damage, and moving a card from its owner's graveyard to hand or
        // exile.
        let targeted: Vec<&kir::Node> = p
            .instructions
            .iter()
            .filter_map(|Instruction::Kernel { node, .. }| {
                (!kir::target_slots(node).is_empty()).then_some(node)
            })
            .collect();
        let battlefield = matches!(
            p.targets[0].domain,
            TargetDomain::BattlefieldPermanent | TargetDomain::ControlledBattlefieldPermanent
        );
        let graveyard = matches!(
            p.targets[0].domain,
            TargetDomain::GraveyardCard { .. }
                | TargetDomain::OwnGraveyardCard
                | TargetDomain::OwnGraveyardCreatureCard
        );
        // CR 608.2f, 603.2c: counters on each legal member are one
        // simultaneous placement over the whole group.
        let placement = |node: &kir::Node| {
            battlefield
                && matches!(node,
                    kir::Node::Do(verb @ kir::Verb::PutCounters { .. })
                        if matches!(verb.sole_counter_part(),
                            Some(kir::CounterPart { on: kir::SetExpr::Targets { slots }, .. })
                                if slots.iter().copied().eq(0..count as u32)))
        };
        // CR 400.7, 608.2b-c: whole-group instructions in turn ("tap them and
        // put a stun counter on each of them"). Every one before the last
        // keeps each member the same object, so each acts on the legal
        // members still there.
        let keeps = |node: &kir::Node| {
            matches!(
                node,
                kir::Node::Do(
                    kir::Verb::Tap { .. } | kir::Verb::Untap { .. } | kir::Verb::PutCounters { .. }
                )
            )
        };
        let whole = |node: &kir::Node| {
            (battlefield || graveyard) && (2..=7).contains(&count) && batch_group_node(node, count)
                || placement(node)
        };
        let batch = targeted.split_last().is_some_and(|(_, before)| {
            before.iter().all(|node| keeps(node)) && targeted.iter().all(|node| whole(node))
        });
        // Leaves come in runs of `count`: member `k` of a run reads slot `k`
        // and the run's leaves are one action up to that slot, so a leaf that
        // reads only some members cannot silently skip the rest.
        let order_free = |node: &kir::Node| match node.verb() {
            // CR 701.35a: each detained member's activation ban is its own
            // rule change, so the run installs no ordering between members.
            Some(
                kir::Verb::PutCounters { .. }
                | kir::Verb::RestrictCombat { .. }
                | kir::Verb::InstallRule {
                    rule: kir::InstallableRule::Activation(_),
                    ..
                },
            ) => battlefield,
            Some(verb) if verb.temporary_modification().is_some() => battlefield,
            Some(kir::Verb::Damage { .. }) => battlefield && context == Some(Context::Spell),
            Some(kir::Verb::Move {
                to: kir::Destination::OwnerHand | kir::Destination::Exile,
                ..
            }) => graveyard,
            _ => false,
        };
        let leaves =
            !targeted.is_empty()
                && targeted.len().is_multiple_of(count)
                && targeted.chunks(count).all(|run| {
                    let Some(shape) = group_leaf_shape(run[0], 0) else {
                        return false;
                    };
                    order_free(run[0])
                        && run.iter().enumerate().skip(1).all(|(k, node)| {
                            group_leaf_shape(node, k as u32).as_ref() == Some(&shape)
                        })
                });
        if !(batch || leaves) {
            return cell("target", "group_requires_batch_or_order_free_leaves");
        }
    } else if p.has_optional_targets() {
        // Independent slots are stored in printed order, so only the
        // final slot may be omitted. Its instruction must act on it alone.
        let optional = p.minimum_target_count();
        if optional + 1 != p.targets.len()
            || !domain(&p.targets[optional].domain).is_some_and(|(route, _)| route == Route::Object)
            || p.instructions.iter().any(|Instruction::Kernel { node, .. }| {
                let slots = kir::target_slots(node);
                let slot = optional as u32;
                slots.contains(&slot) && !p.whole_target_set(node)
                    && !node.places_without_target(slot) && (slots.len() != 1
                    || !matches!(node, kir::Node::Do(
                        kir::Verb::Destroy { what, .. }
                        | kir::Verb::Tap { what }
                        | kir::Verb::Untap { what }
                        | kir::Verb::Move { what, .. }
                    ) if *what == kir::SetExpr::target(slot))
                        && !matches!(node, kir::Node::Do(verb)
                            if verb.sole_counter_part().is_some_and(|part| part.on == kir::SetExpr::target(slot)))
                        && !matches!(node, kir::Node::Do(verb)
                            if verb.temporary_modification().is_some_and(|(what, _)| *what == kir::SetExpr::target(slot)))
                        && !(optional == 0 && skips_on_absent_target(node))
                        && !matches!(node, kir::Node::If { then, otherwise: None, .. }
                            if matches!(optional_action(then).verb(), Some(kir::Verb::Move { what, .. })
                                if *what == kir::SetExpr::target(slot))))
            })
        {
            return cell("target", "up_to_requires_trailing_independent_object_leaves");
        }
    }
    // CR 109.2, 201.5: "another" excludes the ability's own source. With a
    // second occurrence it would instead name a different target, so it is
    // admitted for a permanent's ability with one occurrence or one group.
    if p.targets.iter().any(|t| {
        t.filter
            .as_ref()
            .and_then(|f| f.predicate.as_ref())
            .is_some_and(kir::excludes_source)
    }) && !(matches!(context, Some(Context::Activated | Context::Triggered))
        && (p.targets.len() == 1 || p.target_group().is_some()))
    {
        return cell("target", "another_requires_one_ability_occurrence");
    }
    // CR 702.134a, 608.2b: "power less than this creature's power" reads
    // the source of a triggered ability with one target occurrence.
    if p.targets.iter().any(TargetSpec::requires_source_power)
        && !(context == Some(Context::Triggered) && p.targets.len() == 1 && !modal)
    {
        return cell(
            "target",
            "source_relative_power_requires_one_trigger_occurrence",
        );
    }
    let mut ids = BTreeSet::new();
    for (index, target) in p.targets.iter().enumerate() {
        if usize::try_from(target.slot).ok() != Some(index)
            || target.selection_id.is_empty()
            || !ids.insert(&target.selection_id)
        {
            return Err("unbound, duplicate, or noncontiguous target occurrence".into());
        }
    }
    for target in &p.targets {
        let announcement = &target.announcement;
        if announcement
            .distinct_from
            .windows(2)
            .any(|pair| pair[0] >= pair[1])
            || announcement.distinct_from.iter().any(|slot| {
                *slot >= target.slot
                    || !domain(&target.domain).is_some_and(|(route, _)| route == Route::Object)
                    || !domain(&p.targets[*slot as usize].domain)
                        .is_some_and(|(route, _)| route == Route::Object)
            })
        {
            return cell("target", "distinct_from_requires_earlier_object_slots");
        }
    }
    // CR 115.3, 601.2c: each object occurrence chooses independently, with
    // its own domain and filter (a fight's two creatures, a bite's source
    // and recipient, a mode's targets). The selected program of a spell can
    // also announce a fixed tuple of independently targeted players and
    // permanents through the entity route (CR 700.2c).
    let independent_objects = p
        .targets
        .iter()
        .all(|t| domain(&t.domain).is_some_and(|(route, _)| route == Route::Object));
    if !(independent_objects
        || (modal && context == Some(Context::Spell) && p.uses_mixed_entity_targets()))
        && p.targets
            .windows(2)
            .any(|pair| pair[0].domain != pair[1].domain || pair[0].filter != pair[1].filter)
    {
        return Err("mixed target domains or filters are unsupported".into());
    }
    for t in &p.targets {
        if let TargetDomain::Stack {
            classes,
            predicate,
            target_count,
        } = &t.domain
        {
            use crate::StackTargetClass::Spell;
            if classes.is_empty()
                || target_count.is_some_and(|count| count != 1 || classes.as_slice() != [Spell])
                || classes.windows(2).any(|pair| pair[0] >= pair[1])
                || predicate.as_ref().is_some_and(|pred| {
                    !classes.contains(&Spell)
                        || pred.0.is_empty()
                        || pred.0.iter().any(|atom| match atom {
                            kir::Atom::Type { .. } | kir::Atom::NotType { .. } => false,
                            kir::Atom::AnyType { kinds } => {
                                kinds.len() < 2
                                    || kinds
                                        .iter()
                                        .enumerate()
                                        .any(|(i, kind)| kinds[..i].contains(kind))
                            }
                            kir::Atom::ManaValue { value, .. } => {
                                value.as_fixed().is_none_or(Quantity::is_negative)
                            }
                            kir::Atom::ControlledBy { player } => !player.is_you(),
                            _ => true,
                        })
                })
            {
                return cell("program", "stack_target_classes_or_predicate");
            }
        }
        if let Some(f) = &t.filter {
            if !matches!(
                t.domain,
                TargetDomain::BattlefieldPermanent
                    | TargetDomain::StackOrBattlefield
                    | TargetDomain::ControlledBattlefieldPermanent
                    | TargetDomain::GraveyardCard { .. }
                    | TargetDomain::OwnGraveyardCard
                    | TargetDomain::OwnGraveyardCreatureCard
            ) || (matches!(
                t.domain,
                TargetDomain::GraveyardCard { .. }
                    | TargetDomain::OwnGraveyardCard
                    | TargetDomain::OwnGraveyardCreatureCard
            ) && ((f.types.is_empty() && f.predicate.is_none())
                || !f.non_types.is_empty()
                || !f.non_colors.is_empty()
                || f.opponent
                || f.power.is_some()
                || f.tapped))
                || (matches!(t.domain, TargetDomain::OwnGraveyardCreatureCard)
                    && (!f.types.is_empty() || f.predicate.is_none()))
                || f.predicate.as_ref().is_some_and(|predicate| {
                    // CR 702.134a: a source-relative power bound is
                    // independent of the predicate's fixed terms.
                    f.power
                        .as_ref()
                        .is_some_and(|power| *power != CreaturePowerFilter::LessThanSource {})
                        || kir::audit_target_predicate(
                            predicate,
                            matches!(
                                t.domain,
                                TargetDomain::GraveyardCard { .. }
                                    | TargetDomain::OwnGraveyardCard
                                    | TargetDomain::OwnGraveyardCreatureCard
                            ),
                        )
                        .is_err()
                })
                || f.types
                    .iter()
                    .enumerate()
                    .any(|(i, k)| f.types[..i].contains(k))
                || f.non_types
                    .iter()
                    .enumerate()
                    .any(|(i, k)| f.non_types[..i].contains(k))
                || f.non_colors.contains(&Color::C)
                || f.non_colors
                    .iter()
                    .enumerate()
                    .any(|(i, k)| f.non_colors[..i].contains(k))
                || (t.domain == TargetDomain::ControlledBattlefieldPermanent && f.opponent)
                || (matches!(
                    t.domain,
                    TargetDomain::BattlefieldPermanent
                        | TargetDomain::StackOrBattlefield
                        | TargetDomain::ControlledBattlefieldPermanent
                ) && f
                    .types
                    .iter()
                    .chain(&f.non_types)
                    .any(|k| matches!(k, CardKind::Instant | CardKind::Sorcery)))
            {
                return Err("unsupported permanent/spell target filter".into());
            }
        } else if matches!(
            t.domain,
            TargetDomain::BattlefieldPermanent
                | TargetDomain::ControlledBattlefieldPermanent
                | TargetDomain::StackOrBattlefield
        ) {
            return Err("permanent target requires explicit filter".into());
        }
    }
    Ok(())
}

/// CR 605.1a, 605.3b: a targetless nonloyalty activation that could add
/// mana uses the immediate route unless it moves a card to or from a library.
fn immediate_mana_program(program: &SpellProgram) -> bool {
    if !program.targets.is_empty() {
        return false;
    }
    let to_library = |destination: &kir::Destination| {
        matches!(
            destination,
            kir::Destination::OwnerLibraryTop
                | kir::Destination::OwnerLibraryBottom
                | kir::Destination::OwnerLibraryBottomRandom
                | kir::Destination::OwnerLibraryShuffled
        )
    };
    let from_library = |what: &kir::SetExpr| {
        matches!(
            what,
            kir::SetExpr::Matching {
                zone: kir::ZoneExpr::Library { .. },
                ..
            }
        )
    };
    let mut adds = false;
    let mut moves_library_card = false;
    for instruction in &program.instructions {
        let Instruction::Kernel { node, .. } = instruction;
        kir::visit_verbs(node, &mut |verb| match verb {
            kir::Verb::AddMana { .. } => adds = true,
            kir::Verb::Draw { .. }
            | kir::Verb::Mill { .. }
            | kir::Verb::ExileLibraryTop { .. }
            | kir::Verb::PartitionLibraryTop {
                destination: kir::LibraryPartitionDestination::Graveyard,
                ..
            } => moves_library_card = true,
            kir::Verb::Search { search, .. } => {
                moves_library_card |= search.from.is_library() || to_library(&search.to);
            }
            kir::Verb::Move { what, to } => {
                moves_library_card |= from_library(what) || to_library(to);
            }
            kir::Verb::Play { what, .. } => moves_library_card |= from_library(what),
            _ => {}
        });
    }
    adds && !moves_library_card
}

fn activated(d: &Definition, a: &ActivatedAbility) -> Result<(), String> {
    if !a.cost.validate_terms(a.functioning_zone, false) {
        return cell("cost", "activation_terms");
    }
    if a.cost.chosen_counter_removal().is_some()
        && (a.cost.has_source_object_cost(ChosenCostAction::Sacrifice)
            || a.cost
                .chosen()
                .is_some_and(|cost| cost.action == ChosenCostAction::Sacrifice))
    {
        return cell("cost", "competing_cost_result");
    }
    if a.cost.loyalty().is_some()
        && (d.characteristics.kind != CardKind::Planeswalker
            || a.program.timing != SpellTiming::MainPhase)
    {
        return cell("cost", "loyalty");
    }
    if a.cost.loyalty().is_none() && a.programs().any(immediate_mana_program) {
        return cell("activated", "mana_production_requires_immediate_resolution");
    }
    // CR 601.2f, 602.2b: an ability's own cost change applies to the mana
    // its mana window pays.
    if a.cost_changes.iter().any(|change| {
        kir::counts_all_counter_kinds(change.multiplier.as_ref(), change.condition.as_ref())
    }) {
        return cell("activated", "all_kinds_counter_count");
    }
    if !a.cost_changes.is_empty()
        && (a.cost.mana().is_none()
            || !a
                .cost_changes
                .iter()
                .all(kir::activation_cost_change_supported))
    {
        return cell("activated", "cost_change");
    }
    // CR 107.3a, 107.4e-f, 602.2b: a battlefield ability's X and hybrid or
    // Phyrexian symbols are announced before its targets and paid in its
    // mana window; a modal ability or another zone has no announcement.
    if (a.x_mana_cost || !a.hybrid_mana.is_empty())
        && (a.functioning_zone != FunctioningZone::Battlefield
            || a.modal.is_some()
            || a.cost.mana().is_none()
            || !a.hybrid_mana.iter().all(hybrid_symbol)
            // CR 119.4, 601.2h: a Phyrexian life payment beside a printed
            // "Pay N life" would need one combined life check.
            || (a.hybrid_mana
                .iter()
                .any(|s| s.colors.contains(&HybridPayment::PayTwoLife))
                && a.cost.life().is_some()))
    {
        return cell("activated", "announced_mana");
    }
    let crew = a
        .cost
        .chosen()
        .is_some_and(|cost| cost.minimum_power.is_some());
    // CR 208.3, 702.122a: the vehicle becomes an artifact creature with
    // its printed power and toughness.
    let animates = |changes: &[kir::Change]| {
        changes.iter().any(
            |c| matches!(c, kir::Change::AddTypes { kinds } if kinds.contains(&CardKind::Creature)),
        )
    };
    let statless_animation = a.programs().any(|program| {
        program.instructions.iter().any(|i| {
            matches!(i, Instruction::Kernel {
            node: kir::Node::Do(kir::Verb::Continuous { changes, .. }), ..
        } if animates(changes)
            && !changes.iter().any(|c| matches!(c, kir::Change::SetPowerToughness { power: Some(_), .. })))
        })
    });
    if crew != statless_animation
        || crew
            && (d.characteristics.subtypes != ["Vehicle"]
                || a.modal.is_some()
                || a.restriction.is_some()
                || a.cost.0.len() != 1
                || a.program.timing != SpellTiming::Instant
                || !a.program.targets.is_empty()
                || !matches!(a.program.instructions.as_slice(), [Instruction::Kernel {
            node: kir::Node::Do(kir::Verb::Continuous { changes, until: kir::Until::EndOfTurn, .. }), ..
        }] if !changes.iter().any(|c| matches!(c, kir::Change::SetColors { .. } | kir::Change::AddKeywords { .. }))))
    {
        return cell("activated", "crew_shape");
    }
    // CR 602.2b, 700.2: a modal activation is a battlefield ability whose
    // every selection is checked below as its own program.
    if let Some(modal) = &a.modal {
        if a.functioning_zone != FunctioningZone::Battlefield {
            return cell("modal", "activation_source");
        }
        modal_shape(&a.program, modal, true)?;
    }
    if a.cost
        .has_source_object_cost(ChosenCostAction::ExileFromGraveyard)
    {
        if a.restriction.is_some() || a.cost.0.len() != 2 || a.cost.mana().is_none() {
            return cell("activated", "off_battlefield_cost");
        }
        return program(
            &a.program,
            Context::Activated,
            a.functioning_zone,
            None,
            false,
        );
    }
    // CR 702.84a: unearth is a sorcery-speed graveyard ability of a
    // permanent card paying one fixed mana cost.
    if a.functioning_zone == FunctioningZone::Graveyard
        && let Some(cost) = a.cost.mana_only()
    {
        if !a.is_unearth()
            || !matches!(
                d.characteristics.kind,
                CardKind::Creature | CardKind::Artifact | CardKind::Enchantment
            )
            || cost.generic.is_negative()
            || cost.colored.contains(&Color::C)
            || (cost.generic == Quantity::zero() && cost.colored.is_empty())
        {
            return cell("activated", "unearth");
        }
        return program(
            &a.program,
            Context::Activated,
            a.functioning_zone,
            None,
            false,
        );
    }
    // CR 702.29a/e, 602.2a: cycling and typecycling use fixed mana and the
    // exact hand card, then draw one or search, reveal and shuffle.
    if a.program.instructions.iter().any(is_entry_effect_move) {
        return cell("activated", "entry_effect_move_requires_graveyard_source");
    }
    if a.functioning_zone == FunctioningZone::Hand {
        if !hand_discard_activation(a) {
            return cell("activated", "hand");
        }
        return program(
            &a.program,
            Context::Activated,
            a.functioning_zone,
            None,
            false,
        );
    }
    if a.functioning_zone != FunctioningZone::Battlefield
        || !matches!(
            d.characteristics.kind,
            CardKind::Creature
                | CardKind::Artifact
                | CardKind::Enchantment
                | CardKind::Land
                | CardKind::Planeswalker
        )
    {
        return cell("activated", "source");
    }
    if let Some(r) = &a.restriction
        && (r.window.is_none() && r.each_turn_limit().is_none() && r.condition.is_none()
            || r.once_each_turn && r.times_each_turn.is_some()
            || r.times_each_turn.is_some_and(|n| n < 2)
            || r.window.is_some() && a.program.timing == SpellTiming::MainPhase
            || r.condition.as_ref().is_some_and(|c| {
                kir::check_cond(kir::CondSite::Activation { source: true }, c).is_err()
            }))
    {
        return cell("activated", "restriction");
    }
    let equips_source = a.programs().any(|p| {
        p.instructions
            .iter()
            .any(|Instruction::Kernel { node, .. }| {
                node.any_verb(&mut |verb| {
                    matches!(
                        verb,
                        kir::Verb::Attach {
                            to: kir::Ref::Target { .. },
                            ..
                        }
                    )
                })
            })
    });
    if equips_source
        && !(a.modal.is_none()
            && d.characteristics.subtypes == ["Equipment"]
            && a.cost.mana_only().is_some()
            && a.program.timing == SpellTiming::MainPhase
            && matches!(a.program.targets.as_slice(), [t]
                if t.domain == TargetDomain::ControlledBattlefieldPermanent
                    && t.filter.as_ref().is_some_and(equip_filter))
            && matches!(
                a.program.instructions.as_slice(),
                [Instruction::Kernel {
                    node: kir::Node::Do(kir::Verb::Attach {
                        what: kir::Ref::Source,
                        to: kir::Ref::Target { slot: 0 }
                    }),
                    ..
                }]
            ))
    {
        return cell("activated", "equip");
    }
    for p in a.programs() {
        if a.modal.as_ref().and_then(|m| m.selections.get(&0)) != Some(p) {
            validate_program(
                p,
                Context::Activated,
                a.functioning_zone,
                None,
                a.x_mana_cost,
                false,
                super::activation_cost_object(a),
                a.cost.chosen_counter_removal().is_some(),
                a.only_in_combat(),
            )?;
        }
    }
    Ok(())
}

/// CR 702.6c: additional equip restrictions apply only while targeting.
fn equip_filter(filter: &PermanentFilter) -> bool {
    filter.requires_creature()
        && filter.non_types.is_empty()
        && filter.non_colors.is_empty()
        && !filter.opponent
        && !filter.tapped
        && filter.power.is_none()
        && filter
            .predicate
            .as_ref()
            .is_none_or(|pred| match pred.0.as_slice() {
                [kir::Atom::Legendary] => true,
                [kir::Atom::Subtype { subtype }] => kir::is_creature_subtype(subtype),
                _ => false,
            })
}

/// CR 303.4a: the Aura's one announced target encodes the enchant predicate.
fn enchant_target(targets: &[TargetSpec]) -> bool {
    let [t] = targets else { return false };
    if t.slot != 0
        || t.selection_id.is_empty()
        || t.stage != EvaluationStage::Announcement
        || t.chooser != Chooser::Controller
    {
        return false;
    }
    t.is_enchant_restriction()
}

/// The event row: an admitted event pattern and intervening condition
/// (CR 603.2, 603.4) on a battlefield permanent's triggered ability.
fn triggered_mana_body(a: &TriggeredAbility) -> Result<(), String> {
    if a.condition.pattern().taps_for_mana() {
        if a.programs().any(|p| !p.targets.is_empty()) {
            return cell("trigger", "mana-production:targets");
        }
        if a.programs()
            .flat_map(|p| &p.instructions)
            .any(|instruction| match instruction {
                Instruction::Kernel { node, .. } => {
                    node.any_verb(&mut |verb| matches!(verb, kir::Verb::AddMana { .. }))
                }
            })
            && a.immediate_mana_output().is_none()
        {
            return cell("trigger", "mana-production:immediate-body");
        }
    }
    Ok(())
}

fn triggered(d: &Definition, a: &TriggeredAbility) -> Result<(), String> {
    let kind = d.characteristics.kind;
    let pattern = a.condition.pattern();
    let key = a.condition.reporting_key();
    kir::check_event(pattern, d.characteristics.is_attachment())
        .map_err(|e| format!("cell:trigger:{key}:{e}"))?;
    if pattern
        .alternatives()
        .filter_map(kir::EventPattern::attack_defender)
        .any(|defender| defender.player == Some(kir::AttackPlayerTest::AttachedPlayer))
        && !(d.characteristics.has_supported_aura_subtypes()
            && d.spell.as_ref().is_some_and(|spell| {
                spell
                    .targets
                    .first()
                    .is_some_and(|target| target.domain == TargetDomain::AnyPlayer)
            }))
    {
        return cell("trigger", "attached_player_attacked:aura_host");
    }
    if let Some(chapter) = a.chapter
        && (d.characteristics.subtypes != ["Saga"]
            || !matches!(pattern, kir::EventPattern::CounterThreshold {
                object, counter: kir::CounterKind::Lore, threshold, increasing: true,
            } if *object == kir::Pred::source() && *threshold == chapter && chapter > 0)
            || a.condition.once_each_turn()
            || a.condition.your_turn()
            || a.condition.intervening_if().is_some())
    {
        return cell("trigger", "saga_chapter:source_or_restriction");
    }
    // CR 603.2: a condition of the triggering occurrence is either a turn
    // ordinal over the event's own prefix of the turn, or a printed "while"
    // gate. The rules core keeps one condition record per pending trigger,
    // so it never stands beside an intervening "if" (CR 603.4).
    if let Some(condition) = a.condition.match_if() {
        let ordinal = kir::HistoryQuery::compared(condition).is_some_and(|(query, cmp, value)| {
            cmp == kir::Cmp::Exactly
                && value.to_u32().is_some_and(|n| (1..=4).contains(&n))
                && kir::HistoryQuery::event_prefix(pattern, query.player).as_ref() == Some(query)
        });
        if !ordinal && kir::check_trigger_gate(pattern, condition).is_err() {
            return match kir::HistoryQuery::compared(condition) {
                Some(_) => cell("trigger", "event_history_match"),
                None => cell("trigger", "match_if:gate"),
            };
        }
        if a.condition.intervening_if().is_some() {
            return cell("trigger", "match_if:intervening_if");
        }
    }
    if a.condition.once_each_turn()
        && pattern
            .alternatives()
            .any(|event| matches!(event, kir::EventPattern::BecomesTarget { .. }))
    {
        return cell("trigger", "target_announcement:once_each_turn");
    }
    if let Some(condition) = a.condition.intervening_if()
        && kir::check_cond(kir::CondSite::Trigger { pattern }, condition).is_err()
    {
        return cell("trigger", format!("{key}:intervening_if"));
    }
    let zone = pattern.functioning_zone().expect("checked event zone");
    let source_kind = match zone {
        // CR 702.85a, 305.9: any spell, never a land.
        FunctioningZone::Stack => kind != CardKind::Land,
        FunctioningZone::Battlefield | FunctioningZone::Graveyard => !matches!(
            kind,
            CardKind::Instant | CardKind::Sorcery | CardKind::Planeswalker
        ),
        FunctioningZone::Hand | FunctioningZone::Any => false,
    };
    if a.functioning_zone != zone || !source_kind {
        return cell("trigger", format!("{key}:source"));
    }
    triggered_mana_body(a)?;
    if let Some(modal) = &a.modal {
        modal_shape(&a.program, modal, true)?;
    }
    for p in a.programs() {
        if a.modal.as_ref().and_then(|m| m.selections.get(&0)) != Some(p) {
            if d.characteristics.subtypes != ["Equipment"]
                && p.instructions
                    .iter()
                    .any(|Instruction::Kernel { node, .. }| {
                        node.any_verb(&mut |verb| {
                            matches!(
                                verb,
                                kir::Verb::Attach {
                                    what: kir::Ref::Source,
                                    to: kir::Ref::BoundVar { .. },
                                }
                            )
                        })
                    })
            {
                return cell("trigger", "attachment_choice_requires_equipment");
            }
            program(
                p,
                Context::Triggered,
                a.functioning_zone,
                Some(&a.condition),
                d.entry_trigger_reads_x(a),
            )?;
        }
    }
    Ok(())
}

/// The mana row: a battlefield ability of a creature, artifact or land
/// that adds mana, may also cost mana (CR 605.3a, 601.2g-h) or life
/// (CR 119.4), and may perform admitted riders after adding mana
/// ([`kir::mana_rider`]).
/// CR 605.1a, 605.3: mana abilities do not use the stack.
/// CR 106.1, 106.4, 106.7: the admitted productions.
pub(crate) fn mana_production_supported(production: &ManaProduction) -> bool {
    let distinct = |colors: &[Color]| {
        colors
            .iter()
            .enumerate()
            .all(|(i, c)| !colors[..i].contains(c))
    };
    match production {
        ManaProduction::Fixed { symbols } => !symbols.is_empty(),
        ManaProduction::Repeated { symbols, .. } => !symbols.is_empty(),
        ManaProduction::Bundles { options } => {
            (2..=128).contains(&options.len())
                && options.iter().enumerate().all(|(i, bundle)| {
                    (1..=5).contains(&bundle.len())
                        && bundle.windows(2).all(|pair| pair[0] <= pair[1])
                        && !options[..i].contains(bundle)
                })
        }
        ManaProduction::AnyColor
        | ManaProduction::SourceChosenColor
        | ManaProduction::CommanderColor
        | ManaProduction::ChooseDevotion {}
        | ManaProduction::LandsCouldProduce { .. } => true,
        ManaProduction::Choose {
            colors,
            amount,
            source_chosen: false,
        } => colors.len() >= 2 && distinct(colors) && *amount >= Quantity::from(1),
        // CR 105.1, 607.2d: the printed options and one chosen color, which
        // is never colorless.
        ManaProduction::Choose {
            colors,
            amount,
            source_chosen: true,
        } => {
            !colors.is_empty()
                && distinct(colors)
                && !colors.contains(&Color::C)
                && *amount == Quantity::from(1)
        }
        ManaProduction::Instead { .. } | ManaProduction::EventProducedType {} => false,
    }
}

fn mana_ability(d: &Definition, a: &ManaAbility) -> Result<(), String> {
    let sacrifices_source = a.costs.has_source_object_cost(ChosenCostAction::Sacrifice);
    if let Some(cost) = a.costs.chosen()
        && (!matches!(
            cost.action,
            ChosenCostAction::Tap | ChosenCostAction::Sacrifice
        ) || cost.action == ChosenCostAction::Sacrifice && cost.count != 1
            || !matches!(
                a.production,
                ManaProduction::Fixed { .. } | ManaProduction::AnyColor
            )
            || a.costs.0.len() != 1 + usize::from(a.taps_source())
            || cost.minimum_power.is_some()
            || !a.hybrid_mana.is_empty()
            || a.condition.is_some()
            || a.restriction.is_some()
            || a.spend_restriction.is_some()
            || !a.riders.is_empty())
    {
        return cell("mana", "chosen-tap-cost");
    }
    if !matches!(
        d.characteristics.kind,
        CardKind::Creature | CardKind::Artifact | CardKind::Land
    ) || !a.costs.validate_terms(FunctioningZone::Battlefield, true)
        || !a.costs.has_mana_object_payment()
        || a.spend_restriction.as_ref().is_some_and(|r| {
            !r.valid_production()
                || r.reads_creature_type_choice()
                    && !d.static_abilities.iter().any(|a| {
                        matches!(
                            a.effect,
                            StaticEffect::ChooseOnEntry {
                                choice: kir::EntryChoiceSpec::CreatureType
                            }
                        )
                    })
        })
        || !(mana_production_supported(&a.production) || kir::mana_replacement(a))
        || a.production.reads_source_chosen()
            && !d.static_abilities.iter().any(|a| {
                matches!(&a.effect, StaticEffect::ChooseOnEntry { choice } if choice.is_color())
            })
    {
        return cell("mana", name(&a.production));
    }
    // CR 608.2h: a departed source needs last-known information for
    // riders and counter reads. A chosen color also needs the source at
    // restore. Reuse the production checker at admission.
    if sacrifices_source
        && (!a.riders.is_empty()
            || a.production.reads_source_chosen()
            || kir::mana_ability_tiers(a).is_err())
    {
        return cell("mana", name(&a.production));
    }
    // CR 107.4e, 605.3a: each hybrid symbol names two distinct colors and is
    // announced before the nested payment; a Phyrexian life alternative is
    // not admitted on a mana ability.
    if !a.hybrid_mana.iter().all(|symbol| {
        matches!(symbol.colors, [HybridPayment::Mana(x), HybridPayment::Mana(y)]
            if x != y && x != Color::C && y != Color::C)
    }) || a.costs.mana().is_some_and(|m| {
        *m == ManaCost {
            generic: Quantity::zero(),
            colored: vec![],
        }
    }) && !a.hybrid_mana.is_empty()
    {
        return cell("mana", "hybrid");
    }
    if let Some(error) = a.riders.iter().find_map(|r| kir::mana_rider(r).err()) {
        return cell("mana", format!("rider:{error}"));
    }
    // A mana cost would pay nested mana after the condition was read; no
    // admitted conditioned mana ability needs that order.
    if a.condition.as_ref().is_some_and(|c| {
        kir::check_cond(kir::CondSite::Activation { source: true }, c).is_err()
            || a.costs.mana().is_some()
            || !a.hybrid_mana.is_empty()
    }) {
        return cell("mana", "condition");
    }
    Ok(())
}

/// The keyword row (CR 702): evergreen keywords with no parameters.
fn keyword(d: &Definition, k: KeywordAbility) -> bool {
    use KeywordAbility as K;
    let kind = if d.characteristics.subtypes == ["Vehicle"] {
        CardKind::Creature
    } else {
        d.characteristics.kind
    };
    match kind {
        CardKind::Creature => matches!(
            k,
            K::Flash
                | K::Defender
                | K::Trample
                | K::FirstStrike
                | K::DoubleStrike
                | K::Menace
                | K::Hexproof
                | K::Shroud
                | K::Flying
                | K::Reach
                | K::Vigilance
                | K::Haste
                | K::Lifelink
                | K::Deathtouch
                | K::Indestructible
                // CR 702.16a-f: printed protection from one fixed color.
                | K::ProtectionFromWhite
                | K::ProtectionFromBlue
                | K::ProtectionFromBlack
                | K::ProtectionFromRed
                | K::ProtectionFromGreen
                // CR 702.13, 702.14, 702.28, 702.31, 702.36, 702.118.
                | K::Plainswalk
                | K::Islandwalk
                | K::Swampwalk
                | K::Mountainwalk
                | K::Forestwalk
                | K::Intimidate
                | K::Shadow
                | K::Horsemanship
                | K::Fear
                | K::Skulk
                // CR 702.25a: with its trigger (`triggered`).
                | K::Flanking
        ),
        CardKind::Artifact | CardKind::Enchantment => matches!(k, K::Flash | K::Indestructible),
        CardKind::Land => k == K::Indestructible,
        CardKind::Instant | CardKind::Sorcery | CardKind::Planeswalker => false,
    }
}

/// Complete admission of a composed definition. Nothing here defers to a
/// whole-card family, so a rejected row can never be reached another way.
pub(crate) fn validate<T>(
    d: &Definition,
    archive: Option<&AcceptedArchive>,
    inspect_source: impl FnOnce(&serde_json::Value) -> T,
) -> Result<T, String> {
    // CR 702.25a: the flanking marker and the flanking trigger come together.
    if d.keywords.contains(&KeywordAbility::Flanking)
        != d.triggered.iter().any(TriggeredAbility::is_flanking)
    {
        return cell("keyword", "flanking");
    }
    let p = &d.provenance;
    let source: serde_json::Value = strict_read(&p.source_json)?;
    let abilities_json = match &d.back_face {
        Some(back) => format!("[{},{}]", p.abilities_json, back.provenance.abilities_json),
        None => format!("[{}]", p.abilities_json),
    };
    let accepted = match archive {
        Some(archive) => {
            p.archive_manifest_sha256 == archive.manifest_sha256
                && p.parser_sha256 == archive.parser_source_sha256
        }
        None => accepted_provenance(&p.archive_manifest_sha256, &p.parser_sha256),
    };
    if !accepted
        || sha256(p.source_json.as_bytes()) != p.source_sha256
        || sha256(abilities_json.as_bytes()) != p.ast_sha256
    {
        return Err("invalid source/AST provenance".into());
    }
    // Scryfall's layout names the printed relationship of the two parts
    // (https://scryfall.com/docs/api/layouts); every other layout rejects.
    let layout = match source["layout"].as_str() {
        Some("modal_dfc") => FaceLayout::ModalDoubleFaced,
        Some("transform") => FaceLayout::Transforming,
        Some("adventure") => FaceLayout::Adventurer,
        Some("split") => FaceLayout::Split,
        _ => FaceLayout::Single,
    };
    if d.layout != layout || d.back_face.is_some() == layout.is_single() {
        return Err("definition layout disagrees with its printed source".into());
    }
    let Some(back) = &d.back_face else {
        if d.characteristics.front_face_mana_value.is_some() || adventure_subtype(d) {
            return Err("single-face definition has two-part characteristics".into());
        }
        validate_face(d, &source)?;
        return Ok(inspect_source(&source));
    };
    let printed = source["card_faces"]
        .as_array()
        .filter(|faces| faces.len() == 2)
        .ok_or("two-part definition requires two printed faces")?;
    if !back.layout.is_single()
        || back.back_face.is_some()
        || back.oracle_id != d.oracle_id
        || back.characteristics.color_identity != d.characteristics.color_identity
        || source["color_identity"]
            != serde_json::to_value(&d.characteristics.color_identity).map_err(|e| e.to_string())?
        || [d, back].into_iter().zip(printed).any(|(face, source)| {
            source["name"] != face.name
                || face.source_labels.is_none()
                || face.flashback.is_some()
                || !face.graveyard_costs.is_empty()
                || face.retrace
                || face.escape.is_some()
        })
        || d.characteristics.front_face_mana_value.is_some()
        || adventure_subtype(d)
    {
        return Err("unsupported or inconsistent two-part definition".into());
    }
    let permanent = |d: &Definition| {
        !matches!(
            d.characteristics.kind,
            CardKind::Instant | CardKind::Sorcery
        )
    };
    let shape = match d.layout {
        FaceLayout::ModalDoubleFaced => {
            back.characteristics.front_face_mana_value.is_none() && !adventure_subtype(back)
        }
        // CR 712.2, 712.8e, 712.10, 202.3b: both faces of an admitted
        // transforming card are permanents; the back face has no mana cost
        // and takes its mana value from the front face's mana cost. A
        // permanent that stops being a creature leaves combat (CR 506.4).
        // Creature/Aura pairs only enter with a chosen face and have no
        // in-place transform instruction.
        FaceLayout::Transforming => {
            let c = &back.characteristics;
            permanent(d)
                && permanent(back)
                && (d.supports_permanent_face_change()
                    || (d.transformed_cast_cost().is_some()
                        && c.is_attachment()
                        && !d.capabilities.contains(&Capability::TransformSourceV1)
                        && !back.capabilities.contains(&Capability::TransformSourceV1)))
                && c.mana_cost.generic == Quantity::zero()
                && c.mana_cost.colored.is_empty()
                && c.hybrid_mana.is_empty()
                && !back.x_mana_cost
                && !d.x_mana_cost
                && c.front_face_mana_value.as_ref()
                    == Some(
                        &Characteristics {
                            front_face_mana_value: None,
                            ..d.characteristics.clone()
                        }
                        .printed_mana_value(),
                    )
                && !adventure_subtype(back)
        }
        // CR 715.2-715.3: the inset Adventure is an instant or sorcery spell
        // with no ability other than its spell effect; the card's normal
        // characteristics are a permanent's.
        FaceLayout::Adventurer => {
            permanent(d)
                && !permanent(back)
                && adventure_subtype(back)
                && back.spell.is_some()
                && back.characteristics.front_face_mana_value.is_none()
                && back.activated.is_empty()
                && back.triggered.is_empty()
                && back.mana_abilities.is_empty()
                && back.static_abilities.is_empty()
                && back.keywords.is_empty()
        }
        // CR 709.3–4: both parts must be complete spell programs.
        // Permanent splits, fused casts and Aftermath each need distinct rules.
        FaceLayout::Split => {
            let unsupported_keyword = source["keywords"].as_array().is_some_and(|ks| {
                ks.iter()
                    .any(|k| matches!(k.as_str(), Some("Fuse" | "Aftermath")))
            });
            !unsupported_keyword
                && [d, back].iter().all(|half| {
                    !permanent(half)
                        && !adventure_subtype(half)
                        && half.characteristics.front_face_mana_value.is_none()
                        && half.spell.is_some()
                        && half.activated.is_empty()
                        && half.triggered.is_empty()
                        && half.static_abilities.is_empty()
                        && half.mana_abilities.is_empty()
                        && half.keywords.is_empty()
                })
        }
        FaceLayout::Single => false,
    };
    if !shape {
        return Err("unsupported or inconsistent two-part definition".into());
    }
    let mut back_provenance = back.provenance.clone();
    back_provenance.abilities_json.clone_from(&p.abilities_json);
    if &back_provenance != p {
        return Err("two-part source provenance differs by face".into());
    }
    validate_face(d, &printed[0])?;
    validate_face(back, &printed[1])?;
    Ok(inspect_source(&source))
}

/// CR 715.2: the Adventure subtype marks an adventurer's inset spell.
fn adventure_subtype(d: &Definition) -> bool {
    d.characteristics.subtypes.iter().any(|s| s == "Adventure")
}

fn validate_face(d: &Definition, source: &serde_json::Value) -> Result<(), String> {
    let c = &d.characteristics;
    if d.oracle_id.is_empty()
        || d.name.is_empty()
        || c.mana_cost.generic.is_negative()
        || c.colors.contains(&Color::C)
        || c.color_identity.contains(&Color::C)
        || d.capabilities != d.requirements()
    {
        return Err("invalid identity, characteristics, or capability closure".into());
    }
    if let Some(labels) = &d.source_labels
        && (source["oracle_text"].as_str() != Some(labels.text.as_str())
            || labels.blocks.iter().any(|s| s.is_empty())
            || labels
                .activated
                .iter()
                .chain(&labels.triggered)
                .chain(&labels.mana)
                .chain(&labels.statics)
                .any(|b| *b as usize >= labels.blocks.len())
            || labels.activated.len() != d.activated.len()
            || labels.triggered.len() != d.triggered.len()
            || labels.mana.len() != d.mana_abilities.len()
            || labels.statics.len() != d.static_abilities.len()
            || d.spell_programs()
                .chain(d.activated.iter().flat_map(ActivatedAbility::programs))
                .chain(d.triggered.iter().flat_map(TriggeredAbility::programs))
                .flat_map(|program| &program.instructions)
                .any(|instruction| instruction.source_block() as usize >= labels.blocks.len()))
    {
        return Err("invalid source label provenance".into());
    }
    surfaces(d)
}

/// CR 107.4e-f: a two-color hybrid symbol names two distinct colors and a
/// Phyrexian symbol one color and its 2-life alternative.
fn hybrid_symbol(symbol: &ColorHybridSymbol) -> bool {
    match symbol.colors {
        [HybridPayment::Mana(a), HybridPayment::Mana(b)] => {
            a != b && a != Color::C && b != Color::C
        }
        [
            HybridPayment::Mana(a),
            HybridPayment::PayTwoLife | HybridPayment::PayTwoGeneric,
        ] => a != Color::C,
        _ => false,
    }
}

/// The surface rows alone: card shell, keywords, statics, mana abilities,
/// activated and triggered abilities and the spell program. The public tier
/// queries run these, so a definition whose surface no runtime executes
/// earns no tier, regardless of its capability and execution reviews.
pub(crate) fn surfaces(d: &Definition) -> Result<(), String> {
    let c = &d.characteristics;
    if d.static_abilities
        .iter()
        .filter(|ability| {
            matches!(
                ability.effect,
                kir::StaticEffect::Rule {
                    rule: kir::StaticRule::PlayPermission { .. },
                    ..
                }
            )
        })
        .count()
        > 1
    {
        return cell("static", "multiple_static_play_permissions");
    }
    let mut linked_exiles = 0;
    let mut linked_returns = 0;
    for ability in &d.triggered {
        for program in ability.programs() {
            for Instruction::Kernel { node, .. } in &program.instructions {
                kir::visit_verbs(node, &mut |verb| match verb {
                    kir::Verb::Move {
                        to: kir::Destination::ExileLinkedToSource,
                        ..
                    } => linked_exiles += 1,
                    kir::Verb::ReturnFromLinkedExile => linked_returns += 1,
                    _ => {}
                });
            }
        }
        if ability.condition.pattern().casts_source()
            && (ability.condition.once_each_turn()
                || ability.condition.your_turn()
                || ability.condition.intervening_if().is_some()
                || ability.modal.is_some()
                || !ability.program.targets.is_empty())
        {
            return cell("trigger", "self-cast-announcement");
        }
    }
    // CR 714.2, 714.3: admit printed single-faced Saga enchantments
    // with chapter abilities. Other layouts and Saga creatures reject.
    let saga = c.has_subtype("Saga");
    if saga
        && (c.kind != CardKind::Enchantment
            || c.subtypes != ["Saga"]
            || d.layout != FaceLayout::Single
            || d.back_face.is_some()
            || !d.triggered.iter().any(|a| a.chapter.is_some()))
    {
        return cell("shell", "saga");
    }
    if (linked_exiles, linked_returns) != (0, 0) && (linked_exiles, linked_returns) != (1, 1) {
        return cell("trigger", "linked_exile_pair");
    }
    // A spell's X and hybrid or
    // Phyrexian symbols are announced while casting (CR 107.3, 107.4e-f,
    // 601.2b/f); a land has no mana cost to announce (CR 305.1).
    // CR 205.4: the basic supertype is admitted only on a land, whose shell
    // below then requires the land's intrinsic mana (CR 305.6).
    // CR 107.4e-f: a two-color hybrid symbol names two distinct colors and a
    // Phyrexian symbol one color and its 2-life alternative.
    if ((!c.hybrid_mana.is_empty() || d.x_mana_cost) && d.spell.is_none())
        || !c.hybrid_mana.iter().all(hybrid_symbol)
        || (c.kind == CardKind::Planeswalker) != c.loyalty.is_some()
        || c.loyalty.as_ref().is_some_and(Quantity::is_negative)
        || c.snow
        || (c.basic && c.kind != CardKind::Land)
        || c.subtypes.iter().any(|s| {
            // CR 715.2: only an instant or sorcery Adventure; `validate`
            // admits it only as an adventurer's back part.
            (unsupported_rules_subtype(s)
                && s != "Saga"
                && !(s == "Adventure"
                    && matches!(c.kind, CardKind::Instant | CardKind::Sorcery)
                    && c.subtypes == ["Adventure"]))
                || (s == "Vehicle" && (c.kind != CardKind::Artifact || c.subtypes != ["Vehicle"]))
                || (matches!(s.as_str(), "Aura" | "Curse") && !c.has_supported_aura_subtypes())
                || (s == "Equipment"
                    && (c.kind != CardKind::Artifact || c.subtypes != ["Equipment"]))
                || (c.kind != CardKind::Land && basic_land_color(s).is_some())
        })
        || c.subtypes.iter().collect::<BTreeSet<_>>().len() != c.subtypes.len()
        || c.additional_types
            .iter()
            .any(|k| !matches!(k, CardKind::Artifact | CardKind::Enchantment) || *k == c.kind)
        || c.additional_types.windows(2).any(|w| w[0] >= w[1])
        || (!c.additional_types.is_empty()
            && !matches!(c.kind, CardKind::Creature | CardKind::Artifact))
    {
        return cell("shell", "characteristics");
    }
    if let Some(k) = d.keywords.iter().find(|k| !keyword(d, **k)) {
        return cell("keyword", format!("{}:{}", name(k), name(&c.kind)));
    }
    if d.keywords
        .iter()
        .enumerate()
        .any(|(n, k)| d.keywords[..n].contains(k))
    {
        return cell("keyword", "duplicate");
    }
    let cast_timing = if c.kind == CardKind::Instant || d.keywords.contains(&KeywordAbility::Flash)
    {
        SpellTiming::Instant
    } else {
        SpellTiming::MainPhase
    };
    let permanent_spell = |p: &SpellProgram| {
        p.functioning_zone == FunctioningZone::Stack
            && p.timing == cast_timing
            && p.resolution == SpellResolution::Permanent
            && !p.has_optional_targets()
            && p.variable_target_count().is_none()
            && (if c.has_supported_aura_subtypes() {
                enchant_target(&p.targets)
            } else {
                p.targets.is_empty()
            })
            && p.instructions.is_empty()
            && spell_costs(p, Context::Spell)
            && p.optional_additional_costs
                .iter()
                .all(|cost| cost.identity != crate::BUYBACK_COST)
    };
    let shell = match c.kind {
        // CR 302, 208: a creature card has printed power and toughness.
        CardKind::Creature => {
            c.power.is_some()
                && c.toughness.as_ref().is_some_and(|n| {
                    if *n > Quantity::zero() {
                        return true;
                    }
                    // CR 604.3, 613.4a: a characteristic-defining ability
                    // supplies the toughness; zero is a state-based death.
                    if d.static_abilities.iter().any(|a| {
                        matches!(
                            a.effect,
                            kir::StaticEffect::DefinePowerToughness {
                                toughness: Some(_),
                                ..
                            }
                        )
                    }) {
                        return true;
                    }
                    // CR 122.6 and 704.5f: entry counters contribute before
                    // the first state-based toughness check.
                    let mut entry_toughness = n.clone();
                    for ability in &d.static_abilities {
                        if matches!(
                            ability.effect,
                            kir::StaticEffect::EntersWithAnnouncedXCounters {
                                kind: kir::CounterKind::PlusOnePlusOne,
                            } if d.x_mana_cost
                        ) {
                            return true;
                        }
                        if let kir::StaticEffect::EntersWithCounters {
                            kind: kir::CounterKind::PlusOnePlusOne,
                            count,
                            per,
                        } = &ability.effect
                        {
                            if per.is_some() {
                                return true;
                            }
                            entry_toughness.add(count);
                        }
                    }
                    entry_toughness > Quantity::zero()
                })
                && d.intrinsic_zone.is_none()
                && d.spell.as_ref().is_some_and(permanent_spell)
        }
        CardKind::Artifact | CardKind::Enchantment | CardKind::Planeswalker => {
            (if c.subtypes == ["Vehicle"] && c.kind == CardKind::Artifact {
                c.power.is_some() && c.toughness.is_some()
            } else {
                c.power.is_none() && c.toughness.is_none()
            }) && d.intrinsic_zone.is_none()
                && d.spell.as_ref().is_some_and(permanent_spell)
        }
        // CR 305.1, 305.9: lands are played, never cast, and have no mana cost.
        // CR 305.6: a land with basic land types has their intrinsic mana
        // abilities, so its subtypes are either all basic land types with no
        // printed mana ability, or all descriptive.
        CardKind::Land => {
            let typed = c
                .subtypes
                .iter()
                .filter(|s| basic_land_color(s).is_some())
                .count();
            (typed == 0 || (typed == c.subtypes.len() && d.mana_abilities.is_empty()))
                && c.additional_types.is_empty()
                && c.mana_cost.generic == Quantity::zero()
                && c.mana_cost.colored.is_empty()
                && c.power.is_none()
                && c.toughness.is_none()
                && d.spell.is_none()
                && d.intrinsic_zone == Some(FunctioningZone::Battlefield)
        }
        CardKind::Instant | CardKind::Sorcery => {
            !c.legendary
                && c.power.is_none()
                && c.toughness.is_none()
                && d.intrinsic_zone.is_none()
                && d.activated.iter().all(|a| {
                    matches!(
                        a.functioning_zone,
                        FunctioningZone::Hand | FunctioningZone::Graveyard
                    )
                })
                && d.triggered
                    .iter()
                    .all(|ability| ability.condition.pattern().casts_source())
                && d.mana_abilities.is_empty()
                && d.spell.as_ref().is_some_and(|p| p.timing == cast_timing)
        }
    };
    if !shell {
        return cell("shell", name(&c.kind));
    }
    // Keep payment surfaces that can select the same object out of one definition
    // until their selections can be validated together.
    let chosen_costs = || {
        d.activated
            .iter()
            .filter_map(|a| a.cost.chosen().map(|cost| (&a.cost, cost)))
    };
    let additional_tap = (d.improvise || d.convoke)
        && chosen_costs().any(|(terms, cost)| {
            cost.action != ChosenCostAction::Sacrifice
                && (terms.taps_source() || cost.action == ChosenCostAction::Tap)
        });
    if d.improvise && additional_tap {
        return cell("keyword", "improvise:additional-tap-cost");
    }
    if d.convoke && additional_tap {
        return cell("keyword", "convoke:additional-tap-cost");
    }
    if d.delve
        && chosen_costs().any(|(_, cost)| cost.action == ChosenCostAction::ExileFromGraveyard)
    {
        return cell("keyword", "delve:additional-graveyard-exile-cost");
    }
    if d.improvise && (d.spell.is_none() || d.delve || d.convoke) {
        return cell("keyword", "improvise");
    }
    if d.convoke && (d.spell.is_none() || d.delve) {
        return cell("keyword", "convoke");
    }
    if d.delve && d.spell.is_none() {
        return cell("keyword", "delve");
    }
    if d.modal_spell.is_some() && !matches!(c.kind, CardKind::Instant | CardKind::Sorcery) {
        return cell("modal", "nonspell");
    }
    // CR 702.34a: flashback is a fixed mana alternative cost of an instant
    // or sorcery whose own cost announces no X or hybrid choice.
    if let Some(cost) = &d.flashback
        && (!matches!(c.kind, CardKind::Instant | CardKind::Sorcery)
            || d.x_mana_cost
            || !c.hybrid_mana.is_empty()
            || cost.generic.is_negative()
            || cost.colored.contains(&Color::C))
    {
        return cell("keyword", "flashback");
    }
    // The announcement binds one chosen cohort. No admitted term may
    // choose an object created or moved by an earlier term (CR 400.7).
    let chosen_graveyard_cost = d.retrace
        || d.escape.is_some()
        || d.graveyard_costs
            .iter()
            .any(|term| term.chosen_object().is_some());
    if chosen_graveyard_cost && d.spell_programs().any(|p| p.printed_sacrifice().is_some()) {
        return cell("keyword", "graveyard-cast-payment");
    }
    if !d.graveyard_costs.is_empty() {
        let valid = match d.graveyard_costs.as_slice() {
            [CostTerm::PayLife { amount }] => d.flashback.is_some() && *amount > Quantity::zero(),
            [term] => term.chosen_object().is_some_and(|cost| {
                !cost.another
                    && cost.minimum_power.is_none()
                    && cost.valid()
                    && match cost.action {
                        ChosenCostAction::Sacrifice => d.flashback.is_some(),
                        ChosenCostAction::Discard => {
                            d.has_graveyard_discard() && cost.count == 1 && cost.filter.is_empty()
                        }
                        _ => false,
                    }
            }),
            _ => false,
        };
        if !valid
            || !matches!(c.kind, CardKind::Instant | CardKind::Sorcery)
            || d.retrace
            || d.escape.is_some()
            || d.spell.is_none()
        {
            return cell("keyword", "graveyard-cast-payment");
        }
    }
    // CR 702.37a-b: a permanent card of one face with a fixed mana morph
    // cost. An instant or sorcery cast face down would be a creature spell
    // with no permanent to become afterwards.
    if let Some(face_down) = &d.face_down
        && (matches!(c.kind, CardKind::Instant | CardKind::Sorcery)
            || d.back_face.is_some()
            || d.flashback.is_some()
            || face_down.cost.generic.is_negative()
            || face_down.cost.colored.contains(&Color::C))
    {
        return cell("keyword", "morph");
    }
    // CR 702.81a: retrace is a graveyard permission of an instant or sorcery
    // without another graveyard route; its cast announces no X.
    if d.retrace
        && (!matches!(c.kind, CardKind::Instant | CardKind::Sorcery)
            || d.flashback.is_some()
            || d.x_mana_cost
            || d.spell.is_none())
    {
        return cell("keyword", "retrace");
    }
    // CR 702.138a: escape is the only graveyard route of a card whose own
    // cost announces no X or hybrid choice; delve would race its exile.
    if let Some(cost) = &d.escape
        && (d.flashback.is_some()
            || d.retrace
            || d.delve
            || d.spell.is_none()
            || d.x_mana_cost
            || !c.hybrid_mana.is_empty()
            || cost.exile_other == 0
            || cost.mana.generic.is_negative()
            || cost.mana.colored.contains(&Color::C))
    {
        return cell("keyword", "escape");
    }
    // CR 702.74a, 118.9: evoke is a fixed mana alternative cost of a
    // permanent card whose own cost announces no X or hybrid choice, and the
    // definition carries exactly the one sacrifice trigger that reads it.
    let evoke_triggers = d
        .triggered
        .iter()
        .filter(|t| {
            *t.condition.pattern() == kir::EventPattern::self_enters() && matches!(
                t.condition.intervening_if(),
                Some(condition) if kir::HistoryQuery::compared(condition).is_some_and(|(query, _, _)| query.paid_identity() == Some(crate::EVOKE_COST))
            )
        })
        .collect::<Vec<_>>();
    if d.alternative_spell.is_some()
        && d.alternative_cost
            .as_ref()
            .is_none_or(|cost| cost.identity != crate::OVERLOAD_COST)
    {
        return cell("keyword", "alternative-program");
    }
    match &d.alternative_cost {
        None if evoke_triggers.is_empty() => {}
        Some(cost)
            if cost.identity == crate::EVOKE_COST
                && !cost.repeatable
                && cost.permanent_completion.is_none()
                && matches!(
                    c.kind,
                    CardKind::Creature | CardKind::Artifact | CardKind::Enchantment
                )
                && !d.x_mana_cost
                && c.hybrid_mana.is_empty()
                && !cost.mana.generic.is_negative()
                && !cost.mana.colored.contains(&Color::C)
                && matches!(evoke_triggers.as_slice(), [t]
                    if **t == TriggeredAbility::evoke_sacrifice(cost.source_block)) => {}
        // CR 702.109a, 603.7d: dash alone admits a delayed trigger created by
        // a static ability functioning on the stack, via permanent completion.
        // The spell as it resolved supplies the source and controller.
        Some(cost)
            if cost.identity == crate::DASH_COST
                && !cost.repeatable
                && evoke_triggers.is_empty()
                && c.kind == CardKind::Creature
                && !d.x_mana_cost
                && c.hybrid_mana.is_empty()
                && !cost.mana.generic.is_negative()
                && !cost.mana.colored.contains(&Color::C)
                && cost
                    .permanent_completion
                    .as_ref()
                    .is_some_and(|completion| {
                        completion.grant_haste
                            && completion.delayed
                                == kir::Node::delayed_permanent_move(
                                    cost.source_block,
                                    kir::DelayedEvent::step(
                                        crate::BeginningStep::End,
                                        kir::PlayerExpr::EachPlayer,
                                        false,
                                    ),
                                    kir::Destination::OwnerHand,
                                )
                    }) => {}
        Some(cost)
            if cost.identity == crate::OVERLOAD_COST
                && !cost.repeatable
                && cost.permanent_completion.is_none()
                && evoke_triggers.is_empty()
                && matches!(c.kind, CardKind::Instant | CardKind::Sorcery)
                && !d.x_mana_cost
                && c.hybrid_mana.is_empty()
                && d.modal_spell.is_none()
                && !cost.mana.generic.is_negative()
                && d.spell
                    .as_ref()
                    .zip(d.alternative_spell.as_ref())
                    .is_some_and(|(base, alternate)| {
                        base.targets.len() == 1
                            && alternate.targets.is_empty()
                            && !alternate.has_optional_targets()
                            && alternate.variable_target_count().is_none()
                            && alternate.timing == base.timing
                            && alternate.resolution == base.resolution
                            && alternate.additional_costs == base.additional_costs
                            && alternate.optional_additional_costs == base.optional_additional_costs
                    }) => {}
        Some(cost)
            if cost.identity == crate::DISTURB_COST
                && !cost.repeatable
                && cost.permanent_completion.is_none()
                && evoke_triggers.is_empty()
                && c.kind == CardKind::Creature
                && !cost.mana.generic.is_negative()
                && d.transforms()
                && d.back_face.as_ref().is_some_and(|back| {
                    (back.characteristics.kind == CardKind::Creature
                        || (back.characteristics.kind == CardKind::Enchantment
                            && back.characteristics.subtypes == ["Aura"]))
                        && back.spell.is_some()
                }) => {}
        Some(cost)
            if cost.identity == crate::SPECTACLE_COST
                && !cost.repeatable
                && cost.permanent_completion.is_none()
                && evoke_triggers.is_empty()
                && d.spell.is_some()
                && !d.x_mana_cost
                && c.hybrid_mana.is_empty()
                && !cost.mana.generic.is_negative()
                && !cost.mana.colored.contains(&Color::C) => {}
        _ => return cell("keyword", "alternative-cost"),
    }
    // CR 702.30a: an echo trigger is exactly the keyword's own ability on a
    // permanent card, paying one fixed mana cost.
    for t in &d.triggered {
        if matches!(
            t.condition.intervening_if(),
            Some(kir::Cond::Compare {
                left: kir::Amount::UpkeepsInControl { .. },
                ..
            })
        ) {
            let echo = t.program.instructions.first().and_then(|i| match i {
                Instruction::Kernel {
                    node:
                        kir::Node::UnlessPays {
                            payment: kir::ResolutionCost::Mana { cost },
                            ..
                        },
                    source_block,
                } => cost.fixed_cost().map(|mana| (*source_block, mana)),
                _ => None,
            });
            if !matches!(
                c.kind,
                CardKind::Creature | CardKind::Artifact | CardKind::Enchantment
            ) || !echo.is_some_and(|(block, mana)| {
                !mana.generic.is_negative()
                    && !mana.colored.contains(&Color::C)
                    && (mana.generic > Quantity::zero() || !mana.colored.is_empty())
                    && *t == TriggeredAbility::echo(block, mana)
            }) {
                return cell("keyword", "echo");
            }
        }
    }
    if matches!(c.kind, CardKind::Instant | CardKind::Sorcery) {
        if let Some(modal) = &d.modal_spell {
            modal_shape(
                d.spell.as_ref().ok_or("missing spell program")?,
                modal,
                false,
            )?;
            for &mask in modal.selections.keys() {
                if modal
                    .selected_cost_terms(mask, false)?
                    .iter()
                    .any(|term| term.chosen_object().is_some())
                    && (chosen_graveyard_cost || d.convoke || d.improvise)
                {
                    return cell("modal", "combined_object_cost");
                }
            }
        }
        for variant in d.spell_programs() {
            if d.modal_spell.as_ref().and_then(|m| m.selections.get(&0)) != Some(variant) {
                validate_program(
                    variant,
                    Context::Spell,
                    FunctioningZone::Stack,
                    None,
                    d.x_mana_cost,
                    d.modal_spell.is_some(),
                    super::spell_cost_object(variant),
                    false,
                    false,
                )?;
            }
        }
    }
    if d.static_abilities
        .iter()
        .filter(|a| {
            matches!(
                a.effect,
                kir::StaticEffect::PayLifeOrEnterTapped { .. }
                    | kir::StaticEffect::RevealOrEnterTapped { .. }
                    | kir::StaticEffect::ChooseOnEntry { .. }
            )
        })
        .count()
        > 1
    {
        return cell("static", "multiple_entry_choices");
    }
    for a in &d.static_abilities {
        a.validate_static(d)?;
    }
    activation_surfaces(d)?;
    u32::try_from(d.triggered.len()).map_err(|_| "trigger ability index limit")?;
    for a in &d.triggered {
        triggered(d, a)?;
    }
    for a in d.granted_triggered() {
        triggered_mana_body(a)?;
    }
    mana_spent_triggers(d)?;
    Ok(())
}

/// CR 111.3, 602.2, 605.3: a predefined token's abilities use the same
/// decision and resolution surfaces as abilities on printed permanents.
pub(in crate::kir) fn activation_surfaces(d: &Definition) -> Result<(), String> {
    for a in &d.mana_abilities {
        mana_ability(d, a)?;
    }
    u32::try_from(d.activated.len()).map_err(|_| "activated ability index limit")?;
    for a in &d.activated {
        activated(d, a)?;
    }
    Ok(())
}

/// CR 106.6, 603.7a: a "when that mana is spent" trigger is the delayed
/// trigger one mana ability of this face creates for each unit it adds.
/// It exists only through that ability, carries no restriction of its own
/// and is named by exactly one ability; that ability names an existing one.
fn mana_spent_triggers(d: &Definition) -> Result<(), String> {
    let creates = |m: &ManaAbility| match m
        .spend_restriction
        .as_ref()
        .and_then(|r| r.on_spend.as_ref())
    {
        Some(crate::ManaSpendEffect::Trigger { ability, .. }) => Some(*ability as usize),
        _ => None,
    };
    // CR 603.7e: the source is the activated permanent; a sacrificed one
    // would name a later incarnation.
    if d.mana_abilities.iter().any(|m| {
        creates(m).is_some() && m.costs.has_source_object_cost(ChosenCostAction::Sacrifice)
    }) {
        return cell("trigger", "mana_spent:sacrifice");
    }
    // CR 603.7a, 106.6a: the printed creator adds one unit, and each
    // additional unit from a multiplier carries the same spend effect.
    let one_unit = |p: &ManaProduction| match p {
        ManaProduction::Fixed { symbols } => symbols.len() == 1,
        ManaProduction::AnyColor
        | ManaProduction::SourceChosenColor
        | ManaProduction::CommanderColor
        | ManaProduction::LandsCouldProduce { .. } => true,
        ManaProduction::Choose { amount, .. } => *amount == Quantity::from(1),
        _ => false,
    };
    if d.mana_abilities
        .iter()
        .any(|m| creates(m).is_some() && !one_unit(&m.production))
    {
        return cell("trigger", "mana_spent:units");
    }
    for created in d.mana_abilities.iter().filter_map(creates) {
        if !d
            .triggered
            .get(created)
            .is_some_and(|a| matches!(a.condition.pattern(), kir::EventPattern::ManaSpent { .. }))
        {
            return cell("trigger", "mana_spent:missing");
        }
    }
    for (index, a) in d.triggered.iter().enumerate() {
        let spent = matches!(a.condition.pattern(), kir::EventPattern::ManaSpent { .. });
        let creators = d
            .mana_abilities
            .iter()
            .filter(|m| creates(m) == Some(index))
            .count();
        if spent
            && (creators != 1
                || a.condition.once_each_turn()
                || a.condition.your_turn()
                || a.condition.intervening_if().is_some()
                || a.modal.is_some())
        {
            return cell("trigger", "mana_spent:creator");
        }
    }
    Ok(())
}

/// CR 700.2a–d: a selection announces the targets of its chosen modes.
/// Fixed spell selections can also announce independent player and permanent slots.
fn modal_shape(base: &SpellProgram, modal: &ModalSpell, ability: bool) -> Result<(), String> {
    let count = modal.labels.len();
    if let Some(range) = &modal.conditional_count {
        if ability {
            return cell("modal", "conditional-count-context");
        }
        if modal.repeat
            || modal.mode_cost.is_some()
            || range.min > range.max
            || range.max as usize > count
            || (range.min, range.max) == (modal.min, modal.max)
        {
            return cell("modal", "conditional-count-shape");
        }
        kir::check_cond(kir::CondSite::SpellAnnouncement, &range.condition)
            .map_err(|error| format!("cell:modal:conditional-count-condition:{error}"))?;
    }
    let choices = modal.announced_choices();
    if !(2..=ModalSpell::MAX_MODES).contains(&count)
        || modal.labels.iter().any(|label| label.trim().is_empty())
        || modal.max == 0
        || modal.min > modal.max
        || (!modal.repeat && modal.max as usize > count)
        || (modal.repeat && ability)
        || choices.is_empty()
        || !modal.selections.keys().eq(choices.keys())
        || base.functioning_zone != FunctioningZone::Stack
        || base.resolution != SpellResolution::Instructions
        || !base.targets.is_empty()
        || base.variable_target_count().is_some()
        || !base.instructions.is_empty()
        || !base.additional_costs.is_empty()
        || !base.optional_additional_costs.is_empty()
    {
        return cell("modal", "announcement_shape");
    }
    if let Some(cost) = &modal.mode_cost {
        let terms = match cost {
            crate::ModeCost::All { terms } if (modal.max as usize) < count => terms,
            crate::ModeCost::EachBeyondFirst { terms } if modal.max as usize == count => terms,
            _ => return cell("modal", "mode_cost_shape"),
        };
        if ability || modal.repeat || modal.min != 1 {
            return cell("modal", "mode_cost_shape");
        }
        crate::ModeCost::validate_terms(terms)?;
    }
    for (&mask, variant) in &modal.selections {
        if mask == 0 {
            if variant != base {
                return cell("modal", "zero_selection_shape");
            }
            continue;
        }
        let fixed_player_slots = !modal.repeat
            && variant
                .targets
                .iter()
                .all(|target| target.domain.is_player())
            && !variant.has_optional_targets()
            && variant.variable_target_count().is_none()
            && variant.target_group().is_none()
            && variant
                .targets
                .iter()
                .all(|t| t.announcement.distinct_from.is_empty());
        let fixed_mixed_slots = !modal.repeat && variant.uses_mixed_entity_targets();
        if variant.instructions.is_empty()
            || variant.timing != base.timing
            || !variant.additional_costs.is_empty()
            || !variant.optional_additional_costs.is_empty()
            || variant
                .instructions
                .iter()
                .any(|i| i.source_block() != modal.source_block)
            || (variant.targets.len() > 1
                && (ability
                    || !(fixed_player_slots
                        || fixed_mixed_slots
                        || variant.targets.iter().all(|t| {
                            domain(&t.domain).is_some_and(|(route, _)| route == Route::Object)
                        }))))
            || (variant.targets.len() > 1
                && variant.target_group().is_none()
                && variant.instructions.iter().any(|instruction| {
                    let Instruction::Kernel { node, .. } = instruction;
                    let slots = kir::target_slots(node);
                    // A fight reads both independent targets and does nothing
                    // if either is illegal (CR 608.2b, 701.14b).
                    !slots.is_empty()
                        && !matches!(node, kir::Node::Do(_) if slots.len() == 1)
                        && !matches!(node, kir::Node::Do(kir::Verb::Fight { .. }) if slots.len() == 2)
                }))
            || (ability && variant.has_optional_targets())
        {
            return cell("modal", "selection_shape");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kir::Context;
    fn bears() -> Definition {
        let mut d = Catalog::read(include_str!(
            "../../../../../tests/fixtures/expected-ir.json"
        ))
        .unwrap()
        .definitions
        .into_iter()
        .find(|d| d.name == "Grizzly Bears")
        .unwrap();
        d.source_labels = None;
        d
    }
    fn ability(cost: ActivationCost, program: SpellProgram) -> ActivatedAbility {
        ActivatedAbility {
            x_mana_cost: false,
            hybrid_mana: vec![],
            modal: None,
            cost_changes: vec![],
            functioning_zone: FunctioningZone::Battlefield,
            restriction: None,
            cost,
            program,
        }
    }
    fn with(change: impl FnOnce(&mut Definition)) -> Definition {
        let mut d = bears();
        change(&mut d);
        d.capabilities = d.requirements();
        d
    }
    fn target(domain: TargetDomain) -> TargetSpec {
        TargetSpec {
            slot: 0,
            selection_id: "line:0:1".into(),
            chooser: Chooser::Controller,
            stage: EvaluationStage::Announcement,
            domain,
            announcement: Default::default(),
            filter: None,
        }
    }
    fn damage() -> Instruction {
        Instruction::act(
            kir::Verb::Damage {
                source: kir::Ref::Source,
                hits: vec![kir::DamageHit {
                    to: vec![kir::DamageTo::Ref {
                        who: kir::Ref::Target { slot: 0 },
                    }],
                    amount: kir::Amount::fixed(1),
                }],
            },
            0,
        )
    }

    #[test]
    fn conditional_counter_quantity_replacements_do_not_execute() {
        let definition = |condition| {
            with(|d| {
                d.static_abilities.push(crate::StaticAbility {
                    functioning_zone: FunctioningZone::Battlefield,
                    effect: kir::StaticEffect::Rule {
                        rule: kir::StaticRule::ModifyQuantity {
                            event: kir::QuantityEvent::PutCounters {
                                counter: None,
                                recipients: kir::CounterRecipients::Permanents,
                                origin: kir::ReplacementOrigin::Effect,
                            },
                            change: crate::QuantityModification::Multiply { factor: 2.into() },
                        },
                        condition,
                    },
                });
            })
        };
        assert!(kir::definition_tiers(&definition(None)).is_ok());
        let on_your_turn = kir::Cond::Among {
            player: kir::PlayerExpr::active(),
            players: kir::PlayerExpr::static_controller(),
        };
        let error = kir::definition_tiers(&definition(Some(on_your_turn))).unwrap_err();
        assert!(error.to_string().contains("rule-scope"), "{error}");
    }

    /// CR 118.3, 119.4: a life payment is a mana-ability cost only. A
    /// deserialized stack activation whose composite cost pays life is not
    /// admitted at any tier, so it can never keep the reviewed composite
    /// cost's Hosting tier.
    #[test]
    fn activation_life_payment_executes_only() {
        let tap = |pay_life: Option<Quantity>| {
            with(|d| {
                d.activated.push(ability(
                    {
                        let mut cost = ActivationCost(vec![
                            CostTerm::Mana {
                                cost: ManaCost {
                                    generic: 1.into(),
                                    colored: vec![],
                                },
                            },
                            CostTerm::TapSource,
                            CostTerm::Object {
                                cost: ObjectCost::Source {
                                    action: ChosenCostAction::Sacrifice,
                                },
                            },
                        ]);
                        if let Some(amount) = pay_life {
                            cost.0.push(CostTerm::PayLife { amount });
                        }
                        cost
                    },
                    program(vec![gain(Context::Activated)], vec![]),
                ))
            })
        };
        tap(None).validate().unwrap();
        assert!(
            kir::definition_tiers(&tap(None))
                .unwrap()
                .admits(kir::ExecutionTier::Hosting)
        );
        // CR 119.4: a stack activation's life payment has only earned Executes.
        let paid = tap(Some(1.into()));
        paid.validate().unwrap();

        let tiers = kir::definition_tiers(&paid).unwrap();
        assert!(tiers.admits(kir::ExecutionTier::Executes));
        assert!(!tiers.admits(kir::ExecutionTier::HeadlessQualified));
        assert!(!tiers.admits(kir::ExecutionTier::Hosting));
        // A zero life payment is no printed cost and earns no tier.
        let zero = tap(Some(0.into()));
        assert!(
            zero.validate()
                .unwrap_err()
                .contains("cell:cost:activation_terms")
        );
        assert!(kir::definition_tiers(&zero).is_err());
    }

    #[test]
    fn a_graveyard_choice_does_not_turn_mana_production_into_a_stack_ability() {
        let make = |from| {
            let player = kir::PlayerExpr::you(Context::Activated);
            program(
                vec![
                    Instruction::act(
                        kir::Verb::Search {
                            player: player.clone(),
                            search: kir::SearchSpec {
                                filter: kir::Pred::creatures(),
                                maximum: kir::Amount::fixed(1),
                                to: kir::Destination::OwnerHand,
                                group: None,
                                reveal: from == kir::SelectionZone::Library,
                                from,
                                optional: false,
                            },
                        },
                        0,
                    ),
                    Instruction::act(
                        kir::Verb::AddMana {
                            player,
                            production: ManaProduction::Fixed {
                                symbols: vec![Color::G],
                            },
                            spend_restriction: None,
                        },
                        0,
                    ),
                ],
                vec![],
            )
        };
        let graveyard = ability(
            ActivationCost(vec![CostTerm::TapSource]),
            make(kir::SelectionZone::Graveyard),
        );
        assert_eq!(
            activated(&bears(), &graveyard).unwrap_err(),
            "cell:activated:mana_production_requires_immediate_resolution"
        );
        // Changing the source zone to the library meets CR 605.1a's exception.
        assert!(!immediate_mana_program(&make(kir::SelectionZone::Library)));
    }

    #[test]
    fn printed_mana_use_limit_preserves_the_chosen_cost_boundary() {
        let d = bears();
        let mut a = ManaAbility {
            restriction: Some(crate::ManaActivationRestriction::OnceEachTurn),
            condition: None,
            costs: ActivationCost(vec![CostTerm::TapSource]),
            hybrid_mana: vec![],
            production: ManaProduction::AnyColor,
            spend_restriction: None,
            riders: vec![],
            source_block: 0,
        };
        assert_eq!(mana_ability(&d, &a), Ok(()));
        a.costs = ActivationCost(vec![CostTerm::Object {
            cost: crate::ObjectCost::Chosen(crate::ChosenObjectCost {
                action: ChosenCostAction::Tap,
                filter: kir::Pred::creatures(),
                count: 1,
                minimum_power: None,
                another: true,
            }),
        }]);
        assert_eq!(
            mana_ability(&d, &a),
            Err("cell:mana:chosen-tap-cost".into())
        );
        a.restriction = None;
        assert_eq!(mana_ability(&d, &a), Ok(()));
    }

    /// Additional mana choices, payments and riders have earned Executes.
    /// A rider without an executor rejects the ability.
    #[test]
    fn mana_ability_review_covers_its_production_costs_and_riders() {
        let mana =
            |production: ManaProduction, riders: Vec<kir::Node>, pay_life: Option<Quantity>| {
                let mut d = with(|d| {
                    d.mana_abilities.push(ManaAbility {
                        restriction: None,
                        condition: None,
                        costs: {
                            let mut cost = ActivationCost(vec![CostTerm::TapSource]);
                            if let Some(amount) = pay_life {
                                cost.0.push(CostTerm::PayLife { amount });
                            }
                            cost
                        },
                        hybrid_mana: vec![],
                        production,
                        spend_restriction: None,
                        riders,
                        source_block: 0,
                    })
                });
                d.capabilities = d.requirements();
                d
            };
        let fixed = mana(
            ManaProduction::Fixed {
                symbols: vec![Color::G],
            },
            vec![],
            None,
        );
        fixed.validate().unwrap();
        assert_eq!(
            kir::mana_ability_tiers(&fixed.mana_abilities[0]).unwrap(),
            kir::Tiers::ALL
        );
        let damage = kir::Node::Do(Verb::Damage {
            source: kir::Ref::Source,
            hits: vec![kir::DamageHit {
                to: vec![kir::DamageTo::Ref {
                    who: kir::Ref::controller(Context::Activated),
                }],
                amount: kir::Amount::Fixed { value: 1.into() },
            }],
        });
        let pain = mana(
            ManaProduction::Choose {
                colors: vec![Color::G, Color::U],
                amount: 1.into(),
                source_chosen: false,
            },
            vec![damage],
            Some(1.into()),
        );
        pain.validate().unwrap();
        assert_eq!(
            kir::mana_ability_tiers(&pain.mana_abilities[0]).unwrap(),
            kir::Tiers::EXECUTES
        );
        let tiers = kir::definition_tiers(&pain).unwrap();
        for tier in [
            kir::ExecutionTier::HeadlessQualified,
            kir::ExecutionTier::Search,
            kir::ExecutionTier::Hosting,
        ] {
            assert!(!tiers.admits(tier));
        }
        // A rider read from a target or another player is outside the row.
        let opponent = kir::Node::Do(Verb::GainLife {
            player: PlayerExpr::opponents(kir::Context::Activated),
            amount: kir::Amount::Fixed { value: 1.into() },
        });
        let grove = mana(
            ManaProduction::Fixed {
                symbols: vec![Color::G],
            },
            vec![opponent],
            None,
        );
        assert!(grove.validate().unwrap_err().contains("cell:mana:rider"));
        // A one-color choice is a fixed production, not a choice.
        let single = mana(
            ManaProduction::Choose {
                colors: vec![Color::G],
                amount: 1.into(),
                source_chosen: false,
            },
            vec![],
            None,
        );
        assert!(single.validate().is_err());
    }

    #[test]
    fn composed_definitions_validate_only_through_the_matrix() {
        let tap_gain = || {
            ability(
                ActivationCost(vec![CostTerm::TapSource]),
                program(vec![gain(Context::Activated)], vec![]),
            )
        };
        let valid = with(|d| d.activated.push(tap_gain()));
        valid.validate().unwrap();
        assert!(valid.capabilities.contains(&Capability::ComposedAbilityV1));

        // The marker capability is required and admits nothing beside it.
        let mut hidden = valid.clone();
        hidden.capabilities.remove(&Capability::ComposedAbilityV1);
        assert!(hidden.validate().is_err());
        let mut extra = valid.clone();
        assert!(extra.capabilities.insert(Capability::SagaV1));
        assert_eq!(
            extra.validate().unwrap_err(),
            "invalid identity, characteristics, or capability closure"
        );

        // Instruction row: event-bound and announced-X operations stay out.
        {
            let instruction = Instruction::act(
                Verb::Draw {
                    player: PlayerExpr::you(Context::Spell),
                    amount: kir::Amount::announced_x(),
                },
                0,
            );
            let d = with(|d| {
                d.activated.push(ability(
                    ActivationCost(vec![CostTerm::TapSource]),
                    program(vec![instruction], vec![]),
                ))
            });
            assert!(d.validate().is_err());
        }

        // Both target routes admit the same checked term list.
        let mana = ActivationCost(vec![CostTerm::Mana {
            cost: ManaCost {
                generic: 1.into(),
                colored: vec![],
            },
        }]);
        let pinger = |cost: ActivationCost| {
            with(|d| {
                d.activated.push(ability(
                    cost,
                    program(vec![damage()], vec![target(TargetDomain::AnyDamageTarget)]),
                ))
            })
        };
        pinger(ActivationCost(vec![CostTerm::TapSource]))
            .validate()
            .unwrap();
        pinger(mana.clone()).validate().unwrap();
        let counter = |cost: ActivationCost| {
            with(|d| {
                d.activated.push(ability(
                    cost,
                    program(
                        vec![Instruction::act(
                            Verb::Counter {
                                what: kir::Ref::Target { slot: 0 },
                            },
                            0,
                        )],
                        vec![target(TargetDomain::stack_spells())],
                    ),
                ))
            })
        };
        counter(mana).validate().unwrap();
        counter(ActivationCost(vec![CostTerm::TapSource]))
            .validate()
            .unwrap();

        // CR 603.3d: a triggered ability announces its stack target as it is placed.
        let trigger = |domain: TargetDomain, instruction: Instruction| {
            with(|d| {
                d.triggered.push(TriggeredAbility {
                    chapter: None,
                    modal: None,
                    functioning_zone: FunctioningZone::Battlefield,
                    condition: TriggerCondition::on(kir::EventPattern::self_enters()),
                    program: program(vec![instruction], vec![target(domain)]),
                })
            })
        };
        trigger(TargetDomain::AnyDamageTarget, damage())
            .validate()
            .unwrap();
        trigger(
            TargetDomain::stack_spells(),
            Instruction::act(
                Verb::Counter {
                    what: kir::Ref::Target { slot: 0 },
                },
                0,
            ),
        )
        .validate()
        .unwrap();

        // Shell: an Aura on the wrong type, snow, hybrid and basic nonland cards reject.
        let aura = with(|d| {
            d.activated.push(tap_gain());
            d.characteristics.subtypes = vec!["Aura".into()];
        });
        assert!(aura.validate().is_err());
        let snow = with(|d| {
            d.activated.push(tap_gain());
            d.characteristics.snow = true;
        });
        assert!(snow.validate().is_err());
        let basic_nonland = with(|d| {
            d.activated.push(tap_gain());
            d.characteristics.basic = true;
        });
        assert!(basic_nonland.validate().is_err());

        // Provenance is checked exactly as for a family definition.
        let mut edited = valid.clone();
        edited.provenance.abilities_json.push(' ');
        assert!(edited.validate().is_err());
    }

    fn admit_spell(p: &SpellProgram, announced_x: bool) -> Result<(), String> {
        super::program(p, Context::Spell, FunctioningZone::Stack, None, announced_x)
    }

    fn program(instructions: Vec<Instruction>, targets: Vec<TargetSpec>) -> SpellProgram {
        SpellProgram {
            optional_additional_costs: vec![],
            additional_costs: vec![],
            timing: SpellTiming::Instant,
            resolution: SpellResolution::Instructions,
            functioning_zone: FunctioningZone::Stack,
            variable_target_count: None,
            targets,
            instructions,
        }
    }
    fn gain(context: Context) -> Instruction {
        Instruction::act(
            Verb::GainLife {
                player: PlayerExpr::you(context),
                amount: kir::Amount::fixed(2),
            },
            0,
        )
    }

    /// CR 107.4e, 605.3a: printed mana abilities admit only two-color
    /// hybrid; a granted mana ability admits no hybrid mana cost at all.
    #[test]
    fn mana_ability_hybrid_admits_only_two_color_pairs() {
        use HybridPayment::{Mana, PayTwoGeneric, PayTwoLife};
        let ability = |colors| ManaAbility {
            restriction: None,
            condition: None,
            costs: ActivationCost(vec![CostTerm::TapSource]),
            hybrid_mana: vec![ColorHybridSymbol { colors }],
            production: ManaProduction::Fixed {
                symbols: vec![Color::G, Color::G],
            },
            spend_restriction: None,
            riders: vec![],
            source_block: 0,
        };
        let printed = |colors| with(|d| d.mana_abilities.push(ability(colors)));
        printed([Mana(Color::G), Mana(Color::U)])
            .validate()
            .unwrap();
        for colors in [
            [Mana(Color::W), PayTwoGeneric],
            [Mana(Color::G), PayTwoLife],
        ] {
            assert!(
                printed(colors)
                    .validate()
                    .unwrap_err()
                    .contains("cell:mana:hybrid"),
                "{colors:?}"
            );
        }
        let scope = kir::Scope::Source;
        for colors in [
            [Mana(Color::W), PayTwoGeneric],
            [Mana(Color::G), Mana(Color::U)],
        ] {
            assert!(!kir::granted_mana_supported(&scope, None, &ability(colors)));
        }
        let mut plain = ability([Mana(Color::G), Mana(Color::U)]);
        plain.hybrid_mana.clear();
        assert!(kir::granted_mana_supported(&scope, None, &plain));
    }

    /// CR 613.1f, 613.8: a layer-6 grant fixes its recipients before
    /// abilities are known, so a scope that reads a keyword ("creatures with
    /// first strike") is not admitted by `predicate_in_layer`; a subtype
    /// scope is.
    #[test]
    fn a_mana_grant_whose_scope_reads_a_keyword_rejects() {
        let grant = |atom| {
            with(|d| {
                d.static_abilities.push(crate::StaticAbility {
                    functioning_zone: FunctioningZone::Battlefield,
                    effect: kir::StaticEffect::continuous(
                        kir::Scope::matching(kir::Pred(vec![atom])),
                        vec![kir::Change::GrantAbility {
                            ability: kir::GrantedAbility::Mana(ManaAbility {
                                restriction: None,
                                condition: None,
                                costs: ActivationCost(vec![CostTerm::TapSource]),
                                hybrid_mana: vec![],
                                production: ManaProduction::AnyColor,
                                spend_restriction: None,
                                riders: vec![],
                                source_block: 0,
                            }),
                        }],
                    ),
                });
            })
            .validate()
        };
        grant(kir::Atom::Subtype {
            subtype: "Sliver".into(),
        })
        .unwrap();
        let error = grant(kir::Atom::Keyword {
            keyword: crate::KeywordAbility::FirstStrike,
        })
        .unwrap_err();
        assert_eq!(error, "cell:static:continuous-scope");
    }

    /// CR 119.4, 601.2h: a Phyrexian symbol beside a printed "Pay N life"
    /// rejects at admission rather than checking the two life payments
    /// separately.
    #[test]
    fn phyrexian_activation_with_a_printed_life_payment_rejects() {
        let mut a = ability(
            ActivationCost(vec![
                CostTerm::Mana {
                    cost: ManaCost {
                        generic: Quantity::zero(),
                        colored: vec![],
                    },
                },
                CostTerm::PayLife { amount: 2.into() },
            ]),
            SpellProgram::instructions(SpellTiming::Instant),
        );
        a.hybrid_mana = vec![ColorHybridSymbol {
            colors: [HybridPayment::Mana(Color::G), HybridPayment::PayTwoLife],
        }];
        let d = with(|d| d.activated.push(a));
        assert!(
            surfaces(&d)
                .unwrap_err()
                .contains("cell:activated:announced_mana")
        );
    }

    #[test]
    fn hybrid_symbols_must_be_reviewed_pairs() {
        let symbol = |colors| ColorHybridSymbol { colors };
        let spell = |colors| with(|d| d.characteristics.hybrid_mana = vec![symbol(colors)]);
        use HybridPayment::{Mana, PayTwoLife};
        for colors in [
            [Mana(Color::C), PayTwoLife],
            [PayTwoLife, PayTwoLife],
            [Mana(Color::G), Mana(Color::G)],
            [PayTwoLife, Mana(Color::G)],
            [Mana(Color::G), Mana(Color::C)],
        ] {
            let d = spell(colors);
            assert!(
                d.validate()
                    .unwrap_err()
                    .contains("cell:shell:characteristics"),
                "{colors:?}"
            );
            assert!(kir::definition_tiers(&d).is_err());
        }
        for colors in [
            [Mana(Color::G), PayTwoLife],
            [Mana(Color::G), Mana(Color::U)],
        ] {
            let d = spell(colors);
            d.validate().unwrap();
            assert!(
                kir::definition_tiers(&d)
                    .unwrap()
                    .admits(kir::ExecutionTier::Executes)
            );
        }
    }

    /// CR 115.3, 603.6a, 603.10a, 608.2b: a counted occurrence removes its
    /// battlefield members in one batch; per-member removal leaves and a
    /// graveyard group entering the battlefield one at a time reject.
    #[test]
    fn counted_target_groups_admit_batches_and_order_free_leaves() {
        let group = |domain: TargetDomain, n: u32| -> Vec<TargetSpec> {
            (0..n)
                .map(|slot| {
                    let mut t = target(domain.clone());
                    t.slot = slot;
                    t.selection_id = if slot == 0 {
                        "line:0:1".into()
                    } else {
                        format!("line:0:1/{slot}")
                    };
                    t
                })
                .collect()
        };
        let leaf = |verb: fn(u32) -> Verb, n: u32| -> Vec<Instruction> {
            (0..n).map(|slot| Instruction::act(verb(slot), 0)).collect()
        };
        let creatures: Vec<_> = group(TargetDomain::BattlefieldPermanent, 2)
            .into_iter()
            .map(|t| t.with_filter(PermanentFilter::any().with_types([CardKind::Creature])))
            .collect();
        let batch = Instruction::act(
            Verb::Destroy {
                what: kir::SetExpr::Targets { slots: vec![0, 1] },
                regeneration_forbidden: false,
            },
            0,
        );
        let p = program(vec![batch.clone()], creatures.clone());
        assert_eq!(p.target_group(), Some(2));
        admit_spell(&p, false).unwrap();
        let mut reused = p;
        reused.instructions = vec![Instruction::Kernel {
            node: kir::Node::Seq(vec![
                kir::Node::Do(batch.verb().unwrap().clone()),
                kir::Node::Do(Verb::Tap {
                    what: kir::SetExpr::Targets { slots: vec![0, 1] },
                }),
            ]),
            source_block: 0,
        }];
        assert!(
            admit_spell(&reused, false)
                .unwrap_err()
                .contains("group_requires_batch_or_order_free_leaves")
        );
        let destroy = |slot| Verb::Destroy {
            what: kir::SetExpr::target(slot),
            regeneration_forbidden: false,
        };
        let sequential = program(leaf(destroy, 2), creatures.clone());
        assert!(
            admit_spell(&sequential, false)
                .unwrap_err()
                .contains("group_requires_batch_or_order_free_leaves")
        );
        let cards = group(TargetDomain::OwnGraveyardCreatureCard, 2);
        let enter = |slot| Verb::Move {
            what: kir::SetExpr::target(slot),
            to: kir::Destination::Battlefield {
                controller: PlayerExpr::you(Context::Spell),
                tapped: false,
            },
        };
        assert!(admit_spell(&program(leaf(enter, 2), cards), false).is_err());
        // Order-free leaves need one identical action per member: a follow-up
        // leaf on member zero alone would skip the other member.
        let counter = |slot| {
            Verb::put_counters(
                kir::SetExpr::target(slot),
                kir::CounterKind::PlusOnePlusOne,
                kir::Amount::fixed(1),
            )
        };
        let both = program(leaf(counter, 2), creatures.clone());
        admit_spell(&both, false).unwrap();
        let mut partial = both.clone();
        partial.instructions.push(Instruction::act(counter(0), 0));
        assert!(
            admit_spell(&partial, false)
                .unwrap_err()
                .contains("group_requires_batch_or_order_free_leaves")
        );
        let mut mismatched = both;
        mismatched.instructions[1] = Instruction::act(destroy(1), 0);
        assert!(admit_spell(&mismatched, false).is_err());
        // Erase the member slot in both the recipient and the nested amount.
        let measured = |slot, observed| {
            Verb::put_counters(
                kir::SetExpr::target(slot),
                kir::CounterKind::PlusOnePlusOne,
                kir::Amount::Sum {
                    terms: vec![
                        kir::Amount::fixed(1),
                        kir::Amount::StatOf {
                            object: kir::Ref::Target { slot: observed },
                            stat: kir::Stat::Power,
                        },
                    ],
                },
            )
        };
        let mut measured_group = program(
            vec![
                Instruction::act(measured(0, 0), 0),
                Instruction::act(measured(1, 1), 0),
            ],
            creatures.clone(),
        );
        admit_spell(&measured_group, false).unwrap();
        measured_group.instructions[1] = Instruction::act(measured(1, 0), 0);
        assert!(
            admit_spell(&measured_group, false)
                .unwrap_err()
                .contains("group_requires_batch_or_order_free_leaves")
        );
        // A resolution-time count is never re-read once per member, even
        // when it is nested in an otherwise valid amount.
        let counted = |slot| {
            Verb::put_counters(
                kir::SetExpr::target(slot),
                kir::CounterKind::PlusOnePlusOne,
                kir::Amount::Half {
                    of: Box::new(kir::Amount::Count {
                        set: kir::SetExpr::battlefield(kir::Pred::creatures()),
                    }),
                    round_up: false,
                },
            )
        };
        assert!(
            admit_spell(&program(leaf(counted, 2), creatures.clone()), false)
                .unwrap_err()
                .contains("group_requires_batch_or_order_free_leaves")
        );
        // A group identity cannot be split across different occurrences.
        let mut split = creatures.clone();
        split[1].selection_id = "line:0:9/1".into();
        assert!(admit_spell(&program(vec![batch.clone()], split), false).is_err());
        let mut variable = program(
            vec![Instruction::act(destroy(0), 0)],
            vec![creatures[0].clone()],
        );
        variable.variable_target_count = Some(kir::VariableTargetCount::ExactlyX);
        assert!(
            admit_spell(&variable, false)
                .unwrap_err()
                .contains("variable_group_requires_announced_x")
        );
        assert!(
            admit_spell(&variable, true)
                .unwrap_err()
                .contains("variable_count_requires_one_batch_occurrence")
        );
        variable.instructions = vec![Instruction::act(
            Verb::Destroy {
                what: kir::SetExpr::Targets { slots: vec![0] },
                regeneration_forbidden: false,
            },
            0,
        )];
        admit_spell(&variable, true).unwrap();
        variable.targets.push(creatures[1].clone());
        assert!(admit_spell(&variable, true).is_err());
    }

    #[test]
    fn mixed_targets_admit_only_one_required_owner_hand_slot() {
        let mut mixed = target(TargetDomain::StackOrBattlefield);
        mixed.filter = Some(PermanentFilter {
            types: vec![CardKind::Creature],
            non_types: vec![],
            non_colors: vec![],
            opponent: false,
            tapped: false,
            power: None,
            predicate: None,
        });
        let operand = kir::Ref::Target { slot: 0 };
        let movement = Instruction::move_target(0, kir::Destination::OwnerHand, 0);
        let valid = program(vec![movement.clone()], vec![mixed.clone()]);
        admit_spell(&valid, false).unwrap();
        assert!(super::validate_target_bindings(&valid, Some(Context::Spell), true).is_err());

        for mut second in [mixed.clone(), target(TargetDomain::AnyPlayer)] {
            second.slot = 1;
            second.selection_id = "line:0:2".into();
            let mut invalid = valid.clone();
            invalid.targets.push(second);
            assert!(
                admit_spell(&invalid, false)
                    .unwrap_err()
                    .contains("cross_zone_requires_one_required_slot")
            );
        }

        let mut optional = valid.clone();
        optional.targets[0].announcement.optional = true;
        assert!(admit_spell(&optional, false).is_err());

        let you = PlayerExpr::you(Context::Spell);
        let what = kir::SetExpr::target(0);
        for forbidden in [
            Verb::Counter { what: operand },
            Verb::CopySpell {
                what: operand,
                copier: you.clone(),
                count: kir::Amount::fixed(1),
                may_retarget: true,
            },
            Verb::Move {
                what: what.clone(),
                to: kir::Destination::Exile,
            },
            Verb::Continuous {
                what,
                changes: vec![kir::Change::Controller { player: you }],
                until: kir::Until::EndOfTurn,
            },
            Verb::Draw {
                player: PlayerExpr::OwnerOf { object: operand },
                amount: kir::Amount::fixed(1),
            },
            Verb::Draw {
                player: PlayerExpr::ControllerOf { object: operand },
                amount: kir::Amount::fixed(1),
            },
            Verb::Shuffle {
                player: PlayerExpr::ControllerOf { object: operand },
            },
        ] {
            let instruction = Instruction::act(forbidden, 0);
            let invalid = program(
                vec![movement.clone(), instruction.clone()],
                vec![mixed.clone()],
            );
            assert!(admit_spell(&invalid, false).is_err(), "{instruction:?}");
        }
    }

    #[test]
    fn program_targets_must_be_bound_and_used() {
        let mut p = program(vec![damage()], vec![target(TargetDomain::AnyDamageTarget)]);
        admit_spell(&p, false).unwrap();
        p.targets.clear();
        assert!(admit_spell(&p, false).is_err());
        p.targets.push(target(TargetDomain::AnyDamageTarget));
        p.instructions = vec![gain(Context::Spell)];
        assert!(admit_spell(&p, false).is_err());
    }
}
