//! "Tap" and "untap" (CR 701.26).
use super::*;

/// CR 608.2c-d, 609.3: keep the binding in scope through this step.
/// A fixed pick keeps its printed minimum. The control peel owns "you may".
pub(super) fn choose_permanents(
    cx: &mut StepCx<'_>,
    selection: &ast::ObjectRefFilter,
    chooser: PlayerExpr,
) -> Result<Ref, Failure> {
    let ast::ObjectRefFilter {
        filter,
        count,
        up_to,
        group_constraints: None,
        random: None,
    } = selection
    else {
        return Err(operand("permanent_choice", "qualified"));
    };
    if cx.choice.is_some() {
        return Err(operand("permanent_choice", "multiple"));
    }
    let set = SetExpr::battlefield(if chooser.is_you() {
        board_filter(filter, cx.context, false)?
    } else {
        named_board_filter(cx, filter)?
    });
    let (minimum, maximum) = if let Some(n) = crate::operands::fixed_count(count)
        .filter(|n| *n > 0)
        .map(i64::from)
    {
        (
            Amount::fixed(if *up_to == Some(true) { 0 } else { n }),
            Amount::fixed(n),
        )
    } else {
        return Err(operand("permanent_choice", "count"));
    };
    bind(
        cx,
        chooser,
        kir::ChoiceDomain::Objects {
            set,
            minimum,
            maximum,
        },
    )
}

fn bind(
    cx: &mut StepCx<'_>,
    chooser: PlayerExpr,
    domain: kir::ChoiceDomain,
) -> Result<Ref, Failure> {
    let id = cx.vars.bind().hold();
    cx.choice = Some((id, chooser, domain));
    Ok(Ref::BoundVar { id })
}

/// CR 107.3f: a single optional tap defines X for its following condition.
pub(crate) fn tap_x(ability: &ast::Ability) -> Option<String> {
    let effects = match ability {
        ast::Ability::Triggered(a) => &a.effects,
        ast::Ability::Spell(a) => &a.effects,
        _ => return None,
    };
    let (at, [choose, read]) = effects.windows(2).enumerate().find(|(_, pair)| {
        matches!(pair[0].steps.as_slice(), [ast::Effect::Variant105(e)] if e.optional.is_some()
            && e.effect == ast::EffectVariant105Effect::Tap
            && matches!(&*e.what, ast::ObjectRef::Filter(f) if matches!(*f.count, ast::Amount::X(_))))
    })? else {return None};
    (choose.bindings.is_none()
        && read.bindings.is_none()
        && matches!(read.condition.as_deref(), Some(ast::Condition::YouDo(_)))
        && effects
            .iter()
            .enumerate()
            .all(|(i, sentence)| i == at || i == at + 1 || !sentence.steps.iter().any(reads_x)))
    .then(|| format!("/effects/{at}/steps/0"))
}

/// CR 608.2h: every X reader joins the tap at the account's step address.
pub(super) fn result_x(cx: &mut StepCx<'_>, step: &ast::Effect) -> Result<Option<Amount>, Failure> {
    use crate::resolution::{RefEntry, ResolvedRef, StepResultRole};
    let mut result = None;
    step.visit_operands(|_, node| {
        if let ast::AbilityNode::Amount(x @ ast::Amount::X(_)) = node
            && let Some(references::Resolved {
                entry: RefEntry::Ref(row),
            }) = references::amount(x)
            && let ResolvedRef::StepResult(from) = *row.r#ref
            && from.role == StepResultRole::Quantity
            && from.step.starts_with("/effects/")
        {
            result = Some(from);
        }
    });
    let Some(from) = result else { return Ok(None) };
    let found = card_result::result_producer(cx, &from.step, from.role)
        .filter(|found| found.node.tap_choice().is_some())
        .ok_or_else(|| operand("tap", "x_scope"))?;
    let (index, step) = (found.index, found.step()?);
    if !card_result::claim(cx, index) {
        return Err(operand("tap", "multiple_results"));
    }
    Ok(Some(Amount::Var {
        of: Ref::StepResult {
            step,
            role: kir::StepRole::Amount,
        },
    }))
}

/// Tap the named or selected permanents (CR 701.26a).
pub(super) fn tap(cx: &mut StepCx<'_>, what: &ast::ObjectRef) -> Result<Instruction, Failure> {
    if let ast::ObjectRef::Filter(choice) = what
        && matches!(&*choice.count, ast::Amount::Chosen(_) | ast::Amount::X(_))
    {
        let filter = &choice.filter;
        let free = match &*choice.count {
            ast::Amount::Chosen(n) => n.minimum == 0 && n.maximum.is_none(),
            ast::Amount::X(_) => matches!(references::amount(&choice.count).map(|r| r.entry),
                Some(crate::resolution::RefEntry::Ref(row)) if matches!(&*row.r#ref,
                    crate::resolution::ResolvedRef::StepResult(from) if row.path == format!("{}/what/count", from.step))),
            _ => false,
        };
        if !free
            || cx.choice.is_some()
            || choice.random.is_some()
            || choice.group_constraints.is_some()
            || choice.up_to.is_some()
            || filter.control != Some(ast::ObjectFilterControl::You)
            || !filter
                .status
                .iter()
                .flatten()
                .any(|status| status == "untapped")
        {
            return Err(operand("permanent_choice", "count"));
        }
        let set = SetExpr::battlefield(board_filter(filter, cx.context, false)?);
        let pool = bind(
            cx,
            PlayerExpr::you(cx.context),
            kir::ChoiceDomain::Objects {
                maximum: Amount::Count { set: set.clone() },
                minimum: Amount::fixed(0),
                set,
            },
        )?;
        return Ok(cx.act(Verb::Tap {
            what: SetExpr::Pool { pool },
        }));
    }
    if is_set(what) {
        let what = referent::board_set(cx, what)?;
        return Ok(cx.act(Verb::Tap { what }));
    }
    if crate::references::names_source(what) && cx.context != Context::Spell {
        return Ok(cx.act(Verb::Tap {
            what: SetExpr::source(),
        }));
    }
    if let Some(object) = attached_host(cx, what, TargetRequirement::Permanent)? {
        return Ok(cx.act(Verb::Tap {
            what: SetExpr::One { object },
        }));
    }
    if let Some(what) = referent::target_group(cx, what)? {
        return Ok(cx.act(Verb::Tap { what }));
    }
    if let Some(what) = card_result::continuous_result(cx, what)? {
        return Ok(cx.act(Verb::Tap { what }));
    }
    if let Some(what) = card_result::acted_selection(cx, what)? {
        return Ok(cx.act(Verb::Tap { what }));
    }
    if let Some(count) = cx.bind_optional_target_group(what)? {
        return Ok(cx.act(Verb::Tap {
            what: SetExpr::Targets {
                slots: (0..count).collect(),
            },
        }));
    }
    let what = match referent::pronoun(cx, what)? {
        Some(set) => set,
        None => printed_set(cx, what, TargetRequirement::Permanent)?,
    };
    Ok(cx.act(Verb::Tap { what }))
}

/// Untap the named or selected permanents (CR 701.26b).
pub(super) fn untap(cx: &mut StepCx<'_>, what: &ast::ObjectRef) -> Result<Instruction, Failure> {
    if is_set(what) {
        let what = referent::board_set(cx, what)?;
        return Ok(cx.act(Verb::Untap { what }));
    }
    if crate::references::names_source(what) && cx.context != Context::Spell {
        return Ok(cx.act(Verb::Untap {
            what: SetExpr::source(),
        }));
    }
    if let Some(object) = attached_host(cx, what, TargetRequirement::Permanent)? {
        return Ok(cx.act(Verb::Untap {
            what: SetExpr::One { object },
        }));
    }
    if let Some(what) = referent::target_group(cx, what)? {
        return Ok(cx.act(Verb::Untap { what }));
    }
    if let Some(what) = card_result::battlefield_result(cx, what)? {
        return Ok(cx.act(Verb::Untap { what }));
    }
    if let Some(what) = card_result::continuous_result(cx, what)? {
        return Ok(cx.act(Verb::Untap { what }));
    }
    if let Some(what) = card_result::acted_selection(cx, what)? {
        return Ok(cx.act(Verb::Untap { what }));
    }
    if let Some(count) = cx.bind_optional_target_group(what)? {
        return Ok(cx.act(Verb::Untap {
            what: SetExpr::Targets {
                slots: (0..count).collect(),
            },
        }));
    }
    let what = match referent::pronoun(cx, what)? {
        Some(set) => set,
        None => printed_set(cx, what, TargetRequirement::Permanent)?,
    };
    Ok(cx.act(Verb::Untap { what }))
}

/// CR 508.3a, 608.2h: tap status for the declaring opponent's live set.
pub(super) fn attacking_opponent_untap(
    cx: &mut StepCx<'_>,
    step: &ast::EffectVariant105,
) -> Result<Instruction, Failure> {
    let role = kir::EventPlayerRole::AttackingOpponent;
    let reject = || operand("untap_player", "attacking_opponent_nonland_set");
    let who = step.who.as_deref().ok_or_else(reject)?;
    let player = pilot_player(cx, who)?;
    if player != PlayerExpr::event(role) {
        return Err(reject());
    }
    let ast::ObjectRef::All(group) = &*step.what else {
        return Err(reject());
    };
    let mut filter = (*group.filter).clone();
    if !matches!(
        filter.controlled_by.take().as_deref(),
        Some(ast::PlayerRef::They(_))
    ) || filter.cls != Some(ast::ObjectFilterCls::Permanent)
        || filter
            .non_types
            .as_deref()
            .is_none_or(|types| types != ["land"])
        || present_fields(&filter).len() != 2
    {
        return Err(reject());
    }
    let what = pilot_board_set(cx, &step.what, Some(&player))?;
    Ok(cx.act(Verb::Untap { what }))
}
