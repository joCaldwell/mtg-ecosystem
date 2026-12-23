//! Targeted battlefield entry and owner-zone moves (CR 400.3, 401.4, 614.1c).
use super::*;
use ast::ObjectFilterZoneChangeHistoryFromZoneRefOwner as Owner;
use ast::ObjectFilterZoneChangeHistoryFromZoneRefPosition as Position;

/// Move the announced card or the source to the printed destination.
pub(super) fn lower(
    cx: &mut StepCx<'_>,
    movement: &ast::EffectMoveZone,
) -> Result<Instruction, Failure> {
    if let Some(Instruction::Kernel { node, source_block }) =
        super::selection::milled(cx, movement)?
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
    let yours = matches!(&node, kir::Node::Do(Verb::Search { player, search })
        if *player == you && search.from != kir::SelectionZone::Library);
    if !yours {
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
        let to = own_card_destination(cx, to, *tapped == Some(true), entry.as_deref())?;
        return own_zone_card(cx, what, from, optional.is_some(), to, "move-zone");
    }
    if decided_by.is_some() {
        return Err(step("move-zone", "optional"));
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
        return successor_move(
            cx,
            movement,
            false,
            vec![],
            None,
            kir::EntryFace::FaceDown(lower_listing(listing)?),
        )?
        .ok_or_else(|| step("move-zone", "entry.faceDown.successor"));
    }
    let (counters, attacking, face) = entry_modifiers(cx, entry.as_deref())?;
    let turned = face != kir::EntryFace::Front;
    if (!counters.is_empty() || attacking.is_some() || turned)
        && !library::zone_is(to, ast::Zone::Battlefield, None, None)
    {
        return Err(step("move-zone", "entry_modifier"));
    }
    // CR 122.6: only a printed target or a dies trigger's returned card
    // carries entry counters.
    let uncountered = || {
        if counters.is_empty() {
            Ok(())
        } else {
            Err(step("move-zone", "entry_modifier"))
        }
    };
    // CR 712.11: a text says "transformed" of its own card, which it has just
    // exiled, or which died.
    let unmodified = || {
        if counters.is_empty() && !turned {
            Ok(())
        } else {
            Err(step("move-zone", "entry_modifier"))
        }
    };
    let what = what.as_ref();
    // CR 110.2a and 614.1c: a permanent card from your graveyard enters
    // under your control, tapped when the move specifies it.
    // https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
    if library::zone_is(to, ast::Zone::Battlefield, None, None) {
        if order.is_some() || *tapped == Some(false) {
            return Err(step("move-zone", "battlefield_entry_modifier"));
        }
        if let Some(set) = owners_set(cx, who.as_deref(), what, controller.as_ref())? {
            unmodified()?;
            return Ok(owner_return(
                cx,
                set,
                *tapped == Some(true),
                attacking,
                face,
            ));
        }
        // CR 701.20a, 110.2a: "they put" gives control to the
        // inspected library's owner only if the account names that player.
        if let Some((set, owner)) = referent::inspection(what) {
            let controller = match (who.as_deref(), controller) {
                (None, None | Some(ast::EffectMoveZoneController::You)) => {
                    PlayerExpr::you(cx.context)
                }
                (Some(actor), None)
                    if matches!(&set, SetExpr::Revealed { var, .. } if references::library_cards(*var))
                        && referent::player(cx, actor)?.as_ref() == Some(&owner) =>
                {
                    owner
                }
                _ => return Err(step("move-zone", "battlefield_entry_modifier")),
            };
            unmodified()?;
            return Ok(cx.act(Verb::Move {
                what: set,
                to: Destination::Battlefield {
                    face: kir::EntryFace::Front,
                    controller,
                    tapped: *tapped == Some(true),
                    counters: vec![],
                    attacking,
                },
            }));
        }
        if who.is_some() {
            return Err(step("move-zone", "battlefield_entry_modifier"));
        }
        // CR 110.2a: the chosen cards enter under your control.
        if *controller != Some(ast::EffectMoveZoneController::Owner)
            && let Some(set) = crate::operands::chosen_objects(what)
        {
            unmodified()?;
            return Ok(cx.act(Verb::Move {
                what: set,
                to: Destination::Battlefield {
                    face: kir::EntryFace::Front,
                    controller: PlayerExpr::you(cx.context),
                    tapped: *tapped == Some(true),
                    counters: vec![],
                    attacking,
                },
            }));
        }
        if let Some(set) = card_result::counted_group(cx, what) {
            if controller.is_some() || tapped.is_some() || entry.is_some() {
                return Err(step("move-zone", "counted_entry_modifier"));
            }
            return Ok(cx.act(Verb::Move {
                what: set,
                to: Destination::Battlefield {
                    face: kir::EntryFace::Front,
                    controller: PlayerExpr::you(cx.context),
                    tapped: false,
                    counters: vec![],
                    attacking: None,
                },
            }));
        }
        // CR 607.2a, 110.2a: the cards linked to the source enter under
        // your control, or each under its owner's control.
        if crate::compose::linked_exile::read(what) {
            // A tapped entry from exile is not executed (exec/library.rs).
            if *tapped == Some(true) || attacking.is_some() {
                return Err(step("move-zone", "battlefield_entry_modifier"));
            }
            unmodified()?;
            // CR 603.6c: once the source has left, its leaves trigger returns
            // the cards as their links are released; a source still in play
            // (a chapter, CR 715.2) returns them as one owner return.
            if matches!(controller, Some(ast::EffectMoveZoneController::Owner)) {
                if cx
                    .event
                    .source_object(kir::EventObjectRole::LeftBattlefield)
                {
                    return Ok(cx.act(Verb::ReturnFromLinkedExile));
                }
                return Ok(owner_return(
                    cx,
                    SetExpr::LinkedExile {
                        filter: kir::Pred::default(),
                    },
                    false,
                    None,
                    face,
                ));
            }
            return Ok(cx.act(Verb::Move {
                what: SetExpr::LinkedExile {
                    filter: kir::Pred::default(),
                },
                to: Destination::Battlefield {
                    face: kir::EntryFace::Front,
                    controller: PlayerExpr::you(cx.context),
                    tapped: false,
                    counters: vec![],
                    attacking: None,
                },
            }));
        }
        // CR 400.7e, 603.7c: the delayed return of the card a died
        // permanent became, as its creating trigger captured it, under you
        // or (one member) under its owner.
        if cx.captured_event_object == Some(kir::EventObjectRole::ZoneChangeSuccessor)
            && referent::captured_event_object(cx, what)
        {
            if *tapped == Some(true) || attacking.is_some() {
                return Err(step("move-zone", "battlefield_entry_modifier"));
            }
            uncountered()?;
            if matches!(controller, Some(ast::EffectMoveZoneController::Owner)) {
                return Ok(owner_return(cx, SetExpr::Captured {}, false, None, face));
            }
            return Ok(cx.act(Verb::Move {
                what: SetExpr::Captured {},
                to: Destination::Battlefield {
                    face,
                    controller: PlayerExpr::you(cx.context),
                    tapped: false,
                    counters: vec![],
                    attacking: None,
                },
            }));
        }
        if let Some(producer) = cx.captured_result {
            if *controller != Some(ast::EffectMoveZoneController::Owner)
                || !references::moved_result_owner(what)
                || references::objects_result_instruction(what) != Some(producer as usize)
                || card_result::movement_mention(what, kir::ResultZone::Exile).is_none()
            {
                return Err(step("move-zone", "captured_entry_operand"));
            }
            unmodified()?;
            return Ok(owner_return(
                cx,
                SetExpr::Captured {},
                *tapped == Some(true),
                attacking,
                face,
            ));
        }
        if let Some((what, moved)) = card_result::step_result(cx, what)? {
            uncountered()?;
            let controller = match (controller, moved) {
                (Some(ast::EffectMoveZoneController::Owner), Some(object)) => {
                    PlayerExpr::OwnerOf { object }
                }
                (Some(ast::EffectMoveZoneController::Owner), None) => {
                    return Ok(owner_return(
                        cx,
                        what,
                        *tapped == Some(true),
                        attacking,
                        face,
                    ));
                }
                (None | Some(ast::EffectMoveZoneController::You), _) => PlayerExpr::you(cx.context),
            };
            return Ok(cx.act(Verb::Move {
                what,
                to: Destination::Battlefield {
                    face,
                    controller,
                    tapped: *tapped == Some(true),
                    counters: vec![],
                    attacking,
                },
            }));
        }
        if let Some(instruction) = successor_move(
            cx,
            movement,
            *tapped == Some(true),
            counters.clone(),
            attacking,
            face,
        )? {
            return Ok(instruction);
        }
        if turned {
            return Err(step("move-zone", "entry_modifier"));
        }
        if *controller == Some(ast::EffectMoveZoneController::Owner) {
            return Err(step("move-zone", "battlefield_entry_modifier"));
        }
        let entry = Destination::Battlefield {
            face: kir::EntryFace::Front,
            controller: PlayerExpr::you(cx.context),
            tapped: *tapped == Some(true),
            counters: vec![],
            attacking,
        };
        if let Some(set) = graveyard_set(cx, what)? {
            // CR 110.2a: your graveyard's cards, or every graveyard's.
            if !matches!(&set, SetExpr::Matching { zone, .. }
                if *zone == kir::ZoneExpr::Graveyards
                    || matches!(zone, kir::ZoneExpr::Graveyard { of } if of.is_you()))
            {
                return Err(operand("set", "graveyard_entry_owner"));
            }
            unmodified()?;
            return Ok(cx.act(Verb::Move {
                what: set,
                to: entry,
            }));
        }
        if let Some(choice) = chosen(cx, what, entry.clone(), None)? {
            unmodified()?;
            return Ok(choice);
        }
        // CR 608.2c: "that card" names the card the account resolved it to,
        // announced once; it enters through the same move as a printed
        // target (CR 303.4f: an Aura's host is asked as it enters). CR
        // 310.9a's battle entry has no path: admission rejects battle cards
        // (`mtg_contracts::CardKind::CARD_TYPES`), so admitting them must
        // give this entry its protector choice. Until then a "permanent
        // card" filter's battle type (`CardTypeName::PERMANENT`) matches no
        // admitted card, so no battle is announced here.
        if let Some(slot) = referent::own_graveyard_card(cx, what)? {
            unmodified()?;
            return Ok(Instruction::move_target(slot, entry, cx.source_block));
        }
        let slot = graveyard_target(cx, what, false)?;
        if controller.is_none()
            && matches!(
                cx.program.targets[slot as usize].domain,
                TargetDomain::GraveyardCard { .. }
            )
        {
            return Err(step("move-zone", "battlefield_entry_controller"));
        }
        return Ok(Instruction::move_target(
            slot,
            Destination::Battlefield {
                face: kir::EntryFace::Front,
                controller: PlayerExpr::you(cx.context),
                tapped: *tapped == Some(true),
                counters,
                attacking,
            },
            cx.source_block,
        ));
    }
    // CR 400.3, 401.4, 608.2c, 701.20a: inspected cards, or the rest of a
    // choice among a library prefix's inspected cards, go to their owner's
    // hand, graveyard or library (`selection::inspected_destination`).
    let inspected = match referent::inspection(what) {
        Some((set, owner)) => {
            let library =
                matches!(&set, SetExpr::Revealed { var, .. } if references::library_cards(*var));
            Some((set, owner, library))
        }
        None => selection::rest(what)?.map(|(set, owner)| (set, owner, true)),
    };
    if let Some((set, owner, library)) = inspected {
        if tapped.is_some() {
            return Err(step("move-zone", "entry_modifier"));
        }
        if who.is_some() || controller.is_some() {
            return Err(step("move-zone", "mover"));
        }
        let to = selection::inspected_destination(to, *order, &owner, library)?;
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
        use ast::EffectMoveZoneOrder as Order;
        let to = match (lower_zone_destination(&place)?, order) {
            (to, None) => to,
            (Destination::OwnerLibraryBottom, Some(Order::Random)) => {
                Destination::OwnerLibraryBottomRandom
            }
            (
                to @ (Destination::OwnerLibraryTop | Destination::OwnerLibraryBottom),
                Some(Order::Any),
            ) => to,
            _ => return Err(step("move-zone", "entry_modifier")),
        };
        return Ok(cx.act(Verb::Move { what, to }));
    }
    // CR 401.4: the owner orders cards put together in one library
    // position. The order belongs to this choice, not battlefield entry.
    if library::zone_is(
        to,
        ast::Zone::Library,
        Some(&Owner::Your),
        Some(Position::Top),
    ) && matches!(order, None | Some(ast::EffectMoveZoneOrder::Any))
        && tapped.is_none()
        && entry.is_none()
        && who.is_none()
        && controller.is_none()
        && let Some(choice) = chosen(cx, what, Destination::OwnerLibraryTop, None)?
    {
        return Ok(choice);
    }
    if tapped.is_some() || order.is_some() {
        return Err(step("move-zone", "entry_modifier"));
    }
    if who.is_some() || controller.is_some() {
        return Err(step("move-zone", "mover"));
    }
    if let Some(from) = printed_target_zone(what)
        && from.zone == ast::Zone::Graveyard
    {
        // CR 400.3, 401.4: "your library" denotes the owner’s library
        // only when the target is restricted to your graveyard, and "their
        // library" only when it is restricted to an opponent's.
        let graveyard_owner = from.owner.as_deref();
        let (destination, own_library) = match to.as_ref() {
            ast::ZoneRef {
                zone: ast::Zone::Library,
                position: Some(position),
                depth: None,
                owner,
            } if owner.as_deref() == Some(&Owner::Your)
                || (owner.as_deref() == Some(&Owner::Their)
                    && graveyard_owner == Some(&Owner::AnOpponent)) =>
            {
                let destination = match position {
                    Position::Top => Destination::OwnerLibraryTop,
                    Position::Bottom => Destination::OwnerLibraryBottom,
                };
                (destination, owner.as_deref() == Some(&Owner::Your))
            }
            _ => (lower_zone_destination(to)?, false),
        };
        if !matches!(
            destination,
            Destination::OwnerLibraryTop | Destination::OwnerLibraryBottom
        ) {
            return Err(step("move-zone", "graveyard_target_destination"));
        }
        let slot = graveyard_target(cx, what, own_library)?;
        return Ok(Instruction::move_target(slot, destination, cx.source_block));
    }
    // CR 400.3, 400.7e: a permanent put into your graveyard became a card you
    // own, so "your library" is its owner's.
    let yours = to.zone == ast::Zone::Library && to.owner.as_deref() == Some(&Owner::Your);
    let mut place = to.as_ref().clone();
    if yours && cx.event.your_dead() {
        place.owner = Some(Box::new(Owner::ItsOwner));
    }
    let to = lower_zone_destination(&place)?;
    if let Some(object) = referent::successor(cx, what, &to)? {
        return Ok(cx.act(Verb::Move {
            what: SetExpr::One { object },
            to,
        }));
    }
    if yours {
        return Err(operand("destination", "library"));
    }
    // CR 700.7: the account binds "this <noun>" to the source; a source that
    // left through its trigger is the event object, read above.
    if crate::references::names_source(what) && cx.context != Context::Spell {
        return Ok(cx.act(Verb::Move {
            what: SetExpr::source(),
            to,
        }));
    }
    if let Some(object) = attached_host(cx, what, TargetRequirement::Permanent)? {
        return Ok(cx.act(Verb::Move {
            what: SetExpr::One { object },
            to,
        }));
    }
    if let Some(what) = referent::pronoun(cx, what)? {
        return Ok(cx.act(Verb::Move { what, to }));
    }
    let what = printed_set(cx, what, TargetRequirement::Permanent)?;
    Ok(cx.act(Verb::Move { what, to }))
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
            graveyard_filter(cx, &set.filter, Some(PlayerExpr::EachPlayer))
        }
        (None, _, Some(OwnerControl)) => Ok(graveyard_set(cx, what)?.filter(|set| {
            matches!(set, SetExpr::Matching { zone, .. } if *zone == kir::ZoneExpr::Graveyards)
        })),
        _ => Ok(None),
    }
}

/// CR 110.2a, 608.2f: each member of `set` enters under its owner's
/// control, all in one entry event.
fn owner_return(
    cx: &mut StepCx<'_>,
    set: SetExpr,
    tapped: bool,
    attacking: Option<kir::AttackEntry>,
    face: kir::EntryFace,
) -> Instruction {
    let member = cx.vars.bind();
    let object = Ref::BoundVar { id: member.id() };
    Instruction::Kernel {
        node: kir::Node::ForEach {
            var: member.id(),
            over: kir::Domain::Objects { set },
            body: Box::new(kir::Node::Do(Verb::Move {
                what: SetExpr::One { object },
                to: Destination::Battlefield {
                    face,
                    controller: PlayerExpr::OwnerOf { object },
                    tapped,
                    counters: vec![],
                    attacking,
                },
            })),
        },
        source_block: cx.source_block,
    }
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
        let (counters, attacking, face) = entry_modifiers(cx, entry)?;
        return Ok(Destination::Battlefield {
            face,
            controller: PlayerExpr::you(cx.context),
            tapped,
            counters,
            attacking,
        });
    }
    if tapped || entry.is_some() {
        return Err(step("move-zone", "entry_modifier"));
    }
    for (position, destination) in [
        (Position::Top, Destination::OwnerLibraryTop),
        (Position::Bottom, Destination::OwnerLibraryBottom),
    ] {
        if library::zone_is(to, ast::Zone::Library, Some(&Owner::Your), Some(position)) {
            return Ok(destination);
        }
    }
    if library::zone_is(to, ast::Zone::Hand, Some(&Owner::Your), None) {
        return Ok(Destination::OwnerHand);
    }
    lower_zone_destination(to)
}

/// CR 113.6m, 400.7, 603.5: an ability functioning from its card's
/// graveyard or hand moves that card from there, offered at resolution
/// when the move is optional ("you may").
pub(super) fn own_zone_card(
    cx: &StepCx<'_>,
    what: &ast::ObjectRef,
    from: &ast::ZoneRef,
    optional: bool,
    to: Destination,
    verb: &'static str,
) -> Result<Instruction, Failure> {
    let graveyard = crate::compose::costs::your_graveyard(from);
    if !graveyard && !crate::compose::costs::your_hand(from) {
        return Err(step(verb, "from"));
    }
    // CR 400.7f, 603.6e: an Aura's host-departure trigger moves the card
    // the Aura became in its owner's graveyard.
    let what = match referent::successor(cx, what, &to)? {
        Some(object @ Ref::SourceSuccessor) if graveyard => SetExpr::One { object },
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

/// CR 608.2c-d, 110.2: move cards of the acting player’s hand or graveyard chosen as the
/// instruction resolves. `None` when `what` names no such cards.
pub(super) fn chosen(
    cx: &StepCx<'_>,
    what: &ast::ObjectRef,
    to: Destination,
    mover: Option<PlayerExpr>,
) -> Result<Option<Instruction>, Failure> {
    let owner = if mover.is_some() {
        &Owner::Their
    } else {
        &Owner::Your
    };
    let Some(ChosenCards {
        from,
        filter,
        count,
        up_to,
        random,
    }) = chosen_cards(what, owner)?
    else {
        return Ok(None);
    };
    if mover.is_some() && (from != kir::SelectionZone::Graveyard || random || up_to) {
        return Err(operand("chosen_cards", "mover"));
    }
    if to == Destination::OwnerLibraryTop {
        if from != kir::SelectionZone::Hand || up_to || !filter.is_empty() {
            return Err(operand("chosen_cards", "library_top"));
        }
    } else if from == kir::SelectionZone::Hand && !matches!(to, Destination::Battlefield { .. }) {
        return Err(operand("chosen_cards", "hand_destination"));
    }
    // CR 608.2d: cards chosen at random from your graveyard, a public pool,
    // are picked by the one random choice and then moved together.
    if random {
        let you = PlayerExpr::you(cx.context);
        let chosen = cx.vars.bind();
        return Ok(Some(Instruction::Kernel {
            node: kir::Node::Choose {
                var: chosen.id(),
                chooser: kir::ChoiceBy::Random {
                    player: you.clone(),
                },
                domain: kir::ChoiceDomain::Objects {
                    set: SetExpr::Matching {
                        zone: kir::ZoneExpr::Graveyard { of: you },
                        filter,
                    },
                    minimum: Amount::fixed(i64::from(count)),
                    maximum: Amount::fixed(i64::from(count)),
                },
                body: Box::new(kir::Node::Do(Verb::Move {
                    what: SetExpr::Pool {
                        pool: kir::Ref::BoundVar { id: chosen.id() },
                    },
                    to,
                })),
            },
            source_block: cx.source_block,
        }));
    }
    Ok(Some(cx.act(Verb::Search {
        player: mover.unwrap_or_else(|| PlayerExpr::you(cx.context)),
        search: kir::SearchSpec {
            group: None,
            filter,
            maximum: Amount::fixed(i64::from(count)),
            to,
            reveal: false,
            from,
            optional: up_to,
        },
    })))
}

/// CR 122.6, 614.1c, 712.11: the counters a battlefield move gives its
/// entrant and the face it enters with.
/// CR 508.4: the controller chooses freely unless the effect names a defender.
fn entry_modifiers(
    cx: &mut StepCx<'_>,
    entry: Option<&ast::BattlefieldEntryModifiers>,
) -> Result<
    (
        Vec<kir::EntryCounter>,
        Option<kir::AttackEntry>,
        kir::EntryFace,
    ),
    Failure,
> {
    let Some(entry) = entry else {
        return Ok((vec![], None, kir::EntryFace::Front));
    };
    let ast::BattlefieldEntryModifiers {
        counters,
        attacking,
        blocking: None,
        attached_to: None,
        face: face @ (None | Some(ast::BattlefieldEntryModifiersFace::Transformed)),
        face_down: None,
    } = entry
    else {
        return Err(step("move-zone", "entry_modifier"));
    };
    let face = match face {
        Some(_) => kir::EntryFace::Transformed,
        None => kir::EntryFace::Front,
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
    let counters = match counters {
        None if attacking.is_some() || face == kir::EntryFace::Transformed => {
            return Ok((vec![], attacking, face));
        }
        Some(counters) if !counters.is_empty() => counters,
        _ => return Err(step("move-zone", "entry_modifier")),
    };
    Ok((fixed_entry_counters(counters)?, attacking, face))
}

/// CR 122.6: a stated number of counters each. `additional` reads the same:
/// one sum with the entrant's own.
pub(crate) fn fixed_entry_counters(
    counters: &[ast::BattlefieldEntryModifiersCountersItem],
) -> Result<Vec<kir::EntryCounter>, Failure> {
    counters
        .iter()
        .map(|item| {
            if item.entrant_type.is_some() {
                return Err(step("move-zone", "entry_counter_entrant_type"));
            }
            let count = crate::operands::fixed_count(&item.count)
                .filter(|count| *count > 0)
                .ok_or_else(|| step("move-zone", "entry_counter_count"))?;
            Ok(kir::EntryCounter {
                counter: crate::operands::object_counter_kind(&item.counter.r#type)?,
                amount: kir::Amount::fixed(i64::from(count)),
            })
        })
        .collect()
}

// CR 400.7e, 603.6c, 110.2a: a dies trigger returns the card the
// creature became, under its owner's or the trigger's controller's control.
fn successor_move(
    cx: &mut StepCx<'_>,
    movement: &ast::EffectMoveZone,
    tapped: bool,
    counters: Vec<kir::EntryCounter>,
    attacking: Option<kir::AttackEntry>,
    face: kir::EntryFace,
) -> Result<Option<Instruction>, Failure> {
    let mut to = Destination::Battlefield {
        face,
        controller: PlayerExpr::you(cx.context),
        tapped,
        counters,
        attacking,
    };
    let Some(object) = referent::successor(cx, &movement.what, &to)? else {
        return Ok(None);
    };
    if let Destination::Battlefield { controller, .. } = &mut to
        && movement.controller == Some(ast::EffectMoveZoneController::Owner)
    {
        *controller = PlayerExpr::OwnerOf { object };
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
