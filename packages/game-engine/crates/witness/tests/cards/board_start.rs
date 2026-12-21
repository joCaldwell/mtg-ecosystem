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
const DARK_IMPOSTOR: &str = record!(witness_only "96e25887-e556-423a-8a69-0cd148216f6a");
const PAINTERS_SERVANT: &str = record!("baf93873-35e6-4bf2-bdcc-78a5206422fb");
const ULVENWALD_CAPTIVE: &str = record!("0272ca81-e727-4f4b-b06e-072d70bb5558");
const BELOVED_BEGGAR: &str = record!("74c9cc13-c03f-4322-82af-b7bce1f2a0d8");
const PATHWAY: &str = record!("1c633e02-95ef-445e-b4e0-fbfbc5ed9cc9");
const THELONITE_HERMIT: &str = record!("69d2e5f3-2f4d-4a36-bcd5-181164ecd894");
const NERVOUS_GARDENER: &str = record!("15dca6a7-8367-4b86-a86c-e44f10fb3c53");
const BRAZEN_BORROWER: &str = record!("c7b044c3-3cfa-407e-bf20-2875e8e04b7b");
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
    let seats = [0, 1, 2, 3].map(|seat| player(&mut board.clone(), seat).clone());
    let mut named: BTreeSet<String> = (seats.iter())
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
fn a_back_a_face_down_card_and_an_exiled_card_play_on() {
    let cards = catalog(&[
        ULVENWALD_CAPTIVE,
        BELOVED_BEGGAR,
        PATHWAY,
        THELONITE_HERMIT,
        NERVOUS_GARDENER,
        BRAZEN_BORROWER,
        DEMON_BOLT,
    ]);
    let names = [
        "Ulvenwald Captive",
        "Beloved Beggar",
        "Brightclimb Pathway",
        "Thelonite Hermit",
        "Nervous Gardener",
        "Grizzly Bears",
        "Sol Ring",
        "Mountain",
    ];
    let built = Board::from_catalog(cards.clone(), "board");
    let mut board = sent(
        (names.iter())
            .fold(built, |built, name| built.battlefield(2, name))
            .card("Brazen Borrower", 2, 2, Zone::Exile)
            .card("Demon Bolt", 2, 2, Zone::Exile)
            .libraries("Island", 2),
    );
    for back in &mut board.battlefield[..3] {
        back.back_face = true;
    }
    let kinds = [
        BoardFaceDown::Morph,
        BoardFaceDown::Disguise,
        BoardFaceDown::Manifest,
        BoardFaceDown::Cloak,
    ];
    for (down, kind) in board.battlefield[3..].iter_mut().zip(kinds) {
        down.face_down = Some(kind);
    }
    let owner = player(&mut board, 2);
    owner.exile[0].exiled = Some(BoardExile::OnAdventure);
    owner.exile[1].exiled = Some(BoardExile::Foretold { this_turn: false });
    owner.mana = [(Color::G, 5.into()), (Color::U, 2.into())].into();

    let bolt = |g: &Game| id(g, &cards, 2, "Demon Bolt");
    let foretold_before = start(&cards, &board);
    check(
        &foretold_before,
        &format!("can_cast {}=y", bolt(&foretold_before)),
    );
    player(&mut board, 2).exile[1].exiled = Some(BoardExile::Foretold { this_turn: true });
    let mut g = start(&cards, &board);
    let bolt = bolt(&g);
    let [captive, beggar, pathway, hermit, gardener, bears, ring, _] =
        names.map(|name| id(&g, &cards, 2, name));
    let borrower = id(&g, &cards, 2, "Brazen Borrower");
    check(
        &g,
        &format!(
            "pt {captive}=4/6; pt {beggar}=4/4; has_kw {beggar}=flying; can_cast {borrower}=y; can_cast {bolt}=n; can_face_up {gardener}=y; pt {bears}=2/2; can_face_up {bears}=n; can_face_up_cost {bears}=y; pt {ring}=2/2; can_face_up_cost {ring}=n"
        ),
    );
    let warded = g.observe_seat(1).view.objects;
    let warded = warded.iter().filter(|o| o.face_down_abilities.len() == 1);
    assert_eq!(warded.count(), 2);
    exec(
        &mut g,
        &format!(
            "mana {pathway}; req; chk mana 2=B:1,G:5,U:2; face_up {hermit}; finish; settle_stack; chk tok 2=4; to_turn 2; chk can_cast {bolt}=y"
        ),
    );
    g.checked_recoverable();
}

#[test]
fn a_phased_out_host_returns_with_its_aura() {
    let cards = catalog(&[MIND_CONTROL, NATURALIZE]);
    let mut board = sent(
        Board::from_catalog(cards.clone(), "board")
            .card("Grizzly Bears", 0, 2, Zone::Battlefield)
            .battlefield(2, "Mind Control")
            .battlefield_n(2, "Forest", 2)
            .hand(2, "Naturalize")
            .libraries("Island", 2),
    );
    board.battlefield[0].phased_out = true;
    board.battlefield[1].attached_to = host("0");
    let mut g = start(&cards, &board);
    let bears = id(&g, &cards, 0, "Grizzly Bears");
    let [aura, naturalize] = ["Mind Control", "Naturalize"].map(|name| id(&g, &cards, 2, name));
    check(&g, &format!("phased {bears}=y; phased {aura}=y"));
    g.checked_recoverable();
    exec(
        &mut g,
        &format!(
            "to_turn 2; chk phased {bears}=n; chk attach {aura}={bears}; chk ctrl {bears}=2; play {naturalize} t={aura} check; chk ctrl {bears}=0"
        ),
    );

    board.battlefield[0].controller = PlayerId(0);
    let refusals = vec![BoardRefusal {
        at: BoardSubject::Card(BoardHandle("0".into())),
        code: BoardRefusalCode::ControllerMismatch,
    }];
    assert_eq!(
        admit(&cards, &board).err(),
        Some(BoardAdmissionError::Refused { refusals })
    );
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

    let not_theirs: [fn(&mut BoardStart); 7] = [
        |b| b.battlefield[0].back_face = true,
        |b| b.battlefield[0].face_down = Some(BoardFaceDown::Morph),
        |b| b.battlefield[0].face_down = Some(BoardFaceDown::Disguise),
        |b| b.battlefield[0].ring_bearer = true,
        |b| player(b, 0).exile[0].exiled = Some(BoardExile::OnAdventure),
        |b| player(b, 0).exile[0].exiled = Some(BoardExile::Foretold { this_turn: true }),
        |b| player(b, 0).ring_temptations = 1.into(),
    ];
    for (row, change) in not_theirs.into_iter().enumerate() {
        let mut board = sound.clone();
        change(&mut board);
        let refusals = refused(&board);
        assert!(!refusals.is_empty(), "row {row}");
        for refusal in refusals {
            assert_eq!(
                refusal.code,
                BoardRefusalCode::StatusNotAllowed,
                "row {row}"
            );
        }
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
