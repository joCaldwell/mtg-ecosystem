//! CR 701.19: create a replacement effect on one exact permanent.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

pub(super) fn lower(cx: &mut StepCx<'_>, what: &ast::ObjectRef) -> Result<Instruction, Failure> {
    let object = match what {
        // CR 701.19a: any permanent regenerates; the runtime shields the
        // source while it is on the battlefield (`replacement::installed`).
        ast::ObjectRef::SelfObject(_) | ast::ObjectRef::This(_)
            if crate::references::names_source(what) && cx.context != Context::Spell =>
        {
            kir::Ref::Source
        }
        ast::ObjectRef::Variant29(_) | ast::ObjectRef::Fortified(_) => {
            attached_host(cx, what, TargetRequirement::Permanent)?.expect("an attached host")
        }
        ast::ObjectRef::Target(_) => kir::Ref::Target {
            slot: printed_target(cx, what, TargetRequirement::Permanent)?,
        },
        _ => return Err(step("regenerate", "unsupported recipient")),
    };
    Ok(cx.act(Verb::InstallReplacement {
        replacement: kir::Replacement {
            event: kir::ReplacedEvent::Destroy {
                object: kir::Scope::one(object),
            },
            change: kir::EventChange::Survive {
                tap: true,
                leave_combat: true,
                destroy: None,
                regeneration: true,
            },
            then: None,
            optional: false,
            uses: kir::ReplacementUses::Next,
        },
        until: kir::Until::EndOfTurn,
    }))
}
