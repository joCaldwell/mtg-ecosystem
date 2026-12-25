//! Damage recipients and sources (CR 120.2b, 120.3, 608.2h).
use super::*;

/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(super) fn lower(
    cx: &mut StepCx<'_>,
    damage: &ast::EffectDamage,
) -> Result<Instruction, Failure> {
    let mut lowered = lower_damage(cx, damage)?;
    if damage.unpreventable.is_some() {
        let Instruction::Kernel { node, .. } = &mut lowered;
        cant_be_prevented(node)?;
    }
    Ok(lowered)
}

/// CR 615.12: "The damage can't be prevented" is said of all the step deals.
fn cant_be_prevented(node: &mut kir::Node) -> Result<(), Failure> {
    match node {
        kir::Node::Do(Verb::Damage { unpreventable, .. }) => {
            *unpreventable = true;
            Ok(())
        }
        kir::Node::ForEach { body: node, .. } | kir::Node::Optional { node, .. } => {
            cant_be_prevented(node)
        }
        _ => Err(step("damage", "unpreventable")),
    }
}

/// CR 603.12, 608.2h, 614.15: choose the damage amount using the
/// paid permanent's last characteristics, keeping one announced target.
pub(super) fn replacement(
    cx: &mut StepCx<'_>,
    action: &ast::EffectSelfReplacement,
) -> Result<Instruction, Failure> {
    let original =
        compose::control::doubled_damage(action).ok_or_else(|| step("damage", "replacement"))?;
    let ast::Condition::IsFilter(test) = action.condition.as_ref() else {
        return Err(step("damage", "replacement_condition"));
    };
    let object = referent::resolve(cx, &test.what)?;
    if test.time.is_none()
        || !matches!(
            object,
            Ref::EventObject {
                role: kir::EventObjectRole::Sacrificed
            }
        )
    {
        return Err(step("damage", "replacement_subject"));
    }
    let filter = crate::operands::lower_object_filter(&test.filter, PlayerExpr::you(cx.context))?;
    let Instruction::Kernel { node, source_block } = lower_step(cx, original)?;
    let mut doubled = node.clone();
    let kir::Node::Do(Verb::Damage { hits, .. }) = &mut doubled else {
        return Err(step("damage", "replacement_body"));
    };
    for hit in hits {
        hit.amount = Amount::Times {
            factor: 2.into(),
            of: Box::new(hit.amount.clone()),
        };
    }
    Ok(Instruction::Kernel {
        node: kir::Node::If {
            condition: kir::Cond::Satisfies { object, filter },
            then: Box::new(doubled),
            otherwise: Some(Box::new(node)),
        },
        source_block,
    })
}

/// CR 120.3, 608.2h: "each [object] deals ..." is dealt by every member,
/// each its own source with its own amount and recipients, all in one
/// simultaneous event. The member is bound while the instruction lowers,
/// so the source and every mention the account resolved to it read it.
fn each_source(
    cx: &mut StepCx<'_>,
    damage: &ast::EffectDamage,
    path: String,
) -> Result<Instruction, Failure> {
    let set = pilot_board_set(cx, &damage.source, None)?;
    let member = cx.vars.bind_named(&path);
    let var = member.id();
    let Instruction::Kernel { node, source_block } = lower_damage(cx, damage)?;
    if !kir::distributes_object_actions(var, &node) {
        return Err(step("damage", "each_source"));
    }
    Ok(Instruction::Kernel {
        node: kir::Node::ForEach {
            var,
            over: kir::Domain::Objects { set },
            body: Box::new(node),
        },
        source_block,
    })
}

fn lower_damage(cx: &mut StepCx<'_>, damage: &ast::EffectDamage) -> Result<Instruction, Failure> {
    if matches!(damage.source.as_ref(), ast::ObjectRef::Each(_))
        && let Some(path) = crate::references::path(&damage.source)
        && cx.vars.named(&path).is_none()
    {
        return each_source(cx, damage, path);
    }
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
        unpreventable: _,
        excess_to,
        excess_condition,
    } = damage;
    if starting_with.is_some()
        || for_each_beyond.is_some()
        || for_each_vote.is_some()
        || duration.is_some()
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
        ast::ObjectRef::This(this) if (this.noun == "spell") == cx.spell_source => Ref::Source,
        ast::ObjectRef::Target(_) => Ref::Target {
            slot: printed_target(cx, source, TargetRequirement::Permanent)?,
            member: None,
        },
        ast::ObjectRef::It(_) | ast::ObjectRef::That(_) | ast::ObjectRef::AmassedArmy(_) => {
            referent::damage_source(cx, source)?
        }
        ast::ObjectRef::Each(_) => Ref::BoundVar {
            id: crate::references::path(source)
                .and_then(|path| cx.vars.named(&path))
                .ok_or_else(|| step("damage", "source"))?,
        },
        _ => attached_host(cx, source, TargetRequirement::Permanent)?
            .ok_or_else(|| step("damage", "source"))?,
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
    let number = |cx: &mut StepCx<'_>| {
        // CR 608.2c: "its" in the amount is the object dealing the damage.
        cx.subject = Some(source);
        let amount = match for_each {
            Some(filter) => pilot_each_filter(cx, filter, amount, relative.as_ref()),
            None => cx.number_of(amount, relative.as_ref()),
        };
        cx.subject = None;
        amount
    };
    if let ast::DamageTarget::Object(to) = to.as_ref()
        && !is_set(&to.r#ref)
        && let Some(set) = named::live(cx, &to.r#ref)?
        && set.kept_id().is_some_and(|id| cx.kept(id).is_none())
    {
        if optional.is_some() {
            return Err(step("damage", "optional_taken_recipient"));
        }
        let amount = number(cx)?;
        // CR 120.1, 603.7c: the incarnation it took supplies at most one
        // recipient. The directed damage checks its current eligibility.
        let member = cx.vars.bind();
        let var = member.id();
        let to = kir::DamageTo::Ref {
            who: Ref::BoundVar { id: var },
        };
        return Ok(Instruction::Kernel {
            node: kir::Node::ForEach {
                var,
                over: kir::Domain::Objects { set },
                body: Box::new(kir::Node::Do(Verb::damage(source, to, amount))),
            },
            source_block: cx.source_block,
        });
    }
    // CR 601.2c, 608.2h: the recipient is chosen before the number is read. A
    // number that announces a target of its own prints it first.
    let first = cx.program.targets.len();
    let before = (cx.program.targets.clone(), cx.slots.clone());
    let mut hit = recipients(cx, to, relative.as_ref())?;
    let chosen = cx.program.targets.len();
    let mut amount = number(cx)?;
    if first < chosen && chosen < cx.program.targets.len() {
        (cx.program.targets, *cx.slots) = before;
        amount = number(cx)?;
        hit = recipients(cx, to, relative.as_ref())?;
    }
    let verb = Verb::Damage {
        source,
        hits: vec![kir::DamageHit { to: hit, amount }],
        unpreventable: false,
    };
    if optional.is_some() {
        Ok(Instruction::Kernel {
            node: kir::Node::Optional {
                chooser: PlayerExpr::you(cx.context),
                up_to: false,
                node: Box::new(kir::Node::Do(verb)),
            },
            source_block: cx.source_block,
        })
    } else {
        Ok(cx.act(verb))
    }
}

/// What `to` says is dealt the damage; `relative` when it already names it.
fn recipients(
    cx: &mut StepCx<'_>,
    to: &ast::DamageTarget,
    relative: Option<&PlayerExpr>,
) -> Result<Vec<kir::DamageTo>, Failure> {
    Ok(match to {
        ast::DamageTarget::AnyTarget(target) if target.random.is_none() => {
            vec![kir::DamageTo::Ref {
                who: Ref::Target {
                    slot: bind_target(
                        cx.program,
                        cx.slots,
                        target.selection_id.as_deref().unwrap_or(""),
                        kir::TargetKind::any_target(),
                    )?,
                    member: None,
                },
            }]
        }
        ast::DamageTarget::Attacked(to) => {
            use ast::DamageTargetAttackedKindsItem::*;
            if to.kinds.contains(&Battle) {
                return Err(operand("damage_recipient", "attacked:battle"));
            }
            if to.kinds != [Player, Planeswalker] {
                return Err(operand("damage_recipient", "attacked:kinds"));
            }
            vec![kir::DamageTo::Attacked {
                attacker: referent::resolve(cx, &to.by)?,
            }]
        }
        ast::DamageTarget::Object(to) => vec![recipient_object(cx, &to.r#ref)?],
        ast::DamageTarget::Player(to) => vec![match relative {
            Some(players) => player_recipient(players.clone()),
            None => recipient_player(cx, &to.r#ref)?,
        }],
        // CR 608.2c: the printed "them" is no player node the block account
        // resolves.
        ast::DamageTarget::Each(to) => {
            use ast::AmountCounterCountOn::{ObjectRef, PlayerRef};
            let parts = to
                .refs
                .iter()
                .map(|part| match part {
                    PlayerRef(player) => recipient_player(cx, player),
                    ObjectRef(object) => recipient_object(cx, object),
                })
                .collect::<Result<Vec<_>, _>>()?;
            fold_parts(parts)?
        }
        to => return Err(operand("damage_recipient", variant(to))),
    })
}

/// CR 120.2: "N damage to each of A and B" is one hit. Parts of one kind
/// fold into the existing unions, so each kind is one part: object sets
/// into one canonical set, players into one `PlayerExpr::Union`. An
/// any-target or single-object `Ref` stays its own part.
fn fold_parts(parts: Vec<kir::DamageTo>) -> Result<Vec<kir::DamageTo>, Failure> {
    #[derive(PartialEq)]
    enum Kind {
        Objects,
        Players,
        Ref,
    }
    let (mut objects, mut players, mut refs, mut order) = (vec![], vec![], vec![], vec![]);
    for part in parts {
        let kind = match part {
            kir::DamageTo::Objects { set } => {
                objects.push(set);
                Kind::Objects
            }
            kir::DamageTo::Players { players: each } => {
                players.push(each);
                Kind::Players
            }
            part @ (kir::DamageTo::Ref { .. } | kir::DamageTo::Attacked { .. }) => {
                refs.push(part);
                Kind::Ref
            }
        };
        if !order.contains(&kind) {
            order.push(kind);
        }
    }
    if refs.len() > 1 {
        return Err(step("damage", "recipient_refs"));
    }
    let mut out = Vec::with_capacity(order.len());
    for kind in order {
        out.push(match kind {
            Kind::Objects => kir::DamageTo::Objects {
                set: if objects.len() == 1 {
                    objects.pop().expect("one object part")
                } else {
                    super::simultaneous::combine(std::mem::take(&mut objects))
                        .ok_or_else(|| step("damage", "recipient_union"))?
                },
            },
            Kind::Players => kir::DamageTo::Players {
                players: if players.len() == 1 {
                    players.pop().expect("one player part")
                } else {
                    PlayerExpr::Union {
                        members: std::mem::take(&mut players),
                    }
                },
            },
            Kind::Ref => refs.pop().expect("one ref part"),
        });
    }
    Ok(out)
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
        ast::Amount::Third(third) => count_reads_recipient(&third.of, who),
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
            slot: printed_target(cx, object, TargetRequirement::DamageRecipient)?,
            member: None,
        },
        ast::ObjectRef::AnyTarget(_) => Ref::Target {
            slot: crate::operands::bind_any_target(cx.program, cx.slots, object)?,
            member: None,
        },
        ast::ObjectRef::It(_) | ast::ObjectRef::That(_) => referent::permanent(cx, object)?,
        _ => match attached_host(cx, object, TargetRequirement::Permanent)? {
            Some(host) => host,
            None => pilot_object(cx, object)?,
        },
    };
    // CR 400.7j, 608.2c: what an earlier step made or acted on, still there.
    if matches!(
        who,
        Ref::Past {
            of: kir::Past::Step { .. },
            role: kir::StepRole::Objects,
            ..
        }
    ) && let Some(set) = named::live(cx, object)?
    {
        return Ok(kir::DamageTo::Objects { set });
    }
    Ok(kir::DamageTo::Ref { who })
}

fn recipient_player(
    cx: &mut StepCx<'_>,
    player: &ast::PlayerRef,
) -> Result<kir::DamageTo, Failure> {
    Ok(player_recipient(pilot_player(cx, player)?))
}

/// CR 120.1: one player is one recipient, written as a reference for
/// damage and prevention alike; only an expression that can name several
/// players is a player set.
pub(super) fn player_recipient(players: PlayerExpr) -> kir::DamageTo {
    match players {
        PlayerExpr::Is { who } => kir::DamageTo::Ref { who },
        players => kir::DamageTo::Players { players },
    }
}
