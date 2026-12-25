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
        // CR 608.2d: "attach it to a creature you control".
        ast::ObjectRef::Filter(choice)
            if crate::operands::fixed_count(&choice.count) == Some(1) && choice.up_to.is_none() =>
        {
            choose_permanents(cx, choice, PlayerExpr::you(cx.context), false)
        }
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
    let what = if let ast::ObjectRef::Filter(choice) = &*e.what {
        if crate::operands::fixed_count(&choice.count) != Some(1)
            || choice.up_to.is_some()
            || !matches!(choice.filter.subtypes.as_deref(), Some([kind]) if kind == "Equipment")
        {
            return Err(step("attach", "choice"));
        }
        choose_permanents(cx, choice, PlayerExpr::you(cx.context), false)?
    } else {
        permanent(cx, &e.what)?
    };
    Ok(Instruction::Kernel {
        source_block: cx.source_block,
        node: attach(cx, what, host)?,
    })
}

/// CR 301.5e, 303.4i: the permanent an entry names as the entrant's host.
/// One of several is chosen as the instruction resolves.
pub(super) fn entry_host(cx: &mut StepCx<'_>, host: &ast::ObjectRef) -> Result<SetExpr, Failure> {
    if let Some(found) = named::live(cx, host)? {
        return Ok(found);
    }
    if let Some(object) = attached_host(cx, host, TargetRequirement::Permanent)? {
        return Ok(SetExpr::One { object });
    }
    Ok(match host {
        ast::ObjectRef::Filter(choice)
            if crate::operands::fixed_count(&choice.count) == Some(1) && choice.up_to.is_none() =>
        {
            let pool = choose_permanents(cx, choice, PlayerExpr::you(cx.context), false)?;
            SetExpr::Pool { pool }
        }
        _ => SetExpr::One {
            object: permanent(cx, host)?,
        },
    })
}

/// CR 608.2c: both a named and a chosen attachment can refer to the
/// permanent of an earlier step as their host.
fn attach(cx: &mut StepCx<'_>, what: Ref, host: &ast::ObjectRef) -> Result<kir::Node, Failure> {
    Ok(match named::live(cx, host)? {
        Some(hosts) if hosts.kept_id().is_some() => {
            attach_to_result(what, cx.vars.bind().id(), hosts)
        }
        _ => kir::Node::Do(Verb::Attach {
            what,
            to: permanent(cx, host)?,
        }),
    })
}

/// CR 301.5c, 603.3a: the Equipment's current controller chooses the
/// host if a replacement multiplied the tokens of the step that made `hosts`.
pub(crate) fn attach_to_result(what: Ref, var: u32, hosts: SetExpr) -> kir::Node {
    kir::Node::Choose {
        var,
        chooser: kir::ChoiceBy::decision(PlayerExpr::ControllerOf { object: what }),
        domain: kir::ChoiceDomain::Objects {
            set: hosts,
            minimum: kir::Amount::fixed(1),
            maximum: kir::Amount::fixed(1),
            together: None,
        },
        body: Box::new(kir::Node::Do(Verb::Attach {
            what,
            to: Ref::BoundVar { id: var },
        })),
        keep: None,
    }
}
