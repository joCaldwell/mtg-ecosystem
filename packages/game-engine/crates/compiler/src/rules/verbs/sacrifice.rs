//! "Sacrifice" (CR 701.21).
use super::*;
use crate::operands::GreatestAmong;

/// CR 701.21a: one designated permanent, or a choice among the
/// qualifying permanents each instructed player controls.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(super) fn lower(
    cx: &mut StepCx<'_>,
    sacrifice: &ast::EffectSacrifice,
) -> Result<Instruction, Failure> {
    let ast::EffectSacrifice {
        optional,
        decided_by,
        starting_with,
        for_each,
        for_each_beyond,
        for_each_vote,
        duration,
        who,
        what,
        chosen_by,
    } = sacrifice;
    if starting_with.is_some()
        || for_each.is_some()
        || for_each_beyond.is_some()
        || for_each_vote.is_some()
        || duration.is_some()
        || chosen_by
            .as_deref()
            .is_some_and(|chooser| chooser != who.as_ref())
    {
        return Err(step("sacrifice", "chooser_or_distribution"));
    }
    check_optional_chooser("sacrifice", optional.is_some(), who, decided_by.as_deref())?;
    let player = pilot_player(cx, who)?;
    if let ast::ObjectRef::Rest(rest) = what.as_ref()
        && let Some(instruction) = kept_rest(cx, who, &player, rest, what, optional.is_some())?
    {
        return Ok(instruction);
    }
    if let Some((what, _)) = crate::operands::chosen_cards_of(what) {
        return Ok(wrap(
            cx,
            Verb::Sacrifice {
                player,
                count: None,
                up_to: false,
                what,
            },
            optional.is_some(),
        ));
    }
    if let ast::ObjectRef::All(set) = what.as_ref() {
        if optional.is_some()
            || set.filter.zone.is_some()
            || !matches!(
                who.as_ref(),
                ast::PlayerRef::You(_)
                    | ast::PlayerRef::EachPlayer(_)
                    | ast::PlayerRef::EachOpponent(_)
            )
            || !referent::mover_matches(cx, who, &player, what)?
        {
            return Err(step("sacrifice", "all_controller"));
        }
        return all(cx, player, &set.filter);
    }
    let ast::ObjectRef::Filter(selection) = what.as_ref() else {
        let subjects = match referent::pronoun(cx, what)? {
            Some(subjects) => subjects,
            None if matches!(
                what.as_ref(),
                ast::ObjectRef::SelfObject(_) | ast::ObjectRef::This(_)
            ) =>
            {
                SetExpr::One {
                    object: pilot_object(cx, what)?,
                }
            }
            None => return Err(step("sacrifice", "subject")),
        };
        let count = (subjects.kept_id().is_none()).then(|| Amount::fixed(1));
        return Ok(wrap(
            cx,
            Verb::Sacrifice {
                player,
                count,
                up_to: false,
                what: subjects,
            },
            optional.is_some(),
        ));
    };
    // CR 107.1c, 608.2d: "any number of" is up to all of them. A "may" around
    // it is a second way to take none.
    let any = counters::any_number(&selection.count);
    let up_to = any || selection.up_to.is_some();
    if up_to && optional.is_some()
        || selection.group_constraints.is_some()
        || selection.random.is_some()
    {
        return Err(step("sacrifice", "choice"));
    }
    if let Some(greatest) = crate::operands::greatest_among(&selection.filter)? {
        // CR 101.4, 608.2h: each member of the group sacrifices among the
        // permanents it controls with the greatest stat, measured once as
        // the sacrifice is performed; the choices come in APNAP order and
        // the permanents leave together.
        if !player.is_group() || up_to {
            return Err(operand("sacrifice_filter", "greatest:player"));
        }
        let path = crate::references::player_path(who)
            .ok_or_else(|| operand("sacrifice_filter", "chooser"))?;
        return super::for_each::member_loop(cx, &path, player, |cx, var| {
            member_sacrifice(cx, sacrifice, selection, &greatest, var)
        });
    }
    let count = (!any)
        .then(|| pilot_amount(cx, &selection.count))
        .transpose()?;
    let mut source_filter = (*selection.filter).clone();
    let compared = compared(cx, &selection.filter, &mut source_filter)?;
    let other = referent::other_atom(cx, &selection.filter, &mut source_filter)?;
    let mut filter = lower_sacrifice_filter(&source_filter, cx.context)?;
    filter.0.extend(compared);
    filter.0.extend(other);
    Ok(wrap(
        cx,
        Verb::Sacrifice {
            player,
            count,
            up_to,
            what: SetExpr::battlefield(filter),
        },
        optional.is_some(),
    ))
}

/// CR 701.21a: "[each player] sacrifices all [permanents] they control":
/// every qualifying permanent each instructed player controls, without a
/// choice, in one event. A player sacrifices only what they control, so
/// the control clause must name the sacrificing player: "they" of an
/// each-player instruction (CR 608.2c), or "you" of your own.
fn all(
    cx: &mut StepCx<'_>,
    player: PlayerExpr,
    printed: &ast::ObjectFilter,
) -> Result<Instruction, Failure> {
    let mut filter = printed.clone();
    filter.controlled_by = None;
    filter.control = None;
    let other = referent::other_atom(cx, printed, &mut filter)?;
    let mut pred = lower_sacrifice_filter(&filter, cx.context)?;
    pred.0.extend(other);
    Ok(wrap(
        cx,
        Verb::Sacrifice {
            player,
            count: None,
            up_to: false,
            what: SetExpr::battlefield(pred),
        },
        false,
    ))
}

/// CR 101.4, 701.21a: "sacrifices the rest" ("all other [pool] they
/// control") after a kept set: each instructed player sacrifices, in one
/// event, every permanent of the pool they control that no choice kept.
/// A bare "the rest" is the choice's own pool. `None` when no choice is in
/// scope.
fn kept_rest(
    cx: &mut StepCx<'_>,
    who: &ast::PlayerRef,
    player: &PlayerExpr,
    rest: &ast::ObjectRefRest,
    what: &ast::ObjectRef,
    optional: bool,
) -> Result<Option<Instruction>, Failure> {
    let set = match rest {
        ast::ObjectRefRest {
            of: None,
            exclude: None,
        } => crate::operands::picked_rest(what, true),
        ast::ObjectRefRest {
            of: Some(of),
            exclude: Some(_),
        } => {
            let ast::ObjectRef::Each(each) = of.as_ref() else {
                return Err(step("sacrifice", "rest"));
            };
            let mut filter = (*each.filter).clone();
            if filter.zone.is_some()
                || filter.control.is_some()
                || !matches!(
                    filter.controlled_by.as_deref(),
                    Some(ast::PlayerRef::They(_))
                )
                || !matches!(
                    who,
                    ast::PlayerRef::EachPlayer(_) | ast::PlayerRef::EachOpponent(_)
                )
            {
                return Err(step("sacrifice", "all_controller"));
            }
            filter.controlled_by = None;
            crate::operands::kept_rest(lower_sacrifice_filter(&filter, cx.context)?)
        }
        _ => return Ok(None),
    };
    let Some(what) = set else {
        return Ok(None);
    };
    if optional {
        return Err(step("sacrifice", "rest"));
    }
    Ok(Some(wrap(
        cx,
        Verb::Sacrifice {
            player: player.clone(),
            count: None,
            up_to: false,
            what,
        },
        false,
    )))
}

fn wrap(cx: &StepCx<'_>, verb: Verb, optional: bool) -> Instruction {
    if optional {
        Instruction::Kernel {
            node: kir::Node::Optional {
                chooser: PlayerExpr::you(cx.context),
                up_to: false,
                node: Box::new(kir::Node::Do(verb)),
            },
            source_block: cx.source_block,
        }
    } else {
        cx.act(verb)
    }
}

// CR 506.4 and 509.1g: a disjunction of combat statuses is tested on
// the current permanent. The rest of the conjunction uses board terms.
fn lower_sacrifice_filter(filter: &ast::ObjectFilter, context: Context) -> Result<Pred, Failure> {
    if let Some([group]) = filter.all_of.as_deref()
        && present_fields(group) == ["any_of"]
        && let Some(alternatives) = group.any_of.as_deref()
        && alternatives.len() >= 2
        && alternatives
            .iter()
            .all(|arm| present_fields(arm) == ["status"])
    {
        let alternatives = alternatives
            .iter()
            .map(|arm| match arm.status.as_deref() {
                Some([status]) if status == "attacking" => {
                    Ok(Pred(vec![Atom::Attacking { defender: None }]))
                }
                Some([status]) if status == "blocking" => {
                    Ok(Pred(vec![Atom::Blocking { attacker: None }]))
                }
                _ => Err(operand("sacrifice_filter", "combat_status")),
            })
            .collect::<Result<_, _>>()?;
        let mut base = filter.clone();
        base.all_of = None;
        let mut predicate = lower_filter(&base, context)?;
        predicate.0.push(Atom::AnyOf { alternatives });
        return Ok(predicate);
    }
    lower_filter(filter, context)
}

/// CR 608.2h: the population is the permanents the chooser controls that
/// `filter` names. The archive repeats it on the set, and both mentions of
/// its controller must name the chooser.
fn own_population(
    filter: &ast::ObjectFilter,
    greatest: &GreatestAmong<'_>,
    who: &ast::PlayerRef,
) -> Result<(), Failure> {
    let mut population = greatest.population();
    let chooser = match (population.control.take(), population.controlled_by.take()) {
        (Some(ast::ObjectFilterControl::ThatPlayer), None) => true,
        (None, Some(_)) => {
            let Some(path) = crate::references::player_path(who) else {
                return Err(operand("sacrifice_filter", "chooser"));
            };
            // References are keyed by the original nodes.
            let names_chooser = |set: &ast::ObjectFilter| {
                matches!(set.controlled_by.as_deref(), Some(they @ ast::PlayerRef::They(_))
                    if crate::references::player(they).is_some_and(|r| r.names_member(&path)))
            };
            names_chooser(greatest.among) && greatest.copy.is_some_and(names_chooser)
        }
        _ => false,
    };
    if !chooser || greatest.copy.is_none() || population != *filter {
        return Err(operand("sacrifice_filter", "greatest:population"));
    }
    Ok(())
}

/// CR 608.2h: member `var` of a group sacrifices among the permanents it
/// controls whose stat is the greatest among those it controls.
fn member_sacrifice(
    cx: &mut StepCx<'_>,
    sacrifice: &ast::EffectSacrifice,
    selection: &ast::ObjectRefFilter,
    greatest: &GreatestAmong<'_>,
    var: u32,
) -> Result<Instruction, Failure> {
    let who = &sacrifice.who;
    let member = PlayerExpr::Is {
        who: Ref::BoundVar { id: var },
    };
    let player = pilot_player(cx, who)?;
    if player != member {
        return Err(operand("sacrifice_filter", "member"));
    }
    let count = pilot_amount(cx, &selection.count)?;
    let mut source_filter = greatest.rest.clone();
    let other = referent::other_atom(cx, &selection.filter, &mut source_filter)?;
    own_population(&source_filter, greatest, who)?;
    let property = greatest.property;
    let value = pilot_amount(cx, &property.comparison.value)?;
    let member_controls = |filter: &Pred| {
        filter.0.contains(&Atom::ControlledBy {
            player: member.clone(),
        })
    };
    match value.greatest_stat() {
        Some((
            SetExpr::Matching {
                zone: kir::ZoneExpr::Battlefield,
                filter,
            },
            _,
        )) if member_controls(filter) => {}
        _ => return Err(operand("sacrifice_filter", "greatest:population")),
    }
    let mut filter = lower_sacrifice_filter(&source_filter, cx.context)?;
    filter
        .0
        .push(crate::operands::measured_property(property, value)?);
    filter.0.extend(other);
    Ok(wrap(
        cx,
        Verb::Sacrifice {
            player,
            count: Some(count),
            up_to: false,
            what: SetExpr::battlefield(filter),
        },
        sacrifice.optional.is_some(),
    ))
}
