//! Pronoun antecedents and a spell's stack mana value (CR 202.3e, 603.10a, 608.2b/h, 509.3d).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::kir::{ExecutionTier, definition_tiers};
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run, setup};

const RAPPORT: &str = record!("7121b877-d262-4627-acd8-a159f8a779b1");
const KIRIN: &str = record!("31d572b8-2c5e-4819-b2a6-e7ef90872d9e");
const PLAGUE: &str = record!("91cac048-90ca-41bc-9177-56c78453c4a2");
const VIGILANTE: &str = record!("31c77036-8627-476a-996b-2a6b005c9e12");
const LAMPREY: &str = record!("f5b374d8-bf22-44f7-a18a-18c096a84640");
const SOWER: &str = record!("e5cc1492-c9cc-48f0-8c11-02ead883675c");

#[test]
fn predators_rapport_uses_current_stats_of_the_still_legal_target() {
    for (response, mana, life) in [
        ("Giant Growth", "Forest", "life 0=50"),
        ("Unsummon", "Island", "life 0=40"),
    ] {
        let mut g = setup(
            &[RAPPORT],
            &format!(
                "any; 0H Predator's Rapport; 0B Forest*3; 0B Grizzly Bears; 1B Grizzly Bears; \
                      0H {response}; 0B {mana}; libs Forest*4"
            ),
        );
        exec(&mut g, "cast 0");
        assert_eq!(g.req().candidates, [Candidate::Object { object: g.obj(4) }]);
        exec(&mut g, "t 4; pay 1,2,3; play 6 t=4 pay=7 check");
        check(&g, life);
    }
}

#[test]
fn arcane_x_and_the_identity_of_the_blocking_creature() {
    for raw in [KIRIN, PLAGUE, VIGILANTE, LAMPREY, SOWER] {
        assert!(
            definition_tiers(&mtg_witness::lower(raw))
                .unwrap()
                .admits(ExecutionTier::Executes)
        );
    }

    let mut g = setup(
        &[KIRIN, PLAGUE],
        "any; 0B Bounteous Kirin; 0H Swallowing Plague; 0B Swamp*4; 1B Grizzly Bears; libs Swamp*4",
    );
    exec(&mut g, "cast 1");
    assert_eq!(g.req().reason, Reason::AnnounceX);
    exec(&mut g, "x 2; t 6; pay 2,3,4,5; choice; opt y; settle");
    check(&g, "life 0=46; zone 6=G1");

    for (raw, name, ending) in [
        (
            VIGILANTE,
            "Somberwald Vigilante",
            "dmg 1=1; ctr 1:-1=0; life 0=40; life 1=40",
        ),
        (
            LAMPREY,
            "Quagmire Lamprey",
            "dmg 1=0; ctr 1:-1=1; life 0=40; life 1=40",
        ),
        (
            SOWER,
            "Gloom Sower",
            "dmg 1=0; ctr 1:-1=0; life 0=42; life 1=38",
        ),
    ] {
        let g = run(
            &[raw],
            &format!("any; step=BeginCombat; 0B {name}; 1B Grizzly Bears; libs Plains*4"),
            "atk 0->1; blk 1->0; settle",
            ending,
        );
        check(&g, "step=Blockers; dmg 0=0; ctr 0:-1=0");
    }
}
