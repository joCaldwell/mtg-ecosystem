//! CR 305.9: a land that is also an artifact is only played, never cast.
//! CR 205.2b: on the battlefield it meets an artifact filter and a land
//! filter, and fails a nonland one.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::kir::definition_tiers;
use mtg_core::testkit::*;
use mtg_witness::equipped::pay_and_resolve;

macro_rules! record {
    ($id:literal) => {
        include_str!(concat!("../../../../tests/fixtures/cards/", $id, ".json"))
    };
}

const CARDS: [&str; 5] = [
    record!("f4819061-b0b5-48ab-af7b-6525c3d2eab7"), // Great Furnace
    record!("8dc067bf-f78f-4ac4-b6e7-b305c42cf0bc"), // Darksteel Citadel
    record!("84d32e68-72b9-432d-a023-7bc6a26b8ad0"), // Shatter
    record!("6e880df6-fc00-43d2-a9c8-f575f40b78c6"), // Stone Rain
    record!("9d8fe3f8-5027-4f9e-999e-e277caa96478"), // Disperse
];

fn catalog() -> Catalog {
    let mut catalog = FixtureCatalog::Witness.get().clone();
    for raw in CARDS {
        let result = mtg_witness::compile_pinned(raw);
        let mtg_compiler::CompileResult::Lowered { definition } = result else {
            panic!("artifact-land witness did not lower: {result:?}")
        };
        definition.validate().unwrap();
        // Executes at least: a rejected definition errs here.
        definition_tiers(&definition).unwrap();
        catalog
            .definitions
            .retain(|d| d.oracle_id != definition.oracle_id);
        catalog.definitions.push(*definition);
    }
    catalog
        .definitions
        .sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
    catalog
}

fn checked(g: &Game) {
    assert_restorable(g);
    assert_recoverable_pending(g);
}

/// Seat 0 casts board id `spell`; its target decision offers board id
/// `land`, and the spell resolves at board id `target`.
fn cast_offering(g: &mut Game, spell: u32, land: u32, target: u32) {
    Driver::action(
        g,
        Action::Cast {
            card: Driver::object(g, spell),
        },
    );
    let d = Driver::request(g, u64::MAX);
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    let land = Driver::object(g, land);
    assert!(
        d.index(&Candidate::Object { object: land }).is_some(),
        "{d:?}"
    );
    let target = Driver::object(g, target);
    g.respond(d.player, d.id, d.targets(vec![target])).unwrap();
    pay_and_resolve(g, u64::MAX, vec![]);
    Driver::request(g, u64::MAX);
}

#[test]
fn an_artifact_land_is_played_and_meets_artifact_and_land_filters() {
    // (land, stays after Shatter)
    for (name, indestructible) in [("Great Furnace", false), ("Darksteel Citadel", true)] {
        let mut board = Board::new(catalog(), "artifact-lands")
            .step(TurnStep::PrecombatMain)
            .permanent_or_hand(name, 0, 0, true)
            .permanent_or_hand("Shatter", 0, 0, true)
            .permanent_or_hand("Stone Rain", 0, 0, true)
            .permanent_or_hand("Disperse", 0, 0, true);
        for _ in 0..6 {
            board = board.permanent_or_hand("Mountain", 0, 0, false);
        }
        board = board.permanent_or_hand("Island", 0, 0, false);
        let mut g = Game::with_trace(board.libraries("Island", 8).prepare(), TraceMode::Detailed);
        let land = Driver::object(&g, 0);

        // CR 305.9: offered as a land play and never as a cast.
        let d = Driver::request(&mut g, u64::MAX);
        let play = Candidate::Action {
            action: Action::PlayLand { object: land },
        };
        let cast = Candidate::Action {
            action: Action::Cast { card: land },
        };
        assert!(d.candidates.contains(&play), "{name}: {d:?}");
        assert!(!d.candidates.contains(&cast), "{name}: {d:?}");
        Driver::action(&mut g, Action::PlayLand { object: land });
        Driver::request(&mut g, u64::MAX);
        assert_eq!(g.state.rules.turn.lands_played, 1, "{name}");
        let land = Driver::object(&g, 0);
        assert_eq!(g.zone(land), Some(Zone::Battlefield), "{name}");
        checked(&g);

        // CR 205.2b: "nonland permanent" matches nothing here, so Disperse
        // has no target and is not offered.
        let d = Driver::request(&mut g, u64::MAX);
        let disperse = Candidate::Action {
            action: Action::Cast {
                card: Driver::object(&g, 3),
            },
        };
        assert!(!d.candidates.contains(&disperse), "{name}: {d:?}");

        // "Target land" offers it; Stone Rain takes a Mountain.
        cast_offering(&mut g, 2, 0, 4);
        // "Target artifact" offers it and destroys it unless indestructible.
        cast_offering(&mut g, 1, 0, 0);
        let land = Driver::object(&g, 0);
        let zone = if indestructible {
            Zone::Battlefield
        } else {
            Zone::Graveyard { owner: PlayerId(0) }
        };
        assert_eq!(g.zone(land), Some(zone), "{name}");
        checked(&g);
    }
}
