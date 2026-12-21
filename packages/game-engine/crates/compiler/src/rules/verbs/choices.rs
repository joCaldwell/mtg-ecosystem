use super::*;

type ResolutionChoice = (
    &'static str,
    kir::ChoiceBy,
    kir::ChoiceDomain,
    crate::operands::Chosen,
);

/// CR 608.2c-d, 706.2: a resolution choice ("choose a <type>", a roll without
/// a table, a random pick, a kept set) and the one step that reads what it
/// binds. Every other chosen value rejects in the step table.
fn match_resolution_choice(
    cx: &mut StepCx<'_>,
    s: &ast::Effect,
) -> Result<Option<ResolutionChoice>, Failure> {
    let value_choice = match s {
        ast::Effect::CreatureType(choice) => {
            reads_only(s, &["category", "who"])?;
            Some((
                "choose-value",
                &choice.who,
                kir::ChoiceDomain::Value {
                    kind: kir::ValueDomain::CreatureType,
                },
                crate::operands::Chosen::Type,
            ))
        }
        // CR 205.2a: a card type; CR 110.4: "permanent type" offers
        // only the types a permanent can have.
        ast::Effect::CardType(choice) => {
            reads_only(s, &["category", "who", "within"])?;
            Some((
                "choose-value",
                &choice.who,
                kir::ChoiceDomain::Value {
                    kind: kir::ValueDomain::CardType {
                        among: if choice.within.is_some() {
                            kir::CardTypeName::PERMANENT.to_vec()
                        } else {
                            kir::CardTypeName::ALL.to_vec()
                        },
                    },
                },
                crate::operands::Chosen::Type,
            ))
        }
        // CR 105.4, 608.2d: one colour, named as the effect is applied.
        ast::Effect::Color(choice) => {
            reads_only(s, &["category", "who"])?;
            Some((
                "choose-value",
                &choice.who,
                kir::ChoiceDomain::Value {
                    kind: kir::ValueDomain::Colors {
                        minimum: 1,
                        maximum: 1,
                    },
                },
                crate::operands::Chosen::Color,
            ))
        }
        _ => None,
    };
    if let Some((verb, who, domain, chosen)) = value_choice {
        if !matches!(**who, ast::PlayerRef::You(_)) {
            return Err(step(verb, "unlowered"));
        }
        return Ok(Some((
            verb,
            kir::ChoiceBy::decision(PlayerExpr::you(cx.context)),
            domain,
            chosen,
        )));
    }
    match s {
        ast::Effect::RollDice(_) => {
            let (player, sides) = random::die(cx, s, false)?;
            Ok(Some((
                "roll-dice",
                kir::ChoiceBy::Random { player },
                kir::ChoiceDomain::Value {
                    kind: kir::ValueDomain::Die {
                        sides,
                        modifier: None,
                    },
                },
                crate::operands::Chosen::Die,
            )))
        }
        ast::Effect::ChooseRandom(_) => {
            let (player, domain, pool) = random::pick(cx, s)?;
            Ok(Some((
                "choose-random",
                kir::ChoiceBy::Random { player },
                domain,
                crate::operands::Chosen::Pool(pool),
            )))
        }
        // CR 101.4: a kept set chosen for each player, read by
        // "sacrifice the rest".
        ast::Effect::ChooseObject(_) => {
            Ok(choose_object::keep(cx, s)?.map(|(chooser, domain, pool)| {
                (
                    "choose-object",
                    chooser,
                    domain,
                    crate::operands::Chosen::Pool(pool),
                )
            }))
        }
        _ => Ok(None),
    }
}

/// Lowers a resolution choice paired with its reading step(s).
/// Returns `Ok(true)` when `s` was consumed as a choice (advancing the step
/// cursor by 2 and optionally consuming the next sentence).
pub(super) fn try_lower_resolution_choice<'a>(
    cx: &mut StepCx<'_>,
    s: &ast::Effect,
    sentence: &ast::Sentence,
    at: usize,
    sentences: &mut std::iter::Peekable<std::slice::Iter<'a, ast::Sentence>>,
    reads_pair: bool,
) -> Result<bool, Failure> {
    let Some((verb, chooser, domain, chosen)) = match_resolution_choice(cx, s)? else {
        return Ok(false);
    };
    // A peeled "may" encloses the choice and its "if you do" reader,
    // which arrives here as the choice's next step.
    // A choice ending its sentence reads into every step of the
    // next one ("get +1/+0 and gain indestructible").
    let following = if at + 1 == sentence.steps.len() {
        sentences.peek().copied().filter(|next| {
            next.condition.is_none()
                && next.condition_kind.is_none()
                && next.bindings.as_ref().is_none_or(Vec::is_empty)
                && !next.steps.is_empty()
        })
    } else {
        None
    };
    let readers = match sentence.steps.get(at + 1) {
        Some(next) => std::slice::from_ref(next),
        None => match following {
            Some(next) => next.steps.as_slice(),
            None => return Err(step(verb, "unlowered")),
        },
    };
    if reads_pair {
        return Err(step(verb, "unlowered"));
    }
    // CR 608.2c-d: what the choice binds is in scope while the
    // steps that read it are lowered.
    let bound = cx.vars.bind();
    let var = bound.id();
    let scope = crate::operands::bind_chosen(var, chosen);
    let mut body = Vec::with_capacity(readers.len());
    for next in readers {
        let Instruction::Kernel { node, .. } = lower_step(cx, next)?;
        body.push(node);
    }
    if !scope.read() || cx.result_from.is_some() {
        return Err(step(verb, "unlowered"));
    }
    drop(scope);
    let body = match <[kir::Node; 1]>::try_from(body) {
        Ok([node]) => node,
        Err(members) => kir::Node::Seq(members),
    };
    let source_block = cx.source_block;
    cx.program.instructions.push(Instruction::Kernel {
        node: kir::Node::Choose {
            var,
            chooser,
            domain,
            body: Box::new(body),
        },
        source_block,
    });
    if following.is_some() {
        sentences.next();
    }
    Ok(true)
}

/// CR 608.2d: "tap or untap target permanent". The controller chooses one
/// of the options it is possible to perform as the instruction resolves;
/// each option is one evaluated verb, so the kernel judges what is possible
/// with the same feasibility as an optional instruction. Every option acts
/// on the same announcement, so the options announce at most one new
/// target between them.
pub(super) fn instruction_choice(
    cx: &mut StepCx<'_>,
    e: &ast::EffectChoice,
) -> Result<Instruction, Failure> {
    let reject = |detail| step("choice", detail);
    if !matches!(&*e.who, ast::PlayerRef::You(_)) {
        return Err(reject("chooser"));
    }
    if !(2..=usize::from(u8::MAX)).contains(&e.options.len()) {
        return Err(reject("options"));
    }
    let announced = cx.program.targets.len();
    let mut options = Vec::with_capacity(e.options.len());
    for option in &e.options {
        let Instruction::Kernel { node, .. } = lower_step(cx, option)?;
        if !matches!(&node, kir::Node::Do(verb) if verb.is_evaluated()) || cx.result_from.is_some()
        {
            return Err(reject("option"));
        }
        options.push(node);
    }
    if cx.program.targets.len() > announced + 1 {
        return Err(reject("announcement"));
    }
    Ok(Instruction::Kernel {
        source_block: cx.source_block,
        node: kir::Node::Choose {
            // The choice binds nothing (its body is empty), so no later
            // node can read this id and its guard is released at once.
            var: cx.vars.bind().id(),
            chooser: kir::ChoiceBy::decision(PlayerExpr::you(cx.context)),
            domain: kir::ChoiceDomain::Instructions { options },
            body: Box::new(kir::Node::Seq(vec![])),
        },
    })
}
