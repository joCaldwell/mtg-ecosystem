//! "You choose a [filter] card from it": a choice among the cards an
//! earlier inspection of the block showed of a whole hand (CR 402.3,
//! 608.2d, 701.20a, 701.20e). It lowers to a [`kir::Node::Choose`] over
//! those cards with an empty body; the block's inspection fold gives it the
//! following instructions that read the chosen cards
//! (`compose::inspection`). "Up to N" and "you may choose" lower to a
//! minimum of zero, carried by the choice itself (CR 608.2d), so no
//! `Optional` records a decision. Any other chooser, pool or quantity
//! rejects under `verb:choose-object:<detail>`.
//!
//! Pinned Comprehensive Rules 2026-11-06:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

fn reject(detail: &str) -> Failure {
    step("choose-object", detail)
}

pub(super) fn lower(cx: &mut StepCx<'_>, s: &ast::Effect) -> Result<Instruction, Failure> {
    uncounted(cx)?;
    let ast::Effect::ChooseObject(choice) = s else {
        return Err(reject("unlowered"));
    };
    // A secret choice is hidden until revealed; the public choice never
    // stands in for it.
    if choice.secret.is_some() {
        return Err(reject("hidden-choice"));
    }
    reads_only(s, &["who", "what", "optional"])?;
    if !matches!(choice.who.as_ref(), ast::PlayerRef::You(_)) {
        return Err(reject("chooser"));
    }
    let ast::AmountCounterCountOn::ObjectRef(what) = choice.what.as_ref() else {
        return Err(reject("object"));
    };
    let ast::ObjectRef::Filter(selection) = what.as_ref() else {
        return Err(reject("object"));
    };
    let ast::ObjectRefFilter {
        filter,
        count,
        up_to,
        group_constraints: None,
        random: None,
    } = selection.as_ref()
    else {
        return Err(reject("selection"));
    };
    // The account records "it" by its printed node, so the pool is read
    // before the filter is copied without it.
    let pool = filter.from_among.as_deref().ok_or_else(|| reject("pool"))?;
    let Some((pool, owner)) = crate::references::hand_inspection(pool) else {
        return Err(reject("pool"));
    };
    let mut filter = (**filter).clone();
    filter.from_among = None;
    let ast::Amount::Fixed(count) = count.as_ref() else {
        return Err(reject("count"));
    };
    let maximum = count.value;
    if maximum < 1 {
        return Err(reject("count"));
    }
    let minimum = if *up_to == Some(true) || choice.optional.is_some() {
        0
    } else {
        maximum
    };
    let filter = crate::operands::lower_card_filter(&filter)?;
    let var = cx.vars.bind().hold();
    crate::references::inspected(s, var, owner, false);
    Ok(Instruction::Kernel {
        node: kir::Node::Choose {
            var,
            chooser: kir::ChoiceBy::decision(PlayerExpr::you(cx.context)),
            domain: kir::ChoiceDomain::Objects {
                set: SetExpr::Revealed {
                    var: pool,
                    filter,
                    except: None,
                },
                minimum: kir::Amount::fixed(minimum),
                maximum: kir::Amount::fixed(maximum),
            },
            body: Box::new(kir::Node::Seq(vec![])),
        },
        source_block: cx.source_block,
    })
}
