//! CR 614.1d, 614.12, 616.1: prospective card and token entry, including
//! the common prior for simultaneous movement and an independent payment.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const AUTHORITY: &str = record!("55f3c721-e13a-406e-bc8e-d6cdc91ac477");
const BLIND_OBEDIENCE: &str = record!("5d998c09-7d89-4265-ada4-6d80cbf56dae");
const MARCH_OF_THE_MACHINES: &str = record!("51092634-308e-4779-aa51-182715dbc734");
const RAPACIOUS_DRAGON: &str = record!("0944ec2e-1dd9-459f-8f1d-667242cf52fe");
const HUMILITY: &str = record!("ed7bdb3e-5c51-4547-9266-76a791e0b2b0");
const IMPOSING_SOVEREIGN: &str = record!("4bba3663-7f3c-4589-88aa-cf0bfe36b171");
const DIREGRAF_GHOUL: &str = record!("6048fc70-0dcc-4b54-977d-16e240225f82");
const ROOT_MAZE: &str = record!("2f4abc5e-5aad-455e-b1ec-137d7ac4a10c");
const ORB: &str = record!("2c24b7c3-7c90-4109-a4aa-d9cae6febf34");
const GHOSTLY_FLICKER: &str = record!("ad0070db-6454-41cb-861f-8f5b8fc2a3b8");
const FROZEN_AETHER: &str = record!("32452ccf-88c7-41d6-93e5-15d31f29726d");
const STOMPING_GROUND: &str = record!("16052b52-ade1-406f-a06b-ce7ea607fb63");
const REANIMATE: &str = record!("a044474a-cd72-4e9d-bd8d-a08f2de9cdc0");

fn board(records: &[&str]) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for record in records {
        let result = mtg_witness::compile_pinned(record);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("entry replacement fixture rejected: {result:?}");
        };
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "prospective-entry")
        .seats(2)
        .step(TurnStep::PrecombatMain)
}

fn game(board: Board) -> Game {
    Game::with_trace(board.libraries("Island", 5).prepare(), TraceMode::Detailed)
}

fn entrant(game: &Game, card: u32) -> &Object {
    let object = game.current(Driver::object(game, card)).unwrap();
    assert_eq!(object.zone, Zone::Battlefield);
    object
}

fn cast(game: &mut Game, card: u32, mana: &[u32]) {
    Driver::cast(game, CardId(card));
    Driver::pay(game, mana);
    resolve(game);
}

fn resolve(game: &mut Game) {
    for _ in 0..32 {
        let decision = Driver::request(game, 1);
        match decision.reason {
            Reason::Priority if game.state.rules.stack.is_empty() => return,
            Reason::Priority => Driver::pass(game),
            Reason::OptionalEffect => choose_payment(game, &decision, Flag::Decline),
            _ => panic!("unexpected decision: {decision:?}"),
        }
    }
    panic!("stack did not resolve");
}

fn choose_payment(game: &mut Game, decision: &Decision<Rules>, flag: Flag) {
    let answer = decision.pick_one(&Candidate::Flag { flag }).unwrap();
    game.respond(decision.player, decision.id, answer).unwrap();
}

#[test]
fn authority_matches_an_artifact_only_when_it_would_be_a_creature() {
    for animated in [false, true] {
        let mut board = board(&[AUTHORITY, MARCH_OF_THE_MACHINES])
            .permanent_or_hand("Authority of the Consuls", 1, 1, false)
            .permanent_or_hand("Sol Ring", 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 0, 0, true)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false)
            .permanent_or_hand("Forest", 0, 0, false);
        if animated {
            board = board.permanent_or_hand("March of the Machines", 1, 1, false);
        }
        let mut g = game(board);
        let life = g.state.rules.players[1].life.clone();
        cast(&mut g, 1, &[3]);
        let ring = entrant(&g, 1);
        let facts = g.characteristics(ring.id).unwrap();
        assert!(facts.has_type(CardKind::Artifact));
        assert_eq!(facts.has_type(CardKind::Creature), animated);
        assert_eq!(ring.tapped, animated);
        cast(&mut g, 2, &[4, 5]);
        assert!(entrant(&g, 2).tapped);
        let mut expected_life = life;
        expected_life.add(&(if animated { 2 } else { 1 }).into());
        assert_eq!(g.state.rules.players[1].life, expected_life);
        assert_recoverable((&g).into());
    }
}

#[test]
fn blind_obedience_applies_the_same_scope_to_cards_and_treasure_tokens() {
    for controller in [0, 1] {
        let mut board = board(&[BLIND_OBEDIENCE, RAPACIOUS_DRAGON])
            .permanent_or_hand("Blind Obedience", controller, controller, false)
            .permanent_or_hand("Sol Ring", 0, 0, true)
            .permanent_or_hand("Rapacious Dragon", 0, 0, true);
        for _ in 0..6 {
            board = board.permanent_or_hand("Mountain", 0, 0, false);
        }
        let mut g = game(board);
        cast(&mut g, 1, &[3]);
        cast(&mut g, 2, &[4, 5, 6, 7, 8]);
        let tapped = controller == 1;
        assert_eq!(entrant(&g, 1).tapped, tapped);
        assert_eq!(entrant(&g, 2).tapped, tapped);
        let treasures: Vec<_> = g
            .state
            .rules
            .tokens
            .keys()
            .map(|card| g.current(g.object_id(*card).unwrap()).unwrap())
            .collect();
        assert_eq!(treasures.len(), 2);
        for treasure in treasures {
            let facts = g.characteristics(treasure.id).unwrap();
            assert!(facts.has_type(CardKind::Artifact));
            assert!(!facts.has_type(CardKind::Creature));
            assert_eq!(treasure.controller, PlayerId(0));
            assert_eq!(treasure.zone, Zone::Battlefield);
            assert_eq!(treasure.tapped, tapped);
        }
        assert_recoverable((&g).into());
    }
}

#[test]
fn incoming_control_and_ability_loss_are_read_at_entry() {
    for humility in [false, true] {
        let mut setup = board(&[IMPOSING_SOVEREIGN, HUMILITY, REANIMATE])
            .permanent_or_hand("Imposing Sovereign", 1, 1, false)
            .permanent_or_hand("Reanimate", 0, 0, true)
            .card(
                "Grizzly Bears",
                1,
                1,
                Zone::Graveyard { owner: PlayerId(1) },
            )
            .permanent_or_hand("Swamp", 0, 0, false);
        if humility {
            setup = setup.permanent_or_hand("Humility", 1, 1, false);
        }
        let mut g = game(setup);
        let bear = Driver::object(&g, 2);
        Driver::cast(&mut g, CardId(1));
        Driver::pick_object(&mut g, bear);
        Driver::pay(&mut g, &[3]);
        resolve(&mut g);
        let bear = entrant(&g, 2);
        assert_eq!(bear.controller, PlayerId(0));
        assert_eq!(g.state.rules.cards[&bear.id.card].owner, PlayerId(1));
        assert_eq!(bear.tapped, !humility);
        assert_recoverable((&g).into());

        // CR 614.12: Humility also removes the entering permanent's
        // ability before it can modify its own entry.
        let mut setup = board(&[DIREGRAF_GHOUL, HUMILITY])
            .permanent_or_hand("Diregraf Ghoul", 0, 0, true)
            .permanent_or_hand("Swamp", 0, 0, false);
        if humility {
            setup = setup.permanent_or_hand("Humility", 1, 1, false);
        }
        let mut g = game(setup);
        cast(&mut g, 0, &[1]);
        assert_eq!(entrant(&g, 0).tapped, !humility);
        assert_recoverable((&g).into());
    }
}

#[test]
fn an_entering_orb_cannot_affect_itself_or_a_simultaneous_peer() {
    let mut g = game(
        board(&[ORB, GHOSTLY_FLICKER])
            .permanent_or_hand("Ghostly Flicker", 0, 0, true)
            .permanent_or_hand("Orb of Dreams", 0, 0, false)
            .permanent_or_hand("Sol Ring", 0, 0, false)
            .permanent_or_hand("Sol Ring", 0, 0, true)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false)
            .permanent_or_hand("Island", 0, 0, false),
    );
    let prior = [Driver::object(&g, 1), Driver::object(&g, 2)];
    Driver::cast(&mut g, CardId(0));
    let decision = Driver::request(&mut g, 1);
    let picks = prior
        .map(|object| decision.index(&Candidate::Object { object }).unwrap())
        .to_vec();
    let answer = Answer::Pick { picks: vec![picks] };
    g.respond(decision.player, decision.id, answer).unwrap();
    Driver::pay(&mut g, &[4, 5, 6]);
    resolve(&mut g);
    let returned = prior.map(|old| {
        let object = entrant(&g, old.card.0);
        assert_eq!(object.id.incarnation, old.incarnation + 2);
        assert!(!object.tapped);
        object.id
    });
    assert!(g.trace().batches().any(|batch| {
        matches!(batch.group, EventGroup::Simultaneous { .. })
            && batch
                .occurrences
                .iter()
                .flat_map(|result| result.actual.moves())
                .filter(|movement| movement.destination == Zone::Battlefield)
                .map(|movement| movement.successor)
                .eq(returned)
    }));
    cast(&mut g, 3, &[7]);
    assert!(entrant(&g, 3).tapped);
    let ring = entrant(&g, 3).id;
    assert!(!g.trace().occurrences().any(|result| {
        matches!(result.proposed, ProposedEvent::Tap { object } if object == ring)
    }));
    assert_recoverable((&g).into());
}

#[test]
fn equivalent_tap_modifiers_leave_the_shock_land_payment_available() {
    for (maze, aether, flag) in [
        (true, false, Flag::Accept),
        (false, true, Flag::Accept),
        (true, true, Flag::Accept),
        (true, true, Flag::Decline),
    ] {
        let mut setup = board(&[ROOT_MAZE, FROZEN_AETHER, STOMPING_GROUND])
            .permanent_or_hand("Stomping Ground", 0, 0, true)
            .permanent_or_hand("Sol Ring", 0, 0, true)
            .permanent_or_hand("Island", 0, 0, false);
        if maze {
            setup = setup.permanent_or_hand("Root Maze", 0, 0, false);
        }
        if aether {
            setup = setup.permanent_or_hand("Frozen Aether", 1, 1, false);
        }
        let mut g = game(setup);
        let mut life = g.state.rules.players[0].life.clone();
        let land = Driver::object(&g, 0);
        Driver::action(&mut g, Action::PlayLand { object: land });
        let decision = Driver::request(&mut g, 1);
        assert_eq!(decision.reason, Reason::OptionalEffect);
        assert_recoverable_pending(&g);
        choose_payment(&mut g, &decision, flag);
        assert_eq!(Driver::request(&mut g, 1).reason, Reason::Priority);
        let played = entrant(&g, 0);
        assert_ne!(played.id, land);
        assert!(played.tapped);
        if flag == Flag::Accept {
            life.subtract(&2.into());
        }
        assert_eq!(g.state.rules.players[0].life, life);
        cast(&mut g, 1, &[2]);
        assert!(entrant(&g, 1).tapped);
        assert_recoverable((&g).into());
    }
}
