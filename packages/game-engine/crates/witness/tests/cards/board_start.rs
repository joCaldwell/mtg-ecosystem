//! Starting a Commander game from a board set up by hand.
//! CR 111.3-111.4, 302.6, 508.1a, 613.7, 702.30a, 704.3, 903.8.
use super::mana_production::UTOPIA_SPRAWL;
use super::permanent_copies::{
    CACKLING_COUNTERPART, CLONE, COPY_ENCHANTMENT, PHANTASMAL_IMAGE, PHYREXIAN_METAMORPH,
};
use BoardRefusalCode::*;
use mtg_contracts::kir::PlayerCounterKind;
use mtg_core::testkit::*;
use mtg_witness::{catalog, check, exec, record, reject_forged, setup};

const PHYREXIAN_REVOKER: &str = record!(witness_only "786b3657-b595-4b38-83f2-d40915e51e2b");
const SOL_RING: &str = record!("6ad8011d-3471-4369-9d68-b264cc027487");
const REALITY_RIPPLE: &str = record!("504d5c29-7c37-4c31-8549-2a49eeef74c8");
const BLIND_WITH_ANGER: &str = record!("97913c3c-eec0-4510-921a-d70c022f7961");
const SWIFTFOOT_BOOTS: &str = record!("c8b143ad-43ec-4e0d-a440-e348daa31391");
const MOGG_WAR_MARSHAL: &str = record!("7b8f4879-578e-40e4-863a-41d0c32c6bdd");
const HUMILITY: &str = record!("ed7bdb3e-5c51-4547-9266-76a791e0b2b0");
const ENSOUL_ARTIFACT: &str = record!("02628058-c9d8-4265-afd1-3fb697ec89f7");
const MIND_CONTROL: &str = record!("5912546a-acc2-448c-b042-64bdac5ec129");
const NATURALIZE: &str = record!("bdb3ca68-ec1f-4e16-81cc-d23f8f52c728");
const TECTONIC_HAZARD: &str = record!("9097243a-39fa-4e18-8316-c0e57699c783");
const DARK_IMPOSTOR: &str = record!(witness_only "96e25887-e556-423a-8a69-0cd148216f6a");
const VAMPIRE_HOUNDS: &str = record!("0184d74b-e9aa-4b5a-8db0-b15cecbc17fb");
const OBLIVION_RING: &str = record!("bd9b9772-f5f9-4c6b-913e-7193bea5d0a7");
const BANISHING_LIGHT: &str = record!("f28b21a6-f7ce-437a-8c5b-0423cb55cefb");
const HOSTAGE_TAKER: &str = record!("c5c2d209-e3ef-4b0d-85f5-e7402dcf09eb");
const ISOCHRON_SCEPTER: &str = record!("ddd649f4-dbaf-48ec-8ff7-95581257772d");
const SPIKED_CORRIDOR: &str = record!("e49b902f-a556-4dab-8928-93caf0a3f609");
const FLESH_CARVER: &str = record!("8fcaaf1c-c99b-4f28-bf95-7115a11e803d");
const RAPACIOUS_DRAGON: &str = record!("0944ec2e-1dd9-459f-8f1d-667242cf52fe");
const ESSENCE_WARDEN: &str = record!("6ca2a89e-7032-4864-b4e9-66f3178f90ab");
const THRIVING_GROVE: &str = record!("a8052556-8962-4130-86a8-6fb7b6a324f7");
const VANQUISHERS_BANNER: &str = record!("8cf38025-5821-45a0-9483-266353b7e82d");
const OUTPOST_SIEGE: &str = record!("ebb24fc7-dc71-4712-8c2a-b5920f78e55d");
const CAPTIVE: &str = record!("0272ca81-e727-4f4b-b06e-072d70bb5558");
const PATHWAY: &str = record!("1c633e02-95ef-445e-b4e0-fbfbc5ed9cc9");
const HEMOPHAGE: &str = record!("46bfdcec-7cdc-413e-aa77-ed98b64f147b");
const HERMIT: &str = record!("69d2e5f3-2f4d-4a36-bcd5-181164ecd894");
const GARDENER: &str = record!("15dca6a7-8367-4b86-a86c-e44f10fb3c53");
const BORROWER: &str = record!("c7b044c3-3cfa-407e-bf20-2875e8e04b7b");
const HERON: &str = record!("1cadb1e1-19b6-4ce5-8eb5-7851cec7dfa3");
const CHARLATAN: &str = record!("a9b08567-398a-46ba-b0e8-ade65fec83c6");
const LION: &str = record!("e3c8cdf7-a26a-45eb-9498-99b618cfba99");
const MURDER: &str = record!("938b4e2c-88d9-4637-bc00-e228920c9a78");
const FIRESINGER: &str = record!("1bf505a7-292e-4642-83b6-8ff41ebe5d51");
const OX: &str = record!("19b4cf0b-e1e4-4e50-80bc-673bc6ef8bb8");
const DJINN: &str = record!("7dbb540f-ee96-4115-b6ef-28ffc73da8b7");
const TIGER: &str = record!("94c9aea7-564d-4fc8-ae14-7b22cba18b95");
const SATYR: &str = record!("aedcd2fb-813a-4915-b7b9-ac7479863462");
const DEMON_BOLT: &str = record!("6e786f0b-e2cb-40ee-96bc-81945a0b35a3");
const TRANSFORMATION: &str = record!("a492a323-df8a-40fd-bff0-50091baa7700");
const ANGER: &str = record!("eaabd151-2160-4bff-82c0-3fa88659be98");
const REALMWALKER: &str = record!("b81eaa2f-0554-41c6-bdf6-d1cb73b8f56f");
const TIDAL_WAVE: &str = record!("c5f5b7e5-af1e-4c8a-8d44-3e2152955d4e");
const RECKLESS_IMPULSE: &str = record!("584cf0fd-112a-4ca6-9c0e-1f3228a7d325");
const DARK_DEPTHS: &str = record!("c9b82110-7dfd-4617-9399-9510be449043");
const OB_NIXILIS: &str = record!("65481ae1-54b2-44d2-91e1-20cd486386da");
const DREGSCAPE_ZOMBIE: &str = record!("be9d1346-4416-4ade-ae84-7a4121e0bd12");
const MASTER_THIEF: &str = record!("a32b8502-7427-48a5-a880-14516ff2fe77");

/// A builder's cards as a host sends them, each handle the card's own index:
/// ready permanents, 40 life, turn 6 of seat 2.
fn sent(built: Board) -> BoardStart {
    sent_as(&built.config)
}

fn sent_as(config: &ScenarioConfig) -> BoardStart {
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
                exiled: (zone == Zone::Exile).then_some(BoardExile::FaceUp),
                unexplained: vec![],
            };
            cards.map(row).collect::<Vec<_>>()
        };
        let command = list(Zone::Command { owner });
        BoardPlayer {
            life: 40.into(),
            starting_life: 40.into(),
            counters: Default::default(),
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
        }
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
        remembered: vec![],
        nothing_chosen: false,
        no_effect_running: false,
        exiled_with: None,
        merged: vec![],
        unexplained: vec![],
    });
    BoardStart {
        seats: config.seating().seats(seat),
        active: PlayerId(2),
        turn: 6,
        round: 2,
        step: config.initial.turn_step,
        lands_played: 0,
        monarch: None,
        day_night: None,
        battlefield: battlefield.collect(),
        unexplained: vec![],
    }
}

/// The catalog of `raws`, and a board of what a scenario `places`.
fn on_board(raws: &[&str], places: &str) -> (Catalog, BoardStart) {
    let built = setup(raws, &format!("any; unstarted; {places}"));
    (catalog(raws), sent_as(built.config()))
}

fn player(board: &mut BoardStart, seat: usize) -> &mut BoardPlayer {
    &mut board.seats[seat]
}

fn host(card: &str) -> Option<BoardHost> {
    Some(BoardHost::Permanent(BoardHandle(card.into())))
}

/// Give `board` a creature token like its first permanent, and say its id.
fn add_token(
    board: &mut BoardStart,
    (name, color): (&str, Color),
    size: Option<i64>,
    text: &str,
    makers: &[&str],
) -> u32 {
    let is_token = |p: &&BoardPermanent| matches!(p.kind, BoardPermanentKind::Token(_));
    let nth = board.battlefield.iter().filter(is_token).count();
    let mut token = board.battlefield[0].clone();
    token.handle = BoardHandle(format!("token {nth}"));
    token.kind = BoardPermanentKind::Token(Box::new(BoardToken {
        name: name.into(),
        legendary: false,
        snow: false,
        types: vec![CardKind::Creature],
        subtypes: vec![name.into()],
        colors: vec![color],
        power: size.map(Quantity::from),
        toughness: size.map(Quantity::from),
        keywords: None,
        text: Some(text.into()),
        makers: makers.iter().map(|id| (*id).into()).collect(),
    }));
    board.battlefield.push(token);
    (1 << 31) + u32::try_from(nth).unwrap()
}

/// What a permanent is that copies the card `of`: a token unless it has a `card`.
fn copy_of(of: &str, card: Option<&str>) -> BoardPermanentKind {
    let of = BoardCopyOf::Card {
        oracle_id: of.into(),
    };
    let card = card.map(str::to_owned);
    BoardPermanentKind::Copy { of, card }
}

/// Put the battlefield's last permanent under the one at `top`.
fn cover(board: &mut BoardStart, top: usize) {
    let under = board.battlefield.pop().unwrap();
    board.battlefield[top].merged.push(BoardComponent {
        handle: under.handle,
        kind: under.kind,
        owner: under.owner,
        back_face: under.back_face,
        face_down: under.face_down,
    });
}

/// Admit `board` with the cards of `from` it needs.
fn admit(from: &Catalog, board: &BoardStart) -> Result<Prepared, BoardAdmissionError> {
    let cards = board_catalog(from, board).unwrap();
    Prepared::admit_board(cards, board.clone(), [7; 32], None)
}

#[track_caller]
fn refused(from: &Catalog, board: &BoardStart) -> Vec<(BoardSubject, BoardRefusalCode)> {
    let Err(BoardAdmissionError::Refused { refusals }) = admit(from, board) else {
        panic!("not refused");
    };
    refusals.into_iter().map(|row| (row.at, row.code)).collect()
}

fn card(handle: &str) -> BoardSubject {
    BoardSubject::Card(BoardHandle(handle.into()))
}

#[track_caller]
fn start(from: &Catalog, board: &BoardStart) -> Game {
    let mut game = Game::with_trace(admit(from, board).unwrap(), TraceMode::Detailed);
    let first = game.req();
    assert_eq!(first.reason, Reason::Priority);
    assert_eq!(first.player, board.active);
    game
}

#[track_caller]
fn exported(game: &Game) -> BoardExport {
    export_board(game).unwrap().unwrap()
}

fn dropped(at: BoardSubject, source: Option<&str>, kind: DropKind) -> BoardDrop {
    let source = source.map(str::to_owned);
    BoardDrop { at, source, kind }
}

/// The id of `seat`'s only card called `name`.
#[track_caller]
fn id(game: &Game, cards: &Catalog, seat: u8, name: &str) -> u32 {
    let found = ids(game, cards, seat, name);
    assert_eq!(found.len(), 1, "{name}");
    found[0]
}

/// The ids of `seat`'s cards called `name`, one after the other.
fn ids(game: &Game, cards: &Catalog, seat: u8, name: &str) -> Vec<u32> {
    let wanted = oracle_id(cards, name);
    let mut owned = game.config().cards.clone();
    owned.retain(|c| c.owner == PlayerId(seat) && c.oracle_id == wanted);
    let mut ids: Vec<_> = owned.iter().map(|c| c.id.0).collect();
    ids.sort_unstable();
    ids
}

/// Run `script` with each `[name]` for the id of the only card called that.
#[track_caller]
fn run(game: &mut Game, cards: &Catalog, script: &str) {
    let mut parts = script.split(['[', ']']);
    let mut script = parts.next().unwrap().to_owned();
    while let (Some(name), Some(after)) = (parts.next(), parts.next()) {
        let owned = (0..4).flat_map(|seat| ids(game, cards, seat, name));
        let [id] = owned.collect::<Vec<_>>()[..] else {
            panic!("not one {name}");
        };
        script += &format!("{id}{after}");
    }
    exec(game, &script);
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

/// CR 702.103b, f: a card with bestow that a board attaches is an Aura until its host leaves.
#[test]
fn an_attached_card_with_bestow_plays_on() {
    let places = "2B Grizzly Bears; 2B Boon Satyr; 2H Murder; libs Island*2";
    let (cards, mut board) = on_board(&[SATYR, MURDER], places);
    board.battlefield[1].attached_to = host("0");
    player(&mut board, 2).mana = [(Color::B, 3.into())].into();
    let mut g = start(&cards, &board);
    assert_eq!(exported(&g).board, board);
    run(
        &mut g,
        &cards,
        "chk pt [Grizzly Bears]=6/4; chk no_pt [Boon Satyr]=y; cast [Murder]; t [Grizzly Bears]; finish; settle_stack; chk zone [Grizzly Bears]=G2; \
         chk attach [Boon Satyr]=-; chk pt [Boon Satyr]=4/2; recover",
    );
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

/// CR 800.4a: who left the game is on no board kept from it, and the board
/// names the others by their place on it.
#[test]
fn a_board_kept_after_a_player_left_has_only_the_others() {
    let places = "players=3; 0>2B Colossal Dreadmaw; 0B Grizzly Bears; 1B Sol Ring; 2B Mountain; \
                  2H Tectonic Hazard; 2C Isamaru, Hound of Konda; libs Island*3";
    let (cards, mut board) = on_board(&[TECTONIC_HAZARD], places);
    player(&mut board, 1).life = 1.into();
    board.monarch = Some(PlayerId(2));
    let [dreadmaw, bears, ..] = &mut board.battlefield[..] else {
        panic!()
    };
    dreadmaw.goaded_by = vec![PlayerId(0), PlayerId(1)];
    bears.goaded_by = vec![PlayerId(2)];
    let damage = [(PlayerId(0), 4.into()), (PlayerId(1), 3.into())];
    player(&mut board, 2).commanders[0].damage = damage.into();
    let mut g = start(&cards, &board);
    let hazard = id(&g, &cards, 2, "Tectonic Hazard");
    exec(&mut g, &format!("play {hazard} check; settle_stack"));
    let out = exported(&g);
    assert_eq!(out.seats, [PlayerId(0), PlayerId(2)]);
    let mut kept = out.board;
    assert_eq!((kept.seats.len(), kept.active), (2, PlayerId(1)));
    assert_eq!((kept.round, kept.monarch), (2, Some(PlayerId(1))));
    let [dreadmaw, bears, mountain] = &kept.battlefield[..] else {
        panic!("Sol Ring left with its owner");
    };
    let sides = [dreadmaw, bears, mountain].map(|p| (p.owner.0, p.controller.0));
    assert_eq!(sides, [(0, 1), (0, 0), (1, 1)]);
    let goads = [dreadmaw, bears].map(|p| p.goaded_by.clone());
    assert_eq!(goads, [[PlayerId(0)], [PlayerId(1)]]);
    let taken = player(&mut kept, 1).commanders[0].damage.clone();
    assert_eq!(taken, [(PlayerId(0), 4.into())].into());
    // The next turn is seat 0's, and starts a round.
    let mut g = loaded_as_sent(&cards, &kept);
    let dreadmaw = id(&g, &cards, 0, "Colossal Dreadmaw");
    exec(&mut g, &format!("atk {dreadmaw}->0; to_turn 0"));
    assert_eq!((g.turn().round, g.live_players().len()), (3, 2));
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
    let fact = UnexplainedFact::Initiative;
    player(&mut board, 0).exile[0].counters = vec![("loyalty".into(), 1.into())];
    player(&mut board, 1).unexplained.push(fact);
    let name: String = "generic".into();
    board.battlefield[0].counters = vec![(name.clone(), 1.into())];
    board.battlefield[0].prepared = true;
    board.battlefield[3].prepared = true;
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
        board.battlefield[at].ring_bearer = true;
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

/// CR 201.4, 607.2d: a name is asked for by its filter, and one given in a game
/// is kept with the board.
#[test]
fn a_named_card_is_asked_for_and_kept() {
    let raws = [PHYREXIAN_REVOKER, SOL_RING];
    let (cards, mut board) = on_board(&raws, "2B Phyrexian Revoker; 2B Sol Ring; libs Mountain*3");
    let named = |name: &str| vec![VisibleAnswer::CardName { name: name.into() }];
    let filter = serde_json::from_str(r#"{"without":["land"]}"#).unwrap();
    let asks = vec![BoardAsk::CardName { filter }];
    let asked = [(card("0"), RemembersChoice { asks })];
    for remembered in [vec![], named("Forest"), named("No Such Card")] {
        board.battlefield[0].remembered = remembered;
        assert_eq!(refused(&cards, &board), asked);
    }
    board.battlefield[0].remembered = named("Sol Ring");
    let mut g = start(&cards, &board);
    let ring = id(&g, &cards, 2, "Sol Ring");
    exec(&mut g, &format!("chk can_mana {ring}=n"));
    let out = exported(&g);
    assert_eq!((out.dropped, out.board), (vec![], board));
}

#[test]
fn a_loaded_board_exports_as_it_was_sent() {
    let raws = [
        BORROWER,
        DEMON_BOLT,
        MIND_CONTROL,
        SPIKED_CORRIDOR,
        SWIFTFOOT_BOOTS,
        THRIVING_GROVE,
        OUTPOST_SIEGE,
        HERMIT,
        REALMWALKER,
    ];
    let places = "2B Grizzly Bears; 2B Swiftfoot Boots; 0>2B Colossal Dreadmaw; 2B Mind Control; \
                  2B Thriving Grove; 2B Outpost Siege; 3B Thelonite Hermit; 2B Island*3; 3B Island*3; \
                  2H Lightning Bolt; 3H Forest; 3E Brazen Borrower; 2E Demon Bolt; 0E Sol Ring; \
                  2C Isamaru, Hound of Konda; 0G Realmwalker; 0G Forest; libs Mountain*3";
    let (cards, mut board) = on_board(&raws, places);
    board.lands_played = 1;
    board.monarch = Some(PlayerId(3));
    let maker = oracle_id(&cards, "Spiked Corridor");
    let dies = "When this token dies, it deals 1 damage to any target.";
    add_token(&mut board, ("Devil", Color::R), Some(1), dies, &[maker]);
    add_token(&mut board, ("Spirit", Color::W), Some(1), "Flying", &[]);
    let written = [(2, dies, vec![]), (1, "flying", vec!["flying".into()])];
    for (from_end, text, keywords) in written {
        let at = board.battlefield.len() - from_end;
        let BoardPermanentKind::Token(token) = &mut board.battlefield[at].kind else {
            panic!()
        };
        token.name += " Token";
        (token.text, token.keywords) = (Some(text.into()), Some(keywords));
    }
    let [bears, boots, dreadmaw, aura, grove, siege, hermit, ..] = &mut board.battlefield[..]
    else {
        panic!()
    };
    bears.counters = vec![("+1/+1".into(), 2.into()), ("trample".into(), 1.into())];
    (bears.damage, bears.ring_bearer) = (1.into(), true);
    dreadmaw.goaded_by = vec![PlayerId(3)];
    boots.attached_to = host("0");
    (dreadmaw.ready, dreadmaw.entered_this_turn) = (false, true);
    aura.attached_to = host("2");
    grove.tapped = true;
    let color = Color::W;
    grove.remembered = vec![VisibleAnswer::Color { color }];
    siege.face_down = Some(BoardFaceDown::Manifest);
    hermit.phased_out = true;
    let caster = player(&mut board, 2);
    caster.mana = [(Color::R, 2.into())].into();
    caster.ring_temptations = 1.into();
    caster.commanders[0].casts = 2.into();
    caster.commanders[0].damage = [(PlayerId(3), 4.into())].into();
    caster.exile[0].exiled = Some(BoardExile::Foretold { this_turn: true });
    let other = player(&mut board, 3);
    other.life = 7.into();
    other.counters = PlayerCounterKind::ALL.map(|kind| (kind, 3.into())).into();
    other.citys_blessing = true;
    let by = Some(PlayerId(2));
    other.exile[0].exiled = Some(BoardExile::OnAdventure { by });

    let mut g = start(&cards, &board);
    let out = exported(&g);
    assert_eq!(out.dropped, []);
    assert_eq!(out.board, board);
    // CR 716.3d: the player who cast the Adventure may play the card, so its
    // owner, who could pay for it, may not.
    let view = g.observe_seat(0).view;
    let holders = view.objects.iter().filter_map(|o| o.exile_permission);
    let adventures = holders.filter(|p| p.designation == VisibleExileDesignation::Adventure);
    let holders: Vec<_> = adventures.map(|p| p.player).collect();
    assert_eq!(holders, [PlayerId(2)]);
    let borrower = id(&g, &cards, 3, "Brazen Borrower");
    exec(
        &mut g,
        &format!("chk can_cast {borrower}=y; to_turn 3; to Main; chk can_cast {borrower}=n"),
    );
}

/// CR 731.2, 702.140e, 903.3c: a commander under a mutate card.
#[test]
fn a_mutated_commander_loads_exports_and_leaves_as_both_cards() {
    let cards = catalog(&[HERON, ESSENCE_WARDEN, SWIFTFOOT_BOOTS, MURDER]);
    let mut board = sent(
        Board::from_catalog(cards.clone(), "board")
            .battlefield(2, "Dreamtail Heron")
            .battlefield(2, "Swiftfoot Boots")
            .battlefield_n(2, "Swamp", 3)
            .battlefield_n(2, "Forest", 7)
            .battlefield(2, "Essence Warden")
            .hand(2, "Grizzly Bears")
            .hand(2, "Murder")
            .libraries("Island", 3),
    );
    cover(&mut board, 0);
    let commander = board.battlefield[0].merged[0].handle.clone();
    player(&mut board, 2).commanders.push(BoardCommander {
        card: commander,
        casts: 2.into(),
        damage: [(PlayerId(3), 4.into())].into(),
    });
    let creature = &mut board.battlefield[0];
    creature.counters = vec![("+1/+1".into(), 1.into())];
    creature.damage = 2.into();
    board.battlefield[1].attached_to = host("0");

    let mut g = start(&cards, &board);
    let out = exported(&g);
    assert_eq!((out.board, out.dropped), (board, vec![]));
    let [warden, heron, boots, bears, murder, swamp, forest] = [
        "Essence Warden",
        "Dreamtail Heron",
        "Swiftfoot Boots",
        "Grizzly Bears",
        "Murder",
        "Swamp",
        "Forest",
    ]
    .map(|name| ids(&g, &cards, 2, name)[0]);
    assert_eq!(under(&g, 0), ["Dreamtail Heron", "Essence Warden"]);
    let (swamps, forests) = (swamp + 2, forest + 2);
    let script = format!(
        "chk hand 2=2; chk pt {warden}=4/5; chk dmg {warden}=2; chk attach {boots}={warden}; chk kw {warden}=Flying,Haste,Hexproof,Mutate; recover; \
             cast {bears}; pay {forest},{}; settle; chk life 2=41; cast {murder}; t {warden}; pay {swamp}..={swamps}; choice; order 0,1; choice; restore; flag cmd; settle; \
             chk zone {heron}=G2; chk zone {warden}=C2; cast {warden}; req; chk cost=4+G; pay {forests}..={}; settle; chk zone {warden}=B",
        forest + 1,
        forest + 6,
    );
    exec(&mut g, &script);
    g.checked_recoverable();
}

/// CR 702.140c, 723.3c, 731.2d-e: what a pile is depends on what is on top,
/// and a game's own pile loads as a board's does.
#[test]
fn piles_load_by_their_top_and_only_as_a_game_makes_them() {
    let cards = catalog(&[HERON, HERMIT, FIRESINGER, HEMOPHAGE]);
    let built = |under: &str| {
        let built = Board::from_catalog(cards.clone(), "board")
            .battlefield(2, "Dreamtail Heron")
            .battlefield_n(2, "Island", 5)
            .battlefield_n(2, "Mountain", 5)
            .battlefield(2, under)
            .libraries("Island", 3);
        sent(built)
    };
    let mut morph = built("Thelonite Hermit");
    morph.battlefield.last_mut().unwrap().face_down = Some(BoardFaceDown::Morph);
    cover(&mut morph, 0);
    let g = loaded_as_sent(&cards, &morph);
    let hermit = id(&g, &cards, 2, "Thelonite Hermit");
    check(&g, &format!("face_down {hermit}=n; pt {hermit}=3/4"));
    assert_eq!(under(&g, 2), ["Dreamtail Heron", "Thelonite Hermit"]);
    assert_eq!(under(&g, 0), ["Dreamtail Heron", "?"]);

    let mut token = built("Grizzly Bears");
    let spirit = add_token(&mut token, ("Spirit", Color::W), Some(1), "", &[]);
    token.battlefield.swap(0, 12);
    cover(&mut token, 0);
    let out = exported(&start(&cards, &token));
    assert_eq!(out.dropped, []);
    let g = loaded_as_sent(&cards, &out.board);
    check(
        &g,
        &format!("tok 2=1; pt {spirit}=1/1; kw {spirit}=Flying,Mutate"),
    );

    let mut prepared = built("Blazing Firesinger");
    cover(&mut prepared, 0);
    prepared.battlefield[0].prepared = true;
    let g = loaded_as_sent(&cards, &prepared);
    let singer = id(&g, &cards, 2, "Blazing Firesinger");
    check(
        &g,
        &format!("prepared {singer}=y; zone T0=E; can_cast T0=y"),
    );
    let mut copied = prepared.clone();
    let singer = oracle_id(&cards, "Blazing Firesinger");
    copied.battlefield[0].merged[0].kind = copy_of(singer, None);
    let g = loaded_as_sent(&cards, &copied);
    check(&g, "tok 2=1; prepared T0=y; can_cast T1=y");

    let covered = prepared.battlefield[0].merged[0].handle.0.clone();
    let mut owners = prepared.clone();
    owners.battlefield[0].merged[0].owner = PlayerId(0);
    let mut cast = prepared;
    cast.battlefield[0].kind = BoardPermanentKind::Card {
        oracle_id: oracle_id(&cards, "Grizzly Bears").into(),
    };
    for board in [owners, cast] {
        assert_eq!(refused(&cards, &board), [(card(&covered), CannotMerge)]);
    }

    // CR 702.140e, 731.2e: under a creature mutated over the pile, the first
    // card stays face down and the one below it keeps its abilities.
    let places = "2B Thelonite Hermit; 2B Swamp*3; 2B Dreamtail Heron; 2H Insatiable Hemophage; libs Island*3";
    let (_, mut pile) = on_board(&[HERON, HERMIT, HEMOPHAGE], places);
    pile.battlefield[0].face_down = Some(BoardFaceDown::Morph);
    cover(&mut pile, 0);
    let mut g = start(&cards, &pile);
    let swamp = ids(&g, &cards, 2, "Swamp")[0];
    let script = format!(
        "cast [Insatiable Hemophage]; add_cost mutate; t [Thelonite Hermit]; pay {swamp}..={}; choice; inst 0; settle_order; \
         restore; chk face_down [Thelonite Hermit]=n; chk pt [Thelonite Hermit]=3/3; chk kw [Thelonite Hermit]=Deathtouch,Flying,Mutate; chk hand 2=1",
        swamp + 2
    );
    run(&mut g, &cards, &script);
    let out = exported(&g);
    assert_eq!(out.dropped, []);
    let again = loaded_as_sent(&cards, &out.board);
    let names = ["Insatiable Hemophage", "?", "Dreamtail Heron"];
    assert_eq!([under(&g, 0), under(&again, 0)], [names, names]);

    // CR 701.37b, 702.140e: a copy of a pile exports as one of its top card,
    // with none of the facts only a card under that one can have.
    let places = "2B Dreamtail Heron*2; 2B Shameless Charlatan; 2B Grizzly Bears; 2B Fleecemane Lion; 2B Dark Impostor; 2C Clone; 2H Clone; libs Island*2";
    let (cards, mut board) = on_board(&[HERON, CHARLATAN, LION, DARK_IMPOSTOR, CLONE], places);
    cover(&mut board, 1);
    cover(&mut board, 0);
    board.battlefield[1].exiled_with = exiled(&[]);
    player(&mut board, 2).mana = [Color::U, Color::G, Color::W]
        .map(|c| (c, 20.into()))
        .into();
    let mut g = start(&cards, &board);
    let [a, b] = ids(&g, &cards, 2, "Clone")[..] else {
        panic!("not two Clones");
    };
    let script = format!(
        "cast {a}; finish; choice; pickc [Fleecemane Lion]; settle_stack; cast {b}; finish; choice; pickc [Dark Impostor]; settle_stack; \
         act {a}; finish; settle_stack; chk ctr {a}:+1=1"
    );
    run(&mut g, &cards, &script);
    let out = exported(&g);
    let source = Some(oracle_id(&cards, "Clone"));
    let lost = [4, 5].map(|row| {
        let at = BoardSubject::Card(out.board.battlefield[row].handle.clone());
        dropped(at, source, DropKind::CopiedValues)
    });
    assert_eq!(out.dropped, lost);
    loaded_as_sent(&cards, &out.board);
    // CR 701.37b: it stays monstrous as an exact copy of what can't be.
    let script = format!("act_grant {a}; t [Grizzly Bears]; finish; settle_stack; chk pt {a}=3/3");
    run(&mut g, &cards, &script);
    let out = exported(&g);
    assert_eq!(out.dropped, lost);
    loaded_as_sent(&cards, &out.board);
}

/// The cards whose own printing `seat`'s rows show, by id.
fn printed(game: &Game, seat: u8) -> Vec<u32> {
    let seen = game.observe_committed_view(PlayerId(seat), Budget::new(1 << 20));
    let rows = game.printed_rows(&seen.unwrap().unwrap());
    rows.into_iter().map(|(_, card)| card.0).collect()
}

/// CR 707.2, 708.5, 731.2a: a row shows its card's own printing unless it is a
/// token or a copy, a pile its top card's, and only to who may see that card.
#[test]
fn a_row_shows_its_cards_own_printing_only_while_it_is_no_copy() {
    let places = "2B Dreamtail Heron; 2B Clone; 2B Fleecemane Lion; 2B Grizzly Bears; \
                  2H Clone; 2H Murder; libs Island*2";
    let (cards, mut board) = on_board(&[HERON, CLONE, LION, MURDER], places);
    cover(&mut board, 0);
    board.battlefield[1].kind = copy_of(
        oracle_id(&cards, "Grizzly Bears"),
        Some(oracle_id(&cards, "Clone")),
    );
    board.battlefield[2].face_down = Some(BoardFaceDown::Manifest);
    add_token(&mut board, ("Devil", Color::R), Some(1), "", &[]);
    board.battlefield.last_mut().unwrap().merged.clear();
    player(&mut board, 2).mana = [Color::U, Color::B].map(|c| (c, 20.into())).into();
    let mut g = start(&cards, &board);
    let one = |name| id(&g, &cards, 2, name);
    let (heron, lion, murder) = (
        one("Dreamtail Heron"),
        one("Fleecemane Lion"),
        one("Murder"),
    );
    let [copying, held] = ids(&g, &cards, 2, "Clone")[..] else {
        panic!("not two Clones");
    };
    let sorted = |mut ids: Vec<u32>| {
        ids.sort_unstable();
        ids
    };
    assert_eq!(
        sorted(printed(&g, 2)),
        sorted(vec![heron, lion, held, murder])
    );
    assert_eq!(printed(&g, 0), [heron]);
    // Scripts name a pile by its bottom card. A copy of it is no pile; the first copy is a Clone again once dead.
    let script = format!(
        "cast {held}; finish; choice; pickc [Grizzly Bears]; settle_stack; \
         cast [Murder]; t {copying}; finish; settle_stack"
    );
    run(&mut g, &cards, &script);
    assert_eq!(sorted(printed(&g, 0)), sorted(vec![heron, copying, murder]));
}

/// Start `board` and see that it exports as it was sent.
#[track_caller]
fn loaded_as_sent(cards: &Catalog, board: &BoardStart) -> Game {
    let game = start(cards, board);
    let out = exported(&game);
    assert_eq!((&out.board, out.dropped), (board, vec![]));
    game
}

/// The names `seat` sees of the cards in the one pile, `?` for a hidden one.
fn under(game: &Game, seat: u8) -> Vec<String> {
    let view = game.observe_seat(seat).view;
    let merged = view.objects.iter().filter(|o| !o.merged.is_empty());
    let [pile] = merged.collect::<Vec<_>>()[..] else {
        panic!("not one pile");
    };
    let names = pile.merged.iter().map(|part| part.name.clone());
    names.map(|name| name.unwrap_or("?".into())).collect()
}

/// What `seat` sees of each card outside the libraries, and of each player.
fn seen(game: &Game, seat: u8) -> Vec<String> {
    let view = game.observe_seat(seat).view;
    let objects = view.objects.iter().map(|o| {
        let status = (o.zone, o.owner, o.controller, o.tapped, o.attack_ready);
        let counters = (&o.plus_one_counters, &o.loyalty_counters, &o.counters);
        let facts = (&o.characteristics, &o.keywords, &o.marked_damage);
        format!("{:?}", (&o.names, status, counters, facts))
    });
    let players = view.players.iter().map(|p| {
        format!(
            "{:?}",
            (p.player, &p.life, &p.mana, &p.counters, p.hand_count)
        )
    });
    let mut rows: Vec<_> = objects.chain(players).collect();
    rows.sort();
    rows
}

#[test]
fn an_export_names_what_it_leaves_out() {
    let places = "2B Ob Nixilis Reignited; 2B Grizzly Bears; 2B Island*3; 2B Mountain*2; 2B Forest; \
                  2H Tidal Wave; 2H Reckless Impulse; 2H Giant Growth; libs Plains*6";
    let (cards, mut board) = on_board(&[TIDAL_WAVE, RECKLESS_IMPULSE, OB_NIXILIS], places);
    board.battlefield[0].counters = vec![("loyalty".into(), 9.into())];
    let mut g = start(&cards, &board);
    let [ob, bears, wave, impulse, growth] = [
        "Ob Nixilis Reignited",
        "Grizzly Bears",
        "Tidal Wave",
        "Reckless Impulse",
        "Giant Growth",
    ]
    .map(|name| id(&g, &cards, 2, name));
    exec(&mut g, &format!("use {ob}.2 t=p0"));
    let used = exported(&g).dropped;
    let row = |at, name, kind| dropped(at, Some(oracle_id(&cards, name)), kind);
    let opponent = BoardSubject::Player(PlayerId(0));
    let emblem = row(opponent, "Ob Nixilis Reignited", DropKind::Emblem);
    let loyalty = row(card("0"), "Ob Nixilis Reignited", DropKind::UsedThisTurn);
    assert_eq!(used, [emblem.clone(), loyalty]);
    let lands = |name| ids(&g, &cards, 2, name)[0];
    let [island, mountain, forest] = ["Island", "Mountain", "Forest"].map(lands);
    let script = format!(
        "to_turn 0; to_turn 2; to Main; play {wave} pay={island}..={} check; play {impulse} pay={mountain}..={} check; cast {growth}; t {bears}; pay {forest}",
        island + 2,
        mountain + 1
    );
    exec(&mut g, &script);
    assert_eq!(export_board(&g).unwrap(), Err(NotNow::StackNotEmpty));
    exec(&mut g, "settle_stack; to Main2");

    let out = exported(&g);
    let mut sent = out.board.clone();
    let wall = sent.battlefield.last().unwrap().handle.clone();
    let [a, b] = [0, 1].map(|at| player(&mut sent, 2).exile[at].handle.clone());
    let playable = |at| {
        let at = BoardSubject::Card(at);
        row(at, "Reckless Impulse", DropKind::PlayPermission)
    };
    let expected = [
        playable(a),
        playable(b),
        row(card("1"), "Giant Growth", DropKind::TemporaryEffect),
        row(
            BoardSubject::Card(wall),
            "Tidal Wave",
            DropKind::DelayedTrigger,
        ),
        emblem,
    ];
    assert_eq!(out.dropped, expected);

    let mut loaded = start(&cards, &out.board);
    let again = exported(&loaded);
    assert_eq!((again.board, again.dropped), (out.board, vec![]));
    let smaller = id(&loaded, &cards, 2, "Grizzly Bears");
    check(&g, &format!("pt {bears}=5/5"));
    check(&loaded, &format!("pt {smaller}=2/2"));
    for seat in 0..4 {
        let (before, after) = (seen(&g, seat), seen(&loaded, seat));
        assert_eq!(before.len(), after.len());
        let changed = before.iter().filter(|row| !after.contains(row));
        assert_eq!(changed.count(), 1, "only the Bears differ for {seat}");
    }
    assert!(loaded.observe_seat(0).view.emblems.is_empty());
    exec(&mut loaded, "to End; settle_stack; chk tok 2=1");
}

/// CR 702.26i, 800.4m: Boots that phased out alone outlast their host, and a
/// goad its player.
#[test]
fn what_outlasts_its_host_or_its_player_exports() {
    let cards = catalog(&[SWIFTFOOT_BOOTS, REALITY_RIPPLE]);
    let mut board = sent(
        Board::from_catalog(cards.clone(), "board")
            .battlefield(2, "Swiftfoot Boots")
            .battlefield(2, "Grizzly Bears")
            .battlefield(2, "Colossal Dreadmaw")
            .hand(2, "Reality Ripple")
            .hand(2, "Murder")
            .libraries("Island", 3),
    );
    board.battlefield[0].attached_to = host("1");
    board.battlefield[2].goaded_by = vec![PlayerId(3)];
    player(&mut board, 2).mana = [(Color::U, 2.into()), (Color::B, 3.into())].into();
    let mut g = start(&cards, &board);
    let script = "cast [Reality Ripple]; t [Swiftfoot Boots]; finish; settle_stack; \
         cast [Murder]; t [Grizzly Bears]; finish; settle_stack; concede 3; req";
    run(&mut g, &cards, script);
    let out = exported(&g);
    let goad = dropped(card("2"), None, DropKind::TemporaryEffect);
    assert_eq!(out.dropped, [goad]);
    let boots = &out.board.battlefield[0];
    assert_eq!((boots.phased_out, &boots.attached_to), (true, &None));
    assert_eq!(exported(&start(&cards, &out.board)).board, out.board);
}

/// CR 702.26a, 702.26g, 702.26n: Boots that phased out before their host come
/// back without it, and a stolen creature when its departed thief's turn would
/// have begun. CR 613.1b: one whose theft ended goes home as it phases in, and
/// one an Aura holds goes to whoever had it before the Aura.
#[test]
fn a_phased_out_permanent_that_returns_otherwise_is_named() {
    let cards = catalog(&[
        SWIFTFOOT_BOOTS,
        REALITY_RIPPLE,
        BLIND_WITH_ANGER,
        MIND_CONTROL,
        NATURALIZE,
    ]);
    let named = [
        ("BOOTS", 2, "Swiftfoot Boots"),
        ("DREADMAW", 2, "Colossal Dreadmaw"),
        ("BEARS", 3, "Grizzly Bears"),
        ("GIVEN", 0, "Isamaru, Hound of Konda"),
        ("OWN", 0, "Grizzly Bears"),
        ("BLIND", 0, "Blind with Anger"),
        ("RIPPLE", 2, "Reality Ripple"),
        ("OTHER", 3, "Reality Ripple"),
        ("CONTROL", 2, "Mind Control"),
        ("NATURALIZE", 2, "Naturalize"),
    ];
    let mut built = Board::from_catalog(cards.clone(), "board");
    for ((_, owner, name), controller) in named.iter().zip([2, 2, 3, 2, 0]) {
        built = built.card(name, *owner, controller, Zone::Battlefield);
    }
    for (_, owner, name) in &named[5..] {
        built = built.hand(*owner, name);
    }
    let mut board = sent(built.battlefield_n(2, "Forest", 2).libraries("Island", 3));
    board.battlefield[0].attached_to = host("2");
    for seat in [0, 2, 3] {
        player(&mut board, seat).mana = [(Color::U, 3.into()), (Color::R, 4.into())].into();
    }
    // `seats`: which of the first game's players each seat of `game` is.
    let run = |game: &mut Game, seats: &[PlayerId], script: &str| {
        let place = |seat| seats.iter().position(|kept| *kept == PlayerId(seat));
        let used = named.iter().filter(|(tag, ..)| script.contains(tag));
        let next = place(1).unwrap().to_string();
        let script = used.fold(
            script.replace("NEXT", &next),
            |script, (tag, seat, name)| {
                let seat = place(*seat).unwrap() as u8;
                script.replace(tag, &id(game, &cards, seat, name).to_string())
            },
        );
        exec(game, &script);
    };
    let play = |spell, target| format!("cast {spell}; t {target}; finish; settle_stack; ");
    let ripple = |target| play("RIPPLE", target);
    let apart = ripple("BOOTS") + "pass; " + &play("OTHER", "BEARS");
    let stolen = "pass 2; ".to_owned() + &play("BLIND", "DREADMAW") + &ripple("DREADMAW");
    let held = |target| play("CONTROL", target) + &ripple(target);
    let freed = "to_turn 3; to_turn 2; to Main; play NATURALIZE t=CONTROL check; chk ctrl ";
    let (given, own) = (&format!("{freed}GIVEN="), &format!("{freed}OWN="));
    let boots = "to_turn 3; chk phased BOOTS=";
    let sooner = "to_turn NEXT; chk phased DREADMAW=";
    let theirs = "to_turn 0; chk phased DREADMAW=n; chk ctrl DREADMAW=";
    let (gone, ended) = ("concede 0; req", "to_turn 3; to Main");
    let phase_in = |at| vec![(card(at), DropKind::PhaseIn)];
    let lasting = |at| vec![(card(at), DropKind::LastingEffect)];
    for (script, named, then, here, loaded) in [
        (apart, phase_in("0"), boots, "y", "n"),
        (stolen.clone() + gone, phase_in("1"), sooner, "n", "y"),
        (stolen + ended, lasting("1"), theirs, "2", "0"),
        (held("GIVEN"), lasting("3"), given, "2", "0"),
        (held("OWN"), vec![], own, "0", "0"),
    ] {
        let mut g = start(&cards, &board);
        let all: Vec<_> = g.seating().all().collect();
        run(&mut g, &all, &script);
        let out = exported(&g);
        let rows = out.dropped.iter().map(|row| (row.at.clone(), row.kind));
        let kinds = [DropKind::LastingEffect, DropKind::PhaseIn];
        let rows: Vec<_> = rows.filter(|(_, kind)| kinds.contains(kind)).collect();
        assert_eq!(rows, named, "{script}");
        run(&mut g, &all, &format!("{then}{here}"));
        let mut kept = start(&cards, &out.board);
        run(&mut kept, &out.seats, &format!("{then}{loaded}"));
    }
}

/// CR 614.12a, 708.8: turned face up, a manifested card was never asked.
#[test]
fn a_card_that_chose_nothing_exports_and_loads() {
    let cards = catalog(&[REALMWALKER]);
    let mut board = sent(
        Board::from_catalog(cards.clone(), "board")
            .battlefield(2, "Realmwalker")
            .libraries("Island", 1),
    );
    board.battlefield[0].face_down = Some(BoardFaceDown::Manifest);
    player(&mut board, 2).mana = [(Color::G, 3.into())].into();
    let mut g = start(&cards, &board);
    let walker = id(&g, &cards, 2, "Realmwalker");
    exec(&mut g, &format!("face_up_cost {walker}; finish; req"));
    let out = exported(&g);
    assert_eq!(out.dropped, []);
    let shown = &out.board.battlefield[0];
    assert_eq!((shown.face_down, shown.nothing_chosen), (None, true));
    let loaded = start(&cards, &out.board);
    check(&loaded, &format!("pt {walker}=2/3"));
    assert_eq!(exported(&loaded), out);

    // CR 106.5: mana of a color never chosen is no mana.
    let cards = catalog(&[UTOPIA_SPRAWL]);
    let mut board = sent(
        Board::from_catalog(cards.clone(), "board")
            .battlefield(2, "Forest")
            .battlefield(2, "Utopia Sprawl")
            .libraries("Island", 1),
    );
    board.battlefield[1].attached_to = host("0");
    board.battlefield[1].nothing_chosen = true;
    let mut g = start(&cards, &board);
    let forest = id(&g, &cards, 2, "Forest");
    exec(&mut g, &format!("mana {forest}; req; recover"));
    check(&g, "stack=0; mana 2=G:1");
}

/// CR 613.7: Anger is younger than the Aura that removes the Bears' abilities.
#[test]
fn a_younger_grant_from_a_graveyard_is_named() {
    let cards = catalog(&[TRANSFORMATION, ANGER]);
    let mut board = sent(
        Board::from_catalog(cards.clone(), "board")
            .battlefield(2, "Grizzly Bears")
            .battlefield(2, "Kenrith's Transformation")
            .battlefield(2, "Colossal Dreadmaw")
            .battlefield(2, "Anger")
            .battlefield(2, "Mountain")
            .hand(2, "Murder")
            .libraries("Island", 1),
    );
    board.battlefield[1].attached_to = host("0");
    player(&mut board, 2).mana = [(Color::B, 3.into())].into();
    let mut g = start(&cards, &board);
    let script = "cast [Murder]; t [Anger]; finish; settle_stack; chk has_kw [Grizzly Bears]=Haste";
    run(&mut g, &cards, script);
    let out = exported(&g);
    assert_eq!(
        out.dropped,
        [dropped(card("0"), None, DropKind::AbilityOrder)]
    );
    let mut loaded = start(&cards, &out.board);
    run(&mut loaded, &cards, "chk no_kw [Grizzly Bears]=Haste");
}

/// The cards a permanent exiled, by their handles.
fn exiled(handles: &[&str]) -> Option<Vec<BoardHandle>> {
    let handles = handles.iter().map(|handle| BoardHandle((*handle).into()));
    Some(handles.collect())
}

/// CR 607.2a, 607.3, 610.3: each card comes back to its owner, whoever's
/// ability exiled it, and one no permanent names stays.
#[test]
fn exiled_cards_return_when_what_exiled_them_leaves() {
    let raws = [OBLIVION_RING, BANISHING_LIGHT, NATURALIZE];
    let places = "2B Oblivion Ring; 2B Banishing Light; 0E Grizzly Bears; 1E Colossal Dreadmaw; 3E Sol Ring; 0E Isamaru, Hound of Konda; 2H Naturalize; libs Island*2";
    let (cards, mut board) = on_board(&raws, places);
    player(&mut board, 2).mana = [(Color::G, 2.into())].into();
    board.battlefield[0].exiled_with = exiled(&["2", "3"]);
    // Whether each seat's Sol Ring names Banishing Light as holding it.
    let held = |g: &Game| {
        [0, 1, 2, 3].map(|seat| {
            let rows = g.observe_seat(seat).view.objects;
            let row = |name| rows.iter().find(|o| o.oracle_id == oracle_id(&cards, name));
            let ring = row("Sol Ring").unwrap();
            assert_eq!(ring.exiled_by.is_some(), ring.exiled_until_it_leaves);
            ring.exiled_by.is_some()
                && ring.exiled_by == row("Banishing Light").map(|o| o.handle.clone())
        })
    };
    for (by_light, leaves, [ring, light]) in [
        (&["4"][..], "Oblivion Ring", ["B", "E"]),
        (&["4"], "Banishing Light", ["E", "B"]),
        (&[], "Banishing Light", ["E", "E"]),
    ] {
        board.battlefield[1].exiled_with = exiled(by_light);
        let mut g = loaded_as_sent(&cards, &board);
        assert_eq!(held(&g), [!by_light.is_empty(); 4]);
        let script = format!(
            "chk stack=0; restore; cast [Naturalize]; t [{leaves}]; finish; settle_stack; recover; chk zone [Isamaru, Hound of Konda]=E; \
             chk zone [Grizzly Bears]={ring}; chk zone [Colossal Dreadmaw]={ring}; chk ctrl [Colossal Dreadmaw]=1; chk zone [Sol Ring]={light}; chk ctrl [Sol Ring]=3"
        );
        run(&mut g, &cards, &script);
        assert_eq!(held(&g), [!by_light.is_empty() && light == "E"; 4]);
    }
}

#[test]
fn a_card_exiled_in_a_game_exports_with_what_exiled_it() {
    let places = "0B Grizzly Bears; 2H Oblivion Ring; 2H Naturalize; libs Island*2";
    let (cards, mut board) = on_board(&[OBLIVION_RING, NATURALIZE], places);
    player(&mut board, 2).mana = [(Color::W, 3.into()), (Color::G, 2.into())].into();
    let mut g = start(&cards, &board);
    let script = "cast [Oblivion Ring]; finish; choice; pickc [Grizzly Bears]; settle_stack; chk zone [Grizzly Bears]=E";
    run(&mut g, &cards, script);
    let out = exported(&g);
    assert_eq!(out.dropped, []);
    let script = "cast [Naturalize]; t [Oblivion Ring]; finish; settle_stack; chk zone [Grizzly Bears]=B; chk ctrl [Grizzly Bears]=0";
    run(&mut loaded_as_sent(&cards, &out.board), &cards, script);
    // Only a board's own answer stands for the move that exiled a card.
    let unmoved = |state: &mut serde_json::Value| {
        let link = state["linked_exile"][0].as_object_mut().unwrap();
        link.remove("movement").unwrap();
    };
    reject_forged(&g, unmoved, "linked exile");
}

/// CR 607.2a, 702.140e: the pile has the abilities of the card under its top.
#[test]
fn a_mutated_permanent_uses_what_a_card_under_it_exiled() {
    let raws = [HERON, DARK_IMPOSTOR, VAMPIRE_HOUNDS];
    let places =
        "2B Dreamtail Heron; 2B Dark Impostor; 0E Vampire Hounds; 2H Grizzly Bears; libs Island*2";
    let (cards, mut board) = on_board(&raws, places);
    cover(&mut board, 0);
    board.battlefield[0].exiled_with = exiled(&["2"]);
    let script =
        "act_grant [Dark Impostor]; pickc [Grizzly Bears]; settle; chk pt [Dark Impostor]=5/6";
    run(&mut loaded_as_sent(&cards, &board), &cards, script);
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
    let places = "2B Oblivion Ring*2; 2B Hostage Taker; 2B Isochron Scepter; 2B Sol Ring; \
                 0E Grizzly Bears; 2E Brazen Borrower; 2E Demon Bolt; 3E Lightning Bolt; libs Island*1";
    let (cards, mut board) = on_board(&raws, places);
    player(&mut board, 0).exile[0].exiled = None;
    let exile = &mut player(&mut board, 2).exile;
    exile[0].exiled = Some(BoardExile::OnAdventure { by: None });
    exile[1].exiled = Some(BoardExile::Foretold { this_turn: false });
    let asks = |at, ask| (card(at), RemembersExiledCard { ask });
    let any = || exiled(&["5", "8"]);
    board.battlefield[1].exiled_with = exiled(&["8"]);
    board.battlefield[3].exiled_with = exiled(&["5"]);
    board.battlefield[4].exiled_with = exiled(&[]);
    let expected = [
        asks("0", any()),
        (card("2"), RemembersEffect),
        asks("2", any()),
        asks("3", exiled(&["8"])),
        (card("4"), BadValue),
    ];
    assert_eq!(refused(&cards, &board), expected);
    board.battlefield[0].exiled_with = exiled(&["8"]);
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

/// CR 603.8, 610.3, 707.2, 723.3c: no card these tokens copy is in the game.
#[test]
fn a_token_copy_has_all_of_its_cards_text() {
    let raws = [
        BANISHING_LIGHT,
        NATURALIZE,
        DARK_DEPTHS,
        FIRESINGER,
        CAPTIVE,
    ];
    let places = "2B Banishing Light; 2B Dark Depths; 2B Blazing Firesinger; 2B Ulvenwald Captive; \
                  0E Grizzly Bears; 2H Naturalize; libs Island*2";
    let (cards, mut board) = on_board(&raws, places);
    player(&mut board, 2).mana = [(Color::R, 6.into()), (Color::G, 2.into())].into();
    for permanent in &mut board.battlefield {
        if let BoardPermanentKind::Card { oracle_id } = &permanent.kind {
            permanent.kind = copy_of(oracle_id, None);
        }
    }
    board.battlefield[0].exiled_with = exiled(&["4"]);
    board.battlefield[1].counters = vec![("ice".into(), 1.into())];
    board.battlefield[2].prepared = true;
    board.battlefield[3].back_face = true;
    let mut g = loaded_as_sent(&cards, &board);
    let other = oracle_id(&cards, "Naturalize");
    let forge = |state: &mut serde_json::Value| {
        state["tokens"][(1_u32 << 31).to_string()]["spec"]["board_oracle_id"] = other.into();
    };
    reject_forged(&g, forge, "snapshot board token");
    let script = "chk pt T3=4/6; recover; cast [Naturalize]; t T0; finish; settle_stack; chk zone T0=gone; chk zone [Grizzly Bears]=B; \
                  act T1; finish; settle; chk zone T1=gone; chk tok 2:Marit Lage=1; cast T4; finish; recover; settle_stack; chk prepared T2=n";
    run(&mut g, &cards, script);
}

/// CR 707.2, 707.8a: only the copy of a Clone lacks the Captive's other face.
#[test]
fn a_token_copy_made_in_a_game_exports_and_is_copied_again() {
    let places =
        "2B Ulvenwald Captive; 2H Cackling Counterpart*2; 2H Clone; 2H Murder; libs Island*2";
    let (cards, mut board) = on_board(&[CAPTIVE, CACKLING_COUNTERPART, CLONE], places);
    let mana = [Color::U, Color::B, Color::G].map(|color| (color, 20.into()));
    player(&mut board, 2).mana = mana.into();
    let mut g = start(&cards, &board);
    let counterpart = ids(&g, &cards, 2, "Cackling Counterpart")[0];
    let script = format!(
        "cast {counterpart}; t [Ulvenwald Captive]; finish; settle_stack; cast [Clone]; finish; choice; pickc [Ulvenwald Captive]; settle_stack; \
         cast {}; t [Clone]; finish; settle_stack; cast [Murder]; t [Ulvenwald Captive]; finish; settle_stack",
        counterpart + 1
    );
    run(&mut g, &cards, &script);
    let mut out = exported(&g);
    let token = BoardSubject::Card(out.board.battlefield[2].handle.clone());
    let source = Some(oracle_id(&cards, "Cackling Counterpart"));
    assert_eq!(
        out.dropped,
        [dropped(token, source, DropKind::CopiedValues)]
    );

    out.board.battlefield.truncate(1);
    let caster = player(&mut out.board, 2);
    caster.hand = std::mem::take(&mut caster.graveyard);
    let mut again = start(&cards, &out.board);
    let script = format!(
        "cast {counterpart}; t T0; finish; settle_stack; act T1; finish; settle_stack; chk pt T1=4/6; recover"
    );
    run(&mut again, &cards, &script);
}

/// CR 111.10i, 702.145c, 732.1: a kept board keeps that it is night, the
/// werewolf it turned and an Incubator, front face up and turned.
#[test]
fn a_night_with_an_incubator_exports_and_loads() {
    const BEAST: &str = record!("7fbb9547-a805-4768-8574-e283e64600a4");
    const RUFFIAN: &str = record!("73a3b9a1-37a0-469a-9557-8c118a1ee78f");
    const CELESTUS: &str = record!("c0ad2b5f-066b-424b-bddf-d3014731e599");
    let places = "2H Converter Beast; 2B Tavern Ruffian; 2B The Celestus; libs Island*2";
    let (cards, mut board) = on_board(&[BEAST, RUFFIAN, CELESTUS], places);
    player(&mut board, 2).mana = [(Color::G, 20.into())].into();
    let mut g = start(&cards, &board);
    run(
        &mut g,
        &cards,
        "cast [Converter Beast]; finish; settle_stack; act [The Celestus]; finish; to_choice; flag n; settle_stack",
    );
    let night = "chk pt [Tavern Ruffian]=6/5; chk tok 2:Incubator Token=1";
    let mut again = start(&cards, &exported(&g).board);
    run(
        &mut again,
        &cards,
        &format!("{night}; chk ctr T0:+1=5; act T0; finish; settle_stack; chk pt T0=5/5; recover"),
    );
    let mut turned = start(&cards, &exported(&again).board);
    run(
        &mut turned,
        &cards,
        "chk pt [Tavern Ruffian]=6/5; chk pt T0=5/5; chk subtypes T0=Phyrexian; recover",
    );
}

/// CR 607.2a, 707.2, 707.8, 707.9a: no card these copy is in the game, and
/// off the battlefield each is its own card again.
#[test]
fn a_card_that_is_a_copy_plays_on_and_leaves_as_itself() {
    let raws = [
        CLONE,
        COPY_ENCHANTMENT,
        PHYREXIAN_METAMORPH,
        PHANTASMAL_IMAGE,
        BANISHING_LIGHT,
        CAPTIVE,
        SPIKED_CORRIDOR,
        NATURALIZE,
    ];
    let places = "2B Clone*2; 2B Copy Enchantment; 2B Phyrexian Metamorph; 2B Phantasmal Image; \
                  0E Isamaru, Hound of Konda; 2H Lightning Bolt; 2H Murder; 2H Naturalize; libs Island*2";
    let (cards, mut board) = on_board(&raws, places);
    let mana = [Color::U, Color::B, Color::R, Color::G].map(|color| (color, 20.into()));
    player(&mut board, 2).mana = mana.into();
    let bear = "Grizzly Bears";
    let originals = [bear, bear, "Banishing Light", "Ulvenwald Captive", bear];
    for (permanent, name) in board.battlefield.iter_mut().zip(originals) {
        if let BoardPermanentKind::Card { oracle_id: own } = &permanent.kind {
            permanent.kind = copy_of(oracle_id(&cards, name), Some(own));
        }
    }
    let dies = "When this token dies, it deals 1 damage to any target.";
    let maker = [oracle_id(&cards, "Spiked Corridor")];
    add_token(&mut board, ("Devil", Color::R), Some(1), dies, &maker);
    let token = board.battlefield.pop().unwrap().kind;
    if let (BoardPermanentKind::Copy { of, .. }, BoardPermanentKind::Token(mut token)) =
        (&mut board.battlefield[1].kind, token)
    {
        (token.name, token.keywords) = ("Devil Token".into(), Some(vec![]));
        *of = BoardCopyOf::Token(token);
    }
    board.battlefield[2].exiled_with = exiled(&["5"]);
    board.battlefield[3].back_face = true;

    let mut g = loaded_as_sent(&cards, &board);
    let metamorph = g.obj(id(&g, &cards, 2, "Phyrexian Metamorph"));
    assert!((g.characteristics(metamorph).unwrap()).has_type(CardKind::Artifact));
    let clones = ids(&g, &cards, 2, "Clone");
    let (bears, devil) = (clones[0], clones[1]);
    let script = format!(
        "chk stack=0; chk pt {bears}=2/2; chk pt {devil}=1/1; chk pt [Phyrexian Metamorph]=4/6; recover; \
         cast [Murder]; t {bears}; finish; settle_stack; chk zone {bears}=G2; \
         cast [Naturalize]; t [Copy Enchantment]; finish; settle_stack; chk zone [Copy Enchantment]=G2; chk zone [Isamaru, Hound of Konda]=B; \
         cast [Lightning Bolt]; t {devil}; finish; to_choice; t [Phantasmal Image]; settle_stack; chk zone [Phantasmal Image]=G2; recover"
    );
    run(&mut g, &cards, &script);

    // CR 707.3: the Clone's own text doesn't make it an artifact.
    let mut out = exported(&g);
    assert_eq!(out.dropped, []);
    let caster = player(&mut out.board, 2);
    caster.hand = std::mem::take(&mut caster.graveyard);
    let mut again = start(&cards, &out.board);
    let script = format!(
        "cast {bears}; finish; choice; pickc [Phyrexian Metamorph]; settle_stack; chk pt {bears}=4/6"
    );
    run(&mut again, &cards, &script);
    let out = exported(&again);
    let source = Some(oracle_id(&cards, "Clone"));
    let expected = [dropped(card("0"), source, DropKind::CopiedValues)];
    assert_eq!(out.dropped, expected);
}
