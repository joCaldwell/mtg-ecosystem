//! Zone-change trigger patterns: enters, dies, leaves, token creation, graveyard moves, discard, cycle, and mill.

use mtg_contracts::kir;

use super::{group_if_needed, only, plain, player_match, single, subject, tiers, unbound};
use crate::ast;
use crate::compose::{
    Atom, Card, CardKind, Context, EventPattern, Failure, PlayerExpr, Pred, Ref, Subject,
    attached_host, is_other_creature, lower_event_filter, present_fields, rules, strings,
    unsupported,
};
use crate::operands::one_filter as one;
use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as GraveyardOwner;

pub(super) fn enters(
    card: &Card<'_>,
    trigger: &ast::Trigger,
    enters: &ast::TriggerEnters,
) -> Result<EventPattern, Failure> {
    if enters.grouping.is_some() && only(trigger, &["what", "grouping"]) {
        return Ok(group_if_needed(
            EventPattern::Enters {
                from: None,
                object: subject(card, &enters.what)?,
                created: false,
            },
            true,
        ));
    }
    let what = Subject::of(&enters.what, crate::compose::Shape::Event);
    let attached = match what {
        Some(what) if plain(&what, "land", ast::ObjectFilterControl::You) => {
            Some(EventPattern::controlled_land_enters())
        }
        _ => None,
    };
    let typed = match &what {
        Some(Subject::Source) => Ok(EventPattern::self_enters()),
        Some(what) if is_other_creature(what) => Ok(EventPattern::other_creature_enters()),
        _ => Err(unbound()),
    };
    tiers(trigger, attached, typed, || single(card, trigger))
}

pub(super) fn dies(
    card: &Card<'_>,
    trigger: &ast::Trigger,
    died: &ast::TriggerDies,
) -> Result<EventPattern, Failure> {
    if died.grouping.is_some() {
        let mut each = died.clone();
        each.grouping = None;
        let each = dies(card, &ast::Trigger::Dies(Box::new(each.clone())), &each)?;
        return Ok(group_if_needed(each, true));
    }
    let what = Subject::of(&died.what, crate::compose::Shape::Event);
    let typed = match &what {
        Some(what) if plain(what, "creature", ast::ObjectFilterControl::Opponent) => {
            Ok(EventPattern::opponent_creature_dies())
        }
        // CR 201.5: "other" excludes this exact source incarnation.
        Some(what) if let Some((mut object, other)) = creature_death(what) => {
            if other {
                object.0.push(Atom::IsNot {
                    object: Ref::Source,
                });
            }
            Ok(EventPattern::Dies { object })
        }
        Some(Subject::Source) => Ok(EventPattern::self_dies()),
        Some(Subject::Host(host)) => {
            attached_host(card, host).map(|object| EventPattern::Dies { object })
        }
        _ => Err(unbound()),
    };
    tiers(trigger, None, typed, || single(card, trigger))
}

/// CR 603.6c: "from anywhere" uses the destination even when the
/// card came from the battlefield. An explicit exclusion narrows it.
pub(super) fn put_into_graveyard(
    card: &Card<'_>,
    trigger: &ast::Trigger,
    put: &ast::TriggerPutIntoGraveyard,
) -> Result<EventPattern, Failure> {
    use ast::TriggerPutIntoGraveyardFrom as From;
    let library = matches!(&*put.from, From::ZoneRef(zone) if zone.zone == ast::Zone::Library);
    if put.not_from.is_some() || library || matches!(*put.from, From::Anywhere) {
        return tiers(trigger, None, Err(unbound()), || {
            let not_from = match put.not_from.as_deref() {
                None => None,
                Some(ast::ZoneRef {
                    zone: ast::Zone::Battlefield,
                    position: None,
                    depth: None,
                    owner: None,
                }) => Some(kir::HistoryZone::Battlefield),
                _ => return moves_reject("notFrom"),
            };
            // CR 400.3: a card's library and its graveyard have one owner.
            let from = match &*put.from {
                From::Anywhere => None,
                From::ZoneRef(from) => {
                    let ordered = from.position.is_some() || from.depth.is_some();
                    match moved_from(from.zone, ordered, from.owner.as_deref()) {
                        Some(from) => Some(from),
                        None => return moves_reject("from"),
                    }
                }
                From::Zone(_) => return moves_reject("from"),
            };
            let unread = trigger.first_unread_field(&["what", "from", "to", "notFrom", "grouping"]);
            let own = crate::references::names_source(&put.what)
                || matches!(*put.what, ast::ObjectRef::SelfObject(_));
            let mut object = if own && unread.is_none() && put.grouping.is_none() {
                Pred::source()
            } else {
                moved_card(&put.what, unread)?
            };
            let (from, owner) = from.unzip();
            // The card's own trigger is its owner's already (CR 603.3a), and
            // whose library it was is whose graveyard it reached.
            let named = put.to.owner.as_deref().and_then(graveyard_owner);
            if let Some(owner) = owner.flatten()
                && object != Pred::source()
                && named.as_ref() != Some(&owner)
            {
                if put.to.owner.is_some() {
                    return moves_reject("from");
                }
                object.0.push(owner);
            }
            // "Your graveyard" is a zone the move itself names.
            let mut destination = put.to.as_ref().clone();
            if matches!(
                destination.owner.as_deref(),
                Some(GraveyardOwner::AnOpponent)
            ) {
                object.0.extend(
                    destination
                        .owner
                        .take()
                        .as_deref()
                        .and_then(graveyard_owner),
                );
            }
            let Some(to) = rules::cast_origin(&destination).filter(|to| to.is_graveyard()) else {
                return moves_reject("to");
            };
            if put.grouping.is_some() && not_from.is_some() {
                return moves_reject("notFrom");
            }
            Ok(Some(group_if_needed(
                EventPattern::Moves {
                    object,
                    from,
                    not_from,
                    to: Some(to),
                },
                put.grouping.is_some(),
            )))
        });
    }
    // CR 700.4: dying alone or together.
    if put.grouping.is_some() {
        let mut each = put.clone();
        each.grouping = None;
        let each = put_into_graveyard(
            card,
            &ast::Trigger::PutIntoGraveyard(Box::new(each.clone())),
            &each,
        )?;
        return Ok(group_if_needed(each, true));
    }
    tiers(trigger, None, Err(unbound()), || single(card, trigger))
}

/// The zone a card was put somewhere from, with whose library it was: that
/// is the card's owner (CR 400.3).
type Origin = (kir::HistoryZone, Option<Atom>);

fn moved_from(zone: ast::Zone, ordered: bool, owner: Option<&GraveyardOwner>) -> Option<Origin> {
    if ordered {
        return None;
    }
    match (zone, owner) {
        (ast::Zone::Library, None | Some(GraveyardOwner::Any)) => {
            Some((kir::HistoryZone::Library, None))
        }
        (ast::Zone::Library, Some(owner)) => {
            Some((kir::HistoryZone::Library, Some(graveyard_owner(owner)?)))
        }
        (ast::Zone::Battlefield, None) => Some((kir::HistoryZone::Battlefield, None)),
        _ => rules::cast_origin(&ast::ZoneRef {
            zone,
            position: None,
            depth: None,
            owner: owner.cloned().map(Box::new),
        })
        .map(|zone| (zone, None)),
    }
}

/// CR 406.1, 603.2c: "one or more cards are put into exile [from there]",
/// which is no departure: it doesn't look back (CR 603.10a).
pub(in super::super) fn put_into_exile(
    put: &ast::TriggerPutIntoZone,
) -> Option<Vec<Option<Origin>>> {
    use ast::ObjectFilterZoneChangeHistoryFrom as From;
    if one(&put.what).and_then(|filter| filter.cls) != Some(ast::ObjectFilterCls::Card)
        || rules::cast_origin(&put.to) != Some(kir::HistoryZone::Exile)
    {
        return None;
    }
    match (put.from.as_deref(), put.from_any_of.as_deref()) {
        (None | Some(From::Anywhere), None) => Some(vec![None]),
        (Some(From::ZoneRef(from)), None) => Some(vec![Some(moved_from(
            from.zone,
            from.position.is_some() || from.depth.is_some(),
            from.owner.as_deref(),
        )?)]),
        (None, Some(zones)) => (zones.iter())
            .map(|from| {
                let ordered = from.position.is_some() || from.depth.is_some();
                Some(Some(moved_from(from.zone, ordered, from.owner.as_deref())?))
            })
            .collect(),
        _ => None,
    }
}

pub(super) fn put_into_zone(
    card: &Card<'_>,
    trigger: &ast::Trigger,
    put: &ast::TriggerPutIntoZone,
) -> Result<EventPattern, Failure> {
    let Some(origins) = put_into_exile(put) else {
        return tiers(trigger, None, Err(unbound()), || single(card, trigger));
    };
    let unread = trigger.first_unread_field(&["what", "from", "fromAnyOf", "to", "grouping"]);
    let object = moved_card(&put.what, unread)?;
    let event = (origins.into_iter())
        .map(|origin| {
            let mut object = object.clone();
            let (from, owner) = origin.unzip();
            object.0.extend(owner.flatten());
            EventPattern::Moves {
                object,
                from,
                not_from: None,
                to: Some(kir::HistoryZone::Exile),
            }
        })
        .reduce(super::event_alternative)
        .ok_or_else(unbound)?;
    Ok(group_if_needed(event, put.grouping.is_some()))
}

/// CR 603.10a: "a card leaves your graveyard".
pub(super) fn leaves_zone(
    trigger: &ast::Trigger,
    leaves: &ast::TriggerLeavesZone,
) -> Result<EventPattern, Failure> {
    tiers(trigger, None, Err(unbound()), || {
        let from = rules::cast_origin(&leaves.from).filter(|from| from.is_graveyard());
        if from.is_none() {
            return moves_reject("from");
        }
        let unread = trigger.first_unread_field(&["what", "from", "grouping"]);
        Ok(Some(group_if_needed(
            EventPattern::Moves {
                object: moved_card(&leaves.what, unread)?,
                from,
                not_from: None,
                to: None,
            },
            leaves.grouping.is_some(),
        )))
    })
}

/// CR 603.6c: this object leaves the battlefield, optionally without dying.
pub(super) fn leaves(
    card: &Card<'_>,
    trigger: &ast::Trigger,
    leaves: &ast::TriggerLeaves,
) -> Result<EventPattern, Failure> {
    tiers(trigger, None, Err(unbound()), || {
        if !only(trigger, &["what", "withoutDying", "grouping"]) {
            return Ok(None);
        }
        let event = EventPattern::LeavesBattlefield {
            object: subject(card, &leaves.what)?,
            without_dying: leaves.without_dying.is_some(),
            to: None,
        };
        Ok(Some(group_if_needed(event, leaves.grouping.is_some())))
    })
}

/// CR 111.2, 701.7a: the creator owns each token it creates, and the
/// token enters at once, so "you create a [filtered] token" is the
/// creation of a token you own (never a resolving spell copy, CR
/// 111.13); "one or more" groups one create event (608.2f).
pub(super) fn creates_token(
    card: &Card<'_>,
    trigger: &ast::Trigger,
    created: &ast::TriggerCreatesToken,
) -> Result<EventPattern, Failure> {
    let you = PlayerExpr::you(Context::Triggered);
    tiers(trigger, None, Err(unbound()), || {
        let reject = |detail: &str| {
            Err(unsupported(
                "compose.block",
                format!("trigger:creates-token:{detail}"),
            ))
        };
        if let Some(field) = trigger.first_unread_field(&["who", "what", "grouping"]) {
            return reject(field);
        }
        if !matches!(created.who.as_ref(), ast::PlayerRef::You(_)) {
            return reject("who");
        }
        if !matches!(created.what.as_ref(), ast::ObjectRef::Filter(_)) {
            return reject("what");
        }
        let mut object = subject(card, &created.what)?;
        if !object.0.contains(&Atom::Token) {
            object.0.push(Atom::Token);
        }
        object.0.push(Atom::OwnedBy { player: you });
        Ok(Some(group_if_needed(
            EventPattern::Enters {
                from: None,
                object,
                created: true,
            },
            created.grouping.is_some(),
        )))
    })
}

pub(super) fn discards(
    trigger: &ast::Trigger,
    discard: &ast::TriggerDiscards,
) -> Result<EventPattern, Failure> {
    tiers(trigger, None, Err(unbound()), || {
        let event = discard_event(
            false,
            &discard.who,
            discard.what.as_deref(),
            trigger.first_unread_field(&["who", "what", "grouping", "causedBy"]),
        )?;
        let Some(mut event) = event else {
            return Ok(None);
        };
        if let Some(by) = &discard.caused_by {
            let Some((by, kir::TargetingKind::SpellOrAbility, _)) = super::actions::targeting(by)?
            else {
                return Err(unsupported("compose.block", "trigger:discard:causedBy"));
            };
            if let EventPattern::Discards { cause, .. } = &mut event {
                *cause = Some(by);
            }
        }
        Ok(Some(group_if_needed(event, discard.grouping.is_some())))
    })
}

pub(super) fn cycles(
    trigger: &ast::Trigger,
    cycle: &ast::TriggerCycle,
) -> Result<EventPattern, Failure> {
    tiers(trigger, None, Err(unbound()), || {
        discard_event(
            true,
            &cycle.who,
            Some(&cycle.what),
            trigger.first_unread_field(&["who", "what"]),
        )
    })
}

/// CR 701.17a, 603.2c: "[player] mills one or more [cards]".
pub(super) fn mills(
    trigger: &ast::Trigger,
    mill: &ast::TriggerMills,
) -> Result<EventPattern, Failure> {
    tiers(trigger, None, Err(unbound()), || {
        let reject = |detail: &str| {
            Err(unsupported(
                "compose.block",
                format!("trigger:mills:{detail}"),
            ))
        };
        if let Some(field) = trigger.first_unread_field(&["who", "what", "grouping"]) {
            return reject(field);
        }
        if mill.grouping.is_none() {
            return reject("per_card");
        }
        let Some(player) = mill.who.as_deref().and_then(player_match) else {
            return reject("player");
        };
        let Some(filter) = one(&mill.what).and_then(card_filter) else {
            return reject("what");
        };
        Ok(Some(EventPattern::Mills {
            player,
            card: lower_event_filter(&filter)?,
        }))
    })
}

/// CR 700.4, 603.10a: a filtered creature death a typed row admits: a
/// creature you control, optionally another, nontoken or non-Spirit one.
fn creature_death(what: &Subject<'_>) -> Option<(Pred, bool)> {
    match *what {
        Subject::Filter(f, 1)
            if f.properties.is_none()
                && strings(&f.types) == ["creature"]
                && f.control == Some(ast::ObjectFilterControl::You)
                && strings(&f.non_subtypes).iter().all(|s| s == "Spirit")
                && strings(&f.non_subtypes).len() <= 1 =>
        {
            let mut atoms = vec![Atom::Type {
                kind: CardKind::Creature,
            }];
            atoms.extend(
                strings(&f.non_subtypes)
                    .iter()
                    .map(|s| Atom::NotSubtype { subtype: s.clone() }),
            );
            atoms.push(Atom::ControlledBy {
                player: PlayerExpr::you(Context::Triggered),
            });
            if f.non_token == Some(true) {
                atoms.push(Atom::NotToken);
            }
            Some((Pred(atoms), f.other == Some(true)))
        }
        _ => None,
    }
}

/// CR 400.3: "your graveyard" or "an opponent's graveyard" is the card's
/// owner's, whoever controlled the permanent.
pub(super) fn graveyard_owner(whose: &GraveyardOwner) -> Option<Atom> {
    let player = match whose {
        GraveyardOwner::Your => PlayerExpr::you(Context::Triggered),
        GraveyardOwner::AnOpponent => PlayerExpr::opponents(Context::Triggered),
        _ => return None,
    };
    Some(Atom::OwnedBy { player })
}

fn moves_reject<T>(detail: &str) -> Result<T, Failure> {
    Err(unsupported(
        "compose.block",
        format!("trigger:moves:{detail}"),
    ))
}

/// CR 108.2, 111.6–8, 704.5d–e: a token or copy can reach a graveyard
/// before state-based actions. Only a card matches, in every alternative.
fn moved_card(what: &ast::ObjectRef, unread: Option<&str>) -> Result<kir::Pred, Failure> {
    if let Some(field) = unread {
        return moves_reject(field);
    }
    let Some(filter) = one(what).and_then(card_filter) else {
        return moves_reject("what");
    };
    // Preserve the card class consumed by card_filter across the whole predicate.
    let mut object = lower_event_filter(&filter)?;
    object.0.push(Atom::NotToken);
    Ok(object)
}

/// CR 701.9a, 702.29a: "[player] discards [a filtered card]" (`cycled`
/// false) or "[player] cycles [a card]", one event per card; `unread` is the
/// first printed field besides the player and card. The card is matched
/// where it was put (CR 603.10); "another" excludes this permanent, which a
/// battlefield ability's discarded card never is. "This card" functions from
/// the zone the card was put into (CR 702.29c); any other source card
/// rejects by name, as do a cause, a grouping and the remaining qualifiers.
/// CR 108.1: the printed "card" class names the moved object itself, here
/// and in each alternative.
fn card_filter(filter: &ast::ObjectFilter) -> Option<ast::ObjectFilter> {
    let mut filter = filter.clone();
    if filter.cls.take() != Some(ast::ObjectFilterCls::Card) {
        return None;
    }
    for child in filter.any_of.iter_mut().flatten() {
        if child.cls.is_some() {
            *child = card_filter(child).filter(|child| !present_fields(child).is_empty())?;
        }
    }
    Some(filter)
}

fn discard_event(
    cycled: bool,
    who: &ast::PlayerRef,
    what: Option<&ast::ObjectRef>,
    unread: Option<&str>,
) -> Result<Option<EventPattern>, Failure> {
    let reject = |detail: &str| {
        Err(unsupported(
            "compose.block",
            format!("trigger:discard:{detail}"),
        ))
    };
    if let Some(field) = unread {
        return reject(field);
    }
    let Some(player) = player_match(who) else {
        return reject("player");
    };
    let card = match what {
        None if !cycled => Pred::default(),
        // CR 702.29c: "when you discard (or cycle) this card" functions from
        // the graveyard the card was put into.
        Some(ast::ObjectRef::This(this)) if this.noun == "card" && player.is_you() => {
            Pred::source()
        }
        Some(ast::ObjectRef::SelfObject(_)) if player.is_you() => Pred::source(),
        Some(ast::ObjectRef::This(_) | ast::ObjectRef::SelfObject(_)) => {
            return reject("source-card");
        }
        Some(what) if let Some(filter) = one(what) => {
            let Some(filter) = card_filter(filter) else {
                return reject("filter");
            };
            // CR 113.10: an exclusion in a grant needs the holder's scope.
            if filter.other.is_some() && crate::references::in_quoted() {
                return reject("quoted_other");
            }
            lower_event_filter(&filter)?
        }
        _ => return reject("what"),
    };
    Ok(Some(EventPattern::Discards {
        player,
        card,
        cycled,
        cause: None,
    }))
}

/// CR 603.6c, 109.2: "[a permanent] is put into exile [from the
/// battlefield]" or "is returned to [a] hand": the destination of a
/// leaves-the-battlefield event. Without "from", the subject must be a permanent: no "card" class
/// and no zone in its filter.
pub(in super::super) fn leave_destination(
    put: &ast::TriggerPutIntoZone,
) -> Option<kir::HistoryZone> {
    use ast::ObjectFilterZoneChangeHistoryFrom as From;
    let permanent = match put.what.as_ref() {
        ast::ObjectRef::Filter(f) => {
            matches!(f.filter.cls, None | Some(ast::ObjectFilterCls::Permanent))
                && f.filter.zone.is_none()
        }
        _ => true,
    };
    let from_battlefield = match put.from.as_deref() {
        Some(From::ZoneRef(zone)) => {
            zone.zone == ast::Zone::Battlefield && zone.owner.is_none() && zone.position.is_none()
        }
        Some(From::Anywhere) => false,
        None => permanent,
    };
    if !from_battlefield || put.from_any_of.is_some() {
        return None;
    }
    // CR 400.3: whoever's hand it is, its owner's.
    if put.to.zone == ast::Zone::Hand {
        return match put.to.owner.as_deref() {
            Some(GraveyardOwner::Your) => Some(kir::HistoryZone::OwnHand),
            Some(GraveyardOwner::AnOpponent) => None,
            _ => Some(kir::HistoryZone::Hand),
        };
    }
    crate::rules::cast_origin(&put.to).filter(|zone| *zone == kir::HistoryZone::Exile)
}
