//! CR 604.1, 611.3a: the numbers and sets a static ability reads. What each
//! place can read of them is the table's (`kir::Amount::row`).
use super::*;
use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;

/// CR 400.2, 401.3, 402.3, 404.2: the permanents or cards a static ability
/// counts. How many cards a hand or library has is public, which ones is not.
/// "Your" is the source's controller's, or its owner's outside the
/// battlefield and the stack (CR 109.4-109.5).
pub(super) fn counted_set(
    filter: &ast::ObjectFilter,
    controller: Option<PlayerExpr>,
) -> Result<SetExpr, Failure> {
    // Another object is read from the printed node, not from a copy.
    let related = relations(filter, standing_object).map_err(|_| gap("count:relation"))?;
    let mut terms = filter.clone();
    take_relations(&mut terms);
    let zone = match terms.zone.take().as_deref() {
        None
        | Some(ast::ZoneRef {
            zone: ast::Zone::Battlefield,
            depth: None,
            position: None,
            owner: None,
        }) => ZoneExpr::Battlefield,
        Some(ast::ZoneRef {
            zone: zone @ (ast::Zone::Graveyard | ast::Zone::Hand | ast::Zone::Library),
            depth: None,
            position: None,
            owner,
        }) => {
            let you = PlayerExpr::static_controller();
            let of = match owner.as_deref() {
                Some(Owner::Your) => you,
                Some(Owner::AllOpponents | Owner::EachOpponent) => PlayerExpr::opponents_of(you),
                Some(Owner::AllPlayers | Owner::EachPlayer | Owner::Any) => PlayerExpr::EachPlayer,
                None if *zone == ast::Zone::Graveyard => PlayerExpr::EachPlayer,
                _ => return Err(gap("count:zone-owner")),
            };
            match zone {
                ast::Zone::Hand => ZoneExpr::Hand { of },
                ast::Zone::Library => ZoneExpr::Library { of },
                _ if of == PlayerExpr::EachPlayer => ZoneExpr::Graveyards,
                _ => ZoneExpr::Graveyard { of },
            }
        }
        Some(_) => return Err(gap("count:zone")),
    };
    // CR 110.4a: off the battlefield "permanent" is a card's type.
    let mut permanent = None;
    if zone != ZoneExpr::Battlefield {
        if terms.cls == Some(ast::ObjectFilterCls::Card) {
            terms.cls = None;
        }
        permanent = terms.permanent.take().map(|_| Atom::permanent_card());
        if controller.is_some() {
            return Err(gap("count:control-zone"));
        }
        // A quoted static's source is its holder, which no count binds.
        if !related.is_empty() {
            return Err(gap("count:relation"));
        }
    } else if !related.is_empty() && crate::references::in_quoted() {
        return Err(gap("count:relation"));
    }
    let terms = crate::references::copied(filter, terms);
    let mut filter = static_filter(&terms)?;
    filter.0.extend(permanent);
    if zone.hidden() && !filter.0.is_empty() {
        return Err(gap("count:hidden-cards"));
    }
    filter
        .0
        .extend(controller.map(|player| Atom::ControlledBy { player }));
    filter.0.extend(related);
    Ok(SetExpr::Matching { zone, filter })
}

/// A number a static ability reads.
pub(in crate::rules) fn number(value: &ast::Amount) -> Result<Amount, Failure> {
    use ast::Amount as A;
    let refused = || gap(&format!("number:{}", variant(value)));
    Ok(match value {
        A::Fixed(n) => Amount::fixed(n.value),
        A::Count(n) => match crate::compose::moves_this_turn(&n.of)? {
            Some(moves) => moves,
            None => Amount::Count {
                set: counted_set(&n.of, None)?,
            },
        },
        A::Plus(x) => {
            let mut terms = Vec::new();
            for term in [&x.a, &x.b] {
                match number(term)? {
                    Amount::Sum { terms: inner } => terms.extend(inner),
                    other => terms.push(other),
                }
            }
            Amount::Sum { terms }
        }
        A::Twice(x) => Amount::Times {
            factor: Quantity::from(2),
            of: Box::new(number(&x.of)?),
        },
        // CR 122.1: counters of one kind on the source itself, or that you
        // or your opponents have.
        A::CounterCount(_) => {
            crate::operands::source_counter_amount(value, &PlayerExpr::static_controller())
                .map_err(|_| refused())?
        }
        // CR 119.1: your own life total.
        A::LifeTotal(total) if matches!(&*total.of, ast::PlayerRef::You(_)) => Amount::LifeOf {
            player: PlayerExpr::static_controller(),
        },
        A::Devotion(n) => Amount::Devotion {
            player: player(&n.who)?,
            colors: match &*n.colors {
                ast::AmountDevotionColors::Array((a,)) => vec![color(a)],
                ast::AmountDevotionColors::Array2((a, b)) => vec![color(a), color(b)],
                ast::AmountDevotionColors::Choice(_) => return Err(gap("number:chosen-devotion")),
            },
        },
        // CR 700.5: the mana symbols of one color among the mana costs of
        // the permanents you control are your devotion to that color.
        A::ManaSymbols(x)
            if present_fields(&x.r#in) == ["cls", "control"]
                && x.r#in.cls == Some(ast::ObjectFilterCls::Permanent)
                && x.r#in.control == Some(ast::ObjectFilterControl::You) =>
        {
            Amount::Devotion {
                player: PlayerExpr::static_controller(),
                colors: vec![color(&x.color)],
            }
        }
        // A static ability's own allocator: no enclosing binder.
        A::AttributeExtremum(x) if x.extremum == ast::AmountAttributeExtremumExtremum::Maximum => {
            Amount::greatest_stat_of(0, counted_set(&x.among, None)?, stat(&x.attribute))
        }
        A::AttributeSum(x) => Amount::Total {
            set: match &*x.among {
                ast::ObjectRef::Each(each) => counted_set(&each.filter, None)?,
                ast::ObjectRef::All(all) => counted_set(&all.filter, None)?,
                _ => return Err(refused()),
            },
            stat: stat(&x.attribute),
        },
        A::DistinctCount(x) => {
            use ast::AmountDistinctCountCharacteristic as C;
            let ast::ObjectRef::Each(each) = &*x.among else {
                return Err(refused());
            };
            Amount::Distinct {
                characteristic: match x.characteristic {
                    C::CardType => kir::DistinctCharacteristic::CardType,
                    C::BasicLandType => kir::DistinctCharacteristic::BasicLandType,
                    C::Color => kir::DistinctCharacteristic::Color,
                    other => return Err(gap(&format!("number:distinct:{}", variant(&other)))),
                },
                set: counted_set(&each.filter, None)?,
            }
        }
        A::KickerCount(kicked) if crate::references::names_source(&kicked.of) => {
            Amount::CostPayments {
                options: crate::compose::cast_options::own(CastKeyword::Kicker),
            }
        }
        // CR 607.2a: a stat of the card the source's linked ability exiled.
        other => match crate::compose::history_amount(other) {
            Ok(Some(query)) => query.amount(),
            _ => crate::compose::linked_exile::measured(other).ok_or_else(refused)?,
        },
    })
}

fn stat(attribute: &ast::ObjectFilterImplicitComparisonAttribute) -> kir::Stat {
    use ast::ObjectFilterImplicitComparisonAttribute as A;
    match attribute {
        A::Power => kir::Stat::Power,
        A::Toughness => kir::Stat::Toughness,
        A::ManaValue => kir::Stat::ManaValue,
    }
}
