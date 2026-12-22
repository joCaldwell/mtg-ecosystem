//! Filling a constructed game with its board's facts. Nothing here is an
//! event: no entry, cast or control change is recorded, so nothing triggers.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use mtg_contracts::kir::PlayAction;

/// Every seat's upkeeps before the board; CR 702.30a compares only later ones.
const PAST_UPKEEPS: u64 = 1;

pub(in crate::engine) fn load(txn: &mut RulesTxn, loaded: &LoadedBoard) -> Result<(), String> {
    let board = &loaded.board;
    for seat in (0..4).map(PlayerId) {
        match board.player(seat) {
            Some(facts) => load_player(txn, loaded, seat, facts)?,
            None => leave_unused(txn, seat),
        }
    }
    let rules = txn.rules_mut();
    rules.active = Some(board.active);
    rules.turn_owner = board.active;
    rules.priority = board.active;
    rules.turn.number = board.turn;
    rules.turn.lands_played = board.lands_played;
    rules.monarch = board.monarch;
    load_tokens(txn, loaded)?;
    // An attachment names its host by the face that host entered with.
    for permanent in &board.battlefield {
        load_face(txn, loaded.card(&permanent.handle)?, permanent)?;
    }
    for permanent in &board.battlefield {
        load_permanent(txn, loaded, permanent)?;
    }
    let held = board.battlefield.iter().map(|permanent| {
        Ok(Held {
            id: battlefield_object(txn, loaded.card(&permanent.handle)?)?.id,
            owner: permanent.owner,
            controller: permanent.controller,
            phased_out: permanent.phased_out,
        })
    });
    let held = held.collect::<Result<Vec<_>, String>>()?;
    load_held(txn, &held)?;
    for permanent in board.battlefield.iter().filter(|p| p.prepared) {
        let object = battlefield_object(txn, loaded.card(&permanent.handle)?)?;
        // CR 723.3c: phasing in makes a new copy.
        if object.phased_out.is_none() {
            let id = object.id;
            crate::engine::tokens::create_prepare_copy(txn, id)?;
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

/// CR 800.4a, 800.4k: an unused seat left before the game began, so its
/// departure is no event of this one.
fn leave_unused(txn: &mut RulesTxn, seat: PlayerId) {
    let player = &mut txn.rules_mut().players[usize::from(seat.0)];
    player.status = PlayerStatus::Left;
    player.last_known = Some(PlayerLastKnown::without_cards(player));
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
    player.poison_counters = facts.poison.clone();
    player.energy_counters = facts.energy.clone();
    player.temptations = facts.ring_temptations.clone();
    player.upkeeps = PAST_UPKEEPS;
    player.mana = facts.mana.clone();
    player.mana.retain(|_, amount| some(amount));
    if facts.citys_blessing {
        rules.citys_blessing.insert(seat);
    }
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
    if some(&facts.ring_temptations) {
        txn.grant_ring(seat)?;
    }
    // CR 613.7e: a card whose static works in its graveyard has a timestamp.
    for card in &facts.graveyard {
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
        // The permissions a resolving Adventure and foretelling give.
        let permission = |designation, action, after_turn| ExilePermission {
            player: seat,
            designation,
            action,
            after_turn,
        };
        let object = object_mut(txn, card)?;
        match facts.exiled {
            Some(BoardExile::OnAdventure { by }) => {
                object.exile_permission = Some(ExilePermission {
                    player: by.unwrap_or(seat),
                    ..permission(ExileDesignation::Adventure, PlayAction::Play, None)
                });
            }
            // CR 702.143a: castable once the turn it was foretold is over.
            Some(BoardExile::Foretold { this_turn }) => {
                let foretold = turn - u64::from(!this_turn);
                object.exiled_face_down = Some(FaceDownExile::seen_by(seat));
                object.exile_permission = Some(permission(
                    ExileDesignation::Foretold,
                    PlayAction::Cast,
                    Some(foretold),
                ));
            }
            Some(BoardExile::FaceUp | BoardExile::FaceDown) | None => {}
        }
    }
    Ok(())
}

/// CR 111.1: the board's tokens exist already; none is being created.
fn load_tokens(txn: &mut RulesTxn, loaded: &LoadedBoard) -> Result<(), String> {
    for token in &loaded.tokens {
        let id = token.identity.source;
        txn.insert_token_definition(id.card, token.owner, token.identity.clone());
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

/// CR 702.146b, 708.2, 712.10: which face of its card a permanent shows.
fn load_face(txn: &mut RulesTxn, card: CardId, facts: &BoardPermanent) -> Result<(), String> {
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
    let card = loaded.card(&facts.handle)?;
    let host = match &facts.attached_to {
        None => None,
        Some(BoardHost::Player(player)) => Some(AttachmentHost::Player { player: *player }),
        Some(BoardHost::Permanent(host)) => Some(AttachmentHost::Object(
            battlefield_object(txn, loaded.card(host)?)?.id,
        )),
    };
    let time = txn.allocate_timestamp(None)?;
    let object = object_mut(txn, card)?;
    // CR 613.7e: with no record of when it was attached, an attachment
    // keeps its own permanent's time.
    object.keyword_timestamp = Some(time);
    object.attached_to = host;
    object.attachment_timestamp = host.map(|_| time);
    if facts.entered_this_turn {
        object.battlefield_entry_turn = Some(loaded.board.turn);
        object.battlefield_entry_timestamp = Some(time);
    }
    // CR 302.6, 702.30a: held through its controller's last upkeep, or not.
    object.attack_ready = facts.ready;
    object.control_upkeeps = Some(PAST_UPKEEPS - u64::from(facts.ready));
    object.tapped = facts.tapped;
    object.entry_selection = facts.remembered.clone();
    object.marked_damage = facts.damage.clone();
    let mut goaders = facts.goaded_by.clone();
    goaders.sort_unstable();
    let mut unlocked: Vec<_> = facts.unlocked.iter().map(|&half| half.into()).collect();
    unlocked.sort_unstable();
    object.designations = ObjectDesignations {
        // CR 716.2d: level one is the absence of a level.
        class_level: facts.class_level.filter(|level| *level > 1),
        monstrous: facts.monstrous == Some(true),
        prepared: facts.prepared,
        ring_bearer: facts.ring_bearer,
        goaders,
        unlocked,
    };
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
