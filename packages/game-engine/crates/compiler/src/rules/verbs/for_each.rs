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
    if !member_free(body) {
        return Err(step("for_each", "member_reference"));
    }
    let filter = Some(each.filter.clone());
    let counted = match body {
        ast::Effect::CreateToken(e) if e.for_each.is_none() => {
            ast::Effect::CreateToken(Box::new(ast::EffectCreateToken {
                for_each: filter,
                ..(**e).clone()
            }))
        }
        _ => return Err(operand("for_each_body", body.tag())),
    };
    // The account answers for the body's and the filter's printed nodes.
    let mut copy = crate::references::Copied::new(counted);
    copy.register_where(body, |copy| copy, |path| !path.starts_with("/forEach"));
    copy.register(&*each.filter, |copy| match copy {
        ast::Effect::CreateToken(e) => e.for_each.as_deref().expect("the counted filter"),
        _ => unreachable!("a counted token step"),
    });
    lower_step(cx, &copy)
}

/// Whether a body's references can only denote the same objects and players
/// in every iteration: the controller, the source, and sets it describes
/// afresh. Any pronoun, target or relative player could name the member, as
/// could a nested ability, instruction or cost, so every other node rejects.
/// The generated operand walk reaches every object, player and zone-owner
/// reference by construction; the one literal player relation it does not
/// reach (an attacker's "other player in the pair") is checked on its filter.
fn member_free(body: &ast::Effect) -> bool {
    use ast::AbilityNode as N;
    let mut free = true;
    body.visit_operands(|_, node| {
        free &= match node {
            N::Effect(effect) | N::Step(effect) => std::ptr::eq(effect, body),
            N::Object(object) => matches!(
                object,
                ast::ObjectRef::Each(_)
                    | ast::ObjectRef::All(_)
                    | ast::ObjectRef::Filter(_)
                    | ast::ObjectRef::SelfObject(_)
                    | ast::ObjectRef::This(_)
            ),
            N::Player(player) => matches!(player, ast::PlayerRef::You(_)),
            N::ZoneOwner(owner) => matches!(
                owner,
                ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::Your
            ),
            N::Filter(filter) => !filter
                .attacking
                .iter()
                .flatten()
                .any(|defender| matches!(defender, ast::CombatDefender::OtherPlayerInPair(_))),
            N::PlayerFilter(_) | N::Amount(_) | N::Keyword(_) | N::KeywordAmount(_) => true,
            _ => false,
        };
    });
    free
}
