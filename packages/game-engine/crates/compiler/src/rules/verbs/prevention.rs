//! CR 615.1, 615.7, 611.2a: prevention effects created by a resolving spell
//! or ability, lasting this turn.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use kir::{DamageEvent, DamageKindFilter, DamageRecipients, ReplacementUses, Scope};

/// The archived damage kind of a prevention or damage event.
pub(crate) fn damage_kind(kind: ast::ReplacementEventDamageKind) -> DamageKindFilter {
    match kind {
        ast::ReplacementEventDamageKind::All => DamageKindFilter::All,
        ast::ReplacementEventDamageKind::Combat => DamageKindFilter::Combat,
        ast::ReplacementEventDamageKind::Noncombat => DamageKindFilter::Noncombat,
    }
}

fn reject(detail: &str) -> Failure {
    step("prevent-damage", detail)
}

/// "Prevent all [combat] damage that would be dealt this turn [by matching
/// or announced sources]" and "prevent the next N damage that would be
/// dealt to [an announced recipient] this turn". Source choices, "next
/// time" shields, recipient lists, conditions and riders reject.
pub(super) fn lower(
    cx: &mut StepCx<'_>,
    prevention: &ast::DamagePrevention,
    duration: &ast::Duration,
) -> Result<Instruction, Failure> {
    match duration {
        ast::Duration::ThisTurn(_) | ast::Duration::EndOfTurn(_) => {}
        other => return Err(operand("duration", variant(other))),
    }
    let p = prevention;
    if p.incoming_amount.is_some()
        || p.condition.is_some()
        || p.optional.is_some()
        || p.bindings.is_some()
        || p.involving.is_some()
    {
        return Err(reject("qualifier"));
    }
    use ast::DamagePreventionEventScopeSources::Simultaneous;
    if p.event_scope.sources != Simultaneous || p.event_scope.recipients != Simultaneous {
        return Err(reject("event-scope"));
    }
    let uses = match &*p.shield {
        ast::DamagePreventionShield::Events(events)
            if events.occurrence == ast::EffectCreateDelayedTriggerOccurrence::Each
                && matches!(*events.prevent, ast::PreventionQuantity::All(_)) =>
        {
            ReplacementUses::Each
        }
        // CR 615.7, 107.3: a shield of the next X damage needs a budget
        // fixed when it is created; the shield holds a fixed quantity.
        ast::DamagePreventionShield::DamageBudget(budget)
            if matches!(*budget.amount, ast::Amount::X(_)) =>
        {
            return Err(reject("shield:x_budget"));
        }
        ast::DamagePreventionShield::DamageBudget(budget) if budget.allocation.is_none() => {
            ReplacementUses::Amount {
                amount: fixed_positive_amount(&budget.amount)?,
            }
        }
        _ => return Err(reject("shield")),
    };
    let to = match p.to.as_deref() {
        None => None,
        Some([ast::AmountCounterCountOn::ObjectRef(what)]) => {
            let slot = match &**what {
                ast::ObjectRef::AnyTarget(target)
                    if target.count.is_none()
                        && target.up_to.is_none()
                        && target.other.is_none()
                        && target.random.is_none()
                        && target.chosen_by.is_none()
                        && target.excluding.is_none() =>
                {
                    bind_target(
                        cx.program,
                        cx.slots,
                        target.selection_id.as_deref().unwrap_or_default(),
                        TargetDomain::AnyDamageTarget,
                    )?
                }
                ast::ObjectRef::Target(target) => {
                    let requirement = if target.filter.or_player == Some(true) {
                        TargetRequirement::DamageRecipient
                    } else {
                        TargetRequirement::Permanent
                    };
                    printed_target(cx, what, requirement)?
                }
                _ => return Err(reject("to")),
            };
            let domain = &cx
                .program
                .targets
                .iter()
                .find(|spec| spec.slot == slot)
                .ok_or_else(|| reject("to"))?
                .domain;
            Some(DamageRecipients::target(slot, domain))
        }
        Some([ast::AmountCounterCountOn::PlayerRef(who)]) if uses == ReplacementUses::Each => {
            let players = match who.as_ref() {
                ast::PlayerRef::You(_) => PlayerExpr::you(cx.context),
                ast::PlayerRef::EachPlayer(_) => PlayerExpr::EachPlayer,
                _ => return Err(reject("to")),
            };
            Some(DamageRecipients {
                players: Some(players),
                permanents: None,
            })
        }
        Some(_) => return Err(reject("to")),
    };
    let by = match p.by.as_deref() {
        None => None,
        Some(ast::DamagePreventionBy::ObjectRef(what)) => Some(match &**what {
            ast::ObjectRef::Target(_) => Scope::one(kir::Ref::Target {
                slot: printed_target(cx, what, TargetRequirement::AdmittedCreature)?,
            }),
            ast::ObjectRef::Each(each) => Scope::matching(lower_declaration_filter(&each.filter)?),
            ast::ObjectRef::All(all) => Scope::matching(lower_declaration_filter(&all.filter)?),
            _ => return Err(reject("by")),
        }),
        Some(_) => return Err(reject("by:choice")),
    };
    // CR 615.5: the shield's one announced recipient is the object a
    // follow-up names (the checker proves it a permanent); a resolved
    // prevention's source has left the stack.
    let recipient =
        to.as_ref()
            .and_then(DamageRecipients::announced)
            .map(|_| kir::Ref::EventObject {
                role: kir::EventObjectRole::Damaged,
            });
    let then = match p.after.as_deref() {
        None => None,
        Some(after) => Some(follow_up(
            after,
            PlayerExpr::you(cx.context),
            FollowUpObject::Recipient(recipient),
        )?),
    };
    Ok(cx.act(Verb::InstallReplacement {
        replacement: kir::Replacement {
            event: kir::ReplacedEvent::Damage(DamageEvent {
                kind: damage_kind(p.kind),
                by,
                to,
                involving: None,
            }),
            change: kir::EventChange::Prevent {
                amount: kir::PreventionAmount::All,
            },
            then,
            optional: false,
            uses,
        },
        until: kir::Until::EndOfTurn,
    }))
}

/// The object a prevention follow-up may put counters on (CR 615.5).
pub(crate) enum FollowUpObject {
    /// A resolved shield's one recipient permanent, if it names one.
    Recipient(Option<kir::Ref>),
    /// The permanent a static prevention is printed on.
    Source,
}

/// CR 615.5, 615.12: "you gain life equal to the damage prevented this way"
/// and "put a +1/+1 counter on [it] for each 1 damage prevented this way".
/// Every step reads the amount prevented in the event, so a follow-up runs
/// only when damage was prevented. The incoming amount, other amounts,
/// conditions, choices, tokens and other steps reject by name.
pub(crate) fn follow_up(
    after: &[ast::Sentence],
    you: PlayerExpr,
    object: FollowUpObject,
) -> Result<Box<kir::Node>, Failure> {
    let [sentence] = after else {
        return Err(reject("after:sentences"));
    };
    let ast::Sentence {
        condition,
        condition_kind,
        condition_position,
        steps,
        otherwise,
        bindings,
        after_conditional,
    } = sentence;
    if condition.is_some()
        || condition_kind.is_some()
        || condition_position.is_some()
        || otherwise.is_some()
        || bindings.is_some()
        || after_conditional.is_some()
        || steps.is_empty()
    {
        return Err(reject("after:qualified"));
    }
    let prevented = |amount: &ast::Amount| match amount {
        ast::Amount::PreventionEventQuantity(q)
            if q.quantity == ast::AmountPreventionEventQuantityQuantity::Prevented =>
        {
            Ok(Amount::Var {
                of: kir::Ref::EventAmount,
            })
        }
        // CR 615.12: the incoming amount is still read when damage can't
        // be prevented, which these shields never see.
        ast::Amount::PreventionEventQuantity(_) => Err(reject("after:incoming")),
        _ => Err(reject("after:amount")),
    };
    let mut nodes = Vec::with_capacity(steps.len());
    for step in steps {
        let verb = match step {
            ast::Effect::Variant99(life) => {
                let ast::EffectVariant99 {
                    optional,
                    decided_by,
                    starting_with,
                    for_each,
                    for_each_beyond,
                    for_each_vote,
                    duration,
                    effect,
                    who,
                    amount,
                } = &**life;
                if optional.is_some()
                    || decided_by.is_some()
                    || starting_with.is_some()
                    || for_each.is_some()
                    || for_each_beyond.is_some()
                    || for_each_vote.is_some()
                    || duration.is_some()
                    || *effect != ast::ReplacementEventVariant4Event::GainLife
                    || !matches!(**who, ast::PlayerRef::You(_))
                {
                    return Err(reject("after:life"));
                }
                Verb::GainLife {
                    player: you.clone(),
                    amount: prevented(amount)?,
                }
            }
            ast::Effect::PutCounters(counters) => {
                let ast::EffectPutCounters {
                    optional,
                    decided_by,
                    starting_with,
                    for_each,
                    for_each_beyond,
                    for_each_vote,
                    duration,
                    counter,
                    count,
                    on,
                    who,
                    up_to,
                    max_total,
                } = &**counters;
                if optional.is_some()
                    || decided_by.is_some()
                    || starting_with.is_some()
                    || for_each.is_some()
                    || for_each_beyond.is_some()
                    || for_each_vote.is_some()
                    || duration.is_some()
                    || who.is_some()
                    || up_to.is_some()
                    || max_total.is_some()
                {
                    return Err(reject("after:counters"));
                }
                let on = match (&**on, &object) {
                    (
                        ast::ObjectRef::PreventionEventObject(event),
                        FollowUpObject::Recipient(Some(recipient)),
                    ) if event.role == ast::ObjectRefPreventionEventObjectRole::Recipient => {
                        *recipient
                    }
                    (ast::ObjectRef::This(_) | ast::ObjectRef::SelfObject(_), object) => {
                        match object {
                            FollowUpObject::Source if crate::references::names_source(on) => {
                                kir::Ref::Source
                            }
                            FollowUpObject::Source => return Err(reject("after:counters:on")),
                            // A resolved prevention's source is a spell that
                            // has left the stack.
                            FollowUpObject::Recipient(_) => {
                                return Err(reject("after:source-counters"));
                            }
                        }
                    }
                    _ => return Err(reject("after:counters:on")),
                };
                Verb::put_counters(
                    SetExpr::One { object: on },
                    object_counter_kind(&counter.r#type)?,
                    prevented(count)?,
                )
            }
            ast::Effect::CreateToken(_) => return Err(reject("after:create-token")),
            other => return Err(reject(&format!("after:{}", variant(other)))),
        };
        nodes.push(kir::Node::Do(verb));
    }
    Ok(Box::new(match <[kir::Node; 1]>::try_from(nodes) {
        Ok([node]) => node,
        Err(nodes) => kir::Node::Seq(nodes),
    }))
}
