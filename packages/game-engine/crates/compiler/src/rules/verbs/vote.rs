//! CR 701.38a-b: "starting with you, each player votes for <word> or
//! <word>" and the instructions after it that read its tally. It lowers to
//! one [`kir::Node::Choose`] by a voting [`kir::ChoiceBy::Each`] over
//! [`kir::ChoiceDomain::Words`]; every later sentence of the block lowers
//! inside it, so "for each <word> vote" ([`kir::Amount::Votes`]) and "if
//! <word> gets more votes [or the vote is tied]" read the finished vote.
//! "Gets more votes" is a strict majority: at least one vote more than the
//! other word.
//!
//! A vote for objects binds those with the most votes, ties included.
//!
//! A vote another player starts, a secret vote, extra or repeated votes, a
//! vote for players, a "most" result, a result among more than two words and a
//! reader the vote does not enclose reject under `verb:vote:<detail>`.
//!
//! Pinned Comprehensive Rules 2026-11-06:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

fn reject(detail: &str) -> Failure {
    step("vote", detail)
}

/// The vote at `s`, the last step of its sentence, and `rest`, the block's
/// later sentences, lowered through `branch` while the vote is bound.
pub(super) fn lower(
    cx: &mut StepCx<'_>,
    s: &ast::Effect,
    rest: &[ast::Sentence],
    mut branch: impl FnMut(
        &mut SpellProgram,
        &mut BTreeMap<String, u32>,
        &[ast::Sentence],
    ) -> Result<(), Failure>,
) -> Result<Instruction, Failure> {
    let ast::Effect::Vote(vote) = s else {
        return Err(reject("unlowered"));
    };
    let ast::EffectVote {
        optional,
        decided_by,
        starting_with,
        for_each,
        for_each_beyond,
        for_each_vote,
        duration,
        starting,
        secret,
        choices,
    } = &**vote;
    // CR 701.38a: every vote here is cast openly, once per player.
    if secret.is_some() {
        return Err(reject("secret"));
    }
    if for_each_vote.is_some() {
        return Err(reject("for_each_vote"));
    }
    if decided_by.is_some() {
        return Err(reject("decided_by"));
    }
    if optional.is_some()
        || starting_with.is_some()
        || for_each.is_some()
        || for_each_beyond.is_some()
        || duration.is_some()
    {
        return Err(reject("shape"));
    }
    let Some(starting) = starting else {
        return Err(reject("starting"));
    };
    let player = pilot_player(cx, starting)?;
    if !player.is_you() {
        return Err(reject("starting_player"));
    }
    if rest.is_empty() {
        return Err(reject("unread"));
    }
    let words = match &**choices {
        ast::VoteChoices::Named(named) => named.names.clone(),
        ast::VoteChoices::Objects(things) => {
            return for_objects(cx, s, &things.filter, player, |cx| {
                coin::outcome(cx, &mut branch, rest, reject)
            });
        }
        ast::VoteChoices::Players(_) => return Err(reject("player_votes")),
    };
    if words.len() < 2 {
        return Err(reject("word_count"));
    }
    if words.iter().any(String::is_empty)
        || words.iter().collect::<BTreeSet<_>>().len() != words.len()
    {
        return Err(reject("words"));
    }
    let vote = cx.vars.bind();
    let member = cx.vars.bind().id();
    let var = vote.id();
    let chosen =
        crate::operands::open_choice(var, crate::operands::Named::Votes(words.clone()), false);
    let body = guarded(cx, &mut branch, rest, reject, |_, condition, kind| {
        result(var, &words, condition, kind)
    })?;
    drop(chosen);
    drop(vote);
    Ok(Instruction::Kernel {
        source_block: cx.source_block,
        node: kir::Node::Choose {
            var,
            chooser: kir::ChoiceBy::Each {
                member,
                players: PlayerExpr::EachPlayer,
                decider: None,
                start: Some(player),
                vote: true,
                secret: false,
            },
            domain: kir::ChoiceDomain::Words { words },
            body: Box::new(body),
            keep: None,
        },
    })
}

/// The sentences `rest` inside a choice's body, each conditional one under
/// what `test` makes of its condition.
pub(super) fn guarded(
    cx: &mut StepCx<'_>,
    branch: &mut impl FnMut(
        &mut SpellProgram,
        &mut BTreeMap<String, u32>,
        &[ast::Sentence],
    ) -> Result<(), Failure>,
    rest: &[ast::Sentence],
    reject: fn(&str) -> Failure,
    test: impl Fn(
        &mut StepCx<'_>,
        &ast::Condition,
        Option<ast::SentenceConditionKind>,
    ) -> Result<kir::Cond, Failure>,
) -> Result<kir::Node, Failure> {
    let mut nodes = Vec::new();
    let mut at = 0;
    while at < rest.len() {
        let sentence = &rest[at];
        if let Some(condition) = sentence.condition.as_deref() {
            let condition = test(cx, condition, sentence.condition_kind)?;
            // The condition is the choice's, so its sentence lowers without it.
            let stripped = crate::references::copied_sentences(
                &rest[at..=at],
                vec![ast::Sentence {
                    condition: None,
                    condition_kind: None,
                    condition_position: None,
                    ..sentence.clone()
                }],
            );
            let then = super::coin::outcome(cx, branch, &stripped, reject)?;
            nodes.push(kir::Node::If {
                condition,
                then: Box::new(then),
                otherwise: None,
            });
            at += 1;
        } else {
            let end = rest[at..]
                .iter()
                .position(|sentence| sentence.condition.is_some())
                .map_or(rest.len(), |offset| at + offset);
            match super::coin::outcome(cx, branch, &rest[at..end], reject)? {
                kir::Node::Seq(run) => nodes.extend(run),
                node => nodes.push(node),
            }
            at = end;
        }
    }
    Ok(if nodes.len() == 1 {
        nodes.pop().expect("one node")
    } else {
        kir::Node::Seq(nodes)
    })
}

/// CR 701.38b: "each player votes for a [thing]", and what is done to the
/// things with the most votes or tied for most.
fn for_objects(
    cx: &mut StepCx<'_>,
    s: &ast::Effect,
    filter: &ast::ObjectFilter,
    start: PlayerExpr,
    rest: impl FnOnce(&mut StepCx<'_>) -> Result<kir::Node, Failure>,
) -> Result<Instruction, Failure> {
    let set = choose_object::public_pool(cx, filter)?.ok_or_else(|| reject("pool"))?;
    let (voted, member) = (cx.vars.bind(), cx.vars.bind());
    let leaders = crate::operands::Named::Objects(crate::operands::ChosenObjects {
        rest: Some(set.clone()),
        step: crate::references::step_path(s),
        ..Default::default()
    });
    let scope = crate::operands::open_choice(voted.id(), leaders, false);
    let body = rest(cx)?;
    if !scope.read() {
        return Err(reject("unread"));
    }
    Ok(Instruction::Kernel {
        source_block: cx.source_block,
        node: kir::Node::Choose {
            var: voted.id(),
            chooser: kir::ChoiceBy::Each {
                member: member.id(),
                players: PlayerExpr::EachPlayer,
                decider: None,
                start: Some(start),
                vote: true,
                secret: false,
            },
            domain: kir::ChoiceDomain::Objects {
                set,
                minimum: Amount::fixed(1),
                maximum: Amount::fixed(1),
                together: None,
            },
            body: Box::new(body),
            keep: None,
        },
    })
}

/// CR 701.38a: "if <word> gets more votes [or the vote is tied]" of a vote
/// between two words.
fn result(
    var: u32,
    words: &[String],
    condition: &ast::Condition,
    kind: Option<ast::SentenceConditionKind>,
) -> Result<kir::Cond, Failure> {
    let ast::Condition::VoteResult(result) = condition else {
        return Err(reject("condition"));
    };
    if kind != Some(ast::SentenceConditionKind::If) {
        return Err(reject("condition_kind"));
    }
    if words.len() != 2 {
        return Err(reject("result:word_count"));
    }
    let word = words
        .iter()
        .position(|word| *word == result.choice)
        .ok_or_else(|| reject("unknown_word"))?;
    let tally = |word: usize| Amount::Votes {
        var,
        word: word as u32,
    };
    let other = tally(1 - word);
    let right = match result.result {
        ast::ConditionVoteResultResult::More => Amount::Sum {
            terms: vec![other, Amount::fixed(1)],
        },
        ast::ConditionVoteResultResult::MoreOrTied => other,
        ast::ConditionVoteResultResult::Most | ast::ConditionVoteResultResult::MostOrTied => {
            return Err(reject("result:most"));
        }
    };
    Ok(kir::Cond::Compare {
        left: tally(word),
        cmp: kir::Cmp::AtLeast,
        right,
    })
}
