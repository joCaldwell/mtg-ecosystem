//! "Destroy" (CR 701.8, 701.19c).
use super::*;

pub(super) fn lower(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    optional: bool,
    regeneration_forbidden: bool,
) -> Result<Instruction, Failure> {
    uncounted(cx)?;
    // CR 608.2h: every member of an "all"/"each" set.
    if is_set(what) {
        if optional || regeneration_forbidden {
            return Err(step("destroy", "qualified set"));
        }
        return Ok(cx.act(Verb::Destroy {
            what: destroy_set(what, cx.context)?,
            regeneration_forbidden: false,
        }));
    }
    // CR 608.2b: one announced creature, destroyed as a creature.
    if !optional && !regeneration_forbidden && is_creature_target(what) {
        return Ok(Instruction::destroy_target(
            bind_creature_target(cx.program, cx.slots, what)?,
            false,
            cx.source_block,
        ));
    }
    // CR 301.5f, 303.4m: "destroy enchanted creature".
    let what = match attached_host(cx, what, false)? {
        Some(object) => SetExpr::One { object },
        None => match referent::pronoun(cx, what)? {
            Some(pronoun) => pronoun,
            None => SetExpr::target(bind_permanent_target(cx.program, cx.slots, what)?),
        },
    };
    match (optional, regeneration_forbidden) {
        (false, forbidden) => match what {
            SetExpr::One {
                object: Ref::Target { slot },
            } => Ok(Instruction::destroy_target(
                slot,
                forbidden,
                cx.source_block,
            )),
            what => Ok(cx.act(Verb::Destroy {
                what,
                regeneration_forbidden: forbidden,
            })),
        },
        // CR 608.2d: "you may destroy target permanent".
        (true, false) => Ok(Instruction::Kernel {
            node: kir::Node::Optional {
                chooser: PlayerExpr::you(cx.context),
                node: Box::new(kir::Node::Do(Verb::Destroy {
                    what,
                    regeneration_forbidden: false,
                })),
            },
            source_block: cx.source_block,
        }),
        (true, true) => Err(step("destroy", "optional_regeneration_forbidden")),
    }
}

/// CR 120.2a, 400.7, 608.2h: the historical recipient is each candidate's
/// current controller, and the damage must be from this source incarnation.
fn destroy_set(what: &ast::ObjectRef, context: Context) -> Result<SetExpr, Failure> {
    let filter = match what {
        ast::ObjectRef::All(set) => &set.filter,
        ast::ObjectRef::Each(set) => &set.filter,
        _ => return lower_board_set(what, context),
    };
    if context != Context::Activated || !source_combat_damage(filter.controller_matches.as_deref())
    {
        return lower_board_set(what, context);
    }
    if filter.zone.is_some() {
        return Err(operand("filter", "controller_matches:zone"));
    }
    let mut ordinary = what.clone();
    let filter = match &mut ordinary {
        ast::ObjectRef::All(set) => &mut set.filter,
        ast::ObjectRef::Each(set) => &mut set.filter,
        _ => unreachable!("checked set shape"),
    };
    filter.controller_matches = None;
    let SetExpr::Matching { zone, mut filter } = lower_board_set(&ordinary, context)? else {
        unreachable!("board set lowering always matches the battlefield");
    };
    filter.0.push(Atom::History {
        query: Box::new(kir::HistoryQuery {
            aggregate: kir::HistoryAggregate::Exists {},
            ..kir::HistoryQuery::count(
                kir::HistoryWindow::Turn,
                kir::HistoryEvent::Damage {
                    source: Pred::source(),
                    combat: true,
                },
                kir::HistoryPlayer::CandidateController,
            )
        }),
        cmp: kir::Cmp::AtLeast,
        value: Quantity::from(1),
    });
    Ok(SetExpr::Matching { zone, filter })
}

fn source_combat_damage(filter: Option<&ast::PlayerFilter>) -> bool {
    let Some(ast::PlayerFilter {
        all_of: None,
        damage_history: Some(history),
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
        event_results: None,
        friend_or_foe: None,
        searched: None,
        voted_for: None,
    }) = filter
    else {
        return false;
    };
    let ast::PlayerFilterDamageHistory {
        damage,
        window,
        role,
        source,
    } = history.as_ref();
    *damage == Some(ast::PlayerFilterDamageHistoryDamage::Combat)
        && *role == ast::LitRecipient::Recipient
        && matches!(&**window, ast::PlayerFilterDamageHistoryWindow::During(during)
            if during.during == ast::PlayerFilterDamageHistoryWindowDuringDuring::ThisTurn)
        // CR 510.2: combat damage the source dealt this turn, whatever it is now.
        && source.as_deref().is_some_and(crate::references::names_source)
}
