//! Starting a Commander game from a board set up by hand.
//! CR 302.6, 508.1a, 613.7, 702.30a, 704.3, 903.8.
use mtg_core::testkit::*;
use mtg_witness::{catalog, check, exec, record};
use std::collections::BTreeSet;

const SWIFTFOOT_BOOTS: &str = record!("c8b143ad-43ec-4e0d-a440-e348daa31391");
const MOGG_WAR_MARSHAL: &str = record!("7b8f4879-578e-40e4-863a-41d0c32c6bdd");
const HUMILITY: &str = record!("ed7bdb3e-5c51-4547-9266-76a791e0b2b0");
const ENSOUL_ARTIFACT: &str = record!("02628058-c9d8-4265-afd1-3fb697ec89f7");
const MIND_CONTROL: &str = record!("5912546a-acc2-448c-b042-64bdac5ec129");
const NATURALIZE: &str = record!("bdb3ca68-ec1f-4e16-81cc-d23f8f52c728");
const TECTONIC_HAZARD: &str = record!("9097243a-39fa-4e18-8316-c0e57699c783");
const DARK_IMPOSTOR: &str = record!(witness_only "96e25887-e556-423a-8a69-0cd148216f6a");
const PAINTERS_SERVANT: &str = record!("baf93873-35e6-4bf2-bdcc-78a5206422fb");
const CAPTIVE: &str = record!("0272ca81-e727-4f4b-b06e-072d70bb5558");
const PATHWAY: &str = record!("1c633e02-95ef-445e-b4e0-fbfbc5ed9cc9");
const HERMIT: &str = record!("69d2e5f3-2f4d-4a36-bcd5-181164ecd894");
const GARDENER: &str = record!("15dca6a7-8367-4b86-a86c-e44f10fb3c53");
const BORROWER: &str = record!("c7b044c3-3cfa-407e-bf20-2875e8e04b7b");
const HERON: &str = record!("1cadb1e1-19b6-4ce5-8eb5-7851cec7dfa3");
const OX: &str = record!("19b4cf0b-e1e4-4e50-80bc-673bc6ef8bb8");
const DEMON_BOLT: &str = record!("6e786f0b-e2cb-40ee-96bc-81945a0b35a3");

/// A builder's cards as a host sends them, each handle the card's own index:
/// ready permanents, 40 life, turn 6 of seat 2.
fn sent(built: Board) -> BoardStart {
    let config = built.config;
    let handle = |id: CardId| BoardHandle(id.0.to_string());
    let seat = |owner: PlayerId| {
        let list = |zone: Zone| {
            let cards = config
                .cards
                .iter()
                .filter(|c| c.owner == owner && c.zone == zone);
            let row = |card: &CardSetup| BoardCard {
                handle: handle(card.id),
                oracle_id: card.oracle_id.clone(),
                counters: vec![],
                exiled: None,
                unexplained: vec![],
            };
            cards.map(row).collect::<Vec<_>>()
        };
        let command = list(Zone::Command { owner });
        BoardSeat::Playing(Box::new(BoardPlayer {
            life: 40.into(),
            starting_life: 40.into(),
            poison: 0.into(),
            energy: 0.into(),
            mana: Default::default(),
            citys_blessing: false,
            ring_temptations: 0.into(),
            commanders: (command.iter())
                .map(|card| BoardCommander {
                    card: card.handle.clone(),
                    casts: 0.into(),
                    damage: Default::default(),
                })
                .collect(),
            hand: list(Zone::Hand { owner }),
            library: list(Zone::Library { owner }),
            graveyard: list(Zone::Graveyard { owner }),
            exile: list(Zone::Exile),
            command,
            unexplained: vec![],
        }))
    };
    let on_battlefield = config.cards.iter().filter(|c| c.zone == Zone::Battlefield);
    let battlefield = on_battlefield.map(|card| BoardPermanent {
        handle: handle(card.id),
        kind: BoardPermanentKind::Card {
            oracle_id: card.oracle_id.clone(),
        },
        owner: card.owner,
        controller: card.controller,
        entered_this_turn: false,
        ready: true,
        tapped: false,
        damage: 0.into(),
        counters: vec![],
        attached_to: None,
        class_level: None,
        unlocked: vec![],
        prepared: false,
        monstrous: Some(false),
        goaded_by: vec![],
        back_face: false,
        face_down: None,
        phased_out: false,
        ring_bearer: false,
        unexplained: vec![],
    });
    BoardStart {
        seats: [0, 1, 2, 3].map(|n| seat(PlayerId(n))),
        active: PlayerId(2),
        turn: 6,
        step: config.initial.turn_step,
        lands_played: 0,
        monarch: None,
        battlefield: battlefield.collect(),
        unexplained: vec![],
    }
}

fn player(board: &mut BoardStart, seat: usize) -> &mut BoardPlayer {
    match &mut board.seats[seat] {
        BoardSeat::Playing(player) => player,
        BoardSeat::Unused => panic!("seat {seat} is unused"),
    }
}

fn host(card: &str) -> Option<BoardHost> {
    Some(BoardHost::Permanent(BoardHandle(card.into())))
}

/// Admit `board` with the cards of `from` it names.
fn admit(from: &Catalog, board: &BoardStart) -> Result<Prepared, BoardAdmissionError> {
    let playing = board.seats.iter().filter_map(|seat| match seat {
        BoardSeat::Playing(player) => Some(player),
        BoardSeat::Unused => None,
    });
    let mut named: BTreeSet<String> = playing
        .flat_map(|p| [&p.hand, &p.library, &p.graveyard, &p.exile, &p.command])
        .flat_map(|cards| cards.iter().map(|card| card.oracle_id.clone()))
        .collect();
    named.extend(board.battlefield.iter().filter_map(|p| match &p.kind {
        BoardPermanentKind::Card { oracle_id } => Some(oracle_id.clone()),
        _ => None,
    }));
    let mut cards = from.clone();
    cards.definitions.retain(|d| named.contains(&d.oracle_id));
    Prepared::admit_board(cards, board.clone(), [7; 32])
}

#[track_caller]
fn start(from: &Catalog, board: &BoardStart) -> Game {
    let mut game = Game::with_trace(admit(from, board).unwrap(), TraceMode::Detailed);
    let first = game.req();
    assert_eq!(first.reason, Reason::Priority);
    assert_eq!(first.player, board.active);
    game
}

/// The id of `seat`'s only card called `name`.
#[track_caller]
fn id(game: &Game, cards: &Catalog, seat: u8, name: &str) -> u32 {
    let wanted = oracle_id(cards, name);
    let owned = game
        .config()
        .cards
        .iter()
        .filter(|c| c.owner == PlayerId(seat));
    let found: Vec<_> = owned.filter(|c| c.oracle_id == wanted).collect();
    assert_eq!(found.len(), 1, "{name}");
    found[0].id.0
}

#[test]
fn a_second_main_phase_starts_as_the_board_says() {
    let cards = catalog(&[SWIFTFOOT_BOOTS, MOGG_WAR_MARSHAL]);
    let mut board = sent(
        Board::from_catalog(cards.clone(), "board")
            .step(TurnStep::PostcombatMain)
            .battlefield(2, "Grizzly Bears")
            .battlefield(2, "Swiftfoot Boots")
            .battlefield_n(2, "Plains", 3)
            .battlefield(0, "Soul's Attendant")
            .battlefield(3, "Mogg War Marshal")
            .hand(2, "Forest")
            .card(
                "Isamaru, Hound of Konda",
                2,
                2,
                Zone::Command { owner: PlayerId(2) },
            )
            .libraries("Island", 3),
    );
    board.lands_played = 1;
    let bears = &mut board.battlefield[0];
    bears.damage = 2.into();
    bears.counters = vec![("+1/+1".into(), 1.into())];
    board.battlefield[1].attached_to = host("0");
    board.battlefield[2].tapped = true;
    let caster = player(&mut board, 2);
    caster.mana.insert(Color::W, 1.into());
    caster.commanders[0].casts = 1.into();

    let mut g = start(&cards, &board);
    let [bears, boots, forest, isamaru] = [
        "Grizzly Bears",
        "Swiftfoot Boots",
        "Forest",
        "Isamaru, Hound of Konda",
    ]
    .map(|name| id(&g, &cards, 2, name));
    let tapped = |g: &Game| {
        let objects = g.state.rules.objects.values();
        objects
            .filter(|o| o.zone == Zone::Battlefield && o.tapped)
            .count()
    };
    assert_eq!(tapped(&g), 1);
    check(
        &g,
        &format!(
            "turn=6; step=PostcombatMain; stack=0; life 0=40; mana 2=W:1; pt {bears}=3/3; dmg {bears}=2; attach {boots}={bears}; has_kw {bears}=Hexproof; can_land {forest}=n; can_cast {isamaru}=y"
        ),
    );
    // CR 903.8: {W} and {2} more, from the pool and both untapped Plains.
    // Only this real entry triggers the Attendant.
    g.play_spell(isamaru).to_priority();
    g.resolve_with(|_, d| d.pick_one(&Candidate::Flag { flag: Flag::Accept }).unwrap());
    assert_eq!(tapped(&g), 3);
    check(&g, &format!("zone {isamaru}=B; mana 2=-; life 0=41"));
    // CR 702.30a: the Marshal was already there, so its upkeep asks nothing.
    let marshal = id(&g, &cards, 3, "Mogg War Marshal");
    g.pass_until(|g, _| g.turn().step == TurnStep::PrecombatMain);
    check(
        &g,
        &format!("turn=7; zone {marshal}=B; dmg {bears}=0; pt {bears}=3/3; hand 3=1"),
    );
    g.checked_recoverable();
}

#[test]
fn the_later_of_two_effects_wins() {
    let cards = catalog(&[HUMILITY, ENSOUL_ARTIFACT]);
    for (humility_last, size) in [(false, "5/5"), (true, "1/1")] {
        let mut board = sent(
            Board::from_catalog(cards.clone(), "board")
                .battlefield(2, "Sol Ring")
                .battlefield(2, "Humility")
                .battlefield(2, "Ensoul Artifact")
                .libraries("Island", 1),
        );
        board.battlefield[2].attached_to = host("0");
        if humility_last {
            board.battlefield.swap(1, 2);
        }
        let g = start(&cards, &board);
        check(&g, &format!("pt {}={size}", id(&g, &cards, 2, "Sol Ring")));
    }
}

#[test]
fn a_stolen_creature_waits_to_attack_and_goes_home() {
    let cards = catalog(&[MIND_CONTROL, NATURALIZE]);
    let mut board = sent(
        Board::from_catalog(cards.clone(), "board")
            .card("Grizzly Bears", 0, 2, Zone::Battlefield)
            .battlefield(2, "Mind Control")
            .battlefield(2, "Colossal Dreadmaw")
            .battlefield_n(2, "Forest", 2)
            .hand(2, "Naturalize")
            .libraries("Island", 2),
    );
    board.battlefield[0].ready = false;
    board.battlefield[1].attached_to = host("0");
    let mut g = start(&cards, &board);
    let bears = id(&g, &cards, 0, "Grizzly Bears");
    let [aura, dreadmaw, naturalize] =
        ["Mind Control", "Colossal Dreadmaw", "Naturalize"].map(|name| id(&g, &cards, 2, name));
    exec(&mut g, "to Attackers");
    let attack = g.req();
    let offered = |card| {
        let object = g.obj(card);
        attack.index(&Candidate::Object { object }).is_some()
    };
    assert_eq!((offered(bears), offered(dreadmaw)), (false, true));
    exec(
        &mut g,
        &format!(
            "atk -; to PostcombatMain; chk ctrl {bears}=2; play {naturalize} t={aura} check; chk ctrl {bears}=0"
        ),
    );
    // CR 702.26g: phased out, it takes the Aura along and brings it back.
    board.battlefield[0].phased_out = true;
    let mut g = start(&cards, &board);
    g.checked_recoverable();
    let script = format!(
        "chk phased {bears}=y; chk phased {aura}=y; to_turn 2; chk attach {aura}={bears}; chk ctrl {bears}=2; play {naturalize} t={aura} check; chk ctrl {bears}=0"
    );
    exec(&mut g, &script);
    board.battlefield[0].controller = PlayerId(0);
    let opened = admit(&cards, &board);
    assert!(matches!(opened, Err(BoardAdmissionError::Refused { .. })));
}

#[test]
fn a_back_a_face_down_card_and_an_exiled_card_play_on() {
    let cards = catalog(&[BORROWER, DEMON_BOLT, CAPTIVE, PATHWAY, HERMIT, GARDENER]);
    let names = "Brazen Borrower,Demon Bolt,Ulvenwald Captive,Brightclimb Pathway,Thelonite Hermit,Nervous Gardener,Grizzly Bears,Sol Ring,Mountain";
    let mut built = Board::from_catalog(cards.clone(), "board").libraries("Island", 2);
    for (at, name) in names.split(',').enumerate() {
        let zone = [Zone::Exile, Zone::Battlefield][usize::from(at > 1)];
        built = built.card(name, 2, 2, zone);
    }
    let mut board = sent(built);
    board.battlefield[0].back_face = true;
    board.battlefield[1].back_face = true;
    use BoardFaceDown::*;
    for (at, kind) in [(2, Morph), (3, Disguise), (4, Manifest), (5, Cloak)] {
        board.battlefield[at].face_down = Some(kind);
    }
    let owner = player(&mut board, 2);
    owner.mana = [(Color::G, 5.into()), (Color::U, 2.into())].into();
    owner.exile[0].exiled = Some(BoardExile::OnAdventure);
    for (this_turn, castable) in [(false, "y"), (true, "n")] {
        player(&mut board, 2).exile[1].exiled = Some(BoardExile::Foretold { this_turn });
        let mut g = start(&cards, &board);
        let script = names.split(',').enumerate().fold(
            format!("chk pt #2=4/6; chk can_cast #0=y; chk can_cast #1={castable}; chk can_face_up #5=y; chk can_face_up_cost #6=y; chk pt #7=2/2; chk can_face_up_cost #7=n; mana #3; req; chk mana 2=B:1,G:5,U:2; face_up #4; finish; settle_stack; chk tok 2=4; to_turn 2; chk can_cast #1=y"),
            |script, (at, name)| script.replace(&format!("#{at}"), &id(&g, &cards, 2, name).to_string()),
        );
        exec(&mut g, &script);
        g.checked_recoverable();
    }
}

/// CR 701.54: the Ring a board gives works as one a card gave.
#[test]
fn the_ring_and_its_bearer_play_on() {
    let cards = catalog(&[HERON, OX, super::ring::ESCAPE]);
    let mut board = sent(
        Board::from_catalog(cards.clone(), "board")
            .battlefield(3, "Grizzly Bears")
            .battlefield(0, "Sol Ring")
            .battlefield(2, "Yoked Ox")
            .battlefield(2, "Colossal Dreadmaw")
            .hand(2, "Dreamtail Heron")
            .hand(2, "Birthday Escape")
            .libraries("Forest", 4),
    );
    for (seat, count) in [(3, 3), (2, 1), (0, 4)] {
        player(&mut board, seat).ring_temptations = count.into();
    }
    board.battlefield[0].ring_bearer = true;
    // CR 701.54b, 702.26d: a bearer needs no creature type and can be
    // phased out.
    board.battlefield[1].ring_bearer = true;
    board.battlefield[1].phased_out = true;
    player(&mut board, 2).mana = [(Color::U, 5.into())].into();
    let mut g = start(&cards, &board);
    g.checked_recoverable();
    let bears = id(&g, &cards, 3, "Grizzly Bears");
    let [ox, dreadmaw, heron, escape] = [
        "Yoked Ox",
        "Colossal Dreadmaw",
        "Dreamtail Heron",
        "Birthday Escape",
    ]
    .map(|name| id(&g, &cards, 2, name));
    exec(
        &mut g,
        &format!("cast {escape}; finish; choice; recover; pickc {dreadmaw}; settle"),
    );
    let v = g.observe_seat(1).view;
    assert_eq!(v.players[2].temptations, 2.into());
    let rings: Vec<_> = (v.emblems.iter())
        .map(|e| (e.owner.0, e.creator.as_deref(), e.abilities.len()))
        .collect();
    assert_eq!(rings, [(0, None, 4), (2, None, 2), (3, None, 3)]);
    // The Heron goes under the Ox: one 0/4 blocker of two cards.
    exec(
        &mut g,
        &format!(
            "cast {heron}; add_cost mutate; t {ox}; finish; choice; inst 1; settle_order; chk pt {ox}=0/4; \
             to_turn 3; atk {bears}->2; choice; pick 0; settle; chk hand 3=1; chk gy 3=1"
        ),
    );
    assert!(!g.can_block(g.obj(dreadmaw), g.obj(bears)));
    exec(
        &mut g,
        &format!(
            "blk {ox}->{bears}; settle; recover; chk zone {ox}=B; choice; order 0,1; to Main2; chk zone {ox}=G2; chk zone {heron}=G2; chk zone {bears}=B; recover"
        ),
    );
}

#[test]
fn unused_seats_are_skipped_until_the_one_opponent_loses() {
    let cards = catalog(&[TECTONIC_HAZARD]);
    let mut built = Board::from_catalog(cards.clone(), "board").libraries("Island", 3);
    built = built.battlefield(2, "Colossal Dreadmaw");
    built = built.battlefield(2, "Mountain").hand(2, "Tectonic Hazard");
    let mut board = sent(built);
    [board.seats[1], board.seats[3]] = [BoardSeat::Unused, BoardSeat::Unused];
    player(&mut board, 0).life = 13.into();
    let mut g = start(&cards, &board);
    let [dreadmaw, hazard] =
        ["Colossal Dreadmaw", "Tectonic Hazard"].map(|name| id(&g, &cards, 2, name));
    // CR 800.4a: a seat that left is no opponent, defends nothing, is never asked.
    exec(&mut g, &format!("play {hazard} check; to Attackers"));
    check(&g, "life 0=12; life 1=40; life 3=40");
    let offered = g.req().candidates;
    let defenders = (offered.iter()).filter(|c| matches!(c, Candidate::Player { .. }));
    assert_eq!(defenders.count(), 1);
    exec(&mut g, &format!("atk {dreadmaw}->0"));
    g.pass_until(|g, d| {
        assert!([0, 2].contains(&d.player.0));
        g.turn().number == 7
    });
    g.checked_recoverable();
    // CR 104.2a.
    exec(&mut g, &format!("to_turn 2; atk {dreadmaw}->0; to End"));
    let (end, winner) = (Driver::settle(&mut g, u64::MAX), PlayerId(2));
    assert_eq!(end, Advance::Finished { winner });
}

#[test]
fn every_fault_is_listed_then_what_the_first_check_would_do() {
    let cards = catalog(&[DARK_IMPOSTOR, PAINTERS_SERVANT]);
    let sound = sent(
        Board::from_catalog(cards.clone(), "board")
            .battlefield(0, "Grizzly Bears")
            .battlefield_n(1, "Isamaru, Hound of Konda", 2)
            .battlefield(3, "Sol Ring")
            .card("Grizzly Bears", 0, 0, Zone::Exile)
            .libraries("Island", 1),
    );
    let refused = |board: &BoardStart| match admit(&cards, board) {
        Err(BoardAdmissionError::Refused { refusals }) => refusals,
        Err(error) => panic!("{error}"),
        Ok(_) => panic!("admitted"),
    };
    let card = |handle: &str| BoardSubject::Card(BoardHandle(handle.into()));
    let list = |rows: Vec<(BoardSubject, BoardRefusalCode)>| {
        rows.into_iter()
            .map(|(at, code)| BoardRefusal { at, code })
            .collect::<Vec<_>>()
    };

    let mut board = sound.clone();
    board.step = TurnStep::Upkeep;
    let fact = UnexplainedFact::Initiative;
    player(&mut board, 0).exile[0].counters = vec![("loyalty".into(), 1.into())];
    player(&mut board, 1).unexplained.push(fact);
    board.battlefield[0].counters = vec![("generic".into(), 1.into())];
    board.battlefield[0].prepared = true;
    for (at, name) in [(1, "Painter's Servant"), (2, "Dark Impostor")] {
        board.battlefield[at].kind = BoardPermanentKind::Card {
            oracle_id: oracle_id(&cards, name).into(),
        };
    }
    board.battlefield[3].prepared = true;
    // CR 731.2: never loaded as its top card alone.
    let merged = UnexplainedFact::MergedCards;
    board.battlefield[3].unexplained.push(merged);
    assert_eq!(
        refused(&board),
        list(vec![
            (BoardSubject::Board, BoardRefusalCode::NotMainPhase),
            (card("4"), BoardRefusalCode::StatusNotAllowed),
            (
                BoardSubject::Player(PlayerId(1)),
                BoardRefusalCode::Unexplained { fact }
            ),
            (
                card("0"),
                BoardRefusalCode::CounterUnknown {
                    name: "generic".into()
                }
            ),
            (card("0"), BoardRefusalCode::StatusNotAllowed),
            (card("1"), BoardRefusalCode::RemembersChoice),
            (card("2"), BoardRefusalCode::RemembersExiledCard),
            (card("3"), BoardRefusalCode::Unexplained { fact: merged }),
            (card("3"), BoardRefusalCode::StatusNotAllowed),
        ])
    );

    // CR 701.54a: seat 1 has two bearers, seat 0 one it was never tempted for.
    let mut board = sound.clone();
    player(&mut board, 1).ring_temptations = 1.into();
    for at in 0..3 {
        board.battlefield[at].ring_bearer = true;
    }
    let rows = ["0", "2"].map(|at| (card(at), BoardRefusalCode::BadValue));
    assert_eq!(refused(&board), list(rows.into()));

    let mut board = sound.clone();
    board.seats[..3].fill(BoardSeat::Unused);
    let bad = |at| (at, BoardRefusalCode::BadReference);
    let alone = (BoardSubject::Board, BoardRefusalCode::NoOpponent);
    let [a, b, c] = ["0", "1", "2"].map(|n| bad(card(n)));
    let rows = vec![bad(BoardSubject::Board), alone, a, b, c];
    assert_eq!(refused(&board), list(rows));

    for (back_face, face_down) in [(true, None), (false, Some(BoardFaceDown::Disguise))] {
        let mut board = sound.clone();
        let at = &mut board.battlefield[0];
        (at.back_face, at.face_down) = (back_face, face_down);
        let row = (card("0"), BoardRefusalCode::StatusNotAllowed);
        assert_eq!(refused(&board), list(vec![row]));
    }

    let mut board = sound;
    board.battlefield[0].damage = 2.into();
    let with = vec![BoardHandle("2".into())];
    assert_eq!(
        refused(&board),
        list(vec![
            (card("1"), BoardRefusalCode::SameLegend { with }),
            (
                card("0"),
                BoardRefusalCode::WouldDie {
                    reason: CreatureLossReason::LethalDamage
                }
            ),
        ])
    );
}
