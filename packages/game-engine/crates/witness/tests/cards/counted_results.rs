//! "That many" after a discard counts the cards that instruction actually
//! discarded (CR 608.2c): the count is the immediately preceding
//! instruction's result, never a later or guessed one. A bare
//! mandatory sacrifice followed by "If you do" gates the rest on whether a
//! permanent was sacrificed (CR 608.2c, 701.21a), and "the chosen cards"
//! names the declared targets (CR 115.1, 608.2b). Witnessed from frozen R7-2
//! source; every resolution replays in all trace modes at quanta 1 and
//! u64::MAX.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_contracts::kir::{Tiers, definition_tiers};
use mtg_core::testkit::*;

macro_rules! r7 {
    ($id:literal) => {
        include_str!(concat!(
            "../../../../tests/fixtures/phase1-r7/",
            "27397f31e793801f18cf4354e1a0aca53d75aaa8ffaa7bd9c635b104cb9ab3f8/",
            $id,
            ".json"
        ))
    };
}

const TOLARIAN_WINDS: &str = r7!("686cce6e-18ec-45b0-8d2e-74fa353a905e");
const FATEFUL_SHOWDOWN: &str = r7!("729b7ce8-7e7f-4db9-b3ce-67aba46a7b0d");
const HEARTWARMING_REDEMPTION: &str = r7!("011af4c1-e8ed-44bf-b7b5-dfdc18524cd0");
const VICTIMIZE: &str = r7!("240e85d3-e495-4877-8609-4b4056c402f7");
const DARK_DEAL: &str = r7!("c527eb80-ccac-40b8-8377-c31121613128");
const DARETTI: &str = r7!("ea9f4de3-fc35-435a-8dff-a5657d14a9bd");
const REVEILLARK: &str = r7!("1be13ede-98f8-497e-800c-03e5802932b3");
const CREMATE: &str =
    include_str!("../../../../tests/fixtures/phase1-r5/c6a2e410-b182-48d1-aeb2-bc8de27e9cd2.json");

const P0: PlayerId = PlayerId(0);
const START: i64 = 20;
const TRACE_MODES: [TraceMode; 4] = [
    TraceMode::Off,
    TraceMode::Compact,
    TraceMode::Stream,
    TraceMode::Detailed,
];

fn runs() -> impl Iterator<Item = (TraceMode, u64)> {
    TRACE_MODES
        .into_iter()
        .flat_map(|mode| [1, u64::MAX].map(|quantum| (mode, quantum)))
}

fn board(card: &str) -> Board {
    boards(&[card])
}

fn boards(cards: &[&str]) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for card in cards {
        let result = mtg_witness::compile_pinned(card);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("counted-result witness failed to lower: {result:?}");
        };
        assert_eq!(definition_tiers(&definition).unwrap(), Tiers::EXECUTES);
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    let mut board = Board::new(catalog, "counted-results")
        .step(TurnStep::PrecombatMain)
        .seats(2)
        .seed([23; 32]);
    for seat in 0..2 {
        board = board.life(PlayerId(seat), START.into());
    }
    board
}

fn rejected(card: &str) -> (String, String) {
    match mtg_witness::compile_pinned(card) {
        mtg_compiler::CompileResult::Unsupported { path, reason } => (path, reason),
        other => panic!("expected an explicit rejection: {other:?}"),
    }
}

fn checked(g: &Game) {
    g.validate_state().unwrap();
    let snapshot = g.snapshot().unwrap();
    let restored = Game::restore(g.prepared.as_ref().clone(), &snapshot).unwrap();
    assert_eq!(restored.snapshot().unwrap(), snapshot);
}

/// Resolve to an empty stack at `quantum`, answering each sacrifice with
/// `sacrifice`; replay is proven at every decision.
fn resolve(g: &mut Game, quantum: u64, sacrifice: &[ObjectId]) {
    for _ in 0..32 {
        let d = Driver::request(g, quantum);
        let answer = match &d.reason {
            Reason::Priority if g.state.rules.stack.is_empty() => {
                checked(g);
                assert_recoverable((&*g).into());
                return;
            }
            Reason::Priority => mtg_witness::temporary::pass(&d),
            Reason::Sacrifice => d.pick_objects(sacrifice.to_vec()),
            reason => panic!("unexpected decision {reason:?}"),
        };
        assert_recoverable((&*g).into());
        g.respond(d.player, d.id, answer).unwrap();
    }
    panic!("no empty-stack priority");
}

fn in_hand(g: &Game) -> usize {
    g.state
        .rules
        .objects
        .values()
        .filter(|o| o.zone == Zone::Hand { owner: P0 })
        .count()
}

fn zone(g: &Game, card: u32) -> Zone {
    g.zone(Driver::object(g, card)).unwrap()
}

fn life(g: &Game, seat: usize) -> Quantity {
    g.state.rules.players[seat].life.clone()
}

/// Tolarian Winds: "Discard all the cards in your hand, then draw that many
/// cards." The draw counts the cards actually discarded: three cards give
/// three draws, and an otherwise empty hand draws none.
#[test]
fn tolarian_winds_draws_as_many_cards_as_it_discarded() {
    for (mode, quantum) in runs() {
        for held in [3u32, 0] {
            let mut board = board(TOLARIAN_WINDS)
                .permanent_or_hand("Tolarian Winds", 0, 0, true)
                .permanent_or_hand("Island", 0, 0, false)
                .permanent_or_hand("Island", 0, 0, false);
            for _ in 0..held {
                board = board.permanent_or_hand("Grizzly Bears", 0, 0, true);
            }
            let mut g = Game::with_trace(board.libraries("Swamp", 6).prepare(), mode);
            Driver::cast(&mut g, CardId(0));
            Driver::pay(&mut g, &[1, 2]);
            resolve(&mut g, quantum, &[]);
            for card in 3..3 + held {
                assert_eq!(zone(&g, card), Zone::Graveyard { owner: P0 });
            }
            assert_eq!(in_hand(&g), held as usize);
        }
    }
}

/// Fateful Showdown: "Fateful Showdown deals damage to any target equal to
/// the number of cards in your hand. Discard all the cards in your hand,
/// then draw that many cards." The damage reads the hand before the
/// discard, and the draw counts the two cards discarded.
#[test]
fn fateful_showdown_draws_the_cards_it_discarded_after_its_damage() {
    for (mode, quantum) in runs() {
        let mut board = board(FATEFUL_SHOWDOWN).permanent_or_hand("Fateful Showdown", 0, 0, true);
        for _ in 0..4 {
            board = board.permanent_or_hand("Mountain", 0, 0, false);
        }
        let prepared = board
            .permanent_or_hand("Grizzly Bears", 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 0, 0, true)
            .libraries("Swamp", 6)
            .prepare();
        let mut g = Game::with_trace(prepared, mode);
        Driver::cast(&mut g, CardId(0));
        let d = Driver::request(&mut g, u64::MAX);
        let answer = d.entity_targets(vec![TargetEntity::Player {
            player: PlayerId(1),
        }]);
        g.respond(d.player, d.id, answer).unwrap();
        Driver::pay(&mut g, &[1, 2, 3, 4]);
        resolve(&mut g, quantum, &[]);
        assert_eq!(life(&g, 1), (START - 2).into());
        for card in [5, 6] {
            assert_eq!(zone(&g, card), Zone::Graveyard { owner: P0 });
        }
        assert_eq!(in_hand(&g), 2);
    }
}

/// Heartwarming Redemption: "Discard all the cards in your hand, then draw
/// that many cards plus one. You gain life equal to the number of cards in
/// your hand." The counted result composes with arithmetic, and the later
/// hand count reads the hand after the draw: three discarded, four drawn,
/// four life.
#[test]
fn heartwarming_redemption_draws_one_more_than_it_discarded_then_gains_the_hand() {
    for (mode, quantum) in runs() {
        let prepared = board(HEARTWARMING_REDEMPTION)
            .permanent_or_hand("Heartwarming Redemption", 0, 0, true)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Plains", 0, 0, false)
            .permanent_or_hand("Grizzly Bears", 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 0, 0, true)
            .libraries("Swamp", 6)
            .prepare();
        let mut g = Game::with_trace(prepared, mode);
        Driver::cast(&mut g, CardId(0));
        Driver::pay(&mut g, &[1, 2, 3, 4]);
        resolve(&mut g, quantum, &[]);
        for card in [5, 6, 7] {
            assert_eq!(zone(&g, card), Zone::Graveyard { owner: P0 });
        }
        assert_eq!(in_hand(&g), 4);
        assert_eq!(life(&g, 0), (START + 4).into());
    }
}

/// Victimize: "Choose two target creature cards in your graveyard.
/// Sacrifice a creature. If you do, return the chosen cards to the
/// battlefield tapped." The chosen cards are the two targets, not the
/// sacrificed creature or an untargeted graveyard card; with no creature to
/// sacrifice, nothing returns.
#[test]
fn victimize_returns_its_targets_only_if_a_creature_was_sacrificed() {
    for (mode, quantum) in runs() {
        for fodder in [true, false] {
            let mut board = board(VICTIMIZE)
                .permanent_or_hand("Victimize", 0, 0, true)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Swamp", 0, 0, false)
                .permanent_or_hand("Swamp", 0, 0, false)
                .card("Grizzly Bears", 0, 0, Zone::Graveyard { owner: P0 })
                .card("Grizzly Bears", 0, 0, Zone::Graveyard { owner: P0 })
                .card("Grizzly Bears", 0, 0, Zone::Graveyard { owner: P0 });
            if fodder {
                board = board.permanent_or_hand("Grizzly Bears", 0, 0, false);
            }
            let mut g = Game::with_trace(board.libraries("Swamp", 3).prepare(), mode);
            let chosen = [Driver::object(&g, 4), Driver::object(&g, 5)];
            Driver::cast(&mut g, CardId(0));
            let d = Driver::request(&mut g, u64::MAX);
            let answer = d.pick_objects(chosen.to_vec());
            g.respond(d.player, d.id, answer).unwrap();
            Driver::pay(&mut g, &[1, 2, 3]);
            let sacrifice: Vec<_> = if fodder {
                vec![Driver::object(&g, 7)]
            } else {
                vec![]
            };
            resolve(&mut g, quantum, &sacrifice);
            assert_eq!(zone(&g, 6), Zone::Graveyard { owner: P0 });
            for card in [4, 5] {
                let object = g.current(Driver::object(&g, card)).unwrap();
                if fodder {
                    assert_eq!((object.zone, object.tapped), (Zone::Battlefield, true));
                } else {
                    assert_eq!(object.zone, Zone::Graveyard { owner: P0 });
                }
            }
            if fodder {
                assert_eq!(zone(&g, 7), Zone::Graveyard { owner: P0 });
            }
        }
    }
}

/// Reveillark: "When this creature leaves the battlefield, return up to two
/// target creature cards with power 2 or less from your graveyard to the
/// battlefield." Up to two targets may be one (CR 115.1, 601.2c): only the
/// chosen card enters. With two chosen, a target that left the graveyard
/// before resolution is illegal (CR 608.2b) and the other still enters, in
/// the one simultaneous move.
#[test]
fn reveillark_returns_only_its_chosen_legal_targets() {
    for (mode, quantum) in runs() {
        for exiled in [false, true] {
            let mut board = boards(&[REVEILLARK, CREMATE])
                .permanent_or_hand("Reveillark", 0, 0, false)
                .permanent_or_hand("Murder", 0, 0, true);
            for _ in 0..3 {
                board = board.permanent_or_hand("Swamp", 0, 0, false);
            }
            let prepared = board
                .permanent_or_hand("Cremate", 0, 0, true)
                .permanent_or_hand("Swamp", 0, 0, false)
                .card("Grizzly Bears", 0, 0, Zone::Graveyard { owner: P0 })
                .card("Grizzly Bears", 0, 0, Zone::Graveyard { owner: P0 })
                .libraries("Island", 3)
                .prepare();
            let mut g = Game::with_trace(prepared, mode);
            Driver::cast(&mut g, CardId(1));
            let picked = Driver::object(&g, 0);
            Driver::pick_object(&mut g, picked);
            Driver::pay(&mut g, &[2, 3, 4]);
            let d = (0..8)
                .map(|_| {
                    let d = Driver::request(&mut g, quantum);
                    if d.reason == Reason::Priority {
                        g.respond(d.player, d.id, mtg_witness::temporary::pass(&d))
                            .unwrap();
                    }
                    d
                })
                .find(|d| d.reason != Reason::Priority)
                .expect("no Reveillark targets");
            assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
            let chosen: &[u32] = if exiled { &[7, 8] } else { &[7] };
            assert_recoverable((&g).into());
            let answer = d.pick_objects(
                chosen
                    .iter()
                    .map(|&card| Driver::object(&g, card))
                    .collect(),
            );
            g.respond(d.player, d.id, answer).unwrap();
            if exiled {
                Driver::cast(&mut g, CardId(5));
                let picked = Driver::object(&g, 8);
                Driver::pick_object(&mut g, picked);
                Driver::pay(&mut g, &[6]);
            }
            resolve(&mut g, quantum, &[]);
            assert_eq!(zone(&g, 0), Zone::Graveyard { owner: P0 });
            let bear = g.current(Driver::object(&g, 7)).unwrap();
            assert_eq!((bear.zone, bear.tapped), (Zone::Battlefield, false));
            let other = if exiled {
                Zone::Exile
            } else {
                Zone::Graveyard { owner: P0 }
            };
            assert_eq!(zone(&g, 8), other);
        }
    }
}

/// Negative neighbours stay explicit rejections: Dark Deal's "that many"
/// follows a discard by each player, a group the count would have to split
/// per player, and Daretti's "+2: Discard up to two cards, then draw that
/// many cards" stops at its up-to discard count, which Kernel IR's discard
/// cannot express.
#[test]
fn per_player_and_up_to_discards_stay_rejected() {
    for (card, path, reason) in [
        (DARK_DEAL, "account", "account:amount:that-much"),
        (
            DARETTI,
            "account",
            "account:printed:count:/effects/0/steps/0",
        ),
    ] {
        assert_eq!(rejected(card), (path.to_owned(), reason.to_owned()));
    }
}
