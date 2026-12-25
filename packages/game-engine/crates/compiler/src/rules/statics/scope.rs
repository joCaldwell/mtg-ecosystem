//! Static scopes, subject filters, players and condition combinators (CR 611.3a).
use super::*;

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
        R::Variant29(x) if !spell => {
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
        R::Variant29(_) => Err(gap("scope:attached:spell")),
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
pub(super) fn host_filter_fold(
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
        R::Variant29(_) => scope(what, false)?,
        other if crate::references::names_attached_host(other) => Scope::attached(Pred(vec![])),
        _ => return Err(gap("conditional:is_filter:subject")),
    };
    let Some(host) = host.attachment() else {
        return Err(gap("conditional:is_filter:subject"));
    };
    let mut held = host.to_vec();
    let described = static_filter(filter)?.0;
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
            })
            | StaticEffect::Rule {
                rule: StaticRule::Combat { affects, .. },
                condition: None,
            } => affects,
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
            })
            | StaticEffect::Rule {
                rule: StaticRule::Combat { affects, .. },
                ..
            } => affects.attachment().is_some().then_some(affects),
            _ => None,
        }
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
        Atom::Type { kind } => Atom::NotType { kind },
        Atom::Subtype { subtype } => Atom::NotSubtype { subtype },
        Atom::Color { color } => Atom::NotColor { color },
        Atom::Supertype { supertype } => Atom::NotSupertype { supertype },
        Atom::Keyword { keyword } => Atom::NotKeyword { keyword },
        _ => return None,
    })
}

pub(super) fn matching(filter: &ast::ObjectFilter, spell: bool) -> Result<Scope, Failure> {
    spells(filter, spell).map(Scope::matching)
}

/// CR 611.3a: takes each bound counted anew at each cast out of `copy`, "where
/// X is the number of time counters on this", and reads it from the `printed`
/// filter, whose references the account knows.
pub(super) fn take_counted(
    printed: &ast::ObjectFilter,
    copy: &mut ast::ObjectFilter,
) -> Result<Vec<kir::Atom>, Failure> {
    let counted = |property: &ast::PropertyConstraint| {
        !matches!(
            *property.comparison.value,
            ast::Amount::Fixed(_) | ast::Amount::Attribute(_)
        )
    };
    copy.properties = (copy.properties.take())
        .map(|all| all.into_iter().filter(|one| !counted(one)).collect())
        .filter(|kept: &Vec<_>| !kept.is_empty());
    let found = printed
        .properties
        .iter()
        .flatten()
        .filter(|one| counted(one));
    found
        .map(|property| {
            let value = super::numbers::number(&property.comparison.value)?;
            crate::operands::measured_property(property, value)
        })
        .collect()
}

/// What `filter` asks, of a spell as it is cast or of a card played.
pub(in crate::rules) fn spells(printed: &ast::ObjectFilter, spell: bool) -> Result<Pred, Failure> {
    let mut filter = printed.clone();
    let counted = take_counted(printed, &mut filter)?;
    if spell {
        spell_class(&mut filter)?;
    }
    // CR 110.4b: "a permanent spell" is one that would become a permanent.
    let permanent = (filter.permanent.take_if(|_| spell)).map(|_| kir::Atom::permanent_card());
    let mut pred = static_filter(&filter)?;
    pred.0.extend(counted);
    pred.0.extend(permanent);
    Ok(pred)
}

/// CR 109.2: a spell rule's subject and each of its alternatives at any
/// depth ("Treefolk spells and Shaman spells") are spells. The class is
/// dropped; any other class ("artifact permanents") is refused.
fn spell_class(filter: &mut ast::ObjectFilter) -> Result<(), Failure> {
    match filter.cls {
        Some(ast::ObjectFilterCls::Spell) => filter.cls = None,
        Some(_) => return Err(gap("scope:spell-class")),
        None => {}
    }
    for child in filter
        .any_of
        .iter_mut()
        .chain(filter.all_of.iter_mut())
        .flatten()
    {
        spell_class(child)?;
    }
    Ok(())
}

/// CR 611.3a: a set named as alternatives of different classes ("cards
/// that aren't on the battlefield, spells, and permanents"), one per
/// part, since each class reads its own zones.
pub(super) fn class_alternatives(what: &ast::ObjectRef) -> Option<Vec<ast::ObjectRef>> {
    let filter = match what {
        ast::ObjectRef::Each(x) => &x.filter,
        ast::ObjectRef::All(x) => &x.filter,
        _ => return None,
    };
    let children = filter.any_of.as_ref()?;
    if present_fields(filter) != ["any_of"]
        || children.len() < 2
        || children.iter().any(|child| child.cls.is_none())
    {
        return None;
    }
    Some(
        children
            .iter()
            .map(|child| {
                let mut part = what.clone();
                if let ast::ObjectRef::Each(x) = &mut part {
                    *x.filter = child.clone();
                } else if let ast::ObjectRef::All(x) = &mut part {
                    *x.filter = child.clone();
                }
                part
            })
            .collect(),
    )
}

/// CR 109.2, 109.2a-b, 611.3a: a characteristic change on "spells" reaches
/// the stack, and one on "cards that aren't on the battlefield" every other
/// zone. "Permanent" there is the card's type (CR 110.4a-b). `None` for any
/// other subject, which [`scope`] lowers.
pub(super) fn zoned_scope(what: &ast::ObjectRef) -> Result<Option<Scope>, Failure> {
    let mut filter = match what {
        ast::ObjectRef::Each(x) => x.filter.clone(),
        ast::ObjectRef::All(x) => x.filter.clone(),
        _ => return Ok(None),
    };
    let zone = match (filter.cls.as_ref(), filter.outside_zone.as_deref()) {
        (Some(ast::ObjectFilterCls::Spell), None) => kir::ZoneExpr::Stack,
        (Some(ast::ObjectFilterCls::Card), Some(outside))
            if outside.zone == ast::Zone::Battlefield
                && outside.position.is_none()
                && outside.depth.is_none()
                && outside.owner.is_none() =>
        {
            filter.outside_zone = None;
            kir::ZoneExpr::NotBattlefield
        }
        _ => return Ok(None),
    };
    filter.cls = None;
    let permanent = filter.permanent.take().map(|_| kir::Atom::permanent_card());
    let mut pred = static_filter(&filter)?;
    pred.0.extend(permanent);
    Ok(Some(Scope::Matching {
        filter: pred,
        member: None,
        zone,
    }))
}

pub(super) fn static_filter(filter: &ast::ObjectFilter) -> Result<Pred, Failure> {
    lower_static_filter(filter).map_err(|e| gap(&format!("scope:{}", e.reason)))
}

pub(in crate::rules) fn player(who: &ast::PlayerRef) -> Result<PlayerExpr, Failure> {
    match who {
        ast::PlayerRef::You(_) => Ok(PlayerExpr::static_controller()),
        ast::PlayerRef::EachOpponent(_) => {
            Ok(PlayerExpr::opponents_of(PlayerExpr::static_controller()))
        }
        ast::PlayerRef::EachPlayer(_) => Ok(PlayerExpr::EachPlayer),
        other => crate::operands::chosen_player(other, true).ok_or_else(|| gap("player")),
    }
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
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    match zone.owner.as_deref() {
        Some(Owner::Your) => Ok(ZoneExpr::Graveyard {
            of: PlayerExpr::static_controller(),
        }),
        None | Some(Owner::Any | Owner::EachPlayer | Owner::AllPlayers) => Ok(ZoneExpr::Graveyards),
        _ => Err(gap("conditional:graveyard-owner")),
    }
}
