//! CR 705.1-705.2: a bare flip, a flip until loss, or printed outcomes. The controller
//! flips one coin; a won/lost outcome makes the flip a called one (CR
//! 705.2: only the flipper wins or loses it), a heads/tails outcome an
//! uncalled one. It lowers to one [`kir::Node::Choose`] settled by the
//! match's seeded sampler ([`kir::ChoiceBy::Random`]) over
//! [`kir::ValueDomain::Coin`], whose body runs each printed outcome under
//! an `If` on the bound result (1 = won or heads, 0 = lost or tails).
//!
//! Each outcome lowers as its own sentences into a program of its own. An
//! outcome that announces a target (CR 601.2c) or changes anything but
//! instructions, trailing steps after branches, another flipper, count or
//! printed field, mixed called and uncalled outcomes and a repeated outcome
//! reject under `verb:flip-coin:<detail>`.
//!
//! Pinned Comprehensive Rules 2026-11-06:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

fn reject(detail: &str) -> Failure {
    step("flip-coin", detail)
}

/// The flip at `s` and its outcomes lowered
/// through `branch` while the coin's variable is bound.
pub(super) fn lower(
    cx: &mut StepCx<'_>,
    s: &ast::Effect,
    last: bool,
    mut branch: impl FnMut(
        &mut SpellProgram,
        &mut BTreeMap<String, u32>,
        &[ast::Sentence],
    ) -> Result<(), Failure>,
) -> Result<Instruction, Failure> {
    let ast::Effect::FlipCoin(flip) = s else {
        return Err(reject("unlowered"));
    };
    reads_only(s, &["who", "count", "until", "outcomes"])?;
    if !matches!(flip.count.as_ref(), ast::Amount::Fixed(one) if one.value == 1) {
        return Err(reject("count"));
    }
    // Later steps would read instructions the outcomes lowered on their own.
    if !last && flip.until.is_none() {
        return Err(reject("following_steps"));
    }
    let player = pilot_player(cx, &flip.who)?;
    if !player.is_you() {
        return Err(reject("flipper"));
    }
    let outcomes = flip.outcomes.as_deref().unwrap_or_default();
    if flip.until.is_some() && !outcomes.is_empty() {
        return Err(reject("until_outcomes"));
    }
    use ast::CoinFlipOutcomeResult as R;
    let called = outcomes
        .first()
        .is_none_or(|o| matches!(o.result, R::Win | R::Lose));
    let mut seen = Vec::with_capacity(outcomes.len());
    for outcome in outcomes {
        if matches!(outcome.result, R::Win | R::Lose) != called {
            return Err(reject("mixed_outcomes"));
        }
        if seen.contains(&outcome.result) {
            return Err(reject("repeated_outcome"));
        }
        seen.push(outcome.result);
    }
    let coin = cx.vars.bind();
    let var = coin.id();
    let mut branches = Vec::with_capacity(outcomes.len());
    for outcome in outcomes {
        let then = self::outcome(cx, &mut branch, &outcome.effects, reject)?;
        let value = i64::from(matches!(outcome.result, R::Win | R::Heads));
        branches.push(kir::Node::If {
            condition: kir::Cond::Compare {
                left: Amount::Var {
                    of: Ref::BoundVar { id: var },
                },
                cmp: kir::Cmp::Exactly,
                right: Amount::fixed(value),
            },
            then: Box::new(then),
            otherwise: None,
        });
    }
    drop(coin);
    let body = if branches.len() == 1 {
        branches.pop().expect("one branch")
    } else {
        kir::Node::Seq(branches)
    };
    let choice = kir::Node::Choose {
        var,
        chooser: kir::ChoiceBy::Random { player },
        domain: kir::ChoiceDomain::Value {
            kind: kir::ValueDomain::Coin { called },
        },
        body: Box::new(body),
        keep: None,
    };
    // CR 705.2: test the result of this pass, including the final loss.
    let node = if flip.until.is_some() {
        let id = cx.free_name();
        kir::Node::Repeat {
            body: Box::new(kir::Node::Seq(vec![choice.keep(id)])),
            again: kir::Cond::Compare {
                left: Amount::Var {
                    of: Ref::kept(id, kir::StepRole::Amount),
                },
                cmp: kir::Cmp::Exactly,
                right: Amount::fixed(1),
            },
            more: None,
        }
    } else {
        choice
    };
    Ok(Instruction::Kernel {
        source_block: cx.source_block,
        node,
    })
}

/// CR 608.2c: “for each flip you won” refers to this immediately preceding run.
pub(super) fn wins(
    cx: &mut StepCx<'_>,
    count: &ast::AmountVariantCoinFlip,
) -> Result<Amount, Failure> {
    let instructions = &cx.program.instructions;
    let from = instructions
        .len()
        .checked_sub(1)
        .ok_or_else(|| reject("missing_repeat"))?;
    if count.scope != ast::AmountVariantLifeChangeScope::Contextual
        || !matches!(count.who.as_ref(), ast::PlayerRef::You(_))
        || from < cx.floor.instructions
        || !matches!(&instructions[from], Instruction::Kernel { node, source_block }
            if *source_block == cx.source_block && node.unnamed().repeated_flipper().is_some())
    {
        return Err(reject("win_scope"));
    }
    let id = card_result::keep(cx, from);
    Ok(Amount::Var {
        of: Ref::kept(id, kir::StepRole::Amount),
    })
}

/// One printed outcome of a random instruction (a coin's side, a die
/// table's row), lowered through `branch` as sentences of its own: only
/// instructions, at least one.
pub(super) fn outcome(
    cx: &mut StepCx<'_>,
    branch: &mut impl FnMut(
        &mut SpellProgram,
        &mut BTreeMap<String, u32>,
        &[ast::Sentence],
    ) -> Result<(), Failure>,
    effects: &[ast::Sentence],
    reject: fn(&str) -> Failure,
) -> Result<kir::Node, Failure> {
    // CR 601.2c, 608.2c: an outcome may read what the program targets and what
    // its earlier instructions did, and announces nothing.
    let from = cx.program.instructions.len();
    let announced = (cx.program.targets.clone(), cx.program.division.clone());
    branch(cx.program, cx.slots, effects)?;
    let own: Vec<_> = cx.program.instructions.drain(from..).collect();
    references::enclosed(from);
    // CR 608.2c: each outcome's names stay clear of the program's and of the
    // other outcomes'.
    cx.vars
        .names
        .reserve(crate::compose::names::nodes(&cx.program.instructions));
    cx.vars.names.reserve(crate::compose::names::nodes(&own));
    if announced != (cx.program.targets.clone(), cx.program.division.clone()) {
        return Err(reject("outcome_program"));
    }
    let mut nodes: Vec<kir::Node> = (own.into_iter())
        .map(|Instruction::Kernel { node, .. }| node)
        .collect();
    match nodes.len() {
        0 => Err(reject("empty_outcome")),
        1 => Ok(nodes.pop().expect("one node")),
        _ => Ok(kir::Node::Seq(nodes)),
    }
}
