//! Artifact lands are played and match both artifact and land filters (CR 205.2b, 305.9).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::kir::definition_tiers;
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, setup};

const CARDS: [&str; 5] = [
    record!("f4819061-b0b5-48ab-af7b-6525c3d2eab7"), // Great Furnace
    record!("8dc067bf-f78f-4ac4-b6e7-b305c42cf0bc"), // Darksteel Citadel
    record!("84d32e68-72b9-432d-a023-7bc6a26b8ad0"), // Shatter
    record!("6e880df6-fc00-43d2-a9c8-f575f40b78c6"), // Stone Rain
    record!("9d8fe3f8-5027-4f9e-999e-e277caa96478"), // Disperse
];

#[test]
fn artifact_lands_are_played_and_match_artifact_and_land_filters() {
    for raw in CARDS {
        definition_tiers(&mtg_witness::lower(raw)).unwrap();
    }
    for (name, ending) in [
        ("Great Furnace", "zone 0=G0"),
        ("Darksteel Citadel", "zone 0=B"),
    ] {
        let mut g = setup(
            &CARDS,
            &format!(
                "any; 0H {name}; 0H Shatter; 0H Stone Rain; 0H Disperse; 0B Mountain*6; 0B Island; libs Island*8"
            ),
        );
        check(&g, "can_cast 0=n");
        exec(&mut g, "land 0; req; recover");
        assert_eq!(g.state.rules.turn.lands_played, 1, "{name}");
        check(&g, "zone 0=B; can_cast 3=n");
        for (announce, payment) in [
            ("cast 2", "t 4; pay 5,6,7; settle"),
            ("cast 1", "t 0; pay 8,9; settle"),
        ] {
            exec(&mut g, announce);
            let d = g.req();
            assert!(matches!(d.reason, Reason::Targets { .. }), "{d:?}");
            assert!(d.objects_offered().contains(&g.obj(0)), "{name}: {d:?}");
            exec(&mut g, payment);
        }
        check(&g, ending);
        assert_recoverable_pending(&g);
    }
}
