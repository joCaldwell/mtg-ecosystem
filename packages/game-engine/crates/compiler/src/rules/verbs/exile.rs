//! "Exile" (CR 406.2, 400.3, 400.7).
use super::*;

/// CR 610.3b–d: one target leaves until the same source incarnation leaves.
pub(super) fn lower_until(
    cx: &mut StepCx<'_>,
    exile: &ast::EffectExileUntil,
) -> Result<Instruction, Failure> {
    let ast::EffectExileUntil {
        optional: None,
        decided_by: None,
        starting_with: None,
        for_each: None,
        for_each_beyond: None,
        for_each_vote: None,
        duration: None,
        what,
        from: None,
        who: None,
        until,
        r#return: _, // The archived return type fixes previous zone and owner.
    } = exile
    else {
        return Err(step("exile-until", "qualifiers"));
    };
    let ast::EffectExileUntilUntil::LeavesBattlefield(leave) = until.as_ref() else {
        return Err(step("exile-until", "linked_return_on_designation"));
    };
    if !cx.event_is_source || !crate::references::names_source(&leave.what) {
        return Err(step("exile-until", "departing_source_incarnation"));
    }
    let [target @ ast::ObjectRef::Target(_)] = what.as_slice() else {
        return Err(step("exile-until", "single_battlefield_target"));
    };
    let slot = printed_target(cx, target, TargetRequirement::Permanent)?;
    Ok(Instruction::move_target(
        slot,
        Destination::ExileUntilSourceLeaves,
        cx.source_block,
    ))
}

/// Every member of an "all"/"each" set, one announced permanent or
/// graveyard card, or every card in the graveyard of an announced player
/// (CR 404.1, 406.2). "You may" offers the controller the choice as the
/// step resolves (CR 608.2d).
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(super) fn lower(cx: &mut StepCx<'_>, exile: &ast::EffectExile) -> Result<Instruction, Failure> {
    let ast::EffectExile {
        optional,
        decided_by,
        starting_with,
        for_each,
        for_each_beyond,
        for_each_vote,
        duration,
        what,
        from,
        who,
        face_down,
        counters,
        pile,
    } = exile;
    if starting_with.is_some()
        || for_each.is_some()
        || for_each_beyond.is_some()
        || for_each_vote.is_some()
        || duration.is_some()
    {
        return Err(step("exile", "qualified"));
    }
    if pile.is_some() {
        return Err(step("exile", "exiled_state"));
    }
    if face_down.is_some() {
        let plain = decided_by.is_none()
            && who.is_none()
            && from.is_none()
            && counters.is_none()
            && optional.is_none();
        return match inspected_library(what).filter(|_| plain) {
            Some(what) => Ok(cx.act(Verb::Move {
                what,
                to: face_down_exile(),
            })),
            None => Err(step("exile", "exiled_state")),
        };
    }
    if decided_by.is_some() || (who.is_some() && (optional.is_some() || counters.is_some())) {
        return Err(step("exile", "mover"));
    }
    if from.is_some() {
        return Err(step("exile", "from"));
    }
    if let Some(counters) = counters {
        return with_counters(cx, what, optional.is_some(), counters);
    }
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    let mover = if let Some(who) = who {
        let player = pilot_player(cx, who)?;
        // CR 101.4, 406.2: all the players' cards are exiled in one event.
        // Only graveyards: `exiled_by_each` relies on each player owning what
        // they exile.
        if !referent::each_graveyard(who, what)
            && (!(player.is_target() || player.is_event_player())
                || !referent::mover_matches(cx, who, &player, what)?)
        {
            return Err(step("exile", "mover"));
        }
        Some(player)
    } else {
        None
    };
    // CR 608.2d, 607.2a: choose from the acting player's own zone.
    // The controller's own hand selection still needs its source link.
    let chosen = match &mover {
        Some(_) => crate::operands::chosen_cards(what, &Owner::Their)?
            .filter(|c| c.from == kir::SelectionZone::Graveyard && !c.random && !c.up_to),
        None => crate::operands::chosen_cards(what, &Owner::Your)
            .ok()
            .flatten()
            .filter(|c| c.from == kir::SelectionZone::Hand),
    };
    if let Some(chosen) = chosen {
        return Ok(cx.act(Verb::Search {
            player: mover.unwrap_or_else(|| PlayerExpr::you(cx.context)),
            search: kir::SearchSpec {
                group: None,
                filter: chosen.filter,
                maximum: Amount::fixed(i64::from(chosen.count)),
                to: Destination::exile(),
                reveal: false,
                from: chosen.from,
                optional: chosen.up_to || optional.is_some(),
            },
        }));
    }
    let movement = exile_object(cx, what, mover)?;
    Ok(match optional {
        None => movement,
        Some(_) => optional_step(cx, movement)?,
    })
}

/// CR 406.3: where cards you looked at go when they are exiled face down.
pub(super) fn face_down_exile() -> Destination {
    Destination::Exile {
        counters: vec![],
        face_down: true,
    }
}

/// CR 608.2c, 701.20e: every card an earlier look at the top of a library
/// showed, when `what` names them.
fn inspected_library(what: &ast::ObjectRef) -> Option<SetExpr> {
    let (var, _) = crate::references::inspection(what)?;
    crate::references::is_prefix(var).then(|| SetExpr::Revealed {
        var,
        filter: Pred::default(),
        except: None,
    })
}

/// CR 608.2n, 400.7e, 122.6: the resolving spell or the card the
/// dying permanent became enters exile with the counters.
fn with_counters(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    optional: bool,
    counters: &[ast::EffectExileCountersItem],
) -> Result<Instruction, Failure> {
    if optional || counters.is_empty() {
        return Err(step("exile", "exiled_state"));
    }
    let counters = counters
        .iter()
        .map(|item| {
            let count = crate::operands::fixed_count(&item.count)
                .filter(|count| *count > 0)
                .ok_or_else(|| step("exile", "counter_count"))?;
            Ok(kir::EntryCounter {
                counter: crate::operands::object_counter_kind(&item.counter.r#type)?,
                amount: Amount::fixed(i64::from(count)),
            })
        })
        .collect::<Result<_, Failure>>()?;
    let to = Destination::Exile {
        counters,
        face_down: false,
    };
    let what = if cx.context == Context::Spell
        && (matches!(what, ast::ObjectRef::SelfObject(_))
            || matches!(what, ast::ObjectRef::This(this) if this.noun == "spell"))
    {
        SetExpr::source()
    } else if cx.event_is_source
        && let Some(object) = referent::successor(cx, what, &to)?
    {
        SetExpr::One { object }
    } else {
        return Err(step("exile", "exiled_state"));
    };
    Ok(cx.act(Verb::Move { what, to }))
}

/// CR 402.1: "all cards from [your or a target player's] hand".
fn whole_hand(cx: &mut StepCx<'_>, what: &ast::ObjectRef) -> Result<Option<SetExpr>, Failure> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    let ast::ObjectRef::All(set) = what else {
        return Ok(None);
    };
    let Some(zone) = (set.filter.zone.as_deref()).filter(|zone| zone.zone == ast::Zone::Hand)
    else {
        return Ok(None);
    };
    let of = match zone.owner.as_deref() {
        Some(Owner::Your) => PlayerExpr::you(cx.context),
        Some(Owner::PlayerRef(player))
            if matches!(
                &**player,
                ast::PlayerRef::TargetPlayer(_) | ast::PlayerRef::TargetOpponent(_)
            ) =>
        {
            pilot_player(cx, player)?
        }
        _ => return Err(operand("set", "hand_owner")),
    };
    if crate::operands::present_fields(&set.filter) != ["cls", "zone"] {
        return Err(operand("set", "hand_filter"));
    }
    Ok(Some(SetExpr::Matching {
        zone: kir::ZoneExpr::Hand { of },
        filter: Pred::default(),
    }))
}

fn exile_object(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    mover: Option<PlayerExpr>,
) -> Result<Instruction, Failure> {
    // CR 608.2n: "Exile [this spell]" moves the resolving spell itself; the
    // checker admits it only as the spell's final instruction.
    if cx.context == Context::Spell
        && matches!(what, ast::ObjectRef::This(this) if this.noun == "spell")
    {
        return Ok(cx.act(Verb::Move {
            what: SetExpr::source(),
            to: Destination::exile(),
        }));
    }
    if let Some((owner, count)) = library_prefix(what)? {
        let player = match mover {
            Some(player) => player,
            None => library_owner(cx, what, owner)?,
        };
        let amount = pilot_amount(cx, count)?;
        return Ok(cx.act(Verb::ExileLibraryTop {
            player,
            amount,
            until: None,
            linked: false,
        }));
    }
    if let Some(player) = mover {
        let what = match what {
            ast::ObjectRef::All(set) => graveyard_filter(cx, &set.filter, Some(player))?
                .ok_or_else(|| step("exile", "mover_zone"))?,
            ast::ObjectRef::Filter(choice)
                if choice.filter.zone.is_none() && choice.up_to.is_none() =>
            {
                SetExpr::Pool {
                    pool: choose_permanents(cx, choice, player, false)?,
                }
            }
            _ => return Err(step("exile", "mover_selection")),
        };
        return Ok(cx.act(Verb::Move {
            what,
            to: Destination::exile(),
        }));
    }
    if let ast::ObjectRef::ZoneCards(zone) = what {
        let ast::ObjectRefZoneCards { zone, owner } = &**zone;
        if *zone != ast::ObjectRefZoneCardsZone::Graveyard {
            return Err(operand("exile_zone", zone.as_str()));
        }
        let zone = match &**owner {
            ast::PlayerRef::EachPlayer(_) => kir::ZoneExpr::Graveyards,
            ast::PlayerRef::TargetPlayer(target) => {
                let ast::PlayerRefTargetPlayer {
                    count: None,
                    up_to: None,
                    random: None,
                    selection_id: Some(id),
                } = &**target
                else {
                    return Err(operand("player", "target_player:qualified"));
                };
                kir::ZoneExpr::Graveyard {
                    of: PlayerExpr::target(bind_target(
                        cx.program,
                        cx.slots,
                        id,
                        vec![kir::TargetKind::player(PlayerExpr::EachPlayer)],
                    )?),
                }
            }
            // CR 406.2, 608.2f: any other named player's graveyard; "each
            // opponent's" is every graveyard card those players own.
            other => match pilot_player(cx, other)? {
                of if of.is_opponents_of_you() => {
                    return Ok(cx.act(Verb::Move {
                        what: SetExpr::Matching {
                            zone: kir::ZoneExpr::Graveyards,
                            filter: Pred(vec![kir::Atom::OwnedBy { player: of }]),
                        },
                        to: Destination::exile(),
                    }));
                }
                of => kir::ZoneExpr::Graveyard { of },
            },
        };
        return Ok(cx.act(Verb::Move {
            what: SetExpr::Matching {
                zone,
                filter: Pred::default(),
            },
            to: Destination::exile(),
        }));
    }
    if is_set(what) {
        let what = match (whole_hand(cx, what)?, graveyard_set(cx, what)?) {
            (Some(set), _) | (None, Some(set)) => set,
            (None, None) => referent::board_set(cx, what)?,
        };
        return Ok(cx.act(Verb::Move {
            what,
            to: Destination::exile(),
        }));
    }
    if let Some(object) = referent::successor(cx, what, &Destination::exile())? {
        return Ok(cx.act(Verb::Move {
            what: SetExpr::One { object },
            to: Destination::exile(),
        }));
    }
    // CR 113.7a, 400.7: an ability's source exiles itself while it is still
    // that permanent.
    if cx.context != Context::Spell && crate::references::names_source(what) {
        return Ok(cx.act(Verb::Move {
            what: SetExpr::source(),
            to: Destination::exile(),
        }));
    }
    if let Some(object) = attached_host(cx, what, TargetRequirement::Permanent)? {
        return Ok(cx.act(Verb::Move {
            what: SetExpr::One { object },
            to: Destination::exile(),
        }));
    }
    if let Some(what) = referent::pronoun(cx, what)? {
        return Ok(cx.act(Verb::Move {
            what,
            to: Destination::exile(),
        }));
    }
    let what = zoned_target(cx, what, TargetRequirement::Permanent)?;
    Ok(cx.act(Verb::Move {
        what,
        to: Destination::exile(),
    }))
}

/// CR 603.5, 608.2d: a printed "you may" around one announced movement:
/// the target is announced with the ability and the controller chooses
/// at resolution.
pub(super) fn optional_step(
    cx: &StepCx<'_>,
    movement: Instruction,
) -> Result<Instruction, Failure> {
    let Instruction::Kernel { node, source_block } = movement;
    if kir::target_slots(&node).len() != 1 || node.verb().is_none() {
        return Err(step("exile", "optional"));
    }
    Ok(Instruction::Kernel {
        node: kir::Node::Optional {
            chooser: PlayerExpr::you(cx.context),
            up_to: false,
            node: Box::new(node),
        },
        source_block,
    })
}

/// CR 401.2, 406.3: "the top N cards of [a player's] library", printed as a
/// library prefix or as top-positioned library cards.
fn library_prefix(
    what: &ast::ObjectRef,
) -> Result<
    Option<(
        Option<&ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner>,
        &ast::Amount,
    )>,
    Failure,
> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefPosition::Top;
    let (zone, position, count) = match what {
        ast::ObjectRef::LibraryCards(prefix) => {
            let ast::ObjectRefLibraryCards {
                position,
                count,
                of,
            } = &**prefix;
            (&**of, Some(*position), &**count)
        }
        ast::ObjectRef::Filter(set) => {
            let ast::ObjectRefFilter {
                filter,
                count,
                up_to: None,
                group_constraints: None,
                random: None,
            } = &**set
            else {
                return Ok(None);
            };
            let Some(zone) = filter
                .zone
                .as_deref()
                .filter(|zone| zone.zone == ast::Zone::Library)
            else {
                return Ok(None);
            };
            if filter.cls != Some(ast::ObjectFilterCls::Card)
                || crate::operands::present_fields(filter) != ["cls", "zone"]
            {
                return Err(operand("exile_library", "qualified"));
            }
            (zone, zone.position, &**count)
        }
        _ => return Ok(None),
    };
    match zone {
        ast::ZoneRef {
            zone: ast::Zone::Library,
            owner,
            depth: None,
            position: zone_position,
        } if position == Some(Top) && zone_position.is_none_or(|p| p == Top) => {
            Ok(Some((owner.as_deref(), count)))
        }
        _ => Err(operand("exile_library", "position")),
    }
}

/// CR 401.1, 608.2c: whose library a printed owner names. "That player's"
/// and "their" are the player the block account resolved for `what`.
fn library_owner(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    owner: Option<&ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner>,
) -> Result<PlayerExpr, Failure> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    match owner {
        Some(Owner::Your) => Ok(PlayerExpr::you(cx.context)),
        Some(Owner::EachPlayer | Owner::AllPlayers) => Ok(PlayerExpr::EachPlayer),
        Some(Owner::EachOpponent | Owner::AllOpponents) => Ok(PlayerExpr::opponents(cx.context)),
        Some(Owner::PlayerRef(player)) => pilot_player(cx, player),
        Some(Owner::ThatPlayer | Owner::Their)
            if let Some(player) = crate::references::library_owner(what) =>
        {
            referent::answer(cx, &player)
        }
        other => Err(operand(
            "exile_library_owner",
            other.map_or_else(|| "none".into(), variant),
        )),
    }
}

/// CR 406.2: "the exiled cards that weren't cast this way" and "all cards
/// exiled this way that weren't cast this way" are the successors of this
/// exile still there after the cast, including a declined hit.
pub(super) fn uncast_cards(what: &ast::ObjectRef) -> bool {
    use ast::ObjectRelationEventResultEvent::Exile;
    use ast::ObjectRelationEventResultScope::ThisWay;
    let related = match what {
        ast::ObjectRef::Related(related) => related,
        ast::ObjectRef::All(all) => {
            return matches!(all.filter.relation.as_deref(),
                Some(ast::ObjectRelation::EventResult(event))
                    if event.event == Exile && event.scope == ThisWay
                        && event.who.is_none() && event.period.is_none())
                && all.filter.cls == Some(ast::ObjectFilterCls::Card)
                && crate::operands::present_fields(&all.filter)
                    .iter()
                    .all(|field| matches!(*field, "cls" | "not_cast_this_way" | "relation"))
                && all.filter.not_cast_this_way.is_some();
        }
        _ => return false,
    };
    crate::resolution::event_result(related) == Some(ast::ObjectRelationEventResultEvent::Exile)
        && matches!(related.relation.as_ref(), ast::ObjectRelation::EventResult(event)
            if event.scope == ast::ObjectRelationEventResultScope::Contextual)
        && related.number == ast::ObjectRefCopyResultNumber::Plural
        && related.filter.cls == Some(ast::ObjectFilterCls::Card)
        && crate::operands::present_fields(&related.filter) == ["cls", "not_cast_this_way"]
}

/// CR 608.2g: the next sentence offers just the card found or exiled.
pub(super) fn casts_hit(sentence: &ast::Sentence) -> bool {
    let [ast::Effect::PlayCard(play)] = sentence.steps.as_slice() else {
        return false;
    };
    let Ok((play, kir::PlayCost::Free)) = play_card::offered(play) else {
        return false;
    };
    reveal::plain(sentence)
        && play.action == ast::CardPlayInstructionAction::Cast
        && play.from.is_none()
        && play.from_among.is_none()
        && card_result::movement_mention(&play.what, &kir::ZoneExpr::Exile) == Some(false)
}

/// CR 401.1, 406.2, 608.2c: one library, one free cast and a random
/// bottom of the same exile's remaining cards, in that order.
pub(super) fn printed_until(
    cx: &mut StepCx<'_>,
    source: &ast::Effect,
    next: &[&ast::Sentence],
) -> Result<Instruction, Failure> {
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
    use ast::ObjectFilterZoneChangeHistoryFromZoneRefPosition::Bottom;
    let reject = |why| step("scan-library", why);
    let ast::Effect::ScanLibrary(scan) = source else {
        return Err(reject("operation"));
    };
    reads_only(source, &["who", "operation", "library", "until"])?;
    let [cast, bottom] = next else {
        return Err(reject("followup"));
    };
    if !casts_hit(cast) {
        return Err(reject("cast"));
    }
    let [move_step] = bottom.steps.as_slice() else {
        return Err(reject("followup"));
    };
    let Some(PlainMove {
        what,
        to,
        order: Some(ast::EffectMoveZoneOrder::Random),
        tapped: None,
        controller: None,
        who,
    }) = plain_move(move_step)
    else {
        return Err(reject("followup"));
    };
    if !reveal::plain(bottom)
        || !uncast_cards(what)
        || !crate::references::objects_step(what)
            .is_some_and(|path| crate::references::step_path(source).as_ref() == Some(&path))
    {
        return Err(reject("followup"));
    }
    if !matches!(
        *scan.who,
        ast::PlayerRef::You(_) | ast::PlayerRef::TargetOpponent(_) | ast::PlayerRef::ThatPlayer(_)
    ) {
        return Err(reject("player"));
    }
    let player = pilot_player(cx, &scan.who)?;
    if matches!(*scan.who, ast::PlayerRef::ThatPlayer(_))
        && player != PlayerExpr::event(kir::EventPlayerRole::DamagedPlayer)
    {
        return Err(reject("player"));
    }
    let putter = match who {
        None => true,
        Some(who @ (ast::PlayerRef::ThatPlayer(_) | ast::PlayerRef::You(_))) => {
            pilot_player(cx, who)? == player
        }
        _ => false,
    };
    // CR 608.2c: check both possessives against the accounted player,
    // including "that library" on a move whose subject is implicit.
    let mut same = |zone: &ast::ZoneRef, position| {
        let Some(word) = zone.owner.as_deref() else {
            return false;
        };
        library::zone_is(zone, ast::Zone::Library, Some(word), position)
            && match word {
                Owner::Your => player.is_you(),
                Owner::Their | Owner::ThatPlayer => {
                    crate::references::possessive(zone.owner.as_deref())
                        .is_some_and(|r| referent::answer(cx, &r).is_ok_and(|p| p == player))
                }
                _ => false,
            }
    };
    if !putter || !same(&scan.library, None) || !same(to, Some(Bottom)) {
        return Err(reject("library"));
    }
    if !matches!(scan.until.count.as_ref(), ast::Amount::Fixed(n) if n.value == 1) {
        return Err(reject("count"));
    }
    let found = lower_card_filter(&scan.until.matching)?;
    if found.is_empty() || !found.characteristics_only() {
        return Err(reject("filter"));
    }
    Ok(Instruction::Kernel {
        node: exile_until_cast(cx.free_name(), player, found, false),
        source_block: cx.source_block,
    })
}

/// CR 608.2g, 118.9: offer only live successors of the exile named `id`.
/// A reveal exiles just the hit. An exile scan also needs its stop filter.
pub(super) fn cast_exiled(id: u32, filter: kir::Pred) -> kir::Node {
    kir::Node::Do(Verb::Play {
        what: SetExpr::Past {
            of: kir::Past::Kept { id },
            reached: Some(kir::ZoneExpr::Exile),
            filter: filter.clone(),
        },
        action: kir::PlayAction::Cast,
        spell: filter,
        cost: kir::PlayCost::Free,
        any_number: false,
        graveyard_exile: false,
    })
}

/// CR 701.57a, 702.85a: exile cards from the top of `player`'s library one
/// at a time until a `found` card is exiled; its controller may cast that
/// card without paying its mana cost (CR 608.2g, 118.9). Discover then puts
/// an uncast found card into its owner's hand; every card still exiled goes
/// beneath its owner's library in a random order (CR 401.4). Each later
/// step reads the cards of the exile, named `id`, still in exile, so a cast
/// card is gone.
/// https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
pub(crate) fn exile_until_cast(
    id: u32,
    player: PlayerExpr,
    found: kir::Pred,
    uncast_to_hand: bool,
) -> kir::Node {
    let exiled = |filter| SetExpr::Past {
        of: kir::Past::Kept { id },
        reached: Some(kir::ZoneExpr::Exile),
        filter,
    };
    let mut nodes = vec![
        kir::Node::Do(Verb::ExileLibraryTop {
            player,
            amount: kir::Amount::fixed(1),
            until: Some(found.clone()),
            linked: false,
        })
        .keep(id),
        cast_exiled(id, found.clone()),
    ];
    if uncast_to_hand {
        nodes.push(kir::Node::Do(Verb::Move {
            what: exiled(found),
            to: Destination::OwnerHand,
        }));
    }
    nodes.push(kir::Node::Do(Verb::Move {
        what: exiled(kir::Pred::default()),
        to: Destination::OwnerLibraryBottomRandom,
    }));
    kir::Node::Seq(nodes)
}

/// "Discover N" (CR 701.57a): the found card is a nonland card with mana
/// value N or less, N read as the step resolves (CR 608.2h).
pub(super) fn discover(
    cx: &mut StepCx<'_>,
    discover: &ast::EffectDiscover,
) -> Result<Instruction, Failure> {
    let ast::EffectDiscover {
        optional: None,
        decided_by: None,
        starting_with: None,
        for_each: None,
        for_each_beyond: None,
        for_each_vote: None,
        duration: None,
        who,
        amount,
    } = discover
    else {
        return Err(step("discover", "qualified"));
    };
    if !matches!(&**who, ast::PlayerRef::You(_)) {
        return Err(step("discover", "player"));
    }
    let value = pilot_amount(cx, amount)?;
    let found = kir::Pred(vec![
        kir::Atom::NotType {
            kind: CardKind::Land,
        },
        kir::Atom::ManaValue {
            cmp: kir::Cmp::AtMost,
            value,
        },
    ]);
    Ok(Instruction::Kernel {
        node: exile_until_cast(cx.free_name(), PlayerExpr::you(cx.context), found, true),
        source_block: cx.source_block,
    })
}
