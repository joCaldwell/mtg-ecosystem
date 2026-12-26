//! Player, turn/phase, hand-size, life-total, player-counter, and designation condition clauses.

use mtg_contracts::kir::{self, Cond, PlayerExpr};

use super::{Site, compare_amounts, compared, fixed, fixed_compare, not, require};
use crate::ast;
use crate::compose::{Context, Failure, VarIds, present_fields};
use crate::operands::Who;

/// CR 500.8, 505.1, 603.4: "if it's [your / the first] combat phase
/// [of the turn]".
pub(super) fn current_phase(
    site: &Site<'_>,
    path: &str,
    now: &ast::ConditionCurrentPhase,
) -> Result<Cond, Failure> {
    let reject = |what: &str| (site.reject)(what);
    let ast::ConditionCurrentPhase {
        phase,
        whose,
        ordinal,
    } = now;
    let ordinal = ordinal
        .map(|n| u32::try_from(n).ok().and_then(std::num::NonZeroU32::new))
        .map(|n| n.ok_or_else(|| reject("current_phase:ordinal")))
        .transpose()?;
    let phase = Cond::CurrentPhase {
        phase: crate::operands::phase_kind(*phase),
        ordinal,
    };
    Ok(match whose {
        None => phase,
        Some(who) => Cond::All {
            conditions: vec![
                phase,
                Cond::Among {
                    player: PlayerExpr::active(),
                    players: player(site, &format!("{path}/whose"), who)?,
                },
            ],
        },
    })
}

/// CR 402.3: a player's hand size is public.
pub(super) fn cards_in_hand(
    site: &Site<'_>,
    path: &str,
    who: &ast::PlayerRef,
    comparison: &ast::Comparison,
) -> Result<Cond, Failure> {
    let of = one_of(site, &format!("{path}/who"), who)?;
    if let ast::Amount::Count(count) = comparison.value.as_ref() {
        let yours = matches!(whole_hand(&count.of), Some(Some(ast::ZoneRefOwner::Your)));
        require(site, count.who.is_none() && yours, "comparison")?;
        let you = Who::One(site.you.clone());
        return than(site, of, comparison.op, you, &|player| {
            Ok(hand_size(player))
        });
    }
    let (cmp, n) = compared(site, comparison)?;
    those(site, of, &|player| {
        Ok(fixed_compare(hand_size(player), cmp, n.clone()))
    })
}

/// Whose hand, if it says one, when `of` is the cards in a hand and no more.
pub(super) fn whole_hand(of: &ast::ObjectFilter) -> Option<Option<&ast::ZoneRefOwner>> {
    let zone = of.zone.as_deref()?;
    (present_fields(of) == ["cls", "zone"]
        && of.cls == Some(ast::ObjectFilterCls::Card)
        && zone.zone == ast::Zone::Hand
        && zone.position.is_none()
        && zone.depth.is_none())
    .then_some(zone.owner.as_deref())
}

fn hand_size(of: PlayerExpr) -> kir::Amount {
    kir::Amount::Count {
        set: kir::SetExpr::Matching {
            zone: kir::ZoneExpr::Hand { of },
            filter: kir::Pred::default(),
        },
    }
}

/// CR 119.1: one player's life total, against a number or another's.
pub(super) fn life_total(
    site: &Site<'_>,
    path: &str,
    life: &ast::ConditionLifeTotal,
) -> Result<Cond, Failure> {
    let ast::ConditionLifeTotal { who, comparison } = life;
    let of = one_of(site, &format!("{path}/who"), who)?;
    let total = |player| Ok(kir::Amount::LifeOf { player });
    match comparison.value.as_ref() {
        ast::Amount::LifeTotal(other) => {
            let other = one_of(site, &format!("{path}/comparison/value/of"), &other.of)?;
            than(site, of, comparison.op, other, &total)
        }
        value if fixed(value).is_none() => {
            let limit = super::board::limit(site, path, comparison)?;
            those(site, of, &|player| {
                Ok(compare_amounts(
                    total(player)?,
                    comparison.op,
                    limit.clone(),
                ))
            })
        }
        _ => {
            let (cmp, n) = compared(site, comparison)?;
            those(site, of, &|player| {
                Ok(fixed_compare(total(player)?, cmp, n.clone()))
            })
        }
    }
}

/// CR 102.2-102.3: "if you have more cards in hand than each opponent".
pub(super) fn comparison(
    site: &Site<'_>,
    path: &str,
    test: &ast::ConditionPlayerComparison,
) -> Result<Cond, Failure> {
    use ast::{ConditionPlayerComparisonOp as Op, ConditionPlayerComparisonThan as Than};
    let of = one_of(site, &format!("{path}/who"), &test.who)?;
    let op = match test.op {
        Op::Gt => ast::ComparisonOp::Gt,
        Op::Lt => ast::ComparisonOp::Lt,
    };
    let read = |player| -> Result<kir::Amount, Failure> {
        Ok(match test.quantity.as_ref() {
            ast::PlayerQuantity::CardsInHand(_) => hand_size(player),
            ast::PlayerQuantity::LifeTotal(_) => kir::Amount::LifeOf { player },
            ast::PlayerQuantity::ControlledCount(count) => kir::Amount::Count {
                set: (site.set)(&count.of, Some(player))?,
            },
        })
    };
    match test.than.as_ref() {
        Than::PlayerRef(who) => {
            let other = one_of(site, &format!("{path}/than"), who)?;
            than(site, of, op, other, &read)
        }
        // Of everyone, only the player asked about has as much (CR 107.1).
        Than::EachOtherPlayer(_) => those(site, of, &|one| {
            let as_much = match op {
                ast::ComparisonOp::Gt => ast::ComparisonOp::Ge,
                _ => ast::ComparisonOp::Le,
            };
            let member = site.vars.bind();
            let other = PlayerExpr::Is {
                who: kir::Ref::BoundVar { id: member.id() },
            };
            let players = PlayerExpr::Where {
                players: Box::new(PlayerExpr::EachPlayer),
                var: member.id(),
                condition: Box::new(compare_amounts(read(other)?, as_much, read(one)?)),
            };
            Ok(fixed_compare(
                kir::Amount::CountPlayers { players },
                kir::Cmp::Exactly,
                1.into(),
            ))
        }),
    }
}

/// CR 122.1: the counters of one kind a player has.
pub(super) fn player_counters(
    site: &Site<'_>,
    path: &str,
    counters: &ast::ConditionPlayerCounters,
) -> Result<Cond, Failure> {
    let ast::ConditionPlayerCounters {
        who,
        counter,
        comparison,
    } = counters;
    let counter = Some(
        crate::operands::named_player_counter(counter)
            .ok_or_else(|| (site.reject)("player_counters:kind"))?,
    );
    let (cmp, n) = compared(site, comparison)?;
    let of = one_of(site, &format!("{path}/who"), who)?;
    those(site, of, &|player| {
        let held = kir::Amount::PlayerCounters { player, counter };
        Ok(fixed_compare(held, cmp, n.clone()))
    })
}

/// CR 608.2c: what the preceding choice of a word gave the players named.
pub(super) fn chose_option(
    site: &Site<'_>,
    path: &str,
    chosen: &ast::ConditionChoseOption,
) -> Result<Cond, Failure> {
    let ast::ConditionChoseOption { who, option } = chosen;
    let of = one_of(site, &format!("{path}/who"), who)?;
    those(site, of, &|player| {
        let member = match player {
            PlayerExpr::Is {
                who: kir::Ref::BoundVar { id },
            } => Some(id),
            _ => None,
        };
        member
            .and_then(|member| crate::operands::given_word(member, option))
            .ok_or_else(|| (site.reject)("chose_option"))
    })
}

/// CR 726.3, 702.131c: whether one player holds it.
pub(super) fn designation(
    site: &Site<'_>,
    path: &str,
    held: &ast::ConditionDesignation,
) -> Result<Cond, Failure> {
    let ast::ConditionDesignation { who, designation } = held;
    let name = match designation {
        ast::PlayerDesignation::Monarch => kir::MarkName::Monarch,
        ast::PlayerDesignation::CitySBlessing => kir::MarkName::CitysBlessing,
        ast::PlayerDesignation::EnduringStory => kir::MarkName::EnduringStory,
        ast::PlayerDesignation::Initiative => kir::MarkName::Initiative,
    };
    let of = one_of(site, &format!("{path}/who"), who)?;
    those(site, of, &|players| {
        Ok(Cond::Marked {
            name,
            is: None,
            players,
        })
    })
}

/// CR 702.179e: a player with max speed has speed 4.
pub(super) fn max_speed(
    site: &Site<'_>,
    path: &str,
    max: &ast::ConditionMaxSpeed,
) -> Result<Cond, Failure> {
    let of = one_of(site, &format!("{path}/who"), &max.who)?;
    those(site, of, &|players| Ok(Cond::max_speed(players)))
}

/// The players a condition names, each as its site knows it.
struct Named<'a> {
    site: &'a Site<'a>,
    /// Where the player is printed.
    path: &'a str,
}

impl crate::operands::Place for Named<'_> {
    fn you(&self) -> PlayerExpr {
        self.site.you.clone()
    }
    fn member(&self) -> u32 {
        self.site.vars.bind().id()
    }
    fn vars(&self) -> Option<&VarIds<'_>> {
        Some(self.site.vars)
    }
    fn object(&mut self, _: &ast::ObjectRef) -> Result<kir::Ref, Failure> {
        Err((self.site.reject)("player"))
    }
    fn count(&mut self, _: &ast::ObjectFilter) -> Result<kir::Amount, Failure> {
        Err((self.site.reject)("player"))
    }
    fn that_one(&mut self, who: &ast::PlayerRef) -> Result<PlayerExpr, Failure> {
        let site = self.site;
        // CR 508.5, 509.1a: of each creature a rule of declaration is on.
        if let ast::PlayerRef::DefendingPlayer(_) = who
            && let Some(member) = &site.defending
        {
            return Ok(member.clone());
        }
        // CR 608.2c: the opponent an earlier choice named.
        if let ast::PlayerRef::ThatPlayer(_) = who
            && let Some(crate::references::Resolved {
                entry: crate::resolution::RefEntry::Ref(row),
            }) = crate::references::player(who)
            && let crate::resolution::ResolvedRef::BoundVar(bound) = row.r#ref.as_ref()
            && let Some(id) = site.vars.opponent_at(&bound.id)
        {
            return Ok(PlayerExpr::Is {
                who: kir::Ref::BoundVar { id },
            });
        }
        // CR 603.2, 608.2h: the player the account or the event names.
        let path = crate::references::player_path(who);
        let named = match site.resolved {
            Some(resolved) => resolved(path.as_deref().unwrap_or(self.path))?,
            None => crate::references::player(who)
                .and_then(|answer| answer.event_role())
                .filter(|&role| {
                    site.event_pattern
                        .is_some_and(|pattern| pattern.supplies_player(role))
                })
                .map(PlayerExpr::event),
        };
        // CR 506.2: the attacking player of a rule of declaration.
        match (named, who) {
            (Some(named), _) => Ok(named),
            (None, ast::PlayerRef::AttackingPlayer(_)) => Ok(PlayerExpr::active()),
            (None, _) => Err((site.reject)("player")),
        }
    }
}

/// Whom a printed player at `path` names in a condition: one player, or
/// several asked one by one.
pub(super) fn one_of(site: &Site<'_>, path: &str, who: &ast::PlayerRef) -> Result<Who, Failure> {
    // CR 508.5a, 802.2: apart from an attacker, every opponent of the player
    // whose combat it is defends, and one that fits is enough.
    if let ast::PlayerRef::DefendingPlayer(_) = who
        && site.defending.is_none()
        && crate::references::player(who)
            .is_none_or(|one| matches!(one.entry, crate::resolution::RefEntry::Evaluated(_)))
    {
        return Ok(Who::Some(PlayerExpr::opponents_of(PlayerExpr::active())));
    }
    crate::operands::players(who, &mut Named { site, path })
}

/// [`one_of`], where a clause is said of them all together.
pub(super) fn player(
    site: &Site<'_>,
    path: &str,
    who: &ast::PlayerRef,
) -> Result<PlayerExpr, Failure> {
    (one_of(site, path, who)?.doing()).ok_or_else(|| (site.reject)("player"))
}

/// What `test` says of one player, asked of whom `of` names.
pub(super) fn those(
    site: &Site<'_>,
    of: Who,
    test: &dyn Fn(PlayerExpr) -> Result<Cond, Failure>,
) -> Result<Cond, Failure> {
    let (players, each) = match of {
        Who::One(player) => return test(player),
        Who::Some(players) => (players, false),
        Who::Each(players) => (players, true),
    };
    let member = site.vars.bind();
    // CR 608.2h: "another opponent": who they are is one more thing asked.
    let (players, who) = match players {
        PlayerExpr::Where {
            players,
            var,
            condition,
        } if var == member.id() => (*players, Some(*condition)),
        players => (players, None),
    };
    let held = test(PlayerExpr::Is {
        who: kir::Ref::BoundVar { id: member.id() },
    })?;
    let some = |held| {
        let conditions = who.into_iter().chain([held]).collect::<Vec<_>>();
        let held = match <[Cond; 1]>::try_from(conditions) {
            Ok([held]) => held,
            Err(conditions) => Cond::All { conditions },
        };
        Cond::some_player(member.id(), players, held)
    };
    Ok(match each {
        true => not(some(not(held))),
        false => some(held),
    })
}

/// CR 608.2c, 608.2h: one player's number against another's.
pub(super) fn than(
    site: &Site<'_>,
    left: Who,
    op: ast::ComparisonOp,
    right: Who,
    read: &dyn Fn(PlayerExpr) -> Result<kir::Amount, Failure>,
) -> Result<Cond, Failure> {
    those(site, left, &|one| {
        those(site, right.clone(), &|other| {
            Ok(compare_amounts(read(one.clone())?, op, read(other)?))
        })
    })
}

/// The players a printed filter names itself, already read.
pub(crate) struct Whom {
    /// "Other than" these.
    pub(crate) but: Option<PlayerExpr>,
    /// CR 508.3b: those attacking the player it names.
    pub(crate) attackers: Option<PlayerExpr>,
}

/// CR 122.1f, 608.2h: what a printed player filter, beside `who`, asks of the
/// member `var`.
pub(crate) fn of_member(
    filter: &ast::PlayerFilter,
    who: Whom,
    you: PlayerExpr,
    vars: &VarIds,
    var: u32,
) -> Result<Cond, Failure> {
    let reject = |detail: &str| crate::operands::operand("player", detail);
    let set = |filter: &ast::ObjectFilter, controller: Option<PlayerExpr>| {
        super::public_set(filter, &you, controller, vars)
    };
    let site = plain_site(you.clone(), &set, &reject, vars);
    let mut asked = vec![];
    let among = |players| Cond::Among {
        player: PlayerExpr::Is {
            who: kir::Ref::BoundVar { id: var },
        },
        players,
    };
    asked.extend(who.attackers.map(among));
    asked.extend(who.but.map(among).map(not));
    passes(&site, filter, var, &mut asked)?;
    match asked.len() {
        1 => Ok(asked.remove(0)),
        _ => Ok(Cond::All { conditions: asked }),
    }
}

/// The site of words with no printed block of their own.
fn plain_site<'a>(
    you: PlayerExpr,
    set: &'a super::SetAt<'a>,
    reject: &'a dyn Fn(&str) -> Failure,
    vars: &'a VarIds,
) -> Site<'a> {
    Site {
        you,
        resolved: None,
        event_pattern: None,
        set,
        amount: None,
        reject,
        object: None,
        asker: None,
        leaf: None,
        vars,
        defending: None,
    }
}

/// CR 608.2c: a condition on what a choice around it got, which the choice's
/// own lowering reads.
pub(crate) fn of_choice(
    clause: &ast::Condition,
    context: Context,
    vars: &VarIds,
) -> Result<Cond, Failure> {
    let reject = |detail: &str| crate::operands::operand("condition", detail);
    let set = |_: &ast::ObjectFilter, _: Option<PlayerExpr>| Err(reject("set"));
    super::lower(
        &plain_site(PlayerExpr::you(context), &set, &reject, vars),
        "",
        clause,
    )
}

/// Puts every term of `filter` in `asked`, each about the member `var`.
fn passes(
    site: &Site<'_>,
    filter: &ast::PlayerFilter,
    var: u32,
    asked: &mut Vec<Cond>,
) -> Result<(), Failure> {
    for said in filter.happened.iter().flatten() {
        let player = kir::HistoryPlayer::BoundVar { id: var };
        asked.push(crate::compose::turn_facts::of_member(
            said,
            player,
            site.reject,
        )?);
    }
    for part in filter.all_of.iter().flatten() {
        passes(site, part, var, asked)?;
    }
    for field in crate::operands::player_filter_fields(filter) {
        if !matches!(
            field,
            "allOf" | "happened" | "other" | "otherThan" | "attackingPlayer"
        ) {
            asked.push(passes_one(site, filter, field, var)?);
        }
    }
    Ok(())
}

fn passes_one(
    site: &Site<'_>,
    filter: &ast::PlayerFilter,
    field: &str,
    var: u32,
) -> Result<Cond, Failure> {
    let player = PlayerExpr::Is {
        who: kir::Ref::BoundVar { id: var },
    };
    let against = |held: kir::Amount, comparison: &ast::Comparison| {
        let value = super::board::amount(site, "", &comparison.value)?;
        Ok(compare_amounts(held, comparison.op, value))
    };
    match field {
        "controls" if let Some(controls) = &filter.controls => {
            let set = (site.set)(&controls.filter, Some(player))?;
            against(kir::Amount::Count { set }, &controls.comparison)
        }
        "handSize" if let Some(comparison) = &filter.hand_size => {
            against(hand_size(player), comparison)
        }
        "lifeTotal" if let Some(comparison) = &filter.life_total => {
            against(kir::Amount::LifeOf { player }, comparison)
        }
        "counterConstraints" if let Some([held]) = filter.counter_constraints.as_deref() => {
            let counter = match &*held.counter {
                ast::ObjectFilterCounterConstraintsItemCounter::CounterSpec(spec) => {
                    kir::PlayerCounterKind::named(&spec.r#type)
                }
                _ => None,
            };
            let counter = counter.ok_or_else(|| (site.reject)("counter_constraints:kind"))?;
            let counter = Some(counter);
            against(
                kir::Amount::PlayerCounters { player, counter },
                &held.comparison,
            )
        }
        "choseOption" if let Some(chosen) = &filter.chose_option => {
            crate::operands::given_word(var, &chosen.option)
                .ok_or_else(|| (site.reject)("choseOption"))
        }
        "friendOrFoe" if let Some(word) = filter.friend_or_foe => {
            crate::operands::given_word(var, word.as_str())
                .ok_or_else(|| (site.reject)("friendOrFoe"))
        }
        _ => Err((site.reject)(&format!("filter:{}", field))),
    }
}
