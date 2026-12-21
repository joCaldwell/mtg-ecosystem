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
            .libraries("Island", 1),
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
}

#[test]
fn unused_seats_are_skipped_until_the_one_opponent_loses() {
    let cards = catalog(&[TECTONIC_HAZARD]);
    let mut board = sent(
        Board::from_catalog(cards.clone(), "board")
            .battlefield(2, "Colossal Dreadmaw")
            .battlefield(2, "Mountain")
            .hand(2, "Tectonic Hazard")
            .libraries("Island", 3),
    );
    board.seats[1] = BoardSeat::Unused;
    board.seats[3] = BoardSeat::Unused;
    player(&mut board, 0).life = 13.into();
    let mut g = start(&cards, &board);
    let [dreadmaw, hazard] =
        ["Colossal Dreadmaw", "Tectonic Hazard"].map(|name| id(&g, &cards, 2, name));
    exec(&mut g, &format!("play {hazard} check"));
    // CR 800.4a: a seat that left is no opponent.
    check(&g, "life 0=12; life 1=40; life 3=40");
    let passes = [(); 2].map(|()| {
        let d = g.req();
        g.reply(&d, d.pass());
        d.player.0
    });
    assert_eq!(passes, [2, 0]);
    exec(&mut g, "to Attackers");
    let offered = g.req().candidates;
    let defenders = offered.iter().filter_map(|candidate| match candidate {
        Candidate::Player { player } => Some(player.0),
        _ => None,
    });
    assert_eq!(defenders.collect::<Vec<_>>(), [0]);
    exec(&mut g, &format!("atk {dreadmaw}->0"));
    g.pass_until(|g, _| g.turn().number == 7);
    assert_eq!(g.turn_owner(), PlayerId(0));
    check(&g, "life 0=6");
    g.checked_recoverable();
    g.pass_until(|g, _| g.turn().number == 8);
    let winner = g.turn_owner();
    assert_eq!(winner, PlayerId(2));
    // CR 104.2a.
    exec(&mut g, &format!("atk {dreadmaw}->0; to PostcombatMain"));
    let end = Driver::settle(&mut g, u64::MAX);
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
    for (at, name) in [(1, "Painter's Servant"), (2, "Dark Impostor")] {
        board.battlefield[at].kind = BoardPermanentKind::Card {
            oracle_id: oracle_id(&cards, name).into(),
        };
    }
    board.battlefield[3].prepared = true;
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
            (card("1"), BoardRefusalCode::RemembersChoice),
            (card("2"), BoardRefusalCode::RemembersExiledCard),
            (card("3"), BoardRefusalCode::StatusNotAllowed),
        ])
    );

    let mut board = sound.clone();
    board.monarch = Some(PlayerId(0));
    for seat in [0, 1, 3] {
        board.seats[seat] = BoardSeat::Unused;
    }
    let mut unused = vec![
        (BoardSubject::Board, BoardRefusalCode::BadReference),
        (BoardSubject::Board, BoardRefusalCode::NoOpponent),
    ];
    unused.extend(["0", "1", "2", "3"].map(|n| (card(n), BoardRefusalCode::BadReference)));
    assert_eq!(refused(&board), list(unused));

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
