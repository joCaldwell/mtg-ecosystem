//! "Destroy" (CR 701.8, 701.19c).
use super::*;

pub(super) fn lower(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    optional: bool,
    regeneration_forbidden: bool,
) -> Result<Instruction, Failure> {
    // CR 608.2h, 701.19c: the prohibition applies to the entire
    // destruction event, regardless of how its permanents are selected.
    let what = if is_set(what) {
        if optional {
            return Err(step("destroy", "optional_set"));
        }
        destroy_set(cx, what)?
    } else if let Some(object) = attached_host(cx, what, TargetRequirement::Permanent)? {
        // CR 301.5f, 303.4m: "destroy enchanted creature".
        SetExpr::One { object }
    } else if let Some(pronoun) = referent::pronoun(cx, what)? {
        pronoun
    } else {
        printed_set(cx, what, TargetRequirement::Permanent)?
    };
    match (optional, regeneration_forbidden) {
        (false, forbidden) => match what {
            SetExpr::One {
                object: Ref::Target { slot, .. },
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
                up_to: false,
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
fn destroy_set(cx: &mut StepCx<'_>, what: &ast::ObjectRef) -> Result<SetExpr, Failure> {
    let context = cx.context;
    let filter = match what {
        ast::ObjectRef::All(set) => &set.filter,
        ast::ObjectRef::Each(set) => &set.filter,
        _ => return referent::board_set(cx, what),
    };
    if context != Context::Activated || !source_combat_damage(filter.controller_matches.as_deref())
    {
        return referent::board_set(cx, what);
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
    let SetExpr::Matching { zone, mut filter } =
        lower_board_set(&ordinary, context, cx.x.is_none())?
    else {
        unreachable!("board set lowering always matches the battlefield");
    };
    filter.0.push(Atom::History {
        query: Box::new(kir::HistoryQuery {
            aggregate: kir::HistoryAggregate::Exists {},
            ..kir::HistoryQuery::count(
                kir::HistoryWindow::Turn,
                kir::HistoryEvent::Damage {
                    source: Pred::source(),
                    kind: kir::DamageKindFilter::Combat,
                    candidate: false,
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
        zone_change_history: None,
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
        && matches!(source.as_deref(), Some(ast::PlayerFilterDamageHistorySource::ObjectRef(source))
            if crate::references::names_source(source))
}
