//! CR 115.1, 608.2d, 701.3: printed targets are announced independently.
//! An indefinite attachment is chosen only as the instruction resolves.
use super::*;

fn permanent(cx: &mut StepCx<'_>, object: &ast::ObjectRef) -> Result<Ref, Failure> {
    match object {
        ast::ObjectRef::Target(_) => pilot_object(cx, object),
        ast::ObjectRef::This(_) | ast::ObjectRef::SelfObject(_)
            if crate::references::names_source(object) && cx.context != Context::Spell =>
        {
            Ok(Ref::Source)
        }
        ast::ObjectRef::It(_) | ast::ObjectRef::That(_) => referent::permanent(cx, object),
        _ => Err(step("attach", "permanent")),
    }
}

pub(super) fn lower(cx: &mut StepCx<'_>, e: &ast::EffectAttach) -> Result<Instruction, Failure> {
    let ast::AmountCounterCountOn::ObjectRef(host) = &*e.to else {
        return Err(step("attach", "player_host"));
    };
    if !matches!(e.who.as_deref(), Some(ast::PlayerRef::You(_))) {
        return Err(step("attach", "actor"));
    }
    let ast::ObjectRef::Filter(choice) = &*e.what else {
        let what = permanent(cx, &e.what)?;
        return Ok(Instruction::Kernel {
            source_block: cx.source_block,
            node: attach(cx, what, host)?,
        });
    };
    if crate::operands::fixed_count(&choice.count) != Some(1)
        || choice.up_to.is_some()
        || choice.random.is_some()
        || choice.group_constraints.is_some()
        || !matches!(choice.filter.subtypes.as_deref(), Some([kind]) if kind == "Equipment")
    {
        return Err(step("attach", "choice"));
    }
    let set = SetExpr::battlefield(crate::operands::board_filter(
        &choice.filter,
        cx.context,
        false,
    )?);
    let bound = cx.vars.bind();
    let var = bound.id();
    let what = Ref::BoundVar { id: var };
    let body = attach(cx, what, host)?;
    Ok(Instruction::Kernel {
        source_block: cx.source_block,
        node: kir::Node::Choose {
            var,
            chooser: kir::ChoiceBy::decision(PlayerExpr::you(cx.context)),
            domain: kir::ChoiceDomain::Objects {
                set,
                minimum: kir::Amount::fixed(1),
                maximum: kir::Amount::fixed(1),
            },
            body: Box::new(body),
        },
    })
}

/// CR 608.2c: both a named and a chosen attachment can refer to
/// the previous instruction's token as their host.
fn attach(cx: &mut StepCx<'_>, what: Ref, host: &ast::ObjectRef) -> Result<kir::Node, Failure> {
    Ok(match card_result::step_result(cx, host)? {
        Some((
            SetExpr::Pool {
                pool: Ref::StepResult { step, .. },
            },
            _,
        )) if matches!(
            cx.program.instructions.last().and_then(Instruction::verb),
            Some(Verb::CreateTokens { .. })
        ) =>
        {
            attach_to_result(what, cx.vars.bind().id(), step)
        }
        Some(_) => return Err(step("attach", "host_result")),
        None => kir::Node::Do(Verb::Attach {
            what,
            to: permanent(cx, host)?,
        }),
    })
}

/// CR 301.5c, 603.3a: the Equipment's current controller chooses the
/// host if a replacement multiplied the earlier step's token.
pub(crate) fn attach_to_result(what: Ref, var: u32, step: u32) -> kir::Node {
    kir::Node::Choose {
        var,
        chooser: kir::ChoiceBy::decision(PlayerExpr::ControllerOf { object: what }),
        domain: kir::ChoiceDomain::Objects {
            set: SetExpr::LiveResult {
                step,
                zone: kir::ResultZone::Battlefield,
                filter: kir::Pred::default(),
            },
            minimum: kir::Amount::fixed(1),
            maximum: kir::Amount::fixed(1),
        },
        body: Box::new(kir::Node::Do(Verb::Attach {
            what,
            to: Ref::BoundVar { id: var },
        })),
    }
}
