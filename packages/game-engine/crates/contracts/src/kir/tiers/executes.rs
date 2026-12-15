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
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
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
pub enum Route {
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
        TargetDomain::StackOrBattlefield => (Route::StackOrBattlefield, ANY),
        TargetDomain::PlayerOrPlaneswalker => (Route::Entity, ANY),
        TargetDomain::PlayerGraveyardCards { .. } => return None,
    })
}

impl TargetSpec {
    /// Announcement column before combining independent occurrences (CR 601.2c).
    pub fn route(&self) -> Option<Route> {
        domain(&self.domain).map(|(route, _)| route)
    }
}

impl SpellProgram {
    /// CR 115.3, 700.2c: independent slots with different routes use
    /// the entity frame. Stack picks retain their own identity column.
    pub fn uses_mixed_entity_targets(&self) -> bool {
        self.targets
            .windows(2)
            .any(|pair| pair[0].route() != pair[1].route())
            && self.targets.iter().all(|t| {
                matches!(
                    t.route(),
                    Some(Route::Player | Route::Entity | Route::Object | Route::Stack)
                )
            })
    }

    /// CR 601.2c: a dense announcement must identify the chosen specs
    /// uniquely. Counted groups have their own ordered prefix proof.
    pub fn omitted_target(&self, count: usize) -> Result<Option<usize>, String> {
        let mut optional = self
            .targets
            .iter()
            .enumerate()
            .filter(|(_, t)| t.announcement.optional);
        let first = optional.next().map(|(i, _)| i);
        if optional.next().is_some() {
            return cell("target", "ambiguous_independent_omissions");
        }
        match self.targets.len().checked_sub(count) {
            Some(0) => Ok(None),
            Some(1) if first.is_some() => Ok(first),
            _ => cell("target", "independent_occurrence_count"),
        }
    }

    fn independent_routes(&self, modal_spell: bool) -> bool {
        if self
            .targets
            .iter()
            .all(|t| t.route() == Some(Route::Object))
        {
            return true;
        }
        self.variable_target_count().is_none()
            && self.targets.iter().all(|t| {
                t.announcement.distinct_from.is_empty()
                    && !t.selection_id.contains('/')
                    && if modal_spell {
                        !t.announcement.optional
                            && matches!(
                                t.route(),
                                Some(Route::Player | Route::Entity | Route::Object | Route::Stack)
                            )
                    } else {
                        t.domain.is_player() || t.domain.is_battlefield_permanent()
                    }
            })
            && (modal_spell || self.uses_mixed_entity_targets())
    }
}

/// CR 601.2b, 601.2f-h: a spell's own additional costs: one chosen
/// sacrifice of a reviewed quality or one positive or announced-X life
/// payment (CR 107.3a, 119.4), and optional fixed mana costs with distinct identities
/// (CR 702.33a). No ability declares either.
fn spell_costs(p: &SpellProgram, context: Context) -> bool {
    let mana_ok = |m: &ManaCost| !m.generic.is_negative() && !m.colored.contains(&Color::C);
    (p.additional_costs.is_empty() && p.optional_additional_costs.is_empty())
        || (context == Context::Spell
            && matches!(p.additional_costs.as_slice(), [] | [_])
            && p.additional_costs.iter().all(|term| {
                term.life().is_some_and(|life| match life {
                    CostQuantity::Fixed(n) => *n > Quantity::zero(),
                    CostQuantity::X => true,
                }) || term.chosen_object().is_some_and(|cost| {
                    (cost.fixed_count() == Some(1) || cost.announces_x())
                        && !cost.another
                        && cost.minimum_power.is_none()
                        && cost.valid_counting_x()
                })
            })
            && p.optional_additional_costs
                .iter()
                .enumerate()
                .all(|(n, c)| {
                    !c.identity.is_empty()
                        && !matches!(c.identity.as_str(), crate::EVOKE_COST | crate::DASH_COST
                            | crate::OVERLOAD_COST | crate::DISTURB_COST
                            | crate::SPECTACLE_COST | crate::PRINTED_ALTERNATIVE_COST)
                        && c.permanent_completion.is_none()
                        // CR 601.2b: only an alternative cost carries an
                        // offer condition; the core reads none here.
                        && c.condition.is_none()
                        && match c.terms.as_slice() {
                            [CostTerm::Mana { cost }] => {
                                mana_ok(cost)
                                    && (cost.generic > Quantity::zero() || !cost.colored.is_empty())
                            }
                            [term] if term.chosen_counter_placement().is_some() => {
                                !c.repeatable
                                    && p.additional_costs.is_empty()
                                    && p.optional_additional_costs.len() == 1
                                    && ActivationCost(c.terms.clone())
                                        .validate_terms(FunctioningZone::Battlefield, false)
                            }
                            _ => false,
                        }
                        && !p.optional_additional_costs[..n]
                            .iter()
                            .any(|o| o.identity == c.identity)
                }))
}

/// CR 118.9, 119.4, 601.2h: the terms a printed alternative cost pays in
/// place of the mana cost. A chosen object is the cast's only one, so the
/// spell's own costs then choose none.
fn printed_alternative_terms(terms: &[CostTerm], spell: Option<&SpellProgram>) -> bool {
    let (mut chosen, mut mana) = (0, 0);
    let terms_ok = terms.iter().all(|term| match term {
        // The core pays only the first mana term (`OptionalCostDeclaration::mana_term`).
        CostTerm::Mana { cost } => {
            mana += 1;
            !cost.generic.is_negative() && !cost.colored.contains(&Color::C)
        }
        CostTerm::PayLife { amount } => *amount > Quantity::zero(),
        CostTerm::Object {
            cost: ObjectCost::Chosen(cost),
        } => {
            chosen += 1;
            cost.action != ChosenCostAction::Tap
                && cost.minimum_power.is_none()
                && !cost.another
                && cost.valid()
        }
        _ => false,
    });
    terms_ok
        && mana <= 1
        && chosen <= 1
        && (chosen == 0
            || spell.is_some_and(|p| {
                p.additional_costs.is_empty()
                    && p.optional_additional_costs
                        .iter()
                        .all(|c| c.terms.iter().all(|t| matches!(t, CostTerm::Mana { .. })))
            }))
}

fn paid_cost_reads<'a>(c: &'a kir::Cond, out: &mut Vec<&'a str>) {
    let Ok(()) = c.try_walk(&mut |c| {
        if let kir::Cond::Compare { .. } = c
            && let Some(identity) =
                kir::HistoryQuery::compared(c).and_then(|(query, _, _)| query.paid_identity())
        {
            out.push(identity);
        }
        Ok::<(), std::convert::Infallible>(())
    });
}

fn paid_gate(node: &kir::Node) -> bool {
    let kir::Node::If { condition, .. } = node else {
        return false;
    };
    let mut paid = vec![];
    paid_cost_reads(condition, &mut paid);
    !paid.is_empty()
}

/// `node` with every cost-gated branch emptied, at every depth (a gate
/// inside another `If`, `ForEach`, `Choose` or trigger program included).
fn ungated(node: &kir::Node) -> kir::Node {
    fn strip(node: &mut kir::Node) {
        if paid_gate(node)
            && let kir::Node::If {
                then, otherwise, ..
            } = node
        {
            **then = kir::Node::Seq(vec![]);
            *otherwise = None;
        }
        let Ok(()) = node.try_children_mut(kir::Edges::ALL, &mut |child| {
            strip(child);
            Ok::<(), std::convert::Infallible>(())
        });
    }
    let mut node = node.clone();
    strip(&mut node);
    node
}

/// The optional-cost identities a node reads. The engine announces all
/// program targets whether or not a cost is paid, so a cost-gated branch
/// may read only a target announced either way: one `announced` (read
/// outside every cost-gated branch) or one both branches read. A target
/// only the paid branch reads is refused (CR 601.2c, 702.33d).
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
fn cost_conditions<'a>(
    node: &'a kir::Node,
    announced: &BTreeSet<u32>,
    out: &mut Vec<&'a str>,
) -> Result<(), String> {
    node.try_walk(kir::Edges::RESOLUTION, &mut |node| match node {
        kir::Node::If {
            condition,
            then,
            otherwise,
        } => {
            let before = out.len();
            paid_cost_reads(condition, out);
            let then = kir::target_slots(then);
            let otherwise = otherwise
                .as_deref()
                .map(kir::target_slots)
                .unwrap_or_default();
            if out.len() != before
                && then
                    .symmetric_difference(&otherwise)
                    .any(|slot| !announced.contains(slot))
            {
                return cell("target", "cost_conditional_announcement");
            }
            Ok(())
        }
        // Later passes run only while `again` holds, so a paid-cost read in it
        // gates the body like an If condition does.
        kir::Node::Repeat { again, .. } => {
            paid_cost_reads(again, out);
            Ok(())
        }
        _ => Ok(()),
    })
}

/// CR 601.2d: a fixed total of at least one divided among the sole target
/// occurrence of objects or any targets, its slots at most the total (each
/// target receives at least one), each slot's share read by exactly one
/// damage hit to, or counter part on, that slot.
fn validate_division(p: &SpellProgram, division: &kir::Division) -> Result<(), String> {
    let total = match &division.total {
        kir::Amount::Fixed { value } => value.to_u32().filter(|total| *total >= 1),
        _ => None,
    };
    let Some(total) = total else {
        return cell("division", "total");
    };
    let slots = p.targets.len();
    if p.variable_target_count().is_some()
        || slots == 0
        || (slots > 1 && p.target_group() != Some(slots))
        || slots as u32 > total
        || p.minimum_target_count() > slots
    {
        return cell("division", "occurrence");
    }
    if !matches!(p.targets[0].route(), Some(Route::Entity | Route::Object)) {
        return cell("division", "route");
    }
    let mut read = vec![0u32; slots];
    for Instruction::Kernel { node, .. } in &p.instructions {
        kir::visit_verbs(node, &mut |verb| {
            if let kir::Verb::Damage { hits, .. } = verb {
                for hit in hits {
                    if let kir::Amount::Var {
                        of: kir::Ref::DividedShare { slot },
                    } = hit.amount
                        && let Some(count) = read.get_mut(slot as usize)
                    {
                        *count += 1;
                    }
                }
            }
            if let kir::Verb::PutCounters { parts } = verb {
                for part in parts {
                    if let kir::Amount::Var {
                        of: kir::Ref::DividedShare { slot },
                    } = part.amount
                        && let Some(count) = read.get_mut(slot as usize)
                    {
                        *count += 1;
                    }
                }
            }
        });
    }
    if read.iter().any(|count| *count != 1) {
        return cell("division", "shares");
    }
    Ok(())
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
        &[],
        p,
        context,
        source_zone,
        event,
        announced_x,
        false,
        false,
        false,
        false,
        in_combat,
        false,
        false,
    )
}

fn validate_program(
    linked_costs: &[crate::OptionalCostDeclaration],
    p: &SpellProgram,
    context: Context,
    source_zone: FunctioningZone,
    event: Option<&TriggerCondition>,
    announced_x: bool,
    modal: bool,
    single_cost_object: bool,
    exiles_graveyard_source: bool,
    chosen_counter_removal: bool,
    in_combat: bool,
    linked_type: bool,
    aura: bool,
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
    let announced: BTreeSet<u32> = p
        .instructions
        .iter()
        .flat_map(|Instruction::Kernel { node, .. }| kir::target_slots(&ungated(node)))
        .collect();
    for Instruction::Kernel { node, .. } in &p.instructions {
        cost_conditions(node, &announced, &mut paid)?;
    }
    // CR 702.33d: a triggered program reads its card's costs; `triggered` checks those.
    if context != Context::Triggered
        && paid.iter().any(|id| {
            !p.optional_additional_costs
                .iter()
                .any(|c| c.identity == **id)
        })
    {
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
    // CR 107.3a, 107.3m: a trigger reading an earlier cast's X has
    // no announcement of its own for these comparisons.
    if !announced_x || context == Context::Triggered {
        if p.targets.iter().any(TargetSpec::has_announced_x_bound) {
            return cell("target", "comparison_requires_announced_x");
        }
        reject_unannounced_search_x(p)?;
    }
    // An X-sized target group needs an announced X. For an enters trigger
    // that X is the entering spell's (CR 107.3m), read from history when the
    // trigger is put on the stack; those trigger-time reads (core
    // `api/decision/build.rs`, `divided_counters.rs`) have no admitted
    // consumer yet.
    if matches!(p.variable_target_count(), Some(kir::VariableTargetCount::X)) && !announced_x {
        return cell("target", "variable_group_requires_announced_x");
    }
    // CR 601.2c, 603.3d: a computed bound is read once, as the targets are
    // announced; it may read nothing that exists only later.
    if let Some(kir::VariableTargetCount::Computed { count }) = p.variable_target_count()
        && !count.announcement_readable(context == Context::Triggered)
    {
        return cell("target", "computed_count_reads_resolution");
    }
    if let Some(division) = &p.division {
        validate_division(p, division)?;
    }
    validate_target_bindings(p, Some(context), modal, event)?;
    let env = kir::Env {
        linked_costs,
        in_combat,
        linked_type,
        aura,
        granted: false,
        context,
        source_zone,
        targets: &p.targets,
        event,
        announced_x,
        divided: p.division.is_some(),
        single_cost_object,
        exiles_graveyard_source,
        chosen_counter_removal,
    };
    // CR 608.2c, n: the resolving spell's own shuffle or exile completes
    // the invocation when its source leaves the stack.
    if p.instructions
        .iter()
        .enumerate()
        .any(|(index, instruction)| {
            context == Context::Spell
                && instruction
                    .verb()
                    .and_then(kir::Verb::spell_departure)
                    .is_some()
                && (index + 1 != p.instructions.len()
                    || p.resolution != SpellResolution::Instructions)
        })
    {
        return cell("program", "resolving_spell_departure_must_be_final");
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
        // CR 400.7, 603.7c: only a plain battlefield move may have
        // intervening continuous effects. Other captures stay adjacent.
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
                        to: kir::Destination::Exile { .. },
                    }),
                    ..
                }]
            );
            let returns = matches!(body.instructions.as_slice(),
                [Instruction::Kernel { node, .. }] if node.returns_captured_members());
            let admitted = p.instructions.get(producer..*offset).is_some_and(|range| {
                if !returns && Instruction::captures_battlefield_move(range, *source_block) {
                    return true;
                }
                let [instruction] = range else {
                    return false;
                };
                instruction.source_block() == *source_block
                    && (if returns {
                        instruction.battlefield_exile_set(&p.targets)
                    } else {
                        (instruction.is_entry_effect_move()
                            && context == Context::Activated
                            && exiles)
                            || instruction.controller_creation().is_some()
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
        // CR 603.7a: several delayed triggers, each from its own printed
        // block, end the program; none captures a move or an event object.
        let first = p.instructions.len() - followups.len();
        let admitted =
            followups
                .iter()
                .enumerate()
                .all(|(index, (offset, node, body, source_block))| {
                    *offset == first + index
                        && matches!(
                            node,
                            kir::Node::Delayed {
                                capture_from: None,
                                capture_event_object: None,
                                ..
                            }
                        )
                        && body
                            .instructions
                            .iter()
                            .all(|i| i.source_block() == *source_block)
                });
        if !admitted {
            return cell("program", "multiple_resolution_triggers");
        }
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
        Amount::Count { .. }
        | Amount::Greatest { .. }
        | Amount::Least { .. }
        | Amount::Devotion { .. }
        | Amount::SpellTargets { .. } => return false,
        // These amounts have no evaluator in a standalone group leaf.
        Amount::CountPlayers { .. }
        | Amount::History { .. }
        | Amount::Total { .. }
        | Amount::Distinct { .. }
        | Amount::UpkeepsInControl { .. }
        | Amount::Votes { .. }
        | Amount::SignedStatOf { .. } => return false,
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
        Amount::CostPayments { .. } | Amount::Fixed { .. } => {}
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
            affects:
                CombatProhibitionScope::Target {
                    target: SetExpr::One { object: target },
                },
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
                [change] if change.grants_keywords() => true,
                _ => false,
            };
            if !independent {
                return None;
            }
            object
        }
        Verb::Move {
            what: SetExpr::One { object },
            to: Destination::OwnerHand | Destination::Exile { .. },
        } => object,
        _ => return None,
    };
    *recipient = Ref::Target { slot: 0 };
    Some(verb)
}

fn reject_unannounced_search_x(p: &SpellProgram) -> Result<(), String> {
    for Instruction::Kernel { node, .. } in &p.instructions {
        if node.any_verb(&mut |verb| match verb {
            kir::Verb::Search { search, .. } => search
                .filter
                .computed_bounds()
                .any(kir::bound_reads_announced_x),
            _ => false,
        }) {
            return cell("search", "comparison_requires_announced_x");
        }
    }
    Ok(())
}

pub(in crate::kir) fn validate_resolution_targets(p: &SpellProgram) -> Result<(), String> {
    if matches!(
        p.variable_target_count(),
        Some(
            kir::VariableTargetCount::X
                | kir::VariableTargetCount::PerPlayer { .. }
                | kir::VariableTargetCount::Computed { .. }
        )
    ) || p.targets.iter().any(|t| {
        t.chooser != Chooser::Controller
            || t.stage != EvaluationStage::Announcement
            || t.has_announced_x_bound()
    }) {
        return cell("target", "resolution_trigger_announcement");
    }
    reject_unannounced_search_x(p)?;
    validate_target_bindings(p, None, false, None)
}

/// One verb consumes the occurrence as a set. Later steps can read its
/// result. A resolution payment can guard the batch when it reads no targets.
fn batch_group_node(node: &kir::Node, count: usize) -> bool {
    match node {
        kir::Node::Do(verb) => verb.batches_targets(count),
        // CR 608.2b: the condition cannot read an absent target. Its
        // body must consume the same whole occurrence as an unguarded batch.
        kir::Node::If {
            condition,
            then,
            otherwise: None,
        } if kir::target_free_condition(condition) => batch_group_node(then, count),
        kir::Node::Optional {
            chooser,
            up_to: false,
            node,
        } if chooser.is_you() => {
            matches!(node.as_ref(), kir::Node::Do(verb @ kir::Verb::Destroy { .. }) if verb.batches_targets(count))
        }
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
    event: Option<&TriggerCondition>,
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
        let first = targeted.next();
        let followup = targeted.next();
        if p.targets.len() != 1
            || !first.is_some_and(|node| p.whole_target_set(node))
            || followup.is_some_and(|node| {
                !(matches!(p.variable_target_count(), Some(kir::VariableTargetCount::X))
                    && matches!(node, kir::Node::If { .. })
                    && batch_group_node(node, 1))
            })
            || targeted.next().is_some()
        {
            return cell("target", "variable_count_requires_one_batch_occurrence");
        }
        // CR 601.2c: one optional pick per player of an admitted set, each
        // limited to the objects its player controls.
        if let Some(players) = p.per_player_targets() {
            let pick = kir::Atom::ControlledBy {
                player: kir::PlayerExpr::Is {
                    who: kir::Ref::PickPlayer,
                },
            };
            let spec = &p.targets[0];
            if !(matches!(players, kir::PlayerExpr::EachPlayer)
                || matches!(players, kir::PlayerExpr::OpponentsOf { player } if player.is_you()))
            {
                return cell("target", "per_player_set");
            }
            if !spec.announcement.optional
                || !spec
                    .filter
                    .as_ref()
                    .and_then(|filter| filter.predicate.as_ref())
                    .is_some_and(|predicate| predicate.0.contains(&pick))
            {
                return cell("target", "per_player_pick_unbound");
            }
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
        // put a stun counter on each of them", "get +2/+2 and gain flying",
        // "deal 1 damage to each; they can't block").
        // Every one before the last keeps each member the same object, so
        // each acts on the legal members still there.
        let keeps = |node: &kir::Node| {
            matches!(
                node,
                kir::Node::Do(
                    kir::Verb::Tap { .. }
                        | kir::Verb::Untap { .. }
                        | kir::Verb::PutCounters { .. }
                        | kir::Verb::Damage { .. }
                        | kir::Verb::Continuous { .. }
                        | kir::Verb::RestrictCombat { .. }
                )
            )
        };
        // CR 120.3: damage dealt to several any-target members is one
        // event over the legal members.
        let any_target = p.targets[0].domain == TargetDomain::AnyDamageTarget;
        let whole = |node: &kir::Node| {
            (battlefield || graveyard) && (2..=7).contains(&count) && batch_group_node(node, count)
                || placement(node)
                || any_target
                    && (2..=7).contains(&count)
                    && matches!(node, kir::Node::Do(verb @ kir::Verb::Damage { .. })
                        if verb.batches_targets(count))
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
                to: kir::Destination::OwnerHand | kir::Destination::Exile { .. },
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
        // CR 601.2c: omitting one object must still identify every
        // following occurrence in the dense announcement.
        let optional = p
            .omitted_target(p.minimum_target_count())?
            .ok_or("missing optional target")?;
        if !p.targets[optional + 1..]
            .iter()
            .all(|t| t.domain.is_player())
            || p.targets[optional].route() != Some(Route::Object)
        {
            return cell("target", "up_to_requires_independent_object_slot");
        }
        // CR 608.2b: resolution skips an entire instruction, except
        // batches and counter parts that handle absent members themselves.
        let slot = optional as u32;
        for Instruction::Kernel { node, .. } in &p.instructions {
            if kir::target_slots(node).contains(&slot)
                && !p.whole_target_set(node)
                && !node.places_without_target(slot)
                && !kir::requires_target(node, slot)
            {
                return cell("target", "up_to_would_skip_independent_work");
            }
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
    if !p.independent_routes(modal && context == Some(Context::Spell))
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
                || target_count.is_some_and(|count| count != 1)
                || classes.windows(2).any(|pair| pair[0] >= pair[1])
                || predicate.as_ref().is_some_and(|pred| {
                    // CR 109.5: an ability is read only for who controls it.
                    (!classes.contains(&Spell)
                        && pred.0.iter().any(|atom| {
                            !matches!(atom, kir::Atom::ControlledBy { player } if player.is_you())
                        }))
                        || pred.0.is_empty()
                        || pred.0.iter().any(|atom| match atom {
                            kir::Atom::ControlledBy { player } => !player.is_you(),
                            atom => {
                                !kir::cast_spell_filter_admitted(&kir::Pred(vec![atom.clone()]))
                            }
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
                    f.power.is_some()
                        || kir::audit_target_predicate(
                            predicate,
                            matches!(
                                t.domain,
                                TargetDomain::GraveyardCard { .. }
                                    | TargetDomain::OwnGraveyardCard
                                    | TargetDomain::OwnGraveyardCreatureCard
                            ),
                            event,
                            p.per_player_targets().is_some(),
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

// CR 301.5c, 303.4: a source attaching itself needs an attachment
// type. Only Equipment can have a choice among multiplied hosts.
fn attachment_source(d: &Definition, program: &SpellProgram) -> Result<(), String> {
    let c = &d.characteristics;
    if c.subtypes != ["Equipment"]
        && program
            .instructions
            .iter()
            .any(|Instruction::Kernel { node, .. }| {
                node.any_verb(&mut |verb| {
                    matches!(verb,
            kir::Verb::Attach { what: kir::Ref::Source, to }
                if !c.has_supported_aura_subtypes() || matches!(to, kir::Ref::BoundVar { .. }))
                })
            })
    {
        return cell("attachment", "source");
    }
    Ok(())
}

fn activated(d: &Definition, a: &ActivatedAbility) -> Result<(), String> {
    // CR 702.6a: only the Equip keyword imposes sorcery timing and
    // the controlled creature target on this use of Attach.
    if a.keyword == Some(ActivationKeyword::Equip)
        && !(a.functioning_zone == FunctioningZone::Battlefield
            && a.modal.is_none()
            && d.characteristics.subtypes == ["Equipment"]
            && a.cost.mana_only().is_some()
            && a.program.timing == SpellTiming::MainPhase
            && matches!(a.program.targets.as_slice(), [t]
                if !t.announcement.optional && t.domain == TargetDomain::ControlledBattlefieldPermanent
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
    if !a.cost.validate_terms(a.functioning_zone, false)
        || a.cost
            .has_source_object_cost(ChosenCostAction::EXILE_FROM_BATTLEFIELD)
            && (a.announces_x()
                || !a.hybrid_mana.is_empty()
                || !a.cost_changes.is_empty()
                || a.modal.is_some()
                || a.restriction.is_some()
                || a.keyword.is_some())
    {
        return cell(
            "cost",
            a.cost
                .competing_counter_cost()
                .unwrap_or("activation_terms"),
        );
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
    if a.cost.loyalty().is_none() && a.programs().any(kir::immediate_mana_program) {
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
    // mana window; a modal ability or another zone has no announcement. An
    // X of chosen objects is announced the same way (CR 601.2b).
    if (a.announces_x() || !a.hybrid_mana.is_empty())
        && (a.functioning_zone != FunctioningZone::Battlefield || a.modal.is_some())
    {
        return cell("activated", "announced_mana");
    }
    if (a.x_mana > 0 || !a.hybrid_mana.is_empty())
        && (a.cost.energy().is_some()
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
    if crew != (a.keyword == Some(crate::ActivationKeyword::Crew))
        || a.keyword == Some(crate::ActivationKeyword::Saddle)
        || crew != statless_animation
        || crew
            && (d.characteristics.subtypes != ["Vehicle"]
                || a.modal.is_some()
                || a.restriction.is_some()
                || a.cost.0.len() != 1
                || a.program.timing != SpellTiming::Instant
                || !a.program.targets.is_empty()
                || !matches!(a.program.instructions.as_slice(), [Instruction::Kernel {
            node: kir::Node::Do(kir::Verb::Continuous { changes, until: kir::Until::EndOfTurn, .. }), ..
        }] if !changes.iter().any(|c| c.grants_keywords() || matches!(c, kir::Change::Colors { .. }))))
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
        .has_source_object_cost(ChosenCostAction::EXILE_FROM_GRAVEYARD)
    {
        if a.restriction.is_some() || a.cost.0.len() != 2 || a.cost.mana().is_none() {
            return cell("activated", "off_battlefield_cost");
        }
        return validate_program(
            &[],
            &a.program,
            Context::Activated,
            a.functioning_zone,
            None,
            false,
            false,
            false,
            d.characteristics.kind == CardKind::Creature,
            false,
            false,
            false,
            false,
        );
    }
    // CR 113.6m, 110.4, 400.4a: a graveyard ability paying one fixed mana
    // cost, or a hand ability moving its own card, moves that card; only a
    // permanent card enters the battlefield (CR 702.84a's unearth among them).
    if (a.functioning_zone == FunctioningZone::Graveyard
        || a.functioning_zone == FunctioningZone::Hand && a.moves_own_zone_card())
        && let Some(cost) = a.cost.mana_only()
    {
        let to_battlefield =
            a.program
                .instructions
                .iter()
                .any(|Instruction::Kernel { node, .. }| {
                    node.any_verb(&mut |verb| {
                        matches!(
                            verb,
                            kir::Verb::Move {
                                to: kir::Destination::Battlefield { .. },
                                ..
                            }
                        )
                    })
                });
        if !a.moves_own_zone_card()
            || (to_battlefield
                && !matches!(
                    d.characteristics.kind,
                    CardKind::Land
                        | CardKind::Creature
                        | CardKind::Artifact
                        | CardKind::Enchantment
                        | CardKind::Planeswalker
                ))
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
    if a.program
        .instructions
        .iter()
        .any(Instruction::is_entry_effect_move)
    {
        return cell("activated", "entry_effect_move_requires_graveyard_source");
    }
    if a.functioning_zone == FunctioningZone::Hand && hand_discard_activation(a) {
        return program(
            &a.program,
            Context::Activated,
            a.functioning_zone,
            None,
            false,
        );
    }
    // CR 113.6, 602.2a: any other hand ability (CR 702.49a's ninjutsu among
    // them) is checked as a permanent's is, from its hand source.
    if a.functioning_zone != FunctioningZone::Hand
        && (a.functioning_zone != FunctioningZone::Battlefield
            || !matches!(
                d.characteristics.kind,
                CardKind::Creature
                    | CardKind::Artifact
                    | CardKind::Enchantment
                    | CardKind::Land
                    | CardKind::Planeswalker
            ))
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
    for p in a.programs() {
        if a.modal.as_ref().and_then(|m| m.selections.get(&0)) != Some(p) {
            attachment_source(d, p)?;
            validate_program(
                d.spell
                    .as_ref()
                    .map_or(&[], |spell| &spell.optional_additional_costs),
                p,
                Context::Activated,
                a.functioning_zone,
                None,
                a.announces_x(),
                false,
                super::activation_cost_object(a),
                false,
                a.cost.chosen_counter_removal().is_some(),
                a.only_in_combat(),
                false,
                false,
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

/// CR 603.11, 607.2a: where the trigger linked to static `ability` looks
/// for its event: madness's discard replacement leaves the card in exile
/// (CR 702.35a); a miracle card is revealed in hand (CR 702.94a).
fn linked_static_zone(d: &Definition, ability: u32) -> Option<FunctioningZone> {
    let a = d.static_abilities.get(usize::try_from(ability).ok()?)?;
    match &a.effect {
        kir::StaticEffect::Rule {
            rule: kir::StaticRule::RevealAsDrawn,
            condition: None,
        } if a.functioning_zone == FunctioningZone::Hand => Some(FunctioningZone::Hand),
        kir::StaticEffect::Rule {
            rule:
                kir::StaticRule::Replacement {
                    effect:
                        kir::ReplacementRule::Move {
                            affects: kir::Scope::Source,
                            instead: kir::Destination::Exile { .. },
                            cause: Some(kir::MoveCause::Discard),
                            ..
                        },
                },
            condition: None,
        } if a.functioning_zone == FunctioningZone::Hand => Some(FunctioningZone::Exile),
        _ => None,
    }
}

/// CR 603.2h: "Do this only once each turn" names the indicated action, so
/// the ability's controller must decide one action: exactly one optional
/// node of the program, chosen by its controller, at the top of the
/// program (its body may be a sequence). Two optional actions, a group
/// chooser, a nested optional action, a payment or a modal program leave
/// the indicated action ambiguous.
fn action_allowance(a: &TriggeredAbility) -> Result<(), &'static str> {
    if a.modal.is_some() {
        return Err("modal");
    }
    let nodes = || {
        a.program.instructions.iter().map(|instruction| {
            let Instruction::Kernel { node, .. } = instruction;
            node
        })
    };
    let mut optional = 0;
    let mut payment = false;
    for node in nodes() {
        node.each_node(&mut |node| match node {
            kir::Node::Optional { .. } => optional += 1,
            kir::Node::IfPays { .. } | kir::Node::UnlessPays { .. } => payment = true,
            _ => {}
        });
    }
    if payment {
        return Err("payment");
    }
    if optional != 1 {
        return Err("optional_count");
    }
    match nodes().find_map(|node| match node {
        kir::Node::Optional { chooser, .. } => Some(chooser),
        _ => None,
    }) {
        None => Err("nested"),
        Some(chooser) if chooser.is_group() => Err("group_chooser"),
        Some(chooser) if !chooser.is_you() => Err("chooser"),
        Some(_) => Ok(()),
    }
}

fn triggered(d: &Definition, a: &TriggeredAbility) -> Result<(), String> {
    let kind = d.characteristics.kind;
    let pattern = a.condition.pattern();
    let key = a.condition.reporting_key();
    kir::check_event(
        pattern,
        d.characteristics.is_attachment(),
        kir::statics::entry_choice(d, false),
    )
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
    if a.condition.action_once_each_turn() {
        action_allowance(a).map_err(|what| format!("cell:trigger:action_once_each_turn:{what}"))?;
    }
    if let Some(condition) = a.condition.intervening_if() {
        if kir::check_cond(kir::CondSite::Trigger { pattern }, condition).is_err() {
            return cell("trigger", format!("{key}:intervening_if"));
        }
        // CR 607.2i, 702.33e, 702.74a: a self-entry condition reads
        // a cost declared by its own face. A cast trigger can read a
        // different spell's declaration.
        // CR 107.3m: only a face that announces X reads it on entry.
        if condition.any_cond(&mut |c| {
            matches!(c, kir::Cond::Compare { left, right, .. }
                if left.is_announced_x() || right.is_announced_x())
        }) && !d.entry_trigger_reads_x(a)
        {
            return cell("trigger", "undeclared_x_condition");
        }
        if *pattern == kir::EventPattern::self_enters() {
            let mut paid = Vec::new();
            paid_cost_reads(condition, &mut paid);
            if paid.iter().any(|id| !d.declares_paid_cost(id)) {
                return cell("trigger", "undeclared_cost_condition");
            }
        }
    }
    // CR 113.6m: the event names the zone, unless the effect moves the
    // card out of its graveyard.
    // CR 702.62a: an exile ability observes a game event from exile.
    let linked = match pattern {
        kir::EventPattern::LinkedStaticApplied { ability } => {
            match linked_static_zone(d, *ability) {
                Some(zone) => Some(zone),
                None => return cell("trigger", format!("{key}:linked_static")),
            }
        }
        _ => None,
    };
    let zone = if let Some(zone) = linked {
        zone
    } else if a.moves_own_graveyard_card() {
        FunctioningZone::Graveyard
    } else if a.functioning_zone == FunctioningZone::Exile
        && pattern.functioning_zone() == Some(FunctioningZone::Battlefield)
        && !pattern.looks_back()
    {
        FunctioningZone::Exile
    } else {
        pattern.functioning_zone().expect("checked event zone")
    };
    let source_kind = match zone {
        // CR 702.85a, 305.9: any spell, never a land.
        FunctioningZone::Stack => kind != CardKind::Land,
        // CR 113.6k/m, 702.29c: self-discard and own-graveyard moves
        // also function on instant and sorcery cards.
        FunctioningZone::Graveyard => kind != CardKind::Planeswalker,
        FunctioningZone::Battlefield => !matches!(
            kind,
            CardKind::Instant | CardKind::Sorcery | CardKind::Planeswalker
        ),
        // CR 702.62a: a card in exile, of any kind.
        FunctioningZone::Exile => true,
        // CR 114.4: only an emblem's ability functions in the command zone.
        // CR 607.2a: a hand ability triggers only on its linked static.
        FunctioningZone::Hand => linked.is_some(),
        FunctioningZone::Any | FunctioningZone::Command => false,
    };
    if a.functioning_zone != zone || !source_kind {
        return cell("trigger", format!("{key}:source"));
    }
    triggered_mana_body(a)?;
    if let Some(modal) = &a.modal {
        modal_shape(&a.program, modal, true)?;
    }
    for p in a.programs() {
        // CR 702.138b: a step "if"/"unless" reads a cost this card declares.
        let mut paid = vec![];
        for Instruction::Kernel { node, .. } in &p.instructions {
            cost_conditions(node, &BTreeSet::new(), &mut paid).ok();
        }
        if paid.iter().any(|id| !d.declares_paid_cost(id)) {
            return cell("program", "undeclared_cost_condition");
        }
        if a.modal.as_ref().and_then(|m| m.selections.get(&0)) != Some(p) {
            attachment_source(d, p)?;
            validate_program(
                d.spell
                    .as_ref()
                    .map_or(&[], |spell| &spell.optional_additional_costs),
                p,
                Context::Triggered,
                a.functioning_zone,
                Some(&a.condition),
                d.trigger_reads_x(a),
                false,
                false,
                false,
                false,
                a.condition.only_in_combat(),
                kir::statics::entry_choice(d, false),
                d.characteristics.subtypes.iter().any(|s| s == "Aura"),
            )?;
        }
    }
    Ok(())
}

/// The keyword row (CR 702): evergreen keywords with no parameters.
fn keyword(d: &Definition, k: KeywordAbility) -> bool {
    use KeywordAbility as K;
    // CR 702.80c, 702.90e: either keyword works in any zone, including on
    // an instant or another noncreature object that can deal damage.
    if matches!(k, K::Wither | K::Infect) {
        return true;
    }
    // CR 702.62a-b: suspend marks the card its time-counter exile action
    // made suspended; every card type with a spell has one.
    if k == K::Suspend {
        return d.hand_exile.as_ref().is_some_and(|a| {
            matches!(
                a.exiled,
                crate::HandExiled::WithCounters {
                    counter: crate::kir::CounterKind::Time,
                    ..
                }
            )
        });
    }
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
        CardKind::Instant | CardKind::Sorcery | CardKind::Planeswalker | CardKind::Kindred => false,
    }
}

/// CR 702.25a: the flanking marker and the flanking trigger come together.
fn flanking(d: &Definition) -> Result<(), String> {
    if d.keywords.contains(&KeywordAbility::Flanking)
        != d.triggered.iter().any(TriggeredAbility::is_flanking)
    {
        return cell("keyword", "flanking");
    }
    Ok(())
}

/// Complete admission of a composed definition. Nothing here defers to a
/// whole-card family, so a rejected row can never be reached another way.
pub(crate) fn validate<T>(
    d: &Definition,
    archive: Option<&AcceptedArchive>,
    inspect_source: impl FnOnce(&serde_json::Value) -> T,
) -> Result<T, String> {
    flanking(d)?;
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
    admit(d, Some(&source))?;
    Ok(inspect_source(&source))
}

/// The same admission for a bulk catalog definition, whose source text the
/// producer moved to the pinned `provenance.json` sidecar after checking it.
/// Every check but agreement with that printed source runs here; a sidecar
/// reader attaches the text and runs [`validate`].
pub(crate) fn validate_detached(d: &Definition) -> Result<(), String> {
    flanking(d)?;
    let p = &d.provenance;
    let detached = |p: &SourceProvenance| p.source_json.is_empty() && p.abilities_json.is_empty();
    if !detached(p)
        || d.back_face
            .as_ref()
            .is_some_and(|back| !detached(&back.provenance))
        || !accepted_provenance(&p.archive_manifest_sha256, &p.parser_sha256)
        || !bulk_catalog::is_sha256(&p.source_sha256)
        || !bulk_catalog::is_sha256(&p.ast_sha256)
    {
        return Err("invalid detached source provenance".into());
    }
    admit(d, None)
}

/// Every admission check after the source/AST pins, against the printed
/// `source` when it is attached.
fn admit(d: &Definition, source: Option<&serde_json::Value>) -> Result<(), String> {
    admit_shape(d, source)?;
    // The checker is the one authority on a definition's KIR: what
    // [`kir::definition_tiers`] refuses is never admitted, so compile
    // admission, catalog loading and the tier scan agree.
    kir::definition_tiers(d).map(|_| ()).map_err(String::from)
}

fn admit_shape(d: &Definition, source: Option<&serde_json::Value>) -> Result<(), String> {
    // Scryfall's layout names the printed relationship of the two parts
    // (https://scryfall.com/docs/api/layouts); every other layout rejects.
    let layout = match source.map(|source| source["layout"].as_str()) {
        None => d.layout,
        Some(Some("modal_dfc")) => FaceLayout::ModalDoubleFaced,
        Some(Some("transform")) => FaceLayout::Transforming,
        Some(Some("adventure")) => FaceLayout::Adventurer,
        Some(Some("split")) => FaceLayout::Split,
        Some(_) => FaceLayout::Single,
    };
    if d.layout != layout || d.back_face.is_some() == layout.is_single() {
        return Err("definition layout disagrees with its printed source".into());
    }
    let Some(back) = &d.back_face else {
        if d.aftermath || d.characteristics.front_face_mana_value.is_some() || adventure_subtype(d)
        {
            return Err("single-face definition has two-part characteristics".into());
        }
        return validate_face(d, source);
    };
    let printed = source
        .map(|source| {
            source["card_faces"]
                .as_array()
                .filter(|faces| faces.len() == 2)
                .ok_or("two-part definition requires two printed faces")
        })
        .transpose()?;
    let printed_identity = source
        .map(|source| {
            serde_json::to_value(&d.characteristics.color_identity)
                .map(|identity| source["color_identity"] != identity)
        })
        .transpose()
        .map_err(|e| e.to_string())?;
    // CR 702.127a: at most one half of a split spell has aftermath.
    if (d.aftermath && back.aftermath)
        || (layout != FaceLayout::Split && (d.aftermath || back.aftermath))
    {
        return Err("aftermath requires a single marked split half".into());
    }
    if !back.layout.is_single()
        || back.back_face.is_some()
        || back.oracle_id != d.oracle_id
        || back.characteristics.color_identity != d.characteristics.color_identity
        || printed_identity == Some(true)
        || [d, back].into_iter().enumerate().any(|(i, face)| {
            printed.is_some_and(|printed| printed[i]["name"] != face.name)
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
        // CR 712.2, 712.6d, 701.27e, 202.3b: both faces of an admitted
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
                && !back.announces_x()
                && !d.announces_x()
                && c.front_face_mana_value.as_ref()
                    == Some(
                        &Characteristics {
                            mana_cost_x: 0,
                            front_face_mana_value: None,
                            ..d.characteristics.clone()
                        }
                        .printed_mana_value(),
                    )
                && !adventure_subtype(back)
        }
        // CR 716.2-716.3: the inset Adventure is an instant or sorcery spell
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
        // Permanent splits and fused casts each need distinct rules.
        FaceLayout::Split => {
            let unsupported_keyword = source
                .and_then(|source| source["keywords"].as_array())
                .is_some_and(|ks| ks.iter().any(|k| k == "Fuse"));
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
    back_provenance
        .abilities_json
        .clone_from(&d.provenance.abilities_json);
    if back_provenance != d.provenance {
        return Err("two-part source provenance differs by face".into());
    }
    validate_face(d, printed.map(|printed| &printed[0]))?;
    validate_face(back, printed.map(|printed| &printed[1]))
}

/// CR 716.2: the Adventure subtype marks an adventurer's inset spell.
fn adventure_subtype(d: &Definition) -> bool {
    d.characteristics.subtypes.iter().any(|s| s == "Adventure")
}

fn validate_face(d: &Definition, source: Option<&serde_json::Value>) -> Result<(), String> {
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
        && (source
            .is_some_and(|source| source["oracle_text"].as_str() != Some(labels.text.as_str()))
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
                .any(|instruction| instruction.source_block() as usize >= labels.blocks.len())
            || !labels.clauses.is_sorted_by(|a, b| a.at < b.at)
            || labels
                .clauses
                .iter()
                .any(|clause| clause.text.is_empty() || !clause_in_range(d, labels, clause.at)))
    {
        return Err("invalid source label provenance".into());
    }
    surfaces(d)
}

/// Whether a clause key names a block, or a grant change, of `d`.
fn clause_in_range(d: &Definition, labels: &crate::SourceLabels, at: crate::ClauseAt) -> bool {
    let grant = |changes: &[kir::Change], change: u32| {
        matches!(
            changes.get(change as usize),
            Some(kir::Change::GrantAbility { .. })
        )
    };
    match at {
        crate::ClauseAt::Followup { block } => (block as usize) < labels.blocks.len(),
        crate::ClauseAt::Static {
            static_ability,
            change,
        } => matches!(
            d.static_abilities.get(static_ability as usize).map(|s| &s.effect),
            Some(StaticEffect::Continuous { changes, .. }) if grant(changes, change)
        ),
        crate::ClauseAt::Step { step, change } => matches!(
            d.grant_steps().get(step as usize),
            Some((_, Verb::Continuous { changes, .. })) if grant(changes, change)
        ),
    }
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

/// CR 607.2a: a condition that asks about the cards linked to its source.
fn reads_linked(condition: &kir::Cond) -> bool {
    match condition {
        kir::Cond::Exists {
            set: kir::SetExpr::LinkedExile {},
        }
        | kir::Cond::Compare {
            left:
                kir::Amount::Count {
                    set: kir::SetExpr::LinkedExile {},
                },
            ..
        } => true,
        kir::Cond::Not { condition } => reads_linked(condition),
        kir::Cond::All { conditions } => conditions.iter().any(reads_linked),
        _ => false,
    }
}

/// The surface rows alone: card shell, keywords, statics, mana abilities,
/// activated and triggered abilities and the spell program. The public tier
/// queries run these, so a definition whose surface no runtime executes
/// earns no tier, regardless of its capability and execution reviews.
pub(crate) fn surfaces(d: &Definition) -> Result<(), String> {
    let c = &d.characteristics;
    // Static grants share a source key. Only independent, unlimited
    // permissions from the library top can share it without a use ledger.
    let mut permissions = d
        .static_abilities
        .iter()
        .filter_map(|ability| match &ability.effect {
            kir::StaticEffect::Rule {
                rule:
                    kir::StaticRule::PlayPermission {
                        zone, use_limit, ..
                    },
                condition,
            } => Some((*zone, use_limit, condition)),
            _ => None,
        });
    if permissions.clone().nth(1).is_some()
        && !permissions.all(|(zone, limit, condition)| {
            zone == kir::PlayZone::OwnLibraryTop && limit.is_none() && condition.is_none()
        })
    {
        return cell("static", "multiple_static_play_permissions");
    }
    // CR 607.2a: one exiling ability links its cards to the source, and at
    // least one other ability reads them; neither occurs alone.
    let mut linked_exiles = 0;
    let mut linked_reads = 0;
    let programs = d
        .triggered
        .iter()
        .flat_map(|ability| ability.programs())
        .chain(d.activated.iter().flat_map(|ability| ability.programs()));
    for program in programs {
        for Instruction::Kernel { node, .. } in &program.instructions {
            kir::visit_verbs(node, &mut |verb| match verb {
                kir::Verb::Move {
                    to: kir::Destination::ExileLinkedToSource { .. },
                    ..
                }
                | kir::Verb::Search {
                    search:
                        kir::SearchSpec {
                            to: kir::Destination::ExileLinkedToSource { .. },
                            ..
                        },
                    ..
                } => linked_exiles += 1,
                kir::Verb::ReturnFromLinkedExile
                | kir::Verb::Move {
                    what: kir::SetExpr::LinkedExile {},
                    ..
                }
                | kir::Verb::CopyCard {
                    what: kir::SetExpr::LinkedExile {},
                    ..
                }
                | kir::Verb::Play {
                    what: kir::SetExpr::LinkedExile {},
                    ..
                } => linked_reads += 1,
                _ => {}
            });
        }
    }
    let conditions = d
        .mana_abilities
        .iter()
        .flat_map(|ability| {
            let replacement = match &ability.production {
                crate::ManaProduction::Instead {
                    condition: crate::ManaReplacementCondition::Controlled { condition },
                    ..
                } => Some(condition),
                _ => None,
            };
            replacement.into_iter().chain(&ability.condition)
        })
        .chain(
            d.activated
                .iter()
                .filter_map(|ability| ability.restriction.as_ref()?.condition.as_ref()),
        );
    linked_reads += conditions
        .filter(|condition| reads_linked(condition))
        .count();
    for ability in &d.triggered {
        if let kir::EventPattern::BecomesTapped { object, .. } = ability.condition.pattern()
            && object.0.iter().any(kir::Atom::shares_linked_name)
        {
            linked_reads += 1;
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
    // CR 715.2, 715.3: admit printed single-faced Saga enchantments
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
    if (linked_exiles, linked_reads) != (0, 0) && (linked_exiles != 1 || linked_reads == 0) {
        return cell("trigger", "linked_exile_pair");
    }
    // CR 103.6b, 603.7: a reveal creates exactly its one delayed step
    // trigger, before the first turn, from its owner's hand.
    if let Some(crate::OpeningHandAction::Reveal { program: p }) = &d.opening_hand_action {
        let delayed_step = matches!(
            p.instructions.as_slice(),
            [Instruction::Kernel {
                node: kir::Node::Delayed {
                    event: kir::DelayedEvent {
                        pattern: kir::EventPattern::StepBegins { .. },
                        next_turn_only: false,
                        this_turn: false,
                    },
                    capture_from: None,
                    capture_event_object: None,
                    ..
                },
                ..
            }]
        );
        if !delayed_step || !p.targets.is_empty() {
            return cell("opening_hand", "reveal_program");
        }
        program(p, Context::Triggered, FunctioningZone::Hand, None, false)?;
    }
    // A spell's X and hybrid or
    // Phyrexian symbols are announced while casting (CR 107.3, 107.4e-f,
    // 601.2b/f); a land has no mana cost to announce (CR 305.1).
    // CR 205.4: the basic supertype is admitted only on a land, whose shell
    // below then requires the land's intrinsic mana (CR 305.6).
    // CR 107.4e-f: a two-color hybrid symbol names two distinct colors and a
    // Phyrexian symbol one color and its 2-life alternative.
    if ((!c.hybrid_mana.is_empty() || d.announces_x()) && d.spell.is_none())
        || !c.hybrid_mana.iter().all(hybrid_symbol)
        || (c.kind == CardKind::Planeswalker) != c.loyalty.is_some()
        || c.loyalty.as_ref().is_some_and(Quantity::is_negative)
        || c.snow
        || (c.basic && c.kind != CardKind::Land)
        || c.subtypes.iter().any(|s| {
            // CR 716.2: only an instant or sorcery Adventure; `validate`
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
        || (c.all_creature_types && !c.can_have_creature_types())
        || match c.additional_types.as_slice() {
            [] => false,
            [CardKind::Kindred] => !c.kind.accepts_kindred(),
            // CR 205.2b, 305.9: an artifact land keeps Land as primary.
            extra => {
                !matches!(
                    c.kind,
                    CardKind::Creature | CardKind::Artifact | CardKind::Land
                ) || extra.iter().any(|k| {
                    !matches!(k, CardKind::Artifact | CardKind::Enchantment) || *k == c.kind
                }) || extra.windows(2).any(|w| w[0] >= w[1])
            }
        }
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
        CardKind::Kindred => false,
        // CR 302, 208: a creature card has printed power and toughness.
        CardKind::Creature => {
            c.power.is_some()
                && c.toughness.as_ref().is_some_and(|n| {
                    if *n > Quantity::zero() {
                        return true;
                    }
                    // CR 604.3, 613.4a: a characteristic-defining ability
                    // supplies the toughness; zero is a state-based death.
                    // CR 707.5: so does an entry copy's original, and a
                    // declined copy is a 0/0 that dies (CR 704.5f).
                    if d.static_abilities.iter().any(|a| {
                        matches!(
                            a.effect,
                            kir::StaticEffect::DefinePowerToughness {
                                toughness: Some(_),
                                ..
                            } | kir::StaticEffect::EnterAsCopy { .. }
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
                            } if d.announces_x()
                        ) {
                            return true;
                        }
                        if let kir::StaticEffect::EntersWithCounters {
                            kind: kir::CounterKind::PlusOnePlusOne,
                            affects: kir::Scope::Source,
                            amount,
                            condition: None,
                        } = &ability.effect
                        {
                            let Some(count) = amount.as_fixed() else {
                                return true;
                            };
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
                // CR 305.9: a land may also be exactly an artifact; it is
                // still only played, never cast.
                && matches!(c.additional_types.as_slice(), [] | [CardKind::Artifact])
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
        && chosen_costs().any(|(_, cost)| cost.action == ChosenCostAction::EXILE_FROM_GRAVEYARD)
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
            || d.announces_x()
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
            .chain(d.play_permission_cost().into_iter().flat_map(|c| &c.terms))
            .any(|term| term.chosen_object().is_some());
    if chosen_graveyard_cost
        && d.spell_programs().any(|p| {
            p.printed_cost_object().is_some()
                || p.optional_additional_costs.iter().any(|cost| {
                    cost.terms
                        .iter()
                        .any(|term| term.chosen_counter_placement().is_some())
                })
        })
    {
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
                            d.has_graveyard_discard()
                                && cost.fixed_count() == Some(1)
                                && cost.filter.is_empty()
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
    // CR 702.143a, 118.9, 702.62a: a one-face spell card exiled from hand
    // for fixed mana, foretold to be cast from exile for fixed mana or
    // exiled with time counters, with no X or hybrid choice and no other
    // alternative cost to announce with it.
    if let Some(action) = &d.hand_exile
        && (d.spell.is_none()
            || d.back_face.is_some()
            || d.cost_announces_x()
            || !c.hybrid_mana.is_empty()
            || d.alternative_cost.is_some()
            || matches!(&action.exiled, HandExiled::WithCounters { counter, amount }
                if *counter != kir::CounterKind::Time || *amount == 0)
            || std::iter::once(&action.cost)
                .chain(action.cast_cost())
                .any(|cost| cost.generic.is_negative() || cost.colored.contains(&Color::C)))
    {
        return cell(
            "keyword",
            match action.exiled {
                HandExiled::Foretold { .. } => "foretell",
                HandExiled::WithCounters { .. } => "hand_exile:counters",
            },
        );
    }
    // CR 702.81a: retrace is a graveyard permission of an instant or sorcery
    // without another graveyard route; its cast announces no X.
    if d.retrace
        && (!matches!(c.kind, CardKind::Instant | CardKind::Sorcery)
            || d.flashback.is_some()
            || d.announces_x()
            || d.spell.is_none())
    {
        return cell("keyword", "retrace");
    }
    // CR 702.88a: rebound is a one-face instant or sorcery's stack static
    // whose delayed free cast is the keyword's fixed node.
    if let Some(node) = &d.rebound
        && (!matches!(c.kind, CardKind::Instant | CardKind::Sorcery)
            || d.spell.is_none()
            || d.back_face.is_some()
            || !matches!(node, kir::Node::Delayed { program, .. }
                if program.instructions.first().is_some_and(|i| *node == kir::Node::rebound(i.source_block()))))
    {
        return cell("keyword", "rebound");
    }
    // CR 702.138a: escape is the only graveyard route of a card whose own
    // cost announces no X or hybrid choice; delve would race its exile.
    if let Some(cost) = &d.escape
        && (d.flashback.is_some()
            || d.retrace
            || d.delve
            || d.spell.is_none()
            || d.announces_x()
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
    let valid_alternative_mana =
        |mana: &ManaCost| !mana.generic.is_negative() && !mana.colored.contains(&Color::C);
    let announced = |condition: &kir::Cond| {
        kir::check_cond(kir::CondSite::SpellAnnouncement, condition).is_ok()
    };
    match &d.alternative_cost {
        None if evoke_triggers.is_empty() => {}
        Some(cost)
            if cost.identity == crate::EVOKE_COST
                && !cost.repeatable
                && cost.condition.is_none()
                && cost.permanent_completion.is_none()
                && matches!(
                    c.kind,
                    CardKind::Creature | CardKind::Artifact | CardKind::Enchantment
                )
                && !d.announces_x()
                && c.hybrid_mana.is_empty()
                && cost.mana_only().is_some_and(valid_alternative_mana)
                && matches!(evoke_triggers.as_slice(), [t]
                    if **t == TriggeredAbility::evoke_sacrifice(cost.source_block)) => {}
        // CR 702.109a, 603.7d: dash alone admits a delayed trigger created by
        // a static ability functioning on the stack, via permanent completion.
        // The spell as it resolved supplies the source and controller.
        Some(cost)
            if cost.identity == crate::DASH_COST
                && !cost.repeatable
                && cost.condition.is_none()
                && evoke_triggers.is_empty()
                && c.kind == CardKind::Creature
                && !d.announces_x()
                && c.hybrid_mana.is_empty()
                && cost.mana_only().is_some_and(valid_alternative_mana)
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
                && cost.condition.is_none()
                && cost.permanent_completion.is_none()
                && evoke_triggers.is_empty()
                && matches!(c.kind, CardKind::Instant | CardKind::Sorcery)
                && !d.announces_x()
                && c.hybrid_mana.is_empty()
                && d.modal_spell.is_none()
                && cost
                    .mana_only()
                    .is_some_and(|mana| !mana.generic.is_negative())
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
                && cost.condition.is_none()
                && cost.permanent_completion.is_none()
                && evoke_triggers.is_empty()
                && c.kind == CardKind::Creature
                && cost
                    .mana_only()
                    .is_some_and(|mana| !mana.generic.is_negative())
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
                && !d.announces_x()
                && c.hybrid_mana.is_empty()
                && cost.mana_only().is_some_and(valid_alternative_mana)
                && cost.condition.as_ref().is_some_and(announced) => {}
        // CR 118.9, 601.2b: a spell's own printed alternative cost, offered
        // under its printed condition. "Without paying its mana cost" pays
        // nothing in place of the mana cost; X would then be 0 (CR 107.3b)
        // and a hybrid symbol has nothing to choose, so neither is admitted.
        // Its terms are fixed mana, life (CR 119.4) and at most one chosen
        // sacrifice or discard (CR 601.2h), the cast's only chosen objects.
        Some(cost)
            if cost.identity == crate::PRINTED_ALTERNATIVE_COST
                && !cost.repeatable
                && cost.permanent_completion.is_none()
                && evoke_triggers.is_empty()
                && d.spell.is_some()
                && !d.announces_x()
                && c.hybrid_mana.is_empty()
                && printed_alternative_terms(&cost.terms, d.spell.as_ref())
                && cost.condition.as_ref().is_none_or(announced) => {}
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
                    &[],
                    variant,
                    Context::Spell,
                    FunctioningZone::Stack,
                    None,
                    d.cost_announces_x(),
                    d.modal_spell.is_some(),
                    super::spell_cost_object(variant),
                    false,
                    false,
                    false,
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
    // CR 114.4: an emblem's static is checked as the same static of its
    // creator on the battlefield would be.
    for a in d.emblem_statics() {
        // CR 114.4: command-zone type changes and relative restrictions
        // have no card source. Their complete scopes are checked at grant.
        if matches!(&a.effect,
            kir::StaticEffect::Continuous {changes,..} if changes.iter().any(|c|matches!(c,kir::Change::AddSupertype {..})))
            || matches!(
                &a.effect,
                kir::StaticEffect::Rule {
                    rule: kir::StaticRule::Block { .. },
                    ..
                }
            )
        {
            if !kir::emblem_static_supported(a) {
                return Err("unsupported emblem effect".into());
            }
            continue;
        }
        crate::StaticAbility {
            functioning_zone: FunctioningZone::Battlefield,
            effect: a.effect.clone(),
        }
        .validate_static(d)?;
    }
    ability_surfaces(d)?;
    for a in d.granted_triggered() {
        if a.functioning_zone == FunctioningZone::Exile {
            triggered(d, a)?;
        } else {
            triggered_mana_body(a)?;
        }
    }
    Ok(())
}

/// CR 602.2, 603.1, 605.3: the decision and resolution surfaces of a face's
/// own mana, activated and triggered abilities.
pub(super) fn ability_surfaces(d: &Definition) -> Result<(), String> {
    for a in &d.mana_abilities {
        kir::check_printed_mana(d, a)?;
    }
    u32::try_from(d.activated.len()).map_err(|_| "activated ability index limit")?;
    for a in &d.activated {
        activated(d, a)?;
    }
    u32::try_from(d.triggered.len()).map_err(|_| "trigger ability index limit")?;
    for a in &d.triggered {
        triggered(d, a)?;
    }
    mana_spent_triggers(d)?;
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
        ManaProduction::Choose { amount, .. } => amount.as_fixed() == Some(&Quantity::from(1)),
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
        match &range.condition {
            crate::ModalCountCondition::Board(condition) => {
                kir::check_cond(kir::CondSite::SpellAnnouncement, condition)
                    .map_err(|error| format!("cell:modal:conditional-count-condition:{error}"))?;
            }
            crate::ModalCountCondition::SelectedOptionalCost { optional_cost }
                if modal.min == 1
                    && modal.max == 1
                    && range.min == 2
                    && range.max == 2
                    && count == 2
                    && matches!(base.optional_additional_costs.as_slice(), [declaration]
                        if declaration.identity == *optional_cost
                            && matches!(declaration.terms.as_slice(), [term]
                                if term.chosen_counter_placement().is_some()))
                    && spell_costs(base, Context::Spell) => {}
            crate::ModalCountCondition::SelectedOptionalCost { .. } => {
                return cell("modal", "conditional-count-cost");
            }
        }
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
        || (!base.optional_additional_costs.is_empty()
            && !modal.conditional_count.as_ref().is_some_and(|range| {
                matches!(
                    range.condition,
                    crate::ModalCountCondition::SelectedOptionalCost { .. }
                )
            }))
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
        if variant.instructions.is_empty()
            || variant.timing != base.timing
            || !variant.additional_costs.is_empty()
            || !variant.optional_additional_costs.is_empty()
            || variant
                .instructions
                .iter()
                .any(|i| i.source_block() != modal.source_block)
            || (variant.targets.len() > 1
                && (ability || !variant.independent_routes(true)))
            || (variant.targets.len() > 1
                && variant.target_group().is_none()
                && variant.instructions.iter().any(|instruction| {
                    let Instruction::Kernel { node, .. } = instruction;
                    let slots = kir::target_slots(node);
                    // A fight reads both independent targets and does nothing
                    // if either is illegal (CR 608.2b, 701.14b). "[Act on
                    // a target] unless [a player] pays" does no work but
                    // that action, so it does nothing if the target is
                    // illegal (CR 118.12a, 608.2b).
                    let single = |node: &kir::Node| {
                        matches!(node, kir::Node::Do(_))
                            && matches!(slots.iter().collect::<Vec<_>>()[..], [&slot]
                                if kir::requires_target(node, slot))
                    };
                    !slots.is_empty()
                        && !matches!(node, kir::Node::Do(_) if slots.len() == 1)
                        && !matches!(node, kir::Node::UnlessPays { node, .. } if single(node))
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

    fn j<T: serde::de::DeserializeOwned>(s: &str) -> T {
        serde_json::from_str(s).unwrap()
    }
    fn prog(i: Vec<Instruction>, t: Vec<TargetSpec>) -> SpellProgram {
        let mut p = SpellProgram::instructions(SpellTiming::Instant);
        (p.instructions, p.targets) = (i, t);
        p
    }
    fn inst(v: &str) -> Instruction {
        Instruction::act(j(v), 0)
    }
    fn admit(p: &SpellProgram, x: bool) -> Result<(), String> {
        super::program(p, Context::Spell, FunctioningZone::Stack, None, x)
    }

    #[test]
    fn mana_abilities_composed_definitions_and_target_groups_validate() {
        let cat = Catalog::read(include_str!(
            "../../../../../tests/fixtures/expected-ir.json"
        ));
        let mut base = cat
            .unwrap()
            .definitions
            .into_iter()
            .find(|d| d.name == "Grizzly Bears")
            .unwrap();
        base.source_labels = None;
        let with = |f: &dyn Fn(&mut Definition)| {
            let mut d = base.clone();
            f(&mut d);
            d.capabilities = d.requirements();
            d
        };
        let mana = |s: &str| with(&|d| d.mana_abilities.push(j(s)));
        let fix = mana(
            r#"{"costs":[{"term":"tap_source"}],"production":{"mana":"fixed","symbols":["G"]},"source_block":0}"#,
        );
        let pain = mana(
            r#"{"costs":[{"term":"tap_source"},{"term":"pay_life","amount":"1"}],"production":{"mana":"choose","colors":["G","U"],"amount":{"amount":"fixed","value":"1"}},"riders":[{"do":{"verb":"damage","source":{"ref":"source"},"hits":[{"to":[{"to":"ref","who":{"ref":"controller","role":"ability_controller"}}],"amount":{"amount":"fixed","value":"1"}}]}}],"source_block":0}"#,
        );
        fix.validate().unwrap();
        pain.validate().unwrap();
        assert_eq!(
            kir::mana_ability_tiers(&fix.mana_abilities[0]).unwrap(),
            kir::Tiers::ALL
        );
        assert_eq!(
            kir::mana_ability_tiers(&pain.mana_abilities[0]).unwrap(),
            kir::Tiers::EXECUTES
        );
        assert_eq!(kir::definition_tiers(&pain).unwrap(), kir::Tiers::EXECUTES);
        let bad_r = r#"{"costs":[{"term":"tap_source"}],"production":{"mana":"fixed","symbols":["G"]},"riders":[{"do":{"verb":"gain_life","player":{"player":"opponents_of","of":{"player":"is","who":{"ref":"controller","role":"ability_controller"}}},"amount":{"amount":"fixed","value":"1"}}}],"source_block":0}"#;
        let bad_c = r#"{"costs":[{"term":"tap_source"}],"production":{"mana":"choose","colors":["G"],"amount":{"amount":"fixed","value":"1"}},"source_block":0}"#;
        assert!(
            mana(bad_r)
                .validate()
                .unwrap_err()
                .contains("cell:mana:rider")
        );
        assert!(mana(bad_c).validate().is_err());

        let ab_raw = r#"{"functioning_zone":"battlefield","cost":[{"term":"tap_source"}],"program":{"timing":"instant","resolution":"instructions","functioning_zone":"stack","targets":[],"instructions":[]}}"#;
        let ab = |cost: ActivationCost, program: SpellProgram| {
            let mut a: ActivatedAbility = j(ab_raw);
            (a.cost, a.program) = (cost, program);
            a
        };
        let add_ab = |c: ActivationCost, i: Vec<Instruction>, t: Vec<TargetSpec>| {
            with(&|d| d.activated.push(ab(c.clone(), prog(i.clone(), t.clone()))))
        };
        let tap = || ActivationCost(vec![CostTerm::TapSource]);
        let pay1: ActivationCost = j(r#"[{"term":"mana","cost":{"generic":"1","colored":[]}}]"#);
        let gain_op = r#"{"verb":"gain_life","player":{"player":"is","who":{"ref":"controller","role":"ability_controller"}},"amount":{"amount":"fixed","value":"2"}}"#;
        let valid = add_ab(tap(), vec![inst(gain_op)], vec![]);
        valid.validate().unwrap();
        assert!(valid.capabilities.contains(&Capability::ComposedAbilityV1));
        let draw_x = r#"{"verb":"draw","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"amount":{"amount":"var","of":{"ref":"announced_x"}}}"#;
        assert!(
            add_ab(tap(), vec![inst(draw_x)], vec![])
                .validate()
                .is_err()
        );
        let edits: [fn(&mut Definition); 6] = [
            |d| d.characteristics.subtypes = vec!["Aura".into()],
            |d| d.characteristics.snow = true,
            |d| d.characteristics.basic = true,
            |d| _ = d.capabilities.remove(&Capability::ComposedAbilityV1),
            |d| _ = d.capabilities.insert(Capability::SagaV1),
            |d| d.provenance.abilities_json.push(' '),
        ];
        for edit in edits {
            let mut b = valid.clone();
            edit(&mut b);
            assert!(b.validate().is_err());
        }
        let dmg = inst(
            r#"{"verb":"damage","source":{"ref":"source"},"hits":[{"to":[{"to":"ref","who":{"ref":"target","slot":0}}],"amount":{"amount":"fixed","value":"1"}}]}"#,
        );
        let ctr = inst(r#"{"verb":"counter","what":{"ref":"target","slot":0}}"#);
        let tr_raw = r#"{"functioning_zone":"battlefield","condition":{"event":{"pattern":{"event":"enters","object":[{"atom":"is","object":{"ref":"source"}}]}}},"program":{"timing":"instant","resolution":"instructions","functioning_zone":"stack","targets":[],"instructions":[]}}"#;
        for (dom, op) in [
            (TargetDomain::AnyDamageTarget, dmg.clone()),
            (TargetDomain::stack_spells(), ctr),
        ] {
            let ts = vec![TargetSpec::new(0, "line:0:1", dom)];
            for c in [tap(), pay1.clone()] {
                add_ab(c, vec![op.clone()], ts.clone()).validate().unwrap();
            }
            let mut tr: TriggeredAbility = j(tr_raw);
            tr.program = prog(vec![op], ts);
            with(&|d| d.triggered.push(tr.clone())).validate().unwrap();
        }
        let gain = inst(
            r#"{"verb":"gain_life","player":{"player":"is","who":{"ref":"controller","role":"spell_controller"}},"amount":{"amount":"fixed","value":"2"}}"#,
        );
        let t0 = TargetSpec::new(0, "line:0:1", TargetDomain::AnyDamageTarget);
        let mut p = prog(vec![dmg], vec![t0.clone()]);
        admit(&p, false).unwrap();
        p.targets.clear();
        assert!(admit(&p, false).is_err());
        (p.targets, p.instructions) = (vec![t0], vec![gain]);
        assert!(admit(&p, false).is_err());

        let grp = |d: TargetDomain| {
            vec![
                TargetSpec::new(0, "line:0:1", d.clone()),
                TargetSpec::new(1, "line:0:1/1", d),
            ]
        };
        let cf = PermanentFilter::any().with_types([CardKind::Creature]);
        let cr: Vec<_> = grp(TargetDomain::BattlefieldPermanent)
            .into_iter()
            .map(|t| t.with_filter(cf.clone()))
            .collect();
        let batch = inst(r#"{"verb":"destroy","what":{"set":"targets","slots":[0,1]}}"#);
        let bp = prog(vec![batch.clone()], cr.clone());
        assert!(bp.target_group() == Some(2) && admit(&bp, false).is_ok());
        let seq_ops = |raw: &str| {
            let s = raw
                .replace("$P0", r#"{"do":{"verb":"put_counters","parts":[{"on":{"set":"one","object":{"ref":"target","slot":0}},"counter":{"counter":"plus_one_plus_one"},"amount":{"amount":"fixed","value":"1"}}]}}"#)
                .replace("$P1", r#"{"do":{"verb":"put_counters","parts":[{"on":{"set":"one","object":{"ref":"target","slot":1}},"counter":{"counter":"plus_one_plus_one"},"amount":{"amount":"fixed","value":"1"}}]}}"#);
            s.split(';')
                .map(|x| Instruction::Kernel {
                    node: j(x),
                    source_block: 0,
                })
                .collect::<Vec<_>>()
        };
        const GROUPS: &str = r#"
ok|$P0;$P1
ok|{"do":{"verb":"put_counters","parts":[{"on":{"set":"one","object":{"ref":"target","slot":0}},"counter":{"counter":"plus_one_plus_one"},"amount":{"amount":"sum","terms":[{"amount":"fixed","value":"1"},{"amount":"stat_of","object":{"ref":"target","slot":0},"stat":"power"}]}}]}};{"do":{"verb":"put_counters","parts":[{"on":{"set":"one","object":{"ref":"target","slot":1}},"counter":{"counter":"plus_one_plus_one"},"amount":{"amount":"sum","terms":[{"amount":"fixed","value":"1"},{"amount":"stat_of","object":{"ref":"target","slot":1},"stat":"power"}]}}]}}
err|{"seq":[{"do":{"verb":"destroy","what":{"set":"targets","slots":[0,1]}}},{"do":{"verb":"tap","what":{"set":"targets","slots":[0,1]}}}]}
err|{"do":{"verb":"destroy","what":{"set":"one","object":{"ref":"target","slot":0}}}};{"do":{"verb":"destroy","what":{"set":"one","object":{"ref":"target","slot":1}}}}
err|$P0;$P1;$P0
err|$P0;{"do":{"verb":"destroy","what":{"set":"one","object":{"ref":"target","slot":1}}}}
err|{"do":{"verb":"put_counters","parts":[{"on":{"set":"one","object":{"ref":"target","slot":0}},"counter":{"counter":"plus_one_plus_one"},"amount":{"amount":"sum","terms":[{"amount":"fixed","value":"1"},{"amount":"stat_of","object":{"ref":"target","slot":0},"stat":"power"}]}}]}};{"do":{"verb":"put_counters","parts":[{"on":{"set":"one","object":{"ref":"target","slot":1}},"counter":{"counter":"plus_one_plus_one"},"amount":{"amount":"sum","terms":[{"amount":"fixed","value":"1"},{"amount":"stat_of","object":{"ref":"target","slot":0},"stat":"power"}]}}]}}
err|{"do":{"verb":"put_counters","parts":[{"on":{"set":"one","object":{"ref":"target","slot":0}},"counter":{"counter":"plus_one_plus_one"},"amount":{"amount":"half","of":{"amount":"count","set":{"set":"matching","zone":{"zone":"battlefield"},"filter":[{"atom":"type","kind":"creature"}]}},"round_up":false}}]}};{"do":{"verb":"put_counters","parts":[{"on":{"set":"one","object":{"ref":"target","slot":1}},"counter":{"counter":"plus_one_plus_one"},"amount":{"amount":"half","of":{"amount":"count","set":{"set":"matching","zone":{"zone":"battlefield"},"filter":[{"atom":"type","kind":"creature"}]}},"round_up":false}}]}}
"#;
        for l in GROUPS.lines().filter(|l| !l.is_empty()) {
            let (w, raw) = l.split_once('|').unwrap();
            assert_eq!(
                admit(&prog(seq_ops(raw), cr.clone()), false).is_ok(),
                w == "ok",
                "{l}"
            );
        }
        let gy = seq_ops(
            r#"{"do":{"verb":"move","what":{"set":"one","object":{"ref":"target","slot":0}},"to":{"to":"battlefield","controller":{"player":"is","who":{"ref":"controller","role":"spell_controller"}}}}};{"do":{"verb":"move","what":{"set":"one","object":{"ref":"target","slot":1}},"to":{"to":"battlefield","controller":{"player":"is","who":{"ref":"controller","role":"spell_controller"}}}}}"#,
        );
        let gy_t = grp(TargetDomain::OwnGraveyardCreatureCard);
        assert!(admit(&prog(gy, gy_t), false).is_err());
        let mut split = cr.clone();
        split[1].selection_id = "line:0:9/1".into();
        assert!(admit(&prog(vec![batch], split), false).is_err());
        let d0 =
            inst(r#"{"verb":"destroy","what":{"set":"one","object":{"ref":"target","slot":0}}}"#);
        let mut var = prog(vec![d0], vec![cr[0].clone()]);
        var.variable_target_count = Some(kir::VariableTargetCount::X);
        let e1 = admit(&var, false).unwrap_err();
        let e2 = admit(&var, true).unwrap_err();
        assert!(e1.contains("variable_group_requires_announced_x"));
        assert!(e2.contains("variable_count_requires_one_batch_occurrence"));
        var.instructions = vec![inst(
            r#"{"verb":"destroy","what":{"set":"targets","slots":[0]}}"#,
        )];
        admit(&var, true).unwrap();
        let mut unbound = var.clone();
        unbound.targets[0].filter.as_mut().unwrap().predicate =
            Some(kir::Pred(vec![kir::Atom::ControlledBy {
                player: kir::PlayerExpr::Is {
                    who: kir::Ref::PickPlayer,
                },
            }]));
        assert!(admit(&unbound, true).is_err());
        var.targets.push(cr[1].clone());
        assert!(admit(&var, true).is_err());
    }
}
