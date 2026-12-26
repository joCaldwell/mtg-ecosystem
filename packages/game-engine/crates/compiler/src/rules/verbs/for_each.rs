//! "For each [object], [instruction]" (CR 608.2c, 608.2f, 608.2h).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

/// CR 608.2h: repeat each fixed quantity once per group member.
fn scale(count: &mut Amount, size: &Amount) -> Option<()> {
    *count = size.scaled_change(count.as_fixed()?);
    Some(())
}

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
    each: &ast::ConditionTargetsTarget,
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
    let body = match (steps.as_slice(), each) {
        ([body], _) => body,
        (_, ast::ConditionTargetsTarget::PlayerRef(who)) => {
            let players = cx.doer(who)?;
            let picks = match crate::references::player_path(who) {
                Some(path) => target_group::per_player(cx, &path, &players, steps)?,
                None => None,
            };
            return picks.ok_or_else(|| step("for_each", "instructions"));
        }
        _ => return Err(step("for_each", "instructions")),
    };
    let object = match each {
        ast::ConditionTargetsTarget::PlayerRef(who) => return player_body(cx, who, body),
        ast::ConditionTargetsTarget::ObjectRef(object) => object,
    };
    let ast::ObjectRef::Each(each) = object.as_ref() else {
        return Err(step("for_each", "domain"));
    };
    if !member_free(body) {
        let path =
            crate::references::path(object).ok_or_else(|| step("for_each", "member_reference"))?;
        // CR 608.2f, 707.2: one token copy of each member, or one Role
        // attached to each, all entering in one token event; any other member mention keeps its refusal.
        let each_own = match body {
            ast::Effect::CreateToken(e) => matches!(*e.token, ast::TokenSpec::CopyOf(_)),
            ast::Effect::CreateRole(_) => true,
            _ => false,
        };
        if each_own {
            let set = super::referent::board_set(cx, object)?;
            let member = cx.vars.bind_named(&path);
            let var = member.id();
            let Instruction::Kernel { node, source_block } = lower_step(cx, body)?;
            if !kir::distributes_object_actions(var, &node) {
                return Err(step("for_each", "member_copy"));
            }
            return Ok(Instruction::Kernel {
                node: kir::Node::ForEach {
                    var,
                    over: kir::Domain::Objects { set },
                    body: Box::new(node),
                },
                source_block,
            });
        }
        // CR 608.2e-f, 608.2h: group by last controller. Each player
        // creates one lot per matching permanent, all in one token event,
        // or draws that many times as many cards in turn order (CR 121.2c).
        return member_loop(cx, &path, PlayerExpr::EachPlayer, |cx, var| {
            let mut instruction = lower_step(cx, body)?;
            let Instruction::Kernel { node, .. } = &mut instruction;
            let (controller, counts) = match node {
                kir::Node::Do(Verb::CreateTokens {
                    controller, parts, ..
                }) => {
                    let counts = parts.iter_mut().map(|part| &mut part.count).collect();
                    (controller, counts)
                }
                kir::Node::Do(Verb::Draw { player, amount }) => (player, vec![amount]),
                _ => return Err(step("for_each", "member_reference")),
            };
            if !matches!(controller, PlayerExpr::ControllerOf {object: Ref::BoundVar {id}} if *id == var)
            {
                return Err(step("for_each", "member_controller"));
            }
            *controller = PlayerExpr::Is {
                who: Ref::BoundVar { id: var },
            };
            let size = card_result::last_controlled_count(cx, &each.filter, controller.clone())?;
            for count in counts {
                scale(count, &size).ok_or_else(|| step("for_each", "member_quantity"))?;
            }
            Ok(instruction)
        });
    }
    if !matches!(
        body,
        ast::Effect::CreateToken(_)
            | ast::Effect::Draw(_)
            | ast::Effect::Pump(_)
            | ast::Effect::PutCounters(_)
    ) {
        return Err(operand("for_each_body", body.tag()));
    }
    let size = amounts::pilot_count(cx, &each.filter, None)?;
    let Instruction::Kernel { node, source_block } = lower_step(cx, body)?;
    Ok(Instruction::Kernel {
        node: times(node, size),
        source_block,
    })
}

/// CR 608.2c, 608.2f, 608.2h: a body that never names the member, performed
/// `size` times. Tokens enter in one event, and a draw is one instruction for
/// that many cards (CR 121.2); anything else is done once after the other.
fn times(node: kir::Node, size: Amount) -> kir::Node {
    let node = match node {
        kir::Node::Seq(mut steps) if steps.len() == 1 => steps.remove(0),
        node => node,
    };
    let mut scaled = node.clone();
    if let kir::Node::Do(Verb::Continuous(effect)) = &mut scaled
        && let [kir::Change::PowerToughness { power, toughness }] = effect.changes.as_mut_slice()
        && let (Some(p), Some(t)) = (power.as_fixed(), toughness.as_fixed())
    {
        *power = size.scaled_change(p);
        *toughness = size.scaled_change(t);
        // CR 611.2c: an empty domain creates no lasting effect.
        return kir::Node::If {
            condition: kir::Cond::Compare {
                left: size,
                cmp: kir::Cmp::AtLeast,
                right: Amount::fixed(1),
            },
            then: Box::new(scaled),
            otherwise: None,
        };
    }
    let counts: Vec<_> = match &mut scaled {
        // CR 608.2f, 614.5: one placement of them all, replaced once.
        kir::Node::Do(Verb::PutCounters { parts }) => {
            parts.iter_mut().map(|part| &mut part.amount).collect()
        }
        kir::Node::Do(Verb::CreateTokens { parts, .. }) => {
            parts.iter_mut().map(|part| &mut part.count).collect()
        }
        kir::Node::Do(Verb::Draw { amount, .. }) => vec![amount],
        _ => vec![],
    };
    let fixed = !counts.is_empty() && counts.iter().all(|count| count.as_fixed().is_some());
    if fixed {
        for count in counts {
            scale(count, &size).expect("a fixed count");
        }
        return scaled;
    }
    kir::Node::Repeat {
        body: Box::new(match node {
            kir::Node::Seq(steps) => kir::Node::Seq(steps),
            step => kir::Node::Seq(vec![step]),
        }),
        again: kir::Cond::All { conditions: vec![] },
        more: Some(Amount::Difference {
            minuend: Box::new(size),
            subtrahend: Box::new(Amount::fixed(1)),
        }),
    }
}

/// Whether `node` puts a fixed number of counters on one thing that is not
/// the member `var`.
fn puts_the_same(node: &kir::Node, var: u32) -> bool {
    matches!(node, kir::Node::Do(Verb::PutCounters { parts }) if parts.iter().all(|part| {
        part.amount.as_fixed().is_some()
            && matches!(part.on, SetExpr::One { object } if object != Ref::BoundVar { id: var })
    }))
}

/// The players of a loop whose body is more than one plain step and names
/// none of them.
pub(super) fn by_player(e: &ast::EffectForEach) -> Option<&ast::PlayerRef> {
    let ast::ConditionTargetsTarget::PlayerRef(who) = &*e.each else {
        return None;
    };
    let one = matches!(e.effects.as_slice(), [ast::Sentence { condition: None, steps, .. }]
        if steps.len() == 1);
    let free = (e.effects.iter())
        .all(|sentence| sentence.condition.is_none() && sentence.steps.iter().all(member_free));
    (!one && free).then_some(who)
}

/// CR 608.2c: "for each [player], [sentences]" that name none of them.
pub(super) fn per_player(
    cx: &mut StepCx<'_>,
    who: &ast::PlayerRef,
    effects: &[ast::Sentence],
    lower: impl Fn(
        &mut SpellProgram,
        &mut BTreeMap<String, u32>,
        &[ast::Sentence],
    ) -> Result<(), Failure>,
) -> Result<Instruction, Failure> {
    let players = cx.doer(who)?;
    if !players.is_group() {
        return Err(operand("for_each", "not_a_player_group"));
    }
    let from = cx.program.instructions.len();
    lower(cx.program, cx.slots, effects)?;
    let body = (cx.program.instructions.drain(from..))
        .map(|Instruction::Kernel { node, .. }| node)
        .collect();
    crate::references::enclosed(from);
    Ok(Instruction::Kernel {
        node: times(kir::Node::Seq(body), Amount::CountPlayers { players }),
        source_block: cx.source_block,
    })
}

/// The objects a loop goes through one at a time: its body is more than the
/// one token creation or draw [`lower`] does for all of them at once.
pub(super) fn by_member(e: &ast::EffectForEach) -> Option<&ast::ObjectRef> {
    let ast::ConditionTargetsTarget::ObjectRef(each) = &*e.each else {
        return None;
    };
    let at_once = matches!(e.effects.as_slice(), [ast::Sentence { condition: None, steps, .. }]
        if matches!(steps.as_slice(),
            [ast::Effect::CreateToken(_) | ast::Effect::CreateRole(_) | ast::Effect::Draw(_)])
        || matches!(steps.as_slice(), [one @ (ast::Effect::Pump(_) | ast::Effect::PutCounters(_))] if member_free(one)));
    (matches!(**each, ast::ObjectRef::Each(_)) && !at_once).then_some(each)
}

/// Lowers the sentences an instruction holds at `at`, each with its own "if",
/// "unless" and "you may", and says where they start.
pub(super) fn controlled(
    program: &mut SpellProgram,
    slots: &mut BTreeMap<String, u32>,
    (vars, context): (&compose::vars::VarIds<'_>, Context),
    effects: &[ast::Sentence],
    at: &str,
    lower: impl Fn(
        &mut SpellProgram,
        &mut BTreeMap<String, u32>,
        &[ast::Sentence],
    ) -> Result<(), Failure>,
) -> Result<usize, Failure> {
    use crate::compose::control;
    let (resolution, index, typed) = (vars.block).ok_or_else(|| step("for_each", "block"))?;
    let peeled = control::peel_at(effects, at)?;
    let site = control::Site {
        resolution,
        index,
        typed,
        context,
        optional_sentence: false,
        vars,
        trigger: None,
        targets: &[],
    };
    crate::compose::lower_controlled(program, slots, &peeled, &site, lower)
}

/// CR 608.2c, 608.2f: "for each [object], [sentences]", performed for one
/// object after the other. The body keeps its own "unless" and "you may".
pub(super) fn members(
    cx: &mut StepCx<'_>,
    each: &ast::ObjectRef,
    effects: &[ast::Sentence],
    lower: impl Fn(
        &mut SpellProgram,
        &mut BTreeMap<String, u32>,
        &[ast::Sentence],
    ) -> Result<(), Failure>,
) -> Result<Instruction, Failure> {
    let path = crate::references::path(each).ok_or_else(|| step("for_each", "member_reference"))?;
    let step_path = path.strip_suffix("/each").expect("a loop's objects");
    let set = referent::board_set(cx, each)?;
    let member = cx.vars.bind_named(&path);
    let (vars, context) = (cx.vars, cx.context);
    let from = controlled(
        cx.program,
        cx.slots,
        (vars, context),
        effects,
        step_path,
        lower,
    )?;
    let mut body: Vec<_> = (cx.program.instructions.drain(from..))
        .map(|Instruction::Kernel { node, .. }| node)
        .collect();
    crate::references::enclosed(from);
    let body = match body.len() {
        1 => body.remove(0),
        _ => kir::Node::Seq(body),
    };
    // CR 701.23h: only searches of the searcher's own library are
    // grouped by the executor. A foreign library would be searched once
    // per member, with the first finds moving before the last choice.
    if body.any_along(kir::Edges::RESOLUTION, &mut |node| {
        matches!(node, kir::Node::Inspect {
            viewer, source: kir::InspectSource::Search { of, zones }, ..
        } if viewer != of && zones.contains(&kir::SearchZone::Library))
    }) {
        return Err(step("for_each", "combined_library_search"));
    }
    // CR 608.2f, 118.12a: what isn't paid for leaves the battlefield together,
    // after everyone has decided.
    if body.any_node(&mut |node| matches!(node, kir::Node::Pay(_)))
        && body.any_verb(&mut |verb| {
            matches!(
                verb,
                kir::Verb::Move { .. } | kir::Verb::Destroy { .. } | kir::Verb::Sacrifice { .. }
            )
        })
    {
        return Err(step("for_each", "unpaid_together"));
    }
    let var = member.id();
    let node = match body {
        // CR 611.2c: a permission for each of them is one permission that
        // names them all. A limit would be each card's own.
        kir::Node::Do(Verb::Permit { mut permit, until })
            if permit.uses.is_none()
                && permit.cards
                    == (SetExpr::One {
                        object: Ref::BoundVar { id: var },
                    }) =>
        {
            permit.cards = set;
            kir::Node::Do(Verb::Permit { permit, until })
        }
        // CR 608.2f: the same counters on the same thing for each of them.
        body if puts_the_same(&body, var)
            || matches!(effects, [sentence]
            if matches!(sentence.steps.as_slice(), [one] if member_free(one))
            && matches!(&body, kir::Node::Do(Verb::CreateTokens { .. } | Verb::Continuous(_)))) =>
        {
            times(body, Amount::Count { set })
        }
        body => kir::Node::ForEach {
            var,
            over: kir::Domain::Objects { set },
            body: Box::new(body),
        },
    };
    Ok(Instruction::Kernel {
        node,
        source_block: cx.source_block,
    })
}

fn player_body(
    cx: &mut StepCx<'_>,
    who: &ast::PlayerRef,
    body: &ast::Effect,
) -> Result<Instruction, Failure> {
    let players = cx.doer(who)?;
    if !players.is_group() {
        return Err(operand("for_each", "not_a_player_group"));
    }
    let path = crate::references::player_path(who);
    if let Some(path) = &path
        && let Some(instruction) =
            target_group::per_player(cx, path, &players, std::slice::from_ref(body))?
    {
        return Ok(instruction);
    }
    // CR 608.2f, 608.2h: if the action never refers to the member, its
    // count is the fixed amount for one iteration times the live group.
    if member_free(body) {
        let Instruction::Kernel { node, source_block } = lower_step(cx, body)?;
        return Ok(Instruction::Kernel {
            node: times(node, Amount::CountPlayers { players }),
            source_block,
        });
    }
    let path = path.ok_or_else(|| operand("for_each", "member_unplaced"))?;
    member_loop(cx, &path, players, |cx, var| {
        let lowered = lower_step(cx, body)?;
        let Instruction::Kernel { node, .. } = &lowered;
        if !kir::distributes_player_actions(var, node) {
            return Err(operand("for_each_body", body.tag()));
        }
        Ok(lowered)
    })
}

/// CR 608.2c, 608.2f: the one constructor of a loop over the members of a
/// player group. The quantifier at `path` is bound while `body` lowers, so
/// every mention the account resolved to the member ("they", "their",
/// "that player") reads it, and so does the group's own mention: inside
/// the body it names the one member. Callers: "for each player, ..."
/// ([`player_body`]) and an instruction whose player group another of its
/// operands names ([`named_member`]).
pub(super) fn member_loop(
    cx: &mut StepCx<'_>,
    path: &str,
    players: PlayerExpr,
    body: impl FnOnce(&mut StepCx<'_>, u32) -> Result<Instruction, Failure>,
) -> Result<Instruction, Failure> {
    let member = cx.vars.bind_named(path);
    let var = member.id();
    let Instruction::Kernel { node, source_block } = body(cx, var)?;
    Ok(Instruction::Kernel {
        node: kir::Node::ForEach {
            var,
            over: kir::Domain::players(players),
            body: Box::new(node),
        },
        source_block,
    })
}

/// CR 608.2c, 608.2h: the player group an instruction is performed on,
/// when another of its operands names that group's member: "deals damage
/// to each player equal to the number of lands they control", "each
/// player loses 1 life for each creature they control", "each opponent
/// and each creature they control", "each player draws a card for each
/// creature card in their graveyard". Without the binding such a mention
/// has no member to read and rejects (`referent::bound_ref`). The verbs
/// whose amounts or recipients may read the member are damage, life changes,
/// a set life total, draw, mill, discard, sacrifice and the creation of
/// tokens; any other instruction, and a group whose member is already bound
/// (an enclosing "for each player"), lowers as before.
pub(super) fn named_member<'s>(
    cx: &StepCx<'_>,
    step: &'s ast::Effect,
) -> Option<(&'s ast::PlayerRef, String)> {
    use ast::ConditionTargetsTarget::PlayerRef;
    let groups: Vec<&ast::PlayerRef> = match step {
        ast::Effect::Damage(damage) => match damage.to.as_ref() {
            ast::DamageTarget::Player(to) => vec![to.r#ref.as_ref()],
            ast::DamageTarget::Each(to) => to
                .refs
                .iter()
                .filter_map(|part| match part {
                    PlayerRef(player) => Some(player.as_ref()),
                    _ => None,
                })
                .collect(),
            _ => vec![],
        },
        ast::Effect::Variant98(life) => vec![life.who.as_ref()],
        ast::Effect::SetLifeTotal(set) => vec![set.who.as_ref()],
        ast::Effect::Draw(draw) => vec![draw.who.as_ref()],
        ast::Effect::Mill(mill) => vec![mill.who.as_ref()],
        ast::Effect::Discard(discard) => vec![discard.who.as_ref()],
        ast::Effect::Sacrifice(sacrifice) => vec![sacrifice.who.as_ref()],
        ast::Effect::CreateToken(token) => token.who.as_deref().into_iter().collect(),
        _ => vec![],
    };
    let mut named = groups.into_iter().filter_map(|group| {
        let path = crate::references::player_path(group)?;
        (cx.vars.named(&path).is_none() && names_member(cx, step, &path)).then_some((group, path))
    });
    let found = named.next()?;
    named.next().is_none().then_some(found)
}

/// Whether an operand of `step` is the member the account bound at `path`, or
/// that member's part of what several players did ("that many").
fn names_member(cx: &StepCx<'_>, step: &ast::Effect, path: &str) -> bool {
    use ast::AbilityNode as N;
    let member = |resolved: Option<crate::references::Resolved>| {
        resolved.is_some_and(|resolved| resolved.names_member(path))
    };
    let mut named = false;
    let mut see = |_: &str, node: N<'_>| {
        named |= match node {
            N::Player(player) => member(crate::references::player(player)),
            N::Filter(filter) => {
                member(crate::references::zone_owner(filter))
                    || member(crate::references::filter_control(filter))
            }
            N::Amount(amount) => card_result::reads_part(cx, amount),
            _ => false,
        };
    };
    // A player discards and sacrifices only what is theirs, so "their hand"
    // and "they control" say that much of the whole group. Only the number,
    // or "the greatest" among what each has, differs.
    let (what, for_each) = match step {
        ast::Effect::Sacrifice(e) => (Some(e.what.as_ref()), &e.for_each),
        ast::Effect::Discard(e) => match e.what.as_ref() {
            ast::CostDiscardWhat::ObjectRef(what) => (Some(what.as_ref()), &e.for_each),
            _ => (None, &e.for_each),
        },
        _ => {
            step.visit_operands(see);
            return named;
        }
    };
    if let Some(ast::ObjectRef::Filter(chosen)) = what {
        chosen.count.visit_operands(&mut see);
        if crate::operands::names_extreme(&chosen.filter) {
            chosen.filter.visit_operands(&mut see);
        }
    }
    if let Some(each) = for_each {
        see("", N::Filter(each));
        each.visit_operands(&mut see);
    }
    named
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
            N::ZoneOwner(owner) => matches!(owner, ast::ZoneRefOwner::Your),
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
