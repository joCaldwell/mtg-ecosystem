//! CR 115.3, 608.2b, 608.2c: one instruction can name several different
//! objects ("A and B"). Members whose action is the same and does not
//! repeat on one object share one operand set and one event.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

/// One canonical set for the members' operands: announced objects are one
/// `Targets`, filters of one zone are one `Matching` with `AnyOf`, and
/// only parts of different shapes form a `Union`. `None` when the parts
/// have no canonical union (a nested union or repeated announced slots).
pub(super) fn combine(operands: Vec<SetExpr>) -> Option<SetExpr> {
    let mergeable = |filter: &Pred| !filter.needs_controller_binding();
    let mut group = false;
    let mut slots = Vec::new();
    let mut announced = None;
    let mut parts: Vec<SetExpr> = Vec::new();
    for operand in operands {
        match operand {
            SetExpr::One {
                object: Ref::Target { slot, member: None },
            } => {
                slots.push(slot);
                announced.get_or_insert(parts.len());
            }
            SetExpr::Targets { slots: each } => {
                group = true;
                slots.extend(each);
                announced.get_or_insert(parts.len());
            }
            SetExpr::Matching { zone, filter } if mergeable(&filter) => {
                if let Some(SetExpr::Matching {
                    filter: Pred(atoms),
                    ..
                }) = parts.iter_mut().find(
                    |part| matches!(part, SetExpr::Matching { zone: other, filter } if *other == zone && mergeable(filter)),
                ) {
                    match atoms.as_mut_slice() {
                        [Atom::AnyOf { alternatives }] => alternatives.push(filter),
                        _ => {
                            let first = Pred(std::mem::take(atoms));
                            atoms.push(Atom::AnyOf {
                                alternatives: vec![first, filter],
                            });
                        }
                    }
                } else {
                    parts.push(SetExpr::Matching { zone, filter });
                }
            }
            SetExpr::Union { .. } => return None,
            other => parts.push(other),
        }
    }
    if slots.windows(2).any(|pair| pair[0] >= pair[1]) {
        return None;
    }
    if let Some(at) = announced {
        let set = match slots.as_slice() {
            [slot] if !group => SetExpr::One {
                object: Ref::Target {
                    slot: *slot,
                    member: None,
                },
            },
            _ => SetExpr::Targets { slots },
        };
        parts.insert(at, set);
    }
    match parts.len() {
        0 => None,
        1 => parts.pop(),
        _ => Some(SetExpr::Union { parts }),
    }
}

pub(super) fn lower(cx: &mut StepCx<'_>, members: &[ast::Effect]) -> Result<Instruction, Failure> {
    if members.len() < 2 {
        return Err(step("simultaneous", "unlowered"));
    }
    // CR 611.2c: none of these installs changes the operands another reads.
    let nodes = members
        .iter()
        .map(|effect| {
            let Instruction::Kernel { node, .. } = lower_step(cx, effect)?;
            Ok(node)
        })
        .collect::<Result<Vec<_>, Failure>>()?;
    // CR 700.3, 608.2c, f: "that pile ... and the other": one event for each
    // pile, in the order written.
    let piles = crate::rules::acted_operand(&members[0]).is_some_and(crate::operands::is_pile);
    // CR 608.2c, 611.2c: "A and B can't be blocked": the same lasting change
    // to each of the objects named, none of which it chooses again.
    let named = |what: &SetExpr| !matches!(what, SetExpr::Matching { .. } | SetExpr::Union { .. });
    let changed = |node: &kir::Node| match node {
        kir::Node::Do(Verb::InstallRule {
            rule: kir::Rule::Combat { .. },
            ..
        }) => true,
        kir::Node::Do(Verb::Continuous(lasting)) => named(&lasting.hold.what),
        _ => false,
    };
    if piles
        || nodes.iter().all(changed)
        || nodes.iter().all(|n| {
            matches!(
                n,
                kir::Node::Do(
                    Verb::InstallRule { .. } | Verb::Permit { .. } | Verb::LetLook { .. }
                )
            )
        })
    {
        return Ok(Instruction::Kernel {
            node: kir::Node::Seq(nodes),
            source_block: cx.source_block,
        });
    }
    // CR 611.2c: “get … and gain …” is one ordered list of changes
    // only if both predicates name exactly the same recipients in order.
    let mut nodes = nodes;
    let grant_at = nodes.iter().position(|node| {
        matches!(node, kir::Node::Do(Verb::Continuous(effect))
        if effect.changes.iter().all(kir::Change::grants_unquoted))
    });
    if let Some(n) = grant_at.filter(|&n| n > 0 && n * 2 == nodes.len()) {
        let (stats, grants) = nodes.split_at_mut(n);
        let matching = stats.iter().zip(grants.iter()).all(|(stat, grant)| {
            matches!((stat, grant),
                (kir::Node::Do(Verb::Continuous(a)), kir::Node::Do(Verb::Continuous(b)))
                if a.hold == b.hold && matches!(a.changes.as_slice(), [kir::Change::PowerToughness { .. }])
                    && b.changes.iter().all(kir::Change::grants_unquoted))
        });
        if matching {
            for (stat, grant) in stats.iter_mut().zip(grants) {
                if let (kir::Node::Do(Verb::Continuous(a)), kir::Node::Do(Verb::Continuous(b))) =
                    (stat, grant)
                {
                    a.changes.append(&mut b.changes);
                }
            }
            nodes.truncate(n);
        }
    }
    let mut action = None;
    let mut operands = Vec::with_capacity(members.len());
    // CR 115.3, 120.2: damage clauses of one source are hits of one event.
    let mut damage: Option<(Ref, Vec<kir::DamageHit>, bool)> = None;
    // CR 122.6, 608.2c: counter clauses are parts of one placement.
    let mut counters: Option<Vec<kir::CounterPart>> = None;
    let mut creation = None;
    for node in nodes {
        let kir::Node::Do(verb) = node else {
            return Err(step("simultaneous", "unlowered"));
        };
        // CR 111.1, 701.7a: keep each printed quantity and recipe in one event.
        if let Verb::CreateTokens {
            controller,
            parts,
            tapped,
            attacking,
            counters: given,
            attached,
        } = verb
        {
            if attached.is_some() {
                return Err(step("simultaneous", "token_host"));
            }
            if !given.is_empty() {
                return Err(step("simultaneous", "token_counters"));
            }
            if action.is_some() || damage.is_some() || counters.is_some() {
                return Err(step("simultaneous", "mixed_verbs"));
            }
            if parts
                .iter()
                .any(|part| matches!(part.token, kir::TokenSpec::Copy { .. }))
            {
                return Err(step("simultaneous", "token_copy"));
            }
            match &mut creation {
                None => creation = Some((controller, parts, tapped, attacking)),
                Some((first, all, tap, attack)) => {
                    if *first != controller {
                        return Err(step("simultaneous", "token_controller"));
                    }
                    if *tap != tapped {
                        return Err(step("simultaneous", "token_tapped"));
                    }
                    if *attack != attacking {
                        return Err(step("simultaneous", "token_attacking"));
                    }
                    all.extend(parts);
                }
            }
            continue;
        }
        if creation.is_some() {
            return Err(step("simultaneous", "mixed_verbs"));
        }
        if let Verb::PutCounters { parts } = verb {
            if action.is_some() || damage.is_some() {
                return Err(step("simultaneous", "mixed_verbs"));
            }
            let all = counters.get_or_insert_with(Vec::new);
            for part in parts {
                // One clause written twice is not two parts.
                if all
                    .iter()
                    .any(|earlier| earlier.on == part.on && earlier.counter == part.counter)
                {
                    return Err(step("simultaneous", "repeated_counter_part"));
                }
                all.push(part);
            }
            continue;
        }
        if counters.is_some() {
            return Err(step("simultaneous", "mixed_verbs"));
        }
        if let Verb::Damage {
            source,
            hits,
            unpreventable,
        } = verb
        {
            if action.is_some() {
                return Err(step("simultaneous", "mixed_verbs"));
            }
            match &mut damage {
                None => damage = Some((source, hits, unpreventable)),
                Some((_, _, first)) if *first != unpreventable => {
                    return Err(step("simultaneous", "damage_unpreventable"));
                }
                Some((first, all, _)) if *first == source => all.extend(hits),
                Some(_) => return Err(step("simultaneous", "mixed_sources")),
            }
            continue;
        }
        if damage.is_some() {
            return Err(step("simultaneous", "mixed_verbs"));
        }
        // Compare the complete instruction after replacing only the field
        // that its semantic row identifies as the joint recipient.
        let mut each = verb;
        let set = each
            .joint_set()
            .ok_or_else(|| step("simultaneous", "unlowered"))?;
        let what = std::mem::replace(set, SetExpr::source());
        match &action {
            None => action = Some(each),
            Some(first) if *first == each => {}
            Some(_) => return Err(step("simultaneous", "mixed_verbs")),
        }
        operands.push(what);
    }
    if let Some((controller, parts, tapped, attacking)) = creation {
        return Ok(cx.act(Verb::CreateTokens {
            controller,
            parts,
            tapped,
            attacking,
            counters: vec![],
            attached: None,
        }));
    }
    if let Some((source, hits, unpreventable)) = damage {
        return Ok(cx.act(Verb::Damage {
            source,
            hits,
            unpreventable,
        }));
    }
    if let Some(parts) = counters {
        return Ok(cx.act(Verb::PutCounters { parts }));
    }
    let mut action = action.expect("two members");
    // CR 303.4b, 608.2c: in "all A and B attached to ...", the archive
    // can split the shared restriction onto B alone. Don't act on all A.
    for pair in operands.windows(2) {
        if let [
            SetExpr::Matching { filter: first, .. },
            SetExpr::Matching { filter: next, .. },
        ] = pair
            && next.0.iter().any(|atom| {
                matches!(atom, Atom::AttachedTo { .. } | Atom::Attached { .. })
                    && !first.0.contains(atom)
            })
        {
            return Err(step("simultaneous", "attachment_scope"));
        }
    }
    let what = combine(operands).ok_or_else(|| step("simultaneous", "unlowered"))?;
    *action
        .joint_set()
        .ok_or_else(|| step("simultaneous", "recipient"))? = what;
    Ok(cx.act(action))
}
