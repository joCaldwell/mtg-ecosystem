//! "Destroy" (CR 701.8, 701.19c).
use super::*;
use crate::compose::turn_facts::happened;

pub(super) fn lower(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    regeneration_forbidden: bool,
) -> Result<Instruction, Failure> {
    // CR 608.2h, 701.19c: the prohibition applies to the entire
    // destruction event, regardless of how its permanents are selected.
    let what = if is_set(what) {
        destroy_set(cx, what)?
    } else {
        named::acts_on(cx, what, TargetRequirement::Permanent)?
    };
    Ok(match what {
        SetExpr::One {
            object: Ref::Target { slot, .. },
        } => Instruction::destroy_target(slot, regeneration_forbidden, cx.source_block),
        what => cx.act(Verb::Destroy {
            what,
            regeneration_forbidden,
        }),
    })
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
    let mut plain = (**filter).clone();
    plain.controller_matches = None;
    let plain = crate::references::copied(filter.as_ref(), plain);
    let mut filter = cx.permanents(&plain, None)?;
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
    Ok(SetExpr::battlefield(filter))
}

fn source_combat_damage(filter: Option<&ast::PlayerFilter>) -> bool {
    let Some(ast::PlayerFilter {
        all_of: None,
        happened: Some(happened),
        being_attacked: None,
        hand_size: None,
        life_total: None,
        counter_constraints: None,
        controls: None,
        chose_option: None,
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
    // CR 510.2: combat damage the source dealt this turn, whatever it is now.
    let [said] = happened.as_slice() else {
        return false;
    };
    said.act == ast::HappenedAct::DealDamage
        && said.damage == Some(ast::HappenedDamage::Combat)
        && happened::only(said, &["what", "other", "damage"]).is_ok()
        && happened::window(said) == Ok(kir::HistoryWindow::Turn)
        && happened::is_candidate(happened::other(said, ast::HappenedOtherRole::Recipient))
        && happened::named(said.what.as_deref()).is_some_and(crate::references::names_source)
}
