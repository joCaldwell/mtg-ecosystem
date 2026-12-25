//! The four questions of every move (CR 400.3, 400.7): whose cards, which
//! cards, from where, and how they arrive. Every verb that moves cards asks
//! them here, so one text means one thing wherever it is printed.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
use ast::ObjectFilterZoneChangeHistoryFromZoneRefPosition as Position;

/// CR 401.1, 404.1, 608.2c: the player or players a printed zone owner
/// names. `resolved` is the account's answer to "that player's" or "their".
pub(super) fn whose(
    cx: &mut StepCx<'_>,
    owner: Option<&Owner>,
    resolved: Option<crate::references::Resolved>,
) -> Result<Option<PlayerExpr>, Failure> {
    Ok(Some(match owner {
        Some(Owner::Your) => PlayerExpr::you(cx.context),
        Some(Owner::EachPlayer | Owner::AllPlayers) => PlayerExpr::EachPlayer,
        Some(Owner::EachOpponent | Owner::AllOpponents) => PlayerExpr::opponents(cx.context),
        Some(Owner::PlayerRef(player)) => cx.doer(player)?,
        Some(Owner::ThatPlayer | Owner::Their) if let Some(player) = resolved => {
            referent::answer(cx, &player)?
        }
        _ => return Ok(None),
    }))
}

/// CR 404.1, 406.2, 608.2f: every card of the graveyards `of` owns.
pub(super) fn whole_graveyard(of: PlayerExpr) -> SetExpr {
    let (zone, filter) = match of {
        PlayerExpr::EachPlayer => (kir::ZoneExpr::Graveyards, Pred::default()),
        of if of.is_opponents_of_you() => (
            kir::ZoneExpr::Graveyards,
            Pred(vec![Atom::OwnedBy { player: of }]),
        ),
        of => (kir::ZoneExpr::Graveyard { of }, Pred::default()),
    };
    SetExpr::Matching { zone, filter }
}

/// CR 402.1, 608.2c: every card of the hand of `who`, whose cards "the cards
/// in their hand" names; nobody is you. `None` for anything else.
pub(super) fn own_hand(
    cx: &mut StepCx<'_>,
    who: Option<&ast::PlayerRef>,
    what: &ast::ObjectRef,
) -> Result<Option<SetExpr>, Failure> {
    let ast::ObjectRef::ZoneCards(cards) = what else {
        return Ok(None);
    };
    if cards.zone != ast::ObjectRefZoneCardsZone::Hand {
        return Ok(None);
    }
    let of = match who {
        None => PlayerExpr::you(cx.context),
        Some(who) => cx.doer(who)?,
    };
    let same = match (who, &*cards.owner) {
        (None | Some(ast::PlayerRef::You(_)), owner) => matches!(owner, ast::PlayerRef::You(_)),
        (Some(who), owner) => {
            let named = crate::references::player(owner).zip(crate::references::player_path(who));
            named
                .is_some_and(|(owner, who)| owner.names_member(&who) || owner.names_selection(&who))
                || referent::player(cx, owner)?.as_ref() == Some(&of)
        }
    };
    Ok(same.then(|| SetExpr::Matching {
        zone: kir::ZoneExpr::Hand { of },
        filter: Pred::default(),
    }))
}

/// CR 608.2d: `chooser` picks objects of `domain` as `var`, and what `then`
/// says is done with them.
pub(super) fn choice(
    var: u32,
    chooser: kir::ChoiceBy,
    domain: kir::ChoiceDomain,
    then: impl FnOnce(SetExpr) -> kir::Node,
) -> kir::Node {
    let pool = Ref::BoundVar { id: var };
    kir::Node::Choose {
        var,
        chooser,
        domain,
        body: Box::new(then(SetExpr::Pool { pool })),
        keep: None,
    }
}

/// CR 608.2c-d, 115.10: `player` picks cards of a hand or graveyard, or
/// chance does, and they move together. `whose` is the player the printed
/// "their" proved to be. `None` when `what` names no such pick.
pub(super) fn picked(
    cx: &mut StepCx<'_>,
    player: PlayerExpr,
    what: &ast::ObjectRef,
    whose: Option<&PlayerExpr>,
    to: Destination,
) -> Result<Option<Instruction>, Failure> {
    let (domain, random) = match what {
        ast::ObjectRef::Filter(selection) => {
            let card = selection.filter.cls == Some(ast::ObjectFilterCls::Card);
            match selection.filter.zone.as_deref().map(|zone| zone.zone) {
                Some(ast::Zone::Hand | ast::Zone::Graveyard) if card => {}
                _ => return Ok(None),
            }
            let random = selection.random.is_some();
            (choose_object::group(cx, selection, whose)?, random)
        }
        ast::ObjectRef::CardExtractionGroup(group) => {
            use ast::ObjectRefCardExtractionGroupSource::Zone;
            let Some(Zone(source)) = group.source.as_deref() else {
                return Ok(None);
            };
            let of = PlayerExpr::you(cx.context);
            let zone = match from(&source.zone) {
                Some(ast::Zone::Hand) => kir::ZoneExpr::Hand { of },
                Some(ast::Zone::Graveyard) => kir::ZoneExpr::Graveyard { of },
                _ => return Err(operand("selection", "slots_zone")),
            };
            let slots = choose_object::slots(cx, group)?;
            let filter = slots.any();
            (slots.among(SetExpr::Matching { zone, filter }), false)
        }
        _ => return Ok(None),
    };
    let picked = cx.vars.bind();
    // CR 608.2d: "at random" is a selection nobody makes.
    let chooser = match random {
        true => kir::ChoiceBy::Random { player },
        false => kir::ChoiceBy::decision(player),
    };
    Ok(Some(Instruction::Kernel {
        node: choice(picked.id(), chooser, domain, |what| {
            kir::Node::Do(Verb::Move { what, to })
        }),
        source_block: cx.source_block,
    }))
}

/// CR 402.3, 608.2d, 701.9b: `player`, or chance, picks the `printed` cards of
/// that player's hand.
/// `None` for a selection no player makes alone.
pub(super) fn from_hand(
    cx: &mut StepCx<'_>,
    player: PlayerExpr,
    printed: &ast::ObjectRefFilter,
    random: bool,
) -> Result<Option<(kir::ChoiceBy, kir::ChoiceDomain)>, Failure> {
    let ast::ObjectRefFilter {
        filter,
        count,
        up_to,
        group_constraints: None,
        random: by_chance,
    } = printed
    else {
        return Ok(None);
    };
    if filter.cls != Some(ast::ObjectFilterCls::Card) || filter.other.is_some() {
        return Ok(None);
    }
    let mut plain = (**filter).clone();
    plain.zone = None;
    let plain = crate::references::copied(&**filter, plain);
    let random = random || by_chance.is_some();
    let filter = cx.cards(&plain)?;
    // CR 701.20a: chance picks cards of a description among revealed ones.
    let revealed = crate::references::shown_hand(&player).filter(|_| random);
    let set = match revealed {
        Some(var) => SetExpr::shown(var, filter),
        None => SetExpr::Matching {
            zone: kir::ZoneExpr::Hand { of: player.clone() },
            filter,
        },
    };
    let domain = choose_object::how_many(cx, set, count, up_to.is_some())?;
    let chooser = match random {
        true => kir::ChoiceBy::Random {
            player: PlayerExpr::you(cx.context),
        },
        false => kir::ChoiceBy::decision(player),
    };
    Ok(Some((chooser, domain)))
}

/// CR 101.4, 608.2c-d: the player or each of the players `who` names picks
/// from their own permanents, graveyard or hand; then everything picked moves
/// together, onto the battlefield under its owner (CR 110.2a). `None` when
/// `what` is no such pick.
pub(super) fn own_pick(
    cx: &mut StepCx<'_>,
    who: &ast::PlayerRef,
    what: &ast::ObjectRef,
    to: Destination,
) -> Result<Option<Instruction>, Failure> {
    let ast::ObjectRef::Filter(selection) = what else {
        return Ok(None);
    };
    let hand = match selection.filter.zone.as_deref() {
        None => false,
        Some(zone) => match zone.zone {
            ast::Zone::Hand => true,
            ast::Zone::Graveyard => false,
            _ => return Ok(None),
        },
    };
    let refused = || operand("own_pick", "selection");
    if selection.random.is_some() || selection.group_constraints.is_some() {
        return Err(refused());
    }
    let players = cx.doer(who)?;
    if !players.is_group() {
        if !referent::mover_matches(cx, who, &players, what)? {
            return Err(operand("own_pick", "mover"));
        }
        // CR 110.2a: under the control of the player who puts it there.
        let there = under(to.clone(), players.clone());
        if let Some(pick) = picked(cx, players.clone(), what, Some(&players), there)? {
            return Ok(Some(pick));
        }
        let what = SetExpr::Pool {
            pool: choose_permanents(cx, selection, players, false)?,
        };
        return Ok(Some(cx.act(Verb::Move { what, to })));
    }
    let path = crate::references::player_path(who).ok_or_else(refused)?;
    let vars = cx.vars;
    let member = vars.bind_named(&path);
    let subject = PlayerExpr::Is {
        who: Ref::BoundVar { id: member.id() },
    };
    let set = if hand {
        if selection.filter.cls != Some(ast::ObjectFilterCls::Card)
            || referent::zone_owner(cx, &selection.filter)?.as_ref() != Some(&subject)
        {
            return Err(refused());
        }
        SetExpr::Matching {
            zone: kir::ZoneExpr::Hand { of: subject },
            filter: cx.zoned(&selection.filter)?,
        }
    } else {
        crate::operands::as_member(member.id(), || {
            choose_object::member_pool(cx, &selection.filter, who, &players, &subject)
        })?
        .0
    };
    let count = (selection.count.as_ref(), selection.up_to == Some(true));
    let domain = choose_object::selected(cx, set, Some(count), None)?;
    let picks = vars.bind();
    let picked = SetExpr::Pool {
        pool: Ref::BoundVar { id: picks.id() },
    };
    let body = match to {
        Destination::Battlefield { .. } => move_zone::owner_return(cx, picked, to),
        to => kir::Node::Do(Verb::Move { what: picked, to }),
    };
    Ok(Some(Instruction::Kernel {
        node: kir::Node::Choose {
            var: picks.id(),
            chooser: kir::ChoiceBy::each(member.id(), players),
            domain,
            body: Box::new(body),
            keep: None,
        },
        source_block: cx.source_block,
    }))
}

/// Which objects a move acts on, once no zone or earlier look supplied
/// them: the card the event's object became (CR 400.7e), the source (CR
/// 700.7: a source that left through its trigger is the event object), its
/// host, what a pronoun names, or a target or choice.
pub(super) fn which(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    requirement: TargetRequirement,
) -> Result<SetExpr, Failure> {
    if crate::references::names_source(what) {
        // CR 608.2n: the resolving spell itself.
        if cx.context == Context::Spell {
            return Ok(SetExpr::source());
        }
        return Ok(match referent::successor(cx, what)? {
            Some(object) => SetExpr::One { object },
            None => SetExpr::source(),
        });
    }
    if let Some(object) = attached_host(cx, what, TargetRequirement::Permanent)? {
        return Ok(SetExpr::One { object });
    }
    if let Some(what) = named::live(cx, what)? {
        return Ok(what);
    }
    if is_set(what) {
        return referent::board_set(cx, what);
    }
    zoned_target(cx, what, requirement)
}

/// CR 400.3, 401.4, 401.7: the hand, graveyard or library place `to` prints,
/// when its owner word `names` the cards' owner. `None` for any other zone,
/// and for an order no place takes.
pub(super) fn place(
    to: &ast::ZoneRef,
    order: Option<ast::EffectMoveZoneOrder>,
    names: impl Fn(&Owner) -> bool,
) -> Option<Destination> {
    use ast::EffectMoveZoneOrder as Order;
    let ast::ZoneRef {
        zone,
        position,
        depth,
        owner: Some(owner),
    } = to
    else {
        return None;
    };
    if !names(owner) {
        return None;
    }
    Some(match (zone, position, depth, order) {
        (ast::Zone::Hand, None, None, None) => Destination::OwnerHand,
        (ast::Zone::Graveyard, None, None, None) => Destination::OwnerGraveyard,
        (ast::Zone::Library, Some(Position::Top), None, None | Some(Order::Any)) => {
            Destination::library(kir::LibraryPlace::Top)
        }
        (ast::Zone::Library, Some(Position::Top), Some(depth), None) => {
            Destination::library(kir::LibraryPlace::Nth {
                depth: u32::try_from(*depth).ok().filter(|depth| *depth > 1)?,
            })
        }
        (ast::Zone::Library, Some(Position::Bottom), None, None | Some(Order::Any)) => {
            Destination::library(kir::LibraryPlace::Bottom)
        }
        (ast::Zone::Library, Some(Position::Bottom), None, Some(Order::Random)) => {
            Destination::bottom_at_random()
        }
        _ => return None,
    })
}

/// CR 701.24c-d: `what` shuffled into the libraries of the players it names,
/// who shuffle even when it names no card.
pub(super) fn shuffled(cx: &StepCx<'_>, what: &SetExpr) -> Option<Destination> {
    let owner = |object: Ref| match object {
        // CR 400.3: a card of a named player's graveyard is that player's,
        // chosen or not.
        Ref::Target { slot, .. }
            if let Some(player) = cx.program.targets.get(slot as usize)?.owned_by() =>
        {
            Some(player)
        }
        object => Some(PlayerExpr::OwnerOf { object }),
    };
    let mut players: Vec<PlayerExpr> = vec![];
    for part in what.parts() {
        let found = match part {
            SetExpr::One { object } => vec![owner(*object)?],
            SetExpr::Targets { slots } => (slots.iter())
                .map(|slot| owner(Ref::target(*slot)))
                .collect::<Option<_>>()?,
            SetExpr::Matching {
                zone: kir::ZoneExpr::Graveyard { of } | kir::ZoneExpr::Hand { of },
                ..
            } => vec![of.clone()],
            SetExpr::Matching {
                zone: kir::ZoneExpr::Graveyards | kir::ZoneExpr::Battlefield,
                ..
            } => vec![PlayerExpr::EachPlayer],
            _ => return None,
        };
        for player in found {
            if !players.contains(&player) {
                players.push(player);
            }
        }
    }
    let whose = match players.as_slice() {
        [player] => player.clone(),
        players if players.contains(&PlayerExpr::EachPlayer) => PlayerExpr::EachPlayer,
        _ => PlayerExpr::Union { members: players },
    };
    Some(Destination::shuffled_into(whose))
}

/// CR 110.2a: how cards enter the battlefield under `controller`.
pub(super) fn entry(controller: PlayerExpr, enters_tapped: bool) -> Destination {
    let mut to = Destination::battlefield(controller);
    if let Destination::Battlefield { tapped, .. } = &mut to {
        *tapped = enters_tapped;
    }
    to
}

/// [`entry`] under another player's control.
pub(super) fn under(mut to: Destination, player: PlayerExpr) -> Destination {
    if let Destination::Battlefield { controller, .. } = &mut to {
        *controller = player;
    }
    to
}

/// CR 122.6, 303.4i, 508.4, 712.11: the printed entry modifiers, over
/// [`entry`]: its counters, face and host, and what it enters attacking (its
/// controller's free choice unless the effect names a defender).
pub(super) fn arrival(
    cx: &mut StepCx<'_>,
    controller: PlayerExpr,
    tapped: bool,
    modifiers: Option<&ast::BattlefieldEntryModifiers>,
) -> Result<Destination, Failure> {
    let Some(modifiers) = modifiers else {
        return Ok(entry(controller, tapped));
    };
    let ast::BattlefieldEntryModifiers {
        counters,
        attacking,
        blocking: None,
        attached_to,
        face: face @ (None | Some(ast::BattlefieldEntryModifiersFace::Transformed)),
        face_down,
    } = modifiers
    else {
        return Err(step("move-zone", "entry_modifier"));
    };
    let attacking = match attacking.as_deref() {
        None => None,
        Some(ast::BattlefieldEntryModifiersAttacking::Choice(_)) => {
            Some(kir::AttackEntry::Chosen { player: None })
        }
        Some(ast::BattlefieldEntryModifiersAttacking::Defender(named)) => {
            let unsupported = || step("move-zone", "entry_attacking_defender");
            let ast::AmountCounterCountOn::PlayerRef(who) = named.defender.as_ref() else {
                return Err(unsupported());
            };
            Some(
                combat::entry_defender(cx, who, named.or_planeswalker_they_control.is_some())
                    .ok_or_else(unsupported)?,
            )
        }
    };
    Ok(Destination::Battlefield {
        controller,
        tapped,
        counters: move_zone::fixed_entry_counters(counters.as_deref().unwrap_or_default())?,
        attacking,
        face: match (face, face_down.as_deref()) {
            (Some(_), None) => kir::EntryFace::Transformed,
            (None, None) => kir::EntryFace::Front,
            (None, Some(down)) => {
                kir::EntryFace::FaceDown(move_zone::face_down(down.characteristics.as_deref())?)
            }
            (Some(_), Some(_)) => return Err(step("move-zone", "entry_modifier")),
        },
        attached: match attached_to.as_deref() {
            Some(ast::DamageHistoryPredicateSourceTo::ObjectRef(host)) => {
                Some(attach::entry_host(cx, host)?)
            }
            Some(_) => return Err(step("move-zone", "entry_player_host")),
            None => None,
        },
        changes: vec![],
    })
}

/// CR 113.6m, 400.7: whether a printed zone is your graveyard, or your hand:
/// the zones an ability of a card there moves it from.
pub(super) fn from(zone: &ast::ZoneRef) -> Option<ast::Zone> {
    if crate::compose::costs::your_graveyard(zone) {
        Some(ast::Zone::Graveyard)
    } else if crate::compose::costs::your_hand(zone) {
        Some(ast::Zone::Hand)
    } else {
        None
    }
}
