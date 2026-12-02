//! Exiling the top of your library with a permission to play the exiled
//! cards (CR 406.3, 611.2a-b, 305.2, 601.2, 400.7), and amounts counting the
//! opponents a player has (CR 102.2, 102.3, 800.4a), from pinned Oracle text.
//! Every finished resolution replays in all trace modes at quanta 1 and
//! u64::MAX.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{Tiers, definition_tiers};
use mtg_core::testkit::*;

macro_rules! r7 {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const RECKLESS_IMPULSE: &str = r7!("584cf0fd-112a-4ca6-9c0e-1f3228a7d325");
const ABBOT: &str = r7!("09be0f69-9c7f-491f-964d-bfbbc2d4251f");
const INSPIRED_SPHINX: &str = r7!("61cceb14-9568-4a5e-9b56-07afa6407df2");
const CHITTERING_WITCH: &str = r7!("8b1aa532-4f19-407e-83a5-13b3160ad8c2");
const SCROLLSMITH: &str = r7!("a02f9f42-4c3a-4a97-8667-68ba4617f193");
const WICCAN: &str = r7!("a317d5f4-a998-4f72-b080-5345bc7cc668");
const RUNDVELT_HORDEMASTER: &str = r7!("1e080c7d-102c-4d28-bcb9-62b36d400d13");
const GOBLIN_DARK_DWELLERS: &str = r7!("bab0ab8d-74d2-49a3-b258-b93d19925d99");

const P0: PlayerId = PlayerId(0);

fn board(seats: u8) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in [
        RECKLESS_IMPULSE,
        ABBOT,
        INSPIRED_SPHINX,
        CHITTERING_WITCH,
        RUNDVELT_HORDEMASTER,
        GOBLIN_DARK_DWELLERS,
    ] {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("impulse witness failed to lower: {result:?}");
        };
        assert_eq!(
            definition_tiers(&definition).unwrap(),
            Tiers::EXECUTES,
            "{}",
            definition.name
        );
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "impulse-draw")
        .step(TurnStep::PrecombatMain)
        .seats(seats)
        .seed([11; 32])
}

fn lands(mut board: Board, name: &str, count: usize) -> Board {
    for _ in 0..count {
        board = board.permanent_or_hand(name, 0, 0, false);
    }
    board
}

/// State validation and an exact snapshot round trip.
fn checked(g: &Game) {
    g.validate_state().unwrap();
    let snapshot = g.snapshot().unwrap();
    let restored = Game::restore(g.prepared.as_ref().clone(), &snapshot).unwrap();
    assert_eq!(restored.snapshot().unwrap(), snapshot);
}

/// Resolve to an empty stack, then prove replay from the journal.
fn settle(g: &mut Game) {
    for _ in 0..24 {
        let d = Driver::request(g, 1);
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

fn hand_size(g: &Game) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == Zone::Hand { owner: P0 })
        .count()
}

fn can(d: &Decision<Rules>, action: Action<Rules>) -> bool {
    d.index(&Candidate::Action { action }).is_some()
}

fn zone(g: &Game, card: u32) -> Zone {
    g.zone(Driver::object(g, card)).unwrap()
}

/// Pass every decision until P0's precombat main phase of its next turn.
fn next_own_turn(g: &mut Game) -> Decision<Rules> {
    let start = g.state.rules.turn.number;
    for _ in 0..800 {
        let d = Driver::request(g, u64::MAX);
        let rules = &g.state.rules;
        if rules.turn.number > start
            && rules.turn_owner == P0
            && rules.turn.step == TurnStep::PrecombatMain
            && d.reason == Reason::Priority
            && d.player == P0
            && rules.stack.is_empty()
        {
            return d;
        }
        let answer = match &d.reason {
            Reason::Attackers => d.attack(vec![]),
            _ => mtg_witness::temporary::pass(&d),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("P0's next turn not reached");
}

fn permissions(g: &Game) -> usize {
    g.state
        .rules
        .effects
        .iter()
        .filter(|e| matches!(e.kind, ResolvedEffectKind::PlayPermission { .. }))
        .count()
}

/// Reckless Impulse: both exiled cards stay playable through the end of the
/// caster's next turn; a land from exile is the turn's land play and a spell
/// from exile is cast with its own cost (CR 305.2, 601.2).
#[test]
fn reckless_impulse_permits_both_cards_through_your_next_turn() {
    // Cards: 0 Reckless Impulse, 1-2 Mountain, 3 Forest (top), 4 Grizzly
    // Bears, then each seat's Islands.
    let board = lands(
        board(2).permanent_or_hand("Reckless Impulse", 0, 0, true),
        "Mountain",
        2,
    )
    .library_card("Forest", 0)
    .library_card("Grizzly Bears", 0)
    .libraries("Island", 6);
    let mut g = Game::new(board.prepare());
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2]);
    settle(&mut g);
    assert_eq!((zone(&g, 3), zone(&g, 4)), (Zone::Exile, Zone::Exile));
    assert_eq!(permissions(&g), 1);

    // The land is playable from exile now; the creature waits for mana.
    let d = Driver::request(&mut g, u64::MAX);
    let forest = Driver::object(&g, 3);
    assert!(can(&d, Action::PlayLand { object: forest }));
    Driver::action(&mut g, Action::PlayLand { object: forest });
    Driver::request(&mut g, u64::MAX);
    assert_eq!(zone(&g, 3), Zone::Battlefield);
    checked(&g);

    // The caster's next turn: the Bears are still castable.
    let d = next_own_turn(&mut g);
    assert_eq!(permissions(&g), 1);
    let bears = Driver::object(&g, 4);
    assert!(can(&d, Action::Cast { card: bears }));
    Driver::cast(&mut g, CardId(4));
    Driver::pay(&mut g, &[3, 1]);
    // CR 611.2a-b: the spell cast under the permission is a valid,
    // restorable stack object.
    Driver::request(&mut g, u64::MAX);
    assert!(!g.state.rules.stack.is_empty());
    checked(&g);
    settle(&mut g);
    assert_eq!(zone(&g, 4), Zone::Battlefield);
    // CR 400.7: the permission named the exiled incarnations only.
    assert_eq!(permissions(&g), 1);
    // CR 514.2: it ends in the cleanup step of that turn.
    next_own_turn(&mut g);
    assert_eq!(permissions(&g), 0);
}

/// The permission expires at the end of the caster's next turn: an unplayed
/// card stays in exile and is no longer playable (CR 611.2a).
#[test]
fn reckless_impulse_permission_ends_after_your_next_turn() {
    let board = lands(
        board(2).permanent_or_hand("Reckless Impulse", 0, 0, true),
        "Mountain",
        2,
    )
    .library_card("Grizzly Bears", 0)
    .library_card("Forest", 0)
    .libraries("Island", 6);
    let mut g = Game::new(board.prepare());
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2]);
    settle(&mut g);
    // The opponent's turn keeps it; the caster's next turn still offers it.
    let d = next_own_turn(&mut g);
    assert!(can(
        &d,
        Action::PlayLand {
            object: Driver::object(&g, 4)
        }
    ));
    let d = next_own_turn(&mut g);
    assert_eq!(permissions(&g), 0);
    assert_eq!((zone(&g, 3), zone(&g, 4)), (Zone::Exile, Zone::Exile));
    assert!(!can(
        &d,
        Action::PlayLand {
            object: Driver::object(&g, 4)
        }
    ));
    assert!(!can(
        &d,
        Action::Cast {
            card: Driver::object(&g, 3)
        }
    ));
    checked(&g);
}

/// Abbot of Keral Keep: a triggered single-card exile playable this turn.
/// Playing the exiled land uses the turn's one land play, so a land in hand
/// is no longer playable (CR 305.2, 305.3); the permission ends this turn.
#[test]
fn abbot_exile_land_uses_the_land_play_and_ends_this_turn() {
    // Cards: 0 Abbot, 1-2 Mountain, 3 Forest in hand, 4 Forest on top.
    let board = lands(
        board(2).permanent_or_hand("Abbot of Keral Keep", 0, 0, true),
        "Mountain",
        2,
    )
    .permanent_or_hand("Forest", 0, 0, true)
    .library_card("Forest", 0)
    .libraries("Island", 6);
    let mut g = Game::new(board.prepare());
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2]);
    settle(&mut g);
    assert_eq!(zone(&g, 0), Zone::Battlefield);
    assert_eq!(zone(&g, 4), Zone::Exile);
    let d = Driver::request(&mut g, u64::MAX);
    let exiled = Driver::object(&g, 4);
    let in_hand = Driver::object(&g, 3);
    assert!(can(&d, Action::PlayLand { object: exiled }));
    assert!(can(&d, Action::PlayLand { object: in_hand }));
    Driver::action(&mut g, Action::PlayLand { object: exiled });
    let d = Driver::request(&mut g, u64::MAX);
    assert!(!can(
        &d,
        Action::PlayLand {
            object: Driver::object(&g, 3)
        }
    ));
    checked(&g);
    assert_recoverable((&g).into());
    next_own_turn(&mut g);
    assert_eq!(permissions(&g), 0);
}

/// An unplayed Abbot card is not playable on a later turn.
#[test]
fn abbot_permission_does_not_survive_the_turn() {
    let board = lands(
        board(2).permanent_or_hand("Abbot of Keral Keep", 0, 0, true),
        "Mountain",
        2,
    )
    .library_card("Forest", 0)
    .libraries("Island", 6);
    let mut g = Game::new(board.prepare());
    Driver::cast(&mut g, CardId(0));
    Driver::pay(&mut g, &[1, 2]);
    settle(&mut g);
    assert_eq!(permissions(&g), 1);
    let d = next_own_turn(&mut g);
    assert_eq!(zone(&g, 3), Zone::Exile);
    assert!(!can(
        &d,
        Action::PlayLand {
            object: Driver::object(&g, 3)
        }
    ));
}

/// Rundvelt Hordemaster: "exile the top card of your library. If it's a
/// Goblin creature card, you may cast that card until the end of your next
/// turn." The condition wraps only the reading sentence, so the exile always
/// happens and only a Goblin creature card is castable (CR 608.2c, 611.2a,
/// 400.7).
#[test]
fn rundvelt_exiles_the_top_card_and_permits_only_a_goblin_creature_card() {
    for (top, goblin) in [("Goblin Dark-Dwellers", true), ("Grizzly Bears", false)] {
        // Cards: 0 Rundvelt, 1 Lightning Bolt, 2-7 Mountain, 8 the top card.
        let board = lands(
            board(2)
                .permanent_or_hand("Rundvelt Hordemaster", 0, 0, false)
                .permanent_or_hand("Lightning Bolt", 0, 0, true),
            "Mountain",
            6,
        )
        .library_card(top, 0)
        .libraries("Island", 6);
        let mut g = Game::new(board.prepare());
        Driver::cast(&mut g, CardId(1));
        let targets = Driver::request(&mut g, u64::MAX);
        let rundvelt = Driver::object(&g, 0);
        g.respond(targets.player, targets.id, targets.targets(vec![rundvelt]))
            .unwrap();
        Driver::pay(&mut g, &[2]);
        settle(&mut g);
        assert_eq!(zone(&g, 0), Zone::Graveyard { owner: P0 });
        assert_eq!(zone(&g, 8), Zone::Exile, "{top}");
        assert_eq!(permissions(&g), usize::from(goblin), "{top}");
        let d = Driver::request(&mut g, u64::MAX);
        let card = Driver::object(&g, 8);
        assert_eq!(can(&d, Action::Cast { card }), goblin, "{top}");
        if goblin {
            Driver::cast(&mut g, CardId(8));
            Driver::pay(&mut g, &[3, 4, 5, 6, 7]);
            // CR 611.2a-b: the spell cast under the permission is a valid,
            // restorable stack object.
            Driver::request(&mut g, u64::MAX);
            assert_eq!(zone(&g, 8), Zone::Stack);
            checked(&g);
            assert_recoverable((&g).into());
        }
    }
}

/// Inspired Sphinx and Chittering Witch count the opponents the controller
/// has as the ability resolves; a conceded player is no longer one (CR
/// 102.3, 800.4a).
#[test]
fn opponent_count_reads_the_live_opponents() {
    for conceded in [false, true] {
        for (name, land, cost) in [
            ("Inspired Sphinx", "Island", 7usize),
            ("Chittering Witch", "Swamp", 4),
        ] {
            let board = lands(board(4).permanent_or_hand(name, 0, 0, true), land, cost)
                .libraries("Island", 6);
            let mut g = Game::new(board.prepare());
            if conceded {
                g.concede(PlayerId(3)).unwrap();
            }
            let hand = hand_size(&g);
            let creatures = |g: &Game| {
                g.state
                    .rules
                    .objects
                    .values()
                    .filter(|o| o.zone == Zone::Battlefield && o.controller == P0)
                    .count()
            };
            let before = creatures(&g);
            Driver::cast(&mut g, CardId(0));
            Driver::pay(&mut g, &(1..=cost as u32).collect::<Vec<_>>());
            settle(&mut g);
            let opponents = if conceded { 2 } else { 3 };
            if name == "Inspired Sphinx" {
                assert_eq!(hand_size(&g), hand - 1 + opponents);
            } else {
                assert_eq!(creatures(&g), before + 1 + opponents);
            }
        }
    }
}

/// Negative neighbours: a permission over a card exiled from elsewhere, and
/// an end-step duration, reject at a located boundary.
#[test]
fn other_exiles_and_durations_reject() {
    for (raw, why) in [
        (
            SCROLLSMITH,
            "operand:play_permission_subject:not_own_library",
        ),
        (
            WICCAN,
            "operand:play_permission_duration:your_next_end_step",
        ),
    ] {
        let mtg_compiler::CompileResult::Unsupported { reason, .. } =
            mtg_witness::compile_pinned(raw)
        else {
            panic!("{why}: must reject");
        };
        assert_eq!(reason, why);
    }
}
