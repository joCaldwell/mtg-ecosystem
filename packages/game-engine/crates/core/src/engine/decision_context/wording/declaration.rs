//! Combat prompts, attacker/blocker requirements, and declaration refusal reasons (CR 508.1c-d, 509.1b-c).

use super::{PROMPT_LIMIT, Prompt, nouns::number, replacement};
use crate::engine::decision_context::{object_candidate_text, player_name};
use crate::engine::{
    Answer, Broken, Candidate, CandidateLabel, Decision, DecisionContext, ObjectHandle, PlayerId,
    PlayerTargetEntity, Reason, RulesTxn, Shape, SlotLabel, Viewer,
    combat::{Asked, BoundPlayer, RuleSource},
};
use mtg_contracts::kir::{CombatAct, CombatOther, CombatRule, CombatSays, Declaration};
use mtg_contracts::marks::MarkName;
use mtg_view::TokenOf;
use mtg_view::{Closing, Declare, DeclareRow, Requirement, Unmet};
use std::borrow::Cow;

pub(super) fn describe_combat(
    txn: &RulesTxn,
    d: &Decision<Viewer>,
    ctx: &mut DecisionContext,
    mut name: Option<String>,
) -> Prompt {
    use Reason::*;
    let viewer = d.player;
    let mut commit = None;
    let mut empty = None;
    let mut verb = None;
    let (heading, prompt) = match &d.reason {
        OptionalAttackCosts => {
            verb = Some("Exert");
            commit = Some("Attack");
            empty = Some("Attack without exerting");
            ctx.detail =
                Some("An exerted creature won't untap during your next untap step.".into());
            ("Attack", "Exert any of your attackers?".into())
        }
        Attackers => {
            commit = Some("Attack");
            empty = Some("No attacks");
            ("Attacks", "Choose creatures to attack with".into())
        }
        Blockers => {
            commit = Some("Block");
            empty = Some("No blocks");
            ("Blocks", "Choose creatures to block with".into())
        }
        AttackDestination { token, previous } => {
            verb = Some("Attack");
            let frame = &txn.state.rules.frame;
            name = replacement::mover(txn, viewer, frame).or(name);
            let entrant = replacement::entering(txn, viewer, frame)
                .or_else(|| replacement::entering_token(frame).map(str::to_owned));
            let moved = replacement::holder(frame)
                .is_some_and(|id| txn.state.rules.objects.contains_key(&id.card));
            let unnamed = if moved { "the creature" } else { "the token" };
            let entrant = entrant.as_deref().unwrap_or(unnamed);
            let mut details = vec![];
            let mut prompt = format!("Choose what {entrant} attacks");
            if let Some(TokenOf { number, of }) = token {
                let short = entrant.strip_suffix(" Token").unwrap_or(entrant);
                prompt = format!("Choose what {short} ({number} of {of}) attacks");
                // The bar holds no long name, but which one asks always shows.
                if prompt.chars().count() > PROMPT_LIMIT {
                    prompt = format!("Choose what token {number} of {of} attacks");
                    details.push(entrant.to_owned());
                }
            }
            if !previous.is_empty() {
                let named = |defender: &PlayerTargetEntity| match defender {
                    PlayerTargetEntity::Player { player } => player_name(*player),
                    PlayerTargetEntity::Object { object } => {
                        object_candidate_text(txn, viewer, object, false)
                    }
                };
                let previous: Vec<_> = previous.iter().map(named).collect();
                details.push(format!("Already attacking: {}", previous.join(", ")));
            }
            if !details.is_empty() {
                ctx.detail = Some(details.join(". "));
            }
            ("Entering attacker", prompt)
        }
        CombatDamage { source, .. } => {
            commit = Some("Assign");
            let prompt = match &d.shape {
                Shape::Distribute { total, gates, .. } => {
                    name = Some(object_candidate_text(txn, viewer, source, false));
                    let kind = if gates.is_empty() {
                        "combat"
                    } else {
                        "trample"
                    };
                    format!("Assign {total} {kind} damage")
                }
                _ => "Assign combat damage by source".into(),
            };
            ("Combat", prompt)
        }
        _ => unreachable!("non-combat reason routed to declaration::describe_combat"),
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
    if problem.act != Declaration::Block {
        return None;
    }
    let pairs = (problem.pairs.iter())
        .filter(|p| p.row as usize == row && p.wants > 0)
        .map(|p| Some(p.candidate));
    let own = (problem.rows[row].wants > 0).then_some(None);
    let own: Vec<_> = own.into_iter().chain(pairs).collect();
    (!own.is_empty()).then(|| Some(format!("{subject}{}", must_block(own, labels)?)))?
}

/// " must block and block X": a block at all, or of each candidate.
fn must_block(
    own: impl IntoIterator<Item = Option<u32>>,
    labels: &[CandidateLabel],
) -> Option<String> {
    let clause = |at: Option<u32>| match at {
        Some(at) => Some(format!("block {}", labels.get(at as usize)?.text)),
        None => Some("block".to_owned()),
    };
    let clauses: Option<Vec<_>> = own.into_iter().map(clause).collect();
    Some(format!(" must {}", clauses?.join(" and ")))
}

/// CR 508.1d, 509.1c: the requirements any of several creatures could obey,
/// this one among them.
fn shared_requirements(
    problem: &Declare,
    row: &DeclareRow,
    labels: &[CandidateLabel],
) -> Vec<String> {
    let ends = (problem.ends.iter()).filter(|end| row.allowed.contains(&end.candidate));
    let ends = ends.flat_map(|end| {
        let whole = (end.wants > 0).then_some(Requirement::End(end.candidate, None));
        let exactly = end.exactly.iter();
        let exactly = exactly.map(|e| Requirement::End(end.candidate, Some(e.count)));
        whole.into_iter().chain(exactly)
    });
    let limits = (0..).zip(&problem.limits).filter(|(_, limit)| {
        let named = |at: &Vec<u32>| at.iter().any(|c| row.allowed.contains(c));
        (limit.subjects.is_empty() || limit.subjects.contains(&row.subject))
            && limit.wants > 0
            && limit.candidates.as_ref().is_none_or(named)
    });
    ends.chain(limits.map(|(at, _)| Requirement::Limit(at)))
        .filter_map(|shared| shared_requirement(problem, shared, labels))
        .map(|(subject, rest)| subject + &rest)
        .collect()
}

/// A requirement that isn't one creature's own: its subject, then the rest.
fn shared_requirement(
    problem: &Declare,
    requirement: Requirement,
    labels: &[CandidateLabel],
) -> Option<(String, String)> {
    let name = |at: &u32| Some(labels.get(*at as usize)?.text.clone());
    Some(match requirement {
        Requirement::Own(..) => return None,
        Requirement::End(at, None) => (name(&at)?, " must be blocked".into()),
        Requirement::End(at, Some(count)) => {
            let (n, noun) = (number(count), creatures(count));
            (
                name(&at)?,
                format!(" must be blocked by exactly {n} {noun}"),
            )
        }
        Requirement::Limit(at) => {
            let limit = problem.limits.get(at as usize)?;
            if !limit.subjects.is_empty() {
                let names: Option<Vec<_>> = limit.subjects.iter().map(name).collect();
                let attacker = name(limit.candidates.as_ref()?.first()?)?;
                return Some((
                    attacker,
                    format!(" must be blocked by {}", names?.join(" or ")),
                ));
            }
            let act = match problem.act {
                Declaration::Attack => "At least one creature must attack",
                Declaration::Block => "At least one creature must block",
            };
            let rest = match &problem.limits.get(at as usize)?.candidates {
                None => act.to_owned(),
                Some(at) => {
                    let names: Option<Vec<_>> = at.iter().map(name).collect();
                    format!("{act} {}", names?.join(" or "))
                }
            };
            (String::new(), rest)
        }
    })
}

/// CR 508.1d, 701.15b: the creature's attack requirements as one consequence
/// ("X must attack Seat 2 if able"), each clause naming the ability's source
/// when it is another object. A source that also says whom to attack says both
/// in that one clause.
fn attack_requirement(
    txn: &RulesTxn,
    viewer: PlayerId,
    subject: &str,
    handle: &ObjectHandle,
) -> Option<String> {
    let object = txn.resolve_handle(viewer, handle).ok()?;
    let elsewhere = |names: &str| format!(" a player other than {names} if able");
    // Whom, then the source.
    let mut clauses: Vec<(String, String)> = vec![];
    let live = txn.combat_rules(None, Asked::Declaration).ok()?;
    let on = txn.combat_rules_on(&live, object, None).ok()?;
    let said = on
        .into_iter()
        .flat_map(|live| live.rules.iter().map(|rule| (live.source(txn), rule)));
    for (source, rule) in said {
        let whom = match rule {
            CombatRule::Declare {
                act: CombatAct::Attack,
                other,
                says: CombatSays::Must { .. },
            } => match other {
                CombatOther::Defender {
                    player: Some(BoundPlayer::Is(player)),
                    ..
                } => format!(" {} if able", player_name(*player)),
                CombatOther::Defender {
                    player: Some(BoundPlayer::AllBut(player)),
                    ..
                } => elsewhere(&player_name(*player)),
                _ => String::new(),
            },
            _ => continue,
        };
        // A resolved effect names the face recorded when it was created,
        // never the current object; a source with no identity shown to the
        // viewer gives no name.
        let named = match source {
            RuleSource::Static(maker) if !maker.is(object) => (maker.id())
                .and_then(|id| txn.handle_for(viewer, id).ok())
                .map(|h| object_candidate_text(txn, viewer, &h, false)),
            RuleSource::Effect(id, key) if txn.visible_ability_oracle_id(id).is_ok() => {
                txn.face_definition(key).ok().map(|d| d.name.clone())
            }
            _ => None,
        };
        let by = named.map_or(String::new(), |name| format!(" ({name})"));
        if !clauses.contains(&(whom.clone(), by.clone())) {
            clauses.push((whom, by));
        }
    }
    let goaders = txn.effective_marks(txn.current(object).ok()?).ok()?;
    let names: Vec<_> = goaders.givers(MarkName::Goaded).map(player_name).collect();
    if !names.is_empty() {
        clauses.push((elsewhere(&names.join(" and ")), String::new()));
    }
    let said: Vec<_> = (clauses.iter())
        .filter(|(whom, by)| {
            !whom.is_empty() || !clauses.iter().any(|(to, of)| of == by && !to.is_empty())
        })
        .map(|(whom, by)| format!("attack{whom}{by}"))
        .collect();
    (!said.is_empty()).then(|| format!("{subject} must {}", said.join(" and ")))
}

/// Why a drafted declaration is refused: the first restriction it breaks,
/// else the requirements it could still obey.
pub fn refusal_reason(
    context: &DecisionContext,
    shape: &Shape<Viewer>,
    answer: &Answer,
) -> Option<String> {
    let Shape::Declare(problem) = shape else {
        return None;
    };
    if let Some(broken) = shape.broken_restriction(answer) {
        return restriction_reason(context, problem, &broken);
    }
    let unmet = shape.unmet_requirements(answer)?;
    Some(requirement_reason(context, problem, &unmet))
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

/// The reason a draft obeys fewer requirements than it could: what must be
/// obeyed when each is needed, else how many more could be and some that would
/// do, never as the only ones.
fn requirement_reason(context: &DecisionContext, problem: &Declare, unmet: &Unmet) -> String {
    let more = match unmet.shortfall {
        1 => "1 more requirement can be obeyed".to_owned(),
        n => format!("{n} more requirements can be obeyed"),
    };
    let giving_up = |n: &i64| match n {
        0 => "",
        1 => " by giving up another",
        _ => " by giving up others",
    };
    let said = |own: &[Requirement]| said(context, problem, own);
    let named = match &unmet.closing {
        Closing::All(gained) => said(gained).map(|said| grouped(said, true).join(APART)),
        Closing::One { ways, given_up } => {
            // One creature's change: what it must do itself comes first.
            let whole = |way: &Vec<_>| {
                let mut said = said(way)?.into_iter();
                let (subject, mut rest) = said.next()?;
                said.for_each(|(subject, more)| rest += &format!(" and {subject}{more}"));
                Some((subject, rest))
            };
            let ways = grouped(ways.iter().filter_map(whole).collect(), false);
            (!ways.is_empty())
                .then(|| format!("{more}{}: {}", giving_up(given_up), ways.join(", or ")))
        }
        Closing::Several {
            gained,
            others,
            given_up,
        } => said(gained).map(|mut named| {
            // Single changes obey the others, each apart from the rest.
            named.extend(others.chunks(1).filter_map(said).flatten());
            let from = if others.is_empty() { "" } else { " from these" };
            let named = grouped(named, others.is_empty()).join(APART);
            format!("{more}{from}{}: {named}", giving_up(given_up))
        }),
    };
    format!("{}.", named.unwrap_or(more))
}

/// Each creature's own requirements as one, and each shared one: its subject,
/// then the rest. `None` when the question has no words for one.
fn said(
    context: &DecisionContext,
    problem: &Declare,
    requirements: &[Requirement],
) -> Option<Vec<(String, String)>> {
    let row = |r: &Requirement| match r {
        Requirement::Own(row, at) => Some((*row, *at)),
        _ => None,
    };
    let same = |a: &_, b: &_| row(a).is_some_and(|a| row(b).is_some_and(|b| a.0 == b.0));
    let one = |own: &[Requirement]| {
        let Some((at, _)) = row(&own[0]) else {
            return shared_requirement(problem, own[0], &context.candidates);
        };
        let slot = context.slots.get(at as usize)?;
        let rest = match problem.act {
            Declaration::Attack => {
                let own = slot.requirement.as_deref()?.split(APART).next()?;
                own.strip_prefix(slot.name.as_str())?.to_owned()
            }
            Declaration::Block => {
                must_block(own.iter().filter_map(row).map(|r| r.1), &context.candidates)?
            }
        };
        Some((slot.name.clone(), rest))
    };
    requirements.chunk_by(same).map(one).collect()
}

/// Subjects sharing one consequence as one group, in order: "A and B ×2" when
/// all are needed, else "A, B or C".
fn grouped(said: Vec<(String, String)>, all: bool) -> Vec<String> {
    let mut groups: Vec<(String, Vec<(String, usize)>)> = vec![];
    for (subject, rest) in said {
        let at = groups.iter().position(|(r, _)| *r == rest);
        let at = at.unwrap_or_else(|| {
            groups.push((rest, vec![]));
            groups.len() - 1
        });
        match groups[at].1.iter_mut().find(|(n, _)| *n == subject) {
            Some((_, count)) => *count += 1,
            None => groups[at].1.push((subject, 1)),
        }
    }
    let group = |(rest, names): (String, Vec<(String, usize)>)| {
        let name = |(name, n)| match n {
            2.. if all => format!("{name} ×{n}"),
            _ => name,
        };
        let mut names: Vec<String> = names.into_iter().map(name).collect();
        let last = names.pop().unwrap_or_default();
        let and = if all { "and" } else { "or" };
        match names.is_empty() {
            true => format!("{last}{rest}"),
            false => format!("{} {and} {last}{rest}", names.join(", ")),
        }
    };
    groups.into_iter().map(group).collect()
}
