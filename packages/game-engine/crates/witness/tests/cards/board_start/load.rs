//! Board-start admission, state initialization, refusal codes and remembered choices.

use super::{
    BORROWER, CAPTIVE, CLONE, DEMON_BOLT, DJINN, DREGSCAPE_ZOMBIE, ENSOUL_ARTIFACT, ESSENCE_WARDEN,
    FLESH_CARVER, GARDENER, HERMIT, HERON, HOSTAGE_TAKER, HUMILITY, ISOCHRON_SCEPTER, MASTER_THIEF,
    MIND_CONTROL, MOGG_WAR_MARSHAL, NATURALIZE, OBLIVION_RING, OUTPOST_SIEGE, OX, PATHWAY,
    RAPACIOUS_DRAGON, SPIKED_CORRIDOR, SWIFTFOOT_BOOTS, THRIVING_GROVE, TIGER, VANQUISHERS_BANNER,
    add_token, admit, card, copy_of, dropped, exiled, exported, host, id, loaded_as_sent, on_board,
    player, refused, run, sent, start,
};
use BoardRefusalCode::*;
use mtg_core::testkit::*;
use mtg_witness::{catalog, check, exec};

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

fn paired(other: &str) -> BoardLink {
    BoardLink {
        kind: BoardLinkKind::Paired,
        other: BoardHandle(other.into()),
    }
}

/// CR 734.1: reversing just the sacrifice would leave the pair broken.
#[test]
fn a_mana_payment_that_breaks_a_pair_stands() {
    let cantor = mtg_witness::record!("24472823-d33c-4d96-add1-233116f6f4f7");
    let (cards, mut board) = on_board(
        &[cantor, super::MURDER],
        "2B Wild Cantor; 2B Grizzly Bears; 2H Murder; libs Island*2",
    );
    board.battlefield[0].links.push(paired("1"));
    let mut g = start(&cards, &board);
    run(
        &mut g,
        &cards,
        "cast [Murder]; t [Grizzly Bears]; mana [Wild Cantor]; col B; restore; finish_undo; chk zone [Murder]=H2; chk zone [Wild Cantor]=G2; chk mana 2=B:1; recover",
    );
    assert!(g.observe_seat(2).view.links.is_empty());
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
    board.battlefield[0].links.push(paired("2"));
    let mut g = start(&cards, &board);
    assert_eq!(
        g.observe_seat(0).view.links[0].kind,
        VisibleLinkKind::Paired
    );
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
    assert!(g.observe_seat(0).view.links.is_empty());
    board.battlefield[0].links.clear();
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
    owner.exile[0].exiled = Some(BoardExile::OnAdventure { by: None });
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

/// CR 702.170d, 702.185b: a plotted and a warped card keep the turn they wait for.
#[test]
fn a_card_exiled_to_be_cast_plays_on() {
    let places = "2E Djinn of Fool's Fall; 2E Red Tiger Mechan; 2B Mountain*4; libs Island*2";
    let (cards, mut board) = on_board(&[DJINN, TIGER], places);
    for (this_turn, castable) in [(false, "y"), (true, "n")] {
        let exile = &mut player(&mut board, 2).exile;
        exile[0].exiled = Some(BoardExile::Plotted { this_turn });
        exile[1].exiled = Some(BoardExile::Warped { this_turn });
        let mut g = start(&cards, &board);
        assert_eq!(exported(&g).board, board);
        let [djinn, tiger] =
            ["Djinn of Fool's Fall", "Red Tiger Mechan"].map(|name| id(&g, &cards, 2, name));
        let script =
            format!("req; chk can_cast {djinn}={castable}; chk can_cast {tiger}={castable}");
        exec(&mut g, &script);
        g.checked_recoverable();
    }
}

/// CR 701.54: the Ring a board gives works as one a card gave.
#[test]
fn the_ring_and_its_bearer_play_on() {
    let cards = catalog(&[HERON, OX, crate::ring::ESCAPE]);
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
    board.battlefield[0]
        .marks
        .give(Mark::flag(MarkName::RingBearer));
    // CR 701.54b, 702.26d: a bearer needs no creature type and can be
    // phased out.
    board.battlefield[1]
        .marks
        .give(Mark::flag(MarkName::RingBearer));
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
fn tokens_load_with_what_their_facts_say_and_nothing_enters() {
    const DIES: &str = "When this token dies, it deals 1 damage to any target.";
    let raws = [
        SPIKED_CORRIDOR,
        FLESH_CARVER,
        RAPACIOUS_DRAGON,
        ESSENCE_WARDEN,
    ];
    let places =
        "2B Essence Warden; 2B Mountain*3; 2H Spiked Corridor; 2H Lightning Bolt; libs Island*1";
    let (cards, mut board) = on_board(&raws, places);
    let [corridor, carver, dragon] =
        ["Spiked Corridor", "Flesh Carver", "Rapacious Dragon"].map(|name| oracle_id(&cards, name));
    player(&mut board, 2).mana.insert(Color::R, 1.into());
    let red_devil = ("Devil", Color::R);
    let [devil, _] = [(); 2].map(|()| add_token(&mut board, red_devil, Some(1), DIES, &[corridor]));
    let text = "Flying, islandwalk";
    let spirit = add_token(&mut board, ("Spirit", Color::W), Some(1), text, &[]);
    let BoardPermanentKind::Token(facts) = &mut board.battlefield.last_mut().unwrap().kind else {
        panic!()
    };
    // Card data lists the family beside the name.
    facts.keywords = Some(
        ["Flying", "Landwalk", "Islandwalk"]
            .map(String::from)
            .into(),
    );
    let horror = add_token(&mut board, ("Horror", Color::B), Some(3), "", &[carver]);
    let loaded = board.battlefield.last_mut().unwrap();
    loaded.tapped = true;
    loaded.damage = 1.into();
    loaded.counters = vec![("+1/+1".into(), 1.into())];
    let text = "{T}, Sacrifice this token: Add one mana of any color.";
    let treasure = add_token(&mut board, ("Treasure", Color::R), None, text, &[dragon]);
    let BoardPermanentKind::Token(facts) = &mut board.battlefield.last_mut().unwrap().kind else {
        panic!()
    };
    (facts.types, facts.colors) = (vec![CardKind::Artifact], vec![]);

    let mut g = start(&cards, &board);
    check(
        &g,
        &format!(
            "stack=0; triggers=0; life 2=40; tok 2=5; kw {spirit}=Flying,Islandwalk; pt {spirit}=1/1; pt {horror}=4/4; tap {horror}=y; dmg {horror}=1; ctr {horror}:+1/+1=1"
        ),
    );
    g.checked_recoverable();
    let mut saved: serde_json::Value = serde_json::from_str(&g.snapshot().unwrap()).unwrap();
    let token = &mut saved["state"]["tokens"][horror.to_string()];
    token["definition"]["characteristics"]["power"] = "9".into();
    token["spec"]["power"]["value"] = "9".into();
    saved["state_sha256"] = digest(&saved["state"]).unwrap().into();
    let forged = Game::restore(g.prepared.as_ref().clone(), &saved.to_string());
    assert!(forged.is_err());
    let [room, bolt] = ["Spiked Corridor", "Lightning Bolt"].map(|n| id(&g, &cards, 2, n));
    exec(
        &mut g,
        &format!(
            "play {bolt} t={devil} prio; to_choice; t p0; settle_stack; chk life 0=39; chk zone {devil}=gone"
        ),
    );
    // The Treasure and three Mountains pay; only these Devils enter.
    exec(&mut g, &format!("mana {treasure}; col R"));
    g.play_spell(room).to_priority();
    exec(&mut g, "settle_stack");
    check(
        &g,
        &format!("zone {treasure}=gone; tok 2:Devil Token=4; life 2=43"),
    );
    let seen = g.observe_seat(0).view.objects;
    let made_by = |maker: &str| {
        let creators = seen.iter().filter_map(|row| row.token.as_ref());
        let named = creators.filter(|t| t.creator_oracle_id.as_deref() == Some(maker));
        named.count()
    };
    assert_eq!((made_by(corridor), made_by(carver)), (4, 1));
    g.checked_recoverable();
}

#[test]
fn every_fault_is_listed_then_what_the_first_check_would_do() {
    let places = "0B Grizzly Bears; 1B Isamaru, Hound of Konda*2; 3B Sol Ring; 0E Grizzly Bears; libs Island*1";
    let (cards, sound) = on_board(&[SPIKED_CORRIDOR, CLONE], places);
    let mut board = sound.clone();
    let devil = ("Devil", Color::R);
    let text = "Flying\nWhen this token dies, it deals 1 damage to any target.";
    let maker = [oracle_id(&cards, "Spiked Corridor")];
    add_token(&mut board, devil, Some(1), text, &maker);
    add_token(&mut board, devil, None, "", &[]);
    add_token(&mut board, ("Spirit", Color::W), Some(1), "Flying", &[]);
    let color = Color::W;
    board.battlefield.last_mut().unwrap().remembered = vec![VisibleAnswer::Color { color }];
    board.step = TurnStep::Upkeep;
    let fact = UnexplainedFact::Companion;
    player(&mut board, 0).exile[0].counters = vec![("loyalty".into(), 1.into())];
    player(&mut board, 1).unexplained.push(fact);
    let name: String = "generic".into();
    board.battlefield[0].counters = vec![(name.clone(), 1.into())];
    board.battlefield[0]
        .marks
        .give(Mark::flag(MarkName::Prepared));
    board.battlefield[3]
        .marks
        .give(Mark::flag(MarkName::Prepared));
    assert_eq!(
        refused(&cards, &board),
        [
            (BoardSubject::Board, NotMainPhase),
            (card("4"), StatusNotAllowed),
            (BoardSubject::Player(PlayerId(1)), Unexplained { fact }),
            (card("0"), CounterUnknown { name }),
            (card("0"), StatusNotAllowed),
            (card("3"), StatusNotAllowed),
            (card("token 0"), TokenNotLoaded),
            (card("token 1"), TokenSizeUnknown),
            (card("token 2"), BadValue),
        ]
    );

    // CR 701.54a: seat 1 has two bearers, seat 0 one it was never tempted for.
    let mut board = sound.clone();
    player(&mut board, 1).ring_temptations = 1.into();
    for at in 0..3 {
        board.battlefield[at]
            .marks
            .give(Mark::flag(MarkName::RingBearer));
    }
    let rows = ["0", "2"].map(|at| (card(at), BadValue));
    assert_eq!(refused(&cards, &board), rows);

    // Two players are left of the four its turn and its cards name.
    let mut board = sound.clone();
    board.seats = Seats::from_vec(board.seats.as_slice()[..2].to_vec()).unwrap();
    let rows = [BoardSubject::Board, card("3")].map(|at| (at, BadReference));
    assert_eq!(refused(&cards, &board), rows);

    for (back_face, face_down) in [(true, None), (false, Some(BoardFaceDown::Disguise))] {
        let mut board = sound.clone();
        let at = &mut board.battlefield[0];
        (at.back_face, at.face_down) = (back_face, face_down);
        let row = (card("0"), StatusNotAllowed);
        assert_eq!(refused(&cards, &board), [row]);
    }

    let names = ["Grizzly Bears", "Lightning Bolt", "Clone"];
    let [bears, bolt, clone] = names.map(|name| oracle_id(&cards, name));
    let manifest = Some(BoardFaceDown::Manifest);
    for (kind, face_down, code) in [
        (copy_of(bears, Some(bears)), None, CopyNotLoaded),
        (copy_of(bears, None), manifest, StatusNotAllowed),
        (copy_of(bears, Some(clone)), manifest, StatusNotAllowed),
        (copy_of(bolt, None), None, ZoneNotAllowed),
    ] {
        let mut board = sound.clone();
        (board.battlefield[0].kind, board.battlefield[0].face_down) = (kind, face_down);
        assert_eq!(refused(&cards, &board), [(card("0"), code)]);
    }

    let mut board = sound;
    board.battlefield[0].damage = 2.into();
    let isamaru = oracle_id(&cards, "Isamaru, Hound of Konda");
    board.battlefield[1].kind = copy_of(isamaru, Some(clone));
    let with = vec![BoardHandle("2".into())];
    let reason = CreatureLossReason::LethalDamage;
    assert_eq!(
        refused(&cards, &board),
        [
            (card("1"), SameLegend { with }),
            (card("0"), WouldDie { reason }),
        ]
    );
}

/// CR 607.2d, 614.12a, 614.12c, 708.2: a face-down card is not asked.
#[test]
fn a_remembered_choice_is_asked_for_then_works() {
    let cards = catalog(&[THRIVING_GROVE, VANQUISHERS_BANNER, OUTPOST_SIEGE]);
    let names = "Thriving Grove,Vanquisher's Banner,Outpost Siege,Grizzly Bears,Outpost Siege";
    let built = Board::from_catalog(cards.clone(), "board").hand(2, "Isamaru, Hound of Konda");
    let built = names
        .split(',')
        .fold(built, |built, name| built.battlefield(2, name));
    let mut board = sent(built.libraries("Island", 3));
    board.battlefield[4].face_down = Some(BoardFaceDown::Manifest);
    let asks = |at, ask| (card(at), RemembersChoice { asks: vec![ask] });
    let listed = |answers| BoardAsk::Listed { answers };
    let color = |color| VisibleAnswer::Color { color };
    let creature = |kind: &str| VisibleAnswer::CreatureType { kind: kind.into() };
    let word = |word: &str| VisibleAnswer::Word { word: word.into() };
    let grove = asks(
        "1",
        listed([Color::W, Color::U, Color::B, Color::R].map(color).into()),
    );
    let types = kir::CreatureType::all().map(|kind| creature(kind.name()));
    let banner = asks("2", listed(types.collect()));
    let siege = asks("3", listed(["Khans", "Dragons"].map(word).into()));
    assert_eq!(refused(&cards, &board), [grove.clone(), banner, siege]);

    board.battlefield[0].remembered = vec![color(Color::G)];
    board.battlefield[1].remembered = vec![creature("Bear")];
    board.battlefield[2].remembered = vec![word("Khans")];
    board.battlefield[3].remembered = vec![color(Color::G)];
    assert_eq!(refused(&cards, &board), [grove, (card("4"), BadValue)]);

    board.battlefield[0].remembered = vec![color(Color::W)];
    board.battlefield[3].remembered = vec![];
    let mut g = start(&cards, &board);
    let [bears, isamaru, grove] = ["Grizzly Bears", "Isamaru, Hound of Konda", "Thriving Grove"]
        .map(|name| id(&g, &cards, 2, name));
    // Only the Grove pays {W}; the face-up Siege exiles a card in its next upkeep.
    let script = format!(
        "chk pt {bears}=3/3; mana {grove}; col W; play {isamaru} check; chk zone {isamaru}=B; to_turn 2; chk exile=1"
    );
    exec(&mut g, &script);
    g.checked_recoverable();
}

#[test]
fn what_a_permanent_exiled_is_asked_for() {
    let raws = [
        OBLIVION_RING,
        HOSTAGE_TAKER,
        ISOCHRON_SCEPTER,
        BORROWER,
        DEMON_BOLT,
    ];
    let places = "2B Oblivion Ring*2; 2B Hostage Taker; 2B Isochron Scepter; 2B Colossal Dreadmaw; \
                 0E Grizzly Bears; 2E Brazen Borrower; 2E Demon Bolt; 3E Lightning Bolt; libs Island*1";
    let (cards, mut board) = on_board(&raws, places);
    player(&mut board, 0).exile[0].exiled = None;
    let exile = &mut player(&mut board, 2).exile;
    exile[0].exiled = Some(BoardExile::OnAdventure { by: None });
    exile[1].exiled = Some(BoardExile::Foretold { this_turn: false });
    let asks = |at, links: Vec<BoardLink>| {
        (
            card(at),
            RemembersExiledCard {
                ask: Some(links.into_iter().map(|l| l.other).collect()),
            },
        )
    };
    let any = || exiled(&["5", "8"]);
    board.battlefield[1].links = exiled(&["8"]);
    board.battlefield[3].links = exiled(&["5"]);
    board.battlefield[4].nothing_exiled = true;
    // A pair leaves Hostage Taker's exile question unanswered.
    board.battlefield[2].links.push(paired("4"));
    let expected = [
        asks("0", any()),
        (card("2"), RemembersEffect),
        asks("2", any()),
        asks("3", exiled(&["8"])),
        (card("4"), BadValue),
    ];
    assert_eq!(refused(&cards, &board), expected);
    board.battlefield[0].links = exiled(&["8"]);
    board.battlefield.truncate(2);
    let both = [asks("0", any()), asks("1", any())];
    assert_eq!(refused(&cards, &board), both);
}

/// CR 611.2b, 702.84a: an export keeps who controls what the Thief took, not why.
#[test]
fn a_permanent_with_no_effect_running_plays_on() {
    let places = "2B Dregscape Zombie; 0B Sol Ring; 2H Master Thief; libs Island*2";
    let (cards, mut board) = on_board(&[DREGSCAPE_ZOMBIE, MASTER_THIEF], places);
    player(&mut board, 2).mana = [(Color::U, 4.into())].into();
    assert_eq!(refused(&cards, &board), [(card("0"), RemembersEffect)]);
    board.battlefield[0].no_effect_running = true;
    let mut g = loaded_as_sent(&cards, &board);
    let script = "cast [Master Thief]; finish; to_choice; t [Sol Ring]; settle_stack";
    run(&mut g, &cards, script);
    let (out, thief) = (exported(&g), oracle_id(&cards, "Master Thief"));
    let taken = dropped(card("1"), Some(thief), DropKind::LastingEffect);
    assert_eq!(out.dropped, [taken]);
    let mut again = loaded_as_sent(&cards, &out.board);
    run(&mut again, &cards, "chk ctrl [Sol Ring]=2");
}
