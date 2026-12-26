//! Filling a constructed game with its board's facts. Nothing here is an
//! event: no entry, cast or control change is recorded, so nothing triggers.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::PlayAction;

/// Every seat's upkeeps before the board; CR 702.30a compares only later ones.
const PAST_UPKEEPS: u64 = 1;

pub(in crate::engine) fn load(txn: &mut RulesTxn, loaded: &LoadedBoard) -> Result<(), String> {
    let board = &loaded.board;
    for (seat, facts) in board.seats.by_seat() {
        load_player(txn, loaded, seat, facts)?;
    }
    let rules = txn.rules_mut();
    rules.active = Some(board.active);
    rules.turn_owner = board.active;
    rules.turn_order = TurnOrder::from_seat(board.active);
    rules.priority = board.active;
    rules.turn.number = board.turn;
    rules.turn.round = board.round;
    rules.turn.lands_played = board.lands_played;
    rules.day_night = board.day_night;
    load_tokens(txn, loaded)?;
    // An attachment names its host by the face that host entered with.
    let mut prepare_spells = vec![];
    for permanent in &board.battlefield {
        for part in permanent.parts() {
            load_face(txn, loaded, part)?;
        }
        if permanent.marks.has(MarkName::Prepared) {
            // CR 723.3c: merged values have no prepare spell.
            for part in permanent.parts() {
                let id = battlefield_object(txn, loaded.card(part.handle)?)?.id;
                if let Some(spell) = crate::engine::tokens::prepare_spell(txn, id)? {
                    prepare_spells.push((loaded.row(&permanent.handle)?, spell));
                }
            }
        }
        load_merges(txn, loaded, permanent)?;
    }
    for permanent in &board.battlefield {
        load_permanent(txn, loaded, permanent)?;
    }
    let held = board.battlefield.iter().map(|permanent| {
        Ok(Held {
            id: battlefield_object(txn, loaded.row(&permanent.handle)?)?.id,
            owner: permanent.owner,
            controller: permanent.controller,
            phased_out: permanent.phased_out,
        })
    });
    let held = held.collect::<Result<Vec<_>, String>>()?;
    load_held(txn, &held)?;
    for link in &loaded.links {
        let source = battlefield_object(txn, link.source)?.id;
        let other = object_mut(txn, link.other)?.id;
        match link.kind {
            BoardLinkKind::Exiled => {
                txn.link_exile_return(source, 0, other, None, link.until_leaves)
            }
            BoardLinkKind::Encoded => {
                if !txn.join_exile(mtg_contracts::kir::LinkKind::Encoded, other, source, None) {
                    return Err("invalid encoded card".into());
                }
            }
            BoardLinkKind::Paired => {
                let controller = txn.current(source)?.controller;
                // CR 702.95e. The board can omit a temporary animation.
                // A partner that is no longer a creature loads unpaired.
                txn.pair(source, other, controller)?;
            }
        }
    }
    for (card, spell) in prepare_spells {
        let object = battlefield_object(txn, card)?;
        // CR 723.3c: phasing in makes a new copy.
        if object.phased_out.is_none() {
            let id = object.id;
            crate::engine::tokens::create_prepare_copy(txn, id, spell)?;
        }
    }
    let resume = txn.save_frame(Frame::Priority);
    txn.rules_mut().frame = Frame::Stabilize {
        resume,
        cleanup: false,
        changed: false,
    };
    Ok(())
}

fn load_player(
    txn: &mut RulesTxn,
    loaded: &LoadedBoard,
    seat: PlayerId,
    facts: &BoardPlayer,
) -> Result<(), String> {
    let some = |amount: &Quantity| *amount > Quantity::zero();
    let rules = txn.rules_mut();
    let player = &mut rules.players[usize::from(seat.0)];
    player.life = facts.life.clone();
    player.counters = facts.counters.clone();
    player.counters.retain(|_, amount| some(amount));
    player.temptations = facts.ring_temptations.clone();
    player.dungeon = facts.dungeon;
    player.completed.clone_from(&facts.completed);
    player.steps = StepCounts::with_upkeeps(PAST_UPKEEPS);
    player.mana = facts.mana.clone().into();
    player.marks = facts.marks.iter().copied().collect();
    for commander in &facts.commanders {
        let history = rules
            .commanders
            .records
            .get_mut(&loaded.card(&commander.card)?)
            .ok_or("board commander has no history")?;
        if some(&commander.casts) {
            history.command_casts.insert(seat, commander.casts.clone());
        }
        history.combat_damage = commander.damage.clone();
        history.combat_damage.retain(|_, amount| some(amount));
    }
    if let Some(d) = facts.dungeon {
        crate::engine::emblems::push(
            txn,
            seat,
            crate::engine::emblems::EmblemSource::Dungeon(d.name),
        )?;
    }
    if some(&facts.ring_temptations) {
        txn.grant_ring(seat)?;
    }
    // CR 613.7e: a card whose static works in its graveyard has a timestamp.
    for card in facts.graveyard.iter().chain(&facts.exile) {
        let card = loaded.card(&card.handle)?;
        if object_mut(txn, card)?.keyword_timestamp.is_some() {
            let time = txn.allocate_timestamp(None)?;
            object_mut(txn, card)?.keyword_timestamp = Some(time);
        }
    }
    let turn = loaded.board.turn;
    for facts in &facts.exile {
        let card = loaded.card(&facts.handle)?;
        load_counters(txn, card, &facts.counters)?;
        // The permissions a designation gives; most start once the turn it
        // was given is over (CR 702.143a, 702.170d, 702.185a).
        let permission = |designation, action, after_turn| ExilePermission {
            player: seat,
            designation,
            action,
            after_turn,
        };
        let since = |this_turn: bool| Some(turn - u64::from(!this_turn));
        let seating = txn.seating();
        let object = object_mut(txn, card)?;
        match facts.exiled {
            Some(BoardExile::OnAdventure { by }) => {
                object.exile_permission = Some(ExilePermission {
                    player: by.unwrap_or(seat),
                    ..permission(ExileDesignation::Adventure, PlayAction::Play, None)
                });
            }
            Some(BoardExile::Foretold { this_turn }) => {
                object.exiled_face_down = Some(FaceDownExile::seen_by(seating, seat));
                object.keyword_timestamp = None;
                object.exile_permission = Some(permission(
                    ExileDesignation::Foretold,
                    PlayAction::Cast,
                    since(this_turn),
                ));
            }
            Some(BoardExile::Plotted { this_turn }) => {
                object.exile_permission = Some(permission(
                    ExileDesignation::Plotted,
                    PlayAction::Cast,
                    since(this_turn),
                ));
            }
            Some(BoardExile::Warped { this_turn }) => {
                object.exile_permission = Some(permission(
                    ExileDesignation::Warped,
                    PlayAction::Cast,
                    since(this_turn),
                ));
            }
            Some(BoardExile::FaceUp | BoardExile::FaceDown) | None => {}
        }
    }
    Ok(())
}

/// CR 111.1: the board's tokens exist already; none is being created. What
/// only a card is a copy of is no object.
fn load_tokens(txn: &mut RulesTxn, loaded: &LoadedBoard) -> Result<(), String> {
    for token in &loaded.tokens {
        let id = token.identity.source.ok_or("missing board token")?;
        txn.insert_token_definition(id.card, token.owner, token.identity.clone());
        if token.copied {
            continue;
        }
        let object = txn.new_zone_object(
            id,
            token.controller,
            Zone::Battlefield,
            None,
            None,
            &Default::default(),
        );
        txn.rules_mut().objects.insert(id.card, object);
    }
    Ok(())
}

/// CR 731.2: the cards and tokens of one permanent become one object, the
/// one its first was. Those over it go first, then those under it: a board
/// doesn't say in which order they joined.
fn load_merges(
    txn: &mut RulesTxn,
    loaded: &LoadedBoard,
    permanent: &BoardPermanent,
) -> Result<(), String> {
    if permanent.merged.is_empty() {
        return Ok(());
    }
    let ids = permanent
        .parts()
        .map(|part| Ok(battlefield_object(txn, loaded.card(part.handle)?)?.id))
        .collect::<Result<Vec<_>, String>>()?;
    let row = loaded.row(&permanent.handle)?;
    let first = ids.iter().position(|id| id.card == row);
    let first = first.ok_or("board permanent has no first card")?;
    let over = ids[..first].iter().rev().map(|id| (*id, true));
    let under = ids[first + 1..].iter().map(|id| (*id, false));
    for (part, over) in over.chain(under) {
        merge::join(txn, ids[first], part, over, None)?;
    }
    Ok(())
}

/// CR 702.146b, 708.2, 712.10: which face of itself a card or token shows,
/// or of what a card is a copy of.
fn load_face(txn: &mut RulesTxn, loaded: &LoadedBoard, facts: Part<'_>) -> Result<(), String> {
    let card = loaded.card(facts.handle)?;
    if let Some(copied) = loaded.copied(facts.handle) {
        // CR 707.8: the one face that was up; the copy never turns over.
        let face = match facts.back_face {
            true => CardFace::Back,
            false => CardFace::Front,
        };
        let copy = copied_by(txn, card, ValuesKey::printed(copied, face))?;
        object_mut(txn, card)?.copy = Some(copy);
        return Ok(());
    }
    let back_up = facts.back_face && enters_back_up(txn.physical_definition(card)?);
    let object = object_mut(txn, card)?;
    if back_up {
        object.id.face = CardFace::Back;
    }
    // CR 701.27a: any other back is up because its permanent transformed.
    object.transforms = u32::from(facts.back_face && !back_up);
    object.face_down = match facts.face_down {
        None => None,
        Some(BoardFaceDown::Morph) => Some(FaceDown::Cast),
        Some(BoardFaceDown::Disguise) => Some(FaceDown::Disguised),
        Some(BoardFaceDown::Manifest) => Some(FaceDown::Manifested),
        Some(BoardFaceDown::Cloak) => Some(FaceDown::Cloaked),
        Some(BoardFaceDown::Unknown) => return Err("board permanent has no face-down kind".into()),
    };
    Ok(())
}

fn load_permanent(
    txn: &mut RulesTxn,
    loaded: &LoadedBoard,
    facts: &BoardPermanent,
) -> Result<(), String> {
    let card = loaded.row(&facts.handle)?;
    let host = match &facts.attached_to {
        None => None,
        Some(BoardHost::Player(player)) => Some(AttachmentHost::Player { player: *player }),
        Some(BoardHost::Permanent(host)) => Some(AttachmentHost::Object(
            battlefield_object(txn, loaded.row(host)?)?.id,
        )),
    };
    let time = txn.allocate_timestamp(None)?;
    let held = battlefield_object(txn, card)?.id;
    let shown = txn.copiable_definition(held)?;
    let bestows = shown.bestows();
    let reconfigures = attachments::prints_reconfigure(shown);
    let entered = match txn.current(held)?.copy {
        Some(_) => shown,
        None => {
            let root = txn.physical_definition(card)?;
            inspect::entered_face(root, shown, facts.back_face, facts.face_down.is_some())
        }
    };
    let answers = kept::entry_given(entered, &facts.remembered)?;
    let turn = loaded.board.turn;
    let object = object_mut(txn, card)?;
    // CR 613.7e: with no record of when it was attached, an attachment
    // keeps its own permanent's time.
    object.keyword_timestamp = Some(time);
    object.attached_to = host;
    object.attachment_timestamp = host.map(|_| time);
    // CR 702.103f: attached, it can only be bestowed.
    object.bestowed = bestows && host.is_some();
    object.reconfigured = reconfigures && host.is_some();
    if facts.entered_this_turn {
        object.battlefield_entry_turn = Some(loaded.board.turn);
        object.battlefield_entry_timestamp = Some(time);
    }
    // CR 302.6, 702.30a: held through its controller's last upkeep, or not.
    object.attack_ready = facts.ready;
    object.control_upkeeps = Some(PAST_UPKEEPS - u64::from(facts.ready));
    object.tapped = facts.tapped;
    for (link, picked) in answers {
        object.keep(link, false, turn, object.controller, picked);
    }
    object.marked_damage = facts.damage.clone();
    object.dealt_damage = facts.dealt_damage;
    object.marks = facts.marks.iter().copied().collect();
    object.suspected_at = object.marks.has(MarkName::Suspected).then_some(time);
    // The board gives the loyalty it has, not the printed one.
    object.loyalty_counters = Quantity::zero();
    load_counters(txn, card, &facts.counters)
}

/// CR 613.7c: each kind of counter has its own timestamp.
fn load_counters(
    txn: &mut RulesTxn,
    card: CardId,
    counters: &[(String, Quantity)],
) -> Result<(), String> {
    for (name, amount) in counters {
        let kind = counter_kind(name).ok_or("board counter has no kind")?;
        let time = txn.allocate_timestamp(None)?;
        object_mut(txn, card)?.add_counters(&kind, amount, time);
    }
    Ok(())
}

/// What a board says of a permanent's control and phasing.
pub(super) struct Held {
    pub id: ObjectId,
    pub owner: PlayerId,
    pub controller: PlayerId,
    pub phased_out: bool,
}

/// CR 702.26g: a phased-out permanent takes its attachments with it. The
/// export asks what this gives too.
pub(super) fn load_held(txn: &mut RulesTxn, permanents: &[Held]) -> Result<(), String> {
    for held in permanents {
        let object = object_mut(txn, held.id.card)?;
        object.default_controller = held.controller;
        object.phased_out = None;
    }
    load_default_controllers(txn, permanents)?;
    let marked = permanents.iter().filter(|held| held.phased_out);
    let marked: Vec<_> = marked.map(|held| held.id).collect();
    if marked.is_empty() {
        return Ok(());
    }
    for (id, status) in txn.phase_out_members(&marked)? {
        object_mut(txn, id.card)?.phased_out = Some(status);
    }
    // What phased out no longer explains who controls what is still here.
    load_default_controllers(txn, permanents)
}

/// A permanent its owner lost to an effect still on the board goes back when
/// that effect ends (CR 613.1b); one no effect here explains stays.
fn load_default_controllers(txn: &mut RulesTxn, permanents: &[Held]) -> Result<(), String> {
    for held in permanents {
        if held.owner == held.controller {
            continue;
        }
        let object = object_mut(txn, held.id.card)?;
        if object.phased_out.is_some() {
            continue;
        }
        object.default_controller = held.owner;
        if txn.derived_controllers()?.get(&held.id) != Some(&held.controller) {
            object_mut(txn, held.id.card)?.default_controller = held.controller;
        }
    }
    Ok(())
}

fn object_mut(txn: &mut RulesTxn, card: CardId) -> Result<&mut Object, String> {
    let object = txn.rules_mut().objects.get_mut(&card);
    object.ok_or_else(|| "board card has no object".into())
}

fn battlefield_object(txn: &RulesTxn, card: CardId) -> Result<&Object, String> {
    let object = txn.state.rules.objects.get(&card);
    object
        .filter(|object| object.zone == Zone::Battlefield)
        .ok_or_else(|| "board permanent is not on the battlefield".into())
}
