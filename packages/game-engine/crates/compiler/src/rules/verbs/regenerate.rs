//! CR 701.19: "regenerate" and "can't be regenerated".
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::{InstallableRule, ReplacedEvent, Scope};

/// CR 701.19a, 615.11: the next time each named permanent would be destroyed
/// this turn. A set is fixed as the instruction resolves (CR 611.2c).
pub(super) fn lower(cx: &mut StepCx<'_>, what: &ast::ObjectRef) -> Result<Instruction, Failure> {
    let object = destroyed(cx, what)?;
    Ok(cx.act(Verb::InstallReplacement {
        replacement: kir::Replacement {
            uses: kir::ReplacementUses::Next,
            ..kir::Replacement::regeneration(object)
        },
        until: kir::Until::EndOfTurn,
    }))
}

/// CR 614.17, 701.19c: "[a permanent] can't be regenerated this turn".
pub(super) fn cant(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    duration: &ast::Duration,
) -> Result<Instruction, Failure> {
    if !matches!(
        duration,
        ast::Duration::ThisTurn(_) | ast::Duration::EndOfTurn(_)
    ) {
        return Err(step("cant", "regenerate_duration"));
    }
    let hit = match what {
        ast::ObjectRef::Each(set) => referent::dealt_this_way(&set.filter),
        _ => None,
    };
    let (damage, object) = match hit {
        Some(filter) => {
            let (damage, members) = referent::damaged_members(cx, filter)?
                .ok_or_else(|| step("cant", "regenerate_damage_result"))?;
            (Some(damage), Scope::matching(members))
        }
        None => (None, destroyed(cx, what)?),
    };
    let verb = Verb::InstallRule {
        rule: InstallableRule::CantBeReplaced {
            event: ReplacedEvent::Destroy {
                object,
                regeneration: true,
            },
        },
        until: kir::Until::EndOfTurn,
    };
    Ok(match damage {
        Some(damage) => cx.after(damage, verb),
        None => cx.act(verb),
    })
}

fn destroyed(cx: &mut StepCx<'_>, what: &ast::ObjectRef) -> Result<Scope, Failure> {
    match referent::acted_on(cx, what)? {
        SetExpr::One { object } => Ok(Scope::one(object)),
        SetExpr::Matching {
            zone: kir::ZoneExpr::Battlefield,
            filter,
        } => Ok(Scope::matching(filter)),
        _ => Err(step("regenerate", "unsupported recipient")),
    }
}
