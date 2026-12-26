use super::*;

/// CR 122.6, 707.9f: a fixed positive count of a kind, for each entrant
/// `only` describes.
fn fixed_counters(entry: &EntryCounter) -> bool {
    entry.counter.valid()
        && (entry.amount.as_fixed()).is_some_and(|value| *value >= Quantity::from(1))
}

/// CR 707.5: what a permanent can enter as a copy of.
fn copy_choices(choices: &SetExpr) -> bool {
    match choices {
        SetExpr::Matching {
            zone: ZoneExpr::Battlefield,
            filter,
        } => Acting::Permanent.reads(filter),
        SetExpr::Matching {
            zone: ZoneExpr::Graveyards | ZoneExpr::Graveyard { .. },
            ..
        } => Counting {
            site: Site::permanents(Moment::Now),
            read: Read::Give,
        }
        .supplies(&Amount::Count {
            set: choices.clone(),
        }),
        _ => false,
    }
}

/// What an entrant can have instead of counters: haste with no end is all
/// that an object keeps of its entry.
fn declined_entry(keywords: &[Keyword]) -> bool {
    matches!(
        keywords,
        [] | [Keyword {
            name: KeywordAbility::Haste,
            ..
        }]
    )
}

/// CR 113.10a, 614.12: a static ability another object can give an entrant
/// before it enters: counters of its own, read without its cast.
pub(in crate::kir) fn granted_entry_supported(ability: &crate::StaticAbility) -> bool {
    let StaticEffect::EntersWithCounters {
        affects: Scope::Source,
        kind,
        amount,
        condition,
        otherwise,
    } = &ability.effect
    else {
        return false;
    };
    let turn = |c: &Cond| {
        c.entry_history_test()
            .is_some_and(|(query, ..)| query.entry_damage())
    };
    let counted = match amount {
        Amount::Fixed { value } => *value > Quantity::zero(),
        Amount::History { query } => query.entry_damage() && condition.is_none(),
        _ => false,
    };
    ability.functioning_zone == crate::FunctioningZone::Battlefield
        && kind.valid()
        && counted
        && condition.as_ref().is_none_or(turn)
        && otherwise.as_deref().is_none_or(declined_entry)
}

/// CR 607.2d: whether each answer `pred` reads is one `definition` asks for.
pub(in crate::kir) fn answers_linked(pred: &Pred, definition: &crate::Definition) -> bool {
    let mut read = vec![];
    pred.answers_read(&mut read);
    let links = Links::of(definition);
    read.iter().all(|(of, what)| links.answers(of, *what))
}

/// CR 614.12: whether `filter` can be asked of a permanent about to enter.
fn entrant_read(filter: &Pred, definition: &crate::Definition) -> bool {
    Acting::Entrant.reads(filter) && answers_linked(filter, definition)
}

/// CR 607.2d: whether each word `condition` reads is one `definition` chooses.
pub(in crate::kir) fn words_linked(condition: &Cond, definition: &crate::Definition) -> bool {
    !condition.any_cond(&mut |c| {
        matches!(c, Cond::ChoseWord { of, .. }
            if (of.answer_link()).and_then(|link| Links::of(definition).kind(link))
                != Some(RefKind::Word))
    })
}

/// CR 614.12: the shape of one choice made as a permanent enters.
fn entry_choice_valid(
    choice: &EntryChoice,
    definition: &crate::Definition,
) -> Result<(), &'static str> {
    let unique = (definition.entry_choices())
        .filter(|other| other.link == choice.link)
        .count()
        == 1;
    if !unique || choice.link as usize >= Links::MOST {
        return Err("entry-choice:link");
    }
    // CR 702.104a: or the player an earlier of these choices named.
    let named = |player: &PlayerExpr| {
        (definition.entry_choices())
            .take_while(|other| other.link != choice.link)
            .any(|other| {
                Some(other.link) == player.answer_link()
                    && other.domain.answer() == Some(RefKind::Player)
            })
    };
    if !matches!(&choice.chooser, ChoiceBy::Decision { player, .. } if player.is_you() || named(player))
    {
        return Err("entry-choice:chooser");
    }
    match &choice.domain {
        // One value the game can list or count.
        ChoiceDomain::Value { kind }
            if kind.offers()
                && !matches!(kind, ValueDomain::CounterKind)
                && !matches!(kind, ValueDomain::Colors { maximum, .. } if *maximum != 1) => {}
        domain @ ChoiceDomain::Players { players, .. }
            if domain.answer() == Some(RefKind::Player)
                && everyone(players)
                && !players.is_you() => {}
        // CR 614.12c: distinct words, read by abilities of the card.
        ChoiceDomain::Words { words } => {
            let marked = |word: &String| {
                (definition.static_abilities.iter())
                    .any(|ability| ability.effect.anchor() == Some((choice.link, word)))
            };
            if !distinct_words(words) || !words.iter().any(marked) {
                return Err("entry-choice:anchor");
            }
        }
        _ => return Err("entry-choice"),
    }
    Ok(())
}

pub(super) fn validate_entry(
    effect: &StaticEffect,
    definition: &crate::Definition,
    on_battlefield: bool,
) -> Result<(), String> {
    let kind = definition.characteristics.kind;
    let invalid = |reason| Err(format!("cell:static:{reason}"));
    match effect {
        StaticEffect::ChooseOnEntry { choice } if on_battlefield => {
            entry_choice_valid(choice, definition).or_else(invalid)
        }
        StaticEffect::ChooseOnEntry { .. } => invalid("entry-choice"),
        StaticEffect::EnterAsCopy {
            choices,
            exceptions,
            counters,
            ..
        } if on_battlefield
            && copy_choices(choices)
            && counters.iter().all(|entry| {
                // CR 107.3m: X is the spell's whose resolution it enters by.
                (fixed_counters(entry) || entry.counter.valid() && entry.amount.is_announced_x())
                    && (entry.only.as_ref()).is_none_or(Pred::characteristics_only)
            }) =>
        {
            for exception in exceptions {
                if let Err(refused) = exception.admitted(false) {
                    return Err(format!("cell:static:enter-as-copy:{refused}"));
                }
            }
            Ok(())
        }
        StaticEffect::EnterAsCopy { .. } => invalid("enter-as-copy"),
        StaticEffect::EntersTapped { affects, condition } => match affects {
            Scope::Source if on_battlefield => match condition {
                None => Ok(()),
                Some(condition) if entry_condition(condition) => Ok(()),
                Some(_) => invalid("conditional-entry-tapped"),
            },
            Scope::Matching {
                filter,
                member: None,
                zone: ZoneExpr::Battlefield,
            } if on_battlefield && condition.is_none() && entrant_read(filter, definition) => {
                Ok(())
            }
            _ => invalid("enters-tapped"),
        },
        // CR 723.3a: only a preparation card enters prepared.
        StaticEffect::EntersMarked {
            name: MarkName::Prepared,
        } if on_battlefield
            && definition.layout == crate::FaceLayout::Preparation
            && definition.back_face.is_some() =>
        {
            Ok(())
        }
        StaticEffect::EntersMarked { .. } => invalid("enters-marked"),
        StaticEffect::DayOnEntry {} if on_battlefield => Ok(()),
        StaticEffect::DayOnEntry {} => invalid("day-night"),
        StaticEffect::PayLifeOrEnterTapped { amount } => {
            if on_battlefield && kind == CardKind::Land && *amount > Quantity::zero() {
                Ok(())
            } else {
                invalid("entry-life-payment")
            }
        }
        StaticEffect::RevealOrEnterTapped { filter } => {
            if on_battlefield
                && kind == CardKind::Land
                && !filter.0.is_empty()
                && described(&Plain::CARD, filter).is_ok()
            {
                Ok(())
            } else {
                invalid("entry-reveal")
            }
        }
        // CR 702.38a, 702.82a, c: any number of permanents, or of cards in
        // hand that share a creature type with it, and counters for each.
        StaticEffect::GiveToEnter {
            cost,
            optional,
            each: Some(each),
        } => {
            if on_battlefield
                && !optional
                && matches!(cost.n, crate::kir::CostN::Any)
                && match cost.act {
                    crate::kir::Act::Sacrifice => cost.valid_counting_x(),
                    crate::kir::Act::Reveal => (cost.filter())
                        .is_some_and(|is| matches!(&is.0[..], [one] if one.shares_source_type())),
                    _ => false,
                }
                && fixed_counters(each)
                && each.only.is_none()
            {
                Ok(())
            } else {
                invalid("entry-gift:each")
            }
        }
        // An optional gift is one object: taken whole or declined.
        StaticEffect::GiveToEnter {
            cost,
            optional,
            each: None,
        } => {
            let action = matches!(
                cost.act,
                crate::kir::Act::Sacrifice | crate::kir::Act::Discard
            );
            if on_battlefield
                && action
                && cost.valid()
                && cost
                    .count()
                    .is_some_and(|count| count == 1 || count > 1 && !optional)
            {
                Ok(())
            } else {
                invalid("entry-gift")
            }
        }
        StaticEffect::EntersWithCounters {
            affects,
            kind,
            amount,
            condition,
            otherwise,
        } => {
            let fixed = matches!(amount, Amount::Fixed { .. });
            let scope = match affects {
                Scope::Source => condition.as_ref().is_none_or(|c| {
                    let chosen = matches!(c, Cond::ChoseWord { of, .. }
                        if of.answer_link().is_some() && words_linked(c, definition));
                    chosen
                        || c.entry_history_test().is_some_and(|(query, ..)| {
                            query
                                .paid_options()
                                .is_none_or(|paid| definition.declares_paid(paid))
                        })
                        || entry_condition(c)
                }),
                Scope::Matching {
                    filter,
                    member: None,
                    zone: ZoneExpr::Battlefield,
                } => {
                    // CR 400.7d, 614.12: what the entrant's own cast recorded.
                    let of_cast = matches!(amount, Amount::History { query }
                        if query.cast_number() && query.named_cast().is_none());
                    // CR 614.12: anything else is read of this permanent,
                    // already on the battlefield.
                    let given = Counting {
                        site: Site::permanents(Moment::Now),
                        read: Read::Give,
                    };
                    (fixed || of_cast || given.supplies(amount))
                        && (condition.as_ref()).is_none_or(|c| condition_supported(c, Moment::Now))
                        && otherwise.is_none()
                        && entrant_read(filter, definition)
                }
                _ => false,
            };
            if on_battlefield
                && scope
                && otherwise.as_deref().is_none_or(declined_entry)
                && kind.valid()
                && (*affects != Scope::Source
                    || (Counting {
                        site: Site {
                            links: Links::of(definition),
                            ..Site::permanents(Moment::Now)
                        },
                        read: Read::Entry(&definition.cast_options),
                    })
                    .supplies(amount)
                    || *amount == Amount::announced_x())
            {
                Ok(())
            } else {
                invalid("entry-counters")
            }
        }
        StaticEffect::TurnsUpWithCounters { kind, amount } => {
            // CR 708.11: read as the permanent turns up, already in play.
            let counted = Counting {
                site: Site {
                    links: Links::of(definition),
                    ..Site::permanents(Moment::Now)
                },
                read: Read::Entry(&definition.cast_options),
            };
            let steady = matches!(amount, Amount::Fixed { .. } | Amount::Count { .. });
            if on_battlefield && kind.valid() && steady && counted.supplies(amount) {
                Ok(())
            } else {
                invalid("turn-up-counters")
            }
        }
        _ => unreachable!("non-entry effect passed to validate_entry"),
    }
}
