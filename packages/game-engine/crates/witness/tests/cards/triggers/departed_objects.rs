//! A trigger object that has left the battlefield: a move acts on the card
//! it became, found by the trigger (CR 400.7, 400.7e), and a resolving
//! ability reads the object as it is now while that incarnation exists, or
//! from last known information once it has left (CR 603.10a, 608.2h).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;

const MICHELANGELO: &str = record!("e0e3feb8-2add-41c9-839c-587af6ca8f93");
const DEMONIC_VIGOR: &str = record!("00cb93a8-5d33-4c6a-9e2a-4b3560f76f3f");
const SURRAKAR_SPELLBLADE: &str = record!("e87813a3-893d-4416-9263-2ea2e3140490");

fn zone(g: &Game, card: u32) -> Zone {
    g.current(Driver::object(g, card)).unwrap().zone
}

fn counters(g: &Game, object: ObjectId) -> Quantity {
    let mut total = Quantity::from(0);
    for stack in &g.current(object).unwrap().counters {
        total.add(&stack.count);
    }
    total
}

fn library(g: &Game, seat: u8) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| {
            o.zone
                == Zone::Library {
                    owner: PlayerId(seat),
                }
        })
        .count()
}

/// Cast `card` at `target`, paying with `lands`.
fn cast_at(g: &mut Game, card: u32, target: ObjectId, lands: &[u32]) {
    Driver::cast(g, CardId(card));
    Driver::pick_object(g, target);
    Driver::pay(g, lands);
}

/// Michelangelo dies to Murder; its trigger returns the card to its
/// owner's hand.
#[test]
fn a_dead_creature_returns_its_own_card() {
    let mut g = Game::with_trace(
        prepare(
            board(&[MICHELANGELO], TurnStep::PrecombatMain)
                .permanent_or_hand("Michelangelo, On the Scene", 0, 0, false)
                .permanent_or_hand("Murder", 0, 0, true)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Swamp", 0, 0, false),
        ),
        TraceMode::Detailed,
    );
    let michelangelo = Driver::object(&g, 0);
    cast_at(&mut g, 1, michelangelo, &[2, 3, 4]);
    drive(&mut g, &[], triggered);
    assert_eq!(zone(&g, 0), Zone::Graveyard { owner: PlayerId(0) });
    checked(&g);
    settle(&mut g);
    assert_eq!(zone(&g, 0), Zone::Hand { owner: PlayerId(0) });
    assert_recoverable((&g).into());
}

/// Demonic Vigor enchants the opponent's Grizzly Bears, which Lightning
/// Bolt kills: the Aura's controller's trigger returns the Bears card to
/// its owner's hand.
#[test]
fn an_aura_returns_its_dead_hosts_card_to_its_owner() {
    let mut g = Game::with_trace(
        prepare(
            board(&[DEMONIC_VIGOR], TurnStep::PrecombatMain)
                .permanent_or_hand("Demonic Vigor", 0, 0, true)
                .permanent_or_hand("Grizzly Bears", 1, 1, false)
                .permanent_or_hand("Lightning Bolt", 0, 0, true)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Mountain", 0, 0, false),
        ),
        TraceMode::Detailed,
    );
    let bears = Driver::object(&g, 1);
    cast_at(&mut g, 0, bears, &[3]);
    settle(&mut g);
    cast_at(&mut g, 2, bears, &[4]);
    drive(&mut g, &[], triggered);
    checked(&g);
    settle(&mut g);
    assert_eq!(zone(&g, 1), Zone::Hand { owner: PlayerId(1) });
    assert_eq!(zone(&g, 0), Zone::Graveyard { owner: PlayerId(0) });
    assert_recoverable((&g).into());
}

/// Demonic Vigor on Michelangelo: both triggers name the one card. The
/// first returns it to hand; the second finds that card has become a new
/// object again and does nothing (CR 400.7).
#[test]
fn two_triggers_move_one_card_once() {
    let mut g = Game::with_trace(
        prepare(
            board(&[MICHELANGELO, DEMONIC_VIGOR], TurnStep::PrecombatMain)
                .permanent_or_hand("Michelangelo, On the Scene", 0, 0, false)
                .permanent_or_hand("Demonic Vigor", 0, 0, true)
                .permanent_or_hand("Murder", 0, 0, true)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Swamp", 0, 0, false),
        ),
        TraceMode::Detailed,
    );
    let michelangelo = Driver::object(&g, 0);
    cast_at(&mut g, 1, michelangelo, &[3]);
    settle(&mut g);
    cast_at(&mut g, 2, michelangelo, &[4, 5, 6]);
    drive(&mut g, &[], |g| g.state.rules.stack.len() == 2);
    checked(&g);
    let hand_before = hand(&g, 0);
    settle(&mut g);
    assert_eq!(zone(&g, 0), Zone::Hand { owner: PlayerId(0) });
    assert_eq!(hand(&g, 0), hand_before + 1);
    assert_recoverable((&g).into());
}

/// The negative neighbour: the opponent returns Surrakar to hand in
/// response. The trigger reads its last known information: one card.
#[test]
fn a_departed_event_object_is_read_from_last_known_information() {
    let mut g = surrakar_board(true);
    let surrakar = Driver::object(&g, 0);
    charge_and_connect(&mut g, surrakar);
    drive(&mut g, &[], |g| g.state.rules.priority == PlayerId(1));
    cast_at(&mut g, 6, surrakar, &[7]);
    checked(&g);
    let cards = library(&g, 0);
    settle(&mut g);
    assert_eq!(zone(&g, 0), Zone::Hand { owner: PlayerId(0) });
    assert_eq!(library(&g, 0), cards - 1);
    assert_recoverable((&g).into());
}

fn surrakar_board(opponent_unsummon: bool) -> Game {
    let mut board = board(&[SURRAKAR_SPELLBLADE], TurnStep::PrecombatMain)
        .permanent_or_hand("Surrakar Spellblade", 0, 0, false)
        .permanent_or_hand("Giant Growth", 0, 0, true)
        .permanent_or_hand("Forest", 0, 0, false)
        .permanent_or_hand("Unsummon", 0, 0, true)
        .permanent_or_hand("Island", 0, 0, false)
        .permanent_or_hand("Grizzly Bears", 0, 0, false);
    if opponent_unsummon {
        board = board
            .permanent_or_hand("Unsummon", 1, 1, true)
            .permanent_or_hand("Island", 1, 1, false);
    }
    Game::with_trace(prepare(board), TraceMode::Detailed)
}

/// Giant Growth on Surrakar adds a charge counter; it then attacks
/// unblocked and its combat damage trigger waits on the stack.
fn charge_and_connect(g: &mut Game, surrakar: ObjectId) {
    cast_at(g, 1, surrakar, &[2]);
    settle(g);
    assert_eq!(counters(g, surrakar), 1.into());
    drive(g, &[surrakar], |g| {
        g.state.rules.turn.step == TurnStep::CombatDamage && triggered(g)
    });
}
