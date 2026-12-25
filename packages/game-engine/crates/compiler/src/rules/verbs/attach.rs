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
        if !matches!(choice.filter.subtypes.as_deref(), Some([kind]) if kind == "Equipment") {
            return Err(step("attach", "choice"));
        }
        // CR 107.1c: "any number of Equipment you control".
        let any = matches!(&*choice.count, ast::Amount::Chosen(n)
            if n.minimum == 0 && n.maximum.is_none());
        if !any
            && (crate::operands::fixed_count(&choice.count) != Some(1) || choice.up_to.is_some())
        {
            return Err(step("attach", "choice"));
        }
        SetExpr::Pool {
            pool: choose_permanents(cx, choice, PlayerExpr::you(cx.context), any)?,
        }
    } else if crate::references::grantor(&e.what) {
        SetExpr::One {
            object: pilot_object(cx, &e.what)?,
        }
    } else {
        named::acts_on(cx, &e.what, TargetRequirement::Permanent)?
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
/// permanent of an earlier step as their host, or to one chosen now.
fn attach(cx: &mut StepCx<'_>, what: SetExpr, host: &ast::ObjectRef) -> Result<kir::Node, Failure> {
    if let Some(hosts) = named::live(cx, host)?
        && hosts.kept_id().is_some()
    {
        return match what {
            SetExpr::One { object } | SetExpr::Pool { pool: object } => {
                Ok(attach_to_result(object, cx.vars.bind().id(), hosts))
            }
            _ => Err(step("attach", "several_to_result")),
        };
    }
    let to = permanent(cx, host)?;
    Ok(kir::Node::Do(Verb::Attach { what, to }))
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
            what: match what {
                Ref::BoundVar { .. } => SetExpr::Pool { pool: what },
                object => SetExpr::One { object },
            },
            to: Ref::BoundVar { id: var },
        })),
        keep: None,
    }
}

/// CR 701.3d: "unattach all Equipment from target creature" acts on what is
/// attached to that creature.
pub(super) fn unattach(
    cx: &mut StepCx<'_>,
    e: &ast::EffectUnattach,
) -> Result<Instruction, Failure> {
    if !matches!(e.who.as_deref(), None | Some(ast::PlayerRef::You(_))) {
        return Err(step("unattach", "actor"));
    }
    let from = match e.from.as_deref() {
        None => None,
        Some(ast::DamageHistoryPredicateSourceTo::ObjectRef(host)) => Some(permanent(cx, host)?),
        Some(_) => return Err(step("unattach", "from")),
    };
    let what = match &*e.what {
        ast::ObjectRef::Filter(choice) if from.is_none() => SetExpr::Pool {
            pool: choose_permanents(cx, choice, PlayerExpr::you(cx.context), false)?,
        },
        what => named::acts_on(cx, what, TargetRequirement::Permanent)?,
    };
    let what = match (what, from) {
        (what, None) => what,
        (SetExpr::Matching { zone, mut filter }, Some(host)) => {
            filter.0.push(kir::Atom::AttachedTo { host });
            SetExpr::Matching { zone, filter }
        }
        _ => return Err(step("unattach", "from")),
    };
    Ok(cx.act(Verb::ClearStatus {
        what,
        status: kir::ClearedStatus::Attachment,
    }))
}
