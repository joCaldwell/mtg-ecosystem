//! current-cut zone changes performed by the shared evaluator.
//! CR 110.2a, 400.3, 400.7, 401.4, 603.2, 608.2b-c, 608.2h, 701.24a:
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::Definition;
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const SWORDS: &str = record!("b1544f21-7e98-461b-aed5-e748b0168c52");
const REANIMATE: &str = record!("a044474a-cd72-4e9d-bd8d-a08f2de9cdc0");
const EXCLUSION_MAGE: &str = record!("fd28fe55-36cd-4242-8dd4-edb58fbb9895");
const RUN_AGROUND: &str = record!("6ef9bf18-6b09-4398-a502-6867d999ab0c");
const MALANTHROPE: &str = record!("0f99e921-61e7-4fc8-8115-4162712b4737");
const CLOUDSHIFT: &str = record!("6879f5ce-7a1b-4606-bad1-885779b0d456");
const FLICKER: &str = record!("19ea326f-45ff-4bc0-a957-7d3f22dd8c6f");
const RESTORATION_ANGEL: &str = record!("dfbd3afc-9905-4cff-a4f4-df08a4d0a7fa");
const HOARD_SMELTER: &str = record!("cf9db2be-3c95-45a2-ab85-694e3bd3bf1d");
const PACIFISM: &str = record!("5f5e0b10-c8cf-450c-bfd3-bcb0528ec330");
const SILHANA_LEDGEWALKER: &str = record!("5b15dcac-38dc-4957-bc01-40153ea07559");
const SYPHON_FLESH: &str = record!("bc7c3151-ad07-429a-8af8-e4f24b7d9f6b");
const KAYAS_WRATH: &str = record!("bc8de6c7-c69d-4add-8f25-825d945874f9");
const REST_IN_PEACE: &str = record!("087f9ad7-e74f-40e2-8102-1ed2925d0418");

fn lowered(raw: &str) -> Definition {
    let result = mtg_witness::compile_pinned(raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("frozen evaluated move witness failed: {result:?}");
    };
    *definition
}

/// Each frozen card compiles and every one of its moves occupies the
/// evaluated cell or one of the two reviewed higher-tier labels.
fn board(cards: &[&str]) -> Board {
    let moves = cards.iter().map(|raw| lowered(raw)).collect();
    board_of(moves, &[])
}

/// `moves` carry a move; `others` are frozen cards without one.
fn board_of(moves: Vec<Definition>, others: &[&str]) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for definition in moves {
        catalog.definitions.push(definition);
    }
    catalog
        .definitions
        .extend(others.iter().map(|raw| lowered(raw)));
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "r5-evaluated-moves")
        .step(TurnStep::PrecombatMain)
        .seed([41; 32])
}

fn checked(g: &Game) {
    assert_restorable(g);
}

fn observation(g: &Game, seat: u8) -> Observation {
    let QueryResult::Complete(QueryValue::Observation(o)) =
        g.observe(PlayerId(seat), Budget::unlimited())
    else {
        panic!("missing observation for seat {seat}");
    };
    o
}

/// Pass priority until the stack is empty, recovering at the end.
fn settle(g: &mut Game) {
    settle_at(g, 1);
}

fn settle_at(g: &mut Game, quantum: u64) {
    for _ in 0..32 {
        let d = Driver::request(g, quantum);
        assert_eq!(d.reason, Reason::Priority, "{d:?}");
        if g.state.rules.stack.is_empty() {
            checked(g);
            assert_recoverable((&*g).into());
            return;
        }
        Driver::pass(g);
    }
    panic!("no empty-stack priority");
}

/// Pass priority until a non-priority decision.
fn next_choice(g: &mut Game) -> Decision<Rules> {
    next_choice_at(g, 1)
}

fn next_choice_at(g: &mut Game, quantum: u64) -> Decision<Rules> {
    for _ in 0..32 {
        let d = Driver::request(g, quantum);
        if d.reason != Reason::Priority {
            checked(g);
            return d;
        }
        Driver::pass(g);
    }
    panic!("no resolution choice");
}

fn cast_at(g: &mut Game, card: u32, target: u32, lands: &[u32]) {
    Driver::cast(g, CardId(card));
    Driver::pick_object(g, Driver::object(g, target));
    Driver::pay(g, lands);
}

fn library(g: &Game, seat: u8) -> Vec<CardId> {
    g.state.rules.libraries[&PlayerId(seat)].clone()
}

#[test]
fn actual_movement_result_reenters_under_the_printed_controller() {
    for (raw, spell, controller, mana) in [
        (CLOUDSHIFT, "Cloudshift", PlayerId(0), &[2][..]),
        (FLICKER, "Flicker", PlayerId(1), &[2, 3][..]),
    ] {
        let mut game = Game::new(
            board(&[raw])
                .permanent_or_hand(spell, 0, 0, true)
                .permanent_or_hand("Grizzly Bears", 1, 0, false)
                .permanent_or_hand("Plains", 0, 0, false)
                .permanent_or_hand("Plains", 0, 0, false)
                .empty_libraries()
                .prepare(),
        );
        let prior = Driver::object(&game, 1);
        cast_at(&mut game, 0, 1, mana);
        settle(&mut game);
        let returned = Driver::object(&game, 1);
        assert_eq!(returned.incarnation, prior.incarnation + 2);
        assert_eq!(game.zone(returned), Some(Zone::Battlefield));
        assert_eq!(
            game.state.rules.objects[&returned.card].controller,
            controller
        );
    }
}

/// CR 303.4f, 400.7, 702.11b: an exiled Aura can choose a legal host
/// with hexproof as it returns.
#[test]
fn flickered_aura_chooses_a_new_host() {
    let mut game = Game::new(
        board_of(vec![lowered(FLICKER)], &[PACIFISM, SILHANA_LEDGEWALKER])
            .permanent_or_hand("Flicker", 0, 0, true)
            .permanent_or_hand("Pacifism", 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Silhana Ledgewalker", 1, 1, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    let first_host = Driver::object(&game, 2);
    let next_host = Driver::object(&game, 3);
    assert!(!game.targetable_by(next_host, PlayerId(0)));
    cast_at(&mut game, 1, 2, &[4, 5]);
    settle(&mut game);
    let aura = Driver::object(&game, 1);
    assert_eq!(
        game.current(aura).unwrap().attached_to,
        Some(AttachmentHost::Object(first_host))
    );

    cast_at(&mut game, 0, 1, &[6, 7]);
    let choice = next_choice(&mut game);
    assert_eq!(
        (choice.player, choice.reason),
        (PlayerId(0), Reason::EntryAttachment)
    );
    assert_eq!(game.zone(Driver::object(&game, 1)), Some(Zone::Exile));
    assert_recoverable((&game).into());
    Driver::pick_object(&mut game, next_host);
    settle(&mut game);
    let returned = Driver::object(&game, 1);
    assert_eq!(returned.incarnation, aura.incarnation + 2);
    assert_eq!(game.zone(returned), Some(Zone::Battlefield));
    assert_eq!(
        game.current(returned).unwrap().attached_to,
        Some(AttachmentHost::Object(next_host))
    );
    assert_recoverable((&game).into());
}

#[test]
fn declining_restoration_angel_does_not_perform_either_move() {
    let mut game = Game::new(
        board(&[RESTORATION_ANGEL])
            .permanent_or_hand("Restoration Angel", 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    let prior = Driver::object(&game, 1);
    Driver::cast(&mut game, CardId(0));
    Driver::pay(&mut game, &[2, 3, 4, 5]);
    assert!(matches!(
        next_choice(&mut game).reason,
        Reason::Targets { .. }
    ));
    Driver::pick_object(&mut game, prior);
    let ask = next_choice(&mut game);
    assert_eq!(ask.reason, Reason::OptionalEffect);
    assert_recoverable((&game).into());
    let mut accepted = restore_snapshot(&game, &game.snapshot().unwrap());
    for (game, flag) in [(&mut game, Flag::Decline), (&mut accepted, Flag::Accept)] {
        game.respond(
            ask.player,
            ask.id,
            ask.pick_one(&Candidate::Flag { flag }).unwrap(),
        )
        .unwrap();
        settle(game);
    }
    assert_eq!(Driver::object(&game, 1), prior);
    assert_eq!(
        Driver::object(&accepted, 1).incarnation,
        prior.incarnation + 2
    );
}

#[test]
fn a_later_pump_measures_the_destroyed_targets_mana_value() {
    let mut game = Game::new(
        board_of(vec![], &[HOARD_SMELTER])
            .permanent_or_hand("Hoard-Smelter Dragon", 0, 0, false)
            .permanent_or_hand("Sol Ring", 1, 1, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    let source = Driver::object(&game, 0);
    let target = Driver::object(&game, 1);
    let mut expected = game.characteristics(source).unwrap().power.unwrap();
    expected.add(&game.characteristics(target).unwrap().printed_mana_value());
    Driver::action(
        &mut game,
        Action::ActivateAbility {
            object: source,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    Driver::pick_object(&mut game, target);
    Driver::pay(&mut game, &[2, 3, 4, 5]);
    settle(&mut game);
    let destroyed = Driver::object(&game, 1);
    assert_eq!(
        game.zone(destroyed),
        Some(Zone::Graveyard { owner: PlayerId(1) })
    );
    assert_eq!(game.characteristics(source).unwrap().power, Some(expected));
}

/// CR 400.3, 608.2h: exiling a creature another player owns puts it in
/// exile; its last-known controller gains life equal to its last-known
/// power after it has left the battlefield.
#[test]
fn swords_reads_the_exiled_creatures_last_known_controller_and_power() {
    let mut g = Game::new(
        board(&[SWORDS])
            .permanent_or_hand("Swords to Plowshares", 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 1, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    let life = |g: &Game, seat: usize| g.state.rules.players[seat].life.clone();
    let before = (life(&g, 0), life(&g, 1));
    cast_at(&mut g, 0, 1, &[2]);
    settle(&mut g);
    assert_eq!(g.zone(Driver::object(&g, 1)), Some(Zone::Exile));
    let mut gained = before.0.clone();
    gained.add(&Quantity::from(2));
    assert_eq!((life(&g, 0), life(&g, 1)), (gained, before.1));
}

/// CR 110.2a, 603.2, 400.3: Reanimate puts an opponent's creature card
/// onto the battlefield under its caster's control, whose entry trigger
/// is that player's. Returning it later sends it to its owner's hand.
#[test]
fn reanimated_creature_triggers_for_its_controller_and_returns_to_its_owner() {
    let mut g = Game::new(
        board(&[REANIMATE, EXCLUSION_MAGE])
            .permanent_or_hand("Reanimate", 0, 0, true)
            .card(
                "Exclusion Mage",
                1,
                1,
                Zone::Graveyard { owner: PlayerId(1) },
            )
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Swamp", 0, 0, false)
            .permanent_or_hand("Unsummon", 0, 0, true)
            .permanent_or_hand("Island", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    let life = g.state.rules.players[0].life.clone();
    cast_at(&mut g, 0, 1, &[3]);
    let trigger = next_choice(&mut g);
    // The entry trigger's controller chooses its target: the opponent's
    // creature (CR 603.3d).
    assert_eq!(trigger.player, PlayerId(0));
    let bears = Driver::object(&g, 2);
    Driver::pick_object(&mut g, bears);
    settle(&mut g);
    let mage = Driver::object(&g, 1);
    assert_eq!(g.zone(mage), Some(Zone::Battlefield));
    assert_eq!(g.state.rules.objects[&mage.card].controller, PlayerId(0));
    assert_eq!(
        g.zone(Driver::object(&g, 2)),
        Some(Zone::Hand { owner: PlayerId(1) })
    );
    let mut lost = life;
    lost.subtract(&Quantity::from(3));
    assert_eq!(g.state.rules.players[0].life, lost);
    // CR 400.3: the stolen permanent goes to its owner's hand.
    cast_at(&mut g, 4, 1, &[5]);
    settle(&mut g);
    assert_eq!(
        g.zone(Driver::object(&g, 1)),
        Some(Zone::Hand { owner: PlayerId(1) })
    );
}

/// CR 400.2, 401.2, 402.3: in a four-player game a move from the battlefield
/// to a library tells every seat the same thing, and worlds that differ
/// only in another player's hand stay indistinguishable to the others.
#[test]
fn four_seat_moves_reveal_nothing_about_other_hidden_cards() {
    let world = |hidden: &str| {
        let mut g = Game::new(
            board(&[RUN_AGROUND])
                .permanent_or_hand("Run Aground", 0, 0, true)
                .permanent_or_hand("Grizzly Bears", 1, 1, false)
                .permanent_or_hand("Island", 0, 0, false)
                .permanent_or_hand("Island", 0, 0, false)
                .permanent_or_hand("Island", 0, 0, false)
                .permanent_or_hand("Island", 0, 0, false)
                .libraries("Forest", 2)
                .card(hidden, 2, 2, Zone::Hand { owner: PlayerId(2) })
                .prepare(),
        );
        cast_at(&mut g, 0, 1, &[2, 3, 4, 5]);
        settle(&mut g);
        assert_eq!(library(&g, 1).first(), Some(&CardId(1)));
        g
    };
    let (island, swamp) = (world("Island"), world("Swamp"));
    for viewer in [0, 1, 3] {
        assert_eq!(
            observation(&island, viewer),
            observation(&swamp, viewer),
            "viewer {viewer}"
        );
    }
    assert_ne!(observation(&island, 2), observation(&swamp, 2));
}

/// CR 608.2c, 608.2h, 406.2: "for each creature card exiled this way" reads
/// the cards the earlier step actually exiled, by their characteristics in
/// exile, once the whole graveyard has moved. A land card does not count.
#[test]
fn malanthrope_counts_the_creature_cards_exiled_this_way() {
    let graveyard = Zone::Graveyard { owner: PlayerId(1) };
    let mut g = Game::new(
        board(&[MALANTHROPE])
            .permanent_or_hand("Malanthrope", 0, 0, true)
            .card("Grizzly Bears", 1, 1, graveyard)
            .card("Grizzly Bears", 1, 1, graveyard)
            .card("Forest", 1, 1, graveyard)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .empty_libraries()
            .prepare(),
    );
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[4, 5, 6]);
    let target = next_choice(&mut g);
    assert_eq!(target.player, PlayerId(0));
    let opponent = target
        .candidates
        .iter()
        .find(|c| matches!(c, Candidate::Player { player } if *player == PlayerId(1)))
        .cloned()
        .expect("opponent target");
    let answer = target.pick_one(&opponent).unwrap();
    g.respond(target.player, target.id, answer).unwrap();
    settle(&mut g);
    for card in 1..4 {
        assert_eq!(g.zone(Driver::object(&g, card)), Some(Zone::Exile));
    }
    let malanthrope = Driver::object(&g, 0);
    assert_eq!(
        g.state.rules.objects[&malanthrope.card].plus_one_counters,
        Quantity::from(2)
    );
}

/// CR 701.8a, 701.21a, 608.2c, 608.2h: "destroyed/sacrificed this way"
/// reads each permanent the action moved off the battlefield, as it last
/// existed there. A creature Rest in Peace exiled instead still was (Kaya's
/// Wrath ruling, 2019-01-25); a stolen one counts for its controller.
#[test]
fn event_results_count_what_happened() {
    let bears = |b: Board, owner, controller| {
        b.permanent_or_hand("Grizzly Bears", owner, controller, false)
    };
    let wrath = board_of(vec![], &[KAYAS_WRATH, REST_IN_PEACE]).permanent_or_hand(
        "Kaya's Wrath",
        0,
        0,
        true,
    );
    let wrath = bears(bears(bears(wrath, 0, 0), 1, 0), 1, 1).permanent_or_hand(
        "Rest in Peace",
        1,
        1,
        false,
    );
    let syphon = board_of(vec![], &[SYPHON_FLESH]).permanent_or_hand("Syphon Flesh", 0, 0, true);
    let syphon = bears(bears(syphon, 1, 1), 0, 0);
    let observe = |g: &Game| {
        (
            g.state.rules.players[0].life.clone(),
            g.state.rules.tokens.len(),
        )
    };
    for (board, first, lands, gained, tokens) in [
        (wrath, 5, &["Plains", "Plains", "Swamp", "Swamp"][..], 2, 0),
        (syphon, 3, &["Swamp"; 5][..], 0, 1),
    ] {
        let board = lands
            .iter()
            .fold(board, |b, land| b.permanent_or_hand(land, 0, 0, false));
        let mut g = Game::new(board.empty_libraries().prepare());
        let (mut life, before) = observe(&g);
        life.add(&Quantity::from(gained));
        Driver::cast(&mut g, CardId(0));
        Driver::pay(
            &mut g,
            &(first..first + lands.len() as u32).collect::<Vec<_>>(),
        );
        // Each player's one sacrifice choice, then priority until it settles.
        while !matches!(&g.state.rules.frame, Frame::Priority) || !g.state.rules.stack.is_empty() {
            let d = Driver::request(&mut g, u64::MAX);
            match d.reason {
                Reason::Priority => Driver::pass(&mut g),
                _ => g
                    .respond(d.player, d.id, d.pick_one(&d.candidates[0]).unwrap())
                    .unwrap(),
            }
        }
        checked(&g);
        assert_eq!(observe(&g), (life, before + tokens));
    }
}
