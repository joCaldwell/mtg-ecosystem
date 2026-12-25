//! Player result projections (players who drew, performed, or were unable to act).

use super::super::{Failure, PlayerExpr, Ref, StepCx, Verb, ast, kir, operand, references};
use super::keep;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PlayerResultRead {
    Drew,
    Unable,
    /// CR 608.2c, 608.2d: the members of a group "may" who said yes.
    Performed,
    /// CR 701.23a: the players who searched their library.
    Searched,
}

pub(crate) fn player_result_read(filtered: &ast::PlayerRefFiltered) -> Option<PlayerResultRead> {
    if filtered.random.is_some() {
        return None;
    }
    let filter = &filtered.filter;
    let preceding = (crate::operands::player_filter_fields(filter) == ["precedingAction"])
        .then_some(filter.preceding_action)
        .flatten();
    if crate::operands::player_filter_fields(filter) == ["searched"] {
        filter.searched.as_ref().filter(|searched| {
            matches!(&*searched.zone, ast::ZoneRef { zone: ast::Zone::Library, position: None, depth: None, owner: Some(owner) }
                if matches!(**owner, ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::Their))
        })?;
        Some(PlayerResultRead::Searched)
    } else if preceding == Some(ast::PlayerFilterPrecedingAction::Unable) {
        Some(PlayerResultRead::Unable)
    } else if preceding == Some(ast::PlayerFilterPrecedingAction::Performed) {
        Some(PlayerResultRead::Performed)
    } else if reads_draw_players(filter) {
        Some(PlayerResultRead::Drew)
    } else {
        None
    }
}

/// CR 121.2, 608.2c: this filter reads only the successful drawers.
fn reads_draw_players(filter: &ast::PlayerFilter) -> bool {
    let ast::PlayerFilter {
        all_of: None,
        damage_history: None,
        hand_size: None,
        life_total: None,
        counter_constraints: None,
        controls: None,
        life_change: None,
        chose_option: None,
        cast_history: None,
        attack_history: None,
        other_than: None,
        other: None,
        attacking_player: None,
        preceding_action: None,
        event_results: Some(result),
        friend_or_foe: None,
        searched: None,
        voted_for: None,
        zone_change_history: None,
    } = filter
    else {
        return false;
    };
    let ast::PlayerFilterEventResults { of, comparison } = result.as_ref();
    of.cls == Some(ast::ObjectFilterCls::Card)
        && crate::operands::present_fields(of) == ["cls", "relation"]
        && matches!(of.relation.as_deref(), Some(ast::ObjectRelation::EventResult(event))
        if matches!(event.as_ref(), ast::ObjectRelationEventResult {
            period: None,
            who: None,
            event: ast::ObjectRelationEventResultEvent::Draw,
            scope: ast::ObjectRelationEventResultScope::ThisWay,
        }))
        && matches!(comparison.as_ref(), ast::Comparison { op: ast::ComparisonOp::Ge, value }
            if matches!(value.as_ref(), ast::Amount::Fixed(amount) if amount.value == 1))
}

/// CR 608.2c: the account supplies the producer, and only a checked
/// instruction in the same sequence can supply its player projection.
pub(in super::super) fn reported_players(
    cx: &mut StepCx<'_>,
    who: &ast::PlayerRef,
    filtered: &ast::PlayerRefFiltered,
    read: PlayerResultRead,
) -> Result<PlayerExpr, Failure> {
    use crate::resolution::{Past, RefEntry, ResolvedRef};

    let unproved = || operand("player_result", "unproved");
    let Some(references::Resolved {
        entry: RefEntry::Ref(row),
    }) = references::player(who)
    else {
        return Err(unproved());
    };
    let ResolvedRef::Past(Past::Player(producer)) = row.r#ref.as_ref() else {
        return Err(unproved());
    };
    let base = match filtered.base.as_ref() {
        ast::PlayerRef::EachPlayer(_) => PlayerExpr::EachPlayer,
        ast::PlayerRef::EachOpponent(_) => PlayerExpr::opponents(cx.context),
        _ => return Err(unproved()),
    };
    let instructions = &cx.program.instructions;
    let searches = |instruction: &mtg_contracts::Instruction| {
        let mtg_contracts::Instruction::Kernel { node, .. } = instruction;
        node.searches_library()
    };
    let from = match read {
        PlayerResultRead::Searched => instructions.iter().rposition(searches),
        _ => references::instruction_of(producer),
    }
    .ok_or_else(unproved)?;
    let Some(instruction) = instructions.get(from) else {
        return Err(unproved());
    };
    let compatible = match (read, instruction.verb()) {
        (PlayerResultRead::Drew, Some(Verb::Draw { player, .. })) => player == &base,
        (PlayerResultRead::Unable, Some(verb)) => kir::group_movement_player(verb) == Some(&base),
        // The account proved the producer is the group's "may", which the
        // block's control wraps after it lowers (`compose::control`); the
        // kernel checker proves the wrapped step projects its players.
        (PlayerResultRead::Performed, Some(_)) => true,
        (PlayerResultRead::Searched, _) => true,
        _ => false,
    };
    if from < cx.floor.instructions || instruction.source_block() != cx.source_block || !compatible
    {
        return Err(unproved());
    }
    let id = keep(cx, from);
    let actual = PlayerExpr::Is {
        who: Ref::kept(id, kir::StepRole::Player),
    };
    Ok(match read {
        PlayerResultRead::Drew | PlayerResultRead::Performed | PlayerResultRead::Searched => actual,
        PlayerResultRead::Unable => {
            let member = cx.vars.bind();
            let var = member.id();
            PlayerExpr::Where {
                players: Box::new(base),
                var,
                condition: Box::new(kir::Cond::Not {
                    condition: Box::new(kir::Cond::Among {
                        player: PlayerExpr::Is {
                            who: Ref::BoundVar { id: var },
                        },
                        players: actual,
                    }),
                }),
            }
        }
    })
}
