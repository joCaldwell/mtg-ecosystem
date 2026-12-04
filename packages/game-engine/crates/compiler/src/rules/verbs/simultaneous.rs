//! CR 115.3, 608.2b, 608.2c: one instruction can name several different
//! target occurrences. Homogeneous actions share one operand set and event.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

/// The homogeneous verb and the object operand of one group member.
fn member(step: &ast::Effect) -> Option<(&'static str, &ast::ObjectRef)> {
    use ast::EffectVariant105Effect as Tap;
    match step {
        ast::Effect::Destroy(destroy) => Some(("destroy", &destroy.what)),
        ast::Effect::Variant105(tap) => Some((
            match tap.effect {
                Tap::Tap => "tap",
                Tap::Untap => "untap",
            },
            &tap.what,
        )),
        _ => None,
    }
}

pub(super) fn lower(cx: &mut StepCx<'_>, members: &[ast::Effect]) -> Result<Instruction, Failure> {
    uncounted(cx)?;
    let unsupported_group = || step("simultaneous", "unlowered");
    let verb = members.first().and_then(member).map(|(verb, _)| verb);
    if members.len() < 2
        || members.iter().any(|effect| {
            !matches!(member(effect), Some((each, ast::ObjectRef::Target(target)))
                if Some(each) == verb && target.up_to.is_none())
        })
    {
        return Err(unsupported_group());
    }
    let mut slots = Vec::with_capacity(members.len());
    for effect in members {
        let Instruction::Kernel { node, .. } = lower_step(cx, effect)?;
        let slot = match node {
            kir::Node::Do(
                Verb::Destroy {
                    what:
                        SetExpr::One {
                            object: Ref::Target { slot },
                        },
                    regeneration_forbidden: false,
                }
                | Verb::Tap {
                    what:
                        SetExpr::One {
                            object: Ref::Target { slot },
                        },
                }
                | Verb::Untap {
                    what:
                        SetExpr::One {
                            object: Ref::Target { slot },
                        },
                },
            ) => slot,
            _ => return Err(unsupported_group()),
        };
        if slots.last().is_some_and(|prior| *prior >= slot) {
            return Err(unsupported_group());
        }
        slots.push(slot);
    }
    let what = SetExpr::Targets { slots };
    Ok(cx.act(match verb {
        Some("destroy") => Verb::Destroy {
            what,
            regeneration_forbidden: false,
        },
        Some("tap") => Verb::Tap { what },
        Some("untap") => Verb::Untap { what },
        _ => unreachable!("member verb verified"),
    }))
}
