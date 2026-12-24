use super::*;

struct ResolutionChoice {
    verb: &'static str,
    chooser: kir::ChoiceBy,
    domain: kir::ChoiceDomain,
    chosen: crate::operands::Chosen,
    /// The counters the choosing instruction itself puts on what it chose.
    places: Option<counters::Placed>,
}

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
        return Ok(Some(ResolutionChoice {
            verb,
            chooser: kir::ChoiceBy::decision(PlayerExpr::you(cx.context)),
            domain,
            chosen,
            places: None,
        }));
    }
    match s {
        ast::Effect::RollDice(_) => {
            let (player, sides) = random::die(cx, s, false)?;
            Ok(Some(ResolutionChoice {
                verb: "roll-dice",
                chooser: kir::ChoiceBy::Random { player },
                domain: kir::ChoiceDomain::Value {
                    kind: kir::ValueDomain::Die {
                        sides,
                        modifier: None,
                    },
                },
                chosen: crate::operands::Chosen::Die,
                places: None,
            }))
        }
        ast::Effect::ChooseRandom(_) => {
            let (player, domain, pool) = random::pick(cx, s)?;
            Ok(Some(ResolutionChoice {
                verb: "choose-random",
                chooser: kir::ChoiceBy::Random { player },
                domain,
                chosen: crate::operands::Chosen::Objects(crate::operands::ChosenObjects {
                    rest: Some(pool),
                    ..Default::default()
                }),
                places: None,
            }))
        }
        // CR 101.4: objects chosen for each player, or once by you, read by
        // "those creatures" and "the rest".
        ast::Effect::ChooseObject(_) | ast::Effect::ForEach(_) => Ok(choose_object::keep(cx, s)?
            .map(|(chooser, domain, chosen)| ResolutionChoice {
                verb: "choose-object",
                chooser,
                domain,
                chosen: crate::operands::Chosen::Objects(chosen),
                places: None,
            })),
        // CR 101.4, 122.6: "each player puts a counter on a creature they
        // control" is the same choice, whose own step places the counters.
        ast::Effect::PutCounters(put) => Ok(counters::member_choice(cx, s, put)?.map(
            |(chooser, domain, chosen, places)| ResolutionChoice {
                verb: "put-counters",
                chooser,
                domain,
                chosen: crate::operands::Chosen::Objects(chosen),
                places: Some(places),
            },
        )),
        _ => Ok(None),
    }
}

/// The object a step acts on, when a choice of objects may bind it.
pub(crate) fn acted_operand(step: &ast::Effect) -> Option<&ast::ObjectRef> {
    match step {
        ast::Effect::CombatRule(e) => Some(&e.what),
        ast::Effect::Destroy(e) => Some(&e.what),
        ast::Effect::Goad(e) => Some(&e.what),
        ast::Effect::MoveZone(e) => Some(&e.what),
        ast::Effect::PutCounters(e) => Some(&e.on),
        ast::Effect::ReturnToHand(e) => Some(&e.what),
        ast::Effect::Sacrifice(e) => Some(&e.what),
        _ => None,
    }
}

/// Lowers a resolution choice with the steps that read what it binds: the
/// next step, or every step of the next sentence, and after a choice of
/// objects each further step that names them. Returns how many of the
/// sentence's steps it took (none when `s` is no such choice), having
/// consumed the later sentences it read.
pub(super) fn try_lower_resolution_choice<'a>(
    cx: &mut StepCx<'_>,
    s: &ast::Effect,
    sentence: &ast::Sentence,
    at: usize,
    sentences: &mut std::iter::Peekable<std::slice::Iter<'a, ast::Sentence>>,
    reads_pair: bool,
) -> Result<usize, Failure> {
    // CR 608.2c: "this way" counts every earlier placement of the block, so
    // a choice's own is the whole set only when nothing came before it.
    let first = cx.program.instructions.len() == cx.floor.instructions;
    let Some(ResolutionChoice {
        verb,
        chooser,
        domain,
        mut chosen,
        places,
    }) = match_resolution_choice(cx, s)?
    else {
        return Ok(0);
    };
    // The placement a choice's own step makes gets a name its readers use,
    // which no other name of the body or the program repeats.
    let vars = cx.vars;
    let _names = vars.names.scope();
    (vars.names).reserve(crate::compose::names::nodes(&cx.program.instructions));
    let placement = vars.names.next();
    if let crate::operands::Chosen::Objects(objects) = &mut chosen {
        objects.placed = (first && places.is_some()).then_some(placement);
    }
    let objects = matches!(chosen, crate::operands::Chosen::Objects(_));
    // CR 122.6: what the choosers' own step puts on their permanents is
    // theirs, so a placement of yours on them is no part of their choice.
    let choosers_place = matches!(
        (&chooser, &domain),
        (
            kir::ChoiceBy::Each { decider: None, .. },
            kir::ChoiceDomain::Objects { .. } | kir::ChoiceDomain::PerType { .. }
        )
    );
    // CR 608.2c-d: what the choice binds is in scope while the
    // steps that read it are lowered.
    let bound = cx.vars.bind();
    let var = bound.id();
    let scope = crate::operands::bind_chosen(var, chosen);
    let mut body: Vec<kir::Node> = places
        .into_iter()
        .map(|(counter, amount)| {
            let on = SetExpr::Pool {
                pool: Ref::BoundVar { id: var },
            };
            kir::Node::Do(Verb::put_counters(on, counter, amount))
        })
        .collect();
    let placed = !body.is_empty();
    let mut read = |cx: &mut StepCx<'_>, next: &ast::Effect| {
        if choosers_place
            && matches!(next, ast::Effect::PutCounters(put) if crate::operands::names_chosen(&put.on))
        {
            return Err(step("put-counters", "chooser"));
        }
        let Instruction::Kernel { node, .. } = lower_step(cx, next)?;
        vars.names.reserve([&node]);
        body.push(node);
        Ok(())
    };
    let names = |next: &ast::Effect| {
        objects && acted_operand(next).is_some_and(crate::operands::reads_chosen)
    };
    // A peeled "may" encloses the choice and its "if you do" reader,
    // which arrives here as the choice's next step.
    let mut taken = 1;
    while let Some(next) = sentence
        .steps
        .get(at + taken)
        .filter(|next| (taken == 1 && !placed) || names(next))
    {
        read(cx, next)?;
        taken += 1;
    }
    // A choice ending its sentence reads into every step of the
    // next one ("get +1/+0 and gain indestructible").
    if at + taken == sentence.steps.len() {
        let mut first = taken == 1 && !placed;
        while let Some(next) = sentences.peek().copied().filter(|next| {
            next.condition.is_none()
                && next.condition_kind.is_none()
                && next.bindings.as_ref().is_none_or(Vec::is_empty)
                && !next.steps.is_empty()
                && (first || next.steps.iter().all(&names))
        }) {
            for step in &next.steps {
                read(cx, step)?;
            }
            sentences.next();
            first = false;
        }
        if first {
            return Err(step(verb, "unlowered"));
        }
    }
    if reads_pair || (!placed && !scope.read()) {
        return Err(step(verb, "unlowered"));
    }
    drop(scope);
    let reads_placement = |node: &kir::Node| {
        kir::past_reads(node)
            .is_some_and(|reads| reads.contains(&kir::Past::Kept { id: placement }))
    };
    if body.iter().skip(1).any(reads_placement) {
        let own = body.remove(0);
        body.insert(0, own.keep(placement));
    }
    let body = match <[kir::Node; 1]>::try_from(body) {
        Ok([node]) => node,
        Err(members) => kir::Node::Seq(members),
    };
    let node = kir::Node::Choose {
        var,
        chooser,
        domain,
        body: Box::new(body),
    };
    // An earlier step's result is proved against the program, which does
    // not hold this body's own steps yet.
    if kir::past_reads(&node).is_none_or(|reads| !reads.is_empty()) {
        return Err(step(verb, "unlowered"));
    }
    let source_block = cx.source_block;
    (cx.program.instructions).push(Instruction::Kernel { node, source_block });
    Ok(taken)
}

fn option_duration(option: &ast::Effect) -> Option<&ast::Duration> {
    match option {
        ast::Effect::Pump(e) => e.duration.as_deref(),
        _ => None,
    }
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
    // CR 611.2a: a duration printed after the options is each option's own.
    if e.duration.is_some()
        && !e
            .options
            .iter()
            .all(|o| option_duration(o) == e.duration.as_deref())
    {
        return Err(reject("duration"));
    }
    let announced = cx.program.targets.len();
    let mut options = Vec::with_capacity(e.options.len());
    for option in &e.options {
        let Instruction::Kernel { node, .. } = lower_step(cx, option)?;
        if !matches!(&node, kir::Node::Do(verb)
                if verb.is_evaluated() || matches!(verb, Verb::Continuous(_)))
            || kir::reads_past(&node)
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
