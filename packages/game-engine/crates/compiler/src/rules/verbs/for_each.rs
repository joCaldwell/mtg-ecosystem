//! "For each [object], [instruction]" (CR 608.2c, 608.2f, 608.2h).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

/// CR 608.2f: an action taken on multiple objects is processed
/// simultaneously. A body that never names the member performs the same
/// action once per member, so it is that action's own "[N] for each
/// [object]" count, read once as the step is performed (CR 608.2h) and
/// performed as one event. A body that names the member ("its controller",
/// "that player controls", one target per opponent) needs a per-member
/// simultaneous distribution. Player domains can use the same action-wise
/// executor as other accounted player members.
pub(super) fn lower(
    cx: &mut StepCx<'_>,
    each: &ast::AmountCounterCountOn,
    effects: &[ast::Sentence],
) -> Result<Instruction, Failure> {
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
    let object = match each {
        ast::AmountCounterCountOn::PlayerRef(who) => return player_body(cx, who, body),
        ast::AmountCounterCountOn::ObjectRef(object) => object,
    };
    let ast::ObjectRef::Each(each) = object.as_ref() else {
        return Err(step("for_each", "domain"));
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

fn player_body(
    cx: &mut StepCx<'_>,
    who: &ast::PlayerRef,
    body: &ast::Effect,
) -> Result<Instruction, Failure> {
    let reported = matches!(who, ast::PlayerRef::Filtered(filtered)
        if card_result::player_result_read(filtered).is_some());
    let players = pilot_player(cx, who)?;
    if !players.is_group() {
        return Err(operand("for_each", "not_a_player_group"));
    }
    // CR 608.2f, 608.2h: if the action never refers to the member, its
    // count is the fixed amount for one iteration times the live group.
    if member_free(body) {
        let Instruction::Kernel {
            mut node,
            source_block,
        } = lower_step(cx, body)?;
        let count = match &mut node {
            kir::Node::Do(Verb::CreateTokens { count, .. }) => Some(count),
            // CR 121.2: a draw of this many cards still makes one
            // individual draw attempt per card.
            kir::Node::Do(Verb::Draw { amount, .. }) if reported => Some(amount),
            _ => None,
        };
        if let Some(count) = count
            && let Some(factor) = count.as_fixed()
        {
            *count = Amount::Times {
                factor: factor.clone(),
                of: Box::new(Amount::CountPlayers { players }),
            };
            return Ok(Instruction::Kernel { node, source_block });
        }
        return Err(operand("for_each_body", body.tag()));
    }
    let path = crate::references::player_path(who)
        .ok_or_else(|| operand("for_each", "member_unplaced"))?;
    let member = cx.vars.bind_named(&path);
    let Instruction::Kernel { node, source_block } = lower_step(cx, body)?;
    if !kir::distributes_player_actions(member.id(), &node) {
        return Err(operand("for_each_body", body.tag()));
    }
    Ok(Instruction::Kernel {
        node: kir::Node::ForEach {
            var: member.id(),
            over: kir::Domain::Players { players },
            body: Box::new(node),
        },
        source_block,
    })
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
