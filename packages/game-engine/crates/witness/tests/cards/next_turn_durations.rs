//! CR 611.2a, 514.2: what a seat sees of an effect bounded by its
//! controller's next turn. "Until the end of your next turn" names the turn
//! it was made in, so a seat tells this turn's cleanup from the next one;
//! "until your next turn" ends as that turn begins.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::Definition;
use mtg_contracts::kir::{Until, definition_tiers};
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const CHASE_STEIN: &str = record!("161ff063-b784-43c7-b608-f78be3daa5b2");
const NEW_PRAHV_GUILDMAGE: &str = record!("5912d4b7-d18d-4619-a96b-d2615200971f");

const P0: PlayerId = PlayerId(0);
const P1: PlayerId = PlayerId(1);

fn lowered(raw: &str) -> Definition {
    let result = mtg_witness::compile_pinned(raw);
    let mtg_compiler::CompileResult::Lowered { definition } = result else {
        panic!("next-turn witness did not lower: {result:?}")
    };
    definition.validate().unwrap();
    definition_tiers(&definition).unwrap();
    *definition
}

fn catalog() -> Catalog {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for definition in [CHASE_STEIN, NEW_PRAHV_GUILDMAGE].map(lowered) {
        catalog
            .definitions
            .retain(|d| d.oracle_id != definition.oracle_id);
        catalog.definitions.push(definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog.validate().unwrap();
    catalog
}

/// Seat 0's precombat main phase of turn 1 with two seats. Each entry is
/// (name, controller, in hand); object ids follow the order.
fn game(cards: &[(&str, u8, bool)]) -> Game {
    let mut board = Board::new(catalog(), "sdk5-next-turn-durations")
        .step(TurnStep::PrecombatMain)
        .seats(2);
    for &(name, seat, hand) in cards {
        board = board.permanent_or_hand(name, seat, seat, hand);
    }
    Game::new(board.libraries("Island", 8).seed([5; 32]).prepare())
}

/// Every step leaves a restorable, recoverable state.
fn checked(g: &Game) {
    assert_restorable(g);
    assert_recoverable(g.into());
}

/// Pass priority, answering no decision but priority, until `holder`
/// holds priority on an empty stack in `active`'s `step`.
fn at(g: &mut Game, holder: PlayerId, active: PlayerId, step: TurnStep) {
    for _ in 0..512 {
        let d = Driver::request(g, u64::MAX);
        if d.reason == Reason::Priority
            && d.player == holder
            && g.state.rules.active == Some(active)
            && g.state.rules.turn.step == step
            && g.state.rules.stack.is_empty()
        {
            checked(g);
            return;
        }
        let answer = match d.reason {
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Attackers => d.attack(vec![]),
            ref reason => panic!("unexpected decision {reason:?}"),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("never reached {active:?} {step:?}");
}

/// Pass priority until the stack is empty again.
fn settle(g: &mut Game) {
    for _ in 0..64 {
        let d = Driver::request(g, u64::MAX);
        if d.reason == Reason::Priority && g.state.rules.stack.is_empty() {
            checked(g);
            return;
        }
        assert_eq!(d.reason, Reason::Priority, "unexpected decision");
        let answer = mtg_witness::temporary::pass(&d);
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("the stack never emptied");
}

fn activate(g: &mut Game, object: ObjectId, index: u32) {
    Driver::action(
        g,
        Action::ActivateAbility {
            object,
            ability: ActivatedAbilityIdentity::Printed { index },
        },
    );
}

/// Every effect duration `seat` sees, in effect order.
fn seen(g: &Game, seat: PlayerId) -> Vec<VisibleDuration> {
    let QueryResult::Complete(QueryValue::Observation(o)) = g.observe(seat, Budget::unlimited())
    else {
        panic!("observation unavailable");
    };
    o.view
        .effects
        .iter()
        .map(|effect| {
            let row = serde_json::to_value(effect).unwrap();
            serde_json::from_value(row["duration"].clone()).unwrap()
        })
        .collect()
}

fn through(turn: u64) -> VisibleDuration {
    VisibleDuration::ThroughTurnOf { player: P0, turn }
}

fn turn(g: &Game) -> u64 {
    g.state.rules.turn.number
}

/// CR 611.2a, 514.2: Chase Stein's controller activates it in seat 1's
/// turn M and again in its own turn N. In turn N both permissions are
/// visible, one made in M < N and one in N; only the second survives
/// turn N's cleanup, and it ends in seat 0's next cleanup. Both seats see
/// the same values, and a restore keeps them. Cards: 0 Chase Stein, 1-2
/// Islands in seat 0's hand.
#[test]
fn chase_steins_permissions_name_the_turn_each_was_made_in() {
    let cards = [
        ("Chase Stein, Runaway", 0, false),
        ("Island", 0, true),
        ("Island", 0, true),
    ];
    let mut g = game(&cards);
    let chase = Driver::object(&g, 0);

    at(&mut g, P0, P1, TurnStep::PrecombatMain);
    let made_in = turn(&g);
    activate(&mut g, chase, 0);
    let island = Driver::object(&g, 1);
    Driver::pick_object(&mut g, island);
    settle(&mut g);
    assert_eq!(seen(&g, P0), vec![through(made_in)]);

    at(&mut g, P0, P0, TurnStep::PrecombatMain);
    let now = turn(&g);
    assert!(made_in < now);
    activate(&mut g, chase, 0);
    let island = Driver::object(&g, 2);
    Driver::pick_object(&mut g, island);
    settle(&mut g);
    let both = vec![through(made_in), through(now)];
    assert_eq!(seen(&g, P0), both);
    assert_eq!(seen(&g, P1), both);
    let restored = restore_snapshot(&g, &g.snapshot().unwrap());
    assert_eq!(seen(&restored, P0), both);
    assert_eq!(seen(&restored, P1), both);

    // Turn N's cleanup ends the permission made in turn M only.
    at(&mut g, P1, P1, TurnStep::Upkeep);
    assert_eq!(seen(&g, P1), vec![through(now)]);
    at(&mut g, P0, P0, TurnStep::End);
    assert_eq!(seen(&g, P0), vec![through(now)]);
    at(&mut g, P1, P1, TurnStep::Upkeep);
    assert!(seen(&g, P1).is_empty());
    assert!(g.state.rules.effects.is_empty());
}

/// CR 611.2a, 701.35a: New Prahv Guildmage detains seat 1's Grizzly Bears
/// in seat 1's turn; the ban is gone as seat 0's turn begins. Detained
/// again in seat 0's own turn, it is still there in that turn's end step
/// and through seat 1's turn, and gone as seat 0's next turn begins.
/// Cards: 0 New Prahv Guildmage, 1 Plains, 2 Island, 3-5 Plains, 6
/// Grizzly Bears (seat 1).
#[test]
fn a_detain_ends_as_its_controllers_next_turn_begins() {
    let cards = [
        ("New Prahv Guildmage", 0, false),
        ("Plains", 0, false),
        ("Island", 0, false),
        ("Plains", 0, false),
        ("Plains", 0, false),
        ("Plains", 0, false),
        ("Grizzly Bears", 1, false),
    ];
    let mut g = game(&cards);
    let guildmage = Driver::object(&g, 0);
    let bears = Driver::object(&g, 6);
    let detain = |g: &mut Game| {
        activate(g, guildmage, 1);
        Driver::pick_object(g, bears);
        Driver::pay(g, &[1, 2, 3, 4, 5]);
        settle(g);
        assert!(
            g.state
                .rules
                .effects
                .iter()
                .all(|e| e.duration.until == Until::ControllerNextTurn)
        );
    };
    let until_p0 = VisibleDuration::UntilTurnOf { player: P0 };

    // Made in another player's turn: gone as seat 0's turn begins.
    at(&mut g, P0, P1, TurnStep::PrecombatMain);
    detain(&mut g);
    assert!(!seen(&g, P1).is_empty());
    assert!(seen(&g, P1).iter().all(|d| *d == until_p0));
    at(&mut g, P0, P0, TurnStep::Upkeep);
    assert!(seen(&g, P0).is_empty());
    assert!(g.state.rules.effects.is_empty());

    // Made in seat 0's own turn: there through that turn and seat 1's.
    at(&mut g, P0, P0, TurnStep::PrecombatMain);
    detain(&mut g);
    at(&mut g, P0, P0, TurnStep::End);
    assert!(!seen(&g, P0).is_empty());
    assert!(seen(&g, P0).iter().all(|d| *d == until_p0));
    at(&mut g, P1, P1, TurnStep::End);
    assert!(seen(&g, P1).iter().all(|d| *d == until_p0));
    assert!(!seen(&g, P1).is_empty());
    at(&mut g, P0, P0, TurnStep::Upkeep);
    assert!(seen(&g, P0).is_empty());
    assert!(g.state.rules.effects.is_empty());
}
