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
        || link.kind != ast::ObjectRelationLinkedObjectKind::Paired
        || link.ends != ast::ObjectRelationLinkedObjectEnds::Both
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
        // [`attachment_kinds`] matched "equipped" or "enchanted" to the
        // card's subtype.
        R::Variant28(x) if !spell => {
            let atoms = match x.noun.as_str() {
                "permanent" => vec![],
                "land" => vec![kir::Atom::Type {
                    kind: CardKind::Land,
                }],
                "artifact" => vec![kir::Atom::Type {
                    kind: CardKind::Artifact,
                }],
                "creature" => vec![kir::Atom::Type {
                    kind: CardKind::Creature,
                }],
                _ => return Err(gap("attachment-noun")),
            };
            Ok(Scope::attached(Pred(atoms)))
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

/// CR 604.1, 611.3a, 613.8: "as long as equipped creature is legendary, it
/// has hexproof" applies to the host only while the host has the
/// characteristic, so the condition joins the effect's affected set and the
/// scope reads it wherever it reads the host. Any other subject is refused.
pub(super) fn on_host(
    is: &ast::ConditionIsFilter,
    effect: &ast::StaticEffect,
    site: &StaticSite<'_>,
    otherwise: bool,
) -> Result<Vec<StaticAbility>, Failure> {
    use ast::ObjectRef as R;
    let ast::ConditionIsFilter { what, filter, time } = is;
    if time.is_some() {
        return Err(gap("conditional:is_filter:time"));
    }
    let host = match what.as_ref() {
        R::Variant28(_) => scope(what, false)?,
        other if crate::references::names_attached_host(other) => Scope::attached(Pred(vec![])),
        _ => return Err(gap("conditional:is_filter:subject")),
    };
    let Some(host) = host.attachment() else {
        return Err(gap("conditional:is_filter:subject"));
    };
    let mut held = host.to_vec();
    let described = Printed::rule().describe(filter, Thing::Permanent)?.0;
    if otherwise {
        let [atom] = described.as_slice() else {
            return Err(gap("conditional:otherwise"));
        };
        held.push(lacks(atom).ok_or_else(|| gap("conditional:otherwise"))?);
    } else {
        held.extend(described);
    }
    let mut abilities = lower_static(effect, site)?;
    for a in &mut abilities {
        let affects = match &mut a.effect {
            StaticEffect::Continuous(kir::Lasting {
                hold:
                    kir::Open {
                        scope: affects,
                        condition: None,
                    },
                ..
            }) => affects,
            StaticEffect::Rule {
                rule,
                condition: None,
            } => (rule.scope_mut()).ok_or_else(|| gap("conditional:is_filter:effect"))?,
            _ => return Err(gap("conditional:is_filter:effect")),
        };
        let Some(rest) = affects.attachment() else {
            return Err(gap("conditional:is_filter:effect"));
        };
        let mut atoms = held.clone();
        atoms.extend(rest.iter().filter(|atom| !held.contains(atom)).cloned());
        *affects = Scope::attached(Pred(atoms));
    }
    Ok(abilities)
}

/// CR 301.5, 303.4: `abilities` on a host called "it" say what kind of
/// permanent `first` called it ("enchanted creature").
pub(super) fn same_host(
    mut abilities: Vec<StaticAbility>,
    first: &[StaticAbility],
) -> Vec<StaticAbility> {
    fn host(effect: &mut StaticEffect) -> Option<&mut Scope> {
        match effect {
            StaticEffect::Continuous(kir::Lasting {
                hold: kir::Open { scope: affects, .. },
                ..
            }) => Some(affects),
            StaticEffect::Rule { rule, .. } => rule.scope_mut(),
            _ => None,
        }
        .filter(|affects| affects.attachment().is_some())
    }
    let noun = first.first().and_then(|ability| {
        let mut effect = ability.effect.clone();
        host(&mut effect)?.attachment().map(<[_]>::to_vec)
    });
    for affects in abilities.iter_mut().filter_map(|a| host(&mut a.effect)) {
        let mut atoms = noun.clone().unwrap_or_default();
        let rest = affects.attachment().unwrap_or_default();
        atoms.extend(
            rest.iter()
                .filter(|a| !atoms.contains(a))
                .cloned()
                .collect::<Vec<_>>(),
        );
        *affects = Scope::attached(Pred(atoms));
    }
    abilities
}

/// The test an object passes exactly when it fails `atom`.
fn lacks(atom: &kir::Atom) -> Option<kir::Atom> {
    use kir::Atom;
    Some(match atom.clone() {
        Atom::Type { kind } => Atom::isnt(Atom::Type { kind }),
        Atom::Subtype { subtype } => Atom::isnt(Atom::Subtype { subtype }),
        Atom::Color { color } => Atom::isnt(Atom::Color { color }),
        Atom::Supertype { supertype } => Atom::isnt(Atom::Supertype { supertype }),
        Atom::Keyword { keyword } => Atom::isnt(Atom::Keyword { keyword }),
        _ => return None,
    })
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
