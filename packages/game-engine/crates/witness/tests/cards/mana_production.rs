//! CR 106.4, 605.1, 608.2h: fixed and counted production while resolving.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020260925.txt
use mtg_compiler::CompileResult;
use mtg_core::testkit::*;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const DARK_RITUAL: &str = record!("53f7c868-b03e-4fc2-8dcf-a75bbfa3272b");
const SEETHING_SONG: &str = record!("64bf8929-f5f2-4d50-8667-13b1d007bcfc");
const CHANNEL_THE_SUNS: &str = record!("d1b1be96-b2aa-4386-97d2-eb0a8cc47210");
const BATTLE_HYMN: &str = record!("4b977117-741c-4157-8fcf-719e475a8a4c");
const BLACK_MARKET: &str = record!("21338b71-37f5-4121-9b84-565025ebcd17");
const DISENCHANT: &str = record!("a7e97fa9-4b72-4548-b854-5be5f18a6f1a");
const GEMSTONE_MINE: &str = record!("0c828f10-4775-492f-9224-1e2814ad2cad");
const CRIME_NOVELIST: &str = record!("5996b1d0-7fe3-4fec-8730-9db901d887b1");
const ROSE: &str = record!("5a721c27-3e02-4f60-995e-b29d678d93b3");

const P0: PlayerId = PlayerId(0);
const Q: u64 = u64::MAX;

fn board(raw: &str, name: &str) -> Board {
    board_with(&[raw]).permanent_or_hand(name, 0, 0, true)
}

fn board_with(records: &[&str]) -> Board {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in records {
        let result = mtg_witness::compile_pinned(raw);
        let CompileResult::Lowered { definition } = result else {
            panic!("frozen mana-production witness did not lower: {result:?}");
        };
        catalog
            .definitions
            .retain(|candidate| candidate.oracle_id != definition.oracle_id);
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    Board::new(catalog, "mana-production")
        .seats(2)
        .step(TurnStep::PrecombatMain)
}

fn pass_round(game: &mut Game) {
    for _ in game.live_players() {
        Driver::pass(game);
    }
}

fn mana(game: &Game, color: Color) -> Quantity {
    game.mana(P0, color).unwrap_or_default()
}

#[test]
fn spells_credit_the_printed_fixed_bundle() {
    for (raw, name, land, lands, expected) in [
        (DARK_RITUAL, "Dark Ritual", "Swamp", 1, &[(Color::B, 3)][..]),
        (
            SEETHING_SONG,
            "Seething Song",
            "Mountain",
            3,
            &[(Color::R, 5)],
        ),
        (
            CHANNEL_THE_SUNS,
            "Channel the Suns",
            "Forest",
            4,
            &[
                (Color::W, 1),
                (Color::U, 1),
                (Color::B, 1),
                (Color::R, 1),
                (Color::G, 1),
            ],
        ),
    ] {
        let mut prepared = board(raw, name);
        for _ in 0..lands {
            prepared = prepared.permanent_or_hand(land, 0, 0, false);
        }
        let mut game = Game::new(prepared.libraries("Forest", 4).prepare());
        Driver::cast(&mut game, CardId(0));
        Driver::pay(&mut game, &(1..=lands).collect::<Vec<_>>());
        assert_eq!(game.state.rules.stack.len(), 1);
        for &(color, _) in expected {
            assert_eq!(mana(&game, color), Quantity::zero());
        }
        pass_round(&mut game);
        // The complete bundle settles in one rule step even at quantum one.
        for _ in 0..32 {
            if mana(&game, expected[0].0) > Quantity::zero() {
                break;
            }
            assert!(matches!(
                game.advance(Budget::new(1)),
                Advance::Suspended { .. }
            ));
        }
        for &(color, amount) in expected {
            assert_eq!(mana(&game, color), Quantity::from(amount));
        }
        assert_recoverable((&game).into());
        assert_eq!(Driver::request(&mut game, Q).reason, Reason::Priority);
        assert!(game.state.rules.stack.is_empty());
    }
}

#[test]
fn battle_hymn_reads_the_creature_count_on_resolution() {
    for destroy in [false, true] {
        let mut game = Game::new(
            board(BATTLE_HYMN, "Battle Hymn")
                .permanent_or_hand("Mountain", 0, 0, false)
                .permanent_or_hand("Forest", 0, 0, false)
                .permanent_or_hand("Llanowar Elves", 0, 0, false)
                .permanent_or_hand("Lightning Bolt", 1, 1, true)
                .permanent_or_hand("Mountain", 1, 1, false)
                .libraries("Forest", 4)
                .prepare(),
        );
        let creature = Driver::object(&game, 3);
        Driver::cast(&mut game, CardId(0));
        Driver::pay(&mut game, &[1, 2]);
        if destroy {
            Driver::pass(&mut game);
            Driver::cast(&mut game, CardId(4));
            Driver::pick_object(&mut game, creature);
            Driver::pay(&mut game, &[5]);
            pass_round(&mut game);
            assert_eq!(Driver::request(&mut game, Q).reason, Reason::Priority);
            assert!(game.zone(creature).is_none());
            assert_eq!(game.state.rules.stack.len(), 1);
        }
        pass_round(&mut game);
        assert_eq!(Driver::request(&mut game, Q).reason, Reason::Priority);
        assert!(game.state.rules.stack.is_empty());
        assert_eq!(mana(&game, Color::R), Quantity::from(i64::from(!destroy)));
        assert_recoverable((&game).into());
    }
}

/// CR 605.1b, 608.2h: a main-phase trigger uses the stack and reads its
/// own counters through LKI if its source leaves before it resolves.
#[test]
fn black_market_adds_mana_from_its_departed_source() {
    let mut game = Game::new(
        board_with(&[BLACK_MARKET, DISENCHANT])
            .step(TurnStep::Draw)
            .permanent_or_hand("Black Market", 0, 0, false)
            .permanent_or_hand("Lightning Bolt", 0, 0, true)
            .permanent_or_hand("Grizzly Bears", 1, 1, false)
            .permanent_or_hand("Mountain", 0, 0, false)
            .permanent_or_hand("Disenchant", 1, 1, true)
            .permanent_or_hand("Plains", 1, 1, false)
            .permanent_or_hand("Plains", 1, 1, false)
            .libraries("Forest", 4)
            .prepare(),
    );
    let market = Driver::object(&game, 0);
    let creature = Driver::object(&game, 2);
    Driver::cast(&mut game, CardId(1));
    Driver::pick_object(&mut game, creature);
    Driver::pay(&mut game, &[3]);
    pass_round(&mut game); // Lightning Bolt
    pass_round(&mut game); // Black Market's charge-counter trigger
    pass_round(&mut game); // End of draw step
    let choice = Driver::request(&mut game, Q);
    assert_eq!(choice.reason, Reason::Priority);
    assert_eq!(game.turn().step, TurnStep::PrecombatMain);
    assert_eq!(mana(&game, Color::B), Quantity::zero());
    assert!(matches!(&game.state.rules.stack[..],
            [entry] if entry.source == Some(market) && matches!(entry.kind, StackKind::Triggered { .. })));
    Driver::pass(&mut game);
    Driver::cast(&mut game, CardId(4));
    Driver::pick_object(&mut game, market);
    Driver::pay(&mut game, &[5, 6]);
    pass_round(&mut game); // Disenchant
    assert_eq!(Driver::request(&mut game, Q).reason, Reason::Priority);
    assert!(game.zone(market).is_none());
    assert_recoverable((&game).into());
    pass_round(&mut game); // Black Market's production trigger
    assert_eq!(Driver::request(&mut game, Q).reason, Reason::Priority);
    assert!(game.state.rules.stack.is_empty());
    assert_eq!(mana(&game, Color::B), Quantity::from(1));
    assert_recoverable((&game).into());
}

#[test]
fn unproved_mana_origins_and_controls_reject_at_their_boundary() {
    for (raw, expected) in [
        (GEMSTONE_MINE, "unsupported mana control"),
        (CRIME_NOVELIST, "trigger mana origin"),
    ] {
        let result = mtg_witness::compile_pinned(raw);
        assert!(
            matches!(&result, CompileResult::Unsupported { path, reason }
                if !path.is_empty() && reason.contains(expected)),
            "{result:?}"
        );
    }
    // The frozen Raid line is unsupported by the parser. The parsed Junk
    // sacrifice clause is also checked separately as a compiler unit witness.
    let result = mtg_witness::compile_pinned(ROSE);
    assert!(
        matches!(&result, CompileResult::Unsupported { path, .. } if !path.is_empty()),
        "{result:?}"
    );
}
