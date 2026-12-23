//! Target slot names, targeting/retargeting/attachment/division prompts, and original targets.

use super::{PROMPT_LIMIT, Prompt, colour, counted, counter_name, kind_name, nouns, title};
use crate::engine::decision_context::object_candidate_text;
use crate::engine::{
    Candidate, CreaturePowerFilter, Decision, DecisionContext, Frame, Instruction, ObjectId,
    OriginalTarget, PermanentFilter, Quantity, Reason, ResolutionChoice, Rules, RulesTxn, Shape,
    Slot, StackTargetClass, TargetDomain, TargetSpec, Viewer, spell_copy,
};
use mtg_contracts::kir::{Amount, CounterSelection, Node, Ref, Verb};
use std::borrow::Cow;

/// CR 115.1: the target's whole description in at most 36 characters, or
/// the domain's words when it has no further condition; "Target" when a
/// condition has no words or the whole description is longer.
pub(super) fn target_name(spec: &TargetSpec) -> String {
    use TargetDomain::*;
    if let Some(label) = nouns::target_noun(spec)
        .map(|noun| noun.label())
        .filter(|label| label.chars().count() <= 36)
    {
        return label;
    }
    if spec.filter.as_ref().is_some_and(|f| f.predicate.is_some())
        || matches!(
            &spec.domain,
            Stack {
                predicate: Some(_),
                ..
            }
        )
    {
        return "Target".into();
    }
    let mut role = match &spec.domain {
        OpponentPlayer => "Opponent",
        AnyPlayer => "Player",
        PlayerOrPlaneswalker => "Player or planeswalker",
        AnyDamageTarget => "Any target",
        StackOrBattlefield => "Spell or permanent",
        PlayerGraveyardCards { .. } => "Cards in one graveyard",
        OwnGraveyardCard => "Card in your graveyard",
        OwnGraveyardCreatureCard => "Creature card in your graveyard",
        GraveyardCard {
            opponents_only: true,
        } => "Card in an opponent's graveyard",
        GraveyardCard { .. } => "Card in a graveyard",
        Stack { classes, .. } if classes == &[StackTargetClass::Spell] => "Spell",
        Stack { classes, .. } if classes.contains(&StackTargetClass::Spell) => "Spell or ability",
        Stack { .. } => "Ability",
        BattlefieldPermanent | ControlledBattlefieldPermanent => "Permanent",
    }
    .to_owned();
    if let Some(filter) = &spec.filter {
        if !filter.types.is_empty() {
            role = title(
                &filter
                    .types
                    .iter()
                    .map(kind_name)
                    .collect::<Vec<_>>()
                    .join(" or "),
            );
        }
        for excluded in filter
            .non_types
            .iter()
            .map(kind_name)
            .chain(filter.non_colors.iter().map(colour))
        {
            role = format!("Non{} {}", excluded.to_lowercase(), role.to_lowercase());
        }
        if filter.tapped {
            role = format!("Tapped {}", role.to_lowercase());
        }
        if filter.opponent {
            role.push_str(" an opponent controls");
        }
        if let Some(power) = &filter.power {
            role.push_str(&match power {
                CreaturePowerFilter::AtLeast { value } => format!(" with power ≥{value}"),
                CreaturePowerFilter::AtMost { value } => format!(" with power ≤{value}"),
            });
        }
    }
    if spec.domain == ControlledBattlefieldPermanent {
        role.push_str(" you control");
    }
    role
}

/// CR 601.2d, 608.2d: "Divide 4 damage", "Divide 4 +1/+1 counters": the total
/// and the one thing every share in `nodes` is.
fn divided<'a>(nodes: impl IntoIterator<Item = &'a Node>, shape: &Shape<Viewer>) -> Option<String> {
    let Shape::Distribute { total, .. } = shape else {
        return None;
    };
    let shared = |amount: &Amount| {
        matches!(
            amount,
            Amount::Share { .. }
                | Amount::Var {
                    of: Ref::DividedShare { .. }
                }
        )
    };
    let mut kinds = vec![];
    for node in nodes {
        mtg_contracts::kir::visit_verbs(node, &mut |verb| match verb {
            Verb::Damage { hits, .. } if hits.iter().any(|hit| shared(&hit.amount)) => {
                kinds.push(Some("damage".to_owned()));
            }
            Verb::PutCounters { parts } => kinds.extend(
                (parts.iter().filter(|part| shared(&part.amount)))
                    .map(|part| Some(counter_name(&part.counter))),
            ),
            Verb::TransferCounters {
                counter, amount, ..
            } if shared(amount) => kinds.push(match counter {
                CounterSelection::Named(counter) => Some(counter_name(counter)),
                CounterSelection::Chosen { .. } => None,
            }),
            _ => {}
        });
    }
    kinds.dedup();
    let [Some(kind)] = kinds.as_slice() else {
        return None;
    };
    let plural = if *total == Quantity::from(1) { "" } else { "s" };
    Some(match kind.as_str() {
        "damage" => format!("Divide {total} damage"),
        kind => format!("Divide {total} {kind} counter{plural}"),
    })
    .filter(|words| words.chars().count() <= PROMPT_LIMIT)
}

fn describe_divide(
    txn: &RulesTxn,
    d: &Decision<Viewer>,
    node: Option<&Node>,
    name: Option<String>,
) -> Prompt {
    let frame = &txn.state.rules.frame;
    let commit;
    let (heading, prompt) = if matches!(frame, Frame::Kernel { .. }) {
        // CR 608.2d: a resolving division is among candidates, not targets,
        // and "any number" first names its total.
        if matches!(d.shape, Shape::Number { .. }) {
            commit = Some("Set amount");
            ("Choice", "Choose how many to divide".into())
        } else {
            commit = Some("Divide");
            (
                "Choice",
                divided(node, &d.shape).unwrap_or_else(|| "Divide among any number".into()),
            )
        }
    } else {
        commit = Some("Divide");
        let nodes = txn.program().into_iter().flat_map(|program| {
            program.instructions.iter().map(|step| {
                let Instruction::Kernel { node, .. } = step;
                node
            })
        });
        (
            "Targets",
            divided(nodes, &d.shape).unwrap_or_else(|| "Divide among targets".into()),
        )
    };
    Prompt {
        heading,
        prompt,
        name,
        commit: commit.map(Cow::Borrowed),
        empty: None,
        verb: None,
        direction: None,
        place: None,
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn describe(
    txn: &RulesTxn,
    d: &Decision<Viewer>,
    rules: Option<&Decision<Rules>>,
    ctx: &mut DecisionContext,
    node: Option<&Node>,
    slots: &[Slot],
    one: Option<&Slot>,
    (min, n): (u32, u32),
    object: Option<ObjectId>,
    name: Option<String>,
) -> Prompt {
    use Reason::*;
    if matches!(d.reason, Divide) {
        return describe_divide(txn, d, node, name);
    }
    let frame = &txn.state.rules.frame;
    let mut commit = None;
    let mut empty = None;
    let verb;
    let (heading, prompt) = match &d.reason {
        Targets { .. } => {
            let specs: &[TargetSpec] = match rules.map(|r| &r.reason) {
                Some(Reason::Targets { specs }) => specs,
                _ => &[],
            };
            empty = Some("No targets");
            commit = Some("Set targets");
            verb = Some("Target");
            let prompt = if one.is_some_and(|s| s.subject.is_some()) {
                if matches!(
                    (txn.program().ok())
                        .and_then(|p| p.targets.iter().find_map(|spec| spec.number.each.as_ref())),
                    Some(mtg_contracts::kir::PlayerExpr::OpponentsOf { .. })
                ) {
                    "Up to 1 per opponent"
                } else {
                    "Up to 1 per player"
                }
                .into()
            } else if slots.len() > 1 {
                "Choose targets".into()
            } else if min == 0 {
                counted("Choose up to", n, "target")
            } else if min != n {
                format!("Choose {min} to {n} targets")
            } else if n == 1
                && specs
                    .first()
                    .is_some_and(|s| s.domain == TargetDomain::OpponentPlayer)
            {
                "Choose an opponent".into()
            } else if n == 1 {
                // CR 115.1: the whole description, else its type with the
                // whole in the detail, or none; never a candidate.
                let choose = |noun: nouns::Noun| {
                    Some(format!("Choose {}", noun.one(false)))
                        .filter(|prompt| prompt.chars().count() <= PROMPT_LIMIT)
                };
                let spec = specs.first();
                let whole = spec.and_then(nouns::target_noun);
                let label = whole.as_ref().map(nouns::Noun::label);
                whole
                    .and_then(choose)
                    .or_else(|| {
                        let label = label?;
                        let kind = spec.and_then(nouns::target_type).and_then(choose)?;
                        ctx.detail = Some(label);
                        Some(kind)
                    })
                    .unwrap_or_else(|| "Choose a target".into())
            } else {
                counted("Choose", n, "target")
            };
            ("Targets", prompt)
        }
        EntryAttachment => {
            verb = Some("Attach to");
            let spec = object
                .and_then(|id| txn.copiable_definition(id).ok())
                .and_then(|def| def.spell.as_ref())
                .and_then(|s| s.targets.first());
            let prompt = match spec {
                Some(s) if s.domain == TargetDomain::AnyPlayer => "Attach to a player",
                Some(s)
                    if s.filter
                        .as_ref()
                        .is_some_and(PermanentFilter::requires_creature) =>
                {
                    "Attach to a creature"
                }
                _ => "Choose what to attach to",
            };
            ("Aura", prompt.into())
        }
        ResolveEntityChoice if matches!(frame, Frame::ResolutionChoice { .. }) => {
            commit = Some("Set targets");
            verb = Some("Retarget");
            empty = Some("Keep target");
            let change = matches!(
                node,
                Some(Node::Do(Verb::RetargetStackObject {
                    mode: mtg_contracts::kir::RetargetMode::ChangeAll,
                    ..
                }))
            );
            (
                "Targets",
                if change {
                    "Change the target"
                } else if slots.len() == 1 {
                    "Choose a new target"
                } else {
                    "Choose new targets"
                }
                .into(),
            )
        }
        _ => unreachable!("non-target reason routed to targets::describe"),
    };
    Prompt {
        heading,
        prompt,
        name,
        commit: commit.map(Cow::Borrowed),
        empty,
        verb,
        direction: None,
        place: None,
    }
}

/// CR 115.7. A displayed original is not permission to keep it. Only a
/// slot-local offered index or a permitted empty slot can do that.
pub(super) fn originals(
    txn: &RulesTxn,
    d: &Decision<Viewer>,
    slots: &[Slot],
    ctx: &mut DecisionContext,
) {
    let Frame::ResolutionChoice { frame, choice } = &txn.state.rules.frame else {
        return;
    };
    let Ok(originals) = spell_copy::original_targets(txn, frame, choice) else {
        return;
    };
    // CR 707.10c: only the copier chooses a copy's new targets.
    if let ResolutionChoice::CopyTargets { .. } = choice {
        let name = match spell_copy::copied_spell(txn, frame, choice) {
            Some(spell_copy::CopiedSpell::Spell {
                face_down: true, ..
            }) => Some(crate::engine::face_down::SPELL_LABEL.to_owned()),
            Some(spell_copy::CopiedSpell::Spell { definition, .. }) => {
                Some(definition.name.clone())
            }
            Some(spell_copy::CopiedSpell::AbilitySource(id)) => txn
                .handle_for(d.player, id)
                .ok()
                .map(|source| object_candidate_text(txn, d.player, &source, false)),
            None => None,
        };
        ctx.name = name.map_or_else(|| "Your copy".into(), |name| format!("Your copy · {name}"));
    }
    for ((slot, label), (old, mode)) in slots.iter().zip(&mut ctx.slots).zip(originals) {
        label.mode = mode;
        if slot.min == 0 {
            label.empty = Some("Keep target".into());
        }
        let Ok(old) = txn.viewer_candidate(d.player, old) else {
            continue;
        };
        let candidate = slot
            .allowed
            .iter()
            .copied()
            .find(|&i| d.candidates[i as usize] == old);
        let name = match &old {
            Candidate::Player { player } => (*player == d.player).then(|| "you".to_owned()),
            _ => {
                let mut name = txn.candidate_label(d.player, &old, None).text;
                if let Some(i) = candidate
                    && let Some(n) = ctx.candidates[i as usize].ordinal
                {
                    name.push_str(&format!(" · {n}"));
                }
                Some(name)
            }
        };
        let (object, player, stack) = match old {
            Candidate::Object { object } => (Some(object), None, None),
            Candidate::Player { player } => (None, Some(player), None),
            Candidate::Stack { stack } => (None, None, Some(stack)),
            _ => continue,
        };
        label.name.push_str(" · was");
        if let Some(name) = &name {
            label.name.push_str(&format!(" {name}"));
            if slots.len() == 1 {
                ctx.prompt = format!("{} · was {name}", ctx.prompt);
            }
        }
        // An index shared with a different slot can mean a new target there.
        if let Some(i) = candidate
            && slots.iter().filter(|s| s.allowed.contains(&i)).count() == 1
        {
            ctx.candidates[i as usize].verb = Some("Keep target".into());
        }
        label.original = Some(OriginalTarget {
            name,
            candidate,
            object,
            player,
            stack,
        });
    }
}
