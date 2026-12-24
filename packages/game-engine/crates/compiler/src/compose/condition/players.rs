//! Player, turn/phase, hand-size, life-total, player-counter, and designation condition clauses.

use mtg_contracts::kir::{self, Cmp, Cond, PlayerExpr};

use super::{ReadAt, Site, bound, compared, fixed, fixed_compare, is_zone, not, require};
use crate::ast;
use crate::compose::{Failure, present_fields};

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
                    players: turn_player(site, &format!("{path}/whose"), who)?,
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
    let hand_size = |of| kir::Amount::Count {
        set: kir::SetExpr::Matching {
            zone: kir::ZoneExpr::Hand { of },
            filter: kir::Pred::default(),
        },
    };
    if let ast::Amount::Count(count) = comparison.value.as_ref() {
        let of = &count.of;
        require(
            site,
            site.at == ReadAt::Resolution
                && present_fields(of) == ["cls", "zone"]
                && of.cls == Some(ast::ObjectFilterCls::Card)
                && of
                    .zone
                    .as_deref()
                    .is_some_and(|z| is_zone(z, ast::Zone::Hand, true)),
            "comparison",
        )?;
        return measured(site, path, who, comparison.op, |player| {
            Ok(hand_size(player))
        });
    }
    let (cmp, n) = compared(site, comparison)?;
    Ok(fixed_compare(
        hand_size(player(site, &format!("{path}/who"), who)?),
        cmp,
        n,
    ))
}

pub(super) fn life_total(
    site: &Site<'_>,
    path: &str,
    life: &ast::ConditionLifeTotal,
) -> Result<Cond, Failure> {
    let reject = |what: &str| (site.reject)(what);
    // CR 119.1, 603.4: "if that opponent has more life than another of
    // your opponents": some opponent has less. That player, who never
    // has less life than themself, needs no exclusion.
    if site.at == ReadAt::Source
        && let ast::Amount::LifeTotal(total) = life.comparison.value.as_ref()
        && let Some(than) = another_opponent(&total.of)
    {
        let ast::ConditionLifeTotal { who, comparison } = life;
        let subject = event_participant(site, who)?;
        require(
            site,
            comparison.op == ast::ComparisonOp::Gt && event_participant(site, than)? == subject,
            "comparison",
        )?;
        let member = site.vars.bind();
        return Ok(Cond::AnyPlayer {
            var: member.id(),
            players: PlayerExpr::opponents_of(site.you.clone()),
            condition: Box::new(not(Cond::Compare {
                left: kir::Amount::LifeOf {
                    player: PlayerExpr::Is {
                        who: kir::Ref::BoundVar { id: member.id() },
                    },
                },
                cmp: Cmp::AtLeast,
                right: kir::Amount::LifeOf { player: subject },
            })),
        });
    }
    // CR 119.1, 603.4: "if [no] opponent has more life than that player":
    // some opponent of yours has more than the event's player.
    if site.at == ReadAt::Source
        && matches!(*life.who, ast::PlayerRef::AnOpponent(_))
        && let ast::Amount::LifeTotal(total) = life.comparison.value.as_ref()
        && matches!(*total.of, ast::PlayerRef::ThatPlayer(_))
    {
        require(
            site,
            life.comparison.op == ast::ComparisonOp::Gt,
            "comparison",
        )?;
        let than = event_participant(site, &total.of)?;
        let member = site.vars.bind();
        return Ok(Cond::AnyPlayer {
            var: member.id(),
            players: PlayerExpr::opponents_of(site.you.clone()),
            condition: Box::new(not(Cond::Compare {
                left: kir::Amount::LifeOf { player: than },
                cmp: Cmp::AtLeast,
                right: kir::Amount::LifeOf {
                    player: PlayerExpr::Is {
                        who: kir::Ref::BoundVar { id: member.id() },
                    },
                },
            })),
        });
    }
    let ast::ConditionLifeTotal { who, comparison } = life;
    if let ast::Amount::LifeTotal(total) = comparison.value.as_ref() {
        require(
            site,
            site.at == ReadAt::Resolution && matches!(*total.of, ast::PlayerRef::You(_)),
            "comparison",
        )?;
        return measured(site, path, who, comparison.op, |player| {
            Ok(kir::Amount::LifeOf { player })
        });
    }
    if let Some(some) = some_player(site, who, comparison, |player| kir::Amount::LifeOf {
        player,
    })? {
        return Ok(some);
    }
    let who = player(site, &format!("{path}/who"), who)?;
    // CR 103.4: "at least N life more than your starting life
    // total"; the measure is zero when the total is not above it.
    if let ast::Amount::Plus(plus) = comparison.value.as_ref() {
        let ast::AmountPlus { a, b } = plus.as_ref();
        let ast::Amount::StartingLifeTotal(start) = a.as_ref() else {
            return Err(reject("life_total"));
        };
        let ast::AmountStartingLifeTotal { of } = start.as_ref();
        require(
            site,
            who == site.you && matches!(of.as_ref(), ast::PlayerRef::You(_)),
            "life_total",
        )?;
        let (cmp, n) = bound(site, comparison.op, fixed(b))?;
        require(site, cmp == Cmp::AtLeast && n >= 1.into(), "life_total")?;
        Ok(Cond::Measured {
            measure: kir::Measure::LifeAboveStarting {},
            cmp,
            value: n,
        })
    } else {
        let (cmp, n) = compared(site, comparison)?;
        Ok(fixed_compare(kir::Amount::LifeOf { player: who }, cmp, n))
    }
}

/// CR 122.1: the counters of one kind a player has.
pub(super) fn player_counters(
    site: &Site<'_>,
    path: &str,
    counters: &ast::ConditionPlayerCounters,
) -> Result<Cond, Failure> {
    let reject = |what: &str| (site.reject)(what);
    let ast::ConditionPlayerCounters {
        who,
        counter,
        comparison,
    } = counters;
    let counter = Some(
        crate::operands::named_player_counter(counter)
            .ok_or_else(|| reject("player_counters:kind"))?,
    );
    let held = |player| kir::Amount::PlayerCounters { player, counter };
    if let Some(some) = some_player(site, who, comparison, held)? {
        return Ok(some);
    }
    require(
        site,
        !matches!(
            who.as_ref(),
            ast::PlayerRef::EachPlayer(_) | ast::PlayerRef::EachOpponent(_)
        ),
        "player_counters:each",
    )?;
    let who = turn_player(site, &format!("{path}/who"), who)?;
    let (cmp, n) = compared(site, comparison)?;
    Ok(fixed_compare(held(who), cmp, n))
}

/// CR 726.3, 702.131c: test membership, even for a single holder.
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
    Ok(Cond::Designated {
        designation,
        players: designation_players(site, &format!("{path}/who"), who)?,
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
        ast::PlayerRef::ThatPlayer(_) => event_participant(site, who)?,
        _ => return Err((site.reject)("player")),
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

/// CR 102.1, 505.1, 603.4: the turn can be compared with the player
/// named by the account, including the recorded caster of a spell.
pub(super) fn turn_player(
    site: &Site<'_>,
    path: &str,
    who: &ast::PlayerRef,
) -> Result<PlayerExpr, Failure> {
    if let Some(resolved) = site.resolved {
        return resolved(path)?.ok_or_else(|| (site.reject)("player"));
    }
    if matches!(who, ast::PlayerRef::They(_) | ast::PlayerRef::ThatPlayer(_))
        && site.event_pattern.is_some()
    {
        return event_participant(site, who);
    }
    player(site, path, who)
}

/// CR 726.3: the players a designation read tests. "an opponent" and "a
/// player" ask whether some member holds it, which is membership in the
/// domain; that reading is local to this leaf. "each ..." rejects: for a
/// designation several players can hold (CR 702.131c, 702.195b) it means all
/// of them do.
fn designation_players(
    site: &Site<'_>,
    path: &str,
    who: &ast::PlayerRef,
) -> Result<PlayerExpr, Failure> {
    match who {
        ast::PlayerRef::AnOpponent(_) => Ok(PlayerExpr::opponents_of(site.you.clone())),
        ast::PlayerRef::APlayer(_) => Ok(PlayerExpr::EachPlayer),
        ast::PlayerRef::EachOpponent(_) | ast::PlayerRef::EachPlayer(_) => {
            Err((site.reject)("designation:each"))
        }
        ast::PlayerRef::You(_) | ast::PlayerRef::ThatPlayer(_) => player(site, path, who),
        _ => Err((site.reject)("player")),
    }
}

/// CR 102.2-102.3: "a player" or "an opponent" whose public measure passes
/// the comparison: some member of the domain. `None` for any other player.
fn some_player(
    site: &Site<'_>,
    who: &ast::PlayerRef,
    comparison: &ast::Comparison,
    read: impl Fn(PlayerExpr) -> kir::Amount,
) -> Result<Option<Cond>, Failure> {
    let players = match who {
        ast::PlayerRef::APlayer(_) => PlayerExpr::EachPlayer,
        ast::PlayerRef::AnOpponent(_) => PlayerExpr::opponents_of(site.you.clone()),
        _ => return Ok(None),
    };
    let (cmp, n) = compared(site, comparison)?;
    let member = site.vars.bind();
    let measure = read(PlayerExpr::Is {
        who: kir::Ref::BoundVar { id: member.id() },
    });
    Ok(Some(Cond::AnyPlayer {
        var: member.id(),
        players,
        condition: Box::new(fixed_compare(measure, cmp, n)),
    }))
}

/// CR 102.2–3, 608.2c,h: compare one player's measure with yours.
/// An indefinite player ranges over the domain,
/// whereas "that player" names the account's earlier choice.
pub(super) fn measured(
    site: &Site<'_>,
    path: &str,
    who: &ast::PlayerRef,
    op: ast::ComparisonOp,
    read: impl Fn(PlayerExpr) -> Result<kir::Amount, Failure>,
) -> Result<Cond, Failure> {
    use crate::resolution::{RefEntry, ResolvedRef};
    use ast::ComparisonOp::*;
    let domain = match who {
        ast::PlayerRef::APlayer(_) if site.at == ReadAt::Resolution => Some(PlayerExpr::EachPlayer),
        ast::PlayerRef::AnOpponent(_) => Some(PlayerExpr::opponents_of(site.you.clone())),
        _ => None,
    };
    let member = domain.map(|players| (players, site.vars.bind()));
    let subject = if let Some((_, var)) = &member {
        PlayerExpr::Is {
            who: kir::Ref::BoundVar { id: var.id() },
        }
    } else if site.at == ReadAt::Resolution
        && matches!(who, ast::PlayerRef::ThatPlayer(_))
        && let Some(crate::references::Resolved {
            entry: RefEntry::Ref(row),
        }) = crate::references::player(who)
        && let ResolvedRef::BoundVar(bound) = row.r#ref.as_ref()
        && let Some(id) = site.vars.opponent_at(&bound.id)
    {
        PlayerExpr::Is {
            who: kir::Ref::BoundVar { id },
        }
    } else {
        player(site, &format!("{path}/who"), who)?
    };
    let mut left = read(subject)?;
    let mut right = read(site.you.clone())?;
    let test = if site.at == ReadAt::Resolution {
        // CR 107.1b: use the next integer for a strict bound. Keep both
        // reads positive in the condition tree so absence stays unknown.
        let cmp = match op {
            Ge => Cmp::AtLeast,
            Le => Cmp::AtMost,
            Eq => Cmp::Exactly,
            Gt | Lt => {
                if op == Lt {
                    std::mem::swap(&mut left, &mut right);
                }
                right = kir::Amount::Sum {
                    terms: vec![right, kir::Amount::fixed(1)],
                };
                Cmp::AtLeast
            }
        };
        Cond::Compare { left, cmp, right }
    } else {
        // CR 603.4, 611.3a: outside resolution only control_count calls
        // this helper. Both battlefield counts are always present and
        // these sites read counts directly, without arithmetic.
        require(site, op == Gt, "comparison")?;
        not(Cond::Compare {
            left,
            cmp: Cmp::AtMost,
            right,
        })
    };
    Ok(match member {
        Some((players, var)) => Cond::AnyPlayer {
            var: var.id(),
            players,
            condition: Box::new(test),
        },
        None => test,
    })
}
