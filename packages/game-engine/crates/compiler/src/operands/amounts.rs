use super::*;

/// CR 107.1: a positive fixed number.
pub(crate) fn fixed_positive_amount(amount: &ast::Amount) -> Result<Quantity, Failure> {
    match amount {
        ast::Amount::Fixed(n) if n.value > 0 && u32::try_from(n.value).is_ok() => {
            Ok(Quantity::from(n.value))
        }
        ast::Amount::Fixed(_) => Err(operand("amount", "fixed:range")),
        other => Err(operand("amount", variant(other))),
    }
}

/// CR 613.4c: a fixed signed power or toughness change.
pub(crate) fn signed_fixed(value: &ast::SignedAmount) -> Result<Quantity, Failure> {
    let ast::SignedAmount { sign, amount } = value;
    let ast::Amount::Fixed(n) = &**amount else {
        return Err(operand("signed_amount", variant(&**amount)));
    };
    let value = u32::try_from(n.value)
        .map(i64::from)
        .map_err(|_| operand("signed_amount", "fixed:range"))?;
    Ok(Quantity::from(match **sign {
        ast::SignedAmountSign::N1 => value,
        ast::SignedAmountSign::Minus1 => -value,
    }))
}

pub(crate) fn lower_other_casts_mana_value(
    sum: &ast::AmountCastManaValueSum,
    _context: Context,
) -> Result<Amount, Failure> {
    match (&*sum.who, &*sum.excluding) {
        (ast::PlayerRef::You(_), ast::ObjectRef::This(this)) if this.noun == "spell" => {
            Ok(kir::HistoryQuery {
                window: kir::HistoryWindow::Turn,
                player: kir::HistoryPlayer::Controller,
                event: kir::HistoryEvent::Cast {
                    filter: kir::HistoryCast {
                        exclude_invocation: true,
                        ..kir::HistoryCast::default()
                    },
                },
                aggregate: kir::HistoryAggregate::Sum {
                    field: kir::HistoryField::ManaValue {},
                },
            }
            .amount())
        }
        _ => Err(operand("amount", "cast_mana_value_sum:scope")),
    }
}

pub(crate) fn fixed_product(factors: Vec<Amount>) -> Result<Amount, Failure> {
    if factors.len() < 2 {
        return Err(operand("amount", "product:arity"));
    }
    let mut factor = Quantity::from(1);
    let mut of = None;
    for value in factors {
        match value {
            Amount::Fixed { value } if !value.is_negative() => factor.multiply(&value),
            value if of.is_none() => of = Some(value),
            _ => return Err(operand("amount", "product:several_dynamic_factors")),
        }
    }
    Ok(match of {
        Some(of) if factor == Quantity::from(1) => of,
        Some(of) if factor > Quantity::zero() => Amount::Times {
            factor,
            of: Box::new(of),
        },
        _ => Amount::Fixed { value: factor },
    })
}

/// CR 400.2, 402.3, 608.2h: count objects matching a public filter, or the
/// size of your hand. The engine never counts filtered hidden cards.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(crate) fn lower_count(count: &ast::AmountCount, context: Context) -> Result<Amount, Failure> {
    lower_count_with(&count.of, context, None, |filter| {
        lower_filter(filter, context)
    })
}

pub(crate) fn lower_count_with(
    of: &ast::ObjectFilter,
    context: Context,
    resolved_owner: Option<PlayerExpr>,
    lower: impl FnOnce(&ast::ObjectFilter) -> Result<Pred, Failure>,
) -> Result<Amount, Failure> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    if let Some(moves) = crate::compose::moves_this_turn(of)? {
        return Ok(moves);
    }
    let mut filter = of.clone();
    let zone = match filter.zone.take().as_deref() {
        None
        | Some(ast::ZoneRef {
            zone: ast::Zone::Battlefield,
            owner: None,
            depth: None,
            position: None,
        }) => kir::ZoneExpr::Battlefield,
        Some(ast::ZoneRef {
            zone: ast::Zone::Graveyard,
            owner,
            depth: None,
            position: None,
        }) => match owner.as_deref() {
            Some(Owner::Your) => kir::ZoneExpr::Graveyard {
                of: PlayerExpr::you(context),
            },
            Some(Owner::Any | Owner::EachPlayer | Owner::AllPlayers) => kir::ZoneExpr::Graveyards,
            _ => kir::ZoneExpr::Graveyard {
                of: resolved_owner.ok_or_else(|| operand("amount", "count:graveyard_owner"))?,
            },
        },
        Some(ast::ZoneRef {
            zone: ast::Zone::Hand,
            owner,
            depth: None,
            position: None,
        }) => kir::ZoneExpr::Hand {
            of: if owner.as_deref() == Some(&Owner::Your) {
                PlayerExpr::you(context)
            } else {
                resolved_owner.ok_or_else(|| operand("amount", "count:hand_owner"))?
            },
        },
        Some(other) => return Err(operand("amount", format!("count:{}", variant(&other.zone)))),
    };
    if zone != kir::ZoneExpr::Battlefield {
        if filter.cls == Some(ast::ObjectFilterCls::Card) {
            filter.cls = None;
        }
        if matches!(zone, kir::ZoneExpr::Hand { .. }) && !present_fields(&filter).is_empty() {
            return Err(operand("amount", "count:filtered_hand"));
        }
    }
    // The account answers for the printed filter's nodes (CR 608.2c).
    let filter = crate::references::copied(of, filter);
    Ok(Amount::Count {
        set: SetExpr::Matching {
            zone,
            filter: lower(&filter)?,
        },
    })
}

/// CR 608.2h: "[N] for each [filter]" is N times the number of objects the
/// filter matches as the step is performed, counted once. A filter term
/// outside the count tables, or an object reference ("for each creature
/// destroyed this way"), rejects.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(crate) fn lower_for_each(
    for_each: &ast::ObjectFilter,
    per_object: &ast::Amount,
    context: Context,
) -> Result<Amount, Failure> {
    lower_each_filter(for_each, per_object, context)
}

pub(crate) fn lower_each_filter(
    printed: &ast::ObjectFilter,
    per_object: &ast::Amount,
    context: Context,
) -> Result<Amount, Failure> {
    let factor = match per_object {
        ast::Amount::Fixed(n) if n.value > 0 && u32::try_from(n.value).is_ok() => n.value,
        _ => return Err(operand("forEach", "per_object_amount")),
    };
    // CR 205.3a, 608.2h: a board object with either listed subtype
    // contributes one member, even when it has both.
    let mut filter = printed.clone();
    let any = filter.any_of.take();
    let filter = crate::references::copied(printed, filter);
    // CR 109.1: "for each other [permanent]" in a permanent's own ability
    // excludes its source; the exclusion is proven before lowering.
    let board = filter
        .zone
        .as_deref()
        .is_none_or(|zone| zone.zone == ast::Zone::Battlefield);
    let count = match crate::compose::moves_this_turn(printed)? {
        Some(moves) => moves,
        None => lower_count_with(&filter, context, None, |filter| {
            let mut pred = if board {
                board_filter(filter, context, false)?
            } else {
                lower_filter(filter, context)?
            };
            if let Some(alternatives) = any {
                if alternatives.is_empty()
                    || alternatives
                        .iter()
                        .any(|item| only_field(item) != Some("subtypes"))
                {
                    return Err(operand("filter", "any_of"));
                }
                pred.0.push(Atom::AnyOf {
                    alternatives: alternatives
                        .iter()
                        .map(lower_card_filter)
                        .collect::<Result<_, _>>()?,
                });
            }
            Ok(pred)
        })?,
    };
    Ok(if factor == 1 {
        count
    } else {
        Amount::Times {
            factor: Quantity::from(factor),
            of: Box::new(count),
        }
    })
}

/// CR 107.3, 608.2h: the sentence binding "where X is [a number]" as the
/// amount each step that reads X evaluates when it is performed: a count
/// of a public set, the greatest power, toughness or mana value among
/// permanents, or your devotion (CR 700.5). A count announced at casting,
/// another player's referent or any other quantity rejects by name.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(crate) fn lower_x_binding(
    bindings: &[ast::SentenceBindingsItem],
    context: Context,
    vars: &crate::compose::vars::VarIds,
) -> Result<Option<kir::Amount>, Failure> {
    let [binding] = bindings else {
        return if bindings.is_empty() {
            Ok(None)
        } else {
            Err(operand("bindings", "several"))
        };
    };
    // The archive binds only X (`LitX`); decoding has already proved it.
    let ast::LitX::X = binding.variable;
    if binding.as_of.is_some() {
        return Err(operand("bindings", "as_of"));
    }
    lower_number(&binding.value, context, vars).map(Some)
}

/// A number the game supplies as a step is performed ([`lower_x_binding`]).
pub(crate) fn lower_number(
    amount: &ast::Amount,
    context: Context,
    vars: &crate::compose::vars::VarIds,
) -> Result<kir::Amount, Failure> {
    match amount {
        ast::Amount::Count(count) => lower_count(count, context),
        amount @ ast::Amount::CounterCount(_) => {
            source_counter_amount(amount, &PlayerExpr::you(context))
        }
        ast::Amount::AttributeExtremum(extremum) => {
            lower_greatest(extremum, context, vars.bind().id(), "bindings", |filter| {
                // CR 109.1, 201.5: an activated ability's "other" is besides
                // its source.
                match context {
                    Context::Activated => super::filters::board_filter(filter, context, false),
                    _ => lower_filter(filter, context),
                }
            })
        }
        // CR 208.1: "the total power of attacking creatures".
        ast::Amount::AttributeSum(sum)
            if sum.attribute == ast::ObjectFilterImplicitComparisonAttribute::Power
                && let ast::ObjectRef::Each(each) = &*sum.among =>
        {
            match lower_count_with(&each.filter, context, None, |filter| {
                lower_filter(filter, context)
            })? {
                Amount::Count {
                    set:
                        set @ SetExpr::Matching {
                            zone: kir::ZoneExpr::Battlefield,
                            ..
                        },
                } => Ok(Amount::Total {
                    set,
                    stat: kir::Stat::Power,
                }),
                _ => Err(operand("bindings", "attribute_sum:zone")),
            }
        }
        ast::Amount::Devotion(devotion) => lower_devotion(devotion, context),
        // CR 102.3: "the number of opponents you have".
        ast::Amount::OpponentCount(count) if matches!(*count.who, ast::PlayerRef::You(_)) => {
            Ok(Amount::CountPlayers {
                players: PlayerExpr::opponents(context),
            })
        }
        ast::Amount::PlayerCount(count) => lower_player_count(count, context, vars),
        // CR 208.3, 202.3: the source's own power, toughness or mana value
        // as the reading step is performed; or CR 607.2a: the exiled card's.
        amount @ ast::Amount::Attribute(_) => source_stat(amount)
            .or_else(|| crate::compose::linked_exile::measured(amount))
            .ok_or_else(|| operand("bindings", "attribute")),
        amount @ (ast::Amount::CastCount(_)
        | ast::Amount::LifeChange(_)
        | ast::Amount::ManaSpent(_)
        | ast::Amount::PlayerActionCount(_)
        | ast::Amount::AttackedPlayerCount(_)
        | ast::Amount::CombatHistoryCount(_)) => lower_history_amount(amount, "bindings"),
        other => Err(operand("bindings", variant(other))),
    }
}

/// CR 208.3, 202.3: "this creature's power", toughness or mana value: the
/// source's own stat, current or last known.
pub(super) fn source_stat(amount: &ast::Amount) -> Option<Amount> {
    match measured_attribute(amount)? {
        (ast::ObjectRef::SelfObject(_) | ast::ObjectRef::This(_), stat) => Some(Amount::StatOf {
            object: Ref::Source,
            stat,
        }),
        _ => None,
    }
}

/// CR 208.3, 202.3: an object's power, toughness or mana value.
pub(crate) fn measured_attribute(amount: &ast::Amount) -> Option<(&ast::ObjectRef, kir::Stat)> {
    use ast::PropertyConstraintProperty as Property;
    let ast::Amount::Attribute(attribute) = amount else {
        return None;
    };
    let stat = match attribute.attribute {
        Property::Power => kir::Stat::Power,
        Property::Toughness => kir::Stat::Toughness,
        Property::ManaValue => kir::Stat::ManaValue,
        _ => return None,
    };
    Some((&attribute.of, stat))
}

/// CR 119.3, 601.2h, 903.8: a number read from committed history
/// ([`crate::compose::history_amount`]), or its refusal under `kind`.
pub(crate) fn lower_history_amount(amount: &ast::Amount, kind: &str) -> Result<Amount, Failure> {
    match crate::compose::history_amount(amount) {
        Ok(Some(query)) => Ok(query.amount()),
        Ok(None) => Err(operand(kind, variant(amount))),
        Err(reason) => Err(operand(kind, reason)),
    }
}

/// CR 208.1, 202.3, 608.2h: the greatest current stat in a public set.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(crate) fn lower_greatest(
    extremum: &ast::AmountAttributeExtremum,
    context: Context,
    var: u32,
    operand_kind: &str,
    lower: impl FnOnce(&ast::ObjectFilter) -> Result<Pred, Failure>,
) -> Result<Amount, Failure> {
    if extremum.extremum != ast::AmountAttributeExtremumExtremum::Maximum {
        return Err(operand(operand_kind, "attribute_extremum:minimum"));
    }
    let Amount::Count {
        set:
            set @ SetExpr::Matching {
                zone: kir::ZoneExpr::Battlefield,
                ..
            },
    } = lower_count_with(&extremum.among, context, None, lower)?
    else {
        return Err(operand(operand_kind, "attribute_extremum:zone"));
    };
    let stat = attribute_stat(extremum.attribute);
    Ok(Amount::greatest_stat_of(var, set, stat))
}

/// CR 202.3, 208.1: the number a printed attribute names.
pub(crate) fn attribute_stat(attribute: ast::ObjectFilterImplicitComparisonAttribute) -> kir::Stat {
    use ast::ObjectFilterImplicitComparisonAttribute as Attribute;
    match attribute {
        Attribute::Power => kir::Stat::Power,
        Attribute::Toughness => kir::Stat::Toughness,
        Attribute::ManaValue => kir::Stat::ManaValue,
    }
}

pub(crate) fn lower_devotion(
    devotion: &ast::AmountDevotion,
    context: Context,
) -> Result<Amount, Failure> {
    if !matches!(*devotion.who, ast::PlayerRef::You(_)) {
        return Err(operand("bindings", "devotion:player"));
    }
    let colors = match &*devotion.colors {
        ast::AmountDevotionColors::Array((a,)) => vec![color(a)],
        ast::AmountDevotionColors::Array2((a, b)) => vec![color(a), color(b)],
        ast::AmountDevotionColors::Choice(_) => {
            return Err(operand("bindings", "devotion:chosen"));
        }
    };
    Ok(Amount::Devotion {
        player: PlayerExpr::you(context),
        colors,
    })
}

/// CR 400.3, 401.4, 401.7: the top or bottom of the object's owner's library,
/// a numbered place from its top, or its owner's graveyard.
pub(crate) fn lower_zone_destination(zone: &ast::ZoneRef) -> Result<kir::Destination, Failure> {
    match zone.clone() {
        ast::ZoneRef {
            zone: ast::Zone::Library,
            position: Some(ast::ObjectFilterZoneChangeHistoryFromZoneRefPosition::Top),
            depth,
            owner: Some(owner),
        } if matches!(
            *owner,
            ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::ItsOwner
        ) =>
        {
            match depth.map(u32::try_from) {
                None => Ok(kir::Destination::OwnerLibraryTop),
                Some(Ok(depth)) if depth > 1 => Ok(kir::Destination::OwnerLibraryNth { depth }),
                Some(_) => Err(operand("destination", "library_depth")),
            }
        }
        ast::ZoneRef {
            zone: ast::Zone::Library,
            position: Some(ast::ObjectFilterZoneChangeHistoryFromZoneRefPosition::Bottom),
            depth: None,
            owner: Some(owner),
        } if matches!(
            *owner,
            ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::ItsOwner
        ) =>
        {
            Ok(kir::Destination::OwnerLibraryBottom)
        }
        ast::ZoneRef {
            zone: ast::Zone::Graveyard,
            position: None,
            depth: None,
            owner: Some(owner),
        } if matches!(
            *owner,
            ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner::ItsOwner
        ) =>
        {
            Ok(kir::Destination::OwnerGraveyard)
        }
        other => Err(operand("destination", variant(&other.zone))),
    }
}

/// CR 122.1, 608.2h: "[N for each | the number of] [kind] counter(s) on
/// this [permanent]", or that `you` or your opponents have, read as the verb
/// is performed. Other recipients reject.
pub(crate) fn source_counter_amount(
    amount: &ast::Amount,
    you: &PlayerExpr,
) -> Result<kir::Amount, Failure> {
    let (factor, count) = match amount {
        ast::Amount::CounterCount(count) => (1, &**count),
        ast::Amount::Product(product) => match product.factors.as_slice() {
            [ast::Amount::Fixed(n), ast::Amount::CounterCount(count)]
                if n.value > 0 && u32::try_from(n.value).is_ok() =>
            {
                (n.value, &**count)
            }
            _ => return Err(operand("amount", "product")),
        },
        other => return Err(operand("amount", variant(other))),
    };
    use ast::AmountCounterCountOn as On;
    let of = lower_counter_amount(count, |on| match on {
        On::ObjectRef(on) if crate::references::names_source(on) => {
            Ok(CounterHolder::Object(Ref::Source))
        }
        On::ObjectRef(_) => Err(operand("amount", "counter_count:recipient")),
        On::PlayerRef(who) => match &**who {
            ast::PlayerRef::You(_) => Ok(CounterHolder::Player(you.clone())),
            ast::PlayerRef::EachOpponent(_) => {
                Ok(CounterHolder::Player(PlayerExpr::opponents_of(you.clone())))
            }
            _ => Err(operand("amount", "counter_count:player")),
        },
    })?;
    Ok(if factor == 1 {
        of
    } else {
        kir::Amount::Times {
            factor: Quantity::from(factor),
            of: Box::new(of),
        }
    })
}

/// CR 122.1: what the counters of a printed count are on.
pub(crate) enum CounterHolder {
    Object(Ref),
    Player(PlayerExpr),
}

/// CR 122.1: the counters on the object, or that the player has, `resolve`
/// names. A group of players is counted only as a printed total.
pub(crate) fn lower_counter_amount(
    count: &ast::AmountCounterCount,
    resolve: impl FnOnce(&ast::AmountCounterCountOn) -> Result<CounterHolder, Failure>,
) -> Result<Amount, Failure> {
    let ast::AmountCounterCount { counter, on, total } = count;
    use ast::ObjectFilterCounterConstraintsItemCounter as Counter;
    Ok(match resolve(on)? {
        CounterHolder::Object(object) => Amount::CountersOn {
            object,
            counter: match (&**counter, total) {
                (Counter::CounterSpec(spec), None) => Some(object_counter_kind(&spec.r#type)?),
                (Counter::Any, _) => None,
                _ => return Err(operand("amount", "counter_count:kind")),
            },
        },
        CounterHolder::Player(player) if player.is_group() && total.is_none() => {
            return Err(operand("amount", "counter_count:each_player"));
        }
        CounterHolder::Player(player) => Amount::PlayerCounters {
            player,
            counter: Some(
                named_player_counter(counter)
                    .ok_or_else(|| operand("amount", "counter_count:kind"))?,
            ),
        },
    })
}

/// CR 122.1: the permanent counter kinds whose rules the engine executes.
pub(crate) fn object_counter_kind(name: &str) -> Result<kir::CounterKind, Failure> {
    kir::CounterKind::printed(name)
        .ok_or_else(|| unsupported("effects.steps", "verb:put-counters:counter_kind"))
}
