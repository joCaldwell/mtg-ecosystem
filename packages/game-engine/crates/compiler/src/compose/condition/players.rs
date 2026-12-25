//! Player, turn/phase, hand-size, life-total, player-counter, and designation condition clauses.

use mtg_contracts::kir::{self, Cond, PlayerExpr};

use super::{Site, compare_amounts, compared, fixed, fixed_compare, is_zone, not, require};
use crate::ast;
use crate::compose::{Context, Failure, VarIds, present_fields, variant};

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
    hand: &ast::ConditionCardsInHand,
) -> Result<Cond, Failure> {
    let ast::ConditionCardsInHand { who, comparison } = hand;
    let of = one_of(site, &format!("{path}/who"), who)?;
    if let ast::Amount::Count(count) = comparison.value.as_ref() {
        let of_you = &count.of;
        require(
            site,
            present_fields(of_you) == ["cls", "zone"]
                && of_you.cls == Some(ast::ObjectFilterCls::Card)
                && (of_you.zone.as_deref()).is_some_and(|z| is_zone(z, ast::Zone::Hand, true)),
            "comparison",
        )?;
        let you = OneOf::Is(site.you.clone());
        return than(site, of, comparison.op, you, &|player| {
            Ok(hand_size(player))
        });
    }
    let (cmp, n) = compared(site, comparison)?;
    those(site, of, &|player| {
        Ok(fixed_compare(hand_size(player), cmp, n.clone()))
    })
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
            // CR 603.4: "that opponent" never has less life than themself, so
            // "another of your opponents" needs no exclusion.
            let other = match another_opponent(&other.of) {
                Some(than) => {
                    require(
                        site,
                        comparison.op == ast::ComparisonOp::Gt
                            && event_participant(site, who)? == event_participant(site, than)?,
                        "comparison",
                    )?;
                    OneOf::Some(PlayerExpr::opponents_of(site.you.clone()))
                }
                None => one_of(site, &format!("{path}/comparison/value/of"), &other.of)?,
            };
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
    let reject = |what: &str| (site.reject)(what);
    let ast::ConditionDesignation { who, designation } = held;
    let designation = match designation {
        ast::PlayerDesignation::Monarch => kir::PlayerDesignation::Monarch,
        ast::PlayerDesignation::CitySBlessing => kir::PlayerDesignation::CitysBlessing,
        other @ (ast::PlayerDesignation::Initiative | ast::PlayerDesignation::EnduringStory) => {
            return Err(reject(&format!("designation:{}", other.as_str())));
        }
    };
    let of = one_of(site, &format!("{path}/who"), who)?;
    those(site, of, &|players| {
        Ok(Cond::Designated {
            designation,
            players,
        })
    })
}

/// A printed player at `path`: "you", each opponent or player, or "that
/// player" at a trigger whose event names one.
pub(super) fn player(
    site: &Site<'_>,
    path: &str,
    who: &ast::PlayerRef,
) -> Result<PlayerExpr, Failure> {
    let lowered = match who {
        ast::PlayerRef::You(_) => site.you.clone(),
        ast::PlayerRef::EachOpponent(_) => PlayerExpr::opponents_of(site.you.clone()),
        ast::PlayerRef::EachPlayer(_) => PlayerExpr::EachPlayer,
        // CR 508.5, 509.1a: of each creature a rule of declaration is on.
        ast::PlayerRef::DefendingPlayer(_) if let Some(member) = &site.defending => {
            return Ok(member.clone());
        }
        // CR 608.2c: the opponent an earlier choice named.
        ast::PlayerRef::ThatPlayer(_)
            if let Some(crate::references::Resolved {
                entry: crate::resolution::RefEntry::Ref(row),
            }) = crate::references::player(who)
                && let crate::resolution::ResolvedRef::BoundVar(bound) = row.r#ref.as_ref()
                && let Some(id) = site.vars.opponent_at(&bound.id) =>
        {
            return Ok(PlayerExpr::Is {
                who: kir::Ref::BoundVar { id },
            });
        }
        // CR 603.2, 608.2h: the player the account or the event names.
        _ => {
            return match site.resolved {
                Some(resolved) => resolved(path)?.ok_or_else(|| (site.reject)("player")),
                None => event_participant(site, who),
            };
        }
    };
    if let Some(resolved) = site.resolved {
        require(site, resolved(path)? == Some(lowered.clone()), "player")?;
    }
    Ok(lowered)
}

/// "Another of your opponents" beside "that opponent": the player it sets
/// aside.
pub(in super::super) fn another_opponent(who: &ast::PlayerRef) -> Option<&ast::PlayerRef> {
    let ast::PlayerRef::Filtered(who) = who else {
        return None;
    };
    let than = who.filter.other_than.as_deref()?;
    (who.random.is_none()
        && matches!(*who.base, ast::PlayerRef::AnOpponent(_))
        && crate::operands::player_filter_fields(&who.filter) == ["otherThan"]
        && matches!(than, ast::PlayerRef::ThatPlayer(_)))
    .then_some(than)
}

fn event_participant(site: &Site<'_>, who: &ast::PlayerRef) -> Result<PlayerExpr, Failure> {
    crate::references::player(who)
        .and_then(|answer| answer.event_role())
        .filter(|&role| {
            site.event_pattern
                .is_some_and(|pattern| pattern.supplies_player(role))
        })
        .map(PlayerExpr::event)
        .ok_or_else(|| (site.reject)("player"))
}

/// Whom a printed player names in a condition: one player, or several asked
/// one by one (CR 102.2-102.3).
#[derive(Clone)]
pub(super) enum OneOf {
    Is(PlayerExpr),
    /// "A player", "an opponent": at least one of them.
    Some(PlayerExpr),
    /// "Each player", "each opponent".
    Each(PlayerExpr),
}

pub(super) fn one_of(site: &Site<'_>, path: &str, who: &ast::PlayerRef) -> Result<OneOf, Failure> {
    let opponents = || PlayerExpr::opponents_of(site.you.clone());
    Ok(match who {
        ast::PlayerRef::APlayer(_) => OneOf::Some(PlayerExpr::EachPlayer),
        ast::PlayerRef::AnOpponent(_) => OneOf::Some(opponents()),
        ast::PlayerRef::EachPlayer(_) => OneOf::Each(PlayerExpr::EachPlayer),
        ast::PlayerRef::EachOpponent(_) => OneOf::Each(opponents()),
        who => OneOf::Is(player(site, path, who)?),
    })
}

/// What `test` says of one player, asked of whom `of` names.
pub(super) fn those(
    site: &Site<'_>,
    of: OneOf,
    test: &dyn Fn(PlayerExpr) -> Result<Cond, Failure>,
) -> Result<Cond, Failure> {
    let (players, each) = match of {
        OneOf::Is(player) => return test(player),
        OneOf::Some(players) => (players, false),
        OneOf::Each(players) => (players, true),
    };
    let member = site.vars.bind();
    let held = test(PlayerExpr::Is {
        who: kir::Ref::BoundVar { id: member.id() },
    })?;
    let some = |held| Cond::some_player(member.id(), players, held);
    Ok(match each {
        true => not(some(not(held))),
        false => some(held),
    })
}

/// CR 608.2c, 608.2h: one player's number against another's.
pub(super) fn than(
    site: &Site<'_>,
    left: OneOf,
    op: ast::ComparisonOp,
    right: OneOf,
    read: &dyn Fn(PlayerExpr) -> Result<kir::Amount, Failure>,
) -> Result<Cond, Failure> {
    those(site, left, &|one| {
        those(site, right.clone(), &|other| {
            Ok(compare_amounts(read(one.clone())?, op, read(other)?))
        })
    })
}

/// CR 608.2c, 608.2h: the players a printed filter leaves of its group, each
/// tested alone. Only a resolving instruction can supply a player `excluded`.
pub(crate) fn who(
    filtered: &ast::PlayerRefFiltered,
    you: PlayerExpr,
    vars: &VarIds,
    excluded: Option<PlayerExpr>,
) -> Result<PlayerExpr, Failure> {
    let reject = |detail: &str| crate::operands::operand("player", detail);
    if filtered.random.is_some() {
        return Err(reject("random"));
    }
    let players = match &*filtered.base {
        ast::PlayerRef::EachOpponent(_) => PlayerExpr::opponents_of(you.clone()),
        ast::PlayerRef::EachPlayer(_) => PlayerExpr::EachPlayer,
        other => return Err(reject(&format!("base:{}", variant(other)))),
    };
    let set = |filter: &ast::ObjectFilter, controller: Option<PlayerExpr>| {
        super::public_set(filter, &you, controller, vars, || {
            reject("controls:controller")
        })
    };
    let site = plain_site(you.clone(), &set, &reject, vars);
    let member = vars.bind();
    let var = member.id();
    let condition = match excluded {
        Some(excluded) => not(Cond::Among {
            player: PlayerExpr::Is {
                who: kir::Ref::BoundVar { id: var },
            },
            players: excluded,
        }),
        None => passes(&site, &filtered.filter, var)?,
    };
    Ok(PlayerExpr::Where {
        players: Box::new(players),
        var,
        condition: Box::new(condition),
    })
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

/// CR 122.1f, 608.2h: what a printed player filter asks of the member `var`.
fn passes(site: &Site<'_>, filter: &ast::PlayerFilter, var: u32) -> Result<Cond, Failure> {
    if crate::compose::reads_player_history(filter) {
        let player = kir::HistoryPlayer::BoundVar { id: var };
        return crate::compose::player_history(filter, player, site.reject);
    }
    let player = PlayerExpr::Is {
        who: kir::Ref::BoundVar { id: var },
    };
    let against = |held: kir::Amount, comparison: &ast::Comparison| {
        let value = super::board::amount(site, "", &comparison.value)?;
        Ok(compare_amounts(held, comparison.op, value))
    };
    let fields = crate::operands::player_filter_fields(filter);
    match fields.as_slice() {
        ["controls"] if let Some(controls) = &filter.controls => {
            let set = (site.set)(&controls.filter, Some(player))?;
            against(kir::Amount::Count { set }, &controls.comparison)
        }
        ["handSize"] if let Some(comparison) = &filter.hand_size => {
            against(hand_size(player), comparison)
        }
        ["lifeTotal"] if let Some(comparison) = &filter.life_total => {
            against(kir::Amount::LifeOf { player }, comparison)
        }
        ["counterConstraints"] if let Some([held]) = filter.counter_constraints.as_deref() => {
            let counter = crate::operands::named_player_counter(&held.counter)
                .ok_or_else(|| (site.reject)("counter_constraints:kind"))?;
            let counter = Some(counter);
            against(
                kir::Amount::PlayerCounters { player, counter },
                &held.comparison,
            )
        }
        ["choseOption"] if let Some(chosen) = &filter.chose_option => {
            crate::operands::given_word(var, &chosen.option)
                .ok_or_else(|| (site.reject)("choseOption"))
        }
        ["friendOrFoe"] if let Some(word) = filter.friend_or_foe => {
            crate::operands::given_word(var, word.as_str())
                .ok_or_else(|| (site.reject)("friendOrFoe"))
        }
        _ => Err((site.reject)(&format!("filter:{}", fields.join("+")))),
    }
}
