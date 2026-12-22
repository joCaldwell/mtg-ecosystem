//! CR 508.1c-d, 509.1b-c: the words for what a declaration must and can't be.
use super::*;
use combat::{Asked, BoundPlayer, RuleSource};

/// One label for each creature that could be declared.
pub(super) fn declaration_labels(
    txn: &RulesTxn,
    d: &Decision<Viewer>,
    problem: &Declare,
    labels: &[CandidateLabel],
) -> Vec<SlotLabel> {
    let attacking = problem.act == Declaration::Attack;
    let required = mtg_view::declare::required(problem);
    let label = |(i, row): (usize, &DeclareRow)| {
        let name = labels[row.subject as usize].text.clone();
        let own = match &d.candidates[row.subject as usize] {
            Candidate::Object { object } if attacking => {
                attack_requirement(txn, d.player, &name, object)
            }
            _ => block_requirement(problem, i, &name, labels),
        };
        let said: Vec<_> = (own.into_iter())
            .chain(shared_requirements(problem, row, labels))
            .collect();
        let requirement = (!said.is_empty()).then(|| said.join(APART));
        SlotLabel {
            name,
            empty: (!required[i]).then(|| {
                if attacking {
                    "Stay back"
                } else {
                    "Don't block"
                }
                .into()
            }),
            original: None,
            mode: None,
            requirement,
        }
    };
    problem.rows.iter().enumerate().map(label).collect()
}

/// Between a creature's own requirements and those of a declaration as a whole.
const APART: &str = "; ";

/// CR 509.1c: what the creature must block, as one consequence.
fn block_requirement(
    problem: &Declare,
    row: usize,
    subject: &str,
    labels: &[CandidateLabel],
) -> Option<String> {
    let mut clauses = vec![];
    if problem.act == Declaration::Block && problem.rows[row].wants > 0 {
        clauses.push("block".to_owned());
    }
    let pairs = (problem.pairs.iter())
        .filter(|p| p.row as usize == row && p.wants > 0 && problem.act == Declaration::Block);
    clauses.extend(pairs.map(|p| format!("block {}", labels[p.candidate as usize].text)));
    (!clauses.is_empty()).then(|| format!("{subject} must {}", clauses.join(" and ")))
}

/// CR 508.1d, 509.1c: the requirements any of several creatures could obey,
/// this one among them.
fn shared_requirements(
    problem: &Declare,
    row: &DeclareRow,
    labels: &[CandidateLabel],
) -> Vec<String> {
    let name = |at: &u32| labels[*at as usize].text.as_str();
    let mut said = vec![];
    for end in (problem.ends.iter()).filter(|end| row.allowed.contains(&end.candidate)) {
        let blocked = format!("{} must be blocked", name(&end.candidate));
        if end.wants > 0 {
            said.push(blocked.clone());
        }
        said.extend(end.exactly.iter().map(|exact| {
            let noun = creatures(exact.count);
            format!("{blocked} by exactly {} {noun}", number(exact.count))
        }));
    }
    let act = match problem.act {
        Declaration::Attack => "At least one creature must attack",
        Declaration::Block => "At least one creature must block",
    };
    for limit in problem.limits.iter().filter(|limit| limit.wants > 0) {
        match &limit.candidates {
            None => said.push(act.to_owned()),
            Some(at) if at.iter().any(|c| row.allowed.contains(c)) => {
                let names: Vec<_> = at.iter().map(name).collect();
                said.push(format!("{act} {}", names.join(" or ")));
            }
            Some(_) => {}
        }
    }
    said
}

/// CR 508.1d, 701.15b: the creature's attack requirements as one consequence
/// ("X must attack, Seat 2 if able"), each clause naming the ability's source
/// when it is another object. A directed requirement keeps the bare "attack":
/// with only excluded players to attack, the creature still must attack.
fn attack_requirement(
    txn: &RulesTxn,
    viewer: PlayerId,
    subject: &str,
    handle: &ObjectHandle,
) -> Option<String> {
    let object = txn.resolve_handle(viewer, handle).ok()?;
    let mut clauses = vec![];
    let live = txn.combat_rules(None, Asked::Declaration).ok()?;
    let on = txn.combat_rules_on(&live, object, None).ok()?;
    let said = on
        .into_iter()
        .flat_map(|live| live.rules.iter().map(|rule| (live.source, rule)));
    for (source, rule) in said {
        let clause = match rule {
            CombatRule::Declare {
                act: CombatAct::Attack,
                other,
                says: CombatSays::Must { .. },
            } => match other {
                CombatOther::Defender {
                    player: Some(BoundPlayer::Is(player)),
                    ..
                } => format!("attack, {} if able", player_name(*player)),
                CombatOther::Defender {
                    player: Some(BoundPlayer::AllBut(player)),
                    ..
                } => format!(
                    "attack, a player other than {} if able",
                    player_name(*player)
                ),
                _ => "attack".to_owned(),
            },
            _ => continue,
        };
        // A resolved effect names the face recorded when it was created,
        // never the current object; a source with no identity shown to the
        // viewer gives no name.
        let named = match source {
            RuleSource::Static(id) if id != object => txn
                .handle_for(viewer, id)
                .ok()
                .map(|h| object_candidate_text(txn, viewer, &h, false)),
            RuleSource::Effect(id, key) if txn.visible_ability_oracle_id(id).is_ok() => {
                txn.face_definition(key).ok().map(|d| d.name.clone())
            }
            _ => None,
        };
        let clause = match named {
            Some(name) => format!("{clause} ({name})"),
            None => clause,
        };
        if !clauses.contains(&clause) {
            clauses.push(clause);
        }
    }
    let goaders = txn
        .object_designations(txn.current(object).ok()?)
        .ok()?
        .goaders;
    if !goaders.is_empty() {
        let names: Vec<_> = goaders.into_iter().map(player_name).collect();
        clauses.push(format!(
            "attack, a player other than {} if able",
            names.join(" and ")
        ));
    }
    (!clauses.is_empty()).then(|| format!("{subject} must {}", clauses.join(" and ")))
}

/// Why a drafted declaration is refused: the first restriction it breaks,
/// else the requirements it could still obey.
pub fn refusal_reason(
    context: &DecisionContext,
    shape: &Shape<Viewer>,
    answer: &Answer,
) -> Option<String> {
    if let (Shape::Declare(problem), Some(broken)) = (shape, shape.broken_restriction(answer)) {
        return restriction_reason(context, problem, &broken);
    }
    let unmet = shape.unmet_requirements(answer)?;
    Some(requirement_reason(context, &unmet))
}

fn number(n: u32) -> String {
    match n {
        1 => "one".to_owned(),
        2 => "two".to_owned(),
        3 => "three".to_owned(),
        n => n.to_string(),
    }
}

fn creatures(n: u32) -> &'static str {
    if n == 1 { "creature" } else { "creatures" }
}

fn restriction_reason(
    context: &DecisionContext,
    problem: &Declare,
    broken: &Broken,
) -> Option<String> {
    let act = problem.act;
    let candidate = |at: u32| Some(context.candidates.get(at as usize)?.text.as_str());
    let row = |at: u32| candidate(problem.rows.get(at as usize)?.subject);
    let verb = match act {
        Declaration::Attack => "attack",
        Declaration::Block => "block",
    };
    Some(match broken {
        Broken::Row { row: at, most } => match act {
            Declaration::Attack => format!("{} can attack only once.", row(*at)?),
            Declaration::Block => {
                let (n, noun) = (number(*most), creatures(*most));
                format!("{} can block only {n} {noun}.", row(*at)?)
            }
        },
        Broken::Alone { row: at, others } => {
            let (n, noun) = (number(*others), creatures(*others));
            format!(
                "{} can {verb} only with at least {n} other {noun}.",
                row(*at)?
            )
        }
        Broken::Fewer {
            candidate: at,
            least,
        } => {
            let noun = match act {
                Declaration::Attack => "attackers",
                Declaration::Block => "blockers",
            };
            format!(
                "{} needs at least {} {noun}.",
                candidate(*at)?,
                number(*least)
            )
        }
        Broken::Together { candidates, most } => {
            let who = match most {
                1 => "Only one creature".to_owned(),
                n => format!("No more than {} creatures", number(*n)),
            };
            match candidates {
                None => format!("{who} can {verb}."),
                Some(at) => {
                    let names: Vec<_> = at.iter().filter_map(|c| candidate(*c)).collect();
                    format!("{who} can {verb} {}.", names.join(" or "))
                }
            }
        }
    })
}

/// The reason a draft obeys fewer requirements than it could, worded from the
/// labels of the slots that could close the shortfall: what they must do when
/// they can all do it ("Grizzly Bears ×2 must attack."), else the shortfall
/// and the alternatives.
fn requirement_reason(context: &DecisionContext, unmet: &mtg_view::Unmet) -> String {
    // Slots sharing one consequence read as one group, in slot order. A
    // requirement of the whole declaration names no slot of its own.
    let mut groups: Vec<(&str, Vec<(&str, usize)>)> = vec![];
    for at in &unmet.slots {
        let Some((slot, label)) = (context.slots.get(*at as usize))
            .and_then(|slot| Some((slot, slot.requirement.as_deref()?)))
        else {
            continue;
        };
        for said in label.split(APART) {
            let own = said.strip_prefix(slot.name.as_str());
            let rest = own.unwrap_or(said);
            let at = match groups.iter().position(|(r, _)| *r == rest) {
                Some(at) => at,
                None => {
                    groups.push((rest, vec![]));
                    groups.len() - 1
                }
            };
            if own.is_none() {
                continue;
            }
            match groups[at].1.iter_mut().find(|(n, _)| *n == slot.name) {
                Some((_, count)) => *count += 1,
                None => groups[at].1.push((&slot.name, 1)),
            }
        }
    }
    let groups: Vec<String> = groups
        .into_iter()
        .map(|(rest, names)| {
            let mut names: Vec<String> = names
                .into_iter()
                .map(|(name, n)| match n {
                    1 => name.to_owned(),
                    n => format!("{name} ×{n}"),
                })
                .collect();
            let last = names.pop().unwrap_or_default();
            match names.is_empty() {
                true => format!("{last}{rest}"),
                false => format!("{} and {last}{rest}", names.join(", ")),
            }
        })
        .collect();
    if unmet.joint && !groups.is_empty() {
        return format!("{}.", groups.join(APART));
    }
    let more = match unmet.shortfall {
        1 => "1 more requirement can be obeyed".to_owned(),
        n => format!("{n} more requirements can be obeyed"),
    };
    match groups.is_empty() {
        true => format!("{more}."),
        false => format!("{more}: {}.", groups.join(" or ")),
    }
}
