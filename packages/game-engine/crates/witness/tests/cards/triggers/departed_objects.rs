//! A trigger object that has left the battlefield: a move acts on the card
//! it became, found by the trigger (CR 400.7, 400.7e), and a resolving
//! ability reads the object as it is now while that incarnation exists, or
//! from last known information once it has left (CR 603.10a, 608.2h).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use super::*;
use mtg_contracts::kir::{EventObjectRole, Ref};

const MICHELANGELO: &str = record!("e0e3feb8-2add-41c9-839c-587af6ca8f93");
const DEMONIC_VIGOR: &str = record!("00cb93a8-5d33-4c6a-9e2a-4b3560f76f3f");
const SQUEES_EMBRACE: &str = record!("095f8dac-15b8-4c28-ae33-6dc71152bcc7");
const SPINE_OF_ISH_SAH: &str = record!("02f062f5-8012-4440-ac12-49fc49822106");
const VOGAR: &str = record!("1d704c2f-cd24-4a04-a51a-da7984dcd358");
const SURRAKAR_SPELLBLADE: &str = record!("e87813a3-893d-4416-9263-2ea2e3140490");
const TORCH_SONG: &str = record!("69826a0d-3ec9-47e7-b129-2fc13b41a07e");
const FIREFIST_ADEPT: &str = record!("0f513242-b175-4b4d-a05f-78b1b457a020");
const TRACKER: &str = record!("86260d53-a68e-43cb-88ba-6a97c0b2f4f4");
const KARPLUSAN_YETI: &str = record!("d6d84884-4a58-4187-aa5c-20b39b379590");

const SUCCESSOR: Ref = Ref::EventObject {
    role: EventObjectRole::ZoneChangeSuccessor,
};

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

/// "Return this card", "return that card" and "return it" after a
/// creature or artifact went to the graveyard each move the card it
/// became, and lower with no other change.
#[test]
fn a_died_objects_card_is_moved_on_unrelated_cards() {
    for raw in [
        MICHELANGELO,
        DEMONIC_VIGOR,
        SQUEES_EMBRACE,
        SPINE_OF_ISH_SAH,
    ] {
        let [definition] = compiled(&[raw], true).try_into().unwrap();
        assert!(
            format!("{:?}", definition.triggered).contains(&format!("{SUCCESSOR:?}")),
            "{} moves the card its trigger found",
            definition.name
        );
    }
}

/// A damage source the old first-step rule rejected now lowers from the
/// block account: the source's "it" (Torch Song, Firefist Adept) and a
/// mutual exchange whose "that creature" restates the recipient (Tracker,
/// Karplusan Yeti).
#[test]
fn damage_source_pronouns_lower_from_the_block_account() {
    let names: Vec<_> = compiled(&[TORCH_SONG, FIREFIST_ADEPT, TRACKER, KARPLUSAN_YETI], true)
        .into_iter()
        .map(|definition| definition.name)
        .collect();
    assert_eq!(
        names,
        ["Torch Song", "Firefist Adept", "Tracker", "Karplusan Yeti"]
    );
}

#[track_caller]
fn rejected(raw: &str, path: &str, reason: &str) {
    let result = mtg_witness::compile_pinned(raw);
    assert!(
        matches!(&result, mtg_compiler::CompileResult::Unsupported { path: p, reason: r } if p == path && r == reason),
        "expected {path} rejection {reason}, got {result:?}"
    );
}

/// Departed objects the lowerers do not act on reject where located.
#[test]
fn unsupported_departed_object_neighbours_reject_where_located() {
    // "Put it on the bottom of its owner's library": the successor checker
    // admits exile, hand and graveyard only.
    rejected(
        record!("1080c5b5-6651-4c6a-93e6-099fbe389e26"),
        "operand",
        "operand:destination:successor",
    );
    // Kalitas's replacement restricts the dying creature to a nontoken
    // creature an opponent controls. This event qualifier is unsupported.
    rejected(
        record!("e1cfd1cb-44a5-429f-a5c1-e6d29bad1c71"),
        "static.replacement",
        "replacement:move:event_qualifier",
    );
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

/// Spine of Ish Sah is destroyed by Shatter; "return it" moves the
/// artifact card from the graveyard.
#[test]
fn a_destroyed_artifact_returns_its_own_card() {
    let mut g = Game::with_trace(
        prepare(
            board(&[SPINE_OF_ISH_SAH], TurnStep::PrecombatMain)
                .permanent_or_hand("Spine of Ish Sah", 0, 0, false)
                .permanent_or_hand("Shatter", 1, 1, true)
                .permanent_or_hand("Mountain", 1, 1, false)
                .permanent_or_hand("Mountain", 1, 1, false),
        ),
        TraceMode::Detailed,
    );
    let spine = Driver::object(&g, 0);
    drive(&mut g, &[], |g| g.state.rules.priority == PlayerId(1));
    cast_at(&mut g, 1, spine, &[2, 3]);
    drive(&mut g, &[], triggered);
    checked(&g);
    settle(&mut g);
    assert_eq!(zone(&g, 0), Zone::Hand { owner: PlayerId(0) });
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

/// Vogar gets a +1/+1 counter when the opponent's Grizzly Bears dies on
/// its controller's turn, then dies to Murder. Its trigger reads the
/// counters it had as it last existed on the battlefield.
#[test]
fn a_dead_creature_is_read_from_its_last_battlefield_state() {
    let mut g = Game::with_trace(
        prepare(
            board(&[VOGAR], TurnStep::PrecombatMain)
                .permanent_or_hand("Vogar, Necropolis Tyrant", 0, 0, false)
                .permanent_or_hand("Grizzly Bears", 1, 1, false)
                .permanent_or_hand("Lightning Bolt", 0, 0, true)
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Murder", 1, 1, true)
                .permanent_or_hand("Swamp", 1, 1, false)
                .permanent_or_hand("Swamp", 1, 1, false)
                .permanent_or_hand("Swamp", 1, 1, false),
        ),
        TraceMode::Detailed,
    );
    let (vogar, bears) = (Driver::object(&g, 0), Driver::object(&g, 1));
    cast_at(&mut g, 2, bears, &[3]);
    settle(&mut g);
    assert_eq!(g.current(vogar).unwrap().plus_one_counters, 1.into());
    drive(&mut g, &[], |g| g.state.rules.priority == PlayerId(1));
    cast_at(&mut g, 4, vogar, &[5, 6, 7]);
    drive(&mut g, &[], triggered);
    checked(&g);
    let cards = library(&g, 0);
    settle(&mut g);
    assert_eq!(library(&g, 0), cards - 1);
    assert_recoverable((&g).into());
}

/// Surrakar Spellblade has one charge counter from Giant Growth and deals
/// combat damage. Unsummon on the Grizzly Bears is cast in response; its
/// cast trigger adds a second counter first, and the damage trigger reads
/// Surrakar as it is now: two cards (CR 608.2h).
#[test]
fn a_present_event_object_is_read_as_it_is_now() {
    let mut g = surrakar_board(false);
    let (surrakar, bears) = (Driver::object(&g, 0), Driver::object(&g, 5));
    charge_and_connect(&mut g, surrakar);
    cast_at(&mut g, 3, bears, &[4]);
    drive(&mut g, &[], |g| g.state.rules.stack.len() == 3);
    checked(&g);
    let cards = library(&g, 0);
    settle(&mut g);
    assert_eq!(counters(&g, surrakar), 2.into());
    assert_eq!(library(&g, 0), cards - 2);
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
