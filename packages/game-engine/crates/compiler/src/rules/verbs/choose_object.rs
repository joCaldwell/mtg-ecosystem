//! "You choose a [filter] card from it": a choice among the cards an
//! earlier inspection of the block showed of a whole hand (CR 402.3,
//! 608.2d, 701.20a, 701.20e). It lowers to a [`kir::Node::Choose`] over
//! those cards with an empty body; the block's inspection fold gives it the
//! following instructions that read the chosen cards
//! (`compose::inspection`). "Up to N" and "you may choose" lower to a
//! minimum of zero, carried by the choice itself (CR 608.2d), so no
//! `Optional` records a decision. A kept set chosen for each player is
//! [`keep`]'s. "Choose an opponent" binds one player the same way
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
                node: decide(cx, who, Some(&path), |_| Ok(kir::Node::Seq(vec![])))?,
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
    Ok(Instruction::Kernel {
        node: kir::Node::Choose {
            var,
            chooser: kir::ChoiceBy::decision(PlayerExpr::you(cx.context)),
            domain: kir::ChoiceDomain::Objects {
                set: SetExpr::Revealed {
                    var: pool,
                    filter,
                    except: None,
                },
                minimum: kir::Amount::fixed(minimum),
                maximum: kir::Amount::fixed(maximum),
            },
            body: Box::new(kir::Node::Seq(vec![])),
        },
        source_block: cx.source_block,
    })
}

/// CR 101.4, 101.4c, 608.2d: "[players] choose [a kept set] from among the
/// permanents they control" ("for each player, you choose from among the
/// permanents that player controls …"): a public choice for each member in
/// APNAP order, whose binding the following "sacrifice the rest" reads.
/// The set is a count ("up to two creatures", "six lands") or one permanent
/// of each listed permanent type, one permanent filling several types
/// (Tragic Arrogance ruling 2015-06-22). `None` for a choice of yours
/// without `for`, which is [`lower`]'s.
pub(super) fn keep(
    cx: &mut StepCx<'_>,
    s: &ast::Effect,
) -> Result<Option<(kir::ChoiceBy, kir::ChoiceDomain, kir::Pred)>, Failure> {
    use ast::PlayerRef as P;
    let ast::Effect::ChooseObject(choice) = s else {
        return Ok(None);
    };
    let members = match (choice.who.as_ref(), choice.r#for.as_deref()) {
        (P::You(_), None) => return Ok(None),
        (P::You(_), Some(each @ (P::EachPlayer(_) | P::EachOpponent(_)))) => each,
        (who, None) => who,
        _ => return Err(reject("chooser")),
    };
    reads_only(s, &["who", "what", "for", "perPermanentType"])?;
    let ast::AmountCounterCountOn::ObjectRef(what) = choice.what.as_ref() else {
        return Err(reject("object"));
    };
    let (filter, count) = match (what.as_ref(), choice.per_permanent_type.as_deref()) {
        (ast::ObjectRef::Each(each), Some(_)) => (&each.filter, None),
        (ast::ObjectRef::Filter(selection), None) => match selection.as_ref() {
            ast::ObjectRefFilter {
                filter,
                count,
                up_to,
                group_constraints: None,
                random: None,
            } => (filter, Some((count, *up_to == Some(true)))),
            _ => return Err(reject("selection")),
        },
        _ => return Err(reject("object")),
    };
    if filter.zone.is_some() || filter.from_among.is_some() || filter.control.is_some() {
        return Err(reject("pool"));
    }
    let players = pilot_player(cx, members)?;
    // CR 608.2c: the pool is the member's own permanents: "they" of the
    // choosing member, or "that player" of `for`.
    let own = match (filter.controlled_by.as_deref(), choice.r#for.is_some()) {
        (Some(P::ThatPlayer(_)), true) => true,
        (Some(they @ P::They(_)), false) => {
            matches!(members, P::EachPlayer(_) | P::EachOpponent(_))
                || referent::player(cx, they)?.as_ref() == Some(&players)
        }
        _ => false,
    };
    if !own {
        return Err(reject("pool"));
    }
    let mut plain = (**filter).clone();
    plain.controlled_by = None;
    let pool = crate::operands::board_filter(&plain, cx.context, false)?;
    let member = cx.vars.bind().hold();
    let mut own_pool = pool.clone();
    own_pool.0.push(Atom::ControlledBy {
        player: PlayerExpr::Is {
            who: Ref::BoundVar { id: member },
        },
    });
    let set = SetExpr::battlefield(own_pool);
    let domain = match count {
        // CR 110.4: "each permanent type" is the six permanent types.
        None => kir::ChoiceDomain::PerType {
            set,
            types: match choice
                .per_permanent_type
                .as_deref()
                .and_then(|each| each.types.as_ref())
            {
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
        },
        Some((count, up_to)) => {
            let ast::Amount::Fixed(count) = count.as_ref() else {
                return Err(reject("count"));
            };
            if count.value < 1 {
                return Err(reject("count"));
            }
            kir::ChoiceDomain::Objects {
                set,
                minimum: kir::Amount::fixed(if up_to { 0 } else { count.value }),
                maximum: kir::Amount::fixed(count.value),
            }
        }
    };
    Ok(Some((
        kir::ChoiceBy::Each {
            member,
            players,
            decider: choice.r#for.is_some().then(|| PlayerExpr::you(cx.context)),
        },
        domain,
        pool,
    )))
}

/// CR 608.2d: you, or an opponent you choose as the effect is applied, for
/// the instructions of `body`. With `block`, the account's path of `who`,
/// the body is the rest of the block: its later instructions name the
/// chosen player by that path, and the inspection fold moves them in
/// (`compose::inspection`).
pub(super) fn decide(
    cx: &StepCx<'_>,
    who: &ast::PlayerRef,
    block: Option<&str>,
    body: impl FnOnce(PlayerExpr) -> Result<kir::Node, Failure>,
) -> Result<kir::Node, Failure> {
    let you = PlayerExpr::you(cx.context);
    match who {
        ast::PlayerRef::You(_) => body(you),
        ast::PlayerRef::AnOpponent(_) => {
            let players = cx.vars.bind();
            let member = cx.vars.bind();
            let bound = |id| PlayerExpr::Is {
                who: Ref::BoundVar { id },
            };
            let node = kir::Node::Choose {
                var: players.id(),
                chooser: kir::ChoiceBy::decision(you),
                domain: kir::ChoiceDomain::Players {
                    players: PlayerExpr::opponents(cx.context),
                    minimum: kir::Amount::fixed(1),
                    maximum: kir::Amount::fixed(1),
                },
                body: Box::new(kir::Node::ForEach {
                    var: member.id(),
                    over: kir::Domain::Players {
                        players: bound(players.id()),
                    },
                    body: Box::new(body(bound(member.id()))?),
                }),
            };
            if let Some(path) = block {
                member.name_opponent(path);
                member.hold();
                players.hold();
            }
            Ok(node)
        }
        _ => Err(reject("player")),
    }
}
