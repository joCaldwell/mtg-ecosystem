//! "Transform" (CR 701.27) and "turn face up" or "face down" (CR 708).
use super::*;

/// CR 701.27a, 708.2, 708.8: turn the named, targeted or chosen permanents over. The
/// control layer peels "you may" (CR 608.2d).
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(super) fn lower(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    who: Option<&ast::PlayerRef>,
    optional: bool,
    to: kir::FaceTurn,
) -> Result<Instruction, Failure> {
    if !matches!(who, None | Some(ast::PlayerRef::You(_))) {
        return Err(step("transform", "player"));
    }
    if optional {
        return Err(step("transform", "optional"));
    }
    let what = match what {
        ast::ObjectRef::Filter(choice) if matches!(&*choice.count, ast::Amount::Chosen(n) if n.minimum == 0 && n.maximum.is_none()) => {
            SetExpr::Pool {
                pool: choose_permanents(cx, choice, PlayerExpr::you(cx.context), false)?,
            }
        }
        _ => named::acts_on(cx, what, TargetRequirement::Permanent)?,
    };
    Ok(cx.act(Verb::ChangeFace { what, to }))
}
