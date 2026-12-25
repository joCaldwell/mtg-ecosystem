use super::*;
use crate::operands::Named;

struct ResolutionChoice {
    verb: &'static str,
    chooser: kir::ChoiceBy,
    domain: kir::ChoiceDomain,
    chosen: Named,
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
    let you = PlayerExpr::you(cx.context);
    if let Some((who, domain)) = crate::rules::chosen_domain(s, &you)?
        && let Some(kir::RefKind::Value(kind)) = domain.answer()
    {
        let chooser = match who {
            ast::PlayerRef::You(_) => kir::ChoiceBy::decision(you),
            // CR 101.4: each player names a value of their own.
            ast::PlayerRef::EachPlayer(_) | ast::PlayerRef::EachOpponent(_) => {
                kir::ChoiceBy::each(cx.vars.bind().hold(), pilot_player(cx, who)?)
            }
            ast::PlayerRef::TargetPlayer(_) => kir::ChoiceBy::decision(pilot_player(cx, who)?),
            _ => return Err(step("choose-value", "unlowered")),
        };
        return Ok(Some(ResolutionChoice {
            verb: "choose-value",
            chooser,
            domain,
            chosen: Named::Value(kind),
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
                chosen: Named::Die,
                places: None,
            }))
        }
        ast::Effect::ChooseRandom(_) => {
            let (player, domain, pool) = random::pick(cx, s)?;
            Ok(Some(ResolutionChoice {
                verb: "choose-random",
                chooser: kir::ChoiceBy::Random { player },
                domain,
                chosen: Named::Objects(crate::operands::ChosenObjects {
                    rest: Some(pool),
                    step: crate::references::step_path(s),
                    single: object_choice(s).is_some_and(|printed| printed.single()),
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
                chosen: Named::Objects(chosen),
                places: None,
            })),
        // CR 101.4, 122.6: "each player puts a counter on a creature they
        // control" is the same choice, whose own step places the counters.
        ast::Effect::PutCounters(put) => Ok(counters::member_choice(cx, s, put)?.map(
            |(chooser, domain, chosen, places)| ResolutionChoice {
                verb: "put-counters",
                chooser,
                domain,
                chosen: Named::Objects(chosen),
                places: Some(places),
            },
        )),
        _ => Ok(None),
    }
}

/// CR 608.2d: "all permanents of the color of your choice", which one step
/// both asks for and reads.
fn fresh_value(cx: &StepCx<'_>, s: &ast::Effect) -> Option<ResolutionChoice> {
    let mut found = None;
    s.visit_operands(|_, node| {
        if let ast::AbilityNode::Filter(filter) = node {
            found = found.or(filter.value_of_choice.as_deref());
        }
    });
    let choice = found.filter(|choice| matches!(*choice.who, ast::PlayerRef::You(_)))?;
    let (domain, kind) = match choice.category {
        ast::ObjectFilterValueOfChoiceCategory::Color => {
            (kir::ChoiceDomain::color(vec![]), kir::ValueKind::Colors)
        }
        ast::ObjectFilterValueOfChoiceCategory::CreatureType => (
            kir::ChoiceDomain::value(kir::ValueDomain::any_creature_type()),
            kir::ValueKind::CreatureType,
        ),
    };
    Some(ResolutionChoice {
        verb: s.tag(),
        chooser: kir::ChoiceBy::decision(PlayerExpr::you(cx.context)),
        domain,
        chosen: Named::Value(kind),
        places: None,
    })
}

/// Whether the words name a value chosen before them.
fn names_value(words: &impl serde::Serialize) -> bool {
    let words = serde_json::to_string(words).unwrap_or_default();
    ["chosen-type", "chosen-value", "chosen-number"]
        .iter()
        .any(|name| words.contains(&format!("\"{name}\"")))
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
/// objects each further step that names them. A value that words further on
/// read too encloses the rest of the block, which `rest` lowers. Returns how many of the
/// sentence's steps it took (none when `s` is no such choice), having
/// consumed the later sentences it read.
pub(super) fn try_lower_resolution_choice<'a>(
    cx: &mut StepCx<'_>,
    s: &ast::Effect,
    sentence: &ast::Sentence,
    at: usize,
    sentences: &mut std::iter::Peekable<std::slice::Iter<'a, ast::Sentence>>,
    reads_pair: bool,
    rest: impl FnOnce(
        &mut SpellProgram,
        &mut BTreeMap<String, u32>,
        &[ast::Sentence],
    ) -> Result<(), Failure>,
) -> Result<usize, Failure> {
    // CR 608.2c: "this way" counts every earlier placement of the block, so
    // a choice's own is the whole set only when nothing came before it.
    let first = cx.program.instructions.len() == cx.floor.instructions;
    // CR 608.2d: "you may choose ...": choosing none declines, and "if you
    // do" is a choice that chose something.
    let may = matches!(s, ast::Effect::ChooseObject(choice) if choice.optional.is_some());
    let you = PlayerExpr::you(cx.context);
    // CR 608.2c: "if it's a [filter]" tests the thing chosen.
    let tested = |next: &ast::Sentence, var: u32| -> Result<Option<kir::Cond>, Failure> {
        let of = Ref::BoundVar { id: var };
        Ok(match next.condition.as_deref() {
            Some(ast::Condition::YouDo(_)) if may => Some(kir::Cond::Compare {
                left: Amount::Count {
                    set: SetExpr::Pool { pool: of },
                },
                cmp: kir::Cmp::AtLeast,
                right: Amount::fixed(1),
            }),
            Some(ast::Condition::IsFilter(is)) if !may => Some(kir::Cond::Satisfies {
                object: of,
                filter: match is.filter.cls {
                    Some(ast::ObjectFilterCls::Card) => {
                        crate::operands::lower_card_filter(&is.filter)?
                    }
                    _ => crate::operands::lower_object_filter(&is.filter, you.clone())?,
                },
            }),
            _ => None,
        })
    };
    // CR 607.2d: a choice that is the whole of a triggered ability is kept.
    if first
        && cx.context == Context::Triggered
        && sentence.steps.len() == 1
        && sentences.clone().next().is_none()
        && let Some((ast::PlayerRef::You(_), domain)) = crate::rules::chosen_domain(s, &you)?
        && let Some(link) = crate::operands::kept_link(&domain)
    {
        let mut chooser = kir::ChoiceBy::decision(you);
        if crate::rules::chosen_in_secret(s) {
            chooser = chooser.secretly();
        }
        (cx.program.instructions).push(Instruction::Kernel {
            node: kir::Node::Choose {
                var: cx.vars.bind().id(),
                chooser,
                domain,
                body: Box::new(kir::Node::Seq(vec![])),
                keep: Some(link),
            },
            source_block: cx.source_block,
        });
        return Ok(1);
    }
    let fresh = fresh_value(cx, s);
    let own = fresh.is_some();
    let choice = match fresh {
        Some(choice) => Some(choice),
        None => match_resolution_choice(cx, s)?,
    };
    let Some(ResolutionChoice {
        verb,
        chooser,
        domain,
        mut chosen,
        places,
    }) = choice
    else {
        return Ok(0);
    };
    let value = matches!(chosen, Named::Value(_));
    // The placement a choice's own step makes gets a name its readers use,
    // which no other name of the body or the program repeats.
    let vars = cx.vars;
    let _names = vars.names.scope();
    (vars.names).reserve(crate::compose::names::nodes(&cx.program.instructions));
    let placement = vars.names.next();
    if let Named::Objects(objects) = &mut chosen {
        objects.placed = (first && places.is_some()).then_some(placement);
    }
    let objects = matches!(chosen, Named::Objects(_));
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
    let scope = {
        let each = value && matches!(chooser, kir::ChoiceBy::Each { .. });
        crate::operands::open_choice(var, chosen, each)
    };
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
    // Whether the next step, or every step of the next sentence, are its only
    // readers.
    let steps = &sentence.steps[at + 1..];
    let nearest = match steps {
        [next, later @ ..] => {
            names_value(next) && !names_value(&later) && !sentences.clone().any(names_value)
        }
        [] => (sentences.clone().enumerate())
            .all(|(i, next)| names_value(next) == (i == 0) && (i > 0 || next.bindings.is_none())),
    };
    // "Choose a card of that color from it. That player discards that card."
    // A search is several steps too.
    let picks = |sentence: &&ast::Sentence| {
        (sentence.steps.iter())
            .any(|step| matches!(step, ast::Effect::ChooseObject(_) | ast::Effect::Search(_)))
    };
    let nearest = nearest && !sentences.peek().is_some_and(picks);
    // Only conditions read a name: `compose::inspection` folds the steps
    // they govern into this choice.
    let name = domain.answer() == Some(kir::RefKind::Value(kir::ValueKind::CardName));
    if name && !own && !names_value(&steps) && !sentences.clone().any(names_value) {
        drop(scope);
        bound.hold();
        (cx.program.instructions).push(Instruction::Kernel {
            node: kir::Node::Choose {
                var,
                chooser,
                domain,
                body: Box::new(kir::Node::Seq(vec![])),
                keep: None,
            },
            source_block: cx.source_block,
        });
        return Ok(1);
    }
    let encloses = value && !own && !nearest;
    let read = |cx: &mut StepCx<'_>, body: &mut Vec<kir::Node>, next: &ast::Effect| {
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
    if own {
        read(cx, &mut body, s)?;
    }
    if encloses {
        body.extend(enclosed(cx, steps, sentences, rest)?);
        taken = sentence.steps.len() - at;
    }
    while let Some(next) = sentence
        .steps
        .get(at + taken)
        .filter(|next| (taken == 1 && !placed && !own) || names(next))
    {
        read(cx, &mut body, next)?;
        taken += 1;
    }
    // A choice ending its sentence reads into every step of the
    // next one ("get +1/+0 and gain indestructible").
    if at + taken == sentence.steps.len() {
        let mut first = taken == 1 && !placed && !own && !encloses;
        while let Some(next) = sentences.peek().copied().filter(|next| {
            (next.condition.is_none() && next.condition_kind.is_none()
                || first && objects && next.condition.is_some())
                && next.bindings.as_ref().is_none_or(Vec::is_empty)
                && !next.steps.is_empty()
                && (first || next.steps.iter().all(&names))
        }) {
            let from = body.len();
            for step in &next.steps {
                read(cx, &mut body, step)?;
            }
            if next.condition.is_some() {
                let condition = tested(next, var)?.ok_or_else(|| step(verb, "condition"))?;
                let then = kir::Node::Seq(body.drain(from..).collect());
                for step in next.otherwise.iter().flat_map(|other| &other.steps) {
                    read(cx, &mut body, step)?;
                }
                let otherwise = (next.otherwise.is_some())
                    .then(|| Box::new(kir::Node::Seq(body.drain(from..).collect())));
                body.push(kir::Node::If {
                    condition,
                    then: Box::new(then),
                    otherwise,
                });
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
            .is_some_and(|reads| reads.contains(&kir::Past::Step { id: placement }))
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
        keep: None,
    };
    // An earlier step's result is proved against the program, which does
    // not hold this body's own steps yet.
    let proved = |of: &kir::Past| of.kept_id().is_some_and(|id| cx.kept(id).is_some());
    if !encloses && kir::past_reads(&node).is_none_or(|reads| !reads.iter().all(proved)) {
        return Err(step(verb, "unlowered"));
    }
    let source_block = cx.source_block;
    (cx.program.instructions).push(Instruction::Kernel { node, source_block });
    Ok(taken)
}

/// The extreme object `step` acts on, whose tie a player breaks.
pub(crate) fn tied_operand(step: &ast::Effect) -> Option<&ast::ObjectRefExtremum> {
    let what = match step {
        ast::Effect::Damage(damage) => match damage.to.as_ref() {
            ast::DamageTarget::Object(to) => &*to.r#ref,
            _ => return None,
        },
        _ => acted_operand(step)?,
    };
    match what {
        ast::ObjectRef::Extremum(one) if one.tie_chooser.is_some() => Some(one),
        _ => None,
    }
}

/// CR 608.2d: "[act on] the creature with the least power. If two or more
/// are tied, you choose one of them": one choice among the tied objects,
/// whose body is the action.
pub(super) fn tied(cx: &mut StepCx<'_>, s: &ast::Effect) -> Result<Option<Instruction>, Failure> {
    let Some(one) = tied_operand(s) else {
        return Ok(None);
    };
    let step = |detail| step("choose-object", detail);
    let set = choose_object::public_pool(cx, &one.filter)?.ok_or_else(|| step("pool"))?;
    let mut action = s.clone();
    let operand = target_group::field(&mut action).ok_or_else(|| step("tied"))?;
    *operand = ast::ObjectRef::It(Box::new(ast::ObjectRefIt {}));
    let action = crate::references::copied(s, action);
    let bound = cx.vars.bind();
    let var = bound.id();
    let chosen = Named::Objects(crate::operands::ChosenObjects {
        rest: Some(set.clone()),
        single: true,
        step: crate::references::step_path(s),
        ..Default::default()
    });
    let scope = crate::operands::open_choice(var, chosen, false);
    let Instruction::Kernel { node, source_block } = lower_step(cx, &action)?;
    drop(scope);
    Ok(Some(Instruction::Kernel {
        node: kir::Node::Choose {
            var,
            chooser: kir::ChoiceBy::decision(PlayerExpr::you(cx.context)),
            domain: kir::ChoiceDomain::Objects {
                set,
                minimum: Amount::fixed(1),
                maximum: Amount::fixed(1),
                together: None,
            },
            body: Box::new(node),
            keep: None,
        },
        source_block,
    }))
}

/// The nodes of the rest of a block, `steps` and every sentence after them,
/// that a choice made before them encloses.
pub(super) fn enclosed<'a>(
    cx: &mut StepCx<'_>,
    steps: &[ast::Effect],
    sentences: &mut std::iter::Peekable<std::slice::Iter<'a, ast::Sentence>>,
    rest: impl FnOnce(
        &mut SpellProgram,
        &mut BTreeMap<String, u32>,
        &[ast::Sentence],
    ) -> Result<(), Failure>,
) -> Result<Vec<kir::Node>, Failure> {
    let from = cx.program.instructions.len();
    let later: Vec<_> = sentences.by_ref().collect();
    let mut copy = vec![];
    if !steps.is_empty() {
        copy.push(crate::compose::core_sentence(steps.to_vec(), None));
    }
    let first = copy.len();
    copy.extend(later.iter().copied().cloned());
    let mut copy = crate::references::Copied::new(copy);
    for (index, step) in steps.iter().enumerate() {
        copy.register(step, |copy| &copy[0].steps[index]);
    }
    for (index, next) in later.into_iter().enumerate() {
        copy.register(next, |copy| &copy[first + index]);
    }
    rest(cx.program, cx.slots, &copy)?;
    let enclosed = cx.program.instructions.drain(from..);
    let nodes = enclosed
        .map(|Instruction::Kernel { node, .. }| node)
        .collect();
    crate::references::enclosed(from);
    Ok(nodes)
}

fn option_duration(option: &ast::Effect) -> Option<&ast::Duration> {
    match option {
        ast::Effect::Pump(e) => e.duration.as_deref(),
        _ => None,
    }
}

/// CR 608.2d: "tap or untap target permanent", "its owner puts it on the top or
/// bottom of their library": one player chooses, as the instruction resolves,
/// among the options it is possible to perform.
pub(super) fn instruction_choice(
    cx: &mut StepCx<'_>,
    e: &ast::EffectChoice,
) -> Result<Instruction, Failure> {
    let reject = |detail| step("choice", detail);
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
    let chooser = pilot_player(cx, &e.who)?;
    choose_one(cx, chooser, announced, &e.options, lower_step)
}

/// CR 608.2d: `chooser` performs one of `options`. Every option acts on the
/// same announcement, so they announce at most one new target between them.
pub(super) fn choose_one<'c, T>(
    cx: &mut StepCx<'c>,
    chooser: PlayerExpr,
    announced: usize,
    options: &[T],
    mut lower: impl FnMut(&mut StepCx<'c>, &T) -> Result<Instruction, Failure>,
) -> Result<Instruction, Failure> {
    let reject = |detail| step("choice", detail);
    if !(2..=usize::from(u8::MAX)).contains(&options.len()) {
        return Err(reject("options"));
    }
    let options = options
        .iter()
        .map(|option| {
            let Instruction::Kernel { node, .. } = lower(cx, option)?;
            Ok(node)
        })
        .collect::<Result<Vec<_>, Failure>>()?;
    if cx.program.targets.len() > announced + 1 {
        return Err(reject("announcement"));
    }
    Ok(Instruction::Kernel {
        source_block: cx.source_block,
        node: either(cx, chooser, options),
    })
}

/// CR 608.2d: `chooser` performs one of `options`.
pub(super) fn either(cx: &StepCx<'_>, chooser: PlayerExpr, options: Vec<kir::Node>) -> kir::Node {
    kir::Node::Choose {
        // The choice binds nothing (its body is empty), so no later
        // node can read this id and its guard is released at once.
        var: cx.vars.bind().id(),
        chooser: kir::ChoiceBy::decision(chooser),
        domain: kir::ChoiceDomain::Instructions {
            options,
            may_be_impossible: false,
        },
        body: Box::new(kir::Node::Seq(vec![])),
        keep: None,
    }
}

/// CR 701.55a, 701.55d: a player faces a villainous choice, or each member of
/// a group in turn. Each option's steps are a program of their own.
pub(super) fn faced(
    cx: &mut StepCx<'_>,
    e: &ast::EffectVillainousChoice,
    mut branch: impl FnMut(
        &mut SpellProgram,
        &mut BTreeMap<String, u32>,
        &[ast::Sentence],
    ) -> Result<(), Failure>,
) -> Result<Instruction, Failure> {
    let players = pilot_player(cx, &e.who)?;
    let mut choose = |cx: &mut StepCx<'_>, player| {
        let mut options = vec![];
        for steps in [&e.options.0, &e.options.1] {
            let mut copy = crate::references::Copied::new([crate::compose::core_sentence(
                steps.clone(),
                None,
            )]);
            for (index, step) in steps.iter().enumerate() {
                copy.register(step, |copy| &copy[0].steps[index]);
            }
            options.push(coin::outcome(cx, &mut branch, &*copy, |detail| {
                step("villainous-choice", detail)
            })?);
        }
        Ok(Instruction::Kernel {
            source_block: cx.source_block,
            node: kir::Node::Choose {
                var: cx.vars.bind().id(),
                chooser: kir::ChoiceBy::decision(player),
                domain: kir::ChoiceDomain::Instructions {
                    options,
                    may_be_impossible: true,
                },
                body: Box::new(kir::Node::Seq(vec![])),
                keep: None,
            },
        })
    };
    if !players.is_group() {
        return choose(cx, players);
    }
    let path = crate::references::player_path(&e.who)
        .ok_or_else(|| step("villainous-choice", "member_unplaced"))?;
    for_each::member_loop(cx, &path, players, |cx, var| {
        let who = Ref::BoundVar { id: var };
        choose(cx, PlayerExpr::Is { who })
    })
}

/// "Each opponent secretly chooses silence or snitch, then the choices are
/// revealed": the damage each way of choosing deals, to those who all chose
/// alike, or to those who chose the first word.
pub(super) fn secret(cx: &mut StepCx<'_>, s: &ast::Effect) -> Result<Instruction, Failure> {
    let refused = |detail| step("secret-choice", detail);
    let ast::SecretChoice(choice) = s else {
        return Err(refused("unlowered"));
    };
    reads_only(s, &["who", "choices", "outcomes"])?;
    let words = [&choice.choices.0, &choice.choices.1].map(String::clone);
    let (alike, other, mixed) = &choice.outcomes;
    if [&alike.choice, &other.choice, &mixed.recipients.chose] != [&words[0], &words[1], &words[0]]
    {
        return Err(refused("words"));
    }
    let players = PlayerExpr::opponents_of(PlayerExpr::you(cx.context));
    let (answers, member, one) = (cx.vars.bind(), cx.vars.bind(), cx.vars.bind());
    let _scope = crate::operands::open_choice(answers.id(), Named::Word, true);
    let chose = |word: &str| {
        let chose = crate::operands::given_word(one.id(), word);
        chose.map(Box::new).ok_or_else(|| refused("unread"))
    };
    let hit = |condition: Box<kir::Cond>, amount: i64| {
        let players = PlayerExpr::Where {
            players: Box::new(players.clone()),
            var: one.id(),
            condition,
        };
        kir::Node::Do(Verb::damage(
            Ref::Source,
            kir::DamageTo::Players { players },
            Amount::fixed(amount),
        ))
    };
    let nobody = |condition: Box<kir::Cond>| kir::Cond::Not {
        condition: Box::new(kir::Cond::some_player(
            one.id(),
            players.clone(),
            *condition,
        )),
    };
    let (first, second) = (chose(&words[0])?, chose(&words[1])?);
    let body = kir::Node::If {
        condition: nobody(second.clone()),
        then: Box::new(hit(first.clone(), alike.amount.value)),
        otherwise: Some(Box::new(kir::Node::If {
            condition: nobody(first.clone()),
            then: Box::new(hit(second, other.amount.value)),
            otherwise: Some(Box::new(hit(first, mixed.amount.value))),
        })),
    };
    Ok(Instruction::Kernel {
        source_block: cx.source_block,
        node: kir::Node::Choose {
            var: answers.id(),
            chooser: kir::ChoiceBy::each(member.id(), players.clone()).secretly(),
            domain: kir::ChoiceDomain::Words {
                words: words.into(),
            },
            body: Box::new(body),
            keep: None,
        },
    })
}

/// CR 608.2d: "For each player, choose friend or foe", and `rest`, the
/// block's later sentences, which act by what each player was given.
pub(super) fn friend_or_foe(
    cx: &mut StepCx<'_>,
    e: &ast::EffectChooseFriendOrFoe,
    rest: &[ast::Sentence],
    mut branch: impl FnMut(
        &mut SpellProgram,
        &mut BTreeMap<String, u32>,
        &[ast::Sentence],
    ) -> Result<(), Failure>,
) -> Result<Instruction, Failure> {
    use ast::PlayerFilterFriendOrFoe::{Foe, Friend};
    let decider = pilot_player(cx, &e.who)?;
    let players = pilot_player(cx, &e.players)?;
    let (answers, member) = (cx.vars.bind(), cx.vars.bind());
    let scope = crate::operands::open_choice(answers.id(), Named::Word, true);
    let body = coin::outcome(cx, &mut branch, rest, |detail| {
        step("choose-friend-or-foe", detail)
    })?;
    if !scope.read() {
        return Err(step("choose-friend-or-foe", "unread"));
    }
    Ok(Instruction::Kernel {
        source_block: cx.source_block,
        node: kir::Node::Choose {
            var: answers.id(),
            chooser: kir::ChoiceBy::Each {
                member: member.id(),
                players,
                decider: Some(decider),
                start: None,
                vote: false,
                secret: false,
            },
            domain: kir::ChoiceDomain::Words {
                words: [Friend, Foe].map(|word| word.as_str().to_owned()).into(),
            },
            body: Box::new(body),
            keep: None,
        },
    })
}
