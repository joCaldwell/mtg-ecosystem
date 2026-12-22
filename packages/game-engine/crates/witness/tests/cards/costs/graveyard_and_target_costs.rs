//! CR 118.3, 303.4, 601.2c/f–h, 702.5, 702.6, 702.34, 702.125, 702.133: flashback, jump-start, qualified equip, undaunted.
use super::*;
use mtg_witness::{check, exec, record as r7, setup};

const BLACKBLADE: &str = r7!("dca51281-fb21-45b6-beb4-1f13397caee2");
const ARMOR: &str = r7!("abc3f55e-5fc6-44b3-a2f5-b8f49d93249f");
const HERO: &str = r7!("fc8ee6e1-a2e1-4033-a164-7968fc79dd27");
const ANALYSIS: &str = r7!("579cbd92-797f-4cdf-91ed-fca7a523eae5");
const DEVOTION: &str = r7!("7a5ff4d4-27b7-47d4-ba88-970c63c4e3fb");
const RETURN: &str = r7!("352b64d2-2ae5-44ee-a64f-94932ef545d3");
const INSIGHT: &str = r7!("a2cb30d7-c0a9-4f79-bc19-fc88c4986725");
const CALL: &str = r7!("cfb1b64b-bf78-4015-ac29-cdcdf2adaa02");
const EXHALATION: &str = r7!("9e0c66e9-7d2b-46bd-890e-886d0c029d1d");

#[test]
fn flashback_and_jump_start_graveyard_costs() {
    // Flashback with life + mana (Deep Analysis): reverses at 2 life, pays at 5.
    for life in [2, 5] {
        let mut g = setup(
            &[ANALYSIS],
            &format!("any; life 0={life}; 0G Deep Analysis; 0B Island*2; libs Island*4"),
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
        exec(&mut g, "cast 0; req; chk reason=Targets; t p0");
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
            exec(
                &mut g,
                "chk life 0=2; settle; recover; chk zone 0=E; chk hand 0=2",
            );
        }
        assert_restorable(&g);
    }
    // CR 601.2a: Increasing Devotion's hand cast makes five, its flashback cast ten.
    let mut g = setup(&[DEVOTION], "empty; 0H Increasing Devotion; 0B Plains*14");
    exec(
        &mut g,
        "cast 0; pay 1..=5; settle; cast 0; pay 6..=14; settle",
    );
    check(&g, "tok 0=15; zone 0=E");

    // Dread Return: flashback sacrifices 3 controlled creatures after target.
    let mut g = setup(
        &[RETURN],
        "any; 0G Dread Return; 0G Colossal Dreadmaw; 0B Grizzly Bears*3; 1B Grizzly Bears; 0B Sol Ring; empty",
    );
    exec(
        &mut g,
        "cast 0; req; chk reason=Targets; t 1; req; chk reason=0:SacrificeCost; chk offer_objs=2,3,4; recover; pickc 4,3,2; req; chk reason=0:Priority; chk zone 2=G0; chk zone 3=G0; chk zone 4=G0; chk zone 1=G0; settle; recover; chk zone 0=E; chk zone 1=B; chk zone 5=B",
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

/// CR 113.7a, 118.11, 602.2, 608.2b, 734.1: exile pays before resolution.
#[test]
fn battlefield_source_exile() {
    use mtg_witness::{board_defs, lower};
    const EFFIGY: &str = r7!("34909cf0-780d-4bc7-9926-9f7625b8f200");
    const IRONWORKS: &str = r7!("68e1f7e0-a9b3-437f-8086-0c0cb85f2880");
    const PHOENIX: &str = r7!("8cc7e418-cc5e-4aef-9757-874223fccd74");
    const SPIRIT: &str = r7!("6ff4ff67-ad08-447f-a112-1a071c1474a4");
    run_cases(&[
        (
            "return",
            &[r7!("6f8bf968-0571-4582-8c04-9791e44d5df0")],
            "any; 0B Nyx Weaver; 0G Grizzly Bears; 0B Swamp; 0B Forest*2",
            "act 0; t 1; pay 2..=4; chk zone 0=E; settle",
            "zone 1=H0",
        ),
        (
            "self target",
            &[SPIRIT],
            "any; 0B Hanged Executioner; 0B Plains*4",
            "act 0; t 0; pay 1..=4; chk stack=1; restore; settle",
            "stack=0; zone 0=E; inc 0=1",
        ),
        (
            "nonlands",
            &[r7!("7acd7ef5-0e26-436d-962a-1a391f81c2e8")],
            "any; 0B Perilous Vault; 0B Forest*5; 1B Grizzly Bears; 2B Sol Ring",
            "act 0; pay 1..=5; chk zone 0=E; settle",
            "zone 1=B; zone 6=E; zone 7=E",
        ),
        (
            "keep mana",
            &[
                EFFIGY,
                IRONWORKS,
                r7!("087f9ad7-e74f-40e2-8102-1ed2925d0418"),
            ],
            "any; 0B Brittle Effigy; 0B Krark-Clan Ironworks; 0B Sol Ring; 1B Rest in Peace; 1B Grizzly Bears",
            "act 0; t 4; mana 1; req; chk offer_objs=1,2; pickc 2; req; restore; finish; req",
            "stack=0; zone 0=B; tap 0=n; zone 2=E; mana 0=C:2; zone 4=B",
        ),
        (
            "mode returns a card",
            &[PHOENIX, SPIRIT],
            "any; 0B Phoenix Down; 0G Grizzly Bears; 1B Hanged Executioner; 0B Plains*2",
            "act 0; mode 0; t 1; pay 3,4; chk zone 0=E; restore; settle",
            "zone 1=B; tap 1=y",
        ),
        (
            "mode exiles a Spirit",
            &[PHOENIX, SPIRIT],
            "any; 0B Phoenix Down; 0G Grizzly Bears; 1B Hanged Executioner; 0B Plains*2",
            "act 0; mode 1; t 2; pay 3,4; chk zone 0=E; restore; settle",
            "zone 1=G0; zone 2=E",
        ),
        (
            "X on your turn without creatures",
            &[r7!("7662af07-1ebc-4545-bffd-7a2e0c513b71")],
            "any; 0B Defenders of Humanity*2; 1B Defenders of Humanity; 0B Plains*8; 1B Plains*3",
            "act 0; x 2; pay 3..=7; chk zone 0=E; restore; pass; chk can_act 2=n; settle",
            "tok 0=2; pt T0=2/2; has_kw T0=vigilance; can_act 1=n",
        ),
        (
            "graveyard with your commander",
            &[r7!("2a9f2d69-328c-46f4-be37-60b85b197b72")],
            "any; 0G T'Chaka, Venerable King; 0H! Grizzly Bears; 0B Forest*5",
            "chk can_act 0=n; play 1 pay=2,3; act 0; pay 4..=6; chk zone 0=E; restore; settle",
            "monarch=0",
        ),
    ]);
    // CR 601.2g–h: of two mana slots on the same source, only the one
    // sacrificing another artifact leaves it available for {T} and exile.
    let mut source = lower(EFFIGY);
    source.mana_abilities = lower(IRONWORKS).mana_abilities;
    source
        .mana_abilities
        .extend(lower(r7!("6ad8011d-3471-4369-9d68-b264cc027487")).mana_abilities);
    source.source_labels = None;
    source.capabilities = source.requirements();
    let mut g = board_defs([source])
        .step(TurnStep::PrecombatMain)
        .battlefield(0, "Brittle Effigy")
        .battlefield(1, "Grizzly Bears")
        .battlefield(0, "Sol Ring")
        .battlefield_n(0, "Forest", 2)
        .libraries("Forest", 4)
        .start();
    exec(
        &mut g,
        "act 0; t 1; mana 0; req; chk offer_count=1; restore; pick 0; req; chk offer_objs=2; pickc 2; pay 3,4; settle",
    );
    check(&g, "zone 2=G0; zone 0=E; zone 1=E");

    let g = run(
        &[EFFIGY],
        "any; 1B Grizzly Bears; 1>0B Brittle Effigy; 0B Forest*4; 1G Island; 1G Mountain; libs Forest*92",
        "act 1; t 0; pay 2..=5; chk paid=4; chk zone 1=E; restore; settle; req",
        "zone 0=E; stack=0",
    );
    let (sample, map) = super::super::search_projection::sampled_root(&g);
    let live = g.observe_seat(0);
    let local = sample.observe_seat(0);
    let exile = &live.view.players[1].exile;
    assert_eq!(
        map.object(&exile[0]).unwrap(),
        local.view.players[1].exile[1]
    );
    assert_eq!(map.mapped_observation(&local).unwrap(), live);
}
