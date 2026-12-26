//! Static scopes, subject filters, players and condition combinators (CR 611.3a).
use super::*;

/// CR 702.95b. Only the pair named in this clause, while it exists.
pub(super) fn pair_scope(
    pair: &ast::ConditionPaired,
    what: &ast::ObjectRef,
) -> Result<Scope, Failure> {
    let ast::ObjectRef::Related(set) = what else {
        return Err(gap("paired:subject"));
    };
    let ast::ObjectRelation::LinkedObject(link) = &*set.relation else {
        return Err(gap("paired:relation"));
    };
    let creature = kir::Atom::Type {
        kind: CardKind::Creature,
    };
    let mut partner = (*pair.with).clone();
    if link.period.is_some()
        || link.who.is_some()
        || link.source != pair.what
        || !names_source_subject(&pair.what)
        || crate::references::in_quoted()
        || set.number != ast::ObjectRefCopyResultNumber::Plural
        || !matches!(partner.other_than.take().as_deref(),Some(ast::ObjectFilterOtherThan::ObjectRef(r)) if r == &pair.what)
        || partner != *set.filter
        || Printed::rule().describe(&set.filter, Thing::Permanent)?.0 != [creature.clone()]
    {
        return Err(gap("paired:filter"));
    }
    Ok(Scope::matching(Pred(vec![
        creature,
        kir::Atom::Related {
            kind: kir::LinkKind::Paired,
            ends: kir::Ends::Both,
            source: Some(kir::Ref::Source),
        },
    ])))
}

pub(super) fn scope(what: &ast::ObjectRef, spell: bool) -> Result<Scope, Failure> {
    use ast::ObjectRef as R;
    match what {
        // CR 700.7: the account's source; "this spell" only on the stack.
        R::This(x) if crate::references::names_source(what) && (x.noun == "spell") == spell => {
            Ok(Scope::Source)
        }
        R::SelfObject(_) if !crate::references::in_quoted() => Ok(Scope::Source),
        // CR 608.2c, 700.7: any other node the block account resolved to the
        // unscoped source, such as "it" after "this creature". The account,
        // not the wording, names it. `this` and `~` keep their own guards above.
        other
            if !spell
                && !matches!(other, R::This(_) | R::SelfObject(_))
                && crate::references::names_source(other) =>
        {
            Ok(Scope::Source)
        }
        R::Each(x) => matching(&x.filter, spell),
        R::All(x) => matching(&x.filter, spell),
        // CR 301.5, 303.4: the host is whatever the source is attached to;
        // [`crate::compose::attachment_words`] matched "equipped" or "enchanted" to the
        // card's subtype.
        R::Variant28(x) if !spell && x.noun != "player" => {
            // CR 303.4m: the repeated noun identifies the host. Its type
            // may change before attachment legality is checked again.
            Ok(Scope::attached(Pred(vec![])))
        }
        // CR 301.5f: a spell is attached to nothing; no attachment scope
        // names a fortified land.
        R::Variant28(_) => Err(gap("scope:attached:spell")),
        R::Fortified(_) => Err(gap("scope:fortified")),
        // CR 301.5, 303.4: a node the block account resolved to the host,
        // such as "it" after "equipped creature".
        other if !spell && crate::references::names_attached_host(other) => {
            Ok(Scope::attached(Pred(vec![])))
        }
        other => Err(gap(&format!("scope:{}", variant(other)))),
    }
}

/// CR 611.3a, 613.6: put a test of the affected member in its
/// selection, so all layers see the membership established at the first.
pub(super) fn qualify(
    mut abilities: Vec<StaticAbility>,
    test: &ast::Condition,
    subject: Option<&ast::ObjectRef>,
    mut negative: bool,
) -> Result<Vec<StaticAbility>, Failure> {
    let mut clause = test;
    while let ast::Condition::Not(not) = clause {
        clause = &not.of;
        negative = !negative;
    }
    let local = match clause {
        ast::Condition::IsFilter(is) if is.time.is_none() => Some((
            &*is.what,
            Printed::rule().describe(&is.filter, Thing::Permanent),
        )),
        ast::Condition::Status(status) if status.time.is_none() => {
            crate::compose::condition::status_atom(&status.status)
                .map(|atom| (&*status.what, Ok(Pred(vec![atom]))))
        }
        _ => None,
    };
    if let Some((what, pred)) = local {
        // A test of the host can govern a different set. Then it is
        // global and must not be evaluated on each member of that set.
        fn affected(ability: &mut StaticAbility) -> Option<&mut Scope> {
            match &mut ability.effect {
                StaticEffect::Continuous(change) => Some(&mut change.hold.scope),
                StaticEffect::Rule { rule, .. } => rule.scope_mut(),
                _ => None,
            }
        }
        let host = crate::references::names_attached_host(what)
            && abilities
                .iter_mut()
                .all(|a| affected(a).is_some_and(|s| s.attachment().is_some()));
        let member = subject
            .map(|set| modify::refers_to_member(what, set))
            .transpose()?
            .unwrap_or(false);
        if host || member {
            let mut pred = pred?;
            if negative {
                pred = Pred(vec![kir::Atom::Not { is: pred }]);
            }
            for ability in &mut abilities {
                let affects = affected(ability).ok_or_else(|| gap("conditional:scope"))?;
                if host != affects.attachment().is_some() {
                    return Err(gap("conditional:subject"));
                }
                let Scope::Matching {
                    filter,
                    zone: ZoneExpr::Battlefield,
                    ..
                } = affects
                else {
                    return Err(gap("conditional:member"));
                };
                filter.0.extend(pred.0.iter().cloned());
            }
            return Ok(abilities);
        }
    }
    let guard = condition(clause)?;
    guarded(
        abilities,
        &if negative {
            Cond::Not {
                condition: Box::new(guard),
            }
        } else {
            guard
        },
    )
}

pub(super) fn matching(filter: &ast::ObjectFilter, spell: bool) -> Result<Scope, Failure> {
    let of = if spell {
        Thing::Spell
    } else {
        Thing::Permanent
    };
    Ok(Scope::matching(Printed::rule().describe(filter, of)?))
}

/// CR 601.3e: what `filter` asks, of a spell as it is cast or of a card played.
pub(in crate::rules) fn spells(filter: &ast::ObjectFilter, spell: bool) -> Result<Pred, Failure> {
    let of = if spell {
        Thing::Spell
    } else {
        Thing::Card(None)
    };
    Printed::rule().describe(filter, of)
}

/// CR 109.2, 611.3a, 613.8: whom a continuous effect reaches, for each zone
/// its words name.
pub(super) fn reached(what: &ast::ObjectRef) -> Result<Vec<Scope>, Failure> {
    match what {
        ast::ObjectRef::Each(_) | ast::ObjectRef::All(_)
            if let Some(filter) = crate::operands::described(what) =>
        {
            crate::operands::scopes(filter, &mut Printed::rule())
        }
        _ => Ok(vec![scope(what, false)?]),
    }
}

/// CR 109.5: whom a static ability says something of.
pub(in crate::rules) fn whom(who: &ast::PlayerRef) -> Result<PlayerExpr, Failure> {
    (crate::operands::players(who, &mut Printed::rule())?.doing()).ok_or_else(|| gap("player"))
}

pub(super) fn and(first: Option<Cond>, last: Option<Cond>) -> Option<Cond> {
    match (first, last) {
        (Some(first), Some(last)) => Some(Cond::All {
            conditions: vec![first, last],
        }),
        (first, last) => first.or(last),
    }
}

pub(super) fn qualified_condition(
    value: Option<&ast::Condition>,
    kind: Option<ast::SentenceConditionKind>,
) -> Result<Option<Cond>, Failure> {
    match (value, kind) {
        (None, None) => Ok(None),
        (Some(value), Some(ast::SentenceConditionKind::Unless)) => Ok(Some(Cond::Not {
            condition: Box::new(condition(value)?),
        })),
        (Some(value), _) => condition(value).map(Some),
        (None, Some(_)) => Err(gap("conditional:missing")),
    }
}

pub(super) fn graveyard_zone(zone: &ast::ZoneRef) -> Result<ZoneExpr, Failure> {
    if zone.zone != ast::Zone::Graveyard || zone.position.is_some() || zone.depth.is_some() {
        return Err(gap("conditional:zone"));
    }
    use ast::ZoneRefOwner as Owner;
    match zone.owner.as_deref() {
        Some(Owner::Your) => Ok(ZoneExpr::Graveyard {
            of: PlayerExpr::static_controller(),
        }),
        None | Some(Owner::Any | Owner::EachPlayer | Owner::AllPlayers) => Ok(ZoneExpr::Graveyards),
        _ => Err(gap("conditional:graveyard-owner")),
    }
}
