//! Pronoun antecedents and a spell's stack mana value (CR 202.3e, 603.10a, 608.2b/h, 509.3d).
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use mtg_contracts::kir::{ExecutionTier, definition_tiers};
use mtg_core::testkit::*;
use mtg_witness::{check, exec, record, run, run_cases, setup};

const RAPPORT: &str = record!("7121b877-d262-4627-acd8-a159f8a779b1");
const KIRIN: &str = record!("31d572b8-2c5e-4819-b2a6-e7ef90872d9e");
const PLAGUE: &str = record!("91cac048-90ca-41bc-9177-56c78453c4a2");
const VIGILANTE: &str = record!("31c77036-8627-476a-996b-2a6b005c9e12");
const LAMPREY: &str = record!("f5b374d8-bf22-44f7-a18a-18c096a84640");
const SOWER: &str = record!("e5cc1492-c9cc-48f0-8c11-02ead883675c");
const DISPATCH: &str = record!("133c99c0-3652-410f-8100-68015a47af9f");
const HASTE_MAGIC: &str = record!("5249dd0d-3bda-452e-ac6e-774c0ebc2e41");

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

#[test]
fn a_later_paragraph_names_an_earlier_target_or_the_latest_object() {
    run_cases(&[
        (
            "the addendum grants vigilance and counters to the original recipients",
            &[record!("97435e03-2fff-4fe0-8fa9-69ab0a046a33")],
            "0H Unbreakable Formation; 0B Plains*3; 0B Grizzly Bears*2; 1B Grizzly Bears; libs Plains*5",
            "play 0 pay=1..=3 check",
            "pt 4=3/3; has_kw 4=Indestructible; has_kw 5=Vigilance; ctr 6:+1=0; no_kw 6=Vigilance",
        ),
        (
            "both targets skip untapping even when one taps in response",
            &[record!("9e3fd1e9-7db6-40de-b1de-cd8cc9f60590")],
            "0H Send to Sleep; 0B Island*2; 0G Giant Growth*2; 1B Grizzly Bears; 1B Llanowar Elves; libs Forest*5",
            "cast 0; t 5,6; pay 1,2; pass; mana 6; settle; to_main 1",
            "tap 5=y; tap 6=y",
        ),
        (
            "declared attackers across defenders share the pump",
            &[record!("57e4a1c0-4218-4a07-88e7-d6083884c2b6")],
            "step=BeginCombat; 0B Champions from Beyond; 0B Grizzly Bears*9; libs Island*5",
            "atk 1->1,2->2,3->1,4->1,5->1,6->1,7->1,8->1; choice; order 0,1; choice; pick -; choice; order 0,1; settle",
            "pt 1=6/6; pt 8=6/6; pt 9=2/2; hand 0=1",
        ),
        (
            // CR 207.2c, 601.2c: the ability word's paragraph names the spell's target.
            "dispatch exiles the target with metalcraft",
            &[DISPATCH],
            "0H Dispatch; 0B Plains; 0B Darksteel Relic*3; 1B Grizzly Bears; libs Plains*4",
            "cast 0; t 5; pay 1; settle",
            "zone 5=E",
        ),
        (
            "dispatch only taps without metalcraft",
            &[DISPATCH],
            "0H Dispatch; 0B Plains; 0B Darksteel Relic*2; 1B Grizzly Bears; libs Plains*4",
            "cast 0; t 4; pay 1; settle",
            "zone 4=B; tap 4=y",
        ),
        (
            // CR 608.2c: "it" names the card the latest sentence exiled.
            "haste magic lets its controller play the exiled card",
            &[HASTE_MAGIC],
            "0H Haste Magic; 0B Mountain*2; 0B Grizzly Bears; 0L Forest; libs Island*4",
            "cast 0; t 3; pay 1,2; settle; req; chk can_land 4=y",
            "zone 4=E; pt 3=5/3",
        ),
    ]);

    // CR 608.2h: recover between draws, while the counted set is still bound.
    let mut g = setup(
        &[
            record!("bc72d463-8818-4c19-bd5a-f47841d1adb0"),
            record!("9b9a10ff-5a5d-4df8-88aa-18d84ff9117c"),
        ],
        "0H Gird for Battle; 0B Plains; 0B Grizzly Bears*3; 0H Inspiring Call; 0B Forest*3; libs Forest*5",
    );
    exec(
        &mut g,
        "cast 0; t 2,3; pay 1; settle; play 5 pay=6..=8 prio; pass 4",
    );
    assert!((0..100).any(
        |_| matches!(g.advance(Budget::new(1)), Advance::Suspended { .. })
            && g.hand_cards(0).len() == 1
    ));
    exec(&mut g, "recover; settle");
    check(
        &g,
        "hand 0=2; has_kw 2=Indestructible; has_kw 3=Indestructible; no_kw 4=Indestructible",
    );
}
