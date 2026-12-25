use super::describe::says_whose;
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

fn other_casts_mana_value(sum: &ast::AmountCastManaValueSum) -> Result<Amount, Failure> {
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

/// CR 400.1, 401.3, 402.3, 404.2: where the things counted are. `owner` is
/// whose zone it is where the text names a player the place knows.
pub(crate) fn counted_zone(
    printed: Option<&ast::ZoneRef>,
    owner: Option<PlayerExpr>,
    at: &dyn Place,
) -> Result<kir::ZoneExpr, Failure> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    use kir::ZoneExpr as Z;
    let Some(printed) = printed else {
        return Ok(Z::Battlefield);
    };
    if printed.depth.is_some() || printed.position.is_some() {
        return Err(operand("amount", "count:zone"));
    }
    let of = match printed.owner.as_deref() {
        None => match printed.zone {
            ast::Zone::Battlefield => return Ok(Z::Battlefield),
            ast::Zone::Exile => return Ok(Z::Exile),
            ast::Zone::Graveyard => PlayerExpr::EachPlayer,
            _ => return Err(operand("amount", "count:zone-owner")),
        },
        Some(Owner::Your) => at.you(),
        Some(Owner::PlayerRef(who)) if matches!(**who, ast::PlayerRef::You(_)) => at.you(),
        Some(Owner::PlayerRef(who)) if matches!(**who, ast::PlayerRef::ChosenPlayer(_)) => {
            crate::operands::chosen_player(who, at.lasting())
                .ok_or_else(|| operand("amount", "count:zone-owner"))?
        }
        Some(Owner::AllOpponents | Owner::EachOpponent) => PlayerExpr::opponents_of(at.you()),
        Some(Owner::AllPlayers | Owner::EachPlayer | Owner::Any) => PlayerExpr::EachPlayer,
        Some(_) => owner.ok_or_else(|| operand("amount", "count:zone-owner"))?,
    };
    Ok(match printed.zone {
        ast::Zone::Graveyard if of == PlayerExpr::EachPlayer => Z::Graveyards,
        ast::Zone::Graveyard => Z::Graveyard { of },
        ast::Zone::Hand => Z::Hand { of },
        ast::Zone::Library => Z::Library { of },
        other => return Err(operand("amount", format!("count:{}", variant(&other)))),
    })
}

/// CR 400.2, 402.3, 608.2h: the things `of` describes, where it says they are.
/// How many cards a hidden zone holds is public; which ones is not.
pub(crate) fn matching(of: &ast::ObjectFilter, at: &mut dyn Place) -> Result<SetExpr, Failure> {
    let set = set(of, at)?;
    let parts = match &set {
        SetExpr::Union { parts } => parts.as_slice(),
        one => std::slice::from_ref(one),
    };
    let tells = |part: &SetExpr| matches!(part, SetExpr::Matching { zone, filter } if zone.hidden() && !filter.is_empty());
    if parts.iter().any(tells) {
        return Err(operand("amount", "count:hidden-cards"));
    }
    Ok(set)
}

/// The things `of` describes that `who` holds: the permanents they control, or
/// the cards in the zone of theirs that it names.
pub(crate) fn held(
    of: &ast::ObjectFilter,
    who: Option<PlayerExpr>,
    at: Printed<'_>,
) -> Result<SetExpr, Failure> {
    let mut set = matching(of, &mut at.whose(who.clone()))?;
    let Some(player) = who else {
        return Ok(set);
    };
    let parts = match &mut set {
        SetExpr::Union { parts } => parts.as_mut_slice(),
        one => std::slice::from_mut(one),
    };
    for part in parts {
        if let SetExpr::Matching { zone, filter } = part
            && zone.is_battlefield()
        {
            if says_whose(of) {
                return Err(operand("amount", "count:controller"));
            }
            filter.0.push(Atom::ControlledBy {
                player: player.clone(),
            });
        }
    }
    Ok(set)
}

/// "The number of [filter]", or how many times such a thing moved this turn.
pub(crate) fn count(of: &ast::ObjectFilter, at: &mut dyn Place) -> Result<Amount, Failure> {
    Ok(match crate::compose::moves_this_turn(of)? {
        Some(moves) => moves,
        None => Amount::Count {
            set: matching(of, at)?,
        },
    })
}

/// CR 608.2h: "[N] for each [thing]" is N times the number of them, counted
/// once as the step is performed.
pub(crate) fn per_count(factor: &ast::Amount, count: Amount) -> Result<Amount, Failure> {
    let factor = fixed_positive_amount(factor)?;
    Ok(if factor == Quantity::from(1) {
        count
    } else {
        Amount::Times {
            factor,
            of: Box::new(count),
        }
    })
}

/// CR 107.3: the number a sentence says X is, if it says so.
pub(crate) fn printed_x(
    bindings: &[ast::SentenceBindingsItem],
) -> Result<Option<&ast::Amount>, Failure> {
    match bindings {
        [] => Ok(None),
        // The archive binds only X (`LitX`); decoding has already proved it.
        [binding] if binding.as_of.is_none() => Ok(Some(&binding.value)),
        [_] => Err(operand("bindings", "as_of")),
        _ => Err(operand("bindings", "several")),
    }
}

/// CR 107.1, 107.3, 608.2h: the one lowering of a printed number. What a
/// place can then read of it is the contracts' to say.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(crate) fn lower_number(at: &mut dyn Place, amount: &ast::Amount) -> Result<Amount, Failure> {
    use ast::Amount as A;
    if let Some(own) = at.own(amount)? {
        return Ok(own);
    }
    let half = |at: &mut dyn Place, of: &ast::Amount, divisor, round| {
        let round_up = match round {
            ast::AmountHalfRound::Up => true,
            ast::AmountHalfRound::Down => false,
            ast::AmountHalfRound::Exact => return Err(operand("amount", "fraction:exact")),
        };
        // CR 107.1a: rounded as printed.
        Ok(Amount::Fraction {
            of: Box::new(lower_number(at, of)?),
            divisor,
            round_up,
        })
    };
    Ok(match amount {
        A::Fixed(n) if n.value >= 0 => Amount::fixed(n.value),
        A::Plus(sum) => {
            let mut terms = Vec::new();
            for term in [&sum.a, &sum.b] {
                match lower_number(at, term)? {
                    Amount::Sum { terms: inner } => terms.extend(inner),
                    other => terms.push(other),
                }
            }
            Amount::Sum { terms }
        }
        A::GreaterOf(greater) => {
            let (a, b) = &greater.of;
            Amount::GreaterOf {
                terms: vec![lower_number(at, a)?, lower_number(at, b)?],
            }
        }
        A::PartySize(party) => Amount::Party {
            player: players::player(&party.who, at)?,
        },
        A::Minus(difference) => Amount::Difference {
            minuend: Box::new(lower_number(at, &difference.a)?),
            subtrahend: Box::new(lower_number(at, &difference.b)?),
        },
        A::Twice(twice) => Amount::Times {
            factor: 2.into(),
            of: Box::new(lower_number(at, &twice.of)?),
        },
        A::Product(product) => fixed_product(
            (product.factors.iter())
                .map(|factor| lower_number(at, factor))
                .collect::<Result<_, _>>()?,
        )?,
        A::Half(of) => half(at, &of.of, 2, of.round)?,
        A::Third(of) => half(at, &of.of, 3, of.round)?,
        A::Count(count) => at.count(&count.of)?,
        A::CounterCount(count) => {
            use ast::AmountCounterCountOn as On;
            lower_counter_amount(count, |on| {
                Ok(match on {
                    On::ObjectRef(on) => CounterHolder::Object(at.object(on)?),
                    On::PlayerRef(who) => CounterHolder::Player(players::player(who, at)?),
                })
            })?
        }
        // CR 208.1, 202.3: "the total power of attacking creatures".
        A::AttributeSum(sum) => Amount::Total {
            set: at.among(&sum.among)?,
            stat: attribute_stat(sum.attribute),
        },
        A::AttributeExtremum(extremum) => {
            if extremum.extremum != ast::AmountAttributeExtremumExtremum::Maximum {
                return Err(operand("amount", "attribute_extremum:minimum"));
            }
            let set = counted(at.count(&extremum.among)?)?;
            Amount::greatest_stat_of(at.member(), set, attribute_stat(extremum.attribute))
        }
        // CR 105.2, 205.2a, 608.2h: a thing is a set of one.
        A::DistinctCount(distinct) => {
            use ast::AmountDistinctCountCharacteristic as C;
            Amount::Distinct {
                characteristic: match distinct.characteristic {
                    C::Color => kir::DistinctCharacteristic::Color,
                    C::CardType => kir::DistinctCharacteristic::CardType,
                    C::BasicLandType => kir::DistinctCharacteristic::BasicLandType,
                    C::Power => kir::DistinctCharacteristic::Power,
                    C::Name => kir::DistinctCharacteristic::Name,
                    C::ManaValue => kir::DistinctCharacteristic::ManaValue,
                    C::CounterKind => kir::DistinctCharacteristic::CounterKind,
                    C::CreatureType => kir::DistinctCharacteristic::CreatureType,
                    other => {
                        let what = format!("distinct_count:{}", variant(&other));
                        return Err(operand("amount", what));
                    }
                },
                set: at.among(&distinct.among)?,
            }
        }
        A::Devotion(devotion) => Amount::Devotion {
            player: players::player(&devotion.who, at)?,
            colors: match &*devotion.colors {
                ast::AmountDevotionColors::Array((a,)) => vec![color(a)],
                ast::AmountDevotionColors::Array2((a, b)) => vec![color(a), color(b)],
                ast::AmountDevotionColors::Choice(_) => {
                    return Err(operand("amount", "devotion:chosen"));
                }
            },
        },
        // CR 700.5: the mana symbols of one color among the mana costs of
        // the permanents you control are your devotion to that color.
        A::ManaSymbols(symbols)
            if present_fields(&symbols.r#in) == ["cls", "control"]
                && symbols.r#in.cls == Some(ast::ObjectFilterCls::Permanent)
                && symbols.r#in.control == Some(ast::ObjectFilterControl::You) =>
        {
            Amount::Devotion {
                player: at.you(),
                colors: vec![color(&symbols.color)],
            }
        }
        // CR 607.2a, 208.3, 202.3: the exiled card's, or that of the thing
        // named.
        // CR 208.1: "its power" in "toughness greater than its power".
        A::Attribute(attribute) if crate::references::describes(&attribute.of) => Amount::StatOf {
            object: Ref::Described,
            stat: (measured_attribute(amount).map(|(_, stat)| stat))
                .ok_or_else(|| operand("amount", "unsupported object measure"))?,
        },
        A::Attribute(attribute) => match crate::compose::linked_exile::measured(amount) {
            Some(exiled) => exiled,
            None => {
                let (_, stat) = measured_attribute(amount)
                    .ok_or_else(|| operand("amount", "unsupported object measure"))?;
                Amount::StatOf {
                    object: at.object(&attribute.of)?,
                    stat,
                }
            }
        },
        A::KickerCount(count) if at.object(&count.of)? == Ref::Source => Amount::CostPayments {
            options: crate::compose::cast_options::own(mtg_contracts::CastKeyword::Kicker),
        },
        A::KickerCount(_) => return Err(operand("amount", "unlinked-kicker-count")),
        // CR 702.140d: the ability's own permanent, merged once per mutation.
        A::MutationCount(count) if at.object(&count.of)? == Ref::Source => Amount::Mutations {},
        // CR 102.2-102.3: "the number of opponents you have".
        A::OpponentCount(count) => match players::player(&count.who, at)? {
            you if you.is_you() => Amount::CountPlayers {
                players: PlayerExpr::opponents_of(you),
            },
            _ => return Err(operand("amount", "opponent_count:not_you")),
        },
        A::PlayerCount(count) => Amount::CountPlayers {
            players: players::player(&count.of, at)?,
        },
        // CR 709.5j: a Room has a door for each half.
        A::UnlockedDoorCount(doors) => {
            let unlocked = |half, mut rooms: Amount| {
                let Amount::Count {
                    set: SetExpr::Matching { filter, .. },
                } = &mut rooms
                else {
                    return Err(operand("amount", "unlocked_door_count"));
                };
                filter.0.push(Atom::Marked {
                    name: kir::MarkName::Unlocked,
                    is: Some(kir::MarkIs::Half(half)),
                });
                Ok(rooms)
            };
            let rooms = at.count(&doors.among)?;
            Amount::Sum {
                terms: vec![
                    unlocked(kir::SplitHalf::Left, rooms.clone())?,
                    unlocked(kir::SplitHalf::Right, rooms)?,
                ],
            }
        }
        // CR 702.179f.
        A::Speed(speed) => Amount::PlayerMark {
            player: players::player(&speed.who, at)?,
            name: kir::MarkName::Speed,
        },
        // CR 103.4.
        A::StartingLifeTotal(total) => Amount::StartingLife {
            player: players::player(&total.of, at)?,
        },
        A::LifeTotal(total) => Amount::LifeOf {
            player: players::player(&total.of, at)?,
        },
        // CR 102.2-102.3, 608.2h: one player's total, the highest in a group.
        A::LifeTotalExtremum(highest)
            if highest.extremum == ast::AmountAttributeExtremumExtremum::Maximum =>
        {
            let over = kir::Domain::players(players::player(&highest.among, at)?);
            let var = at.member();
            Amount::Greatest {
                var,
                over,
                of: Box::new(Amount::LifeOf {
                    player: PlayerExpr::Is {
                        who: Ref::BoundVar { id: var },
                    },
                }),
            }
        }
        // CR 102.2-102.3, 608.2h: the most any one of them has.
        A::PerPlayerExtremum(most)
            if !matches!(*most.count, ast::PerPlayerCount::EventResult(_)) =>
        {
            let over = kir::Domain::players(players::player(&most.among, at)?);
            let var = at.member();
            let of = match most.count.as_ref() {
                ast::PerPlayerCount::Controlled(count) => {
                    let mut set = at.count(&count.of)?;
                    let player = PlayerExpr::Is {
                        who: Ref::BoundVar { id: var },
                    };
                    match &mut set {
                        Amount::Count {
                            set: SetExpr::Matching { zone, filter },
                        } if zone.is_battlefield() => {
                            filter.0.push(Atom::ControlledBy { player });
                        }
                        _ => return Err(operand("amount", "per_player_extremum:count")),
                    }
                    set
                }
                _ => kir::HistoryQuery::count(
                    kir::HistoryWindow::Turn,
                    kir::HistoryEvent::Draw {},
                    kir::HistoryPlayer::BoundVar { id: var },
                )
                .amount(),
            };
            Amount::Greatest {
                var,
                over,
                of: Box::new(of),
            }
        }
        A::CastManaValueSum(sum) => other_casts_mana_value(sum)?,
        // CR 701.22a: only a scry's own trigger has the number, which the
        // instruction's check asks of its event.
        A::Variant(event) if matches!(event.as_ref(), ast::AmountVariant::ScryLookedAt(_)) => {
            Amount::Var {
                of: Ref::EventAmount,
            }
        }
        A::ChosenNumber(_) => crate::operands::chosen_number(at.lasting())
            .ok_or_else(|| operand("amount", "chosen-number"))?,
        // CR 119.3, 601.2h, 608.2i, 903.8: what the committed record says.
        other => match crate::compose::history_amount(other) {
            Ok(Some(query)) => query.amount(),
            Ok(None) => return Err(operand("amount", variant(other))),
            Err(reason) => return Err(operand("amount", reason)),
        },
    })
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

/// CR 202.3, 208.1: the number a printed attribute names.
pub(crate) fn attribute_stat(attribute: ast::ObjectFilterImplicitComparisonAttribute) -> kir::Stat {
    use ast::ObjectFilterImplicitComparisonAttribute as Attribute;
    match attribute {
        Attribute::Power => kir::Stat::Power,
        Attribute::Toughness => kir::Stat::Toughness,
        Attribute::ManaValue => kir::Stat::ManaValue,
    }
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
