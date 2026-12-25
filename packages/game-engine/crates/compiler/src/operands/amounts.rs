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
    you: &PlayerExpr,
    owner: Option<PlayerExpr>,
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
        Some(Owner::Your) => you.clone(),
        Some(Owner::PlayerRef(who)) if matches!(**who, ast::PlayerRef::You(_)) => you.clone(),
        Some(Owner::PlayerRef(who)) if matches!(**who, ast::PlayerRef::ChosenPlayer(_)) => {
            crate::operands::chosen_player(who, *you == PlayerExpr::static_controller())
                .ok_or_else(|| operand("amount", "count:zone-owner"))?
        }
        Some(Owner::AllOpponents | Owner::EachOpponent) => PlayerExpr::opponents_of(you.clone()),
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

/// CR 400.2, 402.3, 608.2h: count objects matching a public filter, or the
/// size of a hand. The engine never counts filtered hidden cards.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(crate) fn lower_count_with(
    of: &ast::ObjectFilter,
    context: Context,
    resolved_owner: Option<PlayerExpr>,
    lower: impl FnOnce(&ast::ObjectFilter) -> Result<Pred, Failure>,
) -> Result<Amount, Failure> {
    if let Some(moves) = crate::compose::moves_this_turn(of)? {
        return Ok(moves);
    }
    let mut filter = of.clone();
    let zone = counted_zone(
        filter.zone.take().as_deref(),
        &PlayerExpr::you(context),
        resolved_owner,
    )?;
    if zone != kir::ZoneExpr::Battlefield {
        if filter.cls == Some(ast::ObjectFilterCls::Card) {
            filter.cls = None;
        }
        if zone.hidden() && !present_fields(&filter).is_empty() {
            return Err(operand("amount", "count:hidden-cards"));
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

/// What the place a number is printed at names: the things, players and sets
/// in it, and the numbers only that place has.
pub(crate) trait Place {
    /// CR 109.5: "you".
    fn you(&self) -> PlayerExpr;
    /// A name for the member of a set.
    fn member(&self) -> u32;
    fn object(&mut self, what: &ast::ObjectRef) -> Result<Ref, Failure>;
    fn player(&mut self, who: &ast::PlayerRef) -> Result<PlayerExpr, Failure>;
    /// "The number of [filter]".
    fn count(&mut self, of: &ast::ObjectFilter) -> Result<Amount, Failure>;
    /// A number no other place has, or reads its own way.
    fn own(&mut self, _amount: &ast::Amount) -> Result<Option<Amount>, Failure> {
        Ok(None)
    }
    /// The set "among [objects]" names.
    fn among(&mut self, among: &ast::ObjectRef) -> Result<SetExpr, Failure> {
        let filter = match among {
            ast::ObjectRef::Each(each) => &each.filter,
            ast::ObjectRef::All(all) => &all.filter,
            other => {
                return Ok(SetExpr::One {
                    object: self.object(other)?,
                });
            }
        };
        counted(self.count(filter)?)
    }
}

/// The set a count is of.
pub(crate) fn counted(count: Amount) -> Result<SetExpr, Failure> {
    match count {
        Amount::Count { set } => Ok(set),
        _ => Err(operand("amount", "among")),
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
            player: at.player(&party.who)?,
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
                    On::PlayerRef(who) => CounterHolder::Player(at.player(who)?),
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
            player: at.player(&devotion.who)?,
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
        A::OpponentCount(count) => match at.player(&count.who)? {
            you if you.is_you() => Amount::CountPlayers {
                players: PlayerExpr::opponents_of(you),
            },
            _ => return Err(operand("amount", "opponent_count:not_you")),
        },
        A::PlayerCount(count) => Amount::CountPlayers {
            players: at.player(&count.of)?,
        },
        // CR 103.4.
        A::StartingLifeTotal(total) => Amount::StartingLife {
            player: at.player(&total.of)?,
        },
        A::LifeTotal(total) => Amount::LifeOf {
            player: at.player(&total.of)?,
        },
        // CR 102.2-102.3, 608.2h: one player's total, the highest in a group.
        A::LifeTotalExtremum(highest)
            if highest.extremum == ast::AmountAttributeExtremumExtremum::Maximum =>
        {
            let over = kir::Domain::players(at.player(&highest.among)?);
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
            let over = kir::Domain::players(at.player(&most.among)?);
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
        A::ChosenNumber(_) => {
            crate::operands::chosen_number(at.you() == PlayerExpr::static_controller())
                .ok_or_else(|| operand("amount", "chosen-number"))?
        }
        // CR 119.3, 601.2h, 608.2i, 903.8: what the committed record says.
        other => match crate::compose::history_amount(other) {
            Ok(Some(query)) => query.amount(),
            Ok(None) => return Err(operand("amount", variant(other))),
            Err(reason) => return Err(operand("amount", reason)),
        },
    })
}

/// A place that knows its ability and what the game shows, and nothing an
/// earlier instruction did.
pub(crate) struct Printed<'a> {
    pub(crate) context: Context,
    pub(crate) vars: &'a crate::compose::vars::VarIds<'a>,
}

impl Place for Printed<'_> {
    fn you(&self) -> PlayerExpr {
        PlayerExpr::you(self.context)
    }
    fn member(&self) -> u32 {
        self.vars.bind().id()
    }
    fn object(&mut self, what: &ast::ObjectRef) -> Result<Ref, Failure> {
        match what {
            ast::ObjectRef::SelfObject(_) | ast::ObjectRef::This(_) => Ok(Ref::Source),
            _ if crate::references::names_source(what) => Ok(Ref::Source),
            // CR 602.2b: "the sacrificed creature's power".
            _ => match crate::references::paid_as(what) {
                Some(of) => Ok(Ref::Past {
                    of,
                    role: kir::StepRole::Objects,
                    side: Some(kir::Side::Was),
                }),
                None => Err(operand("object", variant(what))),
            },
        }
    }
    fn player(&mut self, who: &ast::PlayerRef) -> Result<PlayerExpr, Failure> {
        match who {
            ast::PlayerRef::You(_) => Ok(self.you()),
            who => counted_players(who, self.context, self.vars),
        }
    }
    fn count(&mut self, of: &ast::ObjectFilter) -> Result<Amount, Failure> {
        let context = self.context;
        // CR 109.1, 201.5: an activated ability's "other" is besides its
        // source.
        let board = context == Context::Activated && of.zone.as_deref().is_none_or(battlefield);
        lower_count_with(of, context, None, |filter| match board {
            true => super::filters::board_filter(filter, context, false),
            false => lower_filter(filter, context),
        })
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
