//! CR 305.9: a land that is also an artifact is only played, never cast.
//! CR 205.2b: on the battlefield it meets an artifact filter and a land
//! filter, and fails a nonland one.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::kir::definition_tiers;
use mtg_core::testkit::*;
use mtg_witness::record;

const CARDS: [&str; 5] = [
    record!("f4819061-b0b5-48ab-af7b-6525c3d2eab7"), // Great Furnace
    record!("8dc067bf-f78f-4ac4-b6e7-b305c42cf0bc"), // Darksteel Citadel
    record!("84d32e68-72b9-432d-a023-7bc6a26b8ad0"), // Shatter
    record!("6e880df6-fc00-43d2-a9c8-f575f40b78c6"), // Stone Rain
    record!("9d8fe3f8-5027-4f9e-999e-e277caa96478"), // Disperse
];

/// Seat 0 casts board id `spell`; its target decision offers board id
/// `land`, and the spell resolves at board id `target`.
fn cast_offering(g: &mut Game, spell: u32, land: u32, target: u32) {
    Driver::cast(g, CardId(spell));
    let d = g.req();
    assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
    let land = g.obj(land);
    assert!(
        d.index(&Candidate::Object { object: land }).is_some(),
        "{d:?}"
    );
    let target = g.obj(target);
    g.reply(&d, d.targets(vec![target]));
    g.finish_pay().resolve();
}

#[test]
fn an_artifact_land_is_played_and_meets_artifact_and_land_filters() {
    let catalog = mtg_witness::catalog_defs(CARDS.into_iter().map(|raw| {
        let def = mtg_witness::lower(raw);
        // Executes at least: a rejected definition errs here.
        definition_tiers(&def).unwrap();
        def
    }));
    // (land, stays after Shatter)
    for (name, indestructible) in [("Great Furnace", false), ("Darksteel Citadel", true)] {
        let mut g = Board::from_catalog(catalog.clone(), "artifact-lands")
            .hand(0, name)
            .hand(0, "Shatter")
            .hand(0, "Stone Rain")
            .hand(0, "Disperse")
            .battlefield_n(0, "Mountain", 6)
            .battlefield(0, "Island")
            .libraries("Island", 8)
            .game(TraceMode::Detailed);
        let land = g.obj(0);

        // CR 305.9: offered as a land play and never as a cast.
        let d = g.req();
        let play = Candidate::Action {
            action: Action::PlayLand { object: land },
        };
        let cast = Candidate::Action {
            action: Action::Cast { card: land },
        };
        assert!(d.candidates.contains(&play), "{name}: {d:?}");
        assert!(!d.candidates.contains(&cast), "{name}: {d:?}");
        Driver::action(&mut g, Action::PlayLand { object: land });
        g.req();
        assert_eq!(g.state.rules.turn.lands_played, 1, "{name}");
        assert_eq!(g.card_zone(0), Some(Zone::Battlefield), "{name}");
        assert_restorable(&g);
        assert_recoverable_pending(&g);

        // CR 205.2b: "nonland permanent" matches nothing here, so Disperse
        // has no target and is not offered.
        let d = g.req();
        let disperse = Candidate::Action {
            action: Action::Cast { card: g.obj(3) },
        };
        assert!(!d.candidates.contains(&disperse), "{name}: {d:?}");

        // "Target land" offers it; Stone Rain takes a Mountain.
        cast_offering(&mut g, 2, 0, 4);
        // "Target artifact" offers it and destroys it unless indestructible.
        cast_offering(&mut g, 1, 0, 0);
        let zone = if indestructible {
            Zone::Battlefield
        } else {
            Zone::Graveyard { owner: PlayerId(0) }
        };
        assert_eq!(g.card_zone(0), Some(zone), "{name}");
        assert_restorable(&g);
        assert_recoverable_pending(&g);
    }
}
