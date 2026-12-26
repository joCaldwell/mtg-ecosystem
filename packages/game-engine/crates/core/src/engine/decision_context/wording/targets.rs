//! Target slot names, targeting/retargeting/attachment/division prompts, and original targets.

use super::{PROMPT_LIMIT, Prompt, counted, counter_name, nouns};
use crate::engine::decision_context::object_candidate_text;
use crate::engine::{
    Candidate, Decision, DecisionContext, Frame, Instruction, ObjectId, OriginalTarget, PlayerId,
    Quantity, Reason, ResolutionChoice, Rules, RulesTxn, Shape, Slot, SlotRole, TargetSpec, Viewer,
    spell_copy,
};
use mtg_contracts::Picker;
use mtg_contracts::kir::{Amount, CounterPick, Node, PlayerExpr, Pred, Ref, TargetKind, Verb};
use std::borrow::Cow;

/// CR 109.5: who the players of a target's description are to `reader`, who
/// is asked for it: "you" is `controller` only to that player.
pub(super) fn named_to<'a>(
    reader: PlayerId,
    controller: PlayerId,
    spec: &'a TargetSpec,
) -> impl Fn(&PlayerExpr) -> Option<nouns::Whose> + 'a {
    let seat = move || format!("Seat {}", controller.0 + 1);
    move |player| {
        let picks = match &spec.picker {
            Picker::You | Picker::Chance => false,
            Picker::Player { who } if who == player => true,
            _ => {
                matches!(
                    player,
                    PlayerExpr::Is {
                        who: Ref::PickPlayer
                    }
                )
            }
        };
        if picks {
            Some(nouns::Whose::you())
        } else if reader != controller && player.is_you() {
            Some(nouns::Whose::one(seat()))
        } else if reader != controller && player.is_opponents_of_you() {
            Some(nouns::Whose::one(format!("an opponent of {}", seat())))
        } else {
            nouns::asked(player)
        }
    }
}

/// CR 115.1: the target's whole description in at most 36 characters, its
/// type when that is longer, or "Target" when a condition has no words.
pub(super) fn target_name(spec: &TargetSpec, named: nouns::Named) -> String {
    if spec.things == TargetKind::any_target() {
        return "Any target".into();
    }
    let Some(whole) = nouns::described(spec, named) else {
        return "Target".into();
    };
    [Some(whole), nouns::target_type(spec, named)]
        .into_iter()
        .flatten()
        .map(|noun| noun.label())
        .find(|label| label.chars().count() <= 36)
        .unwrap_or_else(|| "Target".into())
}

/// The one thing every share in `nodes` is, with the word for giving it out.
fn shared_kind<'a>(nodes: impl IntoIterator<Item = &'a Node>) -> Option<(&'static str, String)> {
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
                kinds.push(Some(("Deal", "damage".to_owned())));
            }
            Verb::PutCounters { parts } => kinds.extend(
                (parts.iter().filter(|part| shared(&part.amount))).map(|part| {
                    let kind = counter_name(part.counter.named()?);
                    Some(("Put", format!("{kind} counter")))
                }),
            ),
            Verb::TransferCounters {
                counter, amount, ..
            } if shared(amount) => kinds.push(match counter {
                CounterPick::Named(counter) => {
                    Some(("Move", format!("{} counter", counter_name(counter))))
                }
                _ => None,
            }),
            Verb::RemoveCounters {
                amount: Some(amount),
                ..
            } if shared(amount) => kinds.push(Some(("Remove", "counter".to_owned()))),
            _ => {}
        });
    }
    kinds.dedup();
    <[_; 1]>::try_from(kinds).ok()?.into_iter().next()?
}

/// "4 damage", "4 +1/+1 counters".
fn amount_of(total: &Quantity, kind: &str) -> String {
    let plural = if kind == "damage" || *total == Quantity::from(1) {
        ""
    } else {
        "s"
    };
    format!("{total} {kind}{plural}")
}

/// CR 601.2d, 608.2d: "Divide 4 damage", "Divide 4 +1/+1 counters": the total
/// and the one thing every share in `nodes` is.
fn divided<'a>(nodes: impl IntoIterator<Item = &'a Node>, shape: &Shape<Viewer>) -> Option<String> {
    let Shape::Distribute { total, .. } = shape else {
        return None;
    };
    let (_, kind) = shared_kind(nodes)?;
    Some(format!("Divide {}", amount_of(total, &kind)))
        .filter(|words| words.chars().count() <= PROMPT_LIMIT)
}

/// CR 608.2d: the total named for an "any number" division: "Move 3 +1/+1
/// counters", or the bare number when its shares have no one name.
pub(super) fn divided_total(node: &Node, total: &Quantity) -> String {
    shared_kind([node]).map_or_else(
        || total.to_string(),
        |(action, kind)| format!("{action} {}", amount_of(total, &kind)),
    )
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
            let picker = one.is_some_and(|s| matches!(s.role, SlotRole::Picker { .. }));
            verb = Some(if picker { "Ask" } else { "Target" });
            let prompt = if picker {
                commit = Some("Choose");
                "Choose who picks the target".into()
            } else if one.is_some_and(|s| s.subject.is_some()) {
                let number = (txn.program().ok()).and_then(|program| {
                    (program.targets.iter().map(|spec| &spec.number)).find(|n| n.each.is_some())
                });
                let of = match number.and_then(|number| number.each.as_ref()) {
                    Some(PlayerExpr::OpponentsOf { .. }) => "opponent",
                    _ => "player",
                };
                match number.is_none_or(|number| number.is_optional()) {
                    true => format!("Up to 1 per {of}"),
                    false => format!("Choose 1 per {of}"),
                }
            } else if slots.len() > 1 {
                "Choose targets".into()
            } else {
                // CR 115.1: the whole description, else as much as fits with
                // the whole in the detail, or none; never a candidate.
                let choose = |noun: nouns::Noun| {
                    Some(format!("Choose {}", noun.between(min, n)))
                        .filter(|prompt| prompt.chars().count() <= PROMPT_LIMIT)
                };
                let spec = specs.iter().find(|spec| {
                    one.is_some_and(|s| s.role == SlotRole::Target { spec: spec.slot })
                });
                let controller = txn.top().map_or(d.player, |entry| entry.controller);
                let words = |noun: fn(&TargetSpec, nouns::Named) -> Option<nouns::Noun>| {
                    let spec = spec?;
                    noun(spec, &named_to(d.player, controller, spec))
                };
                let whole = words(nouns::target_noun);
                let label = whole.as_ref().map(nouns::Noun::label);
                whole
                    .and_then(choose)
                    .or_else(|| {
                        let label = label?;
                        let part = [nouns::target_short, nouns::target_type]
                            .into_iter()
                            .find_map(|noun| choose(words(noun)?))?;
                        ctx.detail = Some(label);
                        Some(part)
                    })
                    .unwrap_or_else(|| match min {
                        0 => counted("Choose up to", n, "target"),
                        _ if min != n => format!("Choose {min} to {n} targets"),
                        1 => "Choose a target".into(),
                        _ => counted("Choose", n, "target"),
                    })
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
                Some(s) if s.is_player() => "Attach to a player",
                Some(s) if s.permanent().is_some_and(Pred::only_creatures) => {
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
    // CR 115.7: the spell or ability whose targets change.
    if let ResolutionChoice::Retarget { affected } = choice
        && let Ok(changed) = txn.viewer_candidate(d.player, Candidate::Stack { stack: *affected })
    {
        let name = txn.candidate_label(d.player, &changed, None).text;
        let (whole, short) = match &*ctx.prompt {
            "Change the target" => ("Change the target of", "Change target of"),
            "Choose a new target" => ("Choose a new target for", "New target for"),
            _ => ("Choose new targets for", "New targets for"),
        };
        let whole = format!("{whole} {name}");
        let fits = |words: &String| words.chars().count() <= PROMPT_LIMIT;
        match [whole.clone(), format!("{short} {name}")]
            .into_iter()
            .find(fits)
        {
            Some(prompt) => ctx.prompt = prompt,
            None => ctx.detail = Some(whole),
        }
    }
    // A group that no longer fits has one additional, all-or-nothing choice.
    for label in ctx.slots.iter_mut().skip(originals.len()) {
        label.name = "Original targets".into();
        label.empty = Some("Use selected targets".into());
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
