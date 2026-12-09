//! CR 118.3, 303.4, 601.2c/f–h, 702.5, 702.6, 702.34, 702.125, 702.133: flashback, jump-start, qualified equip, undaunted.
use super::*;
use mtg_witness::{check, exec, record as r7, setup};

const BLACKBLADE: &str = r7!("dca51281-fb21-45b6-beb4-1f13397caee2");
const ARMOR: &str = r7!("abc3f55e-5fc6-44b3-a2f5-b8f49d93249f");
const HERO: &str = r7!("fc8ee6e1-a2e1-4033-a164-7968fc79dd27");
const ANALYSIS: &str = r7!("579cbd92-797f-4cdf-91ed-fca7a523eae5");
const HARVEST: &str = r7!("6aeba615-2d37-4eb8-a377-41a517e95aa3");
const RETURN: &str = r7!("352b64d2-2ae5-44ee-a64f-94932ef545d3");
const INSIGHT: &str = r7!("a2cb30d7-c0a9-4f79-bc19-fc88c4986725");
const CALL: &str = r7!("cfb1b64b-bf78-4015-ac29-cdcdf2adaa02");
const EXHALATION: &str = r7!("9e0c66e9-7d2b-46bd-890e-886d0c029d1d");

#[test]
fn flashback_and_jump_start_graveyard_costs() {
    // Flashback with life + mana (Deep Analysis targeted, Acorn Harvest untargeted): reverses at 2 life, pays at 5.
    for (rec, name, land, targeted) in [
        (ANALYSIS, "Deep Analysis", "Island", true),
        (HARVEST, "Acorn Harvest", "Forest", false),
    ] {
        for life in [2, 5] {
            let mut g = setup(
                &[rec],
                &format!("any; life 0={life}; 0G {name}; 0B {land}*2; libs Island*4"),
            );
            let o = g.observe_seat(0);
            let h = o
                .view
                .objects
                .iter()
                .find(|o| o.zone == Zone::Graveyard { owner: PlayerId(0) })
                .unwrap()
                .handle
                .clone();
            assert_eq!(g.quote_cast_cost(PlayerId(0), &h, None).is_ok(), life >= 3);
            exec(
                &mut g,
                if targeted {
                    "cast 0; req; chk reason=Targets; t p0"
                } else {
                    "cast 0"
                },
            );
            exec(
                &mut g,
                &format!("req; chk reason=Pay; restore; chk life 0={life}; pay 1..=2"),
            );
            if life < 3 {
                check(
                    &g,
                    &format!("stack=0; zone 0=G0; life 0={life}; tap 1=n; tap 2=n"),
                );
            } else {
                exec(&mut g, "chk life 0=2; settle; recover; chk zone 0=E");
                if targeted {
                    check(&g, "hand 0=2");
                } else {
                    assert_eq!(
                        g.observe_seat(0)
                            .view
                            .objects
                            .iter()
                            .filter(|o| o
                                .characteristics
                                .as_ref()
                                .is_some_and(|c| c.has_subtype("Squirrel")))
                            .count(),
                        2
                    );
                }
            }
            assert_restorable(&g);
        }
    }

    // Dread Return: flashback sacrifices 3 controlled creatures after target.
    let mut g = setup(
        &[RETURN],
        "any; 0G Dread Return; 0G Colossal Dreadmaw; 0B Grizzly Bears*3; 1B Grizzly Bears; 0B Sol Ring; empty",
    );
    exec(
        &mut g,
        "cast 0; req; chk reason=Targets; t 1; finish_undo; req; chk reason=0:SacrificeCost; chk offer_objs=2; pickc 2; req; chk reason=0:SacrificeCost; chk offer_objs=3; pickc 3; req; chk reason=0:SacrificeCost; chk offer_objs=4; pickc 4; req; chk reason=0:Priority; chk zone 2=G0; chk zone 3=G0; chk zone 4=G0; chk zone 1=G0; settle; recover; chk zone 0=E; chk zone 1=B; chk zone 5=B",
    );

    // Jump-start (Chemister's Insight): needs hand card; private discard before exile.
    for has_discard in [false, true] {
        let extra = if has_discard {
            "; 0H Colossal Dreadmaw"
        } else {
            ""
        };
        let mut g = setup(
            &[INSIGHT],
            &format!(
                "any; 0G Chemister's Insight; 1H Grizzly Bears{extra}; 0B Island*4; libs Island*4"
            ),
        );
        check(
            &g,
            &format!("can_cast 0={}", if has_discard { "y" } else { "n" }),
        );
        if has_discard {
            exec(
                &mut g,
                "cast 0; pay 3..=6; req; chk reason=0:ChosenObjectCost; chk offer_objs=2; chk private 0=0; pickc 2; req; chk reason=0:Priority; chk zone 2=G0; settle; recover; chk hand 0=2; chk zone 0=E",
            );
        }
    }
}

#[test]
fn equip_qualifiers_and_undaunted_cost_reduction() {
    // Blackblade Reforged (legendary) and Hulkbuster Armor (Hero): qualified equip filters hosts; plain equip moves to Bears.
    for (rec, name, host, qm, pm) in [
        (
            BLACKBLADE,
            "Blackblade Reforged",
            "Isamaru, Hound of Konda",
            3,
            7,
        ),
        (ARMOR, "Hulkbuster Armor", "Amateur Hero", 3, 6),
    ] {
        let mut g = setup(
            &[rec, HERO],
            &format!(
                "any; unstarted; 0B {name}; 0B {host}; 0B Grizzly Bears; 1B {host}; 0B Plains*{}; empty",
                qm + pm
            ),
        );
        exec(
            &mut g,
            &format!(
                "act 0.0; req; chk offer_objs=1; t 1; pay 4..={}; settle; recover; chk attach 0=1; act 0.1; t 2; pay {}..={}; settle; recover; chk attach 0=2",
                3 + qm,
                4 + qm,
                3 + qm + pm
            ),
        );
    }

    // Undaunted (Sublime Exhalation untargeted, Curtains' Call targeted): reduces by live opponents (3 vs 2).
    for (rec, name, land, base, targeted) in [
        (EXHALATION, "Sublime Exhalation", "Plains", 6u32, false),
        (CALL, "Curtains' Call", "Swamp", 5, true),
    ] {
        for leaves in [false, true] {
            let mut g = setup(
                &[rec],
                &format!("any; 0H {name}; 0B Grizzly Bears; 1B Grizzly Bears; 0B {land}*7; empty"),
            );
            if leaves {
                g.concede(PlayerId(3)).unwrap();
            }
            g.expect_decision(0, Reason::Priority);
            assert_eq!(g.live_players().len(), if leaves { 3 } else { 4 });
            let o = g.observe_seat(0);
            let h = o
                .view
                .objects
                .iter()
                .find(|o| o.zone == Zone::Hand { owner: PlayerId(0) })
                .unwrap()
                .handle
                .clone();
            let want = base - if leaves { 2 } else { 3 };
            let quote = g.quote_cast_cost(PlayerId(0), &h, None).unwrap();
            assert_eq!(quote.generic, Quantity::from(i64::from(want)));
            exec(
                &mut g,
                if targeted {
                    "cast 0; req; chk reason=Targets; t 1,2; req"
                } else {
                    "cast 0; req"
                },
            );
            assert_eq!(g.top().unwrap().total_cost, quote);
            exec(
                &mut g,
                &format!(
                    "pay 3..={}; settle; recover; chk zone 1=G0; chk zone 2=G1",
                    3 + want
                ),
            );
        }
    }
}
