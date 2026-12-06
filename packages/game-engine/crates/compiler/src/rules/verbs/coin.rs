//! CR 705.1-705.2: "flip a coin" with its printed outcomes. The controller
//! flips one coin; a won/lost outcome makes the flip a called one (CR
//! 705.2: only the flipper wins or loses it), a heads/tails outcome an
//! uncalled one. It lowers to one [`kir::Node::Choose`] settled by the
//! match's seeded sampler ([`kir::ChoiceBy::Random`]) over
//! [`kir::ValueDomain::Coin`], whose body runs each printed outcome under
//! an `If` on the bound result (1 = won or heads, 0 = lost or tails).
//!
//! Each outcome lowers as its own sentences into a program of its own. An
//! outcome that announces a target (CR 601.2c) or changes anything but
//! instructions, a flip any later step follows, another flipper, count or
//! printed field, mixed called and uncalled outcomes and a repeated outcome
//! reject under `verb:flip-coin:<detail>`.
//!
//! Pinned Comprehensive Rules 2026-09-25:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

fn reject(detail: &str) -> Failure {
    step("flip-coin", detail)
}

/// The flip at `s`, the last step of its block, and its outcomes lowered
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
    uncounted(cx)?;
    let ast::Effect::FlipCoin(flip) = s else {
        return Err(reject("unlowered"));
    };
    reads_only(s, &["who", "count", "outcomes"])?;
    if !matches!(flip.count.as_ref(), ast::Amount::Fixed(one) if one.value == 1) {
        return Err(reject("count"));
    }
    // Later steps would read instructions the outcomes lowered on their own.
    if !last {
        return Err(reject("following_steps"));
    }
    let player = pilot_player(cx, &flip.who)?;
    if !player.is_you() {
        return Err(reject("flipper"));
    }
    let outcomes = flip.outcomes.as_deref().unwrap_or_default();
    if outcomes.is_empty() {
        return Err(reject("outcomes"));
    }
    use ast::CoinFlipOutcomeResult as R;
    let called = matches!(outcomes[0].result, R::Win | R::Lose);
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
    Ok(Instruction::Kernel {
        source_block: cx.source_block,
        node: kir::Node::Choose {
            var,
            chooser: kir::ChoiceBy::Random { player },
            domain: kir::ChoiceDomain::Value {
                kind: kir::ValueDomain::Coin { called },
            },
            body: Box::new(body),
        },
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
    let timing = cx.program.timing;
    let mut program = SpellProgram::instructions(timing);
    branch(&mut program, cx.slots, effects)?;
    let instructions = std::mem::take(&mut program.instructions);
    if program != SpellProgram::instructions(timing) {
        return Err(reject("outcome_program"));
    }
    let mut nodes: Vec<kir::Node> = instructions
        .into_iter()
        .map(|Instruction::Kernel { node, .. }| node)
        .collect();
    match nodes.len() {
        0 => Err(reject("empty_outcome")),
        1 => Ok(nodes.pop().expect("one node")),
        _ => Ok(kir::Node::Seq(nodes)),
    }
}
