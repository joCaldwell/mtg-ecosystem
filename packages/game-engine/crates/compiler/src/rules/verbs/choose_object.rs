//! "You choose a [filter] card from it": a choice among the cards an
//! earlier inspection of the block showed of a whole hand (CR 402.3,
//! 608.2d, 701.20a, 701.20e). It lowers to a [`kir::Node::Choose`] over
//! those cards with an empty body; the block's inspection fold gives it the
//! following instructions that read the chosen cards
//! (`compose::inspection`). "Up to N" and "you may choose" lower to a
//! minimum of zero, carried by the choice itself (CR 608.2d), so no
//! `Optional` records a decision. Objects chosen for each player, or once by
//! you, for the next instruction or "the rest" are [`keep`]'s. "Choose an opponent" binds one player the same way
//! ([`decide`]). Any other chooser, pool or quantity rejects under
//! `verb:choose-object:<detail>`.
//!
//! Pinned Comprehensive Rules 2026-11-06:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;

fn reject(detail: &str) -> Failure {
    step("choose-object", detail)
}

pub(super) fn lower(cx: &mut StepCx<'_>, s: &ast::Effect) -> Result<Instruction, Failure> {
    let ast::Effect::ChooseObject(choice) = s else {
        return Err(reject("unlowered"));
    };
    reads_only(s, &["who", "what", "optional"])?;
    if !matches!(choice.who.as_ref(), ast::PlayerRef::You(_)) {
        return Err(reject("chooser"));
    }
    let what = match choice.what.as_ref() {
        ast::AmountCounterCountOn::ObjectRef(what) => what,
        // "Choose an opponent.": one public choice of a player, read by the
        // following instructions as "that player".
        ast::AmountCounterCountOn::PlayerRef(who)
            if matches!(**who, ast::PlayerRef::AnOpponent(_)) =>
        {
            reads_only(s, &["who", "what"])?;
            let path = crate::references::player_path(who).ok_or_else(|| reject("player"))?;
            return Ok(Instruction::Kernel {
                node: decide(cx, who, Some(&path), |_, _| Ok(kir::Node::Seq(vec![])))?,
                source_block: cx.source_block,
            });
        }
        _ => return Err(reject("object")),
    };
    let ast::ObjectRef::Filter(selection) = what.as_ref() else {
        return Err(reject("object"));
    };
    let ast::ObjectRefFilter {
        filter,
        count,
        up_to,
        group_constraints: None,
        random: None,
    } = selection.as_ref()
    else {
        return Err(reject("selection"));
    };
    // The account records "it" by its printed node, so the pool is read
    // before the filter is copied without it.
    let pool = filter.from_among.as_deref().ok_or_else(|| reject("pool"))?;
    let Some((pool, owner)) = crate::references::hand_inspection(pool) else {
        return Err(reject("pool"));
    };
    let mut filter = (**filter).clone();
    filter.from_among = None;
    let ast::Amount::Fixed(count) = count.as_ref() else {
        return Err(reject("count"));
    };
    let maximum = count.value;
    if maximum < 1 {
        return Err(reject("count"));
    }
    let minimum = if *up_to == Some(true) || choice.optional.is_some() {
        0
    } else {
        maximum
    };
    let filter = crate::operands::lower_card_filter(&filter)?;
    let var = cx.vars.bind().hold();
    crate::references::inspected(s, var, owner, false);
    if let Some(looker) = crate::references::looker(pool) {
        crate::references::looked_by(var, looker);
    }
    Ok(Instruction::Kernel {
        node: kir::Node::Choose {
            var,
            chooser: kir::ChoiceBy::decision(PlayerExpr::you(cx.context)),
            domain: kir::ChoiceDomain::Objects {
                set: SetExpr::shown(pool, filter),
                minimum: kir::Amount::fixed(minimum),
                maximum: kir::Amount::fixed(maximum),
                together: None,
            },
            body: Box::new(kir::Node::Seq(vec![])),
            keep: None,
        },
        source_block: cx.source_block,
    })
}

/// A printed public choice of objects whose result later instructions read.
pub(crate) struct ObjectChoice<'a> {
    /// The objects chosen, as printed.
    what: &'a ast::ObjectRef,
    /// The players who each have a choice of their own: the choosers, or
    /// the players you choose for. `None` for one choice of yours.
    pub(crate) members: Option<&'a ast::PlayerRef>,
    /// Where the instruction prints the choice, from the instruction.
    pub(crate) at: &'static str,
}

impl ObjectChoice<'_> {
    /// Whether it chooses exactly one object, so one mention names it.
    pub(crate) fn single(&self) -> bool {
        use ast::PlayerRef as P;
        let one = |who: &ast::PlayerRef| {
            matches!(
                who,
                P::TargetOpponent(_)
                    | P::TargetPlayer(_)
                    | P::DefendingPlayer(_)
                    | P::ThatPlayer(_)
            )
        };
        let count = match self.what {
            ast::ObjectRef::Filter(selection) => Some(selection.count.as_ref()),
            ast::ObjectRef::FromPool(pick) => Some(pick.count.as_ref()),
            _ => None,
        };
        self.members.is_none_or(one)
            && matches!(count, Some(ast::Amount::Fixed(count)) if count.value == 1)
    }

    /// CR 608.2c: "one of them": the objects it is chosen from, when the
    /// text named them before.
    pub(crate) fn pool(&self) -> Option<&ast::ObjectRef> {
        match self.what {
            ast::ObjectRef::FromPool(pick) => Some(&pick.pool),
            _ => None,
        }
    }

    /// The filter the chosen objects satisfy.
    pub(crate) fn filter(&self) -> Option<&ast::ObjectFilter> {
        match self.what {
            ast::ObjectRef::Filter(selection) => Some(&selection.filter),
            ast::ObjectRef::Each(each) => Some(&each.filter),
            _ => None,
        }
    }
}

/// CR 101.4, 608.2d: "[players] choose ...", "for each player, you choose
/// ..." (the choice's own `for`, or a loop whose body is only the choice)
/// and "choose ...". CR 122.6: "[players] put [counters] on a creature they
/// control" chooses too. `None` for a secret choice, one among cards an
/// inspection showed ([`lower`]) and one of a player ([`decide`]).
pub(crate) fn object_choice(effect: &ast::Effect) -> Option<ObjectChoice<'_>> {
    if let ast::Effect::PutCounters(put) = effect {
        return counters::member_placement(put).map(|_| ObjectChoice {
            what: &put.on,
            members: put.who.as_deref(),
            at: "",
        });
    }
    if let ast::Effect::ChooseRandom(pick) = effect {
        let ast::AmountCounterCountOn::ObjectRef(what) = pick.what.as_ref() else {
            return None;
        };
        return Some(ObjectChoice {
            what,
            members: None,
            at: "",
        });
    }
    printed_choice(effect).map(|(_, printed)| printed)
}

/// The [`object_choice`] of a "choose" instruction, with that instruction.
fn printed_choice(effect: &ast::Effect) -> Option<(&ast::EffectChooseObject, ObjectChoice<'_>)> {
    use ast::PlayerRef as P;
    let (choice, members, at) = match effect {
        ast::Effect::ChooseObject(choice) => {
            let members = match (choice.who.as_ref(), choice.r#for.as_deref()) {
                (P::You(_), members) => members,
                (who, None) => Some(who),
                _ => return None,
            };
            (choice, members, "")
        }
        ast::Effect::ForEach(each) => {
            let ast::AmountCounterCountOn::PlayerRef(members) = each.each.as_ref() else {
                return None;
            };
            let [
                ast::Sentence {
                    condition: None,
                    condition_kind: None,
                    condition_position: None,
                    steps,
                    otherwise: None,
                    bindings: None,
                    after_conditional: None,
                },
            ] = each.effects.as_slice()
            else {
                return None;
            };
            let [ast::Effect::ChooseObject(choice)] = steps.as_slice() else {
                return None;
            };
            if !matches!(choice.who.as_ref(), P::You(_)) || choice.r#for.is_some() {
                return None;
            }
            (choice, Some(members.as_ref()), "/effects/0/steps/0")
        }
        _ => return None,
    };
    let ast::AmountCounterCountOn::ObjectRef(what) = choice.what.as_ref() else {
        return None;
    };
    let found = ObjectChoice { what, members, at };
    (choice.secret.is_none()
        && (found.pool().is_some()
            || found
                .filter()
                .is_some_and(|filter| filter.from_among.is_none())))
    .then_some((choice, found))
}

/// CR 101.4, 101.4c, 608.2d: a public choice of objects ([`object_choice`])
/// whose binding the following instructions read. A choice with members is
/// made once for each of them in APNAP order, among the objects that member
/// controls or the cards in that member's graveyard. The set is a count
/// ("up to two creatures", "six lands") or one permanent of each listed
/// permanent type, one permanent filling several types (Tragic Arrogance
/// ruling 2015-06-22). `None` for a choice that is [`lower`]'s.
pub(super) fn keep(
    cx: &mut StepCx<'_>,
    s: &ast::Effect,
) -> Result<
    Option<(
        kir::ChoiceBy,
        kir::ChoiceDomain,
        crate::operands::ChosenObjects,
    )>,
    Failure,
> {
    use ast::PlayerRef as P;
    let Some((choice, printed)) = printed_choice(s) else {
        return Ok(None);
    };
    // CR 608.2d: "you may choose" takes none to decline.
    let may = printed.members.is_none() && choice.optional.is_some();
    if printed.at.is_empty() {
        let read = ["who", "what", "for", "perPermanentType", "optional"];
        reads_only(s, &read[..if may { 5 } else { 4 }])?;
    } else {
        reads_only(s, &["each", "effects", "processing"])?;
        if choice.optional.is_some() || choice.decided_by.is_some() || choice.for_each.is_some() {
            return Err(reject("selection"));
        }
    }
    if let ast::ObjectRef::FromPool(pick) = printed.what {
        return one_of(cx, s, &printed, pick, may).map(Some);
    }
    let filter = printed.filter().ok_or_else(|| reject("object"))?;
    let count = match (printed.what, choice.per_permanent_type.as_deref()) {
        (ast::ObjectRef::Each(_), Some(_)) => None,
        (ast::ObjectRef::Filter(selection), None)
            if selection.group_constraints.is_none() && selection.random.is_none() =>
        {
            Some((
                selection.count.as_ref(),
                may || selection.up_to == Some(true),
            ))
        }
        _ => return Err(reject("selection")),
    };
    let step = crate::references::step_path(s).map(|step| format!("{step}{}", printed.at));
    let Some(members) = printed.members else {
        if count.is_none() {
            return Err(reject("pool"));
        }
        let set = public_pool(cx, filter)?.ok_or_else(|| reject("pool"))?;
        let domain = selected(set.clone(), count, choice.per_permanent_type.as_deref())?;
        return Ok(Some((
            kir::ChoiceBy::decision(PlayerExpr::you(cx.context)),
            domain,
            crate::operands::ChosenObjects {
                rest: Some(set),
                single: printed.single(),
                step,
                ..Default::default()
            },
        )));
    };
    let players = pilot_player(cx, members)?;
    let you_choose = matches!(choice.who.as_ref(), P::You(_));
    if you_choose && !matches!(members, P::EachPlayer(_) | P::EachOpponent(_)) {
        return Err(reject("chooser"));
    }
    let path = crate::references::player_path(members).ok_or_else(|| reject("chooser"))?;
    if printed.single()
        && filter.controlled_by.is_none()
        && let Some(set) = public_pool(cx, filter)?
    {
        return Ok(Some((
            kir::ChoiceBy::decision(players),
            selected(set.clone(), count, None)?,
            crate::operands::ChosenObjects {
                rest: Some(set),
                single: true,
                step,
                ..Default::default()
            },
        )));
    }
    let member = cx.vars.bind_named(&path);
    let subject = PlayerExpr::Is {
        who: Ref::BoundVar { id: member.id() },
    };
    let (set, rest) = member_pool(cx, filter, members, &players, &subject)?;
    let domain = selected(set, count, choice.per_permanent_type.as_deref())?;
    Ok(Some((
        kir::ChoiceBy::Each {
            member: member.hold(),
            players: players.clone(),
            decider: you_choose.then(|| PlayerExpr::you(cx.context)),
            start: None,
            vote: false,
            secret: false,
        },
        domain,
        crate::operands::ChosenObjects {
            rest: rest.map(SetExpr::battlefield),
            single: printed.single(),
            whose: (players != PlayerExpr::EachPlayer).then_some(players),
            step,
            ..Default::default()
        },
    )))
}

/// CR 608.2c-d: "choose one of them", by you or one other player, among the
/// objects an earlier instruction left where every player sees them.
fn one_of(
    cx: &mut StepCx<'_>,
    s: &ast::Effect,
    printed: &ObjectChoice<'_>,
    pick: &ast::ObjectRefFromPool,
    may: bool,
) -> Result<
    (
        kir::ChoiceBy,
        kir::ChoiceDomain,
        crate::operands::ChosenObjects,
    ),
    Failure,
> {
    if !printed.at.is_empty() || pick.random.is_some() || pick.group_constraints.is_some() {
        return Err(reject("selection"));
    }
    let chooser = match printed.members {
        None => PlayerExpr::you(cx.context),
        Some(who) => pilot_player(cx, who)?,
    };
    if chooser.is_group() {
        return Err(reject("chooser"));
    }
    let set = named::live(cx, &pick.pool)?.ok_or_else(|| reject("pool"))?;
    let up_to = may || pick.up_to.is_some();
    Ok((
        kir::ChoiceBy::decision(chooser),
        selected(set.clone(), Some((&pick.count, up_to)), None)?,
        crate::operands::ChosenObjects {
            rest: Some(set),
            single: printed.single(),
            step: crate::references::step_path(s),
            ..Default::default()
        },
    ))
}

/// CR 400.2, 608.2d: the permanents or graveyard cards `filter` describes,
/// which every player sees. `None` for a hidden zone.
pub(super) fn public_pool(
    cx: &mut StepCx<'_>,
    filter: &ast::ObjectFilter,
) -> Result<Option<SetExpr>, Failure> {
    match filter.zone.as_deref().map(|zone| zone.zone) {
        None => {}
        Some(ast::Zone::Battlefield) => {
            let mut there = filter.clone();
            there.zone = None;
            return Ok(Some(SetExpr::battlefield(pilot_filter_relative(
                cx, &there, None,
            )?)));
        }
        Some(_) => return graveyard_filter(cx, filter, None),
    }
    Ok(Some(SetExpr::battlefield(pilot_filter_relative(
        cx, filter, None,
    )?)))
}

/// CR 608.2c: one member's own objects matching `filter`: the permanents
/// they control or the cards in their graveyard, and the pool "the rest"
/// reads. "With the greatest [stat]" keeps every tied object (CR 608.2d)
/// and leaves no rest to name.
pub(super) fn member_pool(
    cx: &mut StepCx<'_>,
    filter: &ast::ObjectFilter,
    members: &ast::PlayerRef,
    players: &PlayerExpr,
    subject: &PlayerExpr,
) -> Result<(SetExpr, Option<Pred>), Failure> {
    use ast::PlayerRef as P;
    if filter.zone.is_some() {
        if referent::zone_owner(cx, filter)?.as_ref() != Some(subject) {
            return Err(reject("pool"));
        }
        let Some(SetExpr::Matching { mut filter, .. }) =
            graveyard_filter(cx, filter, Some(subject.clone()))?
        else {
            return Err(reject("pool"));
        };
        filter.0.push(Atom::OwnedBy {
            player: subject.clone(),
        });
        return Ok((
            SetExpr::Matching {
                zone: kir::ZoneExpr::Graveyards,
                filter,
            },
            None,
        ));
    }
    // CR 608.2c: "they" is the choosing member of a printed group, or the
    // one player the instruction names.
    if let Some(they @ P::They(_)) = filter.controlled_by.as_deref()
        && !matches!(members, P::EachPlayer(_) | P::EachOpponent(_))
        && referent::player(cx, they)?.as_ref() != Some(players)
    {
        return Err(reject("pool"));
    }
    let own = Atom::ControlledBy {
        player: subject.clone(),
    };
    let Some(greatest) = crate::operands::greatest_among(filter)? else {
        let pool = pilot_filter_relative(cx, filter, Some(subject))?;
        if !pool.0.contains(&own) {
            return Err(reject("pool"));
        }
        let rest = Pred(
            pool.0
                .iter()
                .filter(|atom| **atom != own)
                .cloned()
                .collect(),
        );
        return Ok((SetExpr::battlefield(pool), Some(rest)));
    };
    // The archive repeats the population on the set, so each chosen object
    // is a member of it.
    let Some(copy) = greatest.copy else {
        return Err(reject("greatest"));
    };
    let mut pool = pilot_filter_relative(cx, copy, Some(subject))?;
    if !pool.0.contains(&own) {
        return Err(reject("pool"));
    }
    let var = cx.vars.bind().id();
    let measured = greatest.compare(var, SetExpr::battlefield(pool.clone()))?;
    for atom in lower_filter(&greatest.rest, cx.context)?.0 {
        if !pool.0.contains(&atom) {
            pool.0.push(atom);
        }
    }
    pool.0.push(measured);
    Ok((SetExpr::battlefield(pool), None))
}

/// The printed quantity of a choice among `set`, or one per listed type.
pub(super) fn selected(
    set: SetExpr,
    count: Option<(&ast::Amount, bool)>,
    per_type: Option<&ast::EffectChooseObjectPerPermanentType>,
) -> Result<kir::ChoiceDomain, Failure> {
    let Some((count, up_to)) = count else {
        // CR 110.4: "each permanent type" is the six permanent types.
        return Ok(kir::ChoiceDomain::PerType {
            set,
            types: match per_type.and_then(|each| each.types.as_ref()) {
                None => kir::CardTypeName::PERMANENT.to_vec(),
                Some(types) => types
                    .iter()
                    .map(|name| {
                        kir::CardTypeName::PERMANENT
                            .into_iter()
                            .find(|kind| kind.name().eq_ignore_ascii_case(name))
                            .ok_or_else(|| reject("type"))
                    })
                    .collect::<Result<_, _>>()?,
            },
        });
    };
    let count = match count {
        ast::Amount::Fixed(count) => count,
        // CR 107.1c: "any number", zero included.
        ast::Amount::Chosen(any) if any.minimum == 0 && any.maximum.is_none() => {
            return Ok(kir::ChoiceDomain::Objects {
                minimum: kir::Amount::fixed(0),
                maximum: kir::Amount::Count { set: set.clone() },
                set,
                together: None,
            });
        }
        _ => return Err(reject("count")),
    };
    if count.value < 1 {
        return Err(reject("count"));
    }
    Ok(kir::ChoiceDomain::Objects {
        set,
        minimum: kir::Amount::fixed(if up_to { 0 } else { count.value }),
        maximum: kir::Amount::fixed(count.value),
        together: None,
    })
}

/// CR 608.2d: you, or an opponent you choose as the effect is applied, for
/// the instructions of `body`. With `block`, the account's path of `who`,
/// the body is the rest of the block: its later instructions name the
/// chosen player by that path, and the inspection fold moves them in
/// (`compose::inspection`).
pub(super) fn decide(
    cx: &mut StepCx<'_>,
    who: &ast::PlayerRef,
    block: Option<&str>,
    body: impl FnOnce(&mut StepCx<'_>, PlayerExpr) -> Result<kir::Node, Failure>,
) -> Result<kir::Node, Failure> {
    let you = PlayerExpr::you(cx.context);
    match who {
        ast::PlayerRef::You(_) => body(cx, you),
        ast::PlayerRef::AnOpponent(_) => {
            let chosen = cx.vars.bind();
            let named = PlayerExpr::Is {
                who: Ref::BoundVar { id: chosen.id() },
            };
            let node = kir::Node::Choose {
                var: chosen.id(),
                chooser: kir::ChoiceBy::decision(you),
                domain: kir::ChoiceDomain::Players {
                    players: PlayerExpr::opponents(cx.context),
                    minimum: kir::Amount::fixed(1),
                    maximum: kir::Amount::fixed(1),
                },
                body: Box::new(body(cx, named)?),
                keep: None,
            };
            if let Some(path) = block {
                chosen.name_opponent(path);
                chosen.hold();
            }
            Ok(node)
        }
        _ => Err(reject("player")),
    }
}
