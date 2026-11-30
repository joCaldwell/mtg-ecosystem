//! "For each [object], [instruction]" (CR 608.2c, 608.2f, 608.2h).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

/// CR 608.2f: an action taken on multiple objects is processed
/// simultaneously. A body that never names the member performs the same
/// action once per member, so it is that action's own "[N] for each
/// [object]" count, read once as the step is performed (CR 608.2h) and
/// performed as one event. A body that names the member ("its controller",
/// "that player controls", one target per opponent) needs a per-member
/// simultaneous distribution and rejects by name, as do player domains and
/// bodies of more than one instruction.
pub(super) fn lower(
    cx: &mut StepCx<'_>,
    each: &ast::AmountCounterCountOn,
    effects: &[ast::Sentence],
) -> Result<Instruction, Failure> {
    let ast::AmountCounterCountOn::ObjectRef(object) = each else {
        return Err(step("for_each", "player_domain"));
    };
    let ast::ObjectRef::Each(each) = object.as_ref() else {
        return Err(step("for_each", "domain"));
    };
    let [sentence] = effects else {
        return Err(step("for_each", "sentences"));
    };
    let ast::Sentence {
        condition: None,
        condition_kind: None,
        condition_position: None,
        steps,
        otherwise: None,
        bindings: None,
        after_conditional: None,
    } = sentence
    else {
        return Err(step("for_each", "conditional_body"));
    };
    let [body] = steps.as_slice() else {
        return Err(step("for_each", "instructions"));
    };
    let value = serde_json::to_value(body).map_err(|e| unsupported("for_each", e.to_string()))?;
    if !member_free(&value) {
        return Err(step("for_each", "member_reference"));
    }
    let filter = Some(each.filter.clone());
    let counted = match body {
        ast::Effect::CreateToken(e) if e.for_each.is_none() => ast::Effect::CreateToken(Box::new(
            ast::EffectCreateToken {
                for_each: filter,
                ..(**e).clone()
            },
        )),
        _ => return Err(operand("for_each_body", body.tag())),
    };
    lower_step(cx, &counted)
}

/// Whether a body's references can only denote the same objects and players
/// in every iteration: the controller, the source, and sets it describes
/// afresh. Any pronoun, target or relative player could name the member.
fn member_free(value: &serde_json::Value) -> bool {
    use serde_json::Value;
    match value {
        Value::Object(map) => {
            let named = |key: &str, allowed: &[&str]| {
                map.get(key)
                    .and_then(Value::as_str)
                    .is_none_or(|word| allowed.contains(&word))
            };
            named("ref", &["each", "all", "filter", "self", "this"])
                && named("player", &["you"])
                && named("owner", &["your"])
                && map.values().all(member_free)
        }
        Value::Array(items) => items.iter().all(member_free),
        _ => true,
    }
}
