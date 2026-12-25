//! Targeted battlefield entry and owner-zone moves (CR 400.3, 401.4, 614.1c).
use super::*;
use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;

/// Move the announced card or the source to the printed destination.
pub(super) fn lower(
    cx: &mut StepCx<'_>,
    movement: &ast::EffectMoveZone,
) -> Result<Instruction, Failure> {
    if let Some(Instruction::Kernel { node, source_block }) =
        super::selection::earlier_move(cx, movement)?
    {
        // CR 608.2d: a "may" the sentence control doesn't peel (a mode, a
        // for-each body) takes the same one fold a peeled one does.
        let node = match movement.optional {
            Some(_) => {
                crate::compose::control::optional(PlayerExpr::you(cx.context), Box::new(node))?
            }
            None => node,
        };
        return Ok(Instruction::Kernel { node, source_block });
    }
    // CR 608.2d, 402.3: a printed "may" the sentence control doesn't peel
    // (a mode, a for-each body) applies the shared rule to the move lowered
    // without it: your choice of hand or graveyard cards. Every other move
    // keeps its refusal.
    if movement.optional.is_none() || movement.from.is_some() {
        return lower_move(cx, movement);
    }
    if movement.decided_by.is_some() {
        return Err(step("move-zone", "optional"));
    }
    let Instruction::Kernel { node, source_block } = lower_move(cx, movement)?;
    let you = PlayerExpr::you(cx.context);
    if node.card_pick().is_none_or(|pick| *pick.player != you) {
        return Err(step("move-zone", "optional"));
    }
    Ok(Instruction::Kernel {
        node: crate::compose::control::optional(you, Box::new(node))?,
        source_block,
    })
}

fn lower_move(cx: &mut StepCx<'_>, movement: &ast::EffectMoveZone) -> Result<Instruction, Failure> {
    let ast::EffectMoveZone {
        optional,
        decided_by,
        starting_with,
        for_each,
        for_each_beyond,
        for_each_vote,
        duration,
        what,
        to,
        from,
        tapped,
        controller,
        order,
        who,
        entry,
    } = movement;
    if starting_with.is_some()
        || for_each.is_some()
        || for_each_beyond.is_some()
        || for_each_vote.is_some()
        || duration.is_some()
    {
        return Err(step("move-zone", "qualified"));
    }
    if let Some(from) = from {
        if decided_by.is_some()
            || order.is_some()
            || who.is_some()
            || *tapped == Some(false)
            || *controller == Some(ast::EffectMoveZoneController::Owner)
        {
            return Err(step("move-zone", "from"));
        }
        if let Some(moved) = commander(cx, what, from, to)? {
            if tapped.is_some() || controller.is_some() || entry.is_some() || optional.is_some() {
                return Err(step("move-zone", "from"));
            }
            return Ok(moved);
        }
        let to = own_card_destination(cx, to, *tapped == Some(true), entry.as_deref())?;
        return own_zone_card(cx, what, from, optional.is_some(), to, "move-zone");
    }
    if decided_by.is_some() {
        return Err(step("move-zone", "optional"));
    }
    if let Some((set, of)) = crate::operands::chosen_cards_of(what) {
        let to = match of {
            ref of if let Some(shown) = of.shown_cards() => {
                super::selection::destination(cx, movement, shown.var)?
            }
            _ if order.is_some()
                || who.is_some()
                || matches!(controller, Some(ast::EffectMoveZoneController::Owner)) =>
            {
                return Err(step("move-zone", "mover"));
            }
            _ => own_card_destination(cx, to, *tapped == Some(true), entry.as_deref())?,
        };
        return Ok(cx.act(Verb::Move { what: set, to }));
    }
    if let Some(entry) = entry.as_deref().filter(|e| e.face_down.is_some()) {
        let ast::BattlefieldEntryModifiers {
            face_down: Some(face),
            attacking: None,
            counters: None,
            blocking: None,
            attached_to: None,
            face: None,
        } = entry
        else {
            return Err(step("move-zone", "entry.faceDown.modifiers"));
        };
        if !library::zone_is(to, ast::Zone::Battlefield, None, None)
            || who.is_some()
            || order.is_some()
            || tapped.is_some()
        {
            return Err(step("move-zone", "entry.faceDown.destination"));
        }
        let ast::BattlefieldEntryModifiersFaceDown { characteristics } = face.as_ref();
        let Some(listing) = characteristics.as_deref() else {
            return Err(step("move-zone", "entry.faceDown.characteristics"));
        };
        let mut to = Destination::battlefield(PlayerExpr::you(cx.context));
        if let Destination::Battlefield { face, .. } = &mut to {
            *face = kir::EntryFace::FaceDown(lower_listing(listing)?);
        }
        return successor_move(cx, movement, to)?
            .ok_or_else(|| step("move-zone", "entry.faceDown.successor"));
    }
    let what = what.as_ref();
    let you = PlayerExpr::you(cx.context);
    if library::zone_is(to, ast::Zone::Command, None, None) {
        if tapped.is_some() || controller.is_some() || order.is_some() || entry.is_some() {
            return Err(step("move-zone", "entry_modifier"));
        }
        // CR 903.3d: a player moves the commanders they control.
        let mover = match who.as_deref() {
            Some(who) => pilot_player(cx, who)?,
            None => return Err(step("move-zone", "mover")),
        };
        let set = referent::board_set(cx, what)?;
        let theirs = kir::Atom::ControlledBy { player: mover };
        if !matches!(&set, SetExpr::Matching { filter, .. } if filter.0.contains(&theirs)) {
            return Err(step("move-zone", "mover"));
        }
        return Ok(cx.act(Verb::Move {
            what: set,
            to: Destination::Command,
        }));
    }
    // CR 110.2a and 614.1c: a permanent card from your graveyard enters
    // under your control, tapped when the move specifies it.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    if library::zone_is(to, ast::Zone::Battlefield, None, None) {
        if order.is_some() || *tapped == Some(false) {
            return Err(step("move-zone", "battlefield_entry_modifier"));
        }
        let to = moving::arrival(cx, you.clone(), *tapped == Some(true), entry.as_deref())?;
        if let Some(set) = owners_set(cx, who.as_deref(), what, controller.as_ref())? {
            return Ok(Instruction::Kernel {
                node: owner_return(cx, set, to),
                source_block: cx.source_block,
            });
        }
        if let Some(who) = who.as_deref()
            && !matches!(controller, Some(ast::EffectMoveZoneController::You))
            && let Some(pick) = moving::own_pick(cx, who, what, to.clone())?
        {
            return Ok(pick);
        }
        // CR 701.20a, 110.2a: "they put" gives control to the
        // inspected library's owner only if the account names that player.
        if let Some((set, owner)) = referent::inspection(what) {
            let controller = match (who.as_deref(), controller) {
                (None, None | Some(ast::EffectMoveZoneController::You)) => you,
                (Some(actor), None)
                    if (set.shown_cards())
                        .is_some_and(|shown| references::library_cards(shown.var))
                        && referent::player(cx, actor)?.as_ref() == Some(&owner) =>
                {
                    owner
                }
                _ => return Err(step("move-zone", "battlefield_entry_modifier")),
            };
            return Ok(cx.act(Verb::Move {
                what: set,
                to: moving::under(to, controller),
            }));
        }
        if who.is_some() {
            return Err(step("move-zone", "battlefield_entry_modifier"));
        }
        // CR 110.2a: the chosen cards enter under your control.
        if *controller != Some(ast::EffectMoveZoneController::Owner)
            && let Some(set) = crate::operands::chosen_objects(what)
        {
            return Ok(cx.act(Verb::Move { what: set, to }));
        }
        if let Some(set) = card_result::counted_group(cx, what) {
            if controller.is_some() || tapped.is_some() || entry.is_some() {
                return Err(step("move-zone", "counted_entry_modifier"));
            }
            return Ok(cx.act(Verb::Move { what: set, to }));
        }
        if crate::compose::linked_exile::read(what) {
            // CR 603.6c: once the source has left, its leaves trigger returns
            // the cards as their links are released.
            if matches!(controller, Some(ast::EffectMoveZoneController::Owner))
                && tapped.is_none()
                && entry.is_none()
                && cx
                    .event
                    .source_object(kir::EventObjectRole::LeftBattlefield)
                && !cx.event.source_object(kir::EventObjectRole::Died)
            {
                return Ok(cx.act(Verb::ReturnFromLinkedExile));
            }
        }
        if let Some(what) = named::live(cx, what)? {
            let acted = match &what {
                SetExpr::One { object } => Some(*object),
                what => (what.kept_id()).and_then(|id| named::acted_object(cx, id)),
            };
            let controller = match (controller, acted) {
                // CR 110.2a: the owner of the one object is known already.
                (Some(ast::EffectMoveZoneController::Owner), Some(object)) => {
                    PlayerExpr::OwnerOf { object }
                }
                (Some(ast::EffectMoveZoneController::Owner), None) => {
                    return Ok(Instruction::Kernel {
                        node: owner_return(cx, what, to),
                        source_block: cx.source_block,
                    });
                }
                (None | Some(ast::EffectMoveZoneController::You), _) => you,
            };
            return Ok(cx.act(Verb::Move {
                what,
                to: moving::under(to, controller),
            }));
        }
        if let Some(instruction) = successor_move(cx, movement, to.clone())? {
            return Ok(instruction);
        }
        if *controller == Some(ast::EffectMoveZoneController::Owner) {
            return Err(step("move-zone", "battlefield_entry_modifier"));
        }
        // CR 113.6k, 400.7: the card this event put into the graveyard.
        if cx.event.source_card() && crate::references::names_source(what) {
            return Ok(cx.act(Verb::Move {
                what: SetExpr::source(),
                to,
            }));
        }
        if let Some(set) = cards_elsewhere(cx, what)? {
            // CR 110.2a: your graveyard's cards, or every graveyard's.
            if !matches!(&set, SetExpr::Matching { zone, .. }
                if *zone == kir::ZoneExpr::Graveyards
                    || matches!(zone, kir::ZoneExpr::Graveyard { of } if of.is_you()))
            {
                return Err(operand("set", "graveyard_entry_owner"));
            }
            return Ok(cx.act(Verb::Move { what: set, to }));
        }
        if let Some(choice) = chosen(cx, what, to.clone())? {
            return Ok(choice);
        }
        // CR 608.2c: a printed target (CR 303.4f: an Aura's host is asked as it enters). CR
        // 310.9a's battle entry has no path: admission rejects battle cards
        // (`mtg_contracts::CardKind::CARD_TYPES`), so admitting them must
        // give this entry its protector choice. Until then a "permanent
        // card" filter's battle type (`CardTypeName::PERMANENT`) matches no
        // admitted card, so no battle is announced here.
        let slot = graveyard_target(cx, what, false)?;
        if controller.is_none() && !cx.program.targets[slot as usize].is_own_graveyard() {
            return Err(step("move-zone", "battlefield_entry_controller"));
        }
        return Ok(Instruction::move_target(slot, to, cx.source_block));
    }
    if entry.is_some() {
        return Err(step("move-zone", "entry_modifier"));
    }
    // CR 400.3, 401.4, 608.2c, 701.20a: inspected cards, or the rest of a
    // choice among a library prefix's inspected cards, go to their owner's
    // hand, graveyard or library (`selection::inspected_destination`).
    let inspected = match referent::inspection(what) {
        Some((set, owner)) => {
            let var = set.shown_cards().map(|shown| shown.var);
            let library = var.is_some_and(references::library_cards);
            Some((set, owner, library, var.and_then(references::looker)))
        }
        None => selection::rest(what)?
            .map(|rest| (rest.set, rest.owner, true, references::looker(rest.pool))),
    };
    if let Some((set, owner, library, looker)) = inspected {
        if tapped.is_some() {
            return Err(step("move-zone", "entry_modifier"));
        }
        if controller.is_some()
            || match who.as_deref() {
                None => false,
                Some(ast::PlayerRef::You(_)) => true,
                Some(who) => {
                    referent::player(cx, who)?.as_ref() != Some(looker.as_ref().unwrap_or(&owner))
                }
            }
        {
            return Err(step("move-zone", "mover"));
        }
        let to = selection::inspected_destination(to, *order, &owner, looker.as_ref(), library)?;
        return Ok(cx.act(Verb::Move { what: set, to }));
    }
    // CR 406.2, 608.2c: the cards an exile left once some were cast. Cards
    // exiled from your library go to their owner's zones (CR 400.3).
    if let Some((what, own)) = card_result::uncast_exiled(cx, what)? {
        if tapped.is_some() {
            return Err(step("move-zone", "entry_modifier"));
        }
        if who.is_some() || controller.is_some() {
            return Err(step("move-zone", "mover"));
        }
        let mut place = to.as_ref().clone();
        if own && place.owner.as_deref() == Some(&Owner::Your) {
            place.owner = Some(Box::new(Owner::ItsOwner));
        }
        let to = owners_place(&place, *order)?;
        return Ok(cx.act(Verb::Move { what, to }));
    }
    if tapped.is_some() {
        return Err(step("move-zone", "entry_modifier"));
    }
    // CR 401.4: the owner orders cards put together in one library
    // position. The order belongs to this choice, not battlefield entry.
    if to.zone == ast::Zone::Library && controller.is_none() {
        let own = |owner: &Owner| *owner == Owner::Your;
        let theirs = |owner: &Owner| matches!(owner, Owner::Their | Owner::ItsOwner);
        let picked = match who.as_deref() {
            None => match moving::place(to, *order, own) {
                Some(to) => chosen(cx, what, to)?,
                None => None,
            },
            Some(who) => match moving::place(to, *order, theirs) {
                Some(to) => moving::own_pick(cx, who, what, to)?,
                None => None,
            },
        };
        if let Some(picked) = picked {
            return Ok(picked);
        }
    }
    let mover = (who.as_deref().map(|who| pilot_player(cx, who))).transpose()?;
    if controller.is_some() {
        return Err(step("move-zone", "mover"));
    }
    // CR 607.2a: "the cards exiled with it into their owner's hand".
    if mover.is_none()
        && library::zone_is(to, ast::Zone::Hand, Some(&Owner::ItsOwner), None)
        && let Some(what) = named::live(cx, what)?.filter(SetExpr::reads_links)
    {
        return Ok(cx.act(Verb::Move {
            what,
            to: Destination::OwnerHand,
        }));
    }
    if mover.is_none()
        && library::zone_is(to, ast::Zone::Hand, Some(&Owner::Your), None)
        && let Some(what) = your_cards(cx, what)?
    {
        return Ok(cx.act(Verb::Move {
            what,
            to: Destination::OwnerHand,
        }));
    }
    if mover.is_none()
        && let Some(from) = printed_target_zone(what)
        && from.zone == ast::Zone::Graveyard
    {
        // CR 400.3, 401.4: "your library" denotes the owner’s library
        // only when the target is restricted to your graveyard, and "their
        // library" only when it is restricted to an opponent's.
        let graveyard_owner = from.owner.as_deref();
        let own_library = to.owner.as_deref() == Some(&Owner::Your);
        let destination = moving::place(to, *order, |owner| match owner {
            Owner::Your | Owner::ItsOwner => true,
            Owner::Their => matches!(
                graveyard_owner,
                Some(Owner::AnOpponent | Owner::PlayerRef(_))
            ),
            _ => false,
        })
        .ok_or_else(|| operand("destination", variant(&to.zone)))?;
        // CR 608.2c: you put them there "in any order", and their owner
        // isn't shown it (Misinformation's ruling, 2008-10-01).
        let ordered = *order == Some(ast::EffectMoveZoneOrder::Any) && !own_library;
        let destination = if ordered {
            destination.ordered_by(PlayerExpr::you(cx.context))
        } else {
            destination
        };
        if !matches!(destination, Destination::Library { .. }) {
            return Err(step("move-zone", "graveyard_target_destination"));
        }
        let slot = graveyard_group(cx, what, own_library)?;
        return Ok(cx.act(Verb::Move {
            what: announced_set(cx, slot),
            to: destination,
        }));
    }
    // CR 400.3, 400.7e: a permanent put into your graveyard became a card you
    // own, so "your library" is its owner's.
    let yours = to.zone == ast::Zone::Library && to.owner.as_deref() == Some(&Owner::Your);
    let mut place = to.as_ref().clone();
    // CR 108.3: so is a card of yours outside the battlefield, or a permanent
    // "you own".
    let owned = matches!(what, ast::ObjectRef::This(this) if this.noun == "card")
        || matches!(what, ast::ObjectRef::Target(target)
            if target.filter.own == Some(ast::ObjectFilterOwn::You));
    let theirs = mover.is_some() && to.owner.as_deref() == Some(&Owner::Their);
    if theirs || yours && (owned || cx.event.your_dead()) {
        place.owner = Some(Box::new(Owner::ItsOwner));
    }
    let to = owners_place(&place, *order)?;
    if yours && !owned && referent::successor(cx, what)?.is_none() {
        return Err(operand("destination", "library"));
    }
    let what = moving::which(cx, what, TargetRequirement::Permanent)?;
    // CR 400.3: "its owner puts it" there: into their own library or hand.
    if let Some(mover) = mover
        && !matches!(&what, SetExpr::One { object }
            if mover == (PlayerExpr::OwnerOf { object: *object }))
    {
        return Err(step("move-zone", "mover"));
    }
    Ok(cx.act(Verb::Move { what, to }))
}

/// CR 400.3, 608.2c: cards of yours that "put into your hand" names without
/// asking: the card announced once in your graveyard ("it"), or "all"
/// matching cards an earlier instruction put in a public zone.
fn your_cards(cx: &mut StepCx<'_>, what: &ast::ObjectRef) -> Result<Option<SetExpr>, Failure> {
    if let ast::ObjectRef::All(all) = what {
        let Some((set, filter, true)) = card_result::public_cards(cx, &all.filter)? else {
            return Ok(None);
        };
        let filter = cx.cards(&filter)?;
        return Ok(Some(selection::matching(set, filter)));
    }
    // CR 406.2: so is a card an earlier step exiled from your library.
    if named::earlier(cx, what)?.is_some_and(|found| found.yours) {
        return named::live(cx, what);
    }
    let one = match named::live(cx, what)? {
        Some(SetExpr::One {
            object: Ref::Target { slot, .. },
        }) => slot,
        _ => return Ok(None),
    };
    Ok((cx.program.targets[one as usize].is_own_graveyard()).then(|| SetExpr::target(one)))
}

/// A place of the moved card's owner, by the words "its owner's".
pub(super) fn owners_place(
    to: &ast::ZoneRef,
    order: Option<ast::EffectMoveZoneOrder>,
) -> Result<Destination, Failure> {
    moving::place(to, order, |owner| *owner == Owner::ItsOwner)
        .filter(|to| *to != Destination::OwnerHand)
        .ok_or_else(|| operand("destination", variant(&to.zone)))
}

/// CR 110.2a, 608.2f: the cards of every graveyard, or the ones "each
/// player" exiled this way, that this move puts onto the battlefield under
/// their owners' control: "under their owners' control", or each player
/// moving the cards they own. `None` for every other move.
fn owners_set(
    cx: &mut StepCx<'_>,
    who: Option<&ast::PlayerRef>,
    what: &ast::ObjectRef,
    controller: Option<&ast::EffectMoveZoneController>,
) -> Result<Option<SetExpr>, Failure> {
    use ast::EffectMoveZoneController::Owner as OwnerControl;
    match (who, what, controller) {
        (Some(who), ast::ObjectRef::All(set), None) => {
            if let Some(exiled) = card_result::exiled_by_each(cx, who, &set.filter)? {
                return Ok(Some(exiled));
            }
            if !referent::each_graveyard(who, what) {
                return Ok(None);
            }
            cx.set(&set.filter, Some(&PlayerExpr::EachPlayer)).map(Some)
        }
        (None, _, Some(OwnerControl)) => Ok(cards_elsewhere(cx, what)?.filter(|set| {
            matches!(set, SetExpr::Matching { zone, .. } if *zone == kir::ZoneExpr::Graveyards)
        })),
        _ => Ok(None),
    }
}

/// CR 110.2a, 608.2f: each member of `set` enters under its owner's
/// control, all in one entry event.
pub(super) fn owner_return(cx: &StepCx<'_>, set: SetExpr, to: Destination) -> kir::Node {
    let member = cx.vars.bind();
    let object = Ref::BoundVar { id: member.id() };
    let to = moving::under(to, PlayerExpr::OwnerOf { object });
    kir::Node::ForEach {
        var: member.id(),
        over: kir::Domain::Objects { set },
        body: Box::new(kir::Node::Do(Verb::Move {
            what: SetExpr::One { object },
            to,
        })),
    }
}

/// CR 903.3d, 702.124e: "put your commander into your hand from the command
/// zone": with two there, you choose which one.
fn commander(
    cx: &StepCx<'_>,
    what: &ast::ObjectRef,
    from: &ast::ZoneRef,
    to: &ast::ZoneRef,
) -> Result<Option<Instruction>, Failure> {
    let ast::ObjectRef::Commander(commander) = what else {
        return Ok(None);
    };
    let one = matches!(commander.count.as_ref(), ast::Amount::Fixed(n) if n.value == 1);
    if !one
        || !matches!(*commander.owner, ast::PlayerRef::You(_))
        || !library::zone_is(from, ast::Zone::Command, None, None)
        || !library::zone_is(to, ast::Zone::Hand, Some(&Owner::Your), None)
    {
        return Err(step("move-zone", "from"));
    }
    let you = PlayerExpr::you(cx.context);
    let (var, one) = (cx.vars.bind(), kir::Amount::fixed(1));
    Ok(Some(Instruction::Kernel {
        node: kir::Node::Choose {
            var: var.id(),
            chooser: kir::ChoiceBy::decision(you.clone()),
            domain: kir::ChoiceDomain::Objects {
                set: SetExpr::Matching {
                    zone: kir::ZoneExpr::Command { of: you.clone() },
                    filter: kir::Pred(vec![kir::Atom::CommanderOf { player: you }]),
                },
                minimum: one.clone(),
                maximum: one,
                together: None,
            },
            body: Box::new(kir::Node::Do(Verb::Move {
                what: SetExpr::Pool {
                    pool: Ref::BoundVar { id: var.id() },
                },
                to: Destination::OwnerHand,
            })),
            keep: None,
        },
        source_block: cx.source_block,
    }))
}

/// CR 113.6m, 400.3: where an ability moves its own card: onto the
/// battlefield (tapped, with entry counters or attacking, CR 508.4), to the
/// top or bottom of its owner's library, or to its owner's hand.
fn own_card_destination(
    cx: &mut StepCx<'_>,
    to: &ast::ZoneRef,
    tapped: bool,
    entry: Option<&ast::BattlefieldEntryModifiers>,
) -> Result<Destination, Failure> {
    if library::zone_is(to, ast::Zone::Battlefield, None, None) {
        return moving::arrival(cx, PlayerExpr::you(cx.context), tapped, entry);
    }
    if tapped || entry.is_some() {
        return Err(step("move-zone", "entry_modifier"));
    }
    moving::place(to, None, |owner| {
        matches!(owner, Owner::Your | Owner::ItsOwner)
    })
    .ok_or_else(|| operand("destination", variant(&to.zone)))
}

/// CR 113.6m, 400.7, 603.5: an ability functioning from its card's
/// graveyard or hand moves that card from there, offered at resolution
/// when the move is optional ("you may").
pub(super) fn own_zone_card(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    from: &ast::ZoneRef,
    optional: bool,
    to: Destination,
    verb: &'static str,
) -> Result<Instruction, Failure> {
    let graveyard = match moving::from(from) {
        Some(zone) => zone == ast::Zone::Graveyard,
        None => return Err(step(verb, "from")),
    };
    // CR 400.7f, 603.6e: an Aura's host-departure trigger moves the card
    // the Aura became in its owner's graveyard.
    let what = match referent::successor(cx, what)? {
        Some(object @ Ref::NEXT_OF_SOURCE) if graveyard => SetExpr::One { object },
        _ if cx.own_zone_source && crate::references::names_source(what) => SetExpr::source(),
        _ => return Err(step(verb, "from")),
    };
    let node = kir::Node::Do(Verb::Move { what, to });
    let node = if optional {
        crate::compose::control::optional(PlayerExpr::you(cx.context), Box::new(node))?
    } else {
        node
    };
    Ok(Instruction::Kernel {
        node,
        source_block: cx.source_block,
    })
}

/// CR 608.2d: "a card from your hand or graveyard": the same single card of
/// each zone, one of which its player picks from.
fn one_of_zones(what: &ast::ObjectRef) -> Option<Vec<ast::ObjectRef>> {
    let ast::ObjectRef::Filter(printed) = what else {
        return None;
    };
    let zones = printed.filter.any_of.as_deref()?;
    let single = matches!(&*printed.count, ast::Amount::Fixed(n) if n.value == 1);
    let zoned = |filter: &ast::ObjectFilter| {
        filter.zone.is_some() && crate::operands::present_fields(filter) == ["zone"]
    };
    if !single || zones.len() < 2 || printed.filter.zone.is_some() || !zones.iter().all(zoned) {
        return None;
    }
    let place = |zone: &ast::ObjectFilter| {
        let mut one = printed.clone();
        let mut filter = (*printed.filter).clone();
        filter.any_of = None;
        filter.zone = zone.zone.clone();
        one.filter = Box::new(filter);
        ast::ObjectRef::Filter(one)
    };
    Some(zones.iter().map(place).collect())
}

/// CR 608.2c-d, 110.2: move cards of your hand or graveyard chosen as the
/// instruction resolves. `None` when `what` names no such cards.
pub(super) fn chosen(
    cx: &mut StepCx<'_>,
    what: &ast::ObjectRef,
    to: Destination,
) -> Result<Option<Instruction>, Failure> {
    if let Some(places) = one_of_zones(what) {
        let mut options = vec![];
        for place in &places {
            let Some(Instruction::Kernel { node, .. }) = chosen(cx, place, to.clone())? else {
                return Ok(None);
            };
            options.push(node);
        }
        return Ok(Some(Instruction::Kernel {
            node: choices::either(cx, PlayerExpr::you(cx.context), options),
            source_block: cx.source_block,
        }));
    }
    let Some(cards) = chosen_cards(what, &Owner::Your, &mut cx.at(None))? else {
        return Ok(None);
    };
    let ChosenCards { from, up_to, .. } = cards;
    if to.orders() {
        if up_to && cards.count > 1 {
            return Err(operand("chosen_cards", "library_order"));
        }
    } else if from == ast::Zone::Hand && !matches!(to, Destination::Battlefield { .. }) {
        return Err(operand("chosen_cards", "hand_destination"));
    }
    Ok(Some(moving::picked(
        cx,
        PlayerExpr::you(cx.context),
        cards,
        to,
    )))
}

/// CR 122.6: a stated number of counters each. `additional` reads the same:
/// one sum with the entrant's own.
pub(crate) fn fixed_entry_counters(
    counters: &[ast::BattlefieldEntryModifiersCountersItem],
) -> Result<Vec<kir::EntryCounter>, Failure> {
    counters
        .iter()
        .map(|item| {
            let only = (item.entrant.as_deref())
                .map(|only| {
                    let mut at = Printed::rule();
                    describe(only, Thing::Permanent, &mut at)
                })
                .transpose()?;
            let count = crate::operands::fixed_count(&item.count)
                .filter(|count| *count > 0)
                .ok_or_else(|| step("move-zone", "entry_counter_count"))?;
            Ok(kir::EntryCounter {
                counter: crate::operands::object_counter_kind(&item.counter.r#type)?,
                amount: kir::Amount::fixed(i64::from(count)),
                only,
            })
        })
        .collect()
}

// CR 400.7e, 603.6c, 110.2a: a dies trigger returns the card the
// creature became, under its owner's or the trigger's controller's control.
fn successor_move(
    cx: &mut StepCx<'_>,
    movement: &ast::EffectMoveZone,
    mut to: Destination,
) -> Result<Option<Instruction>, Failure> {
    let Some(object) = referent::successor(cx, &movement.what)? else {
        return Ok(None);
    };
    if movement.controller == Some(ast::EffectMoveZoneController::Owner) {
        to = moving::under(to, PlayerExpr::OwnerOf { object });
    }
    Ok(Some(cx.act(Verb::Move {
        what: SetExpr::One { object },
        to,
    })))
}

fn lower_listing(listing: &ast::FaceDownCharacteristics) -> Result<kir::FaceDownEntry, Failure> {
    let ast::FaceDownCharacteristics {
        types,
        subtypes,
        power,
        toughness,
    } = listing;
    let stat = |amount: Option<&ast::Amount>, field| {
        amount
            .map(|amount| match amount {
                ast::Amount::Fixed(fixed) => Ok(fixed.value.into()),
                _ => Err(step("move-zone", field)),
            })
            .transpose()
    };
    Ok(kir::FaceDownEntry {
        ward: false,
        listing: Some(Box::new(kir::FaceDownListing {
            types: types
                .iter()
                .map(|kind| {
                    crate::operands::card_kind(kind, "entry.faceDown.characteristics.types")
                })
                .collect::<Result<_, _>>()?,
            subtypes: subtypes.clone(),
            power: stat(power.as_deref(), "entry.faceDown.characteristics.power")?,
            toughness: stat(
                toughness.as_deref(),
                "entry.faceDown.characteristics.toughness",
            )?,
        })),
    })
}
