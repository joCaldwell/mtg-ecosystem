//! A later sentence of a mode names what an earlier sentence of the same
//! mode moved (CR 700.2, 608.2c): "Exile the top two cards of your library.
//! Until the end of your next turn, you may play those cards." The
//! permission names the exiled cards (CR 400.7j, 611.2a), in a spell's mode
//! (Seize Opportunity), a triggered ability's (Atsushi, the Blazing Sky) and
//! an activated ability's (Breya's Apprentice). The other mode grants
//! nothing. A delayed trigger made by a triggered ability's mode stays
//! refused by name (Kykar, Zephyr Awakener). Every game seats four live players, the testkit's real seat
//! count, and stocks every library with ten Islands under seat 0's stated
//! top cards. Every settled stack replays at quanta 1 and u64::MAX in all
//! trace modes.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{Tiers, definition_tiers};
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const SEIZE_OPPORTUNITY: &str = record!("d0458ffe-9a61-443f-8e80-3d2dde224a4d");
const ATSUSHI: &str = record!("535f405d-94df-4f45-aedc-b331103720b7");
const BREYAS_APPRENTICE: &str = record!("8fb9ff2d-1e90-4a26-8397-bb981fda2f7b");
const KYKAR: &str = record!("0156c94b-e64c-49de-a46c-a203c5e05e98");

const P0: PlayerId = PlayerId(0);

/// Seat 0's precombat main phase of turn 1 in a four-seat game. Each entry
/// is (name, controller, in hand); object ids follow the order, then seat
/// 0's `top` library cards (top first), then every seat's ten Islands.
fn game(cards: &[(&str, u8, bool)], top: &[&str]) -> Game {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in [SEIZE_OPPORTUNITY, ATSUSHI, BREYAS_APPRENTICE] {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("mode result witness did not lower: {result:?}")
        };
        definition.validate().unwrap();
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
    catalog.validate().unwrap();
    let mut board = Board::new(catalog, "cap36-mode-results")
        .step(TurnStep::PrecombatMain)
        .seed([13; 32]);
    for &(name, seat, hand) in cards {
        board = board.permanent_or_hand(name, seat, seat, hand);
    }
    for name in top {
        board = board.library_card(name, 0);
    }
    let g = Game::new(board.libraries("Island", 10).prepare());
    assert_eq!(g.state.rules.players.len(), 4);
    g
}

/// Every step leaves a restorable state; a settled stack also replays.
fn checked(g: &Game) {
    assert_restorable(g);
    assert_recoverable(g.into());
}

/// Answer the pending mode choice with `mask` (CR 700.2a-b).
fn choose(g: &mut Game, mask: u8) {
    let d = Driver::request(g, 1);
    assert_eq!(d.reason, Reason::ChooseModes);
    let mode = d
        .candidates
        .iter()
        .find(|candidate| matches!(candidate, Candidate::Modes { mask: m, .. } if *m == mask))
        .unwrap();
    let answer = d.pick_one(mode).unwrap();
    g.respond(d.player, d.id, answer).unwrap();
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

/// Pass every decision until seat 0's precombat main phase of its next
/// turn.
fn next_own_turn(g: &mut Game) -> Decision<Rules> {
    let start = g.state.rules.turn.number;
    for _ in 0..1600 {
        let d = Driver::request(g, u64::MAX);
        let rules = &g.state.rules;
        if rules.turn.number > start
            && rules.turn_owner == P0
            && rules.turn.step == TurnStep::PrecombatMain
            && d.reason == Reason::Priority
            && d.player == P0
            && rules.stack.is_empty()
        {
            checked(g);
            return d;
        }
        let answer = match &d.reason {
            Reason::Attackers => d.attack(vec![]),
            _ => mtg_witness::temporary::pass(&d),
        };
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("seat 0's next turn not reached");
}

fn permissions(g: &Game) -> usize {
    g.state
        .rules
        .effects
        .iter()
        .filter(|e| matches!(e.kind, ResolvedEffectKind::PlayPermission { .. }))
        .count()
}

fn can(d: &Decision<Rules>, action: Action<Rules>) -> bool {
    d.index(&Candidate::Action { action }).is_some()
}

fn zone(g: &Game, card: u32) -> Zone {
    g.zone(Driver::object(g, card)).unwrap()
}

fn library(seat: u8) -> Zone {
    Zone::Library {
        owner: PlayerId(seat),
    }
}

/// The exiled `land` and `bears` are playable through seat 0's next turn
/// and no longer after it; `kept`, still in the library, never is.
fn plays_exactly(g: &mut Game, land: u32, bears: u32, kept: u32) {
    assert_eq!((zone(g, land), zone(g, bears)), (Zone::Exile, Zone::Exile));
    assert_eq!(zone(g, kept), library(0));
    assert_eq!(permissions(g), 1);
    let d = Driver::request(g, u64::MAX);
    let forest = Driver::object(g, land);
    assert!(can(&d, Action::PlayLand { object: forest }));
    assert!(!can(
        &d,
        Action::PlayLand {
            object: Driver::object(g, kept)
        }
    ));
    Driver::action(g, Action::PlayLand { object: forest });
    Driver::request(g, u64::MAX);
    assert_eq!(zone(g, land), Zone::Battlefield);
    checked(g);
    // CR 611.2a: the caster's next turn still offers the Bears.
    let d = next_own_turn(g);
    assert_eq!(permissions(g), 1);
    assert!(can(
        &d,
        Action::Cast {
            card: Driver::object(g, bears)
        }
    ));
    // CR 514.2: the permission ends in that turn's cleanup step.
    let d = next_own_turn(g);
    assert_eq!(permissions(g), 0);
    assert_eq!(zone(g, bears), Zone::Exile);
    assert!(!can(
        &d,
        Action::Cast {
            card: Driver::object(g, bears)
        }
    ));
}

/// Seat 0 casts Seize Opportunity choosing `mask`. Cards: 0 Seize
/// Opportunity, 1-3 Mountain, 4 Grizzly Bears (battlefield), 5 Forest
/// (top), 6 Grizzly Bears, 7 Forest.
fn seize_opportunity(mask: u8) -> Game {
    let mut g = game(
        &[
            ("Seize Opportunity", 0, true),
            ("Mountain", 0, false),
            ("Mountain", 0, false),
            ("Mountain", 0, false),
            ("Grizzly Bears", 0, false),
        ],
        &["Forest", "Grizzly Bears", "Forest"],
    );
    Driver::cast(&mut g, CardId(0));
    choose(&mut g, mask);
    if mask == 2 {
        // "Up to two target creatures": the one creature on the board.
        let d = Driver::request(&mut g, 1);
        assert!(matches!(d.reason, Reason::Targets { .. }));
        let bears = Driver::object(&g, 4);
        let answer = d.entity_targets(vec![TargetEntity::Object { object: bears }]);
        g.respond(d.player, d.id, answer).unwrap();
    }
    Driver::pay(&mut g, &[1, 2, 3]);
    settle(&mut g);
    g
}

/// CR 700.2, 400.7j: the first mode's "those cards" are the two cards its
/// exile moved, playable through the end of seat 0's next turn; the third
/// card stays in the library and is never playable.
#[test]
fn seize_opportunity_permits_the_cards_its_own_mode_exiled() {
    let mut g = seize_opportunity(1);
    plays_exactly(&mut g, 5, 6, 7);
}

/// CR 700.2: the second mode exiles nothing and grants nothing.
#[test]
fn seize_opportunity_pump_mode_grants_no_permission() {
    let g = seize_opportunity(2);
    assert_eq!(permissions(&g), 0);
    for card in [5, 6, 7] {
        assert_eq!(zone(&g, card), library(0));
    }
    let bears = Driver::object(&g, 4);
    let characteristics = g.characteristics(bears).unwrap();
    assert_eq!(
        (characteristics.power, characteristics.toughness),
        (Some(Quantity::from(4)), Some(Quantity::from(3)))
    );
}

/// Seat 0 kills its own Atsushi with Murder; its dies trigger chooses
/// `mask` as it is put on the stack (CR 700.2b, 603.3c). Cards: 0 Atsushi,
/// 1 Murder, 2-4 Swamp, 5 Forest (top), 6 Grizzly Bears, 7 Forest.
fn atsushi(mask: u8) -> Game {
    let mut g = game(
        &[
            ("Atsushi, the Blazing Sky", 0, false),
            ("Murder", 0, true),
            ("Swamp", 0, false),
            ("Swamp", 0, false),
            ("Swamp", 0, false),
        ],
        &["Forest", "Grizzly Bears", "Forest"],
    );
    Driver::cast(&mut g, CardId(1));
    let d = Driver::request(&mut g, 1);
    assert!(matches!(d.reason, Reason::Targets { .. }));
    let dragon = Driver::object(&g, 0);
    let answer = d.entity_targets(vec![TargetEntity::Object { object: dragon }]);
    g.respond(d.player, d.id, answer).unwrap();
    Driver::pay(&mut g, &[2, 3, 4]);
    for _ in 0..16 {
        let d = Driver::request(&mut g, u64::MAX);
        if d.reason == Reason::ChooseModes {
            break;
        }
        assert_eq!(d.reason, Reason::Priority);
        let answer = mtg_witness::temporary::pass(&d);
        g.respond(d.player, d.id, answer).unwrap();
    }
    choose(&mut g, mask);
    settle(&mut g);
    assert_eq!(zone(&g, 0), Zone::Graveyard { owner: P0 });
    g
}

/// CR 700.2, 400.7j: the dies trigger's first mode lets its controller play
/// exactly the two cards it exiled.
#[test]
fn atsushi_permits_the_cards_its_own_mode_exiled() {
    let mut g = atsushi(1);
    plays_exactly(&mut g, 5, 6, 7);
}

/// CR 700.2: the Treasure mode makes three Treasures and grants nothing.
#[test]
fn atsushi_treasure_mode_grants_no_permission() {
    let g = atsushi(2);
    assert_eq!(permissions(&g), 0);
    for card in [5, 6, 7] {
        assert_eq!(zone(&g, card), library(0));
    }
    let treasures = g
        .state
        .rules
        .objects
        .values()
        .filter(|o| {
            o.zone == Zone::Battlefield
                && g.state.rules.tokens.contains_key(&o.id.card)
                && g.copiable_definition(o.id)
                    .is_ok_and(|d| d.name == "Treasure Token")
        })
        .count();
    assert_eq!(treasures, 3);
}

/// CR 602.2b, 700.2: an activated ability's mode names the one card its
/// exile moved (a singular "that card"). Seat 0 sacrifices Darksteel Relic.
/// Cards: 0 Breya's Apprentice, 1 Darksteel Relic, 2 Forest (top), 3
/// Forest.
#[test]
fn breyas_apprentice_permits_the_card_its_own_mode_exiled() {
    let mut g = game(
        &[
            ("Breya's Apprentice", 0, false),
            ("Darksteel Relic", 0, false),
        ],
        &["Forest", "Forest"],
    );
    let apprentice = Driver::object(&g, 0);
    Driver::action(
        &mut g,
        Action::ActivateAbility {
            object: apprentice,
            ability: ActivatedAbilityIdentity::Printed { index: 0 },
        },
    );
    choose(&mut g, 1);
    let cost = Driver::request(&mut g, 1);
    assert_eq!(cost.reason, Reason::SacrificeCost);
    let relic = Driver::object(&g, 1);
    Driver::pick_object(&mut g, relic);
    settle(&mut g);
    assert_eq!((zone(&g, 2), zone(&g, 3)), (Zone::Exile, library(0)));
    assert_eq!(permissions(&g), 1);
    let d = Driver::request(&mut g, u64::MAX);
    let exiled = Driver::object(&g, 2);
    assert!(can(&d, Action::PlayLand { object: exiled }));
    assert!(!can(
        &d,
        Action::PlayLand {
            object: Driver::object(&g, 3)
        }
    ));
    next_own_turn(&mut g);
    next_own_turn(&mut g);
    assert_eq!((permissions(&g), zone(&g, 2)), (0, Zone::Exile));
}

/// CR 603.7c: Kykar's first mode names the card its exile moved, but the
/// delayed return it creates must find its creating program again by the
/// triggered ability alone, which names no mode. It is refused by name
/// rather than run against the wrong program.
#[test]
fn a_delayed_trigger_made_by_an_ability_mode_is_refused() {
    let result = mtg_witness::compile_pinned(KYKAR);
    assert!(
        format!("{result:?}").contains("verb:modal:ability_mode_resolution_trigger"),
        "{result:?}"
    );
}
