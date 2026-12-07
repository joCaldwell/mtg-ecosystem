//! CR 611.2a, 514.2: what a seat sees of an effect bounded by its
//! controller's next turn. "Until the end of your next turn" names the turn
//! it was made in, so a seat tells this turn's cleanup from the next one;
//! "until your next turn" ends as that turn begins. CR 800.4m, 800.4j: if
//! the controller leaves before the named turn begins, the effect ends where
//! that turn would have begun; if they leave during it, that turn continues
//! and its cleanup step still ends the effect.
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
const P2: PlayerId = PlayerId(2);
const P3: PlayerId = PlayerId(3);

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

/// Seat 0's precombat main phase of turn 1. Each entry is (name,
/// controller, in hand); object ids follow the order.
fn game(cards: &[(&str, u8, bool)]) -> Game {
    let mut board = Board::new(catalog(), "sdk5-next-turn-durations").step(TurnStep::PrecombatMain);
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
/// holds priority on an empty stack in `owner`'s `step`. The turn's owner may
/// have left the game (CR 800.4j).
fn at(g: &mut Game, holder: PlayerId, owner: PlayerId, step: TurnStep) {
    for _ in 0..512 {
        let d = Driver::request(g, u64::MAX);
        if d.reason == Reason::Priority
            && d.player == holder
            && g.state.rules.turn_owner == owner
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
    panic!("never reached {owner:?} {step:?}");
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
/// turn N's cleanup, and it ends in seat 0's next cleanup. Every seat sees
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
    let restored = restore_snapshot(&g, &g.snapshot().unwrap());
    for seat in [P0, P1, P2, P3] {
        assert_eq!(seen(&g, seat), both);
        assert_eq!(seen(&restored, seat), both);
    }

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
/// in seat 1's turn; the ban stands through seats 1, 2 and 3's end steps
/// and is gone as seat 0's turn begins. Detained again in seat 0's own
/// turn, it is still there in that turn's end step and through seats 1, 2
/// and 3's end steps, and gone as seat 0's next turn begins.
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
    for owner in [P1, P2, P3] {
        at(&mut g, owner, owner, TurnStep::End);
        assert!(!seen(&g, owner).is_empty());
        assert!(seen(&g, owner).iter().all(|d| *d == until_p0));
    }
    at(&mut g, P0, P0, TurnStep::Upkeep);
    assert!(seen(&g, P0).is_empty());
    assert!(g.state.rules.effects.is_empty());

    // Made in seat 0's own turn: there through that turn and seats 1-3's.
    at(&mut g, P0, P0, TurnStep::PrecombatMain);
    detain(&mut g);
    at(&mut g, P0, P0, TurnStep::End);
    assert!(!seen(&g, P0).is_empty());
    assert!(seen(&g, P0).iter().all(|d| *d == until_p0));
    for owner in [P1, P2, P3] {
        at(&mut g, owner, owner, TurnStep::End);
        assert!(seen(&g, owner).iter().all(|d| *d == until_p0));
        assert!(!seen(&g, owner).is_empty());
    }
    at(&mut g, P0, P0, TurnStep::Upkeep);
    assert!(seen(&g, P0).is_empty());
    assert!(g.state.rules.effects.is_empty());
}

/// Four seats, each with eight Islands in its library: seat 0 has Chase
/// Stein and two Islands in hand. Seat 0 activates Chase Stein in `owner`'s
/// precombat main phase, discarding the first Island, and the stack settles.
fn chase_permission_in_four_seats(owner: PlayerId) -> Game {
    let cards = [
        ("Chase Stein, Runaway", 0, false),
        ("Island", 0, true),
        ("Island", 0, true),
    ];
    let mut g = game(&cards);
    assert_eq!(g.state.rules.players.len(), 4);
    let chase = Driver::object(&g, 0);
    at(&mut g, P0, owner, TurnStep::PrecombatMain);
    activate(&mut g, chase, 0);
    let island = Driver::object(&g, 1);
    Driver::pick_object(&mut g, island);
    settle(&mut g);
    assert_eq!(seen(&g, P1), vec![through(turn(&g))]);
    g
}

/// `player` concedes and the game settles; the state stays restorable and
/// recoverable.
fn leave(g: &mut Game, player: PlayerId) {
    g.concede(player).unwrap();
    let _ = Driver::settle(g, u64::MAX);
    assert!(
        !g.state
            .rules
            .players
            .iter()
            .all(|p| p.status == PlayerStatus::Live)
    );
    checked(g);
}

/// CR 800.4m: seat 0 makes the permission in seat 1's turn and leaves in
/// that turn, before its own next turn begins. The permission lasts through
/// seat 2's and seat 3's end steps and ends at the turn change that passes
/// over seat 0's seat, where its turn would have begun, before seat 1 next
/// has priority. A restore between the departure and that
/// boundary keeps the row, and it ends at the same boundary.
#[test]
fn a_departed_controllers_permission_ends_where_its_turn_would_have_begun() {
    let mut g = chase_permission_in_four_seats(P1);
    let made_in = turn(&g);
    leave(&mut g, P0);
    assert_eq!(seen(&g, P1), vec![through(made_in)]);
    let restored = restore_snapshot(&g, &g.snapshot().unwrap());
    for mut g in [g, restored] {
        for owner in [P2, P3] {
            at(&mut g, P1, owner, TurnStep::End);
            assert_eq!(seen(&g, P1), vec![through(made_in)]);
            assert_eq!(seen(&g, owner), vec![through(made_in)]);
        }
        at(&mut g, P1, P1, TurnStep::Upkeep);
        assert!(seen(&g, P1).is_empty());
        assert!(g.state.rules.effects.is_empty());
    }
}

/// CR 800.4m, 800.4j: seat 0 makes the permission in its own turn N and
/// leaves in N. Turn N continues and its cleanup keeps the permission, which
/// names a later turn; it lasts through seats 1, 2 and 3's turns and ends
/// one lap later, where seat 0's next turn would have begun.
#[test]
fn a_permission_made_in_the_turn_its_controller_leaves_lasts_one_more_lap() {
    let mut g = chase_permission_in_four_seats(P0);
    let made_in = turn(&g);
    leave(&mut g, P0);
    at(&mut g, P1, P0, TurnStep::End);
    assert_eq!(seen(&g, P1), vec![through(made_in)]);
    at(&mut g, P1, P1, TurnStep::Upkeep);
    assert_eq!(seen(&g, P1), vec![through(made_in)]);
    for owner in [P2, P3] {
        at(&mut g, P1, owner, TurnStep::End);
        assert_eq!(seen(&g, owner), vec![through(made_in)]);
    }
    at(&mut g, P1, P1, TurnStep::Upkeep);
    assert!(seen(&g, P1).is_empty());
    assert!(g.state.rules.effects.is_empty());
}

/// CR 800.4j, 514.2: seat 0 makes the permission in seat 1's turn M and
/// leaves during its own next turn N. Turn N continues to completion without
/// an active player, so the permission lasts through N's end step and N's
/// cleanup step ends it; the turn change out of N passes over no seat, so
/// nothing else could have ended it there.
#[test]
fn a_controller_who_leaves_during_the_named_turn_ends_it_in_that_cleanup() {
    let mut g = chase_permission_in_four_seats(P1);
    let made_in = turn(&g);
    at(&mut g, P0, P0, TurnStep::PrecombatMain);
    assert!(turn(&g) > made_in);
    leave(&mut g, P0);
    assert_eq!(g.state.rules.active, None);
    at(&mut g, P1, P0, TurnStep::End);
    assert_eq!(seen(&g, P1), vec![through(made_in)]);
    assert_eq!(seen(&g, P2), vec![through(made_in)]);
    at(&mut g, P1, P1, TurnStep::Upkeep);
    assert!(seen(&g, P1).is_empty());
    assert!(g.state.rules.effects.is_empty());
}
