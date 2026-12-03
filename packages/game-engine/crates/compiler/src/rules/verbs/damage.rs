//! Damage recipients and sources (CR 120.2b, 120.3, 608.2h).
use super::*;

/// https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
pub(super) fn lower(
    cx: &mut StepCx<'_>,
    damage: &ast::EffectDamage,
) -> Result<Instruction, Failure> {
    if let Some((who, path)) = recipient_member(&damage.to) {
        let players = pilot_player(cx, who)?;
        let member = cx.vars.bind_named(&path);
        let Instruction::Kernel { node, source_block } = lower_damage(cx, damage)?;
        return Ok(Instruction::Kernel {
            node: kir::Node::ForEach {
                var: member.id(),
                over: kir::Domain::Players { players },
                body: Box::new(node),
            },
            source_block,
        });
    }
    lower_damage(cx, damage)
}

/// CR 608.2c, 608.2f: the account identifies the player group named by
/// another recipient's controller. The action reads each member and
/// their qualifying objects in the same damage event.
fn recipient_member(to: &ast::DamageTarget) -> Option<(&ast::PlayerRef, String)> {
    use crate::resolution::vocabulary::{RefEntry, ResolvedRef};
    use ast::AmountCounterCountOn::{ObjectRef, PlayerRef};

    let ast::DamageTarget::Each(to) = to else {
        return None;
    };
    let mut groups = to.refs.iter().filter_map(|part| {
        let PlayerRef(player) = part else { return None };
        let path = crate::references::player_path(player)?;
        to.refs
            .iter()
            .filter_map(|part| match part {
                ObjectRef(object) => match object.as_ref() {
                    ast::ObjectRef::All(set) => set.filter.controlled_by.as_deref(),
                    ast::ObjectRef::Each(set) => set.filter.controlled_by.as_deref(),
                    _ => None,
                },
                _ => None,
            })
            .filter_map(crate::references::player)
            .any(|resolved| {
                matches!(resolved.entry, RefEntry::Ref(row)
                    if matches!(&*row.r#ref, ResolvedRef::BoundVar(bound) if bound.id == path))
            })
            .then_some((player.as_ref(), path))
    });
    let group = groups.next()?;
    groups.next().is_none().then_some(group)
}

fn lower_damage(cx: &mut StepCx<'_>, damage: &ast::EffectDamage) -> Result<Instruction, Failure> {
    let ast::EffectDamage {
        optional,
        decided_by,
        starting_with,
        for_each,
        for_each_beyond,
        for_each_vote,
        duration,
        source,
        amount,
        to,
        unpreventable,
        excess_to,
        excess_condition,
    } = damage;
    if starting_with.is_some()
        || for_each_beyond.is_some()
        || for_each_vote.is_some()
        || duration.is_some()
        || unpreventable.is_some()
        || excess_to.is_some()
        || excess_condition.is_some()
        || (decided_by.is_some()
            && !(optional.is_some()
                && matches!(decided_by.as_deref(), Some(ast::PlayerRef::You(_)))))
    {
        return Err(step("damage", "qualified"));
    }
    // CR 120.1, 608.2b, 608.2h: the object the instruction names deals the
    // damage. "This <noun>" or the card's name is the source itself, and a
    // spell names itself "this spell". An announced target deals it only if
    // still legal (CR 608.2b). A pronoun names the permanent its antecedent
    // resolves to, and an earlier instruction's move of it rejects
    // (CR 400.7). A bare "it" in an ability is the first step's invocation
    // object, which the invocation validator proved; an activation's is
    // its sacrificed self.
    let source = match source.as_ref() {
        // CR 201.5a: inside a quoted ability the card's name is the grantor.
        ast::ObjectRef::SelfObject(_) if crate::references::in_quoted() => {
            return Err(step("damage", "quoted:self"));
        }
        ast::ObjectRef::SelfObject(_) => Ref::Source,
        ast::ObjectRef::This(this) if (this.noun == "spell") == (cx.context == Context::Spell) => {
            Ref::Source
        }
        ast::ObjectRef::Target(_) => Ref::Target {
            slot: bind_printed_target(cx.program, cx.slots, source, TargetRequirement::Permanent)?,
        },
        ast::ObjectRef::It(_) | ast::ObjectRef::That(_) => referent::damage_source(cx, source)?,
        _ => return Err(step("damage", "source")),
    };
    // CR 608.2c: "they control" in a count can refer to the single
    // explicitly targeted recipient. Only declare the recipient early
    // when this count needs it; unrelated targets keep printed order.
    let relative = match to.as_ref() {
        ast::DamageTarget::Player(to)
            if matches!(
                to.r#ref.as_ref(),
                ast::PlayerRef::TargetPlayer(_) | ast::PlayerRef::TargetOpponent(_)
            ) && (for_each.as_deref().is_some_and(names_controller)
                || count_reads_recipient(amount, &to.r#ref)) =>
        {
            Some(pilot_player(cx, &to.r#ref)?)
        }
        _ => None,
    };
    // CR 608.2c: "its" in the amount is the object dealing the damage.
    cx.subject = Some(source);
    let amount = if let Some(filter) = for_each {
        pilot_each_filter(cx, filter, amount, relative.as_ref())
    } else {
        pilot_amount_relative(cx, amount, relative.as_ref())
    };
    cx.subject = None;
    let amount = amount?;
    let to = match to.as_ref() {
        ast::DamageTarget::AnyTarget(target) if target.random.is_none() => kir::DamageTo::Ref {
            who: Ref::Target {
                slot: bind_target(
                    cx.program,
                    cx.slots,
                    target.selection_id.as_deref().unwrap_or(""),
                    TargetDomain::AnyDamageTarget,
                )?,
            },
        },
        ast::DamageTarget::Object(to) => recipient_object(cx, &to.r#ref)?,
        ast::DamageTarget::Player(to) => match relative {
            Some(players) => kir::DamageTo::Players { players },
            None => recipient_player(cx, &to.r#ref)?,
        },
        // CR 608.2c: the printed "them" is no player node the block account
        // resolves.
        ast::DamageTarget::Them(_) => return Err(operand("damage_recipient", "them")),
        ast::DamageTarget::Each(to) => {
            use ast::AmountCounterCountOn::{ObjectRef, PlayerRef};
            let mut parts = to
                .refs
                .iter()
                .map(|part| match part {
                    PlayerRef(player) => recipient_player(cx, player),
                    ObjectRef(object) => recipient_object(cx, object),
                })
                .collect::<Result<Vec<_>, _>>()?;
            if parts.len() == 1 {
                parts.pop().expect("one damage recipient")
            } else {
                kir::DamageTo::All { parts }
            }
        }
        to => return Err(operand("damage_recipient", variant(to))),
    };
    let verb = Verb::Damage { source, to, amount };
    if optional.is_some() {
        Ok(Instruction::Kernel {
            node: kir::Node::Optional {
                chooser: PlayerExpr::you(cx.context),
                node: Box::new(kir::Node::Do(verb)),
            },
            source_block: cx.source_block,
        })
    } else {
        Ok(cx.act(verb))
    }
}

fn names_controller(filter: &ast::ObjectFilter) -> bool {
    matches!(
        filter.controlled_by.as_deref(),
        Some(ast::PlayerRef::They(_))
    )
}

fn count_reads_recipient(amount: &ast::Amount, who: &ast::PlayerRef) -> bool {
    match amount {
        ast::Amount::Count(count) => {
            names_controller(&count.of) || referent::zone_owner_names(&count.of, who)
        }
        ast::Amount::Twice(twice) => count_reads_recipient(&twice.of, who),
        ast::Amount::Half(half) => count_reads_recipient(&half.of, who),
        ast::Amount::Plus(plus) => {
            count_reads_recipient(&plus.a, who) || count_reads_recipient(&plus.b, who)
        }
        ast::Amount::Minus(minus) => {
            count_reads_recipient(&minus.a, who) || count_reads_recipient(&minus.b, who)
        }
        _ => false,
    }
}

fn recipient_object(
    cx: &mut StepCx<'_>,
    object: &ast::ObjectRef,
) -> Result<kir::DamageTo, Failure> {
    if is_set(object) {
        return Ok(kir::DamageTo::Objects {
            set: pilot_board_set(cx, object, None)?,
        });
    }
    let who = match object {
        ast::ObjectRef::Target(_) => Ref::Target {
            slot: bind_printed_target(
                cx.program,
                cx.slots,
                object,
                TargetRequirement::DamageRecipient,
            )?,
        },
        ast::ObjectRef::It(_) | ast::ObjectRef::That(_) => referent::permanent(cx, object)?,
        _ => match attached_host(cx, object, TargetRequirement::Permanent)? {
            Some(host) => host,
            None => pilot_object(cx, object)?,
        },
    };
    Ok(kir::DamageTo::Ref { who })
}

fn recipient_player(
    cx: &mut StepCx<'_>,
    player: &ast::PlayerRef,
) -> Result<kir::DamageTo, Failure> {
    let players = pilot_player(cx, player)?;
    Ok(match players {
        PlayerExpr::Is {
            who: who @ Ref::Target { .. },
        } => kir::DamageTo::Ref { who },
        players => kir::DamageTo::Players { players },
    })
}
