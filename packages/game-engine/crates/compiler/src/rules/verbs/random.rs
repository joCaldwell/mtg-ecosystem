//! CR 706 "roll a dN" and CR 608.2d "choose ... at random": random
//! instructions other than a coin flip. Each lowers to one
//! [`kir::Node::Choose`] the match's seeded sampler settles
//! ([`kir::ChoiceBy::Random`]).
//!
//! - A roll binds the result of one numeric die ([`kir::ValueDomain::Die`],
//!   CR 706.1a), read as a number. A result table (CR 706.3a) runs each
//!   row under an `If` on the result; a roll without one is read by the
//!   step after it ("equal to the result", CR 706.2).
//! - A random pick binds that many battlefield objects (CR 608.2d), as
//!   many as possible, and the step after it reads "the rest" of its pool.
//!
//! Another roller, die count, planar die (CR 706.7, 901.9), optional,
//! ignored or chosen result (CR 706.2, 706.6), invalid or overlapping
//! row, a pick from another zone and an "up to" pick reject under
//! `verb:roll-dice:<detail>` or `verb:choose-random:<detail>`.
//!
//! Pinned Comprehensive Rules 2026-11-06:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

fn reject_roll(detail: &str) -> Failure {
    step("roll-dice", detail)
}

fn reject_pick(detail: &str) -> Failure {
    step("choose-random", detail)
}

/// The roller and sides of a roll's one numeric die. `table` reports
/// whether the roll may carry a result table.
pub(super) fn die(
    cx: &mut StepCx<'_>,
    s: &ast::Effect,
    table: bool,
) -> Result<(PlayerExpr, u32), Failure> {
    let ast::Effect::RollDice(roll) = s else {
        return Err(reject_roll("unlowered"));
    };
    reads_only(
        s,
        if table {
            &["who", "die", "count", "table", "adjustments"]
        } else {
            &["who", "die", "count"]
        },
    )?;
    if !matches!(roll.count.as_ref(), ast::Amount::Fixed(one) if one.value == 1) {
        return Err(reject_roll("count"));
    }
    let ast::DieSpec::Numeric(die) = roll.die.as_ref() else {
        return Err(reject_roll("planar"));
    };
    let sides = u32::try_from(die.sides)
        .ok()
        .filter(|sides| *sides >= 2)
        .ok_or_else(|| reject_roll("sides"))?;
    let player = pilot_player(cx, &roll.who)?;
    if !player.is_you() {
        return Err(reject_roll("roller"));
    }
    Ok((player, sides))
}

/// CR 706.3a: the roll at `s`, the last step of its block, with its result
/// table's rows lowered through `branch` while the die's variable is bound.
pub(super) fn table(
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
    let (player, sides) = die(cx, s, true)?;
    let ast::Effect::RollDice(roll) = s else {
        return Err(reject_roll("unlowered"));
    };
    let rows = roll.table.as_ref().map_or(&[][..], |table| &table.rows);
    if rows.is_empty() {
        return Err(reject_roll("table"));
    }
    // Later steps would read instructions the rows lowered on their own.
    if !last {
        return Err(reject_roll("following_steps"));
    }
    // CR 706.2: only a required additive count read again by this table.
    // Capture before the roll so every row sees the original cards.
    let counted = match roll.adjustments.as_deref() {
        None => None,
        Some([adjustment])
            if adjustment.operation == ast::EffectRollDiceAdjustmentsItemOperation::Add =>
        {
            let ast::Amount::Count(count) = &*adjustment.amount else {
                return Err(reject_roll("adjustment_amount"));
            };
            let path =
                crate::references::step_path(s).ok_or_else(|| reject_roll("adjustment_scope"))?;
            let id = cx
                .vars
                .named(&format!("{path}/adjustments/0/amount/of"))
                .ok_or_else(|| reject_roll("adjustment_scope"))?;
            let set = graveyard_filter(cx, &count.of, None)?
                .ok_or_else(|| reject_roll("adjustment_zone"))?;
            Some((id, set))
        }
        _ => return Err(reject_roll("adjustments")),
    };
    let die = cx.vars.bind();
    let var = die.id();
    let mut covered: Vec<(u32, u32)> = Vec::with_capacity(rows.len());
    let mut branches = Vec::with_capacity(rows.len());
    for row in rows {
        if row.label.is_some() {
            return Err(reject_roll("row_label"));
        }
        let (low, high) = faces(&row.range, sides)?;
        if covered.iter().any(|&(a, b)| low <= b && a <= high) {
            return Err(reject_roll("overlapping_rows"));
        }
        covered.push((low, high));
        let then = coin::outcome(cx, &mut branch, &row.effects, reject_roll)?;
        let result = || Amount::Var {
            of: Ref::BoundVar { id: var },
        };
        let compare = |cmp, face: u32| kir::Cond::Compare {
            left: result(),
            cmp,
            right: Amount::fixed(i64::from(face)),
        };
        let open = matches!(&*row.range, ast::DiceRange::Variant2(r) if r.range == ast::DiceRangeVariant2Range::AtLeast);
        let mut conditions = if low == high && !open {
            vec![compare(kir::Cmp::Exactly, low)]
        } else {
            let mut bounds = vec![];
            if low > 1 {
                bounds.push(compare(kir::Cmp::AtLeast, low));
            }
            if high < sides || (counted.is_some() && !open) {
                bounds.push(compare(kir::Cmp::AtMost, high));
            }
            bounds
        };
        branches.push(match conditions.len() {
            0 => then,
            1 => kir::Node::If {
                condition: conditions.pop().expect("one condition"),
                then: Box::new(then),
                otherwise: None,
            },
            _ => kir::Node::If {
                condition: kir::Cond::All { conditions },
                then: Box::new(then),
                otherwise: None,
            },
        });
    }
    drop(die);
    let body = if branches.len() == 1 {
        branches.pop().expect("one branch")
    } else {
        kir::Node::Seq(branches)
    };
    let modifier = counted.as_ref().map(|(id, _)| Amount::Count {
        set: SetExpr::Pool {
            pool: Ref::BoundVar { id: *id },
        },
    });
    let roll = kir::Node::Choose {
        var,
        chooser: kir::ChoiceBy::Random { player },
        domain: kir::ChoiceDomain::Value {
            kind: kir::ValueDomain::Die { sides, modifier },
        },
        body: Box::new(body),
    };
    Ok(Instruction::Kernel {
        source_block: cx.source_block,
        node: match counted {
            Some((var, set)) => kir::Node::BindObjects {
                var,
                set,
                body: Box::new(roll),
            },
            None => roll,
        },
    })
}

/// The faces one table row covers, within the die's 1..=sides.
fn faces(range: &ast::DiceRange, sides: u32) -> Result<(u32, u32), Failure> {
    let face = |value: i64| u32::try_from(value).map_err(|_| reject_roll("row_range"));
    let (low, high) = match range {
        ast::DiceRange::Exact(exact) => (face(exact.value)?, face(exact.value)?),
        ast::DiceRange::Closed(closed) => (face(closed.minimum)?, face(closed.maximum)?),
        ast::DiceRange::Variant2(open) => match open.range {
            ast::DiceRangeVariant2Range::AtLeast => (face(open.value)?, sides),
            ast::DiceRangeVariant2Range::AtMost => (1, face(open.value)?),
        },
        ast::DiceRange::AnyOf(_) => return Err(reject_roll("row_any_of")),
    };
    if low < 1 || low > high || high > sides {
        return Err(reject_roll("row_range"));
    }
    Ok((low, high))
}

/// CR 608.2d: "choose N [battlefield filter] at random": the chooser, the
/// fixed-count domain (as many as possible) and the pool its "the rest"
/// reads.
pub(super) fn pick(
    cx: &mut StepCx<'_>,
    s: &ast::Effect,
) -> Result<(PlayerExpr, kir::ChoiceDomain, kir::Pred), Failure> {
    let ast::Effect::ChooseRandom(pick) = s else {
        return Err(reject_pick("unlowered"));
    };
    reads_only(s, &["what"])?;
    let ast::AmountCounterCountOn::ObjectRef(what) = pick.what.as_ref() else {
        return Err(reject_pick("object"));
    };
    let ast::ObjectRef::Filter(selection) = what.as_ref() else {
        return Err(reject_pick("object"));
    };
    let ast::ObjectRefFilter {
        filter,
        count,
        up_to: None | Some(false),
        group_constraints: None,
        random: None,
    } = selection.as_ref()
    else {
        return Err(reject_pick("selection"));
    };
    let count = match count.as_ref() {
        ast::Amount::Fixed(count) if count.value >= 1 => count.value,
        _ => return Err(reject_pick("count")),
    };
    // A random card in another zone is a hidden or library pick; a
    // graveyard pick lowers with its move (`move_zone`).
    if filter.zone.is_some() || filter.from_among.is_some() {
        return Err(reject_pick("pool"));
    }
    let pool = crate::operands::board_filter(filter, cx.context, false)?;
    let count = Amount::fixed(count);
    Ok((
        PlayerExpr::you(cx.context),
        kir::ChoiceDomain::Objects {
            set: SetExpr::battlefield(pool.clone()),
            minimum: count.clone(),
            maximum: count,
        },
        pool,
    ))
}
